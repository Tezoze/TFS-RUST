//! Bank accounts at the banker NPCs: deposit, withdraw, transfer and coin change.
//!
//! 7.9 (Christmas 2006) gave every character a bank account; 8.40 capped the accounts of
//! characters without a vocation (Rookgaard, Island of Destiny) at 1000 gold and 8.60 pays
//! out a withdrawal only when the coins fit the player's capacity. Both rules come from
//! [`crate::formulas::BankRules`]; see docs/860/BANK_860.md for the sources.
//!
//! A transfer to a character who is not online looks the name up in the database first;
//! the sender's gold leaves the account at once and comes back if the lookup finds no
//! character that may receive it. The credit of an offline character is written like
//! offline mail (`mail/delivery.rs`): never while a save of that character is pending, a
//! login that loaded during the write loads again, and a credit not yet written is added
//! to the balance a login loads.

use std::collections::HashMap;

use tfs_rust_common::{GameCommand, ItemTypeId, PlayerGuid};
use tfs_rust_db::player::{LoadedPlayerData, PlayerStore};
use tfs_rust_lua::{BankRequest, ScriptError, ScriptResult};

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player::inventory::money::{ITEM_CRYSTAL_COIN, ITEM_GOLD_COIN, ITEM_PLATINUM_COIN};

/// Failed writes of one credit before it waits for the character's next login.
const MAX_CREDIT_FAILS: u8 = 3;

/// A character without a vocation has a junior account (TibiaWiki "Bank Account" rev 211905).
const VOCATION_NONE: i32 = 0;

/// Transfers waiting for their name lookup and credits waiting for their database write.
#[derive(Debug, Default)]
pub(crate) struct BankState {
    next_request: u64,
    pub(crate) lookups: HashMap<u64, PendingTransfer>,
    pub(crate) credits: HashMap<PlayerGuid, BankCredit>,
}

/// A transfer to a character who was not online, already taken from the sender.
#[derive(Debug, Clone)]
pub(crate) struct PendingTransfer {
    sender: PlayerGuid,
    amount: u64,
    npc: Option<u64>,
    done: String,
    failed: String,
}

/// Gold owed to an offline character's bank account.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BankCredit {
    /// Not written yet.
    pub(crate) queued: u64,
    /// Being written now.
    pub(crate) in_flight: u64,
    fails: u8,
}

/// Coin worth in gold, `None` for anything that is not a coin.
fn coin_worth(id: ItemTypeId) -> Option<u64> {
    match id {
        ITEM_GOLD_COIN => Some(1),
        ITEM_PLATINUM_COIN => Some(100),
        ITEM_CRYSTAL_COIN => Some(10_000),
        _ => None,
    }
}

impl GameWorld {
    /// `player:bankDeposit` & co. Returns the outcome code for the script.
    pub fn player_bank_u64(
        &mut self,
        player_u64: u64,
        request: BankRequest,
    ) -> ScriptResult<&'static str> {
        let cid = self
            .resolve_creature_u64(player_u64)
            .ok_or(ScriptError::PlayerNotFound)?;
        if self.creatures.player(cid).is_none() {
            return Err(ScriptError::NotAPlayer);
        }
        match request {
            BankRequest::Deposit { amount } => Ok(self.bank_deposit(cid, amount)),
            BankRequest::Withdraw { amount } => self.bank_withdraw(cid, amount),
            BankRequest::Transfer {
                name,
                amount,
                npc,
                done,
                failed,
            } => Ok(self.bank_transfer(cid, &name, amount, npc, done, failed)),
            BankRequest::Change { from, to, count } => {
                self.bank_change(cid, ItemTypeId(from), ItemTypeId(to), count)
            }
        }
    }

    fn bank_balance_of(&self, cid: CreatureId) -> u64 {
        self.creatures.player(cid).map_or(0, |p| p.economy.balance)
    }

    fn bank_is_junior(&self, cid: CreatureId) -> bool {
        self.creatures
            .player(cid)
            .is_some_and(|p| p.vocation_id == VOCATION_NONE)
    }

    fn bank_deposit(&mut self, cid: CreatureId, amount: u64) -> &'static str {
        if amount == 0 {
            return "zero";
        }
        if self.player_count_money(cid) < amount {
            return "money";
        }
        let limit = self.mechanics.profile.bank.junior_limit;
        if limit > 0
            && self.bank_is_junior(cid)
            && self.bank_balance_of(cid).saturating_add(amount) > limit
        {
            return "limit";
        }
        let Ok(amount_i) = i32::try_from(amount) else {
            return "money";
        };
        if self.player_delete_money(cid, amount_i).is_err() {
            return "money";
        }
        if let Some(p) = self.creatures.player_mut(cid) {
            p.economy.balance = p.economy.balance.saturating_add(amount);
        }
        "ok"
    }

    fn bank_withdraw(&mut self, cid: CreatureId, amount: u64) -> ScriptResult<&'static str> {
        if amount == 0 {
            return Ok("zero");
        }
        if self.bank_balance_of(cid) < amount {
            return Ok("balance");
        }
        let Ok(amount_i) = i32::try_from(amount) else {
            return Ok("capacity");
        };
        if self.mechanics.profile.bank.withdraw_needs_capacity
            && !crate::player::money_lib::player_can_carry_money(self, cid, amount)
        {
            return Ok("capacity");
        }
        if let Some(p) = self.creatures.player_mut(cid) {
            p.economy.balance -= amount;
        }
        self.player_create_money(cid, amount_i)?;
        Ok("ok")
    }

    fn bank_transfer(
        &mut self,
        cid: CreatureId,
        name: &str,
        amount: u64,
        npc: Option<u64>,
        done: String,
        failed: String,
    ) -> &'static str {
        let name = name.trim();
        if amount == 0 {
            return "zero";
        }
        if self.bank_balance_of(cid) < amount {
            return "balance";
        }
        // The Rookgaard bank does not transfer (TibiaWiki "Bank Account" rev 211905).
        if self.bank_is_junior(cid) {
            return "junior";
        }
        let Some(sender) = self.creatures.player(cid) else {
            return "target";
        };
        if sender.base.name.eq_ignore_ascii_case(name) {
            return "self";
        }
        let sender_guid = sender.guid;
        let online = self
            .player_by_name
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, &c)| c);
        if let Some(target) = online {
            // Mainland characters cannot send gold to Rookgaard (TibiaWiki "Bank" rev 318280).
            if self.bank_is_junior(target) {
                return "target";
            }
            if let Some(p) = self.creatures.player_mut(cid) {
                p.economy.balance -= amount;
            }
            if let Some(p) = self.creatures.player_mut(target) {
                p.economy.balance = p.economy.balance.saturating_add(amount);
            }
            return "ok";
        }
        if let Some(p) = self.creatures.player_mut(cid) {
            p.economy.balance -= amount;
        }
        self.bank.next_request += 1;
        let request = self.bank.next_request;
        self.bank.lookups.insert(
            request,
            PendingTransfer {
                sender: sender_guid,
                amount,
                npc,
                done,
                failed,
            },
        );
        self.spawn_bank_target_lookup(request, name.to_string());
        "pending"
    }

    fn spawn_bank_target_lookup(&self, request: u64, name: String) {
        let Some(tx) = self.scheduler.as_ref().map(|s| s.ctrl_sender()) else {
            return;
        };
        let Some(handle) = crate::io_runtime::io_handle() else {
            return;
        };
        let db = self.db.clone();
        handle.spawn(async move {
            let found = match PlayerStore::new(&db).bank_target_by_name(&name).await {
                Ok(found) => found.map(|(g, n, v)| (PlayerGuid::new(g), n, v)),
                Err(e) => {
                    tracing::warn!(error = %e, "bank transfer lookup failed");
                    None
                }
            };
            let _ = tx.send(GameCommand::BankTargetLookupFinished { request, found });
        });
    }

    /// The name lookup of a transfer to an offline character answered: pay the target, or
    /// give the gold back when no character may receive it.
    pub(crate) fn apply_bank_target_lookup_finished(
        &mut self,
        request: u64,
        found: Option<(PlayerGuid, String, i32)>,
    ) {
        let Some(t) = self.bank.lookups.remove(&request) else {
            return;
        };
        let target = found.filter(|(guid, _, voc)| *voc != VOCATION_NONE && *guid != t.sender);
        let (guid, text) = match target {
            Some((guid, _, _)) => (guid, t.done),
            None => (t.sender, t.failed),
        };
        self.bank_credit(guid, t.amount);
        if let Some(npc) = t.npc.and_then(|n| self.resolve_creature_u64(n))
            && !text.is_empty()
            && matches!(self.creatures.get(npc), Some(CreatureKind::Npc(_)))
        {
            self.npc_say_line(npc, &text);
        }
    }

    /// Add `amount` to a character's bank balance, online or not.
    pub(crate) fn bank_credit(&mut self, guid: PlayerGuid, amount: u64) {
        if amount == 0 {
            return;
        }
        if let Some(&cid) = self.player_by_guid.get(&guid)
            && let Some(p) = self.creatures.player_mut(cid)
        {
            p.economy.balance = p.economy.balance.saturating_add(amount);
            return;
        }
        let credit = self.bank.credits.entry(guid).or_default();
        credit.queued = credit.queued.saturating_add(amount);
        self.spawn_bank_credit(guid);
    }

    fn spawn_bank_credit(&mut self, guid: PlayerGuid) {
        let Some(tx) = self.scheduler.as_ref().map(|s| s.ctrl_sender()) else {
            return;
        };
        let Some(handle) = crate::io_runtime::io_handle() else {
            return;
        };
        // A save still on its way would write the balance it read before this credit.
        if self.player_saves.has_pending_save(guid) {
            return;
        }
        let Some(credit) = self.bank.credits.get_mut(&guid) else {
            return;
        };
        if credit.in_flight > 0 || credit.queued == 0 || credit.fails >= MAX_CREDIT_FAILS {
            return;
        }
        let amount = credit.queued;
        credit.in_flight = amount;
        credit.queued = 0;
        let db = self.db.clone();
        handle.spawn(async move {
            let ok = match PlayerStore::new(&db)
                .add_bank_balance(guid.get(), amount)
                .await
            {
                Ok(()) => true,
                Err(e) => {
                    tracing::warn!(%guid, error = %e, "offline bank credit failed");
                    false
                }
            };
            let _ = tx.send(GameCommand::BankCreditFinished { guid, ok });
        });
    }

    /// The write of an offline credit finished.
    pub(crate) fn apply_bank_credit_finished(&mut self, guid: PlayerGuid, ok: bool) {
        let Some(credit) = self.bank.credits.get_mut(&guid) else {
            return;
        };
        if ok {
            credit.in_flight = 0;
            credit.fails = 0;
        } else {
            credit.queued = credit.queued.saturating_add(credit.in_flight);
            credit.in_flight = 0;
            credit.fails = credit.fails.saturating_add(1);
        }
        if credit.queued == 0 && credit.in_flight == 0 {
            self.bank.credits.remove(&guid);
        }
        if ok {
            self.player_saves.note_direct_write(guid);
        }
        self.spawn_bank_credit(guid);
    }

    /// Start the credits that waited for a character save. Called on every save ack.
    pub(crate) fn resume_bank_credits(&mut self) {
        let guids: Vec<PlayerGuid> = self.bank.credits.keys().copied().collect();
        for guid in guids {
            self.spawn_bank_credit(guid);
        }
    }

    /// A login that loaded while a credit was written may have read the old balance.
    pub(crate) fn bank_login_should_defer(&self, guid: PlayerGuid) -> bool {
        !self.player_by_guid.contains_key(&guid)
            && self
                .bank
                .credits
                .get(&guid)
                .is_some_and(|c| c.in_flight > 0)
    }

    /// Fresh login with no write in flight: the credits not written yet go on the loaded
    /// balance and are not written any more.
    pub(crate) fn apply_bank_credits_to_loaded(
        &mut self,
        guid: PlayerGuid,
        loaded: &mut LoadedPlayerData,
    ) {
        if self.bank_login_should_defer(guid) {
            return;
        }
        if let Some(credit) = self.bank.credits.remove(&guid) {
            loaded.player.balance = loaded.player.balance.saturating_add(credit.queued);
        }
    }

    fn bank_change(
        &mut self,
        cid: CreatureId,
        from: ItemTypeId,
        to: ItemTypeId,
        count: u32,
    ) -> ScriptResult<&'static str> {
        let (Some(from_worth), Some(to_worth)) = (coin_worth(from), coin_worth(to)) else {
            return Ok("money");
        };
        if count == 0 {
            return Ok("zero");
        }
        let worth = to_worth * u64::from(count);
        if from == to || worth % from_worth != 0 {
            return Ok("money");
        }
        let Ok(pay) = u32::try_from(worth / from_worth) else {
            return Ok("money");
        };
        if self.player_get_item_type_count(cid, from, -1) < pay
            || !self.player_remove_item_of_type(cid, from, pay, -1, false)
        {
            return Ok("money");
        }
        let mut remaining = count;
        while remaining > 0 {
            let chunk = remaining.min(100);
            self.create_at_creature(cid, to, chunk as u16)
                .ok_or_else(|| format!("failed to add item {to} x{chunk}"))?;
            remaining -= chunk;
        }
        Ok("ok")
    }
}

#[cfg(test)]
#[path = "bank_tests.rs"]
mod tests;
