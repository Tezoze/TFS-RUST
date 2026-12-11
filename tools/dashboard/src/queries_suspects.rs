//! Read-only SQL behind the Suspects page: one query per rule in [`crate::detect`].

use sqlx::Row;

use crate::detect::{
    FAILURES_BEFORE_LOGIN_MIN, LONG_SESSION_SECS, PACKET_PEAK_MIN, REFUSALS_MIN_MINUTES,
    REFUSALS_PER_MINUTE_MIN,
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
}

/// Accounts that cross any activity rule. `active_minutes_min` is the "around the clock" bar.
pub async fn activity_facts(
    db: &Db,
    since: i64,
    active_minutes_min: i64,
) -> Result<Vec<ActivityFacts>> {
    let rows = sqlx::query(
        "SELECT CAST(account_id AS SIGNED) AS account_id, \
                CAST(COUNT(DISTINCT time DIV 60) AS SIGNED) AS minutes, \
                CAST(MAX(walk_packets + use_packets + talk_packets + other_packets) AS SIGNED) \
                    AS peak, \
                CAST(SUM(refusals) AS SIGNED) AS refusals, \
                CAST(SUM(hotkey_uses_772) AS SIGNED) AS hotkeys \
         FROM an_player_activity WHERE time >= ? GROUP BY account_id \
         HAVING hotkeys > 0 OR peak >= ? OR minutes >= ? \
             OR (minutes >= ? AND refusals >= ? * minutes) \
         LIMIT 2000",
    )
    .bind(since)
    .bind(PACKET_PEAK_MIN)
    .bind(active_minutes_min)
    .bind(REFUSALS_MIN_MINUTES)
    .bind(REFUSALS_PER_MINUTE_MIN)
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
