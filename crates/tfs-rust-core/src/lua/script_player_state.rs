//! Player changes scripts ask for: maximum mana, capacity, money, saving, spells, blessings
//! and channels.
//!
//! Every one returns `Ok(false)` for a creature that is gone, dead or not a player.

use tfs_rust_content::npcs::Blessing;
use tfs_rust_lua::ScriptResult;

use crate::creature::Player;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;

/// Highest maximum health, maximum mana or capacity a script can set. Level gains are added
/// on top, so it stays well below the largest `i32`.
pub(super) const SCRIPT_STAT_MAX: i32 = 1_000_000_000;

impl GameWorld {
    fn script_living_player(&self, creature_u64: u64) -> Option<CreatureId> {
        let cid = self.script_living_creature(creature_u64)?;
        self.creatures.player(cid).map(|_| cid)
    }

    /// Change a living player, then send the stats.
    fn script_change_player_stats(
        &mut self,
        creature_u64: u64,
        change: impl FnOnce(&mut Player),
    ) -> bool {
        let Some(cid) = self.script_living_player(creature_u64) else {
            return false;
        };
        if let Some(p) = self.creatures.player_mut(cid) {
            change(p);
        }
        self.send_player_stats(cid);
        true
    }

    /// `player:setMaxMana(maxMana)`: the maximum without equipment.
    pub(crate) fn script_player_set_max_mana(
        &mut self,
        creature_u64: u64,
        max_mana: i32,
    ) -> ScriptResult<bool> {
        Ok(self.script_change_player_stats(creature_u64, |p| {
            p.max_mana = max_mana.clamp(0, SCRIPT_STAT_MAX);
            p.mana = p.mana.min(p.effective_max_mana());
        }))
    }

    /// `player:setCapacity(capacity)`, in hundredths of an ounce.
    pub(crate) fn script_player_set_capacity(
        &mut self,
        creature_u64: u64,
        capacity: i32,
    ) -> ScriptResult<bool> {
        Ok(self.script_change_player_stats(creature_u64, |p| {
            p.capacity = capacity.clamp(0, SCRIPT_STAT_MAX);
        }))
    }

    /// `player:addMoney(amount)`. Coins the player cannot carry land on the floor.
    pub(crate) fn script_player_add_money(
        &mut self,
        creature_u64: u64,
        amount: i32,
    ) -> ScriptResult<bool> {
        let Some(cid) = self.script_living_player(creature_u64) else {
            return Ok(false);
        };
        if amount < 0 {
            return Ok(false);
        }
        if let Err(error) = self.player_create_money(cid, amount) {
            // Bigger coins given before the error stay with the player.
            tracing::warn!(amount, %error, "player:addMoney could not give every coin");
            return Ok(false);
        }
        Ok(true)
    }

    /// `player:save()`. A dead player is saved by the death itself.
    pub(crate) fn script_player_save(&mut self, creature_u64: u64) -> ScriptResult<bool> {
        let Some(cid) = self.script_living_player(creature_u64) else {
            return Ok(false);
        };
        match self.build_player_save_data(cid) {
            Ok(data) => {
                self.queue_player_save(data, "lua save");
                Ok(true)
            }
            Err(error) => {
                tracing::warn!(?error, ?cid, "player:save could not read the player");
                Ok(false)
            }
        }
    }

    /// `player:learnSpell(name)`.
    pub(crate) fn script_player_learn_spell(
        &mut self,
        creature_u64: u64,
        name: &str,
    ) -> ScriptResult<bool> {
        Ok(self.script_change_spells(creature_u64, name, crate::spell::learn::learn_spell_by_name))
    }

    /// `player:forgetSpell(name)`.
    pub(crate) fn script_player_forget_spell(
        &mut self,
        creature_u64: u64,
        name: &str,
    ) -> ScriptResult<bool> {
        Ok(self.script_change_spells(
            creature_u64,
            name,
            crate::spell::learn::forget_spell_by_name,
        ))
    }

    fn script_change_spells(
        &mut self,
        creature_u64: u64,
        name: &str,
        change: fn(&tfs_rust_content::spells::SpellRegistry, &mut Vec<String>, &str) -> bool,
    ) -> bool {
        let Some(cid) = self.script_living_player(creature_u64) else {
            return false;
        };
        self.creatures
            .player_mut(cid)
            .and_then(|p| p.persist.as_mut())
            .is_some_and(|persist| change(&self.spells, &mut persist.spells, name))
    }

    /// `player:addBlessing(index)` / `removeBlessing(index)`. The first five are quest values
    /// of 7.72 as well as bits; both change together.
    pub(crate) fn script_player_set_blessing(
        &mut self,
        creature_u64: u64,
        index: i32,
        on: bool,
    ) -> ScriptResult<bool> {
        let (Some(cid), Some(blessing)) = (
            self.script_living_player(creature_u64),
            Blessing::from_index(index),
        ) else {
            return Ok(false);
        };
        if self.script_player_has_blessing(creature_u64, index) == on {
            return Ok(false);
        }
        let saved = self
            .creatures
            .player(cid)
            .is_some_and(|p| p.persist.is_some());
        if let Some(quest) = blessing.quest_id()
            && saved
        {
            self.player_set_storage(cid, quest, i32::from(on))?;
        }
        if let Some(p) = self.creatures.player_mut(cid) {
            if on {
                p.blessings |= blessing.mask();
            } else {
                p.blessings &= !blessing.mask();
            }
            if let Some(persist) = p.persist.as_mut() {
                persist.player_row.blessings = p.blessings;
            }
        }
        Ok(true)
    }

    /// `player:openChannel(id)`: the same as the player choosing the channel, with its
    /// `canJoin` and `onJoin` scripts.
    pub(crate) fn script_player_open_channel(
        &mut self,
        creature_u64: u64,
        channel_id: u16,
    ) -> ScriptResult<bool> {
        let Some(cid) = self.script_living_player(creature_u64) else {
            return Ok(false);
        };
        let Some(conn) = self.conn_for_creature(cid) else {
            return Ok(false);
        };
        self.player_open_channel(conn, cid, channel_id);
        Ok(self.chat.is_user_in_channel(channel_id, cid))
    }
}
