//! The Market's tables, `market_offers` and `market_history` (TFS `iomarket.cpp`).
//!
//! The game keeps the offers in memory and gives them their ids; this module reads them at the
//! start and writes each change.

use crate::error::Result;
use crate::pool::DbPool;
use sqlx::FromRow;

/// `market_history.state` (TFS `MarketOfferState_t`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MarketOfferState {
    Cancelled = 1,
    Expired = 2,
    /// Taken by somebody else: the owner's own entry.
    Accepted = 3,
    /// The entry of the one who took the offer.
    AcceptedByOther = 255,
}

/// `sale`: 0 for an offer to buy, 1 for one to sell.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct MarketOfferRow {
    pub id: u32,
    pub player_id: i32,
    pub sale: i8,
    pub itemtype: u16,
    pub amount: u16,
    pub created: u64,
    pub anonymous: i8,
    pub price: u32,
    pub name: String,
    pub account_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct MarketHistoryRow {
    pub player_id: i32,
    pub sale: i8,
    pub itemtype: u16,
    pub amount: u16,
    pub price: u32,
    pub expires_at: u64,
    pub inserted: u64,
    pub state: u8,
}

pub struct MarketStore<'a> {
    pool: &'a DbPool,
}

impl<'a> MarketStore<'a> {
    pub fn new(pool: &'a DbPool) -> Self {
        Self { pool }
    }

    pub async fn offers(&self) -> Result<Vec<MarketOfferRow>> {
        Ok(sqlx::query_as(
            "SELECT o.`id`, o.`player_id`, o.`sale`, o.`itemtype`, o.`amount`, o.`created`, \
             o.`anonymous`, o.`price`, p.`name`, p.`account_id` \
             FROM `market_offers` o JOIN `players` p ON p.`id` = o.`player_id` ORDER BY o.`id`",
        )
        .fetch_all(self.pool.inner())
        .await?)
    }

    /// What ended at `since` or later, oldest first.
    pub async fn history(&self, since: u64) -> Result<Vec<MarketHistoryRow>> {
        Ok(sqlx::query_as(
            "SELECT `player_id`, `sale`, `itemtype`, `amount`, `price`, `expires_at`, \
             `inserted`, `state` FROM `market_history` WHERE `inserted` >= ? ORDER BY `id`",
        )
        .bind(since)
        .fetch_all(self.pool.inner())
        .await?)
    }

    pub async fn insert_offer(&self, offer: &MarketOfferRow) -> Result<()> {
        sqlx::query(
            "INSERT INTO `market_offers` (`id`, `player_id`, `sale`, `itemtype`, `amount`, \
             `created`, `anonymous`, `price`) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(offer.id)
        .bind(offer.player_id)
        .bind(offer.sale)
        .bind(offer.itemtype)
        .bind(offer.amount)
        .bind(offer.created)
        .bind(offer.anonymous)
        .bind(offer.price)
        .execute(self.pool.inner())
        .await?;
        Ok(())
    }

    /// What is left of an offer; nothing left removes it.
    pub async fn set_amount(&self, offer_id: u32, amount: u16) -> Result<()> {
        if amount == 0 {
            sqlx::query("DELETE FROM `market_offers` WHERE `id` = ?")
                .bind(offer_id)
                .execute(self.pool.inner())
                .await?;
        } else {
            sqlx::query("UPDATE `market_offers` SET `amount` = ? WHERE `id` = ?")
                .bind(amount)
                .bind(offer_id)
                .execute(self.pool.inner())
                .await?;
        }
        Ok(())
    }

    pub async fn append_history(&self, row: &MarketHistoryRow) -> Result<()> {
        sqlx::query(
            "INSERT INTO `market_history` (`player_id`, `sale`, `itemtype`, `amount`, `price`, \
             `expires_at`, `inserted`, `state`) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(row.player_id)
        .bind(row.sale)
        .bind(row.itemtype)
        .bind(row.amount)
        .bind(row.price)
        .bind(row.expires_at)
        .bind(row.inserted)
        .bind(row.state)
        .execute(self.pool.inner())
        .await?;
        Ok(())
    }
}
