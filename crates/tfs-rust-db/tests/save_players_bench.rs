//! Timing for the periodic online save: N characters written in one transaction.
//!
//! Ignored by default; needs a seeded database (`scripts/seed_bench_accounts.py`, names
//! `Test`, `Test1`, …). Run with:
//! `TFS_BENCH_DATABASE_URL=mysql://… TFS_BENCH_PLAYERS=1000 cargo test -p tfs-rust-db
//!  --release --test save_players_bench -- --ignored --nocapture`
//! `TFS_BENCH_WITH_DEPOT=1` also rewrites every depot (worst case: everyone opened one).

use std::time::Instant;

use tfs_rust_db::player::{PlayerSaveData, PlayerStore};
use tfs_rust_db::pool::{DbPool, DbPoolConnectOptions};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs a seeded MariaDB"]
async fn save_players_in_one_transaction() {
    let url = std::env::var("TFS_BENCH_DATABASE_URL").expect("TFS_BENCH_DATABASE_URL");
    let n: usize = std::env::var("TFS_BENCH_PLAYERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1000);
    let with_depot = std::env::var("TFS_BENCH_WITH_DEPOT").is_ok_and(|v| v == "1");
    let pool = DbPool::connect(&url, &DbPoolConnectOptions::default())
        .await
        .expect("connect");
    let store = PlayerStore::new(&pool);

    let load_started = Instant::now();
    let mut datas = Vec::with_capacity(n);
    for i in 0..n {
        let name = if i == 0 {
            "Test".to_string()
        } else {
            format!("Test{i}")
        };
        let loaded = store
            .load_player_full(&name)
            .await
            .expect("load")
            .expect("seeded character");
        datas.push(PlayerSaveData {
            player: loaded.player,
            spells: loaded.spells,
            items: loaded.items,
            storage: loaded.storage,
            skip_depot_save: !with_depot,
        });
    }
    println!(
        "loaded {n} players one by one in {} ms",
        load_started.elapsed().as_millis()
    );
    let rows: usize = datas
        .iter()
        .map(|d| d.items.inventory.len() + if with_depot { d.items.depot.len() } else { 0 })
        .sum();

    for round in 0..3 {
        let t = Instant::now();
        store.save_players(&datas).await.expect("save");
        println!(
            "round {round}: {n} players, {rows} item rows, depot={with_depot}: {} ms",
            t.elapsed().as_millis()
        );
    }
}

/// One player save that also replaces two houses' tile rows, leaving other houses alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs a seeded MariaDB"]
async fn player_save_replaces_only_its_houses_rows() {
    use tfs_rust_db::{HouseStore, HouseTilesSave, TileStoreRow};
    let url = std::env::var("TFS_BENCH_DATABASE_URL").expect("TFS_BENCH_DATABASE_URL");
    let pool = DbPool::connect(&url, &DbPoolConnectOptions::default())
        .await
        .expect("connect");
    let houses = HouseStore::new(&pool);
    let store = PlayerStore::new(&pool);
    let before = houses.load_tile_store().await.expect("load tile_store");
    houses
        .replace_all_tile_store(&[
            TileStoreRow::new(1, vec![1]),
            TileStoreRow::new(2, vec![2]),
            TileStoreRow::new(3, vec![3]),
        ])
        .await
        .expect("seed tile_store");
    let loaded = store
        .load_player_full("Test")
        .await
        .expect("load")
        .expect("seeded character");
    let data = PlayerSaveData {
        player: loaded.player,
        spells: loaded.spells,
        items: loaded.items,
        storage: loaded.storage,
        skip_depot_save: true,
    };
    let save = HouseTilesSave {
        house_ids: vec![1, 2],
        rows: vec![
            TileStoreRow::new(1, vec![10]),
            TileStoreRow::new(1, vec![11]),
        ],
    };
    store
        .save_players_and_houses(&[data], &save)
        .await
        .expect("save");
    let mut after: Vec<(u32, Vec<u8>)> = houses
        .load_tile_store()
        .await
        .expect("reload")
        .into_iter()
        .map(|r| (r.house_id_u32(), r.data))
        .collect();
    after.sort();
    houses
        .replace_all_tile_store(&before)
        .await
        .expect("restore");
    assert_eq!(
        after,
        vec![(1, vec![10]), (1, vec![11]), (3, vec![3])],
        "house 2 emptied, house 3 untouched"
    );
}
