//! Ban lookups used by the login and game ports, against a real MariaDB.
//!
//! Ignored by default (CI has no database). Run on an empty scratch database:
//! `TFS_TEST_DATABASE_URL=mysql://… cargo test -p tfs-rust-db --test login_bans -- --ignored`
//!
//! 772 reference: `PerformRegistration` login codes 10, 11 and 12 (`communication.cc:775-794`).

use tfs_rust_db::pool::{DbPool, DbPoolConnectOptions};
use tfs_rust_db::{LoginRefusal, account_login_refusal, game_login_refusal};

const NOW: i64 = 1_000_000;

async fn exec(pool: &DbPool, sql: &'static str) {
    sqlx::query(sql)
        .execute(pool.inner())
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs an empty scratch MariaDB"]
async fn banished_accounts_names_and_ips_are_refused_until_the_ban_expires() {
    let url = std::env::var("TFS_TEST_DATABASE_URL").expect("TFS_TEST_DATABASE_URL");
    let pool = DbPool::connect(&url, &DbPoolConnectOptions::default())
        .await
        .expect("connect");
    let dir = tfs_rust_db::resolve_migrations_dir().expect("migrations dir");
    tfs_rust_db::run_migrations(&pool, &dir)
        .await
        .expect("migrations");

    exec(&pool, "DELETE FROM accounts WHERE id IN (9101, 9102)").await;
    exec(
        &pool,
        "DELETE FROM ip_bans WHERE ip IN (16777343, 33554559)",
    )
    .await;
    exec(
        &pool,
        "INSERT INTO accounts (id, name, password) VALUES (9101, 'ban-a', 'x'), (9102, 'ban-b', 'x')",
    )
    .await;
    exec(
        &pool,
        "INSERT INTO players (id, name, account_id, conditions) VALUES \
         (9101, 'Ban Gm', 9101, ''), (9102, 'Ban Target', 9102, ''), (9103, 'Ban Named', 9101, '')",
    )
    .await;

    // Nothing banned yet.
    assert_eq!(
        game_login_refusal(&pool, 9102, "Ban Target", 16777343, NOW)
            .await
            .unwrap(),
        None
    );

    // A running account ban refuses the character list and the game login.
    exec(
        &pool,
        "INSERT INTO account_bans (account_id, reason, banned_at, expires_at, banned_by) \
         VALUES (9102, 'test', 1, 1000500, 9101)",
    )
    .await;
    assert_eq!(
        account_login_refusal(&pool, 9102, 0, NOW).await.unwrap(),
        Some(LoginRefusal::AccountBanished)
    );
    assert_eq!(
        game_login_refusal(&pool, 9102, "Ban Target", 0, NOW)
            .await
            .unwrap(),
        Some(LoginRefusal::AccountBanished)
    );
    // Once it has expired the login goes through again.
    assert_eq!(
        game_login_refusal(&pool, 9102, "Ban Target", 0, 1_000_500)
            .await
            .unwrap(),
        None
    );
    // `expires_at = 0` never expires.
    exec(
        &pool,
        "UPDATE account_bans SET expires_at = 0 WHERE account_id = 9102",
    )
    .await;
    assert_eq!(
        game_login_refusal(&pool, 9102, "Ban Target", 0, i64::MAX)
            .await
            .unwrap(),
        Some(LoginRefusal::AccountBanished)
    );

    // A name lock refuses only that character.
    exec(
        &pool,
        "INSERT INTO player_namelocks (player_id, reason, namelocked_at, namelocked_by) \
         VALUES (9103, 'test', 1, 9101)",
    )
    .await;
    assert_eq!(
        game_login_refusal(&pool, 9101, "Ban Named", 0, NOW)
            .await
            .unwrap(),
        Some(LoginRefusal::NameLocked)
    );
    assert_eq!(
        game_login_refusal(&pool, 9101, "Ban Gm", 0, NOW)
            .await
            .unwrap(),
        None
    );

    // An IP ban refuses that address only; an unknown peer (0) is never matched.
    exec(
        &pool,
        "INSERT INTO ip_bans (ip, reason, banned_at, expires_at, banned_by) \
         VALUES (16777343, 'test', 1, 1000500, 9101)",
    )
    .await;
    assert_eq!(
        game_login_refusal(&pool, 9101, "Ban Gm", 16777343, NOW)
            .await
            .unwrap(),
        Some(LoginRefusal::IpBanished)
    );
    assert_eq!(
        account_login_refusal(&pool, 9101, 16777343, NOW)
            .await
            .unwrap(),
        Some(LoginRefusal::IpBanished)
    );
    assert_eq!(
        game_login_refusal(&pool, 9101, "Ban Gm", 33554559, NOW)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        game_login_refusal(&pool, 9101, "Ban Gm", 0, NOW)
            .await
            .unwrap(),
        None
    );

    exec(&pool, "DELETE FROM ip_bans WHERE ip = 16777343").await;
    exec(&pool, "DELETE FROM accounts WHERE id IN (9101, 9102)").await;
}

/// An expired account ban moves to the history in one step: gone from the bans, in the
/// history exactly once, also when the expiry runs again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs an empty scratch MariaDB"]
async fn an_expired_account_ban_moves_to_the_history_once() {
    let url = std::env::var("TFS_TEST_DATABASE_URL").expect("TFS_TEST_DATABASE_URL");
    let pool = DbPool::connect(&url, &DbPoolConnectOptions::default())
        .await
        .expect("connect");
    let dir = tfs_rust_db::resolve_migrations_dir().expect("migrations dir");
    tfs_rust_db::run_migrations(&pool, &dir)
        .await
        .expect("migrations");
    exec(&pool, "DELETE FROM accounts WHERE id = 9111").await;
    exec(
        &pool,
        "INSERT INTO accounts (id, name, password) VALUES (9111, 'expired', 'x')",
    )
    .await;
    exec(
        &pool,
        "INSERT INTO players (id, name, account_id, conditions) VALUES (9111, 'Expired Ban', 9111, '')",
    )
    .await;
    exec(
        &pool,
        "INSERT INTO account_bans (account_id, reason, banned_at, expires_at, banned_by) \
         VALUES (9111, 'old', 1, 500, 9111)",
    )
    .await;

    let count = async |sql: &'static str| {
        sqlx::query_scalar::<_, i64>(sql)
            .fetch_one(pool.inner())
            .await
            .expect("count")
    };
    tfs_rust_db::startup_ops::expire_ops_rows(&pool, 1_000)
        .await
        .expect("expire");
    tfs_rust_db::startup_ops::expire_ops_rows(&pool, 1_000)
        .await
        .expect("expire again");
    assert_eq!(
        count("SELECT COUNT(*) FROM account_bans WHERE account_id = 9111").await,
        0
    );
    assert_eq!(
        count(
            "SELECT COUNT(*) FROM account_ban_history WHERE account_id = 9111 AND expired_at = 500"
        )
        .await,
        1
    );
    exec(&pool, "DELETE FROM accounts WHERE id = 9111").await;
}
