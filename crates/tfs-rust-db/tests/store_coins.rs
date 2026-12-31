//! Coins of the Store against a real MariaDB.
//!
//! Ignored by default (CI has no database). Run on an empty scratch database:
//! `TFS_TEST_DATABASE_URL=mysql://… cargo test -p tfs-rust-db --test store_coins -- --ignored`

use tfs_rust_common::store::{CoinBalance, CoinEntryKind};
use tfs_rust_db::pool::{DbPool, DbPoolConnectOptions};
use tfs_rust_db::store::{CoinOutcome, CoinStore};

async fn exec(pool: &DbPool, sql: &'static str) {
    sqlx::query(sql)
        .execute(pool.inner())
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs an empty scratch MariaDB"]
async fn coins_are_paid_given_and_remembered() {
    let url = std::env::var("TFS_TEST_DATABASE_URL").expect("TFS_TEST_DATABASE_URL");
    let pool = DbPool::connect(&url, &DbPoolConnectOptions::default())
        .await
        .expect("connect");
    let dir = tfs_rust_db::resolve_migrations_dir().expect("migrations dir");
    tfs_rust_db::run_migrations(&pool, &dir)
        .await
        .expect("migrations");
    exec(&pool, "DELETE FROM accounts WHERE id IN (9301, 9302)").await;
    exec(
        &pool,
        "INSERT INTO accounts (id, name, password) VALUES (9301, 'coins1', ''), (9302, 'coins2', '')",
    )
    .await;
    exec(
        &pool,
        "INSERT INTO players (id, name, account_id, conditions) VALUES \
         (9301, 'Coin Giver', 9301, ''), (9302, 'Coin Taker', 9302, '')",
    )
    .await;
    let coins = CoinStore::new(&pool);
    let of = |total, transferable| CoinBalance {
        total,
        transferable,
    };
    assert_eq!(coins.balance(9301).await.expect("none"), of(0, 0));
    let kind = CoinEntryKind::None;
    for (amount, transferable) in [(100, false), (50, true)] {
        coins
            .add(9301, amount, transferable, kind, "Test", 1)
            .await
            .expect("add");
    }
    assert_eq!(
        coins.pay(9301, 151, "Dear", None, 2).await.expect("pay"),
        CoinOutcome::TooFew
    );
    assert_eq!(
        coins.pay(9301, 120, "Mount", None, 2).await.expect("pay"),
        CoinOutcome::Done(of(30, 30)),
        "the ones for the Store go first"
    );
    let taken = coins.pay(9301, 10, "Name", Some((9301, "coin taker")), 3);
    assert_eq!(taken.await.expect("name"), CoinOutcome::NameTaken);
    let renamed = coins.pay(9301, 10, "Name", Some((9301, "Coin Baron")), 3);
    assert_eq!(renamed.await.expect("name"), CoinOutcome::Done(of(20, 20)));
    let own = coins.gift(9301, "Coin Baron", "Coin Baron", 5, 4).await;
    assert_eq!(own.expect("own").0, CoinOutcome::NoReceiver);
    let gift = coins.gift(9301, "Coin Baron", "coin TAKER", 15, 4).await;
    assert_eq!(
        gift.expect("gift"),
        (
            CoinOutcome::Done(of(5, 5)),
            Some((9302, "Coin Taker".to_string()))
        )
    );
    assert_eq!(coins.balance(9302).await.expect("taker"), of(15, 15));
    let back = coins.refund(9301, 7, "Mount", 5).await.expect("refund");
    assert_eq!(back, of(12, 5));
    let (pages, entries) = coins.history(9301, 0, 4).await.expect("history");
    let amounts: Vec<(i64, u8)> = entries.iter().map(|e| (e.amount, e.kind)).collect();
    assert_eq!(
        (pages, amounts),
        (2, vec![(7, 2), (-15, 1), (-10, 0), (-120, 0)])
    );
    exec(&pool, "DELETE FROM accounts WHERE id IN (9301, 9302)").await;
}
