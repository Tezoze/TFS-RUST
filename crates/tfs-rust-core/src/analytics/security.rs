//! Security facts for the dashboard: what each client sends per minute, how often the
//! server refuses it, and what gamemasters run.
//!
//! Per-packet work on the game thread is two hash lookups and an integer add. Counters
//! are written out once a minute, one small event per active character. Nothing here
//! judges or punishes anyone; the dashboard only shows the numbers.

use std::time::{Duration, Instant};

use rustc_hash::FxHashMap;
use tfs_rust_common::ConnId;
use tfs_rust_db::analytics::{GmCommandRow, PlayerActivityRow};

use super::timing::ActionTiming;
use super::{AnalyticsEvent, unix_now};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::obs::CmdObsClass;

/// How often the per-character counters are written out.
const FLUSH_INTERVAL: Duration = Duration::from_secs(60);

/// One character's counts since the last flush.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    walk: u32,
    use_: u32,
    talk: u32,
    other: u32,
    refusals: u32,
    hotkey_uses_772: u32,
    exp_gained: u64,
}

impl Counts {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Per-character counters, game thread only.
#[derive(Debug)]
pub(crate) struct ActivityCounters {
    by_creature: FxHashMap<CreatureId, Counts>,
    /// Item-use and talk timing; kept across flushes until the character leaves or idles.
    timing: FxHashMap<CreatureId, ActionTiming>,
    next_flush: Instant,
}

impl Default for ActivityCounters {
    fn default() -> Self {
        Self {
            by_creature: FxHashMap::default(),
            timing: FxHashMap::default(),
            next_flush: Instant::now() + FLUSH_INTERVAL,
        }
    }
}

fn counts_for(world: &mut GameWorld, conn_id: ConnId) -> Option<&mut Counts> {
    if !world.analytics.is_enabled() {
        return None;
    }
    let cid = world.sessions.conn_to_creature.get(&conn_id).copied()?;
    Some(world.analytics.activity.by_creature.entry(cid).or_default())
}

/// Count one game packet from `conn_id`'s client, taken by the game thread at `now`.
pub(crate) fn note_packet(
    world: &mut GameWorld,
    conn_id: ConnId,
    class: CmdObsClass,
    now: Instant,
) {
    if !world.analytics.is_enabled() {
        return;
    }
    let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() else {
        return;
    };
    let activity = &mut world.analytics.activity;
    let counts = activity.by_creature.entry(cid).or_default();
    let slot = match class {
        CmdObsClass::Walk => &mut counts.walk,
        CmdObsClass::Use => &mut counts.use_,
        CmdObsClass::Talk => &mut counts.talk,
        CmdObsClass::Other => &mut counts.other,
    };
    *slot = slot.saturating_add(1);
    match class {
        CmdObsClass::Use => activity.timing.entry(cid).or_default().use_.note(now),
        CmdObsClass::Talk => activity.timing.entry(cid).or_default().talk.note(now),
        CmdObsClass::Walk | CmdObsClass::Other => {}
    }
}

/// Count one request the server answered with a cancel message.
pub(crate) fn note_refusal(world: &mut GameWorld, conn_id: ConnId) {
    if let Some(counts) = counts_for(world, conn_id) {
        counts.refusals = counts.refusals.saturating_add(1);
    }
}

/// Count a hotkey-style item use from a client version that has no hotkeys (7.72): the
/// official client cannot send it, so it points at a modified client or a bot.
pub(crate) fn note_hotkey_use_without_hotkeys(world: &mut GameWorld, conn_id: ConnId) {
    if let Some(counts) = counts_for(world, conn_id) {
        counts.hotkey_uses_772 = counts.hotkey_uses_772.saturating_add(1);
    }
}

impl super::Analytics {
    /// Add experience a character gained from a kill to its minute.
    pub(crate) fn note_experience(&mut self, cid: CreatureId, amount: u64) {
        if !self.is_enabled() {
            return;
        }
        let counts = self.activity.by_creature.entry(cid).or_default();
        counts.exp_gained = counts.exp_gained.saturating_add(amount);
    }
}

fn emit_counts(world: &mut GameWorld, cid: CreatureId, counts: Counts, time: i64) {
    if counts.is_empty() {
        return;
    }
    let (use_gaps, talk_gaps) = world
        .analytics
        .activity
        .timing
        .get_mut(&cid)
        .map_or_else(Default::default, |t| (t.use_.take(), t.talk.take()));
    let position = world.creatures.get(cid).map(|k| k.position());
    let Some(player) = world.creatures.player(cid) else {
        return;
    };
    let row = PlayerActivityRow {
        time,
        account_id: player.account_id,
        player_id: player.guid.get(),
        walk_packets: counts.walk,
        use_packets: counts.use_,
        talk_packets: counts.talk,
        other_packets: counts.other,
        refusals: counts.refusals,
        hotkey_uses_772: counts.hotkey_uses_772,
        pos_x: position.map_or(0, |p| p.x),
        pos_y: position.map_or(0, |p| p.y),
        pos_z: position.map_or(0, |p| p.z),
        use_gaps,
        talk_gaps,
        exp_gained: counts.exp_gained,
        level: player.level,
    };
    world.analytics.emit(AnalyticsEvent::Activity(row));
}

/// Write out one character's counters now (called while it is still in the world, at logout).
pub(crate) fn flush_creature(world: &mut GameWorld, cid: CreatureId) {
    if let Some(counts) = world.analytics.activity.by_creature.remove(&cid) {
        emit_counts(world, cid, counts, unix_now());
    }
    world.analytics.activity.timing.remove(&cid);
}

/// Write out every character's counters when a minute has passed.
pub(crate) fn flush_if_due(world: &mut GameWorld, now: Instant) {
    if now < world.analytics.activity.next_flush {
        return;
    }
    world.analytics.activity.next_flush = now + FLUSH_INTERVAL;
    let time = unix_now();
    let mut drained = std::mem::take(&mut world.analytics.activity.by_creature);
    for (cid, counts) in drained.drain() {
        emit_counts(world, cid, counts, time);
    }
    // Keep the allocation for the next minute.
    world.analytics.activity.by_creature = drained;
    world
        .analytics
        .activity
        .timing
        .retain(|_, timing| !timing.is_stale(now));
}

/// Record a talkaction a character with gamemaster access ran.
pub(crate) fn record_gm_command(world: &mut GameWorld, cid: CreatureId, text: &str) {
    if !world.analytics.is_enabled() {
        return;
    }
    let Some(player) = world.creatures.player(cid) else {
        return;
    };
    let has_access = world
        .groups
        .groups
        .get(&player.group_id)
        .is_some_and(|g| g.access);
    if !has_access {
        return;
    }
    let row = GmCommandRow::new(
        unix_now(),
        player.account_id,
        player.guid.get(),
        player.group_id,
        text,
    );
    world.analytics.emit(AnalyticsEvent::GmCommand(row));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analytics::Analytics;
    use crate::test_world::support::{insert_player, minimal_world, test_player};
    use tfs_rust_common::position::Position;

    fn world_with_player() -> (
        GameWorld,
        tokio::sync::mpsc::Receiver<AnalyticsEvent>,
        CreatureId,
        ConnId,
    ) {
        let mut world = minimal_world();
        let (analytics, rx) = Analytics::channel(16);
        world.analytics = analytics;
        let mut player = test_player("Runner", Position::new(100, 100, 7));
        player.account_id = 77;
        let cid = insert_player(&mut world, player);
        let conn = ConnId(5);
        world.sessions.conn_to_creature.insert(conn, cid);
        world.sessions.creature_to_conn.insert(cid, conn);
        (world, rx, cid, conn)
    }

    #[test]
    fn packets_and_refusals_add_up_per_character_until_the_minute_flush() {
        let (mut world, mut rx, _cid, conn) = world_with_player();
        note_packet(&mut world, conn, CmdObsClass::Walk, Instant::now());
        note_packet(&mut world, conn, CmdObsClass::Walk, Instant::now());
        note_packet(&mut world, conn, CmdObsClass::Use, Instant::now());
        note_packet(&mut world, conn, CmdObsClass::Talk, Instant::now());
        note_packet(&mut world, conn, CmdObsClass::Other, Instant::now());
        note_refusal(&mut world, conn);
        note_hotkey_use_without_hotkeys(&mut world, conn);
        // A connection with no character counts nothing.
        note_packet(&mut world, ConnId(99), CmdObsClass::Walk, Instant::now());

        let start = Instant::now();
        flush_if_due(&mut world, start);
        assert!(rx.try_recv().is_err(), "not due inside the first minute");

        flush_if_due(&mut world, start + FLUSH_INTERVAL + Duration::from_secs(1));
        let Ok(AnalyticsEvent::Activity(row)) = rx.try_recv() else {
            panic!("expected an activity row");
        };
        assert_eq!(row.account_id, 77);
        assert_eq!(
            (
                row.walk_packets,
                row.use_packets,
                row.talk_packets,
                row.other_packets
            ),
            (2, 1, 1, 1)
        );
        assert_eq!((row.refusals, row.hotkey_uses_772), (1, 1));
        assert!(rx.try_recv().is_err());
        assert!(world.analytics.activity.by_creature.is_empty());
    }

    #[test]
    fn a_logout_writes_the_counters_out_before_the_character_is_gone() {
        let (mut world, mut rx, cid, conn) = world_with_player();
        note_packet(&mut world, conn, CmdObsClass::Use, Instant::now());
        flush_creature(&mut world, cid);
        assert!(matches!(rx.try_recv(), Ok(AnalyticsEvent::Activity(r)) if r.use_packets == 1));
        flush_creature(&mut world, cid);
        assert!(rx.try_recv().is_err(), "nothing left to write");
    }

    #[test]
    fn only_characters_with_gamemaster_access_leave_a_command_row() {
        let (mut world, mut rx, cid, _conn) = world_with_player();
        record_gm_command(&mut world, cid, "/i 3031, 100");
        assert!(
            rx.try_recv().is_err(),
            "a normal player's talkaction is not logged"
        );

        let group_id = world.creatures.player(cid).map_or(0, |p| p.group_id);
        let mut groups = tfs_rust_content::groups::GroupDatabase::default();
        groups.groups.insert(
            group_id,
            tfs_rust_content::groups::Group {
                id: group_id,
                name: "gamemaster".into(),
                access: true,
                max_depot_items: 0,
                max_vip_entries: 0,
                flags: Default::default(),
            },
        );
        world.groups = std::sync::Arc::new(groups);
        record_gm_command(&mut world, cid, "/i 3031, 100");
        let Ok(AnalyticsEvent::GmCommand(row)) = rx.try_recv() else {
            panic!("expected a gm command row");
        };
        assert_eq!(row.command(), "/i 3031, 100");
        assert_eq!(row.account_id, 77);
    }

    #[test]
    fn every_cancel_message_the_server_sends_counts_as_a_refusal() {
        let (mut world, _rx, cid, conn) = world_with_player();
        world.send_cancel_message(conn, crate::return_value::ReturnValue::NotPossible);
        world.send_player_failure_text(cid, "You are exhausted.");
        assert_eq!(world.analytics.activity.by_creature[&cid].refusals, 2);
    }

    #[test]
    fn the_minute_row_carries_the_position_and_the_spacing_of_uses_and_talk() {
        let (mut world, mut rx, _cid, conn) = world_with_player();
        let t0 = Instant::now();
        for ms in [0, 2_000, 4_000, 6_000] {
            note_packet(
                &mut world,
                conn,
                CmdObsClass::Use,
                t0 + Duration::from_millis(ms),
            );
        }
        note_packet(&mut world, conn, CmdObsClass::Talk, t0);
        note_packet(&mut world, conn, CmdObsClass::Walk, t0);
        flush_if_due(&mut world, t0 + FLUSH_INTERVAL + Duration::from_secs(1));
        let Ok(AnalyticsEvent::Activity(row)) = rx.try_recv() else {
            panic!("expected an activity row");
        };
        assert_eq!((row.pos_x, row.pos_y, row.pos_z), (100, 100, 7));
        assert_eq!(row.use_gaps.count, 3);
        assert_eq!(row.use_gaps.sum_ms, 6_000);
        assert_eq!(row.use_gaps.sumsq_ms, 3 * 2_000 * 2_000);
        assert_eq!(row.use_gaps.min_ms, 2_000);
        assert_eq!(row.talk_gaps.count, 0, "one talk packet has no gap yet");
        assert_eq!(world.analytics.activity.timing.len(), 1);

        // Idle past the longest gap: the timing entry is dropped at the next flush.
        flush_if_due(
            &mut world,
            t0 + FLUSH_INTERVAL * 2 + crate::analytics::timing::MAX_GAP,
        );
        assert!(world.analytics.activity.timing.is_empty());
    }

    #[test]
    fn experience_from_kills_adds_up_in_the_minute_row_with_the_level() {
        let (mut world, mut rx, cid, _conn) = world_with_player();
        world.analytics.note_experience(cid, 300);
        world.analytics.note_experience(cid, 45);
        let level = world.creatures.player(cid).map_or(0, |p| p.level);
        flush_creature(&mut world, cid);
        let Ok(AnalyticsEvent::Activity(row)) = rx.try_recv() else {
            panic!("expected an activity row");
        };
        assert_eq!(row.exp_gained, 345);
        assert_eq!(row.level, level);
        assert_eq!(row.walk_packets, 0);
    }
}
