//! Read-only SQL over the `an_*` tables. Every number is cast to a signed integer or a
//! double in SQL so decoding does not depend on MariaDB's aggregate result types.

use sqlx::Row;
use sqlx::mysql::MySqlPool;

pub type Db = MySqlPool;
type Result<T> = std::result::Result<T, sqlx::Error>;

pub struct LatestHealth {
    pub time: i64,
    pub players: i64,
}

pub async fn latest_health(db: &Db) -> Result<Option<LatestHealth>> {
    let row = sqlx::query(
        "SELECT time, CAST(players AS SIGNED) AS players \
         FROM an_health_samples ORDER BY time DESC LIMIT 1",
    )
    .fetch_optional(db)
    .await?;
    Ok(row.map(|r| LatestHealth {
        time: r.get("time"),
        players: r.get("players"),
    }))
}

/// Highest players-online value since `since` (health samples are the finest record).
pub async fn peak_players_since(db: &Db, since: i64) -> Result<i64> {
    sqlx::query(
        "SELECT CAST(COALESCE(MAX(players), 0) AS SIGNED) AS n \
         FROM an_health_samples WHERE time >= ?",
    )
    .bind(since)
    .fetch_one(db)
    .await
    .map(|r| r.get("n"))
}

/// Highest 5-minute players-online sample ever stored.
pub async fn record_players(db: &Db) -> Result<i64> {
    sqlx::query("SELECT CAST(COALESCE(MAX(players), 0) AS SIGNED) AS n FROM an_online_samples")
        .fetch_one(db)
        .await
        .map(|r| r.get("n"))
}

pub struct LoginTotals {
    pub logins: i64,
    pub accounts: i64,
    pub characters: i64,
    pub ips: i64,
}

pub async fn login_totals_since(db: &Db, since: i64) -> Result<LoginTotals> {
    let r = sqlx::query(
        "SELECT COUNT(*) AS logins, COUNT(DISTINCT account_id) AS accounts, \
                COUNT(DISTINCT player_id) AS characters, COUNT(DISTINCT ip) AS ips \
         FROM an_login_history WHERE kind = 0 AND time >= ?",
    )
    .bind(since)
    .fetch_one(db)
    .await?;
    Ok(LoginTotals {
        logins: r.get("logins"),
        accounts: r.get("accounts"),
        characters: r.get("characters"),
        ips: r.get("ips"),
    })
}

pub struct HealthTotals {
    pub windows: i64,
    pub worst_lateness_ms: i64,
    /// Windows whose worst tick was at least `late_ms` late.
    pub late_windows: i64,
    pub events_dropped: i64,
    pub recv_bytes: i64,
    pub send_bytes: i64,
}

pub async fn health_totals_since(db: &Db, since: i64, late_ms: i64) -> Result<HealthTotals> {
    let r = sqlx::query(
        "SELECT COUNT(*) AS windows, \
                CAST(COALESCE(MAX(beat_lateness_ms_max), 0) AS SIGNED) AS worst, \
                CAST(COALESCE(SUM(beat_lateness_ms_max >= ?), 0) AS SIGNED) AS late_windows, \
                CAST(COALESCE(SUM(events_dropped), 0) AS SIGNED) AS dropped, \
                CAST(COALESCE(SUM(recv_bytes), 0) AS SIGNED) AS recv, \
                CAST(COALESCE(SUM(send_bytes), 0) AS SIGNED) AS send \
         FROM an_health_samples WHERE time >= ?",
    )
    .bind(late_ms)
    .bind(since)
    .fetch_one(db)
    .await?;
    Ok(HealthTotals {
        windows: r.get("windows"),
        worst_lateness_ms: r.get("worst"),
        late_windows: r.get("late_windows"),
        events_dropped: r.get("dropped"),
        recv_bytes: r.get("recv"),
        send_bytes: r.get("send"),
    })
}

/// One time bucket of game-loop health: the worst value seen inside the bucket.
pub struct HealthPoint {
    pub time: i64,
    pub players: i64,
    pub lateness_p99: i64,
    pub lateness_max: i64,
    pub wall_p99: i64,
    pub wall_max: i64,
    pub queue_depth: i64,
    pub cmd_age_p99: i64,
    pub lua_us_p99: i64,
    pub commands: i64,
    pub bytes: i64,
    pub dropped: i64,
}

pub async fn health_series(db: &Db, since: i64, bucket_secs: i64) -> Result<Vec<HealthPoint>> {
    let rows = sqlx::query(
        "SELECT CAST((time DIV ?) * ? AS SIGNED) AS t, \
                CAST(MAX(players) AS SIGNED) AS players, \
                CAST(MAX(beat_lateness_ms_p99) AS SIGNED) AS lateness_p99, \
                CAST(MAX(beat_lateness_ms_max) AS SIGNED) AS lateness_max, \
                CAST(MAX(beat_wall_ms_p99) AS SIGNED) AS wall_p99, \
                CAST(MAX(beat_wall_ms_max) AS SIGNED) AS wall_max, \
                CAST(MAX(cmd_queue_depth_max) AS SIGNED) AS queue_depth, \
                CAST(MAX(cmd_age_ms_p99) AS SIGNED) AS cmd_age_p99, \
                CAST(MAX(lua_callback_us_p99) AS SIGNED) AS lua_us_p99, \
                CAST(SUM(commands) AS SIGNED) AS commands, \
                CAST(SUM(recv_bytes) + SUM(send_bytes) AS SIGNED) AS bytes, \
                CAST(SUM(events_dropped) AS SIGNED) AS dropped \
         FROM an_health_samples WHERE time >= ? GROUP BY t ORDER BY t",
    )
    .bind(bucket_secs)
    .bind(bucket_secs)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| HealthPoint {
            time: r.get("t"),
            players: r.get("players"),
            lateness_p99: r.get("lateness_p99"),
            lateness_max: r.get("lateness_max"),
            wall_p99: r.get("wall_p99"),
            wall_max: r.get("wall_max"),
            queue_depth: r.get("queue_depth"),
            cmd_age_p99: r.get("cmd_age_p99"),
            lua_us_p99: r.get("lua_us_p99"),
            commands: r.get("commands"),
            bytes: r.get("bytes"),
            dropped: r.get("dropped"),
        })
        .collect())
}

/// Players online from the 5-minute samples, highest value per bucket.
pub async fn online_series(db: &Db, since: i64, bucket_secs: i64) -> Result<Vec<(i64, i64)>> {
    let rows = sqlx::query(
        "SELECT CAST((time DIV ?) * ? AS SIGNED) AS t, CAST(MAX(players) AS SIGNED) AS players \
         FROM an_online_samples WHERE time >= ? GROUP BY t ORDER BY t",
    )
    .bind(bucket_secs)
    .bind(bucket_secs)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get("t"), r.get("players")))
        .collect())
}

pub struct DailyLogins {
    /// Unix seconds of the day's start in the dashboard's time zone.
    pub day_start: i64,
    pub logins: i64,
    pub accounts: i64,
    pub characters: i64,
    pub ips: i64,
}

/// Logins per day, newest first. `offset_secs` shifts UTC to the dashboard's time zone.
pub async fn daily_logins(db: &Db, since: i64, offset_secs: i64) -> Result<Vec<DailyLogins>> {
    let rows = sqlx::query(
        "SELECT CAST(((time + ?) DIV 86400) * 86400 - ? AS SIGNED) AS day_start, \
                COUNT(*) AS logins, COUNT(DISTINCT account_id) AS accounts, \
                COUNT(DISTINCT player_id) AS characters, COUNT(DISTINCT ip) AS ips \
         FROM an_login_history WHERE kind = 0 AND time >= ? \
         GROUP BY day_start ORDER BY day_start DESC",
    )
    .bind(offset_secs)
    .bind(offset_secs)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| DailyLogins {
            day_start: r.get("day_start"),
            logins: r.get("logins"),
            accounts: r.get("accounts"),
            characters: r.get("characters"),
            ips: r.get("ips"),
        })
        .collect())
}

pub struct SessionStats {
    pub sessions: i64,
    pub average_secs: f64,
    pub longest_secs: i64,
    /// Sessions of 12 hours or more.
    pub marathon: i64,
}

pub async fn session_stats_since(db: &Db, since: i64) -> Result<SessionStats> {
    let r = sqlx::query(
        "SELECT COUNT(*) AS sessions, \
                CAST(COALESCE(AVG(session_secs), 0) AS DOUBLE) AS average_secs, \
                CAST(COALESCE(MAX(session_secs), 0) AS SIGNED) AS longest_secs, \
                CAST(COALESCE(SUM(session_secs >= 43200), 0) AS SIGNED) AS marathon \
         FROM an_login_history WHERE kind = 1 AND session_secs IS NOT NULL AND time >= ?",
    )
    .bind(since)
    .fetch_one(db)
    .await?;
    Ok(SessionStats {
        sessions: r.get("sessions"),
        average_secs: r.get("average_secs"),
        longest_secs: r.get("longest_secs"),
        marathon: r.get("marathon"),
    })
}

/// Distinct characters that logged in since `since`, per vocation id.
pub async fn characters_by_vocation(db: &Db, since: i64) -> Result<Vec<(i64, i64)>> {
    let rows = sqlx::query(
        "SELECT CAST(vocation AS SIGNED) AS vocation, COUNT(DISTINCT player_id) AS n \
         FROM an_login_history WHERE kind = 0 AND time >= ? GROUP BY vocation ORDER BY vocation",
    )
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get("vocation"), r.get("n")))
        .collect())
}

/// Distinct characters that logged in since `since`, per level band (band start, count).
pub async fn characters_by_level_band(db: &Db, since: i64) -> Result<Vec<(i64, i64)>> {
    let rows = sqlx::query(
        "SELECT band, COUNT(*) AS n FROM ( \
            SELECT player_id, CAST(LEAST((MAX(level) DIV 20) * 20, 100) AS SIGNED) AS band \
            FROM an_login_history WHERE kind = 0 AND time >= ? GROUP BY player_id \
         ) per_character GROUP BY band ORDER BY band",
    )
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows.iter().map(|r| (r.get("band"), r.get("n"))).collect())
}

/// Logins per hour of day (0-23) in the dashboard's time zone.
pub async fn logins_by_hour(db: &Db, since: i64, offset_secs: i64) -> Result<Vec<(i64, i64)>> {
    let rows = sqlx::query(
        "SELECT CAST(((time + ?) MOD 86400) DIV 3600 AS SIGNED) AS hour, COUNT(*) AS n \
         FROM an_login_history WHERE kind = 0 AND time >= ? GROUP BY hour ORDER BY hour",
    )
    .bind(offset_secs)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows.iter().map(|r| (r.get("hour"), r.get("n"))).collect())
}

pub struct LoginRow {
    pub time: i64,
    pub logout: bool,
    pub account_id: i64,
    pub player_id: i64,
    pub player_name: Option<String>,
    pub ip: u32,
    pub level: i64,
    pub session_secs: Option<i64>,
}

/// What the Logins page is narrowed to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginFilter {
    All,
    Ip(u32),
    Account(i64),
    CharacterName(String),
}

// sqlx 0.9 `query` takes `&'static str`, so each filter is its own literal statement.
macro_rules! login_sql {
    ($tail:literal) => {
        concat!(
            "SELECT h.time, h.kind, CAST(h.account_id AS SIGNED) AS account_id, \
             CAST(h.player_id AS SIGNED) AS player_id, p.name AS player_name, h.ip, \
             CAST(h.level AS SIGNED) AS level, CAST(h.session_secs AS SIGNED) AS session_secs \
             FROM an_login_history h LEFT JOIN players p ON p.id = h.player_id ",
            $tail
        )
    };
}

/// Newest logins and logouts first.
pub async fn recent_logins(db: &Db, filter: &LoginFilter, limit: i64) -> Result<Vec<LoginRow>> {
    let rows = match filter {
        LoginFilter::All => {
            sqlx::query(login_sql!("ORDER BY h.id DESC LIMIT ?"))
                .bind(limit)
                .fetch_all(db)
                .await?
        }
        LoginFilter::Ip(ip) => {
            sqlx::query(login_sql!("WHERE h.ip = ? ORDER BY h.id DESC LIMIT ?"))
                .bind(*ip)
                .bind(limit)
                .fetch_all(db)
                .await?
        }
        LoginFilter::Account(id) => {
            sqlx::query(login_sql!(
                "WHERE h.account_id = ? ORDER BY h.id DESC LIMIT ?"
            ))
            .bind(*id)
            .bind(limit)
            .fetch_all(db)
            .await?
        }
        LoginFilter::CharacterName(name) => {
            sqlx::query(login_sql!("WHERE p.name = ? ORDER BY h.id DESC LIMIT ?"))
                .bind(name.clone())
                .bind(limit)
                .fetch_all(db)
                .await?
        }
    };
    Ok(rows
        .iter()
        .map(|r| LoginRow {
            time: r.get("time"),
            logout: r.get::<u8, _>("kind") == 1,
            account_id: r.get("account_id"),
            player_id: r.get("player_id"),
            player_name: r.get("player_name"),
            ip: r.get("ip"),
            level: r.get("level"),
            session_secs: r.get("session_secs"),
        })
        .collect())
}

/// Delete health samples older than `before`. Returns rows removed.
pub async fn prune_health_samples(db: &Db, before: i64) -> Result<u64> {
    sqlx::query("DELETE FROM an_health_samples WHERE time < ?")
        .bind(before)
        .execute(db)
        .await
        .map(|r| r.rows_affected())
}
