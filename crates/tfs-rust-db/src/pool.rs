use crate::error::{DbError, Result};
use sqlx::mysql::{MySqlConnectOptions, MySqlPool, MySqlPoolOptions};
use std::time::Duration;
use tokio::time::sleep;
use tracing::{info, warn};

/// Options for [`MySqlPoolOptions`] (shared with TFS `config.lua` `mysqlConnection*` pool keys).
#[derive(Debug, Clone)]
pub struct DbPoolConnectOptions {
    pub min_connections: u32,
    pub max_connections: u32,
    /// How long a connection may sit idle in the pool before it is closed (`None` = no idle limit).
    pub idle_timeout: Option<Duration>,
    /// Max time to wait for a free connection from the pool.
    pub acquire_timeout: Duration,
}

impl Default for DbPoolConnectOptions {
    fn default() -> Self {
        Self {
            min_connections: 1,
            max_connections: 5,
            idle_timeout: Some(Duration::from_secs(300)),
            acquire_timeout: Duration::from_secs(10),
        }
    }
}

/// The `config.lua` `mysql*` connection values.
#[derive(Debug, Clone, Copy)]
pub struct DbConnectParts<'a> {
    pub host: &'a str,
    pub port: u16,
    pub user: &'a str,
    pub password: &'a str,
    pub database: &'a str,
    /// A socket file on this computer, in place of host and port.
    pub socket: Option<&'a str>,
}

impl DbConnectParts<'_> {
    fn to_connect_options(self) -> MySqlConnectOptions {
        let mut o = MySqlConnectOptions::new()
            .host(self.host)
            .port(self.port)
            .username(self.user)
            .database(self.database);
        if !self.password.is_empty() {
            o = o.password(self.password);
        }
        if let Some(path) = self.socket {
            o = o.socket(path);
        }
        o
    }
}

#[derive(Clone)]
pub struct DbPool {
    pool: MySqlPool,
}

impl DbPool {
    /// Connect using explicit pool tuning (e.g. from `config.lua` `mysqlConnectionPoolSize`, …).
    pub async fn connect(url: &str, options: &DbPoolConnectOptions) -> Result<Self> {
        let connect: MySqlConnectOptions =
            url.parse().map_err(|e: sqlx::Error| DbError::from(e))?;
        Self::connect_with(connect, options).await
    }

    /// Connect from the separate `config.lua` `mysql*` values. Nothing is spliced into a
    /// URL, so a password may hold `@`, `:`, `/`, `#`, `%` or `?` (audit M6).
    pub async fn connect_parts(
        parts: &DbConnectParts<'_>,
        options: &DbPoolConnectOptions,
    ) -> Result<Self> {
        Self::connect_with(parts.to_connect_options(), options).await
    }

    async fn connect_with(
        connect: MySqlConnectOptions,
        options: &DbPoolConnectOptions,
    ) -> Result<Self> {
        let min_connections = options.min_connections.min(options.max_connections);
        let mut builder = MySqlPoolOptions::new()
            .min_connections(min_connections)
            .max_connections(options.max_connections)
            .acquire_timeout(options.acquire_timeout);
        builder = builder.idle_timeout(options.idle_timeout);
        let pool = builder.connect_with(connect).await?;

        let idle_label = options
            .idle_timeout
            .map_or_else(|| "none".to_string(), |d| d.as_secs().to_string());
        info!(
            min = min_connections,
            max = options.max_connections,
            idle_timeout_secs = %idle_label,
            acquire_timeout_secs = options.acquire_timeout.as_secs(),
            "Connected to MariaDB (pooled)"
        );
        Ok(Self { pool })
    }

    pub fn inner(&self) -> &MySqlPool {
        &self.pool
    }

    /// Lazy pool for unit tests that never execute SQL.
    #[doc(hidden)]
    pub fn lazy_for_tests() -> Result<Self> {
        let pool = MySqlPoolOptions::new()
            .connect_lazy("mysql://127.0.0.1:3306/tfs_rust_unit_test_unused")?;
        Ok(Self { pool })
    }

    /// Execute a closure that returns a Future with exponential backoff on transient errors.
    ///
    /// A lost connection is retried too, although the server may already have applied
    /// the statement. Use this only for reads and for writes that are safe to run twice;
    /// anything else goes through [`Self::execute_unless_applied`].
    pub async fn execute_with_retry<F, Fut, T>(&self, operation: F) -> Result<T>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = std::result::Result<T, sqlx::Error>>,
    {
        retry(operation, Retry::MaybeApplied).await
    }

    /// As `execute_with_retry`, but retried only when the server certainly did not apply
    /// the statement (deadlock, lock wait timeout, no connection from the pool). For a
    /// write that must not run twice: a plain insert, or `x = x + ?`.
    pub async fn execute_unless_applied<F, Fut, T>(&self, operation: F) -> Result<T>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = std::result::Result<T, sqlx::Error>>,
    {
        retry(operation, Retry::NotApplied).await
    }
}

/// What a failed statement tells about a retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Retry {
    /// The server rolled the statement back or never saw it: running it again is safe.
    NotApplied,
    /// The connection broke: the statement may or may not have been applied.
    MaybeApplied,
    /// Not a passing condition.
    Never,
}

fn retry_class(e: &sqlx::Error) -> Retry {
    match e {
        // 1213: deadlock, 1205: lock wait timeout. InnoDB rolled the statement back.
        sqlx::Error::Database(db_err)
            if matches!(db_err.code().as_deref(), Some("1213" | "1205")) =>
        {
            Retry::NotApplied
        }
        sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed => Retry::NotApplied,
        sqlx::Error::Io(_) | sqlx::Error::Tls(_) => Retry::MaybeApplied,
        _ => Retry::Never,
    }
}

/// Run `operation`, again after 100, 200 and 400 ms while its error is no worse than `upto`.
async fn retry<F, Fut, T>(mut operation: F, upto: Retry) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = std::result::Result<T, sqlx::Error>>,
{
    let backoffs = [100, 200, 400];
    let mut attempts = 0;
    loop {
        match operation().await {
            Ok(result) => return Ok(result),
            Err(e) => {
                if attempts >= backoffs.len() || retry_class(&e) > upto {
                    return Err(DbError::from(e));
                }
                let delay = backoffs[attempts];
                warn!(
                    "Transient database error ({}), retrying in {}ms... (Attempt {}/{})",
                    e,
                    delay,
                    attempts + 1,
                    backoffs.len() + 1
                );
                sleep(Duration::from_millis(delay)).await;
                attempts += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn io_error() -> sqlx::Error {
        sqlx::Error::Io(std::io::Error::other("connection reset"))
    }

    /// A write that must not run twice is not replayed after a lost connection, where
    /// the server may already have applied it; it is replayed when no connection was
    /// ever obtained.
    #[tokio::test]
    async fn a_lost_connection_does_not_replay_a_write_that_must_not_run_twice() {
        let mut runs = 0;
        let out: Result<()> = retry(
            || {
                runs += 1;
                async { Err(io_error()) }
            },
            Retry::NotApplied,
        )
        .await;
        assert!(out.is_err());
        assert_eq!(runs, 1);

        let mut runs = 0;
        let out: Result<u32> = retry(
            || {
                runs += 1;
                let fail = runs < 3;
                async move {
                    if fail {
                        Err(sqlx::Error::PoolTimedOut)
                    } else {
                        Ok(5)
                    }
                }
            },
            Retry::NotApplied,
        )
        .await;
        assert_eq!(out.ok(), Some(5));
        assert_eq!(runs, 3);
    }

    /// Reads and repeatable writes are still retried after a lost connection.
    #[tokio::test]
    async fn a_lost_connection_replays_a_repeatable_statement() {
        let mut runs = 0;
        let out: Result<()> = retry(
            || {
                runs += 1;
                async { Err(io_error()) }
            },
            Retry::MaybeApplied,
        )
        .await;
        assert!(out.is_err());
        assert_eq!(runs, 4, "three retries after the first attempt");
        assert_eq!(retry_class(&sqlx::Error::RowNotFound), Retry::Never);
    }

    /// A password with URL metacharacters reaches the driver unchanged (audit M6): the
    /// old `mysql://user:pass@host` string cut it at the first `@`, `/`, `#` or `?`.
    #[test]
    fn connect_parts_keep_a_password_with_url_characters() {
        let parts = DbConnectParts {
            host: "db.example",
            port: 3307,
            user: "forgottenserver",
            password: "p@ss:w/rd#1%?",
            database: "forgottenserver",
            socket: None,
        };
        let o = parts.to_connect_options();
        assert_eq!(o.get_host(), "db.example");
        assert_eq!(o.get_port(), 3307);
        assert_eq!(o.get_username(), "forgottenserver");
        assert_eq!(o.get_database(), Some("forgottenserver"));
        assert_eq!(o.get_socket(), None);
        let by_socket = DbConnectParts {
            socket: Some("/run/a.sock"),
            ..parts
        };
        let path = std::path::PathBuf::from("/run/a.sock");
        assert_eq!(by_socket.to_connect_options().get_socket(), Some(&path));
        // The URL built by the old code does not even parse to the same host.
        let spliced = format!(
            "mysql://{}:{}@{}:{}/{}",
            parts.user, parts.password, parts.host, parts.port, parts.database
        );
        let parsed = spliced.parse::<MySqlConnectOptions>();
        assert!(
            parsed.map_or(true, |p| p.get_host() != "db.example"),
            "the spliced URL is broken by the password"
        );
    }

    /// Neither host nor port is there, only the socket file.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_socket_file_takes_the_place_of_host_and_port() {
        let path = std::env::temp_dir().join(format!("tfs-rust-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let listener = tokio::net::UnixListener::bind(&path).expect("bind");
        let parts = DbConnectParts {
            host: "no-such-host.invalid",
            port: 1,
            user: "u",
            password: "",
            database: "d",
            socket: path.to_str(),
        };
        let options = DbPoolConnectOptions::default();
        tokio::select! {
            accepted = listener.accept() => assert!(accepted.is_ok()),
            _ = DbPool::connect_parts(&parts, &options) => panic!("not over the socket"),
        }
        let _ = std::fs::remove_file(&path);
    }
}
