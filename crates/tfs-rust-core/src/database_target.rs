//! Which database: that of `DATABASE_URL`, else that of the `mysql*` keys in `config.lua`.

use tfs_rust_db::{BackupTarget, DbConnectParts, DbPool, DbPoolConnectOptions};
use tracing::info;

use crate::config::{ConfigManager, DbConfig};

pub(crate) enum DatabaseTarget {
    Url(String),
    Keys(DbConfig),
}

impl DatabaseTarget {
    pub(crate) fn from_config(config: &ConfigManager) -> anyhow::Result<Self> {
        if let Ok(url) = std::env::var("DATABASE_URL") {
            info!(
                "database: using DATABASE_URL from environment (overrides config.lua mysql* keys)"
            );
            return Ok(Self::Url(url));
        }
        let db_cfg = DbConfig::from_config(config)
            .map_err(|e| anyhow::anyhow!("config database settings: {e}"))?;
        info!(
            host = %db_cfg.host,
            port = db_cfg.port,
            socket = db_cfg.socket.as_deref().unwrap_or("none"),
            user = %db_cfg.user,
            database = %db_cfg.database,
            "database: using mysql* keys from config.lua (set DATABASE_URL to override)"
        );
        Ok(Self::Keys(db_cfg))
    }

    pub(crate) async fn connect(&self, options: &DbPoolConnectOptions) -> anyhow::Result<DbPool> {
        let (pool, through) = match self {
            Self::Url(url) => (DbPool::connect(url, options).await, String::new()),
            Self::Keys(keys) => (
                DbPool::connect_parts(&parts(keys), options).await,
                match &keys.socket {
                    Some(path) => format!(" through mysqlSock {path}"),
                    None => String::new(),
                },
            ),
        };
        pool.map_err(|e| anyhow::anyhow!("database connect{through}: {e}"))
    }

    /// The same database for the programs that copy it.
    pub(crate) fn for_backup(&self) -> anyhow::Result<BackupTarget> {
        Ok(match self {
            Self::Url(url) => BackupTarget::from_url(url)?,
            Self::Keys(keys) => BackupTarget::from(&parts(keys)),
        })
    }
}

/// Passed as separate values, never spliced into a URL: a password may hold `@`, `:`, `/`,
/// `#`, `%` or `?`.
fn parts(keys: &DbConfig) -> DbConnectParts<'_> {
    DbConnectParts {
        host: &keys.host,
        port: keys.port,
        user: &keys.user,
        password: &keys.pass,
        database: &keys.database,
        socket: keys.socket.as_deref(),
    }
}
