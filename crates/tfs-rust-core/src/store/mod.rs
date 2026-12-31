//! The Store of 10.98: `store.ron` offers, Tibia Coins pay.
//!
//! The database counts the coins (`tfs_rust_db::store`), so every request goes there and its
//! answer comes back as [`GameCommand::Store`]. What was paid is handed out then; what cannot
//! be handed out any more is paid back.

mod goods;

use std::collections::HashSet;
use std::future::Future;
use std::sync::Arc;

use tfs_rust_common::store::{CoinBalance, CoinEntryKind, StoreReply};
use tfs_rust_common::{GameCommand, PlayerGuid};
use tfs_rust_content::store::{StoreCatalogue, StoreGoods};
use tfs_rust_db::DbPool;
use tfs_rust_db::store::{CoinOutcome, CoinStore};
use tfs_rust_net::message::NetworkMessage;
use tfs_rust_net::outgoing_store::{
    StoreCategoryWire, StoreError, StoreOfferWire, send_coin_balance, send_store_error,
    send_store_history, send_store_name_request, send_store_offers, send_store_open,
    send_store_success,
};

use crate::game_world::GameWorld;
use crate::ids::CreatureId;

const TOO_FEW: &str = "You do not have enough Tibia Coins.";
const NOT_OFFERED: &str = "The Store does not offer this.";

#[derive(Default)]
pub(crate) struct Store {
    /// Empty before 10.98: then there is no Store.
    pub(crate) catalogue: Arc<StoreCatalogue>,
    /// Whose payment or gift the database has not answered yet.
    paying: HashSet<PlayerGuid>,
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl GameWorld {
    fn send_store(&mut self, cid: CreatureId, message: NetworkMessage) {
        if let Some(conn) = self.conn_for_creature(cid) {
            self.enqueue_outgoing(conn, message.into_bytes());
        }
    }

    /// Asks the database; `kind` goes back to the player when it fails.
    fn ask_store<F>(
        &self,
        guid: PlayerGuid,
        kind: StoreError,
        ask: impl FnOnce(DbPool) -> F + Send + 'static,
    ) where
        F: Future<Output = Result<StoreReply, tfs_rust_db::DbError>> + Send + 'static,
    {
        let Some(tx) = self.scheduler.as_ref().map(|s| s.ctrl_sender()) else {
            return;
        };
        let db = self.db.clone();
        crate::persistence::db_writer::submit(async move {
            let reply = ask(db).await.unwrap_or_else(|e| {
                tracing::error!(error = %e, %guid, "the Store's database request failed");
                StoreReply::Failed { kind: kind as u8 }
            });
            let _ = tx.send(GameCommand::Store { guid, reply });
        });
    }

    /// Player and account, when there is a Store.
    fn store_customer(&self, cid: CreatureId) -> Option<(PlayerGuid, i32)> {
        if self.store.catalogue.is_empty() || !self.codec.caps().store {
            return None;
        }
        let p = self.creatures.player(cid)?;
        Some((p.guid, i32::try_from(p.account_id).ok()?))
    }

    /// 0xFA: the Store's button. An empty category is the first page.
    pub(crate) fn player_open_store(&mut self, cid: CreatureId, category: String) {
        let Some((guid, account)) = self.store_customer(cid) else {
            let text = "There is no Store in this game world.";
            self.send_store(cid, send_store_error(StoreError::Purchase, text));
            return;
        };
        self.ask_store(guid, StoreError::Purchase, move |db| async move {
            let balance = CoinStore::new(&db).balance(account).await?;
            Ok(StoreReply::Opened { category, balance })
        });
    }

    /// 0xFB: the offers of a category.
    pub(crate) fn player_browse_store(&mut self, cid: CreatureId, category: &str) {
        if self.store_customer(cid).is_none() {
            return;
        }
        let catalogue = Arc::clone(&self.store.catalogue);
        let offers: Vec<StoreOfferWire> = catalogue
            .offers
            .iter()
            .filter(|o| o.category == category)
            .map(|o| StoreOfferWire {
                id: o.id,
                name: &o.name,
                description: &o.description,
                price: o.price,
                refusal: self.refuse_store_goods(cid, &o.gives),
                icons: &o.icons,
            })
            .collect();
        self.send_store(cid, send_store_offers(category, &offers));
    }

    /// 0xFC: buys an offer. `new_name` is there after the client was asked for it.
    pub(crate) fn player_buy_in_store(
        &mut self,
        cid: CreatureId,
        offer: u64,
        new_name: Option<String>,
    ) {
        if let Err(text) = self.start_store_purchase(cid, offer, new_name) {
            self.send_store(cid, send_store_error(StoreError::Purchase, &text));
        }
    }

    fn start_store_purchase(
        &mut self,
        cid: CreatureId,
        id: u64,
        new_name: Option<String>,
    ) -> Result<(), String> {
        let (guid, account) = self.store_customer(cid).ok_or(NOT_OFFERED)?;
        let catalogue = Arc::clone(&self.store.catalogue);
        let offer = catalogue.offer(id).ok_or(NOT_OFFERED)?;
        if let Some(reason) = self.refuse_store_goods(cid, &offer.gives) {
            return Err(reason);
        }
        let new_name = match (&offer.gives, new_name) {
            (StoreGoods::NameChange, None) => {
                self.send_store(cid, send_store_name_request(id));
                return Ok(());
            }
            (StoreGoods::NameChange, Some(name)) => Some(self.checked_new_name(&name)?),
            _ => None,
        };
        self.start_paying(guid)?;
        let (price, what) = (offer.price, offer.name.clone());
        self.ask_store(guid, StoreError::Purchase, move |db| async move {
            let rename = new_name.as_deref().map(|name| (guid.get(), name));
            let outcome = CoinStore::new(&db)
                .pay(account, price, &what, rename, unix_now())
                .await?;
            let result = match outcome {
                CoinOutcome::Done(balance) => Ok(balance),
                CoinOutcome::NameTaken => Err("This name is already in use.".to_string()),
                CoinOutcome::TooFew | CoinOutcome::NoReceiver => Err(TOO_FEW.to_string()),
            };
            Ok(StoreReply::Paid {
                offer: id,
                price,
                new_name,
                result,
            })
        });
        Ok(())
    }

    /// One at a time, so that nobody pays twice for what can be had once.
    fn start_paying(&mut self, guid: PlayerGuid) -> Result<(), String> {
        if self.store.paying.insert(guid) {
            Ok(())
        } else {
            Err("Please wait until your last purchase is done.".to_string())
        }
    }

    /// 0xEF: gives transferable coins to another character.
    pub(crate) fn player_gift_coins(&mut self, cid: CreatureId, name: String, amount: u64) {
        let Some((guid, account)) = self.store_customer(cid) else {
            return;
        };
        let refusal = if amount == 0 {
            Err("Please choose how many Tibia Coins you want to give.".to_string())
        } else {
            self.start_paying(guid)
        };
        if let Err(text) = refusal {
            self.send_store(cid, send_store_error(StoreError::Transfer, &text));
            return;
        }
        let from = self
            .creatures
            .player(cid)
            .map_or_else(String::new, |p| p.base.name.clone());
        self.ask_store(guid, StoreError::Transfer, move |db| async move {
            let name = name.trim().to_string();
            let (outcome, receiver) = CoinStore::new(&db)
                .gift(account, &from, &name, amount, unix_now())
                .await?;
            let result = match outcome {
                CoinOutcome::Done(balance) => Ok(balance),
                CoinOutcome::TooFew => {
                    Err("You do not have enough transferable Tibia Coins.".to_string())
                }
                CoinOutcome::NoReceiver | CoinOutcome::NameTaken => {
                    Err("There is no character with this name on another account.".to_string())
                }
            };
            let (to, name) = match receiver {
                Some((to, name)) => (Some(PlayerGuid::new(to)), name),
                None => (None, name),
            };
            Ok(StoreReply::Gifted {
                to,
                name,
                amount,
                result,
            })
        });
    }

    /// 0xFD and 0xFE: a page of the history, from 0.
    pub(crate) fn player_read_coin_history(&mut self, cid: CreatureId, page: u64, per_page: u8) {
        let Some((guid, account)) = self.store_customer(cid) else {
            return;
        };
        self.ask_store(guid, StoreError::History, move |db| async move {
            let (pages, entries) = CoinStore::new(&db).history(account, page, per_page).await?;
            Ok(StoreReply::History {
                page,
                pages,
                entries,
            })
        });
    }

    /// Lua `player:addTibiaCoins`.
    pub(crate) fn player_add_coins_u64(
        &mut self,
        creature_u64: u64,
        amount: u64,
        transferable: bool,
        why: String,
    ) -> bool {
        let Some((guid, account)) = self
            .resolve_creature_u64(creature_u64)
            .and_then(|cid| self.store_customer(cid))
        else {
            return false;
        };
        self.ask_store(guid, StoreError::Purchase, move |db| async move {
            let kind = CoinEntryKind::None;
            CoinStore::new(&db)
                .add(account, amount, transferable, kind, &why, unix_now())
                .await
                .map(StoreReply::Balance)
        });
        true
    }

    /// The database answered.
    pub(crate) fn apply_store_reply(&mut self, guid: PlayerGuid, reply: StoreReply) {
        let customer = self.player_by_guid.get(&guid).copied();
        match reply {
            StoreReply::Paid {
                offer,
                price,
                new_name,
                result,
            } => {
                self.store.paying.remove(&guid);
                match result {
                    Ok(balance) => {
                        self.hand_out_store_goods(guid, customer, offer, price, new_name, balance);
                    }
                    Err(text) => self.tell_store_error(customer, StoreError::Purchase, &text),
                }
            }
            StoreReply::Gifted {
                to,
                name,
                amount,
                result,
            } => {
                self.store.paying.remove(&guid);
                match result {
                    Ok(balance) => {
                        let text = format!("You have given {amount} Tibia Coins to {name}.");
                        if let Some(cid) = customer {
                            self.send_store(cid, send_store_success(true, &text, balance));
                        }
                        self.tell_coin_balance(to);
                    }
                    Err(text) => self.tell_store_error(customer, StoreError::Transfer, &text),
                }
            }
            StoreReply::Failed { kind } => {
                let kind = match kind {
                    k if k == StoreError::Transfer as u8 => StoreError::Transfer,
                    k if k == StoreError::History as u8 => StoreError::History,
                    _ => StoreError::Purchase,
                };
                if kind != StoreError::History {
                    self.store.paying.remove(&guid);
                }
                let text = "The Store does not answer. Please try again later.";
                self.tell_store_error(customer, kind, text);
            }
            StoreReply::Opened { category, balance } => {
                if let Some(cid) = customer {
                    self.show_store(cid, &category, balance);
                }
            }
            StoreReply::Balance(balance) => {
                if let Some(cid) = customer {
                    self.send_store(cid, send_coin_balance(balance));
                }
            }
            StoreReply::History {
                page,
                pages,
                entries,
            } => {
                if let Some(cid) = customer {
                    self.send_store(cid, send_store_history(page, pages, &entries));
                }
            }
        }
    }

    fn show_store(&mut self, cid: CreatureId, category: &str, balance: CoinBalance) {
        let catalogue = Arc::clone(&self.store.catalogue);
        let categories: Vec<StoreCategoryWire> = catalogue
            .categories
            .iter()
            .map(|c| StoreCategoryWire {
                name: &c.name,
                description: &c.description,
                icons: &c.icons,
                parent: &c.parent,
            })
            .collect();
        self.send_store(cid, send_store_open(balance, &categories));
        if catalogue.categories.iter().any(|c| c.name == category) {
            self.player_browse_store(cid, category);
        }
    }

    fn tell_store_error(&mut self, cid: Option<CreatureId>, kind: StoreError, text: &str) {
        if let Some(cid) = cid {
            self.send_store(cid, send_store_error(kind, text));
        }
    }

    /// Somebody online got coins from another account.
    fn tell_coin_balance(&mut self, guid: Option<PlayerGuid>) {
        let online = guid.and_then(|g| self.player_by_guid.get(&g).copied());
        let Some((guid, account)) = online.and_then(|cid| self.store_customer(cid)) else {
            return;
        };
        self.ask_store(guid, StoreError::History, move |db| async move {
            CoinStore::new(&db)
                .balance(account)
                .await
                .map(StoreReply::Balance)
        });
    }

    fn hand_out_store_goods(
        &mut self,
        guid: PlayerGuid,
        customer: Option<CreatureId>,
        id: u64,
        price: u64,
        new_name: Option<String>,
        balance: CoinBalance,
    ) {
        let catalogue = Arc::clone(&self.store.catalogue);
        let Some(offer) = catalogue.offer(id) else {
            return;
        };
        // The new name was written with the payment.
        if let Some(name) = new_name {
            if let Some(cid) = customer {
                let text = format!("Your character is called {name} from its next login on.");
                self.send_store(cid, send_store_success(false, &text, balance));
            }
            return;
        }
        let refusal = match customer {
            Some(cid) => self.give_store_goods(cid, &offer.gives).err(),
            None => Some("logged out".to_string()),
        };
        let Some(reason) = refusal else {
            if let Some(cid) = customer {
                let text = format!("You have bought {}.", offer.name);
                self.send_store(cid, send_store_success(false, &text, balance));
                match self.build_player_save_data(cid) {
                    Ok(data) => self.queue_player_save(data, "store"),
                    Err(e) => tracing::warn!(?e, ?cid, "no save after a Store purchase"),
                }
            }
            return;
        };
        tracing::info!(%guid, id, reason, "a Store purchase is paid back");
        self.tell_store_error(customer, StoreError::Purchase, &reason);
        self.pay_store_back(guid, price, &offer.name);
    }

    fn pay_store_back(&self, guid: PlayerGuid, price: u64, what: &str) {
        let what = what.to_string();
        self.ask_store(guid, StoreError::Purchase, move |db| async move {
            let coins = CoinStore::new(&db);
            coins
                .refund(guid.get(), price, &what, unix_now())
                .await
                .map(StoreReply::Balance)
        });
    }
}

#[cfg(test)]
mod tests;
