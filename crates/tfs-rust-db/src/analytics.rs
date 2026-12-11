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

/// One `an_login_failures` row: a refused login on the login or game port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginFailureRow {
    /// Unix seconds.
    pub time: i64,
    /// IPv4 packed like `players.lastip`; 0 when the peer is not IPv4.
    pub ip: u32,
    /// 0 when the client sent an account name.
    pub account_number: u32,
}

/// One `an_player_activity` row: what one character's client sent in one minute.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlayerActivityRow {
    /// Unix seconds at the end of the minute.
    pub time: i64,
    pub account_id: u32,
    pub player_id: u32,
    pub walk_packets: u32,
    pub use_packets: u32,
    pub talk_packets: u32,
    pub other_packets: u32,
    /// Requests the server answered with a cancel message.
    pub refusals: u32,
    /// Hotkey-style item uses from a client version that has no hotkeys.
    pub hotkey_uses_772: u32,
    /// Where the character stood when the minute ended.
    pub pos_x: u16,
    pub pos_y: u16,
    pub pos_z: u8,
    /// Spacing between item-use packets.
    pub use_gaps: GapSummary,
    /// Spacing between talk packets (spells are talk).
    pub talk_gaps: GapSummary,
    /// Experience from kills in this minute.
    pub exp_gained: u64,
    /// Level when the minute ended.
    pub level: i32,
}

/// The gaps between one kind of packet from one client in one minute, in milliseconds.
/// Count, sum and sum of squares are enough to work out the mean and the spread later.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GapSummary {
    pub count: u32,
    pub sum_ms: u64,
    pub sumsq_ms: u64,
    /// Shortest gap; 0 when `count` is 0.
    pub min_ms: u32,
}

/// Longest command text an `an_gm_commands` row keeps.
pub const GM_COMMAND_MAX: usize = 96;

/// One `an_gm_commands` row. The text is a fixed buffer so the row stays `Copy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GmCommandRow {
    /// Unix seconds.
    pub time: i64,
    pub account_id: u32,
    pub player_id: u32,
    pub group_id: u16,
    text: [u8; GM_COMMAND_MAX],
    len: u8,
}

impl GmCommandRow {
    /// `command` is cut at [`GM_COMMAND_MAX`] bytes, on a character boundary.
    pub fn new(time: i64, account_id: u32, player_id: u32, group_id: u16, command: &str) -> Self {
        let mut end = command.len().min(GM_COMMAND_MAX);
        while !command.is_char_boundary(end) {
            end -= 1;
        }
        let mut text = [0u8; GM_COMMAND_MAX];
        text[..end].copy_from_slice(&command.as_bytes()[..end]);
        Self {
            time,
            account_id,
            player_id,
            group_id,
            text,
            len: end as u8,
        }
    }

    pub fn command(&self) -> &str {
        std::str::from_utf8(&self.text[..usize::from(self.len)]).unwrap_or("")
    }
}

/// Insert failed login rows in one statement. Empty input does nothing.
pub async fn insert_login_failures(pool: &DbPool, rows: &[LoginFailureRow]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut qb = QueryBuilder::<MySql>::new(
        "INSERT INTO `an_login_failures` (`time`, `ip`, `account_number`) ",
    );
    qb.push_values(rows, |mut b, r| {
        b.push_bind(r.time)
            .push_bind(r.ip)
            .push_bind(r.account_number);
    });
    qb.build().execute(pool.inner()).await?;
    Ok(())
}

/// Insert per-minute player activity rows in one statement. Empty input does nothing.
pub async fn insert_player_activity(pool: &DbPool, rows: &[PlayerActivityRow]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut qb = QueryBuilder::<MySql>::new(
        "INSERT INTO `an_player_activity` \
         (`time`, `account_id`, `player_id`, `walk_packets`, `use_packets`, `talk_packets`, \
          `other_packets`, `refusals`, `hotkey_uses_772`, `pos_x`, `pos_y`, `pos_z`, \
          `use_gaps`, `use_gap_sum_ms`, `use_gap_sumsq_ms`, `use_gap_min_ms`, \
          `talk_gaps`, `talk_gap_sum_ms`, `talk_gap_sumsq_ms`, `talk_gap_min_ms`, \
          `exp_gained`, `level`) ",
    );
    qb.push_values(rows, |mut b, r| {
        b.push_bind(r.time)
            .push_bind(r.account_id)
            .push_bind(r.player_id)
            .push_bind(r.walk_packets)
            .push_bind(r.use_packets)
            .push_bind(r.talk_packets)
            .push_bind(r.other_packets)
            .push_bind(r.refusals)
            .push_bind(r.hotkey_uses_772)
            .push_bind(r.pos_x)
            .push_bind(r.pos_y)
            .push_bind(r.pos_z)
            .push_bind(r.use_gaps.count)
            .push_bind(r.use_gaps.sum_ms)
            .push_bind(r.use_gaps.sumsq_ms)
            .push_bind(r.use_gaps.min_ms)
            .push_bind(r.talk_gaps.count)
            .push_bind(r.talk_gaps.sum_ms)
            .push_bind(r.talk_gaps.sumsq_ms)
            .push_bind(r.talk_gaps.min_ms)
            .push_bind(r.exp_gained)
            .push_bind(r.level);
    });
    qb.build().execute(pool.inner()).await?;
    Ok(())
}

/// Insert gamemaster command rows in one statement. Empty input does nothing.
pub async fn insert_gm_commands(pool: &DbPool, rows: &[GmCommandRow]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut qb = QueryBuilder::<MySql>::new(
        "INSERT INTO `an_gm_commands` (`time`, `account_id`, `player_id`, `group_id`, `command`) ",
    );
    qb.push_values(rows, |mut b, r| {
        b.push_bind(r.time)
            .push_bind(r.account_id)
            .push_bind(r.player_id)
            .push_bind(r.group_id)
            .push_bind(r.command().to_string());
    });
    qb.build().execute(pool.inner()).await?;
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gm_command_is_kept_whole_or_cut_on_a_character_boundary() {
        let short = GmCommandRow::new(1, 2, 3, 4, "/i 3031, 100");
        assert_eq!(short.command(), "/i 3031, 100");
        let long = "é".repeat(60);
        let cut = GmCommandRow::new(1, 2, 3, 4, &long);
        assert_eq!(cut.command().len(), GM_COMMAND_MAX);
        assert_eq!(cut.command(), "é".repeat(48));
        let odd = format!("x{long}");
        assert_eq!(GmCommandRow::new(1, 2, 3, 4, &odd).command().len(), 95);
    }
}

/// A raw analytics table the game server prunes by age. Each has an indexed `time`
/// column in unix seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrunedTable {
    PlayerActivity,
    HealthSamples,
    LoginFailures,
    LoginHistory,
    OnlineSamples,
    GoldFlows,
    ItemTransfers,
    EconomySamples,
}

impl PrunedTable {
    pub const fn name(self) -> &'static str {
        match self {
            Self::PlayerActivity => "an_player_activity",
            Self::HealthSamples => "an_health_samples",
            Self::LoginFailures => "an_login_failures",
            Self::LoginHistory => "an_login_history",
            Self::OnlineSamples => "an_online_samples",
            Self::GoldFlows => "an_gold_flows",
            Self::ItemTransfers => "an_item_transfers",
            Self::EconomySamples => "an_economy_samples",
        }
    }

    const fn delete_sql(self) -> &'static str {
        match self {
            Self::PlayerActivity => "DELETE FROM `an_player_activity` WHERE `time` < ? LIMIT ?",
            Self::HealthSamples => "DELETE FROM `an_health_samples` WHERE `time` < ? LIMIT ?",
            Self::LoginFailures => "DELETE FROM `an_login_failures` WHERE `time` < ? LIMIT ?",
            Self::LoginHistory => "DELETE FROM `an_login_history` WHERE `time` < ? LIMIT ?",
            Self::OnlineSamples => "DELETE FROM `an_online_samples` WHERE `time` < ? LIMIT ?",
            Self::GoldFlows => "DELETE FROM `an_gold_flows` WHERE `time` < ? LIMIT ?",
            Self::ItemTransfers => "DELETE FROM `an_item_transfers` WHERE `time` < ? LIMIT ?",
            Self::EconomySamples => "DELETE FROM `an_economy_samples` WHERE `time` < ? LIMIT ?",
        }
    }
}

/// Delete at most `limit` rows of `table` older than `cutoff` (unix seconds) and return
/// how many went. Callers loop in small chunks so no delete holds locks for long.
pub async fn prune_older_than(
    pool: &DbPool,
    table: PrunedTable,
    cutoff: i64,
    limit: u32,
) -> Result<u64> {
    let done = sqlx::query(table.delete_sql())
        .bind(cutoff)
        .bind(limit)
        .execute(pool.inner())
        .await?;
    Ok(done.rows_affected())
}
