//! A copy of a real database, put back, has the same rows.
//!
//! Needs a database without any table, which it drops and creates again, and `mariadb-dump` and
//! `mariadb` (or those of MySQL):
//! `TFS_TEST_DATABASE_URL=mysql://… cargo test -p tfs-rust-db --test backup_restore -- --ignored`

use std::collections::BTreeMap;

use sqlx::Row;
use tfs_rust_db::backup::restore;
use tfs_rust_db::{
    Backup, BackupSettings, BackupTarget, DbPool, DbPoolConnectOptions, NextUpdate,
    default_migrations_dir, next_update, run_migrations,
};

async fn tables(db: &DbPool) -> Vec<String> {
    let names = "SELECT CAST(table_name AS CHAR) FROM information_schema.tables \
                 WHERE table_schema = DATABASE()";
    let names = sqlx::query_scalar(names).fetch_all(db.inner());
    names.await.expect("tables")
}

/// A number for all rows of each table.
async fn checksums(db: &DbPool) -> BTreeMap<String, Option<i64>> {
    let mut sums = BTreeMap::new();
    for table in tables(db).await {
        let sum = sqlx::AssertSqlSafe(format!("CHECKSUM TABLE `{table}` EXTENDED"));
        let sum = sqlx::query(sum).fetch_one(db.inner()).await.expect("sum");
        sums.insert(table, sum.get("Checksum"));
    }
    sums
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs an empty scratch MariaDB"]
async fn a_copy_put_back_has_the_same_rows() {
    let url = std::env::var("TFS_TEST_DATABASE_URL").expect("TFS_TEST_DATABASE_URL");
    let db = DbPool::connect(&url, &DbPoolConnectOptions::default())
        .await
        .expect("connect");
    assert!(tables(&db).await.is_empty(), "not an empty database");
    let migrations = default_migrations_dir();
    // Nothing in it that a copy could save.
    let next = next_update(&db, &migrations).await.expect("update");
    assert_eq!(next, NextUpdate::Nothing);
    run_migrations(&db, &migrations).await.expect("migrations");
    let next = next_update(&db, &migrations).await.expect("update");
    assert_eq!(next, NextUpdate::Nothing);

    // Text of all kinds, and every byte there is.
    let words = "'); -- \\ \"não\" 龍 🐉 \r\n\t%";
    let bytes: Vec<u8> = (0..=255).cycle().take(60_000).collect();
    sqlx::query("INSERT INTO accounts (id, name, password) VALUES (1, 'a', ?)")
        .bind("0123456789012345678901234567890123456789")
        .execute(db.inner())
        .await
        .expect("account");
    sqlx::query("INSERT INTO players (id, name, account_id, conditions) VALUES (1, 'K', 1, ?)")
        .bind(&bytes)
        .execute(db.inner())
        .await
        .expect("player");
    sqlx::query("INSERT INTO account_ban_history VALUES (1, 1, ?, 1, 2, 1)")
        .bind(words)
        .execute(db.inner())
        .await
        .expect("text");
    let before = checksums(&db).await;
    let files = std::fs::read_dir(&migrations).expect("migrations").count();

    let folder = std::env::temp_dir().join(format!("tfs-backup-restore-{}", std::process::id()));
    let target = BackupTarget::from_url(&url).expect("url");
    let settings = BackupSettings {
        folder: folder.clone(),
        keep_recent: 1,
        keep_days: 1,
    };
    let backup = Backup::new(target.clone(), settings);
    let file = tokio::task::spawn_blocking(move || backup.copy())
        .await
        .expect("task")
        .expect("copy");

    // Never over something.
    let refused = restore(&target, &db, &file).await.expect_err("not empty");
    assert!(refused.to_string().contains("not empty"), "{refused}");
    assert_eq!(checksums(&db).await, before);

    let name = target.database();
    for sql in ["DROP DATABASE", "CREATE DATABASE"] {
        let sql = sqlx::AssertSqlSafe(format!("{sql} `{name}`"));
        sqlx::query(sql)
            .execute(db.inner())
            .await
            .expect("empty it");
    }
    // The old connections have no database now.
    db.inner().close().await;
    let db = DbPool::connect(&url, &DbPoolConnectOptions::default())
        .await
        .expect("connect");
    restore(&target, &db, &file).await.expect("restore");
    assert_eq!(checksums(&db).await, before);
    let read = "SELECT reason, conditions FROM players JOIN account_ban_history USING (account_id)";
    let read: (String, Vec<u8>) = sqlx::query_as(read)
        .fetch_one(db.inner())
        .await
        .expect("player");
    assert!(read == (words.to_owned(), bytes));

    // As an older server, an error in the middle of an update, and no server of ours left it.
    for (sql, expected) in [
        ("SELECT 1", NextUpdate::Nothing),
        (
            "DELETE FROM _sqlx_migrations ORDER BY version DESC LIMIT 2",
            NextUpdate::Migrations(2),
        ),
        (
            "UPDATE _sqlx_migrations SET success = 0 ORDER BY version DESC LIMIT 1",
            NextUpdate::Again,
        ),
        ("DROP TABLE _sqlx_migrations", NextUpdate::Migrations(files)),
    ] {
        sqlx::query(sql).execute(db.inner()).await.expect(sql);
        let next = next_update(&db, &migrations).await.expect("update");
        assert_eq!(next, expected, "{sql}");
    }

    std::fs::remove_dir_all(&folder).expect("clean up");
}
