//! The coins of the Store of 10.98: `account_coins` and `store_history`.
//!
//! The database is the only place that knows how many coins there are, so a web site may
//! change them while the game runs. Each change and its history entry are one transaction.

use sqlx::{MySql, Transaction};
use tfs_rust_common::store::{CoinBalance, CoinEntry, CoinEntryKind};

use crate::error::Result;
use crate::pool::DbPool;

/// What a payment or a gift came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoinOutcome {
    Done(CoinBalance),
    TooFew,
    /// The new name belongs to somebody.
    NameTaken,
    /// No such character, or one of the same account.
    NoReceiver,
}

pub struct CoinStore<'a> {
    pool: &'a DbPool,
}

impl<'a> CoinStore<'a> {
    pub fn new(pool: &'a DbPool) -> Self {
        Self { pool }
    }

    pub async fn balance(&self, account_id: i32) -> Result<CoinBalance> {
        let row: Option<(u64, u64)> = sqlx::query_as(
            "SELECT `coins`, `transferable` FROM `account_coins` WHERE `account_id` = ?",
        )
        .bind(account_id)
        .fetch_optional(self.pool.inner())
        .await?;
        let (coins, transferable) = row.unwrap_or_default();
        Ok(balance_of(coins, transferable))
    }

    /// Takes `price`, first of the coins that cannot be given away. With `rename` the
    /// character gets its new name in the same step.
    pub async fn pay(
        &self,
        account_id: i32,
        price: u64,
        description: &str,
        rename: Option<(u32, &str)>,
        now: u64,
    ) -> Result<CoinOutcome> {
        let mut tx = self.pool.inner().begin().await?;
        let (coins, transferable) = lock(&mut tx, account_id).await?;
        let from_coins = coins.min(price);
        let Some(transferable) = transferable.checked_sub(price - from_coins) else {
            return Ok(CoinOutcome::TooFew);
        };
        let coins = coins - from_coins;
        if let Some((player_id, name)) = rename {
            let taken: Option<(i32,)> =
                sqlx::query_as("SELECT `id` FROM `players` WHERE LOWER(`name`) = ? LIMIT 1")
                    .bind(name.to_ascii_lowercase())
                    .fetch_optional(&mut *tx)
                    .await?;
            if taken.is_some() {
                return Ok(CoinOutcome::NameTaken);
            }
            sqlx::query("UPDATE `players` SET `name` = ? WHERE `id` = ?")
                .bind(name)
                .bind(player_id)
                .execute(&mut *tx)
                .await?;
        }
        write(&mut tx, account_id, coins, transferable).await?;
        let kind = CoinEntryKind::None;
        remember(&mut tx, account_id, now, kind, negative(price), description).await?;
        tx.commit().await?;
        Ok(CoinOutcome::Done(balance_of(coins, transferable)))
    }

    /// Gives an account coins.
    pub async fn add(
        &self,
        account_id: i32,
        amount: u64,
        transferable: bool,
        kind: CoinEntryKind,
        description: &str,
        now: u64,
    ) -> Result<CoinBalance> {
        let mut tx = self.pool.inner().begin().await?;
        let (mut coins, mut free) = lock(&mut tx, account_id).await?;
        let pile = if transferable { &mut free } else { &mut coins };
        *pile = pile.saturating_add(amount);
        write(&mut tx, account_id, coins, free).await?;
        remember(
            &mut tx,
            account_id,
            now,
            kind,
            positive(amount),
            description,
        )
        .await?;
        tx.commit().await?;
        Ok(balance_of(coins, free))
    }

    /// Gives back what a purchase of this character cost, as coins for the Store only.
    pub async fn refund(
        &self,
        player_id: u32,
        amount: u64,
        description: &str,
        now: u64,
    ) -> Result<CoinBalance> {
        let (account_id,): (i32,) =
            sqlx::query_as("SELECT `account_id` FROM `players` WHERE `id` = ?")
                .bind(player_id)
                .fetch_one(self.pool.inner())
                .await?;
        self.add(
            account_id,
            amount,
            false,
            CoinEntryKind::Refund,
            description,
            now,
        )
        .await
    }

    /// Gives transferable coins to the account of another character. Answers with that
    /// character's id and stored name.
    pub async fn gift(
        &self,
        account_id: i32,
        from_name: &str,
        to_name: &str,
        amount: u64,
        now: u64,
    ) -> Result<(CoinOutcome, Option<(u32, String)>)> {
        let mut tx = self.pool.inner().begin().await?;
        let target: Option<(i32, i32, String)> = sqlx::query_as(
            "SELECT `id`, `account_id`, `name` FROM `players` \
             WHERE LOWER(`name`) = ? AND `deletion` = 0 LIMIT 1",
        )
        .bind(to_name.to_ascii_lowercase())
        .fetch_optional(&mut *tx)
        .await?;
        let Some((id, to_account, name)) = target.filter(|t| t.1 != account_id) else {
            return Ok((CoinOutcome::NoReceiver, None));
        };
        // Always in the same order, so that two gifts across cannot wait for each other.
        let (low, high) = (account_id.min(to_account), account_id.max(to_account));
        let first = lock(&mut tx, low).await?;
        let second = lock(&mut tx, high).await?;
        let (mine, theirs) = if low == account_id {
            (first, second)
        } else {
            (second, first)
        };
        let Some(left) = mine.1.checked_sub(amount) else {
            return Ok((CoinOutcome::TooFew, None));
        };
        write(&mut tx, account_id, mine.0, left).await?;
        write(
            &mut tx,
            to_account,
            theirs.0,
            theirs.1.saturating_add(amount),
        )
        .await?;
        let kind = CoinEntryKind::Gift;
        let sent = format!("Gift to {name}");
        remember(&mut tx, account_id, now, kind, negative(amount), &sent).await?;
        let got = format!("Gift from {from_name}");
        remember(&mut tx, to_account, now, kind, positive(amount), &got).await?;
        tx.commit().await?;
        let receiver = (u32::try_from(id).unwrap_or(0), name);
        Ok((CoinOutcome::Done(balance_of(mine.0, left)), Some(receiver)))
    }

    /// A page (from 0) of the history, newest first, and how many pages there are.
    pub async fn history(
        &self,
        account_id: i32,
        page: u64,
        per_page: u8,
    ) -> Result<(u64, Vec<CoinEntry>)> {
        let per_page = u64::from(per_page.max(1));
        let (count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM `store_history` WHERE `account_id` = ?")
                .bind(account_id)
                .fetch_one(self.pool.inner())
                .await?;
        let rows: Vec<(u64, u8, i64, String)> = sqlx::query_as(
            "SELECT `time`, `kind`, `amount`, `description` FROM `store_history` \
             WHERE `account_id` = ? ORDER BY `id` DESC LIMIT ? OFFSET ?",
        )
        .bind(account_id)
        .bind(per_page)
        .bind(page.saturating_mul(per_page).min(i64::MAX as u64))
        .fetch_all(self.pool.inner())
        .await?;
        let entries = rows
            .into_iter()
            .map(|(time, kind, amount, description)| CoinEntry {
                time,
                kind,
                amount,
                description,
            })
            .collect();
        Ok((
            u64::try_from(count).unwrap_or(0).div_ceil(per_page),
            entries,
        ))
    }
}

fn balance_of(coins: u64, transferable: u64) -> CoinBalance {
    CoinBalance {
        total: coins.saturating_add(transferable),
        transferable,
    }
}

fn positive(amount: u64) -> i64 {
    i64::try_from(amount).unwrap_or(i64::MAX)
}

fn negative(amount: u64) -> i64 {
    -positive(amount)
}

/// The two piles of an account, held until the transaction ends.
async fn lock(tx: &mut Transaction<'_, MySql>, account_id: i32) -> Result<(u64, u64)> {
    sqlx::query("INSERT IGNORE INTO `account_coins` (`account_id`) VALUES (?)")
        .bind(account_id)
        .execute(&mut **tx)
        .await?;
    Ok(sqlx::query_as(
        "SELECT `coins`, `transferable` FROM `account_coins` WHERE `account_id` = ? FOR UPDATE",
    )
    .bind(account_id)
    .fetch_one(&mut **tx)
    .await?)
}

async fn write(
    tx: &mut Transaction<'_, MySql>,
    account_id: i32,
    coins: u64,
    transferable: u64,
) -> Result<()> {
    sqlx::query(
        "UPDATE `account_coins` SET `coins` = ?, `transferable` = ? WHERE `account_id` = ?",
    )
    .bind(coins)
    .bind(transferable)
    .bind(account_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn remember(
    tx: &mut Transaction<'_, MySql>,
    account_id: i32,
    now: u64,
    kind: CoinEntryKind,
    amount: i64,
    description: &str,
) -> Result<()> {
    let description: String = description.chars().take(255).collect();
    sqlx::query(
        "INSERT INTO `store_history` (`account_id`, `time`, `kind`, `amount`, `description`) \
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(account_id)
    .bind(now)
    .bind(kind as u8)
    .bind(amount)
    .bind(description)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
