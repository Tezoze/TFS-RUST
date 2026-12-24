//! One server per database. Two would load the same characters and houses, and each save
//! would overwrite the other's.
//!
//! The lock is MariaDB's own (`GET_LOCK`), held by one connection that does nothing else. The
//! database frees it as soon as that connection closes, so a crash never leaves it behind.

use std::time::{Duration, Instant};

use sqlx::{ConnectOptions, MySqlConnection};
use tokio::task::JoinHandle;
use tracing::{error, info, warn};

use crate::error::{DbError, Result};
use crate::pool::DbPool;

/// A lock name holds 64 characters at most, so the database name goes in as a hash.
const TAKE: &str = "SELECT GET_LOCK(CONCAT('tfs-rust:', MD5(DATABASE())), 0)";
const STILL_HELD: &str =
    "SELECT COALESCE(IS_USED_LOCK(CONCAT('tfs-rust:', MD5(DATABASE()))) = CONNECTION_ID(), 0)";

/// How often the lock is checked. It also keeps the connection from being closed as idle
/// (`wait_timeout`, eight hours by default), which would free the lock.
const CHECK_EVERY: Duration = Duration::from_secs(30);

/// The lock on a database, held until this is dropped.
pub struct DatabaseLock {
    keeper: JoinHandle<()>,
}

impl Drop for DatabaseLock {
    fn drop(&mut self) {
        self.keeper.abort();
    }
}

impl DatabaseLock {
    /// Lock the database of `pool`, waiting up to `wait` for a server that is just stopping.
    /// Runs on the current runtime until dropped.
    pub async fn acquire(pool: &DbPool, wait: Duration) -> Result<Self> {
        let mut held = open(pool).await?;
        let give_up = Instant::now() + wait;
        let mut told = false;
        while !take(&mut held).await? {
            if !std::mem::replace(&mut told, true) {
                info!(
                    seconds = wait.as_secs(),
                    "database is in use by another server; waiting for it to stop"
                );
            }
            if Instant::now() >= give_up {
                return Err(DbError::Invalid(
                    "another server is running on this database. Two servers would overwrite \
                     each other's characters and houses. Stop the other one, or give this one \
                     its own database (config.lua mysqlDatabase, or DATABASE_URL)"
                        .into(),
                ));
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let keeper = tokio::spawn(keep(pool.clone(), held, CHECK_EVERY));
        Ok(Self { keeper })
    }
}

async fn open(pool: &DbPool) -> Result<MySqlConnection> {
    Ok(pool.inner().connect_options().connect().await?)
}

async fn take(connection: &mut MySqlConnection) -> Result<bool> {
    let got: Option<i64> = sqlx::query_scalar(TAKE).fetch_one(connection).await?;
    // 1: ours, 0: somebody else's, NULL: the database could not say.
    Ok(got == Some(1))
}

async fn still_held(connection: &mut MySqlConnection) -> Result<bool> {
    let held: i64 = sqlx::query_scalar(STILL_HELD).fetch_one(connection).await?;
    Ok(held == 1)
}

/// Check the lock again and again, and take it back after the database was restarted or the
/// connection broke. The server goes on meanwhile: stopping it would lose more.
async fn keep(pool: DbPool, mut connection: MySqlConnection, every: Duration) {
    loop {
        tokio::time::sleep(every).await;
        if matches!(still_held(&mut connection).await, Ok(true)) {
            continue;
        }
        warn!("the lock on the database is gone; taking it again");
        let again = async {
            connection = open(&pool).await?;
            take(&mut connection).await
        };
        match again.await {
            Ok(true) => info!("the database is locked again"),
            Ok(false) => error!(
                "ANOTHER SERVER IS RUNNING ON THIS DATABASE. Stop one of the two: they overwrite \
                 each other's characters and houses"
            ),
            Err(e) => warn!(error = %e, "the database cannot be locked yet"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::DbPoolConnectOptions;

    const HOLDER: &str = "SELECT IS_USED_LOCK(CONCAT('tfs-rust:', MD5(DATABASE())))";

    async fn holder(pool: &DbPool) -> Option<i64> {
        sqlx::query_scalar(HOLDER)
            .fetch_one(pool.inner())
            .await
            .expect("holder")
    }

    /// `TFS_TEST_DATABASE_URL=mysql://root:… cargo test -p tfs-rust-db --lib lock -- --ignored`
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "needs a scratch MariaDB"]
    async fn a_lost_lock_is_taken_back() {
        let url = std::env::var("TFS_TEST_DATABASE_URL").expect("TFS_TEST_DATABASE_URL");
        let pool = DbPool::connect(&url, &DbPoolConnectOptions::default())
            .await
            .expect("connect");
        let mut held = open(&pool).await.expect("open");
        assert!(take(&mut held).await.expect("take"));
        let keeper = tokio::spawn(keep(pool.clone(), held, Duration::from_millis(100)));

        let first = holder(&pool).await.expect("held");
        sqlx::query("KILL ?")
            .bind(first)
            .execute(pool.inner())
            .await
            .expect("kill");
        tokio::time::sleep(Duration::from_secs(1)).await;
        let second = holder(&pool).await.expect("held again");
        assert_ne!(first, second);
        keeper.abort();
    }
}
