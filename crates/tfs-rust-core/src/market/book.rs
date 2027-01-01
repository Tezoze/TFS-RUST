//! What the Market knows: the open offers, what ended lately and what was paid each day.
//!
//! TFS asks the database for each of these; here the game thread keeps them, so an offer is
//! never taken twice and an answer needs no waiting. Every change is also written
//! (`market/mod.rs`).

use std::collections::{BTreeMap, HashMap};

use tfs_rust_common::PlayerGuid;
use tfs_rust_db::market::{MarketHistoryRow, MarketOfferRow, MarketOfferState};
use tfs_rust_net::outgoing_market::{MarketDayWire, MarketOfferWire};

pub(crate) const DAY: u64 = 86_400;
/// How long ended offers are shown and counted.
pub(crate) const HISTORY_DAYS: u64 = 30;
/// The most offers of one side in one answer: a full answer stays below 24 KB, the original
/// client's limit for a message.
const SHOWN_OFFERS: usize = 300;
const SHOWN_HISTORY: usize = 750;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(i8)]
pub(crate) enum Side {
    /// Somebody wants to buy.
    Buy = 0,
    Sell = 1,
}

impl Side {
    pub(crate) fn of(n: i64) -> Option<Self> {
        match n {
            0 => Some(Self::Buy),
            1 => Some(Self::Sell),
            _ => None,
        }
    }

    fn other(self) -> Self {
        match self {
            Self::Buy => Self::Sell,
            Self::Sell => Self::Buy,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Offer {
    pub id: u32,
    pub owner: PlayerGuid,
    pub owner_name: String,
    pub owner_account: u32,
    pub side: Side,
    pub ware: u16,
    pub amount: u16,
    pub price: u32,
    pub created: u64,
    pub anonymous: bool,
}

impl Offer {
    /// The client names an offer by when it ends and this number.
    pub(crate) fn counter(&self) -> u16 {
        (self.id & 0xFFFF) as u16
    }

    pub(crate) fn total(&self, amount: u16) -> u64 {
        u64::from(self.price) * u64::from(amount)
    }

    pub(crate) fn row(&self) -> MarketOfferRow {
        MarketOfferRow {
            id: self.id,
            player_id: self.owner.get() as i32,
            sale: self.side as i8,
            itemtype: self.ware,
            amount: self.amount,
            created: self.created,
            anonymous: i8::from(self.anonymous),
            price: self.price,
            name: self.owner_name.clone(),
            account_id: self.owner_account as i32,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Book {
    /// By id, which is also by age.
    offers: BTreeMap<u32, Offer>,
    last_id: u32,
    /// Oldest first.
    history: HashMap<PlayerGuid, Vec<MarketHistoryRow>>,
    /// By ware and side, then by day.
    days: HashMap<(u16, Side), BTreeMap<u64, MarketDayWire>>,
    /// Seconds an offer stays.
    pub(crate) duration: u64,
}

fn seconds32(at: u64) -> u32 {
    u32::try_from(at).unwrap_or(u32::MAX)
}

impl Book {
    pub(crate) fn load(
        duration: u64,
        offers: Vec<MarketOfferRow>,
        history: Vec<MarketHistoryRow>,
    ) -> Self {
        let mut book = Self {
            duration,
            ..Self::default()
        };
        for row in offers {
            let Some(side) = Side::of(row.sale.into()) else {
                tracing::warn!(id = row.id, "Market offer of an unknown kind left out");
                continue;
            };
            book.last_id = book.last_id.max(row.id);
            book.offers.insert(
                row.id,
                Offer {
                    id: row.id,
                    owner: PlayerGuid::new(row.player_id as u32),
                    owner_name: row.name,
                    owner_account: row.account_id as u32,
                    side,
                    ware: row.itemtype,
                    amount: row.amount,
                    price: row.price,
                    created: row.created,
                    anonymous: row.anonymous != 0,
                },
            );
        }
        for row in history {
            book.remember(row);
        }
        book
    }

    /// Adds an offer under a new id.
    pub(crate) fn add(&mut self, mut offer: Offer) -> &Offer {
        self.last_id += 1;
        offer.id = self.last_id;
        self.offers.entry(offer.id).or_insert(offer)
    }

    pub(crate) fn find(&self, ends: u32, counter: u16) -> Option<&Offer> {
        self.offers
            .values()
            .find(|o| o.counter() == counter && self.ends(o) == ends)
    }

    pub(crate) fn ends(&self, offer: &Offer) -> u32 {
        seconds32(offer.created + self.duration)
    }

    /// Takes `amount` off an offer and returns how it is now; at 0 it is gone.
    pub(crate) fn take(&mut self, id: u32, amount: u16) -> Option<Offer> {
        let offer = self.offers.get_mut(&id)?;
        offer.amount = offer.amount.saturating_sub(amount);
        let now = offer.clone();
        if now.amount == 0 {
            self.offers.remove(&id);
        }
        Some(now)
    }

    /// The offers whose time is over.
    pub(crate) fn expired(&self, now: u64) -> Vec<Offer> {
        self.offers
            .values()
            .filter(|o| o.created + self.duration <= now)
            .cloned()
            .collect()
    }

    pub(crate) fn active(&self, owner: PlayerGuid) -> usize {
        self.offers.values().filter(|o| o.owner == owner).count()
    }

    /// The rows of an offer's end, for `amount` pieces: one for the owner and, when another
    /// character took it, one for that one.
    pub(crate) fn ended(
        &self,
        offer: &Offer,
        amount: u16,
        state: MarketOfferState,
        taker: Option<PlayerGuid>,
        now: u64,
    ) -> Vec<MarketHistoryRow> {
        let row = |player: PlayerGuid, side: Side, state: MarketOfferState| MarketHistoryRow {
            player_id: player.get() as i32,
            sale: side as i8,
            itemtype: offer.ware,
            amount,
            price: offer.price,
            expires_at: offer.created + self.duration,
            inserted: now,
            state: state as u8,
        };
        let mut rows = vec![row(offer.owner, offer.side, state)];
        if let Some(taker) = taker {
            rows.push(row(
                taker,
                offer.side.other(),
                MarketOfferState::AcceptedByOther,
            ));
        }
        rows
    }

    pub(crate) fn remember(&mut self, row: MarketHistoryRow) {
        if row.state == MarketOfferState::Accepted as u8
            && let Some(side) = Side::of(row.sale.into())
        {
            let day = self
                .days
                .entry((row.itemtype, side))
                .or_default()
                .entry(row.inserted / DAY)
                .or_default();
            day.lowest = if day.transactions == 0 {
                row.price
            } else {
                day.lowest.min(row.price)
            };
            day.transactions += 1;
            day.total = day.total.saturating_add(row.price);
            day.highest = day.highest.max(row.price);
        }
        self.history
            .entry(PlayerGuid::new(row.player_id as u32))
            .or_default()
            .push(row);
    }

    /// Drops what is older than [`HISTORY_DAYS`]. The database keeps it.
    pub(crate) fn forget_old(&mut self, now: u64) {
        let since = now.saturating_sub(HISTORY_DAYS * DAY);
        self.history.retain(|_, rows| {
            rows.retain(|r| r.inserted >= since);
            !rows.is_empty()
        });
        self.days.retain(|_, days| {
            days.retain(|&day, _| day >= since / DAY);
            !days.is_empty()
        });
    }

    pub(crate) fn days_of(&self, ware: u16, side: Side) -> Vec<MarketDayWire> {
        self.days
            .get(&(ware, side))
            .map_or_default(|days| days.values().copied().collect())
    }

    /// The offers for a ware, the best price first.
    pub(crate) fn offers_for(&self, ware: u16, side: Side) -> Vec<MarketOfferWire> {
        let mut found: Vec<&Offer> = self
            .offers
            .values()
            .filter(|o| o.ware == ware && o.side == side)
            .collect();
        match side {
            Side::Buy => found.sort_by_key(|o| std::cmp::Reverse(o.price)),
            Side::Sell => found.sort_by_key(|o| o.price),
        }
        found
            .into_iter()
            .take(SHOWN_OFFERS)
            .map(|o| self.wire_for_all(o))
            .collect()
    }

    pub(crate) fn wire_for_all(&self, offer: &Offer) -> MarketOfferWire {
        MarketOfferWire {
            player_name: Some(if offer.anonymous {
                "Anonymous".into()
            } else {
                offer.owner_name.clone()
            }),
            ..self.wire(offer)
        }
    }

    pub(crate) fn wire_for_owner(&self, offer: &Offer) -> MarketOfferWire {
        MarketOfferWire {
            item: Some(offer.ware),
            ..self.wire(offer)
        }
    }

    fn wire(&self, offer: &Offer) -> MarketOfferWire {
        MarketOfferWire {
            ends: self.ends(offer),
            counter: offer.counter(),
            amount: offer.amount,
            price: offer.price,
            ..MarketOfferWire::default()
        }
    }

    pub(crate) fn own_offers(&self, owner: PlayerGuid, side: Side) -> Vec<MarketOfferWire> {
        self.offers
            .values()
            .filter(|o| o.owner == owner && o.side == side)
            .map(|o| self.wire_for_owner(o))
            .collect()
    }

    /// The newest first. Ended offers have no number of their own any more, so those that
    /// ended in the same second are counted.
    pub(crate) fn own_history(&self, owner: PlayerGuid, side: Side) -> Vec<MarketOfferWire> {
        let mut counters: HashMap<u32, u16> = HashMap::new();
        self.history
            .get(&owner)
            .into_iter()
            .flatten()
            .rev()
            .filter(|r| r.sale == side as i8)
            .take(SHOWN_HISTORY)
            .map(|r| {
                let ends = seconds32(r.expires_at);
                let counter = counters.entry(ends).or_default();
                *counter += 1;
                MarketOfferWire {
                    ends,
                    counter: *counter - 1,
                    item: Some(r.itemtype),
                    amount: r.amount,
                    price: r.price,
                    player_name: None,
                    // The client knows only "accepted", whoever took it.
                    state: Some(if r.state == MarketOfferState::AcceptedByOther as u8 {
                        MarketOfferState::Accepted as u8
                    } else {
                        r.state
                    }),
                }
            })
            .collect()
    }
}
