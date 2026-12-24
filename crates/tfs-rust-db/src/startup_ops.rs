//! Boot-time DB ops that TFS ran from `data/globalevents/scripts/startup.lua`.
//!
//! Pack surface: TFS `globalevent.cpp` `GLOBALEVENT_STARTUP` → Lua `onStartup`.
//! House auctions are settled by the native house tick (`house/tick.rs`).
// C++ reference: TFS `data/globalevents/scripts/startup.lua` (ops, not 772 combat).

use sqlx::Row;

use crate::error::Result;
use crate::pool::DbPool;

/// Town row written into `towns` from in-memory OTBM data.
#[derive(Debug, Clone)]
pub struct TownInsert {
    pub id: u32,
    pub name: String,
    pub posx: i32,
    pub posy: i32,
    pub posz: i32,
}

/// Truncate the MEMORY `players_online` table (stale rows from a crash).
pub async fn truncate_players_online(pool: &DbPool) -> Result<()> {
    sqlx::query("TRUNCATE TABLE `players_online`")
        .execute(pool.inner())
        .await?;
    Ok(())
}

/// Insert a logged-in player into `players_online`.
pub async fn insert_player_online(pool: &DbPool, player_id: u32) -> Result<()> {
    sqlx::query("INSERT IGNORE INTO `players_online` (`player_id`) VALUES (?)")
        .bind(player_id as i32)
        .execute(pool.inner())
        .await?;
    Ok(())
}

/// Remove a player from `players_online` on logout.
pub async fn delete_player_online(pool: &DbPool, player_id: u32) -> Result<()> {
    sqlx::query("DELETE FROM `players_online` WHERE `player_id` = ?")
        .bind(player_id as i32)
        .execute(pool.inner())
        .await?;
    Ok(())
}

/// Expire pending guild wars, deleted characters, IP bans, and account bans.
///
/// Does **not** settle house auctions.
pub async fn expire_ops_rows(pool: &DbPool, now_unix: i64) -> Result<()> {
    sqlx::query("DELETE FROM `guild_wars` WHERE `status` = 0")
        .execute(pool.inner())
        .await?;

    sqlx::query("DELETE FROM `players` WHERE `deletion` != 0 AND `deletion` < ?")
        .bind(now_unix)
        .execute(pool.inner())
        .await?;

    sqlx::query("DELETE FROM `ip_bans` WHERE `expires_at` != 0 AND `expires_at` <= ?")
        .bind(now_unix)
        .execute(pool.inner())
        .await?;

    // History row and removal commit together: a failure in between used to leave the
    // ban in both tables (and write the history row again on the next boot), or after
    // the delete alone would have lost the history.
    let mut tx = pool.inner().begin().await?;
    sqlx::query(
        "INSERT INTO `account_ban_history` \
         (`account_id`, `reason`, `banned_at`, `expired_at`, `banned_by`) \
         SELECT `account_id`, `reason`, `banned_at`, `expires_at`, `banned_by` \
         FROM `account_bans` WHERE `expires_at` != 0 AND `expires_at` <= ?",
    )
    .bind(now_unix)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM `account_bans` WHERE `expires_at` != 0 AND `expires_at` <= ?")
        .bind(now_unix)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Replace `towns` with the OTBM town list (website / tools read this table).
pub async fn replace_towns(pool: &DbPool, towns: &[TownInsert]) -> Result<()> {
    sqlx::query("TRUNCATE TABLE `towns`")
        .execute(pool.inner())
        .await?;
    for town in towns {
        sqlx::query(
            "INSERT INTO `towns` (`id`, `name`, `posx`, `posy`, `posz`) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(town.id as i32)
        .bind(&town.name)
        .bind(town.posx)
        .bind(town.posy)
        .bind(town.posz)
        .execute(pool.inner())
        .await?;
    }
    Ok(())
}

/// `server_config.players_record` — TFS `Game::loadPlayersRecord`.
pub async fn load_players_record(pool: &DbPool) -> Result<u32> {
    let row = sqlx::query("SELECT `value` FROM `server_config` WHERE `config` = 'players_record'")
        .fetch_optional(pool.inner())
        .await?;
    let Some(row) = row else {
        return Ok(0);
    };
    let value: String = row.try_get("value").unwrap_or_default();
    Ok(value.parse().unwrap_or(0))
}

/// Persist a new players-online record.
pub async fn save_players_record(pool: &DbPool, record: u32) -> Result<()> {
    sqlx::query(
        "INSERT INTO `server_config` (`config`, `value`) VALUES ('players_record', ?) \
         ON DUPLICATE KEY UPDATE `value` = VALUES(`value`)",
    )
    .bind(record.to_string())
    .execute(pool.inner())
    .await?;
    Ok(())
}

/// The map and the rules a server last ran on this database (`server_config` `world_map` and
/// `world_rules`), to explain why saved items do not fit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastWorld {
    pub map: String,
    pub rules: String,
}

/// `None`: no server has noted it yet.
pub async fn load_last_world(pool: &DbPool) -> Result<Option<LastWorld>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT `config`, `value` FROM `server_config` \
         WHERE `config` IN ('world_map', 'world_rules')",
    )
    .fetch_all(pool.inner())
    .await?;
    let value = |key: &str| rows.iter().find(|r| r.0 == key).map(|r| r.1.clone());
    Ok(value("world_map")
        .zip(value("world_rules"))
        .map(|(map, rules)| LastWorld { map, rules }))
}

pub async fn save_last_world(pool: &DbPool, world: &LastWorld) -> Result<()> {
    sqlx::query(
        "INSERT INTO `server_config` (`config`, `value`) \
         VALUES ('world_map', ?), ('world_rules', ?) \
         ON DUPLICATE KEY UPDATE `value` = VALUES(`value`)",
    )
    .bind(&world.map)
    .bind(&world.rules)
    .execute(pool.inner())
    .await?;
    Ok(())
}

/// Full startup ops minus house auctions.
pub async fn run_startup_ops(pool: &DbPool, towns: &[TownInsert], now_unix: i64) -> Result<()> {
    truncate_players_online(pool).await?;
    expire_ops_rows(pool, now_unix).await?;
    replace_towns(pool, towns).await?;
    Ok(())
}
