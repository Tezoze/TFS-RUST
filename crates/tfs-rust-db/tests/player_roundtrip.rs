//! Save then load one character against a real MariaDB: the batched spell and storage
//! inserts and the one-snapshot load.
//!
//! Ignored by default (CI has no database). Run on an empty scratch database:
//! `TFS_TEST_DATABASE_URL=mysql://… cargo test -p tfs-rust-db --test player_roundtrip -- --ignored`

use tfs_rust_db::pool::{DbPool, DbPoolConnectOptions};
use tfs_rust_db::{ItemRecord, PlayerSaveData, PlayerStore};

async fn exec(pool: &DbPool, sql: &'static str) {
    sqlx::query(sql)
        .execute(pool.inner())
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs an empty scratch MariaDB"]
async fn a_saved_character_loads_back_with_all_spells_storage_and_items() {
    let url = std::env::var("TFS_TEST_DATABASE_URL").expect("TFS_TEST_DATABASE_URL");
    let pool = DbPool::connect(&url, &DbPoolConnectOptions::default())
        .await
        .expect("connect");
    let dir = tfs_rust_db::resolve_migrations_dir().expect("migrations dir");
    tfs_rust_db::run_migrations(&pool, &dir)
        .await
        .expect("migrations");
    exec(&pool, "DELETE FROM accounts WHERE id = 9201").await;
    exec(
        &pool,
        "INSERT INTO accounts (id, name, password) VALUES (9201, 'roundtrip', 'x')",
    )
    .await;
    exec(
        &pool,
        "INSERT INTO players (id, name, account_id, conditions) VALUES (9201, 'Round Trip', 9201, '')",
    )
    .await;

    let store = PlayerStore::new(&pool);
    let loaded = store
        .load_player_full("Round Trip")
        .await
        .expect("load")
        .expect("character exists");
    assert!(loaded.spells.is_empty() && loaded.storage.is_empty());

    // More rows than one insert chunk (500), so the chunking is exercised.
    let spells: Vec<String> = (0..620).map(|i| format!("spell {i}")).collect();
    let storage: Vec<(u32, i32)> = (0..1203).map(|i| (10_000 + i, i as i32 - 600)).collect();
    let inventory: Vec<ItemRecord> = (0..40)
        .map(|i| ItemRecord {
            pid: if i == 0 { 3 } else { 101 },
            sid: 101 + i,
            itemtype: 2854,
            count: 1,
            attributes: vec![i as u8],
        })
        .collect();
    let mut player = loaded.player.clone();
    player.level = 77;
    let mut items = loaded.items.clone();
    items.inventory = inventory.clone();
    let data = PlayerSaveData {
        player,
        spells: spells.clone(),
        items,
        storage: storage.clone(),
        skip_depot_save: false,
    };
    store.save_player(&data).await.expect("save");
    // Saving twice replaces, never duplicates.
    store.save_player(&data).await.expect("second save");

    let back = store
        .load_player_full("Round Trip")
        .await
        .expect("load")
        .expect("character exists");
    assert_eq!(back.player.level, 77);
    let mut got_spells = back.spells.clone();
    got_spells.sort();
    let mut want_spells = spells;
    want_spells.sort();
    assert_eq!(got_spells, want_spells);
    let mut got_storage = back.storage.clone();
    got_storage.sort();
    assert_eq!(got_storage, storage);
    assert_eq!(back.items.inventory.len(), inventory.len());
    assert_eq!(back.items.inventory[7].attributes, vec![7u8]);

    assert!(
        store
            .load_player_full("Nobody Here")
            .await
            .unwrap()
            .is_none(),
        "an unknown name is None, not an error"
    );
    exec(&pool, "DELETE FROM accounts WHERE id = 9201").await;
}
