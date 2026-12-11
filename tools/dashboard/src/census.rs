//! Daily census of saved characters: how much gold and how many of each item exist in
//! inventories and depots. Runs here, from the database, so the game thread never has
//! to count anything. It sees what the last save of each character wrote.

use sqlx::Row;
use sqlx::mysql::MySqlPool;

/// Seconds between two censuses.
pub const CENSUS_INTERVAL_SECS: i64 = 86_400;

const GOLD_COIN: u16 = 3031;
const PLATINUM_COIN: u16 = 3035;
const CRYSTAL_COIN: u16 = 3043;

/// Gold value of `count` coins of `item_type` (0 for anything that is not a coin).
pub fn coin_value(item_type: u16, count: i64) -> i64 {
    let worth = match item_type {
        GOLD_COIN => 1,
        PLATINUM_COIN => 100,
        CRYSTAL_COIN => 10_000,
        _ => 0,
    };
    count.saturating_mul(worth)
}

pub async fn last_census_time(db: &MySqlPool) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query("SELECT MAX(time) AS t FROM an_gold_census")
        .fetch_one(db)
        .await
        .map(|r| r.get("t"))
}

/// Count every item type and all gold now, and store both under `now`.
pub async fn take_census(db: &MySqlPool, now: i64) -> Result<(), sqlx::Error> {
    let rows = sqlx::query(
        "SELECT itemtype, CAST(SUM(GREATEST(`count`, 1)) AS SIGNED) AS n FROM ( \
            SELECT itemtype, `count` FROM player_items \
            UNION ALL SELECT itemtype, `count` FROM player_depotitems \
         ) held GROUP BY itemtype",
    )
    .fetch_all(db)
    .await?;
    let counts: Vec<(u16, i64)> = rows
        .iter()
        .map(|r| (r.get("itemtype"), r.get("n")))
        .collect();
    let held_gold: i64 = counts.iter().map(|&(t, n)| coin_value(t, n)).sum();
    let bank_gold: i64 =
        sqlx::query("SELECT CAST(COALESCE(SUM(balance), 0) AS SIGNED) AS n FROM players")
            .fetch_one(db)
            .await?
            .get("n");

    let mut tx = db.begin().await?;
    sqlx::query("REPLACE INTO an_gold_census (time, held_gold, bank_gold) VALUES (?, ?, ?)")
        .bind(now)
        .bind(held_gold)
        .bind(bank_gold)
        .execute(&mut *tx)
        .await?;
    for chunk in counts.chunks(500) {
        let mut qb = sqlx::QueryBuilder::<sqlx::MySql>::new(
            "REPLACE INTO an_item_census (time, item_type, `count`) ",
        );
        qb.push_values(chunk, |mut b, &(item_type, n)| {
            b.push_bind(now).push_bind(item_type).push_bind(n);
        });
        qb.build().execute(&mut *tx).await?;
    }
    tx.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coins_are_valued_in_gold() {
        assert_eq!(coin_value(GOLD_COIN, 37), 37);
        assert_eq!(coin_value(PLATINUM_COIN, 5), 500);
        assert_eq!(coin_value(CRYSTAL_COIN, 2), 20_000);
        assert_eq!(coin_value(2854, 9), 0);
    }
}
