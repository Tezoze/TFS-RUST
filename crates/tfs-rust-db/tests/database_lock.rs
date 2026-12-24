//! One server per database, and what the database remembers about its world, against a real
//! MariaDB.
//!
//! Ignored by default (CI has no database). Run on an empty scratch database:
//! `TFS_TEST_DATABASE_URL=mysql://… cargo test -p tfs-rust-db --test database_lock -- --ignored`

use std::time::Duration;

use tfs_rust_db::{
    DatabaseLock, DbPool, DbPoolConnectOptions, ItemRecord, ItemStore, ItemTable, LastWorld,
    load_last_world, save_last_world,
};

async fn pool() -> DbPool {
    let url = std::env::var("TFS_TEST_DATABASE_URL").expect("TFS_TEST_DATABASE_URL");
    DbPool::connect(&url, &DbPoolConnectOptions::default())
        .await
        .expect("connect")
}

async fn migrated_pool() -> DbPool {
    let pool = pool().await;
    let dir = tfs_rust_db::resolve_migrations_dir().expect("migrations dir");
    tfs_rust_db::run_migrations(&pool, &dir)
        .await
        .expect("migrations");
    pool
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs an empty scratch MariaDB"]
async fn a_second_server_is_refused_until_the_first_one_stops() {
    let (one, two) = (pool().await, pool().await);
    let second = Duration::from_secs(1);
    let first = DatabaseLock::acquire(&one, second).await.expect("free");

    let refused = DatabaseLock::acquire(&two, second).await;
    let message = refused.err().expect("in use").to_string();
    assert!(message.contains("another server is running"), "{message}");

    // A server that starts while the old one is stopping waits for it.
    let waiting =
        tokio::spawn(async move { DatabaseLock::acquire(&two, Duration::from_secs(20)).await });
    tokio::time::sleep(Duration::from_millis(500)).await;
    drop(first);
    waiting.await.expect("task").expect("free again");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs an empty scratch MariaDB"]
async fn the_database_remembers_its_last_world() {
    let pool = migrated_pool().await;
    for (map, rules) in [("forgotten", "860"), ("map750", "740")] {
        let world = LastWorld {
            map: map.into(),
            rules: rules.into(),
        };
        save_last_world(&pool, &world).await.expect("save");
        assert_eq!(load_last_world(&pool).await.expect("load"), Some(world));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs an empty scratch MariaDB"]
async fn items_of_all_characters_are_counted_by_type() {
    let pool = migrated_pool().await;
    for sql in [
        "DELETE FROM accounts WHERE id = 9401",
        "INSERT INTO accounts (id, name, password) VALUES (9401, 'counter', 'x')",
        "INSERT INTO players (id, name, account_id, conditions) VALUES (9401, 'Counter', 9401, '')",
    ] {
        sqlx::query(sql).execute(pool.inner()).await.expect(sql);
    }
    let items = ItemStore::new(&pool);
    let item = |sid| ItemRecord {
        pid: 1,
        sid,
        itemtype: 64_001,
        count: 1,
        attributes: Vec::new(),
    };
    let tables = [ItemTable::Inventory, ItemTable::Depot, ItemTable::Inbox];
    for table in tables {
        items
            .save_items(9401, table, &[item(101), item(102)])
            .await
            .expect("save");
    }
    let counts = items.count_by_type().await.expect("count");
    assert!(counts.contains(&(64_001, 6)), "{counts:?}");
    sqlx::query("DELETE FROM accounts WHERE id = 9401")
        .execute(pool.inner())
        .await
        .expect("clean up");
}
