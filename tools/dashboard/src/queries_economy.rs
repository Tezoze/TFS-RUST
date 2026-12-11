//! Read-only SQL for the Economy, Items and Trades pages.

use sqlx::Row;

use crate::queries::Db;

type Result<T> = std::result::Result<T, sqlx::Error>;

pub struct GoldCensus {
    pub time: i64,
    pub held_gold: i64,
    pub bank_gold: i64,
}

/// Censuses since `since`, oldest first.
pub async fn gold_censuses(db: &Db, since: i64) -> Result<Vec<GoldCensus>> {
    let rows = sqlx::query(
        "SELECT time, CAST(held_gold AS SIGNED) AS held, CAST(bank_gold AS SIGNED) AS bank \
         FROM an_gold_census WHERE time >= ? ORDER BY time",
    )
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| GoldCensus {
            time: r.get("time"),
            held_gold: r.get("held"),
            bank_gold: r.get("bank"),
        })
        .collect())
}

/// Gold NPCs gave and took between two times: `(given, taken)`, both positive.
pub async fn npc_gold_between(db: &Db, from: i64, to: i64) -> Result<(i64, i64)> {
    let r = sqlx::query(
        "SELECT CAST(COALESCE(SUM(GREATEST(amount, 0)), 0) AS SIGNED) AS given, \
                CAST(COALESCE(-SUM(LEAST(amount, 0)), 0) AS SIGNED) AS taken \
         FROM an_gold_flows WHERE time >= ? AND time < ?",
    )
    .bind(from)
    .bind(to)
    .fetch_one(db)
    .await?;
    Ok((r.get("given"), r.get("taken")))
}

pub async fn loot_gold_between(db: &Db, from: i64, to: i64) -> Result<i64> {
    sqlx::query(
        "SELECT CAST(COALESCE(SUM(loot_gold), 0) AS SIGNED) AS n \
         FROM an_economy_samples WHERE time >= ? AND time < ?",
    )
    .bind(from)
    .bind(to)
    .fetch_one(db)
    .await
    .map(|r| r.get("n"))
}

/// Gold given and taken by NPCs per bucket: `(time, given, taken)`.
pub async fn npc_gold_series(db: &Db, since: i64, bucket: i64) -> Result<Vec<(i64, i64, i64)>> {
    let rows = sqlx::query(
        "SELECT CAST((time DIV ?) * ? AS SIGNED) AS t, \
                CAST(SUM(GREATEST(amount, 0)) AS SIGNED) AS given, \
                CAST(-SUM(LEAST(amount, 0)) AS SIGNED) AS taken \
         FROM an_gold_flows WHERE time >= ? GROUP BY t ORDER BY t",
    )
    .bind(bucket)
    .bind(bucket)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get("t"), r.get("given"), r.get("taken")))
        .collect())
}

/// Gold rolled into monster loot per bucket.
pub async fn loot_gold_series(db: &Db, since: i64, bucket: i64) -> Result<Vec<(i64, i64)>> {
    let rows = sqlx::query(
        "SELECT CAST((time DIV ?) * ? AS SIGNED) AS t, CAST(SUM(loot_gold) AS SIGNED) AS n \
         FROM an_economy_samples WHERE time >= ? GROUP BY t ORDER BY t",
    )
    .bind(bucket)
    .bind(bucket)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows.iter().map(|r| (r.get("t"), r.get("n"))).collect())
}

pub struct PlayerGold {
    pub player_id: i64,
    pub name: Option<String>,
    pub given: i64,
    pub taken: i64,
}

/// Characters with the most gold received from NPCs since `since`.
pub async fn top_npc_gold_receivers(db: &Db, since: i64, limit: i64) -> Result<Vec<PlayerGold>> {
    let rows = sqlx::query(
        "SELECT CAST(f.player_id AS SIGNED) AS player_id, p.name AS name, \
                CAST(SUM(GREATEST(f.amount, 0)) AS SIGNED) AS given, \
                CAST(-SUM(LEAST(f.amount, 0)) AS SIGNED) AS taken \
         FROM an_gold_flows f LEFT JOIN players p ON p.id = f.player_id \
         WHERE f.time >= ? GROUP BY f.player_id, p.name ORDER BY given DESC LIMIT ?",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| PlayerGold {
            player_id: r.get("player_id"),
            name: r.get("name"),
            given: r.get("given"),
            taken: r.get("taken"),
        })
        .collect())
}

pub struct RichCharacter {
    pub name: String,
    pub account_id: i64,
    pub level: i64,
    pub held_gold: i64,
    pub bank_gold: i64,
}

/// Characters with the most gold (coins in inventory and depot plus bank), from their last save.
pub async fn richest_characters(db: &Db, limit: i64) -> Result<Vec<RichCharacter>> {
    let rows = sqlx::query(
        "SELECT p.name AS name, CAST(p.account_id AS SIGNED) AS account_id, \
                CAST(p.level AS SIGNED) AS level, \
                CAST(COALESCE(c.held, 0) AS SIGNED) AS held, CAST(p.balance AS SIGNED) AS bank \
         FROM players p LEFT JOIN ( \
            SELECT player_id, SUM(`count` * CASE itemtype WHEN 3031 THEN 1 WHEN 3035 THEN 100 ELSE 10000 END) AS held \
            FROM ( \
               SELECT player_id, itemtype, `count` FROM player_items WHERE itemtype IN (3031, 3035, 3043) \
               UNION ALL \
               SELECT player_id, itemtype, `count` FROM player_depotitems WHERE itemtype IN (3031, 3035, 3043) \
            ) coins GROUP BY player_id \
         ) c ON c.player_id = p.id \
         ORDER BY COALESCE(c.held, 0) + p.balance DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| RichCharacter {
            name: r.get("name"),
            account_id: r.get("account_id"),
            level: r.get("level"),
            held_gold: r.get("held"),
            bank_gold: r.get("bank"),
        })
        .collect())
}

/// The two newest census times, newest first.
pub async fn latest_item_census_times(db: &Db) -> Result<Vec<i64>> {
    let rows = sqlx::query("SELECT time FROM an_gold_census ORDER BY time DESC LIMIT 2")
        .fetch_all(db)
        .await?;
    Ok(rows.iter().map(|r| r.get("time")).collect())
}

pub struct ItemChange {
    pub item_type: i64,
    pub before: i64,
    pub now: i64,
}

/// Item types whose count changed most between two censuses.
pub async fn item_changes(db: &Db, before: i64, now: i64, limit: i64) -> Result<Vec<ItemChange>> {
    let rows = sqlx::query(
        "SELECT item_type, before_n, now_n FROM ( \
            SELECT CAST(item_type AS SIGNED) AS item_type, \
                   CAST(SUM(IF(time = ?, `count`, 0)) AS SIGNED) AS before_n, \
                   CAST(SUM(IF(time = ?, `count`, 0)) AS SIGNED) AS now_n \
            FROM an_item_census WHERE time IN (?, ?) GROUP BY item_type \
         ) per_type WHERE before_n <> now_n \
         ORDER BY ABS(now_n - before_n) DESC LIMIT ?",
    )
    .bind(before)
    .bind(now)
    .bind(before)
    .bind(now)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| ItemChange {
            item_type: r.get("item_type"),
            before: r.get("before_n"),
            now: r.get("now_n"),
        })
        .collect())
}

/// Every item type in one census, most numerous first: `(item_type, count)`.
pub async fn item_counts(db: &Db, time: i64, limit: i64) -> Result<Vec<(i64, i64)>> {
    let rows = sqlx::query(
        "SELECT CAST(item_type AS SIGNED) AS item_type, CAST(`count` AS SIGNED) AS n \
         FROM an_item_census WHERE time = ? ORDER BY `count` DESC LIMIT ?",
    )
    .bind(time)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get("item_type"), r.get("n")))
        .collect())
}

pub struct TransferRow {
    pub time: i64,
    pub from_name: Option<String>,
    pub from_account: i64,
    pub to_name: Option<String>,
    pub to_account: i64,
    pub item_type: i64,
    pub count: i64,
    pub contained_items: i64,
    pub coin_value: i64,
}

/// Newest item transfers first.
pub async fn recent_transfers(db: &Db, limit: i64) -> Result<Vec<TransferRow>> {
    let rows = sqlx::query(
        "SELECT t.time, a.name AS from_name, CAST(t.from_account AS SIGNED) AS from_account, \
                b.name AS to_name, CAST(t.to_account AS SIGNED) AS to_account, \
                CAST(t.item_type AS SIGNED) AS item_type, CAST(t.`count` AS SIGNED) AS n, \
                CAST(t.contained_items AS SIGNED) AS contained, \
                CAST(t.coin_value AS SIGNED) AS coins \
         FROM an_item_transfers t \
         LEFT JOIN players a ON a.id = t.from_player \
         LEFT JOIN players b ON b.id = t.to_player \
         ORDER BY t.id DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| TransferRow {
            time: r.get("time"),
            from_name: r.get("from_name"),
            from_account: r.get("from_account"),
            to_name: r.get("to_name"),
            to_account: r.get("to_account"),
            item_type: r.get("item_type"),
            count: r.get("n"),
            contained_items: r.get("contained"),
            coin_value: r.get("coins"),
        })
        .collect())
}

pub struct AccountFlow {
    pub from_account: i64,
    pub to_account: i64,
    pub trades: i64,
    pub coins_sent: i64,
    pub items_sent: i64,
}

/// Account pairs that moved the most between them since `since`, one direction per row.
pub async fn top_account_flows(db: &Db, since: i64, limit: i64) -> Result<Vec<AccountFlow>> {
    let rows = sqlx::query(
        "SELECT CAST(from_account AS SIGNED) AS from_account, \
                CAST(to_account AS SIGNED) AS to_account, COUNT(*) AS trades, \
                CAST(SUM(coin_value) AS SIGNED) AS coins, \
                CAST(SUM(1 + contained_items) AS SIGNED) AS items \
         FROM an_item_transfers WHERE time >= ? AND from_account <> to_account \
         GROUP BY from_account, to_account ORDER BY coins DESC, items DESC LIMIT ?",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|r| AccountFlow {
            from_account: r.get("from_account"),
            to_account: r.get("to_account"),
            trades: r.get("trades"),
            coins_sent: r.get("coins"),
            items_sent: r.get("items"),
        })
        .collect())
}
