//! Deletes old analytics rows, so the `an_*` tables stay bounded whether or not the
//! dashboard service runs.
//!
//! Runs on the I/O pool with the analytics database pool, never on the game thread.
//! `config.lua`: `analyticsRetentionDays` (default 30) for the high-volume tables
//! (per-minute activity, health samples, failed logins) and
//! `analyticsHistoryRetentionDays` (default 365) for the slower ones (login history,
//! online and economy samples, gold flows, item transfers). `0` keeps rows forever.
//! Gamemaster commands, the census tables and alerts are not touched.

use std::time::Duration;

use tfs_rust_db::DbPool;
use tfs_rust_db::analytics::{PrunedTable, prune_older_than};

use crate::config::{ConfigManager, get_i64_or};

/// Wait after startup before the first pass, so boot and the first logins go first.
const FIRST_PASS_DELAY: Duration = Duration::from_secs(120);
/// Time between passes.
const PASS_INTERVAL: Duration = Duration::from_secs(3600);
/// Rows per delete statement.
const CHUNK_ROWS: u32 = 5_000;
/// Pause between chunks, to leave the analytics connections to the writer.
const CHUNK_PAUSE: Duration = Duration::from_millis(200);

const SECONDS_PER_DAY: i64 = 86_400;

const BUSY_TABLES: [PrunedTable; 3] = [
    PrunedTable::PlayerActivity,
    PrunedTable::HealthSamples,
    PrunedTable::LoginFailures,
];
const HISTORY_TABLES: [PrunedTable; 5] = [
    PrunedTable::LoginHistory,
    PrunedTable::OnlineSamples,
    PrunedTable::GoldFlows,
    PrunedTable::ItemTransfers,
    PrunedTable::EconomySamples,
];

/// How many days of rows to keep; `0` keeps everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retention {
    pub busy_days: i64,
    pub history_days: i64,
}

impl Retention {
    pub fn from_config(config: &ConfigManager) -> Self {
        Self {
            busy_days: get_i64_or(config, "analyticsRetentionDays", 30)
                .unwrap_or(30)
                .max(0),
            history_days: get_i64_or(config, "analyticsHistoryRetentionDays", 365)
                .unwrap_or(365)
                .max(0),
        }
    }

    /// Each table with the unix time before which its rows go, at `now`.
    pub(crate) fn cutoffs(self, now: i64) -> Vec<(PrunedTable, i64)> {
        let mut out = Vec::new();
        for (tables, days) in [
            (&BUSY_TABLES[..], self.busy_days),
            (&HISTORY_TABLES[..], self.history_days),
        ] {
            if days > 0 {
                let cutoff = now.saturating_sub(days.saturating_mul(SECONDS_PER_DAY));
                out.extend(tables.iter().map(|t| (*t, cutoff)));
            }
        }
        out
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// One pass over every table. A failing table is logged and skipped until the next pass.
async fn prune_pass(db: &DbPool, retention: Retention) {
    for (table, cutoff) in retention.cutoffs(unix_now()) {
        let mut total = 0u64;
        loop {
            match prune_older_than(db, table, cutoff, CHUNK_ROWS).await {
                Ok(rows) => {
                    total += rows;
                    if rows < u64::from(CHUNK_ROWS) {
                        break;
                    }
                }
                Err(e) => {
                    tracing::warn!(table = table.name(), error = %e, "analytics prune failed");
                    break;
                }
            }
            tokio::time::sleep(CHUNK_PAUSE).await;
        }
        if total > 0 {
            tracing::info!(
                table = table.name(),
                rows = total,
                "pruned old analytics rows"
            );
        }
    }
}

/// Prune shortly after startup and then every hour, until the runtime shuts down.
pub async fn run_retention(db: DbPool, retention: Retention) {
    if retention.cutoffs(0).is_empty() {
        return;
    }
    tokio::time::sleep(FIRST_PASS_DELAY).await;
    loop {
        prune_pass(&db, retention).await;
        tokio::time::sleep(PASS_INTERVAL).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_and_history_tables_get_their_own_cutoff() {
        let retention = Retention {
            busy_days: 30,
            history_days: 365,
        };
        let now = 400 * SECONDS_PER_DAY;
        let cutoffs = retention.cutoffs(now);
        assert_eq!(cutoffs.len(), 8);
        assert!(cutoffs.contains(&(PrunedTable::PlayerActivity, 370 * SECONDS_PER_DAY)));
        assert!(cutoffs.contains(&(PrunedTable::LoginHistory, 35 * SECONDS_PER_DAY)));
    }

    #[test]
    fn zero_days_keeps_a_group_forever() {
        let retention = Retention {
            busy_days: 0,
            history_days: 10,
        };
        let cutoffs = retention.cutoffs(100 * SECONDS_PER_DAY);
        assert_eq!(cutoffs.len(), 5);
        assert!(cutoffs.iter().all(|(t, _)| HISTORY_TABLES.contains(t)));
        let none = Retention {
            busy_days: 0,
            history_days: 0,
        };
        assert!(none.cutoffs(100 * SECONDS_PER_DAY).is_empty());
    }
}
