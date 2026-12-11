//! Read-only SQL behind the Suspects page: one query per rule in [`crate::detect`].

use sqlx::Row;

use crate::detect::{
    EVEN_SPREAD_PERCENT_MAX, EVEN_TALK_GAPS_MIN, EVEN_USE_GAPS_PER_MINUTE_MIN,
    EVEN_USE_MINUTES_MIN, FAILURES_BEFORE_LOGIN_MIN, LONG_SESSION_SECS, PACKET_PEAK_MIN,
    REFUSALS_MIN_MINUTES, REFUSALS_PER_MINUTE_MIN,
};
use crate::queries::Db;

type Result<T> = std::result::Result<T, sqlx::Error>;

/// What the per-minute client activity says about one account in the range.
pub struct ActivityFacts {
    pub account_id: i64,
    pub active_minutes: i64,
    pub peak_minute: i64,
    pub refusals: i64,
    pub hotkey_uses_772: i64,
    /// Minutes whose item uses were evenly spaced.
    pub even_use_minutes: i64,
    pub talk_gaps: i64,
    pub talk_gap_sum_ms: f64,
    pub talk_gap_sumsq_ms: f64,
}

/// Accounts that cross any activity rule. A minute's item uses count as evenly spaced
/// when it has enough gaps and n * sumsq <= (1 + c^2) * sum^2, which says their spread
/// is at most the share c of their mean.
const ACTIVITY_FACTS_SQL: &str = "SELECT CAST(account_id AS SIGNED) AS account_id, \
        CAST(COUNT(DISTINCT time DIV 60) AS SIGNED) AS minutes, \
        CAST(MAX(walk_packets + use_packets + talk_packets + other_packets) AS SIGNED) AS peak, \
        CAST(SUM(refusals) AS SIGNED) AS refusals, \
        CAST(SUM(hotkey_uses_772) AS SIGNED) AS hotkeys, \
        CAST(COALESCE(SUM(use_gaps >= ? AND use_gap_sum_ms > 0 \
            AND use_gaps * CAST(use_gap_sumsq_ms AS DOUBLE) \
                <= ? * POW(CAST(use_gap_sum_ms AS DOUBLE), 2)), 0) AS SIGNED) AS even_minutes, \
        CAST(SUM(talk_gaps) AS SIGNED) AS talk_gaps, \
        CAST(SUM(talk_gap_sum_ms) AS DOUBLE) AS talk_sum, \
        CAST(SUM(talk_gap_sumsq_ms) AS DOUBLE) AS talk_sumsq \
     FROM an_player_activity WHERE time >= ? GROUP BY account_id \
     HAVING hotkeys > 0 OR peak >= ? OR minutes >= ? \
         OR (minutes >= ? AND refusals >= ? * minutes) \
         OR even_minutes >= ? OR talk_gaps >= ? \
     LIMIT 5000";

/// `1 + c^2` for the evenly-spaced test, with c the allowed spread as a share of the mean.
pub fn even_spread_factor() -> f64 {
    1.0 + (EVEN_SPREAD_PERCENT_MAX / 100.0).powi(2)
}

/// `active_minutes_min` is the "around the clock" bar.
pub async fn activity_facts(
    db: &Db,
    since: i64,
    active_minutes_min: i64,
) -> Result<Vec<ActivityFacts>> {
    let rows = sqlx::query(ACTIVITY_FACTS_SQL)
        .bind(EVEN_USE_GAPS_PER_MINUTE_MIN)
        .bind(even_spread_factor())
        .bind(since)
        .bind(PACKET_PEAK_MIN)
        .bind(active_minutes_min)
        .bind(REFUSALS_MIN_MINUTES)
        .bind(REFUSALS_PER_MINUTE_MIN)
        .bind(EVEN_USE_MINUTES_MIN)
        .bind(EVEN_TALK_GAPS_MIN)
        .fetch_all(db)
        .await?;
    Ok(rows
        .iter()
        .map(|r| ActivityFacts {
            account_id: r.get("account_id"),
            active_minutes: r.get("minutes"),
            peak_minute: r.get("peak"),
            refusals: r.get("refusals"),
            hotkey_uses_772: r.get("hotkeys"),
            even_use_minutes: r.get("even_minutes"),
            talk_gaps: r.get("talk_gaps"),
            talk_gap_sum_ms: r.get("talk_sum"),
            talk_gap_sumsq_ms: r.get("talk_sumsq"),
        })
        .collect())
}

/// Accounts with a session of [`LONG_SESSION_SECS`] or more: `(account, longest seconds)`.
pub async fn long_sessions(db: &Db, since: i64) -> Result<Vec<(i64, i64)>> {
    let rows = sqlx::query(
        "SELECT CAST(account_id AS SIGNED) AS account_id, \
                CAST(MAX(session_secs) AS SIGNED) AS longest \
         FROM an_login_history WHERE time >= ? AND kind = 1 AND session_secs >= ? \
         GROUP BY account_id LIMIT 2000",
    )
    .bind(since)
    .bind(LONG_SESSION_SECS)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get("account_id"), r.get("longest")))
        .collect())
}

/// What one account handed another in trades, with what came back.
pub struct PairFlow {
    pub from_account: i64,
    pub to_account: i64,
    pub gold_sent: i64,
    pub gold_back: i64,
    pub items_back: i64,
    /// Both accounts logged in from one address in the range.
    pub same_address: bool,
}

/// Every pair of accounts that traded in the range, one row per direction.
pub async fn pair_flows(db: &Db, since: i64) -> Result<Vec<PairFlow>> {
    let rows = sqlx::query(
        "SELECT CAST(a.from_account AS SIGNED) AS from_account, \
                CAST(a.to_account AS SIGNED) AS to_account, \
                CAST(a.coins AS SIGNED) AS gold_sent, \
                CAST(COALESCE(b.coins, 0) AS SIGNED) AS gold_back, \
                CAST(COALESCE(b.items, 0) AS SIGNED) AS items_back, \
                EXISTS (SELECT 1 FROM an_login_history h1 \
                        JOIN an_login_history h2 ON h2.ip = h1.ip \
                        WHERE h1.account_id = a.from_account AND h1.kind = 0 AND h1.time >= ? \
                          AND h1.ip <> 0 \
                          AND h2.account_id = a.to_account AND h2.kind = 0 AND h2.time >= ?) \
                    AS same_address \
         FROM (SELECT from_account, to_account, SUM(coin_value) AS coins \
               FROM an_item_transfers WHERE time >= ? AND from_account <> to_account \
               GROUP BY from_account, to_account) a \
         LEFT JOIN (SELECT from_account, to_account, SUM(coin_value) AS coins, \
                           SUM(IF(coin_value = 0, 1 + contained_items, contained_items)) AS items \
                    FROM an_item_transfers WHERE time >= ? AND from_account <> to_account \
                    GROUP BY from_account, to_account) b \
           ON b.from_account = a.to_account AND b.to_account = a.from_account \
         ORDER BY a.coins DESC LIMIT 5000",
    )
    .bind(since)
    .bind(since)
    .bind(since)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| PairFlow {
            from_account: r.get("from_account"),
            to_account: r.get("to_account"),
            gold_sent: r.get("gold_sent"),
            gold_back: r.get("gold_back"),
            items_back: r.get("items_back"),
            same_address: r.get::<i64, _>("same_address") != 0,
        })
        .collect())
}

/// A login that followed failed tries from the same address.
pub struct LoginAfterFailures {
    pub account_id: i64,
    pub ip: u32,
    pub failures: i64,
    pub first_login: i64,
}

pub async fn logins_after_failures(db: &Db, since: i64) -> Result<Vec<LoginAfterFailures>> {
    let rows = sqlx::query(
        "SELECT CAST(h.account_id AS SIGNED) AS account_id, h.ip AS ip, \
                CAST(COUNT(DISTINCT f.id) AS SIGNED) AS failures, \
                CAST(MIN(h.time) AS SIGNED) AS first_login \
         FROM an_login_history h \
         JOIN an_login_failures f ON f.account_number = h.account_id AND f.ip = h.ip \
              AND f.time < h.time AND f.time >= h.time - 86400 \
         WHERE h.kind = 0 AND h.time >= ? AND h.ip <> 0 \
         GROUP BY h.account_id, h.ip HAVING failures >= ? LIMIT 2000",
    )
    .bind(since)
    .bind(FAILURES_BEFORE_LOGIN_MIN)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| LoginAfterFailures {
            account_id: r.get("account_id"),
            ip: r.get("ip"),
            failures: r.get("failures"),
            first_login: r.get("first_login"),
        })
        .collect())
}

/// Character names per account, highest level first, for the accounts given.
pub async fn character_names(db: &Db, accounts: &[i64]) -> Result<Vec<(i64, String)>> {
    if accounts.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb = sqlx::QueryBuilder::<sqlx::MySql>::new(
        "SELECT CAST(account_id AS SIGNED) AS account_id, name FROM players WHERE account_id IN (",
    );
    let mut list = qb.separated(", ");
    for id in accounts {
        list.push_bind(*id);
    }
    qb.push(") ORDER BY account_id, level DESC, name");
    let rows = qb.build().fetch_all(db).await?;
    Ok(rows
        .iter()
        .map(|r| (r.get("account_id"), r.get("name")))
        .collect())
}
