//! `schema.sql` must stay the baseline: the server adopts it as migration
//! 20240101000000 and then runs every later migration on top of it.

use std::fs;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Column names of each table `sql` creates: `(table, columns)`.
fn created_tables(sql: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let mut open = false;
    for line in sql.lines() {
        let line = line.trim_start();
        if line.to_ascii_uppercase().starts_with("CREATE TABLE") {
            if let Some(name) = line.split('`').nth(1) {
                out.push((name.to_owned(), Vec::new()));
                open = true;
            }
        } else if line.starts_with(')') {
            open = false;
        } else if open
            && line.starts_with('`')
            && let Some(column) = line.split('`').nth(1)
            && let Some((_, columns)) = out.last_mut()
        {
            columns.push(column.to_owned());
        }
    }
    out
}

/// `(table, column)` for every ``ALTER TABLE `t` … ADD COLUMN `c` `` in `sql`.
fn added_columns(sql: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut table: Option<String> = None;
    for line in sql.lines() {
        let line = line.trim_start();
        let upper = line.to_ascii_uppercase();
        if upper.starts_with("ALTER TABLE") {
            table = line.split('`').nth(1).map(str::to_owned);
        }
        if let (Some(t), Some(at)) = (&table, upper.find("ADD COLUMN"))
            && let Some(column) = line[at..].split('`').nth(1)
        {
            out.push((t.clone(), column.to_owned()));
        }
        if line.ends_with(';') {
            table = None;
        }
    }
    out
}

/// A column that a later migration adds must not already be in `schema.sql`: the
/// server adopts a database made from `schema.sql` as the baseline and then runs every
/// later migration, so the `ADD COLUMN` fails with "Duplicate column name" and the
/// server does not start.
#[test]
fn schema_sql_holds_no_column_a_later_migration_adds() {
    let root = repo_root();
    let schema = fs::read_to_string(root.join("schema.sql")).expect("schema.sql");
    let in_schema = created_tables(&schema);
    assert!(
        in_schema
            .iter()
            .any(|(t, columns)| t == "players" && columns.iter().any(|c| c == "name"))
    );

    let dir = root.join("crates/tfs-rust-db/migrations");
    let mut checked = 0;
    for entry in fs::read_dir(dir).expect("migrations dir") {
        let path = entry.expect("entry").path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("20240101000000") || !name.ends_with(".sql") {
            continue;
        }
        let sql = fs::read_to_string(&path).expect("migration");
        for (table, column) in added_columns(&sql) {
            checked += 1;
            let present = in_schema
                .iter()
                .any(|(t, columns)| *t == table && columns.contains(&column));
            assert!(
                !present,
                "schema.sql already has `{table}`.`{column}`, which migration {name} adds; \
                 keep post-baseline tables and columns out of schema.sql"
            );
        }
    }
    assert!(
        checked > 10,
        "the ADD COLUMN scan found only {checked} columns"
    );
}

/// Run on an empty scratch database:
/// `TFS_TEST_DATABASE_URL=mysql://… cargo test -p tfs-rust-db --test schema_baseline -- --ignored`
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs an empty scratch MariaDB"]
async fn a_database_made_from_schema_sql_takes_every_migration() {
    use tfs_rust_db::pool::{DbPool, DbPoolConnectOptions};

    let url = std::env::var("TFS_TEST_DATABASE_URL").expect("TFS_TEST_DATABASE_URL");
    let pool = DbPool::connect(&url, &DbPoolConnectOptions::default())
        .await
        .expect("connect");
    let schema = fs::read_to_string(repo_root().join("schema.sql")).expect("schema.sql");
    // The triggers need the client's DELIMITER command; the tables are enough here.
    let tables = schema.split("DELIMITER //").next().expect("tables part");
    sqlx::raw_sql(sqlx::AssertSqlSafe(tables.to_owned()))
        .execute(pool.inner())
        .await
        .expect("schema.sql");

    let dir = tfs_rust_db::resolve_migrations_dir().expect("migrations dir");
    tfs_rust_db::run_migrations(&pool, &dir)
        .await
        .expect("migrations on top of schema.sql");

    let has_column: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM information_schema.columns WHERE table_schema = DATABASE() \
         AND table_name = 'an_player_activity' AND column_name = 'exp_gained'",
    )
    .fetch_optional(pool.inner())
    .await
    .expect("probe");
    assert!(has_column.is_some());
}
