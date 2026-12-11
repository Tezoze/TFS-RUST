//! Inserts for the operator analytics tables (`an_*`).
//!
//! Nothing in the game reads these tables; the dashboard does. Rows arrive in batches
//! from the analytics writer on the I/O pool, never from the game thread.
//!
//! 772 reference for what is recorded: `writer.c` `Log("game")` (logins with IP),
//! `Log("load")` (players online every 5 minutes), `Log("lag")`, `Log("netload")`.

use sqlx::{MySql, QueryBuilder};

use crate::error::Result;
use crate::pool::DbPool;

/// `an_login_history.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    Login,
    Logout,
}

impl SessionKind {
    fn code(self) -> u8 {
        match self {
            Self::Login => 0,
            Self::Logout => 1,
        }
    }
}

/// One `an_login_history` row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginHistoryRow {
    /// Unix seconds.
    pub time: i64,
    pub kind: SessionKind,
    pub account_id: u32,
    pub player_id: u32,
    /// IPv4 packed like `players.lastip`.
    pub ip: u32,
    pub level: i32,
    pub vocation: i32,
    pub client_os: u16,
    /// Logout rows: seconds since the matching login, when the writer saw it.
    pub session_secs: Option<u32>,
}

/// One `an_online_samples` row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnlineSampleRow {
    /// Unix seconds.
    pub time: i64,
    pub players: u32,
}

/// One `an_health_samples` row: one aggregation window of the game loop.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HealthSampleRow {
    /// Unix seconds at the end of the window.
    pub time: i64,
    pub window_secs: u32,
    pub players: u32,
    pub beats: u32,
    pub beat_lateness_ms_p50: u32,
    pub beat_lateness_ms_p99: u32,
    pub beat_lateness_ms_max: u32,
    pub beat_wall_ms_p99: u32,
    pub beat_wall_ms_max: u32,
    pub cmd_queue_depth_max: u32,
    pub cmd_age_ms_p99: u32,
    pub commands: u32,
    pub lua_callback_us_p99: u32,
    pub recv_bytes: u64,
    pub send_bytes: u64,
    pub events_dropped: u64,
}

/// One `an_gold_flows` row: gold an NPC or script gave to (+) or took from (-) a character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GoldFlowRow {
    /// Unix seconds.
    pub time: i64,
    pub account_id: u32,
    pub player_id: u32,
    pub amount: i64,
}

/// `an_item_transfers.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferKind {
    PlayerTrade,
}

impl TransferKind {
    fn code(self) -> u8 {
        match self {
            Self::PlayerTrade => 0,
        }
    }
}

/// One `an_item_transfers` row: one item (with what is inside it) changing owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemTransferRow {
    /// Unix seconds.
    pub time: i64,
    pub kind: TransferKind,
    pub from_account: u32,
    pub from_player: u32,
    pub to_account: u32,
    pub to_player: u32,
    pub item_type: u16,
    pub count: u32,
    /// Items inside, at any depth.
    pub contained_items: u32,
    /// Gold value of all coins in the item and inside it.
    pub coin_value: u64,
}

/// One `an_economy_samples` row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EconomySampleRow {
    /// Unix seconds at the end of the window.
    pub time: i64,
    /// Gold rolled into monster loot in the window.
    pub loot_gold: u64,
}

/// Insert gold given and taken rows in one statement. Empty input does nothing.
pub async fn insert_gold_flows(pool: &DbPool, rows: &[GoldFlowRow]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut qb = QueryBuilder::<MySql>::new(
        "INSERT INTO `an_gold_flows` (`time`, `account_id`, `player_id`, `amount`) ",
    );
    qb.push_values(rows, |mut b, r| {
        b.push_bind(r.time)
            .push_bind(r.account_id)
            .push_bind(r.player_id)
            .push_bind(r.amount);
    });
    qb.build().execute(pool.inner()).await?;
    Ok(())
}

/// Insert item transfer rows in one statement. Empty input does nothing.
pub async fn insert_item_transfers(pool: &DbPool, rows: &[ItemTransferRow]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut qb = QueryBuilder::<MySql>::new(
        "INSERT INTO `an_item_transfers` \
         (`time`, `kind`, `from_account`, `from_player`, `to_account`, `to_player`, \
          `item_type`, `count`, `contained_items`, `coin_value`) ",
    );
    qb.push_values(rows, |mut b, r| {
        b.push_bind(r.time)
            .push_bind(r.kind.code())
            .push_bind(r.from_account)
            .push_bind(r.from_player)
            .push_bind(r.to_account)
            .push_bind(r.to_player)
            .push_bind(r.item_type)
            .push_bind(r.count)
            .push_bind(r.contained_items)
            .push_bind(r.coin_value);
    });
    qb.build().execute(pool.inner()).await?;
    Ok(())
}

/// Insert economy samples. A second sample in the same second replaces the first.
pub async fn insert_economy_samples(pool: &DbPool, rows: &[EconomySampleRow]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut qb =
        QueryBuilder::<MySql>::new("REPLACE INTO `an_economy_samples` (`time`, `loot_gold`) ");
    qb.push_values(rows, |mut b, r| {
        b.push_bind(r.time).push_bind(r.loot_gold);
    });
    qb.build().execute(pool.inner()).await?;
    Ok(())
}

/// Insert login and logout rows in one statement. Empty input does nothing.
pub async fn insert_login_history(pool: &DbPool, rows: &[LoginHistoryRow]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut qb = QueryBuilder::<MySql>::new(
        "INSERT INTO `an_login_history` \
         (`time`, `kind`, `account_id`, `player_id`, `ip`, `level`, `vocation`, `client_os`, `session_secs`) ",
    );
    qb.push_values(rows, |mut b, r| {
        b.push_bind(r.time)
            .push_bind(r.kind.code())
            .push_bind(r.account_id)
            .push_bind(r.player_id)
            .push_bind(r.ip)
            .push_bind(r.level)
            .push_bind(r.vocation)
            .push_bind(r.client_os)
            .push_bind(r.session_secs);
    });
    qb.build().execute(pool.inner()).await?;
    Ok(())
}

/// Insert players-online samples. A second sample in the same second replaces the first.
pub async fn insert_online_samples(pool: &DbPool, rows: &[OnlineSampleRow]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut qb =
        QueryBuilder::<MySql>::new("REPLACE INTO `an_online_samples` (`time`, `players`) ");
    qb.push_values(rows, |mut b, r| {
        b.push_bind(r.time).push_bind(r.players);
    });
    qb.build().execute(pool.inner()).await?;
    Ok(())
}

/// Insert game-loop health samples. A second sample in the same second replaces the first.
pub async fn insert_health_samples(pool: &DbPool, rows: &[HealthSampleRow]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut qb = QueryBuilder::<MySql>::new(
        "REPLACE INTO `an_health_samples` \
         (`time`, `window_secs`, `players`, `beats`, `beat_lateness_ms_p50`, `beat_lateness_ms_p99`, \
          `beat_lateness_ms_max`, `beat_wall_ms_p99`, `beat_wall_ms_max`, `cmd_queue_depth_max`, \
          `cmd_age_ms_p99`, `commands`, `lua_callback_us_p99`, `recv_bytes`, `send_bytes`, `events_dropped`) ",
    );
    qb.push_values(rows, |mut b, r| {
        b.push_bind(r.time)
            .push_bind(r.window_secs)
            .push_bind(r.players)
            .push_bind(r.beats)
            .push_bind(r.beat_lateness_ms_p50)
            .push_bind(r.beat_lateness_ms_p99)
            .push_bind(r.beat_lateness_ms_max)
            .push_bind(r.beat_wall_ms_p99)
            .push_bind(r.beat_wall_ms_max)
            .push_bind(r.cmd_queue_depth_max)
            .push_bind(r.cmd_age_ms_p99)
            .push_bind(r.commands)
            .push_bind(r.lua_callback_us_p99)
            .push_bind(r.recv_bytes)
            .push_bind(r.send_bytes)
            .push_bind(r.events_dropped);
    });
    qb.build().execute(pool.inner()).await?;
    Ok(())
}
