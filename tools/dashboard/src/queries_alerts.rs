//! SQL for the alert checks and the Alerts page.

use sqlx::Row;

use crate::pages_economy::ledger_row;
use crate::queries::Db;
use crate::queries_economy as economy;

type Result<T> = std::result::Result<T, sqlx::Error>;

/// What the health samples since a time say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HealthFacts {
    /// Time of the newest health sample ever stored.
    pub last_sample: Option<i64>,
    pub lateness_p99_max: i64,
    pub players_max: i64,
    pub events_dropped: i64,
}

pub async fn health_facts(db: &Db, since: i64) -> Result<HealthFacts> {
    let last_sample: Option<i64> = sqlx::query("SELECT MAX(time) AS t FROM an_health_samples")
        .fetch_one(db)
        .await?
        .get("t");
    let r = sqlx::query(
        "SELECT CAST(COALESCE(MAX(beat_lateness_ms_p99), 0) AS SIGNED) AS late, \
                CAST(COALESCE(MAX(players), 0) AS SIGNED) AS players, \
                CAST(COALESCE(SUM(events_dropped), 0) AS SIGNED) AS dropped \
         FROM an_health_samples WHERE time >= ?",
    )
    .bind(since)
    .fetch_one(db)
    .await?;
    Ok(HealthFacts {
        last_sample,
        lateness_p99_max: r.get("late"),
        players_max: r.get("players"),
        events_dropped: r.get("dropped"),
    })
}

/// Failed logins since a time: `(failures, addresses)`.
pub async fn login_failures(db: &Db, since: i64) -> Result<(i64, i64)> {
    let r = sqlx::query(
        "SELECT CAST(COUNT(*) AS SIGNED) AS n, CAST(COUNT(DISTINCT ip) AS SIGNED) AS ips \
         FROM an_login_failures WHERE time >= ?",
    )
    .bind(since)
    .fetch_one(db)
    .await?;
    Ok((r.get("n"), r.get("ips")))
}

/// The newest gold-ledger interval: `(census time, unexplained growth, loot rolled)`.
/// `None` until there are two censuses.
pub async fn latest_ledger(db: &Db) -> Result<Option<(i64, i64, i64)>> {
    let rows = sqlx::query(
        "SELECT time, CAST(held_gold AS SIGNED) AS held FROM an_gold_census \
         ORDER BY time DESC LIMIT 2",
    )
    .fetch_all(db)
    .await?;
    let [cur, prev] = rows.as_slice() else {
        return Ok(None);
    };
    let (cur_time, prev_time): (i64, i64) = (cur.get("time"), prev.get("time"));
    let (given, taken) = economy::npc_gold_between(db, prev_time, cur_time).await?;
    let loot = economy::loot_gold_between(db, prev_time, cur_time).await?;
    let row = ledger_row(prev.get("held"), cur.get("held"), given, taken, loot);
    Ok(Some((cur_time, row.unexplained, row.loot_rolled)))
}

/// When this kind of alert was last raised about this subject.
pub async fn last_raised(db: &Db, kind: &str, subject: &str) -> Result<Option<i64>> {
    sqlx::query("SELECT MAX(time) AS t FROM an_alerts WHERE kind = ? AND subject = ?")
        .bind(kind)
        .bind(subject)
        .fetch_one(db)
        .await
        .map(|r| r.get("t"))
}

pub async fn insert_alert(
    db: &Db,
    time: i64,
    kind: &str,
    subject: &str,
    message: &str,
    delivered: u8,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO an_alerts (time, kind, subject, message, delivered) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(time)
    .bind(kind)
    .bind(subject)
    .bind(message)
    .bind(delivered)
    .execute(db)
    .await
    .map(|_| ())
}

pub struct StoredAlert {
    pub time: i64,
    pub kind: String,
    pub message: String,
    pub delivered: u8,
}

pub async fn recent_alerts(db: &Db, limit: i64) -> Result<Vec<StoredAlert>> {
    let rows = sqlx::query(
        "SELECT time, kind, message, delivered FROM an_alerts ORDER BY id DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| StoredAlert {
            time: r.get("time"),
            kind: r.get("kind"),
            message: r.get("message"),
            delivered: r.get("delivered"),
        })
        .collect())
}

pub async fn alerts_since(db: &Db, since: i64) -> Result<i64> {
    sqlx::query("SELECT CAST(COUNT(*) AS SIGNED) AS n FROM an_alerts WHERE time >= ?")
        .bind(since)
        .fetch_one(db)
        .await
        .map(|r| r.get("n"))
}
