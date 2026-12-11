//! Analytics writer: drains the queue on the I/O pool and writes batches.
//!
//! Runs on the multi-thread I/O runtime with its own small database pool, so a slow
//! analytics insert can never hold a connection a login or a save needs. A failed batch
//! is retried once and then dropped: analytics is allowed to lose rows, the game is not
//! allowed to wait for it.

use std::collections::HashMap;
use std::time::Duration;

use tokio::sync::mpsc;

use tfs_rust_db::DbPool;
use tfs_rust_db::analytics::{
    EconomySampleRow, GmCommandRow, GoldFlowRow, HealthSampleRow, ItemTransferRow, LoginFailureRow,
    LoginHistoryRow, OnlineSampleRow, PlayerActivityRow, SessionKind, insert_economy_samples,
    insert_gm_commands, insert_gold_flows, insert_health_samples, insert_item_transfers,
    insert_login_failures, insert_login_history, insert_online_samples, insert_player_activity,
};

use super::AnalyticsEvent;

/// Most events taken from the queue for one write.
const MAX_BATCH: usize = 2_000;
/// Pause between writes so events gather into batches.
const WRITE_INTERVAL: Duration = Duration::from_secs(1);
/// Wait before the single retry of a failed batch.
const RETRY_DELAY: Duration = Duration::from_secs(5);

/// Events of one write, split by table.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Batch {
    pub sessions: Vec<LoginHistoryRow>,
    pub online: Vec<OnlineSampleRow>,
    pub health: Vec<HealthSampleRow>,
    pub gold: Vec<GoldFlowRow>,
    pub transfers: Vec<ItemTransferRow>,
    pub economy: Vec<EconomySampleRow>,
    pub activity: Vec<PlayerActivityRow>,
    pub gm_commands: Vec<GmCommandRow>,
    pub login_failures: Vec<LoginFailureRow>,
}

impl Batch {
    fn len(&self) -> usize {
        self.sessions.len()
            + self.online.len()
            + self.health.len()
            + self.gold.len()
            + self.transfers.len()
            + self.economy.len()
            + self.activity.len()
            + self.gm_commands.len()
            + self.login_failures.len()
    }
}

/// Login time per online character, to stamp `session_secs` on the logout row.
pub(crate) type OpenSessions = HashMap<u32, i64>;

/// Sort `events` into per-table rows and fill in each logout's session length.
pub(crate) fn split_batch(events: &[AnalyticsEvent], open: &mut OpenSessions) -> Batch {
    let mut batch = Batch::default();
    for event in events {
        match *event {
            AnalyticsEvent::Session(mut row) => {
                match row.kind {
                    SessionKind::Login => {
                        open.insert(row.player_id, row.time);
                    }
                    SessionKind::Logout => {
                        if let Some(started) = open.remove(&row.player_id) {
                            row.session_secs =
                                Some(super::clamp_u32(row.time.saturating_sub(started).max(0)));
                        }
                    }
                }
                batch.sessions.push(row);
            }
            AnalyticsEvent::Online(row) => batch.online.push(row),
            AnalyticsEvent::Health(row) => batch.health.push(row),
            AnalyticsEvent::Gold(row) => batch.gold.push(row),
            AnalyticsEvent::Transfer(row) => batch.transfers.push(row),
            AnalyticsEvent::Economy(row) => batch.economy.push(row),
            AnalyticsEvent::Activity(row) => batch.activity.push(row),
            AnalyticsEvent::GmCommand(row) => batch.gm_commands.push(row),
        }
    }
    batch
}

async fn write_batch(db: &DbPool, batch: &Batch) -> tfs_rust_db::error::Result<()> {
    insert_login_history(db, &batch.sessions).await?;
    insert_online_samples(db, &batch.online).await?;
    insert_health_samples(db, &batch.health).await?;
    insert_gold_flows(db, &batch.gold).await?;
    insert_item_transfers(db, &batch.transfers).await?;
    insert_economy_samples(db, &batch.economy).await?;
    insert_player_activity(db, &batch.activity).await?;
    insert_gm_commands(db, &batch.gm_commands).await?;
    insert_login_failures(db, &batch.login_failures).await?;
    Ok(())
}

/// Drain `rx` until the game side closes it, writing what arrives about once a second.
/// Failed logins come from the listeners on their own queue and ride along with each
/// write; the game side wakes this loop at least every 10 seconds with a health sample.
pub async fn run_writer(
    mut rx: mpsc::Receiver<AnalyticsEvent>,
    mut login_failures: Option<mpsc::Receiver<LoginFailureRow>>,
    db: DbPool,
) {
    let mut open = OpenSessions::new();
    let mut events = Vec::with_capacity(MAX_BATCH);
    loop {
        events.clear();
        if rx.recv_many(&mut events, MAX_BATCH).await == 0 {
            break;
        }
        let mut batch = split_batch(&events, &mut open);
        if let Some(failures) = login_failures.as_mut() {
            while batch.login_failures.len() < MAX_BATCH
                && let Ok(row) = failures.try_recv()
            {
                batch.login_failures.push(row);
            }
        }
        if let Err(first) = write_batch(&db, &batch).await {
            tokio::time::sleep(RETRY_DELAY).await;
            if let Err(second) = write_batch(&db, &batch).await {
                tracing::warn!(
                    rows = batch.len(),
                    first_error = %first,
                    error = %second,
                    "analytics batch dropped after one retry"
                );
            }
        }
        // A closed queue with events left returns them at once on the next turn.
        if !rx.is_closed() {
            tokio::time::sleep(WRITE_INTERVAL).await;
        }
    }
    tracing::info!("analytics writer finished");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(kind: SessionKind, player_id: u32, time: i64) -> AnalyticsEvent {
        AnalyticsEvent::Session(LoginHistoryRow {
            time,
            kind,
            account_id: 1,
            player_id,
            ip: 0x0100_007f,
            level: 8,
            vocation: 0,
            client_os: 2,
            session_secs: None,
        })
    }

    #[test]
    fn a_logout_gets_the_seconds_since_its_login_even_across_batches() {
        let mut open = OpenSessions::new();
        let first = split_batch(&[session(SessionKind::Login, 7, 1_000)], &mut open);
        assert_eq!(first.sessions[0].session_secs, None);
        let second = split_batch(&[session(SessionKind::Logout, 7, 1_090)], &mut open);
        assert_eq!(second.sessions[0].session_secs, Some(90));
        assert!(open.is_empty());
    }

    #[test]
    fn a_logout_without_a_seen_login_has_no_session_length() {
        let mut open = OpenSessions::new();
        let batch = split_batch(&[session(SessionKind::Logout, 7, 1_090)], &mut open);
        assert_eq!(batch.sessions[0].session_secs, None);
    }

    #[test]
    fn events_are_split_by_table_in_arrival_order() {
        let mut open = OpenSessions::new();
        let events = [
            AnalyticsEvent::Online(OnlineSampleRow {
                time: 5,
                players: 3,
            }),
            session(SessionKind::Login, 1, 5),
            AnalyticsEvent::Health(HealthSampleRow {
                time: 6,
                ..HealthSampleRow::default()
            }),
            session(SessionKind::Login, 2, 6),
        ];
        let batch = split_batch(&events, &mut open);
        assert_eq!(batch.online.len(), 1);
        assert_eq!(batch.health.len(), 1);
        let ids: Vec<u32> = batch.sessions.iter().map(|r| r.player_id).collect();
        assert_eq!(ids, [1, 2]);
        assert_eq!(batch.len(), 4);
    }
}
