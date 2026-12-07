//! Per-character save queue: ordered, acknowledged player saves on the I/O pool, the
//! login gate that keeps a relog from reading a row that is still being written, and
//! the staggered periodic save of online players.
//!
//! 772 reference: logout copies the character into the in-memory `PlayerDataPool`
//! (`crplayer.cc:15-16`, `:89`) and relogin is served from that slot, so a relog never
//! sees older data than the last logout. The writer thread flushes dirty slots later
//! (`writer.cc:410` `SavePlayerDataOrder` → `crplayer.cc:2919` `SavePlayerPoolSlots`,
//! issued every 15 minutes from `main.cc:387-389`). Rust has no pool and loads from
//! MariaDB, so the same guarantee comes from three rules here (audit H1):
//!
//! 1. Saves for one character are chained: at most one is in flight, and a newer
//!    snapshot replaces any older one still waiting. An older snapshot can never commit
//!    after a newer one.
//! 2. A login load that finished while a save for that character was in flight, or that
//!    started before the last save committed, is thrown away and run again after the
//!    save commits.
//! 3. Shutdown and server saves wait for in-flight saves before writing their own.
//!
//! The periodic save of *online* characters (audit H2) has no 772 counterpart: in 772 an
//! online character lives only in RAM until logout. It writes nothing a player can see;
//! it only bounds what a crash can lose. Snapshots are built on the game thread and
//! written on the I/O pool, spread across the interval so no beat pays for everyone.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use tfs_rust_common::{ConnId, GameCommand};
use tfs_rust_db::player::{PlayerSaveData, PlayerStore};
use tokio::task::JoinHandle;

use crate::game_world::GameWorld;

/// How often a failed save of the same snapshot is retried before giving up.
const MAX_SAVE_RETRIES: u8 = 3;
/// Periodic online save cadence (same minute arm as `main.cc:387` `Minute % 15 == 0`).
pub(crate) const PERIODIC_SAVE_MINUTES: u32 = 15;
/// Spread one periodic round across this many Other rounds (one per second), so it ends
/// well before the next one starts.
const PERIODIC_SPREAD_ROUNDS: usize = 14 * 60;

struct SaveEntry {
    in_flight: Arc<PlayerSaveData>,
    next: Option<Arc<PlayerSaveData>>,
    retries: u8,
    handle: Option<JoinHandle<()>>,
}

/// What the login path must do with a finished `PlayerLoaded` for `guid`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoginSaveGate {
    /// No save raced the load; use it.
    Ready,
    /// A save is still in flight; hold the login until it commits, then load again.
    WaitForSave,
    /// A save committed after this load started; load again now.
    Reload,
}

/// A login that must load again once the character's save commits.
#[derive(Debug, Clone)]
pub(crate) struct LoginReload {
    pub conn_id: ConnId,
    pub name: String,
    pub operating_system: u16,
    pub otclient_v8: u16,
    pub peer_ip: u32,
}

/// Outcome of a save ack, for the game loop.
pub(crate) struct SaveAckOutcome {
    /// Logins waiting on this character, to be loaded again now.
    pub reload: Vec<LoginReload>,
}

#[derive(Default)]
pub(crate) struct PlayerSaveQueue {
    entries: HashMap<u32, SaveEntry>,
    /// Bumped on every committed (or abandoned) save.
    ack_epoch: u64,
    /// `guid` → `ack_epoch` of its last finished save.
    last_ack: HashMap<u32, u64>,
    /// `conn` → `ack_epoch` when its login load started.
    load_epoch: HashMap<ConnId, u64>,
    waiting_logins: HashMap<u32, Vec<LoginReload>>,
    /// Online guids still to save in the current periodic round.
    periodic_pending: VecDeque<u32>,
    periodic_quota: usize,
}

impl PlayerSaveQueue {
    #[cfg(test)]
    pub(crate) fn in_flight_count(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn note_load_started(&mut self, conn_id: ConnId) {
        self.load_epoch.insert(conn_id, self.ack_epoch);
    }

    pub(crate) fn forget_load(&mut self, conn_id: ConnId) {
        self.load_epoch.remove(&conn_id);
    }

    /// Decide what to do with a finished load for `guid` on `conn_id`.
    pub(crate) fn login_gate(&mut self, guid: u32, conn_id: ConnId) -> LoginSaveGate {
        let started = self.load_epoch.remove(&conn_id);
        if self.entries.contains_key(&guid) {
            return LoginSaveGate::WaitForSave;
        }
        match (started, self.last_ack.get(&guid)) {
            (Some(started), Some(&acked)) if acked > started => LoginSaveGate::Reload,
            _ => LoginSaveGate::Ready,
        }
    }

    pub(crate) fn wait_for_save(&mut self, guid: u32, login: LoginReload) {
        self.waiting_logins.entry(guid).or_default().push(login);
    }

    /// A character is in the world again: its ack history no longer matters.
    pub(crate) fn note_logged_in(&mut self, guid: u32) {
        if !self.entries.contains_key(&guid) {
            self.last_ack.remove(&guid);
        }
    }

    /// Take every in-flight handle and every queued snapshot (shutdown / server save).
    /// Entries stay so late acks are still matched; their queued snapshot is gone.
    pub(crate) fn take_for_flush(&mut self) -> (Vec<JoinHandle<()>>, Vec<Arc<PlayerSaveData>>) {
        let mut handles = Vec::new();
        let mut queued = Vec::new();
        for e in self.entries.values_mut() {
            if let Some(h) = e.handle.take() {
                handles.push(h);
            }
            if let Some(n) = e.next.take() {
                queued.push(n);
            }
        }
        (handles, queued)
    }
}

impl GameWorld {
    /// Queue a save of `data`. Chains behind any save of the same character already in
    /// flight; the newest snapshot wins.
    pub(crate) fn queue_player_save(&mut self, data: PlayerSaveData, reason: &'static str) {
        let guid = u32::try_from(data.player.id).unwrap_or(0);
        let data = Arc::new(data);
        let Some(tx) = self.scheduler.as_ref().map(|s| s.ctrl_sender()) else {
            // Unit tests without a scheduler: no ack lane, keep the old fire-and-forget.
            let db = self.db.clone();
            let _ = crate::io_runtime::spawn_io(async move {
                if let Err(e) = PlayerStore::new(&db).save_player(&data).await {
                    tracing::error!(?e, guid, reason, "player save failed");
                }
            });
            return;
        };
        if let Some(entry) = self.player_saves.entries.get_mut(&guid) {
            entry.next = Some(data);
            return;
        }
        let handle = spawn_save(self.db.clone(), tx, data.clone(), reason);
        self.player_saves.entries.insert(
            guid,
            SaveEntry {
                in_flight: data,
                next: None,
                retries: 0,
                handle,
            },
        );
    }

    /// Ack from the I/O pool for `guid`. Starts the next queued snapshot, retries a
    /// failed one, or releases logins waiting on this character.
    pub(crate) fn apply_player_save_finished(&mut self, guid: u32, ok: bool) -> SaveAckOutcome {
        let none = SaveAckOutcome { reload: Vec::new() };
        let Some(tx) = self.scheduler.as_ref().map(|s| s.ctrl_sender()) else {
            return none;
        };
        let db = self.db.clone();
        let q = &mut self.player_saves;
        let Some(entry) = q.entries.get_mut(&guid) else {
            return none;
        };
        if let Some(next) = entry.next.take() {
            if !ok {
                tracing::warn!(guid, "player save failed; a newer snapshot replaces it");
            }
            entry.in_flight = next.clone();
            entry.retries = 0;
            entry.handle = spawn_save(db, tx, next, "chained");
            return none;
        }
        if !ok && entry.retries < MAX_SAVE_RETRIES {
            entry.retries += 1;
            tracing::warn!(guid, retry = entry.retries, "player save failed; retrying");
            entry.handle = spawn_save(db, tx, entry.in_flight.clone(), "retry");
            return none;
        }
        if !ok {
            tracing::error!(
                guid,
                "player save failed after retries; releasing waiting logins"
            );
        }
        q.entries.remove(&guid);
        q.ack_epoch += 1;
        q.last_ack.insert(guid, q.ack_epoch);
        SaveAckOutcome {
            reload: q.waiting_logins.remove(&guid).unwrap_or_default(),
        }
    }

    /// Snapshot every online character now and queue the writes (server save that
    /// keeps the world running; shutdown and reboot still await theirs).
    pub(crate) fn queue_online_player_saves(&mut self, reason: &'static str) {
        let cids: Vec<_> = self.player_by_guid.values().copied().collect();
        for cid in cids {
            match self.build_player_save_data(cid) {
                Ok(data) => self.queue_player_save(data, reason),
                Err(e) => tracing::warn!(?e, ?cid, reason, "player save snapshot failed"),
            }
        }
    }

    /// Minute arm: start a periodic round of online saves (`main.cc:387-389` cadence).
    pub(crate) fn start_periodic_player_save(&mut self) {
        let q = &mut self.player_saves;
        // Anything left from the last round is still queued: keep it, add the rest.
        let mut seen: std::collections::HashSet<u32> = q.periodic_pending.iter().copied().collect();
        for &guid in self.player_by_guid.keys() {
            if seen.insert(guid) {
                q.periodic_pending.push_back(guid);
            }
        }
        q.periodic_quota = q
            .periodic_pending
            .len()
            .div_ceil(PERIODIC_SPREAD_ROUNDS)
            .max(1);
    }

    /// Each Other round (1 s): save this round's share of the periodic round.
    pub(crate) fn pump_periodic_player_saves(&mut self) {
        let mut budget = self.player_saves.periodic_quota;
        while budget > 0 {
            let Some(guid) = self.player_saves.periodic_pending.pop_front() else {
                return;
            };
            let Some(&cid) = self.player_by_guid.get(&guid) else {
                continue; // logged out since; its logout save covers it
            };
            match self.build_player_save_data(cid) {
                Ok(data) => self.queue_player_save(data, "periodic"),
                Err(e) => tracing::warn!(?e, guid, "periodic save snapshot failed"),
            }
            budget -= 1;
        }
    }
}

fn spawn_save(
    db: tfs_rust_db::DbPool,
    tx: tokio::sync::mpsc::UnboundedSender<GameCommand>,
    data: Arc<PlayerSaveData>,
    reason: &'static str,
) -> Option<JoinHandle<()>> {
    let guid = u32::try_from(data.player.id).unwrap_or(0);
    crate::io_runtime::spawn_io(async move {
        let ok = match PlayerStore::new(&db).save_player(&data).await {
            Ok(()) => true,
            Err(e) => {
                tracing::error!(?e, guid, reason, "player save failed");
                false
            }
        };
        let _ = tx.send(GameCommand::PlayerSaveFinished { guid, ok });
    })
}

/// Await everything the queue has in flight, then write its queued snapshots.
/// Used before shutdown and server-save flushes so an older snapshot cannot land last.
pub(crate) async fn drain_player_save_queue(world: &mut GameWorld) {
    let (handles, queued) = world.player_saves.take_for_flush();
    for h in handles {
        let _ = h.await;
    }
    let db = world.db.clone();
    for data in queued {
        if let Err(e) = PlayerStore::new(&db).save_player(&data).await {
            tracing::error!(
                ?e,
                guid = data.player.id,
                "queued player save on flush failed"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{minimal_world, test_runtime};

    fn save_data(guid: i32, level: i32) -> PlayerSaveData {
        let mut player = crate::mail::tests::stub_loaded(guid).player;
        player.level = level;
        PlayerSaveData {
            player,
            spells: Vec::new(),
            items: Default::default(),
            storage: Vec::new(),
            skip_depot_save: false,
        }
    }

    #[test]
    fn saves_chain_newest_wins_and_release_waiting_login_on_commit() {
        let _rt = test_runtime().enter();
        let mut world = minimal_world();
        let (tx, _game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
        world.scheduler = Some(std::rc::Rc::new(crate::scheduler::Scheduler::new(
            tx,
            tokio::runtime::Handle::current(),
        )));

        world.queue_player_save(save_data(42, 10), "first");
        world.queue_player_save(save_data(42, 11), "second");
        world.queue_player_save(save_data(42, 12), "third");
        assert_eq!(world.player_saves.in_flight_count(), 1);
        {
            let e = &world.player_saves.entries[&42];
            assert_eq!(e.in_flight.player.level, 10);
            assert_eq!(
                e.next.as_ref().unwrap().player.level,
                12,
                "newest snapshot wins"
            );
        }

        // A relog arriving now must wait.
        let conn = ConnId(5);
        world.player_saves.note_load_started(conn);
        assert_eq!(
            world.player_saves.login_gate(42, conn),
            LoginSaveGate::WaitForSave
        );
        world.player_saves.wait_for_save(
            42,
            LoginReload {
                conn_id: conn,
                name: "Offline".into(),
                operating_system: 0,
                otclient_v8: 0,
                peer_ip: 0,
            },
        );

        // First ack starts the queued snapshot; nothing released yet.
        let out = world.apply_player_save_finished(42, true);
        assert!(out.reload.is_empty());
        assert_eq!(world.player_saves.entries[&42].in_flight.player.level, 12);

        // A failure with nothing newer retries the same snapshot.
        let out = world.apply_player_save_finished(42, false);
        assert!(out.reload.is_empty());
        assert_eq!(world.player_saves.entries[&42].retries, 1);

        // Commit releases the waiting login, which then loads again.
        let out = world.apply_player_save_finished(42, true);
        assert_eq!(out.reload.len(), 1);
        assert_eq!(world.player_saves.in_flight_count(), 0);
    }

    #[test]
    fn periodic_round_is_spread_and_skips_logged_out() {
        let _rt = test_runtime().enter();
        let mut world = minimal_world();
        for guid in 1..=2000u32 {
            world
                .player_by_guid
                .insert(guid, crate::ids::CreatureId::default());
        }
        world.start_periodic_player_save();
        assert_eq!(world.player_saves.periodic_quota, 3, "2000 over 840 rounds");
        world.player_by_guid.clear();
        world.pump_periodic_player_saves();
        assert!(
            world.player_saves.periodic_pending.is_empty(),
            "logged-out guids drop out"
        );
    }

    #[test]
    fn gate_waits_while_in_flight_and_reloads_after_late_commit() {
        let mut q = PlayerSaveQueue::default();
        let conn = ConnId(7);
        q.note_load_started(conn);
        // Save committed after the load started → reload.
        q.ack_epoch += 1;
        q.last_ack.insert(42, q.ack_epoch);
        assert_eq!(q.login_gate(42, conn), LoginSaveGate::Reload);

        // Load started after the commit → ready.
        q.note_load_started(conn);
        assert_eq!(q.login_gate(42, conn), LoginSaveGate::Ready);

        // Unrelated character → ready.
        q.note_load_started(conn);
        assert_eq!(q.login_gate(43, conn), LoginSaveGate::Ready);
    }
}
