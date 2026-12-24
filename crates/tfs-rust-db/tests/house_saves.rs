//! The house writes that must be all-or-nothing against a real MariaDB: an offline rent
//! or auction payment with its house row, and the whole-world house save.
//!
//! Ignored by default (CI has no database). Run on an empty scratch database:
//! `TFS_TEST_DATABASE_URL=mysql://… cargo test -p tfs-rust-db --test house_saves -- --ignored`

use tfs_rust_db::pool::{DbPool, DbPoolConnectOptions};
use tfs_rust_db::{
    HouseInfoUpsert, HouseListRow, HouseStore, HouseWorldSave, ItemRecord, ItemStore, ItemTable,
    TileStoreRow,
};

async fn exec(pool: &DbPool, sql: &'static str) {
    sqlx::query(sql)
        .execute(pool.inner())
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
}

async fn scratch_pool() -> DbPool {
    let url = std::env::var("TFS_TEST_DATABASE_URL").expect("TFS_TEST_DATABASE_URL");
    let pool = DbPool::connect(&url, &DbPoolConnectOptions::default())
        .await
        .expect("connect");
    let dir = tfs_rust_db::resolve_migrations_dir().expect("migrations dir");
    tfs_rust_db::run_migrations(&pool, &dir)
        .await
        .expect("migrations");
    pool
}

fn house(id: u32, owner: u32, paid: u32, name: &str) -> HouseInfoUpsert {
    HouseInfoUpsert {
        id,
        owner,
        paid,
        warnings: 0,
        name: name.to_string(),
        rent: 500,
        town_id: 1,
        bid: 0,
        bid_end: 0,
        last_bid: 0,
        highest_bidder: 0,
        size: 10,
        beds: 1,
        last_transition: 0,
    }
}

fn gold(count: i16) -> ItemRecord {
    ItemRecord {
        pid: 1,
        sid: 101,
        itemtype: 3031,
        count,
        attributes: Vec::new(),
    }
}

async fn paid_of(pool: &DbPool, house_id: i32) -> i64 {
    sqlx::query_scalar::<_, i64>("SELECT CAST(paid AS SIGNED) FROM houses WHERE id = ?")
        .bind(house_id)
        .fetch_one(pool.inner())
        .await
        .expect("house row")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs an empty scratch MariaDB"]
async fn a_rent_payment_writes_the_depot_and_the_house_row_together() {
    let pool = scratch_pool().await;
    exec(&pool, "DELETE FROM accounts WHERE id = 9301").await;
    exec(&pool, "DELETE FROM houses WHERE id = 9301").await;
    exec(
        &pool,
        "INSERT INTO accounts (id, name, password) VALUES (9301, 'renter', 'x')",
    )
    .await;
    exec(
        &pool,
        "INSERT INTO players (id, name, account_id, conditions) VALUES (9301, 'Renter', 9301, '')",
    )
    .await;
    let houses = HouseStore::new(&pool);
    let items = ItemStore::new(&pool);
    houses
        .upsert_house_info(&[house(9301, 9301, 1000, "Rent Test")])
        .await
        .expect("seed house");
    items
        .save_items(9301, ItemTable::Depot, &[gold(100)])
        .await
        .expect("seed depot");

    houses
        .pay_from_depot(9301, &[gold(40)], &house(9301, 9301, 2000, "Rent Test"))
        .await
        .expect("payment");
    let depot = items
        .load_items(9301, ItemTable::Depot)
        .await
        .expect("depot");
    assert_eq!(depot.len(), 1);
    assert_eq!(depot[0].count, 40);
    assert_eq!(paid_of(&pool, 9301).await, 2000);

    // A house row the database refuses (name over the column) must leave the depot
    // untouched: the payment is one transaction.
    let too_long = "x".repeat(400);
    let refused = houses
        .pay_from_depot(9301, &[gold(1)], &house(9301, 9301, 3000, &too_long))
        .await;
    assert!(refused.is_err(), "over-long house name must be refused");
    let depot = items
        .load_items(9301, ItemTable::Depot)
        .await
        .expect("depot");
    assert_eq!(depot[0].count, 40, "depot rolled back with the house row");
    assert_eq!(paid_of(&pool, 9301).await, 2000);

    exec(&pool, "DELETE FROM accounts WHERE id = 9301").await;
    exec(&pool, "DELETE FROM houses WHERE id = 9301").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs an empty scratch MariaDB"]
async fn the_world_house_save_replaces_tiles_info_and_lists() {
    let pool = scratch_pool().await;
    exec(&pool, "DELETE FROM houses WHERE id IN (9311, 9312)").await;
    exec(&pool, "DELETE FROM accounts WHERE id = 9311").await;
    exec(
        &pool,
        "INSERT INTO accounts (id, name, password) VALUES (9311, 'evicted', 'x')",
    )
    .await;
    exec(
        &pool,
        "INSERT INTO players (id, name, account_id, conditions) VALUES (9311, 'Evicted', 9311, '')",
    )
    .await;
    let items = ItemStore::new(&pool);
    let houses = HouseStore::new(&pool);
    houses
        .upsert_house_info(&[house(9311, 0, 0, "World A"), house(9312, 0, 0, "World B")])
        .await
        .expect("seed houses");
    let save = HouseWorldSave {
        tiles: vec![
            TileStoreRow::new(9311, vec![1, 2, 3]),
            TileStoreRow::new(9312, vec![4]),
        ],
        info: vec![house(9311, 0, 77, "World A"), house(9312, 0, 88, "World B")],
        lists: vec![HouseListRow::new(9311, 256, "Friend".to_string())],
    };
    houses
        .save_world(&save, &[(9311, vec![gold(5)])])
        .await
        .expect("world save");
    let depot = items
        .load_items(9311, ItemTable::Depot)
        .await
        .expect("depot");
    assert_eq!(depot.len(), 1, "the depot rows commit with the houses");

    let tiles = houses.load_tile_store().await.expect("tiles");
    let mine: Vec<_> = tiles
        .iter()
        .filter(|t| matches!(t.house_id_u32(), 9311 | 9312))
        .collect();
    assert_eq!(mine.len(), 2);
    assert_eq!(tiles.len(), 2, "rows of other houses are replaced too");
    assert_eq!(paid_of(&pool, 9311).await, 77);
    assert_eq!(paid_of(&pool, 9312).await, 88);
    let lists = houses.load_house_lists().await.expect("lists");
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[0].list, "Friend");

    // The list rows are written last. One the database refuses (no such house) rolls
    // the info and tile rows back as well, and the depot written with them.
    let bad = HouseWorldSave {
        tiles: vec![TileStoreRow::new(9311, vec![9])],
        info: vec![house(9311, 0, 99, "World A")],
        lists: vec![HouseListRow::new(9399, 256, "Nobody".to_string())],
    };
    assert!(
        houses
            .save_world(&bad, &[(9311, vec![gold(5), gold(6)])])
            .await
            .is_err()
    );
    let depot = items
        .load_items(9311, ItemTable::Depot)
        .await
        .expect("depot");
    assert_eq!(depot.len(), 1, "depot rolled back with the houses");
    assert_eq!(houses.load_tile_store().await.expect("tiles").len(), 2);
    assert_eq!(paid_of(&pool, 9311).await, 77);
    assert_eq!(houses.load_house_lists().await.expect("lists").len(), 1);

    exec(&pool, "DELETE FROM tile_store").await;
    exec(&pool, "DELETE FROM house_lists").await;
    exec(&pool, "DELETE FROM houses WHERE id IN (9311, 9312)").await;
    exec(&pool, "DELETE FROM accounts WHERE id = 9311").await;
}

/// 7.72 takes the houses of free accounts at every start. With `freePremium = true` every
/// account is premium, so only houses of deleted characters are taken.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs an empty scratch MariaDB"]
async fn free_premium_keeps_the_houses_of_accounts_without_premium_time() {
    let pool = scratch_pool().await;
    exec(&pool, "DELETE FROM accounts WHERE id IN (9341, 9342)").await;
    exec(
        &pool,
        "INSERT INTO accounts (id, name, password, premium_ends_at) \
         VALUES (9341, 'freeacc', 'x', 0), (9342, 'paidacc', 'x', 4000000000)",
    )
    .await;
    exec(
        &pool,
        "INSERT INTO players (id, name, account_id, conditions, deletion) VALUES \
         (9341, 'Free', 9341, '', 0), (9342, 'Paid', 9342, '', 0), (9343, 'Gone', 9342, '', 1)",
    )
    .await;
    let houses = HouseStore::new(&pool);
    houses
        .upsert_house_info(&[
            house(9341, 9341, 1000, "Free"),
            house(9342, 9342, 1000, "Paid"),
            house(9343, 9343, 1000, "Gone"),
        ])
        .await
        .expect("seed houses");

    let evicted = async |free_premium| {
        let mut ids: Vec<u32> = houses
            .policy_eviction_rows(free_premium)
            .await
            .expect("rows")
            .into_iter()
            .map(|(id, _)| id)
            .filter(|id| (9341..=9343).contains(id))
            .collect();
        ids.sort_unstable();
        ids
    };
    assert_eq!(evicted(false).await, [9341, 9343]);
    assert_eq!(evicted(true).await, [9343]);
}
