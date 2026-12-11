//! Operator analytics: what the dashboard is fed from.
//!
//! The game thread only ever does a non-blocking push of a small `Copy` event onto a
//! bounded queue. A full queue drops the event and counts it; nothing here waits, formats
//! text or touches the database. The [`writer`] task on the I/O pool drains the queue and
//! writes batches through its own database connections.
//!
//! Nothing in the game reads analytics, so no outcome depends on it. This is an operator
//! tool, not a 7.72 mechanic. For reference, 7.72 logged the same facts to files from its
//! writer thread: `writer.c` `Log("game")` (logins with IP), `Log("load")` (players online
//! every 5 minutes), `Log("lag")` and `Log("netload")`.

pub(crate) mod economy;
pub(crate) mod retention;
pub(crate) mod security;
pub(crate) mod timing;
pub(crate) mod writer;

use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use tfs_rust_db::analytics::{
    EconomySampleRow, GmCommandRow, GoldFlowRow, HealthSampleRow, ItemTransferRow, LoginHistoryRow,
    OnlineSampleRow, PlayerActivityRow, SessionKind,
};

use crate::game_world::GameWorld;
use crate::ids::CreatureId;

/// Events the queue holds before new ones are dropped.
pub const QUEUE_CAPACITY: usize = 65_536;

/// 772 logged players online every 5 minutes (`Log("load")`).
const ONLINE_SAMPLE_INTERVAL: Duration = Duration::from_secs(300);

/// One fact for the writer. `Copy` and fixed-size: pushing it never allocates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalyticsEvent {
    Session(LoginHistoryRow),
    Online(OnlineSampleRow),
    Health(HealthSampleRow),
    Gold(GoldFlowRow),
    Transfer(ItemTransferRow),
    Economy(EconomySampleRow),
    Activity(PlayerActivityRow),
    GmCommand(GmCommandRow),
}

/// Game-thread end of the analytics queue.
#[derive(Debug)]
pub struct Analytics {
    tx: Option<mpsc::Sender<AnalyticsEvent>>,
    /// Events dropped because the queue was full or the writer is gone.
    dropped: u64,
    dropped_reported: u64,
    last_recv_bytes: u64,
    last_send_bytes: u64,
    next_online_sample: Instant,
    /// Gold rolled into monster loot since the last window sample.
    pub(crate) loot_gold: u64,
    /// Per-character packet and refusal counters.
    pub(crate) activity: security::ActivityCounters,
}

impl Default for Analytics {
    fn default() -> Self {
        Self::disabled()
    }
}

impl Analytics {
    /// Analytics off: every push is a no-op.
    pub fn disabled() -> Self {
        Self {
            tx: None,
            dropped: 0,
            dropped_reported: 0,
            last_recv_bytes: 0,
            last_send_bytes: 0,
            next_online_sample: Instant::now(),
            loot_gold: 0,
            activity: security::ActivityCounters::default(),
        }
    }

    /// Analytics on, with the receiving end for the writer task.
    pub fn channel(capacity: usize) -> (Self, mpsc::Receiver<AnalyticsEvent>) {
        let (tx, rx) = mpsc::channel(capacity.max(1));
        let analytics = Self {
            tx: Some(tx),
            ..Self::disabled()
        };
        (analytics, rx)
    }

    pub fn is_enabled(&self) -> bool {
        self.tx.is_some()
    }

    /// Events dropped so far.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Push one event. Never waits: a full queue drops the event and counts it.
    pub fn emit(&mut self, event: AnalyticsEvent) {
        let Some(tx) = self.tx.as_ref() else {
            return;
        };
        if tx.try_send(event).is_err() {
            self.dropped = self.dropped.saturating_add(1);
        }
    }
}

/// Narrow a non-negative count to `u32`, clamping at the top.
pub(crate) fn clamp_u32<T: TryInto<u32>>(value: T) -> u32 {
    value.try_into().unwrap_or(u32::MAX)
}

pub(crate) fn unix_now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Record a login or logout of the player `cid`. Does nothing for other creatures.
pub(crate) fn record_session(world: &mut GameWorld, cid: CreatureId, kind: SessionKind) {
    if !world.analytics.is_enabled() {
        return;
    }
    if kind == SessionKind::Logout {
        security::flush_creature(world, cid);
    }
    let Some(player) = world.creatures.player(cid) else {
        return;
    };
    let row = LoginHistoryRow {
        time: unix_now(),
        kind,
        account_id: player.account_id,
        player_id: player.guid.get(),
        ip: player.lastip,
        level: player.level,
        vocation: player.vocation_id,
        client_os: player.operating_system,
        session_secs: None,
    };
    world.analytics.emit(AnalyticsEvent::Session(row));
}

/// Called when a game-loop observation window ends, before its counters reset: one
/// health sample, plus the players-online sample when 5 minutes have passed.
pub(crate) fn record_window(world: &mut GameWorld, now: Instant) {
    if !world.analytics.is_enabled() {
        return;
    }
    let time = unix_now();
    let players: u32 = clamp_u32(world.player_by_guid.len());
    let (recv_total, send_total) = world.net_load.byte_totals();
    let analytics = &mut world.analytics;
    let recv_bytes = counter_delta(recv_total, analytics.last_recv_bytes);
    let send_bytes = counter_delta(send_total, analytics.last_send_bytes);
    analytics.last_recv_bytes = recv_total;
    analytics.last_send_bytes = send_total;
    let events_dropped = analytics.dropped - analytics.dropped_reported;
    analytics.dropped_reported = analytics.dropped;

    let obs = &world.obs;
    let row = HealthSampleRow {
        time,
        window_secs: clamp_u32(obs.window_age(now).as_secs()),
        players,
        beats: clamp_u32(obs.beats),
        beat_lateness_ms_p50: clamp_u32(obs.beat_lateness_ms.percentile(50.0)),
        beat_lateness_ms_p99: clamp_u32(obs.beat_lateness_ms.percentile(99.0)),
        beat_lateness_ms_max: clamp_u32(obs.beat_lateness_ms.max()),
        beat_wall_ms_p99: clamp_u32(obs.beat_wall_ms.percentile(99.0)),
        beat_wall_ms_max: clamp_u32(obs.beat_wall_ms.max()),
        cmd_queue_depth_max: clamp_u32(obs.command_queue_depth_max),
        cmd_age_ms_p99: clamp_u32(obs.oldest_command_age_ms.percentile(99.0)),
        commands: clamp_u32(
            obs.walk_cmds
                .saturating_add(obs.use_cmds)
                .saturating_add(obs.talk_cmds)
                .saturating_add(obs.other_cmds),
        ),
        lua_callback_us_p99: clamp_u32(obs.lua_callback_us.percentile(99.0)),
        recv_bytes,
        send_bytes,
        events_dropped,
    };
    world.analytics.emit(AnalyticsEvent::Health(row));

    security::flush_if_due(world, now);

    let loot_gold = std::mem::take(&mut world.analytics.loot_gold);
    if loot_gold > 0 {
        world
            .analytics
            .emit(AnalyticsEvent::Economy(EconomySampleRow {
                time,
                loot_gold,
            }));
    }

    if now >= world.analytics.next_online_sample {
        world.analytics.next_online_sample = now + ONLINE_SAMPLE_INTERVAL;
        world
            .analytics
            .emit(AnalyticsEvent::Online(OnlineSampleRow { time, players }));
    }
}

/// Growth of a running counter that the hourly net-load summary resets to zero.
fn counter_delta(total: u64, last: u64) -> u64 {
    if total >= last { total - last } else { total }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn online(players: u32) -> AnalyticsEvent {
        AnalyticsEvent::Online(OnlineSampleRow { time: 1, players })
    }

    #[test]
    fn disabled_analytics_drops_nothing_and_counts_nothing() {
        let mut a = Analytics::disabled();
        a.emit(online(1));
        assert!(!a.is_enabled());
        assert_eq!(a.dropped(), 0);
    }

    #[test]
    fn a_full_queue_drops_the_event_and_counts_it_without_waiting() {
        let (mut a, mut rx) = Analytics::channel(2);
        a.emit(online(1));
        a.emit(online(2));
        a.emit(online(3));
        a.emit(online(4));
        assert_eq!(a.dropped(), 2);
        assert_eq!(rx.try_recv().ok(), Some(online(1)));
        assert_eq!(rx.try_recv().ok(), Some(online(2)));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_stopped_writer_only_makes_events_count_as_dropped() {
        let (mut a, rx) = Analytics::channel(2);
        drop(rx);
        a.emit(online(1));
        assert_eq!(a.dropped(), 1);
    }

    #[test]
    fn a_player_session_event_carries_the_account_ip_and_level() {
        use crate::test_world::support::{insert_player, minimal_world, test_player};
        use tfs_rust_common::position::Position;

        let mut world = minimal_world();
        let (analytics, mut rx) = Analytics::channel(8);
        world.analytics = analytics;
        let mut player = test_player("Tester", Position::new(100, 100, 7));
        player.account_id = 42;
        player.lastip = 0x0100_007f;
        player.level = 17;
        let guid = player.guid.get();
        let cid = insert_player(&mut world, player);

        record_session(&mut world, cid, SessionKind::Login);

        let Ok(AnalyticsEvent::Session(row)) = rx.try_recv() else {
            panic!("expected a session event");
        };
        assert_eq!(row.kind, SessionKind::Login);
        assert_eq!(row.account_id, 42);
        assert_eq!(row.player_id, guid);
        assert_eq!(row.ip, 0x0100_007f);
        assert_eq!(row.level, 17);
        assert_eq!(row.session_secs, None);
    }

    #[test]
    fn a_window_end_emits_one_health_sample_and_the_first_online_sample() {
        use crate::test_world::support::minimal_world;

        let mut world = minimal_world();
        let (analytics, mut rx) = Analytics::channel(8);
        world.analytics = analytics;
        world.obs.record_beat(0, 3, 2);
        world.obs.record_beat(0, 40, 2);

        let now = Instant::now();
        record_window(&mut world, now);
        record_window(&mut world, now);

        let Ok(AnalyticsEvent::Health(health)) = rx.try_recv() else {
            panic!("expected a health sample first");
        };
        assert_eq!(health.beats, 2);
        assert_eq!(health.beat_lateness_ms_max, 40);
        assert!(matches!(rx.try_recv(), Ok(AnalyticsEvent::Online(_))));
        // The second window is inside the 5-minute spacing: health only.
        assert!(matches!(rx.try_recv(), Ok(AnalyticsEvent::Health(_))));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn counter_delta_survives_the_hourly_reset() {
        assert_eq!(counter_delta(150, 100), 50);
        assert_eq!(counter_delta(30, 100), 30);
    }
}
