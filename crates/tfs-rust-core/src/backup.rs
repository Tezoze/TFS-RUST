//! Copies of the database: those the server makes by itself, and the commands
//! `tfs-rust --backup` and `tfs-rust --restore`. The work is done in `tfs_rust_db::backup`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tfs_rust_common::error::Result;
use tfs_rust_db::{Backup, BackupSettings, DbPool, DbPoolConnectOptions, NextUpdate};
use tracing::{error, info, warn};

use crate::config::{ConfigManager, get_i64_or, get_string_or};
use crate::database_target::DatabaseTarget;
use crate::run_server::load_config;

/// The `backup*` keys of `config.lua`.
#[derive(Debug, PartialEq, Eq)]
struct BackupConfig {
    /// `None`: the server makes no copies by itself.
    every: Option<Duration>,
    settings: BackupSettings,
}

impl BackupConfig {
    /// `folder` takes the place of `backupFolder` (`TFS_BACKUP_DIR`).
    fn from_config(config: &ConfigManager, folder: Option<PathBuf>) -> Result<Self> {
        let number = |key, default| {
            // `config/keys.rs` refuses negative ones.
            get_i64_or(config, key, default).map(|n| u32::try_from(n).unwrap_or(0))
        };
        let hours = number("backupEveryHours", 6)?;
        let folder = match folder {
            Some(folder) => folder,
            None => get_string_or(config, "backupFolder", "backups")?.into(),
        };
        Ok(Self {
            every: (hours > 0).then(|| Duration::from_secs(u64::from(hours) * 3600)),
            settings: BackupSettings {
                folder,
                keep_recent: number("backupKeepRecent", 8)? as usize,
                keep_days: number("backupKeepDays", 30)? as usize,
            },
        })
    }

    fn load(config: &ConfigManager) -> Result<Self> {
        let folder = std::env::var_os("TFS_BACKUP_DIR").filter(|folder| !folder.is_empty());
        Self::from_config(config, folder.map(PathBuf::from))
    }
}

/// The copies a running server makes by itself. None of its failures stops the server.
pub(crate) struct AutomaticBackup {
    backup: Backup,
    every: Duration,
}

impl AutomaticBackup {
    /// `None` when `backupEveryHours` is 0.
    pub(crate) fn from_config(
        config: &ConfigManager,
        target: &DatabaseTarget,
    ) -> anyhow::Result<Option<Self>> {
        let BackupConfig { every, settings } = BackupConfig::load(config)?;
        let Some(every) = every else {
            info!("the server makes no copies of the database (backupEveryHours = 0)");
            return Ok(None);
        };
        info!(
            folder = %settings.folder.display(),
            hours = every.as_secs() / 3600,
            "the database is copied regularly"
        );
        let backup = Backup::new(target.for_backup()?, settings);
        Ok(Some(Self { backup, every }))
    }

    /// Copy the database if migrations are about to change it. Blocks the thread: nothing
    /// else runs yet.
    pub(crate) async fn before_update(&self, db: &DbPool, migrations: &Path) {
        let copied = match tfs_rust_db::next_update(db, migrations).await {
            Ok(NextUpdate::Nothing) => return,
            Ok(NextUpdate::Migrations(updates)) => {
                info!(updates, "copying the database before it is updated");
                self.backup.copy().map(drop)
            }
            Ok(NextUpdate::Again) => {
                // Start after start, copies of a half updated database would take the place
                // of the good one.
                warn!(
                    "the last update of the database stopped in the middle. It is not copied \
                     now, so that the copies from before that stay"
                );
                return;
            }
            Err(e) => Err(e),
        };
        if let Err(e) = copied {
            error!(error = %e, "THE DATABASE WAS NOT COPIED before its update");
        }
    }

    /// Copy the database regularly until the process ends.
    pub(crate) fn keep(self) {
        if let Err(e) = self.backup.keep(self.every) {
            error!(error = %e, "THE DATABASE WILL NOT BE COPIED: no thread for it");
        }
    }
}

/// `tfs-rust --backup`: copy the database now, also while the server runs. Gives the file.
pub async fn backup_now() -> anyhow::Result<PathBuf> {
    let start = load_config()?;
    let target = DatabaseTarget::from_config(&start.config)?.for_backup()?;
    let settings = BackupConfig::load(&start.config)?.settings;
    Ok(Backup::new(target, settings).copy()?)
}

/// `tfs-rust --restore <file>`: put a copy into the database, which has to be empty.
pub async fn restore_backup(file: &Path) -> anyhow::Result<()> {
    let start = load_config()?;
    let target = DatabaseTarget::from_config(&start.config)?;
    let db = target.connect(&DbPoolConnectOptions::default()).await?;
    Ok(tfs_rust_db::backup::restore(&target.for_backup()?, &db, file).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(lua: &str, folder: Option<PathBuf>) -> BackupConfig {
        let config = ConfigManager::from_source(lua, "config.lua").expect("config");
        BackupConfig::from_config(&config, folder).expect("backup keys")
    }

    #[test]
    fn copies_are_made_without_any_key() {
        let hours = |n: u64| Some(Duration::from_secs(n * 3600));
        let settings = BackupSettings {
            folder: "backups".into(),
            keep_recent: 8,
            keep_days: 30,
        };
        let every = hours(6);
        assert_eq!(read("", None), BackupConfig { every, settings });

        let all = "backupEveryHours = 1\nbackupFolder = \"/mnt/copies\"\n\
                   backupKeepRecent = 24\nbackupKeepDays = 0";
        let settings = BackupSettings {
            folder: "/mnt/copies".into(),
            keep_recent: 24,
            keep_days: 0,
        };
        let every = hours(1);
        assert_eq!(read(all, None), BackupConfig { every, settings });

        assert_eq!(read("backupEveryHours = 0", None).every, None);
        let moved = read(all, Some("/srv/state/backups".into()));
        assert_eq!(moved.settings.folder, Path::new("/srv/state/backups"));
    }

    #[test]
    fn a_backup_key_that_cannot_work_is_refused() {
        for (lua, says) in [
            ("backupFolder = \"\"", "the name of a folder"),
            ("backupKeepRecent = 0", "backupKeepRecent"),
            ("backupEveryHours = -1", "backupEveryHours"),
        ] {
            let refused = ConfigManager::from_source(lua, "config.lua");
            let message = refused.err().expect(lua).to_string();
            assert!(message.contains(says), "{message}");
        }
    }
}
