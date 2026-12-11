//! Read-only SQL for the Security, Client activity and GM log pages.

use sqlx::Row;

use crate::queries::Db;

type Result<T> = std::result::Result<T, sqlx::Error>;

pub struct FailureTotals {
    pub failures: i64,
    pub ips: i64,
    pub accounts: i64,
}

pub async fn failure_totals_since(db: &Db, since: i64) -> Result<FailureTotals> {
    let r = sqlx::query(
        "SELECT CAST(COUNT(*) AS SIGNED) AS n, CAST(COUNT(DISTINCT ip) AS SIGNED) AS ips, \
                CAST(COUNT(DISTINCT account_number) AS SIGNED) AS accounts \
         FROM an_login_failures WHERE time >= ?",
    )
    .bind(since)
    .fetch_one(db)
    .await?;
    Ok(FailureTotals {
        failures: r.get("n"),
        ips: r.get("ips"),
        accounts: r.get("accounts"),
    })
}

/// Failed logins per bucket: `(time, failures)`.
pub async fn failure_series(db: &Db, since: i64, bucket: i64) -> Result<Vec<(i64, i64)>> {
    let rows = sqlx::query(
        "SELECT CAST((time DIV ?) * ? AS SIGNED) AS t, CAST(COUNT(*) AS SIGNED) AS n \
         FROM an_login_failures WHERE time >= ? GROUP BY t ORDER BY t",
    )
    .bind(bucket)
    .bind(bucket)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows.iter().map(|r| (r.get("t"), r.get("n"))).collect())
}

pub struct FailingIp {
    pub ip: u32,
    pub failures: i64,
    pub accounts_tried: i64,
    pub last: i64,
}

/// Addresses with the most failed logins.
pub async fn top_failing_ips(db: &Db, since: i64, limit: i64) -> Result<Vec<FailingIp>> {
    let rows = sqlx::query(
        "SELECT ip, CAST(COUNT(*) AS SIGNED) AS n, \
                CAST(COUNT(DISTINCT account_number) AS SIGNED) AS accounts, \
                CAST(MAX(time) AS SIGNED) AS last \
         FROM an_login_failures WHERE time >= ? GROUP BY ip ORDER BY n DESC, last DESC LIMIT ?",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| FailingIp {
            ip: r.get("ip"),
            failures: r.get("n"),
            accounts_tried: r.get("accounts"),
            last: r.get("last"),
        })
        .collect())
}

pub struct TargetedAccount {
    pub account_number: i64,
    pub failures: i64,
    pub ips: i64,
    pub last: i64,
}

/// Account numbers with the most failed logins (name logins have no number and are left out).
pub async fn top_targeted_accounts(
    db: &Db,
    since: i64,
    limit: i64,
) -> Result<Vec<TargetedAccount>> {
    let rows = sqlx::query(
        "SELECT CAST(account_number AS SIGNED) AS account, CAST(COUNT(*) AS SIGNED) AS n, \
                CAST(COUNT(DISTINCT ip) AS SIGNED) AS ips, CAST(MAX(time) AS SIGNED) AS last \
         FROM an_login_failures WHERE time >= ? AND account_number <> 0 \
         GROUP BY account_number ORDER BY n DESC, last DESC LIMIT ?",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| TargetedAccount {
            account_number: r.get("account"),
            failures: r.get("n"),
            ips: r.get("ips"),
            last: r.get("last"),
        })
        .collect())
}

pub struct SharedIp {
    pub ip: u32,
    pub accounts: i64,
    pub characters: i64,
    /// Comma-separated account ids, lowest first (the database cuts a very long list).
    pub account_list: String,
    pub last: i64,
}

/// Addresses more than one account logged in from.
pub async fn shared_ips(db: &Db, since: i64, limit: i64) -> Result<Vec<SharedIp>> {
    let rows = sqlx::query(
        "SELECT ip, CAST(COUNT(DISTINCT account_id) AS SIGNED) AS accounts, \
                CAST(COUNT(DISTINCT player_id) AS SIGNED) AS characters, \
                CAST(GROUP_CONCAT(DISTINCT account_id ORDER BY account_id SEPARATOR ',') AS CHAR) \
                    AS list, \
                CAST(MAX(time) AS SIGNED) AS last \
         FROM an_login_history WHERE time >= ? AND kind = 0 AND ip <> 0 \
         GROUP BY ip HAVING COUNT(DISTINCT account_id) > 1 \
         ORDER BY accounts DESC, last DESC LIMIT ?",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| SharedIp {
            ip: r.get("ip"),
            accounts: r.get("accounts"),
            characters: r.get("characters"),
            account_list: r.get::<Option<String>, _>("list").unwrap_or_default(),
            last: r.get("last"),
        })
        .collect())
}

pub struct RovingAccount {
    pub account_id: i64,
    pub ips: i64,
    pub logins: i64,
    pub last: i64,
}

/// Accounts that logged in from `min_ips` or more addresses.
pub async fn roving_accounts(
    db: &Db,
    since: i64,
    min_ips: i64,
    limit: i64,
) -> Result<Vec<RovingAccount>> {
    let rows = sqlx::query(
        "SELECT CAST(account_id AS SIGNED) AS account, CAST(COUNT(DISTINCT ip) AS SIGNED) AS ips, \
                CAST(COUNT(*) AS SIGNED) AS logins, CAST(MAX(time) AS SIGNED) AS last \
         FROM an_login_history WHERE time >= ? AND kind = 0 AND ip <> 0 \
         GROUP BY account_id HAVING COUNT(DISTINCT ip) >= ? \
         ORDER BY ips DESC, last DESC LIMIT ?",
    )
    .bind(since)
    .bind(min_ips)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| RovingAccount {
            account_id: r.get("account"),
            ips: r.get("ips"),
            logins: r.get("logins"),
            last: r.get("last"),
        })
        .collect())
}

pub struct ActivityRow {
    pub player_id: i64,
    pub player_name: Option<String>,
    pub account_id: i64,
    pub minutes: i64,
    pub packets: i64,
    pub peak_minute: i64,
    pub walk: i64,
    pub use_: i64,
    pub talk: i64,
    pub refusals: i64,
    pub hotkey_uses_772: i64,
}

/// What `top_activity` sorts by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityOrder {
    PeakMinute,
    Refusals,
    HotkeyUses,
}

const ACTIVITY_SELECT: &str = "SELECT CAST(a.player_id AS SIGNED) AS player_id, p.name AS name, \
        CAST(MAX(a.account_id) AS SIGNED) AS account_id, CAST(COUNT(*) AS SIGNED) AS minutes, \
        CAST(SUM(a.walk_packets + a.use_packets + a.talk_packets + a.other_packets) AS SIGNED) \
            AS packets, \
        CAST(MAX(a.walk_packets + a.use_packets + a.talk_packets + a.other_packets) AS SIGNED) \
            AS peak, \
        CAST(SUM(a.walk_packets) AS SIGNED) AS walk, CAST(SUM(a.use_packets) AS SIGNED) AS use_, \
        CAST(SUM(a.talk_packets) AS SIGNED) AS talk, CAST(SUM(a.refusals) AS SIGNED) AS refusals, \
        CAST(SUM(a.hotkey_uses_772) AS SIGNED) AS hotkeys \
     FROM an_player_activity a LEFT JOIN players p ON p.id = a.player_id \
     WHERE a.time >= ";

/// Characters ranked by one signal; rows where that signal is zero are left out.
pub async fn top_activity(
    db: &Db,
    since: i64,
    order: ActivityOrder,
    limit: i64,
) -> Result<Vec<ActivityRow>> {
    let mut qb = sqlx::QueryBuilder::<sqlx::MySql>::new(ACTIVITY_SELECT);
    qb.push_bind(since);
    qb.push(match order {
        ActivityOrder::PeakMinute => {
            " GROUP BY a.player_id, p.name HAVING peak > 0 ORDER BY peak DESC LIMIT "
        }
        ActivityOrder::Refusals => {
            " GROUP BY a.player_id, p.name HAVING refusals > 0 ORDER BY refusals DESC LIMIT "
        }
        ActivityOrder::HotkeyUses => {
            " GROUP BY a.player_id, p.name HAVING hotkeys > 0 ORDER BY hotkeys DESC LIMIT "
        }
    });
    qb.push_bind(limit);
    let rows = qb.build().fetch_all(db).await?;
    Ok(rows
        .iter()
        .map(|r| ActivityRow {
            player_id: r.get("player_id"),
            player_name: r.get("name"),
            account_id: r.get("account_id"),
            minutes: r.get("minutes"),
            packets: r.get("packets"),
            peak_minute: r.get("peak"),
            walk: r.get("walk"),
            use_: r.get("use_"),
            talk: r.get("talk"),
            refusals: r.get("refusals"),
            hotkey_uses_772: r.get("hotkeys"),
        })
        .collect())
}

pub struct GmCommand {
    pub time: i64,
    pub player_id: i64,
    pub player_name: Option<String>,
    pub account_id: i64,
    pub group_id: i64,
    pub command: String,
}

/// Newest gamemaster commands, optionally of one character.
pub async fn gm_commands(db: &Db, character: Option<&str>, limit: i64) -> Result<Vec<GmCommand>> {
    let rows = match character {
        Some(name) => {
            sqlx::query(
                "SELECT g.time, CAST(g.player_id AS SIGNED) AS player_id, p.name AS name, \
                        CAST(g.account_id AS SIGNED) AS account_id, \
                        CAST(g.group_id AS SIGNED) AS group_id, g.command \
                 FROM an_gm_commands g JOIN players p ON p.id = g.player_id \
                 WHERE p.name = ? ORDER BY g.time DESC, g.id DESC LIMIT ?",
            )
            .bind(name)
            .bind(limit)
            .fetch_all(db)
            .await?
        }
        None => {
            sqlx::query(
                "SELECT g.time, CAST(g.player_id AS SIGNED) AS player_id, p.name AS name, \
                        CAST(g.account_id AS SIGNED) AS account_id, \
                        CAST(g.group_id AS SIGNED) AS group_id, g.command \
                 FROM an_gm_commands g LEFT JOIN players p ON p.id = g.player_id \
                 ORDER BY g.time DESC, g.id DESC LIMIT ?",
            )
            .bind(limit)
            .fetch_all(db)
            .await?
        }
    };
    Ok(rows
        .iter()
        .map(|r| GmCommand {
            time: r.get("time"),
            player_id: r.get("player_id"),
            player_name: r.get("name"),
            account_id: r.get("account_id"),
            group_id: r.get("group_id"),
            command: r.get("command"),
        })
        .collect())
}

/// Commands per gamemaster since `since`: `(name, player id, commands, last time)`.
pub async fn gm_command_counts(
    db: &Db,
    since: i64,
) -> Result<Vec<(Option<String>, i64, i64, i64)>> {
    let rows = sqlx::query(
        "SELECT p.name AS name, CAST(g.player_id AS SIGNED) AS player_id, \
                CAST(COUNT(*) AS SIGNED) AS n, CAST(MAX(g.time) AS SIGNED) AS last \
         FROM an_gm_commands g LEFT JOIN players p ON p.id = g.player_id \
         WHERE g.time >= ? GROUP BY g.player_id, p.name ORDER BY n DESC LIMIT 100",
    )
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get("name"), r.get("player_id"), r.get("n"), r.get("last")))
        .collect())
}

/// Delete raw security rows older than `before`; returns how many went.
pub async fn prune_security_rows(db: &Db, before: i64) -> Result<u64> {
    let mut total = 0;
    for sql in [
        "DELETE FROM an_login_failures WHERE time < ?",
        "DELETE FROM an_player_activity WHERE time < ?",
    ] {
        total += sqlx::query(sql)
            .bind(before)
            .execute(db)
            .await?
            .rows_affected();
    }
    Ok(total)
}

/// How evenly one character's item uses and talk packets were spaced in the range.
pub struct TimingRow {
    pub player_id: i64,
    pub player_name: Option<String>,
    pub account_id: i64,
    /// Minutes whose item uses were evenly spaced.
    pub even_use_minutes: i64,
    pub use_gaps: i64,
    pub use_gap_sum_ms: f64,
    /// Shortest gap between two item uses, in milliseconds.
    pub use_gap_min_ms: Option<i64>,
    pub talk_gaps: i64,
    pub talk_gap_sum_ms: f64,
    pub talk_gap_sumsq_ms: f64,
}

/// Characters with evenly spaced item-use minutes or enough talk gaps to judge, most even
/// minutes first. `min_gaps` and `spread_factor` are the evenly-spaced test's two numbers
/// (see `queries_suspects`).
pub async fn timing_rows(
    db: &Db,
    since: i64,
    min_gaps: i64,
    spread_factor: f64,
    talk_gaps_min: i64,
    limit: i64,
) -> Result<Vec<TimingRow>> {
    let rows = sqlx::query(
        "SELECT CAST(a.player_id AS SIGNED) AS player_id, p.name AS name, \
                CAST(MAX(a.account_id) AS SIGNED) AS account_id, \
                CAST(COALESCE(SUM(a.use_gaps >= ? AND a.use_gap_sum_ms > 0 \
                    AND a.use_gaps * CAST(a.use_gap_sumsq_ms AS DOUBLE) \
                        <= ? * POW(CAST(a.use_gap_sum_ms AS DOUBLE), 2)), 0) AS SIGNED) \
                    AS even_minutes, \
                CAST(SUM(a.use_gaps) AS SIGNED) AS use_gaps, \
                CAST(SUM(a.use_gap_sum_ms) AS DOUBLE) AS use_sum, \
                CAST(MIN(IF(a.use_gaps > 0, a.use_gap_min_ms, NULL)) AS SIGNED) AS use_min, \
                CAST(SUM(a.talk_gaps) AS SIGNED) AS talk_gaps, \
                CAST(SUM(a.talk_gap_sum_ms) AS DOUBLE) AS talk_sum, \
                CAST(SUM(a.talk_gap_sumsq_ms) AS DOUBLE) AS talk_sumsq \
         FROM an_player_activity a LEFT JOIN players p ON p.id = a.player_id \
         WHERE a.time >= ? GROUP BY a.player_id, p.name \
         HAVING even_minutes > 0 OR talk_gaps >= ? \
         ORDER BY even_minutes DESC, talk_gaps DESC LIMIT ?",
    )
    .bind(min_gaps)
    .bind(spread_factor)
    .bind(since)
    .bind(talk_gaps_min)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| TimingRow {
            player_id: r.get("player_id"),
            player_name: r.get("name"),
            account_id: r.get("account_id"),
            even_use_minutes: r.get("even_minutes"),
            use_gaps: r.get("use_gaps"),
            use_gap_sum_ms: r.get("use_sum"),
            use_gap_min_ms: r.get("use_min"),
            talk_gaps: r.get("talk_gaps"),
            talk_gap_sum_ms: r.get("talk_sum"),
            talk_gap_sumsq_ms: r.get("talk_sumsq"),
        })
        .collect())
}
