//! SQL for the World and Progress pages. Deaths and kill totals come from the game's own
//! `player_deaths` and `kill_statistics` tables; positions, experience and levels from
//! the per-minute activity rows.

use sqlx::Row;

use crate::heatmap::{CELL_TILES, Cell};
use crate::queries::Db;

type Result<T> = std::result::Result<T, sqlx::Error>;

/// Copy the game's running kill totals under `now`, so they can be compared over time.
pub async fn take_kill_census(db: &Db, now: i64) -> Result<u64> {
    sqlx::query(
        "REPLACE INTO an_kill_census (time, name, killed, killed_by) \
         SELECT ?, name, killed, killed_by FROM kill_statistics",
    )
    .bind(now)
    .execute(db)
    .await
    .map(|r| r.rows_affected())
}

pub async fn prune_kill_census(db: &Db, before: i64) -> Result<u64> {
    sqlx::query("DELETE FROM an_kill_census WHERE time < ?")
        .bind(before)
        .execute(db)
        .await
        .map(|r| r.rows_affected())
}

/// The two kill snapshots a range is measured between: `(baseline, latest)`. The baseline
/// is the newest one at or before `since`, or the oldest there is. `None` until there
/// are two different snapshots.
pub async fn kill_census_window(db: &Db, since: i64) -> Result<Option<(i64, i64)>> {
    let r = sqlx::query(
        "SELECT MAX(time) AS latest, MIN(time) AS oldest, \
                MAX(IF(time <= ?, time, NULL)) AS before_since FROM an_kill_census",
    )
    .bind(since)
    .fetch_one(db)
    .await?;
    let latest: Option<i64> = r.get("latest");
    let oldest: Option<i64> = r.get("oldest");
    let before: Option<i64> = r.get("before_since");
    Ok(match (before.or(oldest), latest) {
        (Some(base), Some(latest)) if base < latest => Some((base, latest)),
        _ => None,
    })
}

pub struct RaceKills {
    pub name: String,
    /// Times this race was killed between the two snapshots.
    pub killed: i64,
    /// Players this race killed between the two snapshots.
    pub killed_players: i64,
}

/// Kills per race between two snapshots, most killed first.
pub async fn race_kills(db: &Db, baseline: i64, latest: i64) -> Result<Vec<RaceKills>> {
    let rows = sqlx::query(
        "SELECT l.name AS name, \
                CAST(l.killed AS SIGNED) - CAST(COALESCE(b.killed, 0) AS SIGNED) AS killed, \
                CAST(l.killed_by AS SIGNED) - CAST(COALESCE(b.killed_by, 0) AS SIGNED) \
                    AS killed_players \
         FROM an_kill_census l \
         LEFT JOIN an_kill_census b ON b.name = l.name AND b.time = ? \
         WHERE l.time = ? HAVING killed > 0 OR killed_players > 0 \
         ORDER BY killed DESC, killed_players DESC",
    )
    .bind(baseline)
    .bind(latest)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| RaceKills {
            name: r.get("name"),
            killed: r.get("killed"),
            killed_players: r.get("killed_players"),
        })
        .collect())
}

pub struct DeathTotals {
    pub deaths: i64,
    pub by_players: i64,
    pub unjustified: i64,
}

pub async fn death_totals_since(db: &Db, since: i64) -> Result<DeathTotals> {
    let r = sqlx::query(
        "SELECT CAST(COUNT(*) AS SIGNED) AS deaths, \
                CAST(COALESCE(SUM(is_player <> 0), 0) AS SIGNED) AS by_players, \
                CAST(COALESCE(SUM(unjustified <> 0), 0) AS SIGNED) AS unjustified \
         FROM player_deaths WHERE time >= ?",
    )
    .bind(since)
    .fetch_one(db)
    .await?;
    Ok(DeathTotals {
        deaths: r.get("deaths"),
        by_players: r.get("by_players"),
        unjustified: r.get("unjustified"),
    })
}

/// Deaths per bucket: `(time, all deaths, deaths by players)`.
pub async fn death_series(db: &Db, since: i64, bucket: i64) -> Result<Vec<(i64, i64, i64)>> {
    let rows = sqlx::query(
        "SELECT CAST((time DIV ?) * ? AS SIGNED) AS t, CAST(COUNT(*) AS SIGNED) AS deaths, \
                CAST(COALESCE(SUM(is_player <> 0), 0) AS SIGNED) AS by_players \
         FROM player_deaths WHERE time >= ? GROUP BY t ORDER BY t",
    )
    .bind(bucket)
    .bind(bucket)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get("t"), r.get("deaths"), r.get("by_players")))
        .collect())
}

pub struct Death {
    pub time: i64,
    pub player_name: String,
    pub account_id: i64,
    pub level: i64,
    pub killed_by: String,
    pub by_player: bool,
    pub unjustified: bool,
}

pub async fn recent_deaths(db: &Db, since: i64, limit: i64) -> Result<Vec<Death>> {
    let rows = sqlx::query(
        "SELECT CAST(d.time AS SIGNED) AS time, p.name AS name, \
                CAST(p.account_id AS SIGNED) AS account_id, CAST(d.level AS SIGNED) AS level, \
                d.killed_by AS killed_by, CAST(d.is_player AS SIGNED) AS is_player, \
                CAST(d.unjustified AS SIGNED) AS unjustified \
         FROM player_deaths d JOIN players p ON p.id = d.player_id \
         WHERE d.time >= ? ORDER BY d.time DESC LIMIT ?",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| Death {
            time: r.get("time"),
            player_name: r.get("name"),
            account_id: r.get("account_id"),
            level: r.get("level"),
            killed_by: r.get("killed_by"),
            by_player: r.get::<i64, _>("is_player") != 0,
            unjustified: r.get::<i64, _>("unjustified") != 0,
        })
        .collect())
}

/// Players with the most kills of other players: `(name, kills, unjustified kills)`.
pub async fn top_player_killers(
    db: &Db,
    since: i64,
    limit: i64,
) -> Result<Vec<(String, i64, i64)>> {
    let rows = sqlx::query(
        "SELECT killed_by AS name, CAST(COUNT(*) AS SIGNED) AS kills, \
                CAST(COALESCE(SUM(unjustified <> 0), 0) AS SIGNED) AS unjustified \
         FROM player_deaths WHERE time >= ? AND is_player <> 0 \
         GROUP BY killed_by ORDER BY kills DESC, unjustified DESC LIMIT ?",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get("name"), r.get("kills"), r.get("unjustified")))
        .collect())
}

/// Floors with recorded positions: `(floor, character-minutes)`, busiest first.
pub async fn floors(db: &Db, since: i64) -> Result<Vec<(i64, i64)>> {
    let rows = sqlx::query(
        "SELECT CAST(pos_z AS SIGNED) AS z, CAST(COUNT(*) AS SIGNED) AS n \
         FROM an_player_activity WHERE time >= ? AND pos_x > 0 GROUP BY pos_z ORDER BY n DESC",
    )
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows.iter().map(|r| (r.get("z"), r.get("n"))).collect())
}

/// Character-minutes per map cell on one floor.
pub async fn heat_cells(db: &Db, since: i64, floor: i64) -> Result<Vec<Cell>> {
    let rows = sqlx::query(
        "SELECT CAST(pos_x DIV ? AS SIGNED) AS cx, CAST(pos_y DIV ? AS SIGNED) AS cy, \
                CAST(COUNT(*) AS SIGNED) AS n \
         FROM an_player_activity WHERE time >= ? AND pos_z = ? AND pos_x > 0 \
         GROUP BY cx, cy",
    )
    .bind(CELL_TILES)
    .bind(CELL_TILES)
    .bind(since)
    .bind(floor)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| Cell {
            cx: r.get("cx"),
            cy: r.get("cy"),
            count: r.get("n"),
        })
        .collect())
}

/// Experience from kills per bucket: `(time, experience)`.
pub async fn exp_series(db: &Db, since: i64, bucket: i64) -> Result<Vec<(i64, i64)>> {
    let rows = sqlx::query(
        "SELECT CAST((time DIV ?) * ? AS SIGNED) AS t, CAST(SUM(exp_gained) AS SIGNED) AS exp \
         FROM an_player_activity WHERE time >= ? GROUP BY t ORDER BY t",
    )
    .bind(bucket)
    .bind(bucket)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows.iter().map(|r| (r.get("t"), r.get("exp"))).collect())
}

pub struct Progress {
    pub player_id: i64,
    pub player_name: Option<String>,
    pub account_id: i64,
    pub exp: i64,
    /// Minutes in which the character gained experience.
    pub hunting_minutes: i64,
    pub level_from: i64,
    pub level_to: i64,
}

/// What `top_progress` sorts by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressOrder {
    Experience,
    Levels,
}

/// Characters that gained the most experience or levels in the range.
pub async fn top_progress(
    db: &Db,
    since: i64,
    order: ProgressOrder,
    limit: i64,
) -> Result<Vec<Progress>> {
    let mut qb = sqlx::QueryBuilder::<sqlx::MySql>::new(
        "SELECT CAST(a.player_id AS SIGNED) AS player_id, p.name AS name, \
                CAST(MAX(a.account_id) AS SIGNED) AS account_id, \
                CAST(SUM(a.exp_gained) AS SIGNED) AS exp, \
                CAST(COALESCE(SUM(a.exp_gained > 0), 0) AS SIGNED) AS hunting_minutes, \
                CAST(COALESCE(MIN(IF(a.level > 0, a.level, NULL)), 0) AS SIGNED) AS level_from, \
                CAST(MAX(a.level) AS SIGNED) AS level_to, \
                CAST(MAX(a.level) AS SIGNED) \
                    - CAST(COALESCE(MIN(IF(a.level > 0, a.level, NULL)), 0) AS SIGNED) AS levels \
         FROM an_player_activity a LEFT JOIN players p ON p.id = a.player_id \
         WHERE a.time >= ",
    );
    qb.push_bind(since);
    qb.push(match order {
        ProgressOrder::Experience => {
            " GROUP BY a.player_id, p.name HAVING exp > 0 ORDER BY exp DESC LIMIT "
        }
        ProgressOrder::Levels => {
            " GROUP BY a.player_id, p.name HAVING levels > 0 AND level_from > 0 \
             ORDER BY levels DESC, exp DESC LIMIT "
        }
    });
    qb.push_bind(limit);
    let rows = qb.build().fetch_all(db).await?;
    Ok(rows
        .iter()
        .map(|r| Progress {
            player_id: r.get("player_id"),
            player_name: r.get("name"),
            account_id: r.get("account_id"),
            exp: r.get("exp"),
            hunting_minutes: r.get("hunting_minutes"),
            level_from: r.get("level_from"),
            level_to: r.get("level_to"),
        })
        .collect())
}
