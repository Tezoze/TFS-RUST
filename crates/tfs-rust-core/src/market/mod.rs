//! The Market of 10.98 (TFS 1.4.2 `Game::player*Market*`, `IOMarket`).
//!
//! It opens from the locker and trades what lies in the depot and the inbox. As in the original
//! client, everything is paid from the bank account. Goods arrive in the inbox.

mod book;
mod details;

use std::collections::HashSet;
use std::sync::Arc;

use tfs_rust_common::{ItemTypeId, PlayerGuid};
use tfs_rust_content::market::MarketWares;
use tfs_rust_db::market::{MarketHistoryRow, MarketOfferState, MarketStore};
use tfs_rust_net::outgoing_market::{
    MARKET_OWN_HISTORY, MARKET_OWN_OFFERS, send_market_browse, send_market_detail,
    send_market_enter, send_market_leave,
};

use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use book::{Book, DAY, HISTORY_DAYS, Offer, Side};

const MAX_PRICE: u32 = 999_999_999;
const MAX_AMOUNT: u16 = 64_000;
const MAX_AMOUNT_SINGLE: u16 = 2_000;
/// The original client takes no higher number of active offers.
const MAX_ACTIVE: usize = 100;

#[derive(Default)]
pub(crate) struct Market {
    /// Empty before 10.98: then there is no Market.
    pub(crate) wares: Arc<MarketWares>,
    book: Book,
    /// Who has the window open.
    inside: HashSet<CreatureId>,
}

/// Something to sell: where it lies, and as what it counts.
struct Good {
    container: ItemId,
    item: ItemId,
    ware: u16,
    count: u16,
}

/// 1% of the price, rounded up, 20 to 1000 gold (original client, 0x501f30).
fn fee(total: u64) -> u64 {
    total.div_ceil(100).clamp(20, 1000)
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl GameWorld {
    /// Reads the offers when the server starts.
    pub(crate) async fn load_market(
        &mut self,
        wares: MarketWares,
        db: &tfs_rust_db::DbPool,
    ) -> anyhow::Result<()> {
        if wares.is_empty() {
            return Ok(());
        }
        let store = MarketStore::new(db);
        let since = unix_now().saturating_sub(HISTORY_DAYS * DAY);
        self.market.book = Book::load(
            self.config.market_offer_duration()?,
            store.offers().await?,
            store.history(since).await?,
        );
        self.market.wares = Arc::new(wares);
        Ok(())
    }

    /// Whether this is the market in the player's own locker.
    pub(crate) fn is_market_of(&self, cid: CreatureId, item: ItemId) -> bool {
        match self.items.get(item).and_then(|i| i.parent) {
            Some(Cylinder::Container { item_id, .. }) => {
                self.player_owns_depot_container_tree(cid, item_id)
            }
            _ => false,
        }
    }

    /// The market in the locker was used: `ProtocolGame::sendMarketEnter`.
    pub(crate) fn player_enter_market(&mut self, cid: CreatureId) {
        if self.market.wares.is_empty() {
            return;
        }
        self.market.inside.insert(cid);
        self.send_market_state(cid);
    }

    pub(crate) fn player_leave_market(&mut self, cid: CreatureId) {
        self.market.inside.remove(&cid);
    }

    /// The account, the number of own offers and what can be sold. Also the answer to a
    /// request that cannot be met: the window waits for one.
    fn send_market_state(&mut self, cid: CreatureId) {
        let Some((guid, balance)) = self
            .creatures
            .player(cid)
            .map(|p| (p.guid, p.economy.balance))
        else {
            return;
        };
        let mut goods: std::collections::BTreeMap<u16, u32> = std::collections::BTreeMap::new();
        for good in self.market_goods(cid) {
            *goods.entry(good.ware).or_default() += u32::from(good.count);
        }
        let goods: Vec<(u16, u16)> = goods
            .into_iter()
            .map(|(ware, count)| (ware, u16::try_from(count).unwrap_or(u16::MAX)))
            .collect();
        let active = u8::try_from(self.market.book.active(guid)).unwrap_or(u8::MAX);
        self.send_market(cid, send_market_enter(balance, active, &goods));
    }

    fn send_market(&mut self, cid: CreatureId, message: tfs_rust_net::message::NetworkMessage) {
        if let Some(conn) = self.conn_for_creature(cid) {
            self.enqueue_outgoing(conn, message.into_bytes());
        }
    }

    /// `getMarketItemList`: what lies in the depot and the inbox and can be sold. A bag with
    /// something in it cannot, but its contents can.
    fn market_goods(&mut self, cid: CreatureId) -> Vec<Good> {
        let Some(p) = self.creatures.player(cid) else {
            return Vec::new();
        };
        let mut open: Vec<ItemId> = p.depot_chests.values().copied().collect();
        open.sort_unstable();
        open.extend(p.inbox_root);
        let mut goods = Vec::new();
        while let Some(container) = open.pop() {
            self.hydrate_container_if_needed(container);
            let contents = self
                .container_registry
                .get(container)
                .map_or_default(|c| c.items.clone());
            for id in contents {
                if self
                    .container_registry
                    .get(id)
                    .is_some_and(|c| !c.items.is_empty())
                {
                    open.push(id);
                    continue;
                }
                let Some(item) = self.items.get(id) else {
                    continue;
                };
                let Some(ware) = self.ware_of_item(item.item_type) else {
                    continue;
                };
                if self.is_as_new(item) {
                    goods.push(Good {
                        container,
                        item: id,
                        ware,
                        count: if self.items_db.stackable_for_server(item.item_type) {
                            item.count.max(1)
                        } else {
                            1
                        },
                    });
                }
            }
        }
        goods
    }

    /// As what an item is traded. The wares are the client's ids, and the catalog has some of
    /// their items under others; one that only looks like a ware is none.
    fn ware_of_item(&self, id: ItemTypeId) -> Option<u16> {
        let wire = self.items_db.wire_id_for_server(id);
        let ware = self.market.wares.ware_of(wire)?;
        self.type_of_ware(wire)?;
        (self.items_db.server_for_wire(wire) == id).then_some(ware)
    }

    fn type_of_ware(&self, ware: u16) -> Option<&tfs_rust_content::otb::ItemType> {
        let id = self.items_db.server_for_wire(ware);
        self.items_db.items.get(&id).filter(|it| it.pickupable())
    }

    /// `Item::hasMarketAttributes`: nothing on it that a new one has not.
    fn is_as_new(&self, item: &Item) -> bool {
        let Some(attributes) = item.attributes.as_deref() else {
            return true;
        };
        let Some(it) = self.items_db.items.get(&item.item_type) else {
            return false;
        };
        let as_new = Item::from_item_type(it, if it.stackable() { item.count } else { 0 });
        as_new.attributes.as_deref().map_or_else(
            || *attributes == crate::item::attributes::ItemAttributes::new(),
            |new| new == attributes,
        )
    }

    /// Takes `amount` pieces out of the depot and the inbox, all or none.
    fn take_market_goods(&mut self, cid: CreatureId, ware: u16, amount: u16) -> bool {
        let goods: Vec<Good> = self
            .market_goods(cid)
            .into_iter()
            .filter(|g| g.ware == ware)
            .collect();
        if goods.iter().map(|g| u32::from(g.count)).sum::<u32>() < u32::from(amount) {
            return false;
        }
        let mut left = amount;
        for good in goods {
            if left == 0 {
                break;
            }
            let taken = good.count.min(left);
            if let Err(e) = self.container_remove_thing(good.container, good.item, u32::from(taken))
            {
                tracing::error!(?e, ware, "a ware could not be taken out of the depot");
                continue;
            }
            left -= taken;
        }
        left == 0
    }

    /// Puts `amount` new pieces into a character's inbox, online or not.
    fn deliver_market_goods(&mut self, guid: PlayerGuid, ware: u16, amount: u16) {
        let Some(it) = self.type_of_ware(ware).cloned() else {
            tracing::error!(%guid, ware, amount, "the Market cannot deliver an unknown item");
            return;
        };
        let stack = if it.stackable() { 100 } else { 1 };
        let mut left = amount;
        let mut items = Vec::new();
        while left > 0 {
            let count = left.min(stack);
            items.push(self.items.insert(Item::from_item_type(&it, count)));
            left -= count;
        }
        if let Some(&cid) = self.player_by_guid.get(&guid) {
            for item in items {
                self.place_in_inbox(cid, item);
            }
            return;
        }
        self.queue_offline_inbox(guid, items);
    }

    pub(crate) fn player_browse_market(&mut self, cid: CreatureId, request: u16) {
        if !self.market.inside.contains(&cid) {
            return;
        }
        let Some(guid) = self.creatures.player(cid).map(|p| p.guid) else {
            return;
        };
        let book = &self.market.book;
        let message = match request {
            MARKET_OWN_OFFERS => send_market_browse(
                request,
                &book.own_offers(guid, Side::Buy),
                &book.own_offers(guid, Side::Sell),
            ),
            MARKET_OWN_HISTORY => send_market_browse(
                request,
                &book.own_history(guid, Side::Buy),
                &book.own_history(guid, Side::Sell),
            ),
            _ => {
                let Some(ware) = self.market.wares.ware_of(request) else {
                    return;
                };
                self.send_market_offers(cid, ware);
                self.send_market_details(cid, ware);
                return;
            }
        };
        self.send_market(cid, message);
    }

    fn send_market_offers(&mut self, cid: CreatureId, ware: u16) {
        let book = &self.market.book;
        let message = send_market_browse(
            ware,
            &book.offers_for(ware, Side::Buy),
            &book.offers_for(ware, Side::Sell),
        );
        self.send_market(cid, message);
    }

    fn send_market_details(&mut self, cid: CreatureId, ware: u16) {
        let Some(it) = self.type_of_ware(ware) else {
            return;
        };
        let book = &self.market.book;
        let message = send_market_detail(
            ware,
            &details::lines(it),
            [
                &book.days_of(ware, Side::Buy),
                &book.days_of(ware, Side::Sell),
            ],
        );
        self.send_market(cid, message);
    }

    /// `Game::playerCreateMarketOffer`.
    pub(crate) fn player_create_market_offer(
        &mut self,
        cid: CreatureId,
        side: u8,
        item: u16,
        amount: u16,
        price: u32,
        anonymous: bool,
    ) {
        if !self.market.inside.contains(&cid) {
            return;
        }
        if self.config.market_needs_premium().unwrap_or(true) && !self.player_is_premium(cid) {
            self.player_leave_market(cid);
            self.send_market(cid, send_market_leave());
            return;
        }
        let ware = self.new_market_offer(cid, side, item, amount, price, anonymous);
        self.send_market_state(cid);
        if let Some(ware) = ware {
            self.send_market_offers(cid, ware);
        }
    }

    /// The offer's ware when it was made.
    fn new_market_offer(
        &mut self,
        cid: CreatureId,
        side: u8,
        item: u16,
        amount: u16,
        price: u32,
        anonymous: bool,
    ) -> Option<u16> {
        let side = Side::of(side.into())?;
        let ware = self.market.wares.ware_of(item)?;
        let most = if self.type_of_ware(ware)?.stackable() {
            MAX_AMOUNT
        } else {
            MAX_AMOUNT_SINGLE
        };
        if !(1..=most).contains(&amount) || !(1..=MAX_PRICE).contains(&price) {
            return None;
        }
        let p = self.creatures.player(cid)?;
        let offer = Offer {
            id: 0,
            owner: p.guid,
            owner_name: p.base.name.clone(),
            owner_account: p.account_id,
            side,
            ware,
            amount,
            price,
            created: unix_now(),
            anonymous,
        };
        let limit = self.config.market_offer_limit().unwrap_or(MAX_ACTIVE);
        if self.market.book.active(p.guid) >= limit.min(MAX_ACTIVE) {
            return None;
        }
        let total = offer.total(amount);
        let cost = match side {
            Side::Buy => total + fee(total),
            Side::Sell => fee(total),
        };
        let left = p.economy.balance.checked_sub(cost)?;
        if side == Side::Sell && !self.take_market_goods(cid, ware, amount) {
            return None;
        }
        if let Some(p) = self.creatures.player_mut(cid) {
            p.economy.balance = left;
        }
        let row = self.market.book.add(offer).row();
        let db = self.db.clone();
        crate::persistence::db_writer::submit(async move {
            if let Err(e) = MarketStore::new(&db).insert_offer(&row).await {
                tracing::error!(error = %e, ?row, "a Market offer was not written");
            }
        });
        self.save_after_market(cid);
        Some(ware)
    }

    /// `Game::playerCancelMarketOffer`.
    pub(crate) fn player_cancel_market_offer(&mut self, cid: CreatureId, ends: u32, counter: u16) {
        if !self.market.inside.contains(&cid) {
            return;
        }
        let guid = self.creatures.player(cid).map(|p| p.guid);
        let offer = self.market.book.find(ends, counter).cloned();
        if let Some(offer) = offer.filter(|o| Some(o.owner) == guid) {
            self.end_market_offer(&offer, MarketOfferState::Cancelled);
            self.save_after_market(cid);
            let gone = [self.market.book.wire_for_owner(&Offer {
                amount: 0,
                ..offer.clone()
            })];
            let message = match offer.side {
                Side::Buy => send_market_browse(MARKET_OWN_OFFERS, &gone, &[]),
                Side::Sell => send_market_browse(MARKET_OWN_OFFERS, &[], &gone),
            };
            self.send_market(cid, message);
        }
        self.send_market_state(cid);
    }

    /// Takes an offer away and gives its owner back what is left of it. The fee is lost.
    fn end_market_offer(&mut self, offer: &Offer, state: MarketOfferState) {
        self.market.book.take(offer.id, offer.amount);
        self.write_market_amount(offer.id, 0);
        match offer.side {
            Side::Buy => self.bank_credit(offer.owner, offer.total(offer.amount)),
            Side::Sell => self.deliver_market_goods(offer.owner, offer.ware, offer.amount),
        }
        self.remember_market_end(offer, offer.amount, state, None);
    }

    /// `Game::playerAcceptMarketOffer`.
    pub(crate) fn player_accept_market_offer(
        &mut self,
        cid: CreatureId,
        ends: u32,
        counter: u16,
        amount: u16,
    ) {
        if !self.market.inside.contains(&cid) {
            return;
        }
        let now = self.accept_market_offer(cid, ends, counter, amount);
        self.send_market_state(cid);
        if let Some(offer) = now {
            let changed = [self.market.book.wire_for_all(&offer)];
            let message = match offer.side {
                Side::Buy => send_market_browse(offer.ware, &changed, &[]),
                Side::Sell => send_market_browse(offer.ware, &[], &changed),
            };
            self.send_market(cid, message);
        }
    }

    /// The offer as it is afterwards, `None` when nothing was traded.
    fn accept_market_offer(
        &mut self,
        cid: CreatureId,
        ends: u32,
        counter: u16,
        amount: u16,
    ) -> Option<Offer> {
        let offer = self.market.book.find(ends, counter)?.clone();
        let p = self.creatures.player(cid)?;
        let guid = p.guid;
        if amount == 0 || amount > offer.amount || offer.owner_account == p.account_id {
            return None;
        }
        let total = offer.total(amount);
        match offer.side {
            Side::Buy => {
                if !self.take_market_goods(cid, offer.ware, amount) {
                    return None;
                }
                self.bank_credit(guid, total);
                self.deliver_market_goods(offer.owner, offer.ware, amount);
            }
            Side::Sell => {
                let left = p.economy.balance.checked_sub(total)?;
                if let Some(p) = self.creatures.player_mut(cid) {
                    p.economy.balance = left;
                }
                self.deliver_market_goods(guid, offer.ware, amount);
                self.bank_credit(offer.owner, total);
            }
        }
        let now = self.market.book.take(offer.id, amount)?;
        self.write_market_amount(now.id, now.amount);
        self.remember_market_end(&offer, amount, MarketOfferState::Accepted, Some(guid));
        self.save_after_market(cid);
        if let Some(&owner) = self.player_by_guid.get(&offer.owner) {
            self.save_after_market(owner);
        }
        Some(now)
    }

    /// Every minute: offers whose time is over go back to their owners.
    pub(crate) fn tick_market(&mut self) {
        if self.market.wares.is_empty() {
            return;
        }
        let now = unix_now();
        for offer in self.market.book.expired(now) {
            self.end_market_offer(&offer, MarketOfferState::Expired);
            if let Some(&owner) = self.player_by_guid.get(&offer.owner) {
                self.save_after_market(owner);
            }
        }
        self.market.book.forget_old(now);
        let creatures = &self.creatures;
        self.market.inside.retain(|&c| creatures.get(c).is_some());
    }

    fn write_market_amount(&self, id: u32, amount: u16) {
        let db = self.db.clone();
        crate::persistence::db_writer::submit(async move {
            if let Err(e) = MarketStore::new(&db).set_amount(id, amount).await {
                tracing::error!(error = %e, id, amount, "a Market offer was not written");
            }
        });
    }

    fn remember_market_end(
        &mut self,
        offer: &Offer,
        amount: u16,
        state: MarketOfferState,
        taker: Option<PlayerGuid>,
    ) {
        let rows: Vec<MarketHistoryRow> =
            self.market
                .book
                .ended(offer, amount, state, taker, unix_now());
        for row in rows.clone() {
            self.market.book.remember(row);
        }
        let db = self.db.clone();
        crate::persistence::db_writer::submit(async move {
            for row in rows {
                if let Err(e) = MarketStore::new(&db).append_history(&row).await {
                    tracing::error!(error = %e, ?row, "a Market history entry was not written");
                }
            }
        });
    }

    /// Money and goods are written with the offer they went into, so that a crash leaves
    /// neither twice.
    fn save_after_market(&mut self, cid: CreatureId) {
        match self.build_player_save_data(cid) {
            Ok(data) => self.queue_player_save(data, "market"),
            Err(e) => tracing::warn!(?e, ?cid, "no save after a Market deal"),
        }
    }
}

#[cfg(test)]
mod tests;
