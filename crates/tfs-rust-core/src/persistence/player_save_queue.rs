//! Player saves: one ordered writer on the I/O pool, the login gate that keeps a relog
//! from reading a row that is still being written, and the server save of online
//! players as one consistent snapshot.
//!
//! 772 reference: logout copies the character into the in-memory `PlayerDataPool`
//! (`crplayer.cc:15-16`, `:89`) and relogin is served from that slot, so a relog never
//! sees older data than the last logout. The writer thread flushes dirty slots later
//! (`writer.cc:410` `SavePlayerDataOrder` → `crplayer.cc:2919` `SavePlayerPoolSlots`,
//! issued every 15 minutes from `main.cc:387-389`). Rust has no pool and loads from
//! MariaDB, so the same guarantee comes from these rules (audit H1):
//!
//! 1. Every save is a job, and jobs commit one at a time in the order they were queued.
//!    An older snapshot of a character can never commit after a newer one. A queued solo
//!    snapshot that has not started is replaced by a newer one of the same character.
//! 2. A login load that finished while a job holding that character was queued or in
//!    flight, or that started before such a job committed, is thrown away and run again
//!    after the commit.
//! 3. Shutdown and panic saves wait for the job in flight and write the queued jobs, in
//!    order, before their own.
//!
//! Online characters are not saved on a timer by default, as in 772: an online character
//! lives only in RAM until logout, server save or shutdown. `onlinePlayerSaveInterval`
//! (minutes, default 0 = off) turns on a timed save of every online character. It is off
//! because it stalls the game thread for the whole snapshot (153 ms at 1000 players with
//! full depots). A staggered or dirty-flag save would open crash-rollback dupes, so the
//! timed save, when on, takes everyone in one round like the server save.
//! The server save snapshots every online character in the same game round and commits
//! them as one transaction, so a crash restores all of them to the same moment.
//! A completed trade saves both sides the same way, so a logout right after a trade
//! cannot leave one side saved and the other rolled back.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use tfs_rust_common::{ConnId, GameCommand};
use tfs_rust_db::player::{PlayerSaveData, PlayerStore};
use tfs_rust_db::{HouseTilesSave, HouseWorldSave};
use tokio::task::JoinHandle;

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::mail::append_gate::MailWrite;
use crate::persistence::house_save_links::SaveNode;
use tfs_rust_common::PlayerGuid;

/// Seconds to wait before each retry of a failed job (audit H4). A database restart or
/// failover lasts seconds to a few minutes; retrying at once and then dropping the job
/// lost logout saves for good. After the last delay the job is given up, so one job the
/// database can never accept does not block every later save.
const SAVE_RETRY_DELAYS_SECS: [u64; 10] = [1, 5, 15, 30, 60, 60, 60, 60, 60, 60];
/// Retry delays of the awaited shutdown, reboot and panic writes. Short, because the
/// process is about to exit (`shutdownSaveTimeout`, `panic_save::PANIC_SAVE_WAIT`).
const FLUSH_RETRY_DELAYS_SECS: [u64; 3] = [1, 5, 15];

/// Delay before retry number `retries_done + 1`, or `None` when the job is given up.
fn save_retry_delay(retries_done: u8) -> Option<std::time::Duration> {
    SAVE_RETRY_DELAYS_SECS
        .get(usize::from(retries_done))
        .map(|&s| std::time::Duration::from_secs(s))
}

/// Write one job in one transaction.
async fn write_job(
    db: &tfs_rust_db::DbPool,
    players: &[Arc<PlayerSaveData>],
    houses: &HouseTilesSave,
    world_houses: Option<&HouseWorldSave>,
    mail: Option<&MailWrite>,
) -> Result<(), tfs_rust_db::DbError> {
    let mail = match mail {
        Some(mail) => Some(mail.rows(db).await?),
        None => None,
    };
    PlayerStore::new(db)
        .save_players_and_world(players, houses, world_houses, mail)
        .await
}

/// Write one job, retrying a failure after each of `delays_secs`.
async fn save_with_retry(
    db: &tfs_rust_db::DbPool,
    players: &[Arc<PlayerSaveData>],
    houses: &HouseTilesSave,
    world_houses: Option<&HouseWorldSave>,
    mail: Option<&MailWrite>,
    delays_secs: &[u64],
) -> tfs_rust_common::error::Result<()> {
    let mut attempt = 0usize;
    loop {
        match write_job(db, players, houses, world_houses, mail).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                let Some(&delay) = delays_secs.get(attempt) else {
                    return Err(e.into());
                };
                tracing::warn!(
                    ?e,
                    players = players.len(),
                    retry_in_secs = delay,
                    "awaited player save failed; retrying"
                );
                tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
                attempt += 1;
            }
        }
    }
}

/// The shutdown flush's own write of everyone still online, with the flush retries.
pub(crate) async fn save_on_flush(
    db: &tfs_rust_db::DbPool,
    players: &[Arc<PlayerSaveData>],
    houses: &HouseTilesSave,
) -> tfs_rust_common::error::Result<()> {
    save_with_retry(db, players, houses, None, None, &FLUSH_RETRY_DELAYS_SECS).await
}
/// Config key for the optional timed save of online characters, in minutes; 0 is off.
const ONLINE_SAVE_INTERVAL_KEY: &str = "onlinePlayerSaveInterval";

/// Whether the timed online save fires on this wall-clock minute (`main.cc:387` minute arm).
fn online_save_due(interval_minutes: i64, minute: u32) -> bool {
    interval_minutes > 0 && interval_minutes <= 60 && minute.is_multiple_of(interval_minutes as u32)
}

/// Characters written together in one transaction.
struct SaveJob {
    id: u64,
    players: Vec<Arc<PlayerSaveData>>,
    /// Houses linked to these players (`house_save_links`), written in the same transaction.
    houses: Arc<HouseTilesSave>,
    /// Every house of the world, for a server save that keeps the world running
    /// (`queue_world_save`): written in the same transaction, after the players.
    world_houses: Option<Arc<HouseWorldSave>>,
    /// Mail these players sent to an offline character, written in the same transaction.
    mail: Option<Arc<MailWrite>>,
    reason: &'static str,
    retries: u8,
    /// `push_seq` when this job last took a snapshot (set again when a solo job is replaced).
    seq: u64,
}

/// What one job writes, as the flush path writes it.
pub(crate) struct FlushJob {
    pub players: Vec<Arc<PlayerSaveData>>,
    pub houses: Arc<HouseTilesSave>,
    pub world_houses: Option<Arc<HouseWorldSave>>,
    pub mail: Option<Arc<MailWrite>>,
}

/// The write a flush found running. Its task says whether it committed; `job` is written
/// again if it did not, and is `None` when the flush already took the snapshot over.
pub(crate) struct FlushInFlight {
    handle: JoinHandle<bool>,
    job: Option<FlushJob>,
}

/// Job id of the ack `write_flush` sends itself so logins a drained save was holding
/// start again. Real job ids start at 1.
pub(crate) const FLUSH_RELEASE_JOB: u64 = 0;

/// `older` with `newer`'s rows in place of any house both hold.
fn merge_house_saves(older: &HouseTilesSave, newer: &HouseTilesSave) -> HouseTilesSave {
    let mut out = newer.clone();
    for &h in &older.house_ids {
        if !newer.house_ids.contains(&h) {
            out.house_ids.push(h);
            let h = i32::try_from(h).unwrap_or(i32::MAX);
            out.rows
                .extend(older.rows.iter().filter(|r| r.house_id == h).cloned());
        }
    }
    out
}

impl SaveJob {
    fn into_flush(self) -> FlushJob {
        FlushJob {
            players: self.players,
            houses: self.houses,
            world_houses: self.world_houses,
            mail: self.mail,
        }
    }

    fn guids(&self) -> impl Iterator<Item = u32> + '_ {
        self.players.iter().map(|d| guid_of(d))
    }
}

fn guid_of(data: &PlayerSaveData) -> u32 {
    u32::try_from(data.player.id).unwrap_or(0)
}

/// What the login path must do with a finished `PlayerLoaded` for `guid`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoginSaveGate {
    /// No save raced the load; use it.
    Ready,
    /// A save is still queued or in flight; hold the login until it commits, then load again.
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
    /// Logins waiting on characters this job wrote, to be loaded again now.
    pub reload: Vec<LoginReload>,
}

#[derive(Default)]
pub(crate) struct PlayerSaveQueue {
    waiting: VecDeque<SaveJob>,
    in_flight: Option<(SaveJob, Option<JoinHandle<bool>>)>,
    next_job_id: u64,
    /// `guid` → number of queued or in-flight jobs holding a snapshot of it.
    pending: HashMap<PlayerGuid, usize>,
    /// Bumped on every committed (or abandoned) job.
    ack_epoch: u64,
    /// `guid` → `ack_epoch` of the last finished job that held it.
    last_ack: HashMap<PlayerGuid, u64>,
    /// `conn` → `ack_epoch` when its login load started.
    load_epoch: HashMap<ConnId, u64>,
    waiting_logins: HashMap<u32, Vec<LoginReload>>,
    /// Logins a drained job was holding (`take_for_flush`), to start again on the next
    /// ack (`FLUSH_RELEASE_JOB`).
    released_logins: Vec<LoginReload>,
    /// Bumped on every push; orders snapshots against simulation steps.
    push_seq: u64,
    /// `push_seq` when the current simulation step began (`begin_step`).
    step_start_seq: u64,
    /// Between `begin_step` and `end_save_step`: a job queued by this step must not
    /// start writing yet, so a panic later in the step can still drop it.
    in_step: bool,
}

impl PlayerSaveQueue {
    /// Jobs not yet committed (queued plus in flight).
    #[cfg(test)]
    pub(crate) fn in_flight_count(&self) -> usize {
        self.waiting.len() + usize::from(self.in_flight.is_some())
    }

    /// Whether a save holding `guid` is queued, being written or waiting to retry.
    pub(crate) fn has_pending_save(&self, guid: PlayerGuid) -> bool {
        self.pending.contains_key(&guid)
    }

    pub(crate) fn note_load_started(&mut self, conn_id: ConnId) {
        self.load_epoch.insert(conn_id, self.ack_epoch);
    }

    pub(crate) fn forget_load(&mut self, conn_id: ConnId) {
        self.load_epoch.remove(&conn_id);
    }

    /// Decide what to do with a finished load for `guid` on `conn_id`.
    pub(crate) fn login_gate(&mut self, guid: PlayerGuid, conn_id: ConnId) -> LoginSaveGate {
        let started = self.load_epoch.remove(&conn_id);
        if self.pending.contains_key(&guid) {
            return LoginSaveGate::WaitForSave;
        }
        match (started, self.last_ack.get(&guid)) {
            (Some(started), Some(&acked)) if acked > started => LoginSaveGate::Reload,
            _ => LoginSaveGate::Ready,
        }
    }

    pub(crate) fn wait_for_save(&mut self, guid: PlayerGuid, login: LoginReload) {
        self.waiting_logins
            .entry(guid.get())
            .or_default()
            .push(login);
    }

    /// The character's rows were written outside the queue (an offline rent or auction
    /// payment, a house depot dump): a login load that started before now read the old
    /// rows and must run again.
    pub(crate) fn note_direct_write(&mut self, guid: PlayerGuid) {
        self.ack_epoch += 1;
        self.last_ack.insert(guid, self.ack_epoch);
    }

    /// A character is in the world again: its ack history no longer matters.
    pub(crate) fn note_logged_in(&mut self, guid: PlayerGuid) {
        if !self.pending.contains_key(&guid) {
            self.last_ack.remove(&guid);
        }
    }

    /// Mark the start of one guarded simulation step (`panic_save::guard`).
    pub(crate) fn begin_step(&mut self) {
        self.step_start_seq = self.push_seq;
        self.in_step = true;
    }

    /// Take the in-flight write and every queued job, in order (shutdown).
    /// The queue is empty afterwards; a late ack for the taken job is ignored.
    pub(crate) fn take_for_flush(&mut self) -> (Option<FlushInFlight>, Vec<FlushJob>) {
        self.take_for_flush_up_to(u64::MAX)
    }

    /// As `take_for_flush`, but drop every job whose snapshot was taken after `max_seq`.
    /// A job queued inside a step never starts before the step ends (`in_step`), so the
    /// in-flight job is always older than the failing step; the abort is only a backstop.
    fn take_for_flush_up_to(&mut self, max_seq: u64) -> (Option<FlushInFlight>, Vec<FlushJob>) {
        let (in_flight, retrying) = match self.in_flight.take() {
            Some((job, Some(h))) if job.seq > max_seq => {
                h.abort();
                (None, None)
            }
            // A job in retry may be sleeping out its backoff. Stop it and write its
            // snapshot first in the flush instead: writing the same snapshot twice is
            // harmless, waiting a minute at shutdown is not.
            Some((job, h)) if job.retries > 0 => {
                if let Some(h) = &h {
                    h.abort();
                }
                let stopped = h.map(|handle| FlushInFlight { handle, job: None });
                (stopped, Some(job.into_flush()))
            }
            Some((job, h)) => {
                let job = Some(job.into_flush());
                (h.map(|handle| FlushInFlight { handle, job }), None)
            }
            None => (None, None),
        };
        let queued = retrying
            .into_iter()
            .chain(
                self.waiting
                    .drain(..)
                    .filter(|j| j.seq <= max_seq)
                    .map(SaveJob::into_flush),
            )
            .collect();
        // No ack will come for these jobs. A login load already running read rows the
        // caller is about to write, so it must run again; a login held for one of the
        // jobs is started again by the caller's release ack.
        self.ack_epoch += 1;
        for (guid, _) in self.pending.drain() {
            self.last_ack.insert(guid, self.ack_epoch);
        }
        self.released_logins
            .extend(self.waiting_logins.drain().flat_map(|(_, logins)| logins));
        (in_flight, queued)
    }

    /// Queue `players` as one job. A solo snapshot replaces a queued, not yet started
    /// solo snapshot of the same character when no later job holds that character.
    fn push(
        &mut self,
        players: Vec<Arc<PlayerSaveData>>,
        houses: HouseTilesSave,
        world_houses: Option<HouseWorldSave>,
        mail: Option<MailWrite>,
        reason: &'static str,
    ) {
        self.push_seq += 1;
        let seq = self.push_seq;
        if let [only] = players.as_slice() {
            let guid = guid_of(only);
            // Only a job this step queued may be overwritten: an older one holds a
            // snapshot the panic path must still be able to write.
            let step_start = self.step_start_seq;
            if let Some(job) = self
                .waiting
                .iter_mut()
                .rev()
                .find(|j| j.guids().any(|g| g == guid))
                && job.players.len() == 1
                && job.world_houses.is_none()
                && world_houses.is_none()
                && job.mail.is_none()
                && mail.is_none()
                && job.seq > step_start
            {
                job.players[0] = only.clone();
                if !houses.is_empty() {
                    job.houses = Arc::new(merge_house_saves(&job.houses, &houses));
                }
                job.reason = reason;
                job.seq = seq;
                return;
            }
        }
        for d in &players {
            *self
                .pending
                .entry(tfs_rust_common::PlayerGuid::new(guid_of(d)))
                .or_default() += 1;
        }
        self.next_job_id += 1;
        self.waiting.push_back(SaveJob {
            id: self.next_job_id,
            players,
            houses: Arc::new(houses),
            world_houses: world_houses.map(Arc::new),
            mail: mail.map(Arc::new),
            reason,
            retries: 0,
            seq,
        });
    }

    /// Start the next job when nothing is in flight.
    fn start_next(
        &mut self,
        db: &tfs_rust_db::DbPool,
        tx: &tokio::sync::mpsc::UnboundedSender<GameCommand>,
    ) {
        if self.in_flight.is_some() {
            return;
        }
        // Inside a step, start only jobs queued before it (see `in_step`).
        if self.in_step
            && self
                .waiting
                .front()
                .is_some_and(|j| j.seq > self.step_start_seq)
        {
            return;
        }
        let Some(job) = self.waiting.pop_front() else {
            return;
        };
        let handle = spawn_save(db.clone(), tx.clone(), &job, std::time::Duration::ZERO);
        self.in_flight = Some((job, handle));
    }
}

impl GameWorld {
    /// Queue a save of one character, behind every save already queued.
    pub(crate) fn queue_player_save(&mut self, data: PlayerSaveData, reason: &'static str) {
        self.queue_player_saves(vec![data], reason);
    }

    /// Queue several characters as one transaction, behind every save already queued.
    /// Houses and online characters that exchanged items with them join the same
    /// transaction (`house_save_links`).
    pub(crate) fn queue_player_saves(
        &mut self,
        mut datas: Vec<PlayerSaveData>,
        reason: &'static str,
    ) {
        if datas.is_empty() {
            return;
        }
        if let Some(capture) = self.save_capture.as_mut() {
            capture.extend(datas.into_iter().map(|d| (reason, d)));
            return;
        }
        let houses = self.take_linked_house_saves(&mut datas);
        self.queue_save_job(datas, houses, None, None, reason);
    }

    /// Mail to an offline character together with its `senders`, who no longer have it.
    pub(crate) fn queue_mail_save(&mut self, senders: &[SaveNode], mail: MailWrite) {
        let mut datas = Vec::new();
        let houses = self.take_saves_of(senders, &mut datas);
        self.queue_save_job(datas, houses, None, Some(mail), "mail");
    }

    /// The server save that keeps the world running (`/save`, `saveServer()`): every
    /// online character and every house as of this game round, as one job behind the
    /// saves already queued. Nothing is written on the game thread (audit M1).
    pub(crate) fn queue_world_save(&mut self, reason: &'static str) {
        let started = std::time::Instant::now();
        let cids: Vec<CreatureId> = self.player_by_guid.values().copied().collect();
        let mut datas = Vec::with_capacity(cids.len());
        for cid in cids {
            match self.build_player_save_data(cid) {
                Ok(data) => datas.push(data),
                Err(e) => tracing::warn!(?e, ?cid, reason, "player save snapshot failed"),
            }
        }
        // Every house rides in this job, so the links are settled; the linked rows
        // themselves are covered by the world snapshot.
        let _ = self.take_linked_house_saves(&mut datas);
        let world_houses = self.house_world_save();
        self.houses.persist_needed = false;
        tracing::info!(
            players = datas.len(),
            house_tiles = world_houses.tiles.len(),
            snapshot_us = started.elapsed().as_micros() as u64,
            reason,
            "world save queued"
        );
        self.queue_save_job(
            datas,
            HouseTilesSave::default(),
            Some(world_houses),
            None,
            reason,
        );
    }

    fn queue_save_job(
        &mut self,
        datas: Vec<PlayerSaveData>,
        houses: HouseTilesSave,
        world_houses: Option<HouseWorldSave>,
        mail: Option<MailWrite>,
        reason: &'static str,
    ) {
        let players: Vec<_> = datas.into_iter().map(Arc::new).collect();
        let Some(tx) = self.scheduler.as_ref().map(|s| s.ctrl_sender()) else {
            // Unit tests without a scheduler: no ack lane, keep plain fire-and-forget.
            let db = self.save_db.clone();
            let _ = crate::io_runtime::spawn_io(async move {
                if let Err(e) =
                    write_job(&db, &players, &houses, world_houses.as_ref(), mail.as_ref()).await
                {
                    tracing::error!(?e, reason, "player save failed");
                }
            });
            return;
        };
        let db = self.save_db.clone();
        self.player_saves
            .push(players, houses, world_houses, mail, reason);
        self.player_saves.start_next(&db, &tx);
    }

    /// Ack from the I/O pool for job `job_id`. Retries a failed job, or releases logins
    /// waiting on its characters and starts the next job.
    pub(crate) fn apply_player_save_finished(&mut self, job_id: u64, ok: bool) -> SaveAckOutcome {
        let mut outcome = SaveAckOutcome { reload: Vec::new() };
        let Some(tx) = self.scheduler.as_ref().map(|s| s.ctrl_sender()) else {
            return outcome;
        };
        let db = self.save_db.clone();
        let q = &mut self.player_saves;
        outcome.reload.append(&mut q.released_logins);
        let Some((job, handle)) = q.in_flight.as_mut() else {
            return outcome;
        };
        if job.id != job_id {
            return outcome;
        }
        if !ok && let Some(delay) = save_retry_delay(job.retries) {
            job.retries += 1;
            tracing::warn!(
                job = job.id,
                players = job.players.len(),
                retry = job.retries,
                retry_in_secs = delay.as_secs(),
                "player save failed; retrying"
            );
            *handle = spawn_save(db, tx, job, delay);
            return outcome;
        }
        let Some((job, _)) = q.in_flight.take() else {
            return outcome;
        };
        if !ok {
            tracing::error!(
                job = job.id,
                players = job.players.len(),
                reason = job.reason,
                "player save failed after retries; releasing waiting logins"
            );
            ack_mail(&tx, job.mail.as_deref(), false);
        }
        q.ack_epoch += 1;
        for guid in job.guids() {
            let left = q
                .pending
                .get_mut(&tfs_rust_common::PlayerGuid::new(guid))
                .map(|n| {
                    *n -= 1;
                    *n
                });
            if left == Some(0) {
                q.pending.remove(&tfs_rust_common::PlayerGuid::new(guid));
                q.last_ack
                    .insert(tfs_rust_common::PlayerGuid::new(guid), q.ack_epoch);
                outcome
                    .reload
                    .extend(q.waiting_logins.remove(&guid).unwrap_or_default());
            }
        }
        q.start_next(&db, &tx);
        outcome
    }

    /// The guarded step finished without a panic: its queued saves may start.
    pub(crate) fn end_save_step(&mut self) {
        self.player_saves.in_step = false;
        let Some(tx) = self.scheduler.as_ref().map(|s| s.ctrl_sender()) else {
            return;
        };
        let db = self.save_db.clone();
        self.player_saves.start_next(&db, &tx);
    }

    /// Optional timed save of online characters, run from the minute arm. Off unless
    /// `onlinePlayerSaveInterval` is set; 772 has no such save.
    pub(crate) fn maybe_queue_timed_online_save(&mut self, minute: u32) {
        let interval = crate::config::get_i64_or(self.config.as_ref(), ONLINE_SAVE_INTERVAL_KEY, 0)
            .unwrap_or(0);
        if online_save_due(interval, minute) {
            self.queue_online_player_saves("timed");
        }
    }

    /// Snapshot every online character in this game round and queue them as one
    /// transaction: the server save that keeps the world running, and the optional
    /// timed save.
    pub(crate) fn queue_online_player_saves(&mut self, reason: &'static str) {
        let started = std::time::Instant::now();
        let cids: Vec<CreatureId> = self.player_by_guid.values().copied().collect();
        let mut datas = Vec::with_capacity(cids.len());
        for cid in cids {
            match self.build_player_save_data(cid) {
                Ok(data) => datas.push(data),
                Err(e) => tracing::warn!(?e, ?cid, reason, "player save snapshot failed"),
            }
        }
        tracing::info!(
            players = datas.len(),
            snapshot_us = started.elapsed().as_micros() as u64,
            reason,
            "online player save queued"
        );
        self.queue_player_saves(datas, reason);
    }

    /// Both sides of a completed trade, in one transaction, so a logout and crash right
    /// after the trade cannot leave the item on both characters or on neither.
    pub(crate) fn queue_trade_pair_save(&mut self, a: CreatureId, b: CreatureId) {
        let mut datas = Vec::with_capacity(2);
        for cid in [a, b] {
            match self.build_player_save_data(cid) {
                Ok(data) => datas.push(data),
                Err(e) => tracing::warn!(?e, ?cid, "trade save snapshot failed"),
            }
        }
        self.queue_player_saves(datas, "trade");
    }
}

/// Tell the outbox how the write of `mail` ended (`apply_mail_delivery_finished`).
fn ack_mail(
    tx: &tokio::sync::mpsc::UnboundedSender<GameCommand>,
    mail: Option<&MailWrite>,
    ok: bool,
) {
    if let Some(mail) = mail {
        let _ = tx.send(GameCommand::MailDeliveryFinished {
            guid: mail.guid,
            write: mail.write,
            ok,
        });
    }
}

fn spawn_save(
    db: tfs_rust_db::DbPool,
    tx: tokio::sync::mpsc::UnboundedSender<GameCommand>,
    job: &SaveJob,
    delay: std::time::Duration,
) -> Option<JoinHandle<bool>> {
    let job_id = job.id;
    let reason = job.reason;
    let players = job.players.clone();
    let houses = job.houses.clone();
    let world_houses = job.world_houses.clone();
    let mail = job.mail.clone();
    crate::io_runtime::spawn_io(async move {
        // Reports a failure if this task ends without reporting, so a panic in the
        // write can never leave the queue waiting for an ack that will not come.
        let mut ack = SaveAck {
            tx,
            job: job_id,
            sent: false,
        };
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        let started = std::time::Instant::now();
        let written = write_job(
            &db,
            &players,
            &houses,
            world_houses.as_deref(),
            mail.as_deref(),
        )
        .await;
        let ok = match written {
            Ok(()) => {
                ack_mail(&ack.tx, mail.as_deref(), true);
                if players.len() > 2 {
                    tracing::info!(
                        job = job_id,
                        players = players.len(),
                        reason,
                        write_ms = started.elapsed().as_millis() as u64,
                        "player save transaction committed"
                    );
                }
                true
            }
            Err(e) => {
                tracing::error!(
                    ?e,
                    job = job_id,
                    players = players.len(),
                    reason,
                    "player save failed"
                );
                false
            }
        };
        ack.send(ok);
        ok
    })
}

/// The ack of one save attempt. Dropped unsent (the task panicked or was cancelled), it
/// reports the attempt as failed; an ack for a job no longer in flight is ignored.
struct SaveAck {
    tx: tokio::sync::mpsc::UnboundedSender<GameCommand>,
    job: u64,
    sent: bool,
}

impl SaveAck {
    fn send(&mut self, ok: bool) {
        self.sent = true;
        let _ = self
            .tx
            .send(GameCommand::PlayerSaveFinished { job: self.job, ok });
    }
}

impl Drop for SaveAck {
    fn drop(&mut self) {
        if !self.sent {
            self.send(false);
        }
    }
}

/// Await the job in flight, then write the queued jobs in order.
/// Used before shutdown and panic saves so an older snapshot cannot land last.
pub(crate) async fn drain_player_save_queue(world: &mut GameWorld) {
    let flush = world.player_saves.take_for_flush();
    write_flush(world, flush).await;
}

/// Panic path: write only the jobs snapshotted before the step that panicked began.
/// Returns how many jobs were dropped.
pub(crate) async fn drain_player_save_queue_before_step(world: &mut GameWorld) -> usize {
    let q = &mut world.player_saves;
    let total = q.waiting.len() + usize::from(q.in_flight.is_some());
    let flush = q.take_for_flush_up_to(q.step_start_seq);
    let kept = flush.1.len() + usize::from(flush.0.is_some());
    write_flush(world, flush).await;
    total.saturating_sub(kept)
}

/// Wait for the running write. No ack is handled any more, so nothing else would retry it:
/// if it failed or died, its snapshot is returned to be written first.
async fn failed_in_flight(in_flight: Option<FlushInFlight>) -> Option<FlushJob> {
    let FlushInFlight { handle, job } = in_flight?;
    let committed = handle.await.unwrap_or(false);
    if committed { None } else { job }
}

async fn write_flush(world: &mut GameWorld, flush: (Option<FlushInFlight>, Vec<FlushJob>)) {
    let (in_flight, queued) = flush;
    let failed = failed_in_flight(in_flight).await;
    let db = world.save_db.clone();
    let tx = world.scheduler.as_ref().map(|s| s.ctrl_sender());
    for job in failed.into_iter().chain(queued) {
        let written = save_with_retry(
            &db,
            &job.players,
            &job.houses,
            job.world_houses.as_deref(),
            job.mail.as_deref(),
            &FLUSH_RETRY_DELAYS_SECS,
        )
        .await;
        if let Some(tx) = &tx {
            ack_mail(tx, job.mail.as_deref(), written.is_ok());
        }
        if let Err(e) = written {
            tracing::error!(
                ?e,
                players = job.players.len(),
                "queued player save on flush failed"
            );
        }
    }
    // Logins that were held for a drained job: start them again from the game loop.
    if !world.player_saves.released_logins.is_empty()
        && let Some(tx) = world.scheduler.as_ref().map(|s| s.ctrl_sender())
    {
        let _ = tx.send(GameCommand::PlayerSaveFinished {
            job: FLUSH_RELEASE_JOB,
            ok: true,
        });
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

    fn world_with_ack_lane() -> GameWorld {
        let mut world = minimal_world();
        let (tx, _game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
        world.scheduler = Some(std::rc::Rc::new(crate::scheduler::Scheduler::new(
            tx,
            tokio::runtime::Handle::current(),
        )));
        world
    }

    fn in_flight_id(world: &GameWorld) -> u64 {
        world.player_saves.in_flight.as_ref().unwrap().0.id
    }

    /// The panic path keeps every snapshot taken before the failing step began, even
    /// for a character the step saved again, and drops only what the step queued.
    #[test]
    fn panic_flush_keeps_pre_step_saves_and_drops_the_steps_own() {
        let _rt = test_runtime().enter();
        let mut world = world_with_ack_lane();
        world.queue_player_save(save_data(1, 10), "solo");
        world.queue_player_save(save_data(2, 20), "logout");
        world.queue_player_save(save_data(4, 40), "solo");
        world.player_saves.begin_step();
        world.queue_player_save(save_data(3, 30), "solo");
        world.queue_player_save(save_data(2, 21), "solo");
        world.queue_player_save(save_data(2, 22), "solo");
        let (_, queued) = world
            .player_saves
            .take_for_flush_up_to(world.player_saves.step_start_seq);
        let levels: Vec<Vec<i32>> = queued
            .iter()
            .map(|job| job.players.iter().map(|d| d.player.level).collect())
            .collect();
        assert_eq!(
            levels,
            vec![vec![20], vec![40]],
            "the logout save of 2 survives; 3 and the step's re-saves of 2 are dropped"
        );
    }

    /// A login load that was already running when the queue was drained read the row
    /// before the drain wrote it: it must load again, not be accepted (audit M2).
    #[test]
    fn a_load_started_before_a_drain_is_loaded_again() {
        let _rt = test_runtime().enter();
        let mut world = world_with_ack_lane();
        let conn = ConnId(5);
        world.player_saves.note_load_started(conn);
        world.queue_player_save(save_data(42, 10), "logout");
        let _ = world.player_saves.take_for_flush();
        assert_eq!(
            world.player_saves.login_gate(PlayerGuid::new(42), conn),
            LoginSaveGate::Reload
        );
    }

    /// A login held for a save the drain took over is started again afterwards.
    #[test]
    fn a_login_waiting_on_a_drained_save_is_released() {
        let _rt = test_runtime().enter();
        let mut world = world_with_ack_lane();
        world.queue_player_save(save_data(42, 10), "logout");
        world.player_saves.wait_for_save(
            PlayerGuid::new(42),
            LoginReload {
                conn_id: ConnId(9),
                name: "X".into(),
                operating_system: 0,
                otclient_v8: 0,
                peer_ip: 0,
            },
        );
        let _ = world.player_saves.take_for_flush();
        let outcome = world.apply_player_save_finished(FLUSH_RELEASE_JOB, true);
        assert_eq!(outcome.reload.len(), 1);
        assert_eq!(outcome.reload[0].conn_id, ConnId(9));
    }

    /// A write that bypasses the queue (offline rent paid from a depot) makes a login
    /// load that started before it load again.
    #[test]
    fn a_direct_write_makes_an_earlier_load_run_again() {
        let mut q = PlayerSaveQueue::default();
        let (early, late) = (ConnId(1), ConnId(2));
        q.note_load_started(early);
        q.note_direct_write(PlayerGuid::new(7));
        q.note_load_started(late);
        assert_eq!(
            q.login_gate(PlayerGuid::new(7), early),
            LoginSaveGate::Reload
        );
        assert_eq!(q.login_gate(PlayerGuid::new(7), late), LoginSaveGate::Ready);
    }

    /// `/save` queues every house with the online characters as one job, also when
    /// nobody is online, and a shutdown flush still writes it.
    #[test]
    fn a_world_save_is_one_job_even_with_nobody_online() {
        let _rt = test_runtime().enter();
        let mut world = world_with_ack_lane();
        world.player_saves.begin_step();
        world.queue_world_save("server save");
        let (_, queued) = world.player_saves.take_for_flush();
        assert_eq!(queued.len(), 1);
        assert!(queued[0].players.is_empty());
        assert!(queued[0].world_houses.is_some());
    }

    /// A save task that dies without reporting still acks, as a failure, so the queue
    /// retries instead of waiting for ever.
    #[test]
    fn a_save_task_that_dies_reports_a_failed_attempt() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        drop(SaveAck {
            tx: tx.clone(),
            job: 7,
            sent: false,
        });
        assert!(matches!(
            rx.try_recv(),
            Ok(GameCommand::PlayerSaveFinished { job: 7, ok: false })
        ));
        let mut ack = SaveAck {
            tx,
            job: 8,
            sent: false,
        };
        ack.send(true);
        drop(ack);
        assert!(matches!(
            rx.try_recv(),
            Ok(GameCommand::PlayerSaveFinished { job: 8, ok: true })
        ));
        assert!(rx.try_recv().is_err(), "one ack per attempt");
    }

    /// A save queued inside a step does not start writing until the step ends, so a
    /// panic later in the same step can still drop it.
    #[test]
    fn save_queued_in_a_step_starts_only_after_the_step() {
        let _rt = test_runtime().enter();
        let mut world = world_with_ack_lane();
        world.player_saves.begin_step();
        world.queue_player_save(save_data(1, 10), "logout");
        assert!(
            world.player_saves.in_flight.is_none(),
            "held during the step"
        );
        world.end_save_step();
        assert!(
            world.player_saves.in_flight.is_some(),
            "starts once the step ends"
        );
    }

    /// A failed save backs off instead of retrying at once, and is given up only after
    /// the whole schedule (several minutes), not after three instant attempts.
    #[test]
    fn failed_save_backs_off_and_is_given_up_only_after_the_whole_schedule() {
        assert_eq!(save_retry_delay(0), Some(std::time::Duration::from_secs(1)));
        assert_eq!(save_retry_delay(1), Some(std::time::Duration::from_secs(5)));
        let total: u64 = SAVE_RETRY_DELAYS_SECS.iter().sum();
        assert!(total >= 300, "covers a database restart of several minutes");

        let _rt = test_runtime().enter();
        let mut world = world_with_ack_lane();
        world.queue_player_save(save_data(42, 10), "logout");
        let conn = ConnId(5);
        world.player_saves.note_load_started(conn);
        assert_eq!(
            world.player_saves.login_gate(PlayerGuid::new(42), conn),
            LoginSaveGate::WaitForSave
        );
        for n in 1..=SAVE_RETRY_DELAYS_SECS.len() {
            world.apply_player_save_finished(in_flight_id(&world), false);
            let (job, _) = world
                .player_saves
                .in_flight
                .as_ref()
                .expect("still retrying");
            assert_eq!(usize::from(job.retries), n);
            assert!(
                world
                    .player_saves
                    .pending
                    .contains_key(&tfs_rust_common::PlayerGuid::new(42)),
                "a relog keeps waiting while the save is retried"
            );
        }
        // The schedule is used up: the next failure gives the job up.
        world.apply_player_save_finished(in_flight_id(&world), false);
        assert_eq!(world.player_saves.in_flight_count(), 0);
    }

    /// Shutdown must not wait out a retry backoff: the retrying job is stopped and its
    /// snapshot is written first by the flush, ahead of the queued jobs.
    #[test]
    fn flush_takes_over_a_job_that_is_waiting_to_retry() {
        let _rt = test_runtime().enter();
        let mut world = world_with_ack_lane();
        world.queue_player_save(save_data(1, 10), "logout");
        world.queue_player_save(save_data(2, 20), "logout");
        world.apply_player_save_finished(in_flight_id(&world), false);
        assert_eq!(world.player_saves.in_flight.as_ref().unwrap().0.retries, 1);
        let (_, queued) = world.player_saves.take_for_flush();
        let levels: Vec<i32> = queued
            .iter()
            .map(|job| job.players[0].player.level)
            .collect();
        assert_eq!(levels, vec![10, 20], "the retrying job is written first");
    }

    /// Shutdown handles no acks, so a write that fails or dies while it waits must be
    /// written again by the flush. It used to be lost.
    #[tokio::test]
    async fn flush_writes_a_job_again_when_its_running_write_failed() {
        async fn level_written_again(write: JoinHandle<bool>) -> Option<i32> {
            let mut world = world_with_ack_lane();
            world.queue_player_save(save_data(1, 10), "logout all");
            world.player_saves.in_flight.as_mut().unwrap().1 = Some(write);
            let (in_flight, queued) = world.player_saves.take_for_flush();
            assert!(queued.is_empty());
            let job = failed_in_flight(in_flight).await?;
            Some(job.players[0].player.level)
        }
        assert_eq!(
            level_written_again(tokio::spawn(async { true })).await,
            None
        );
        assert_eq!(
            level_written_again(tokio::spawn(async { false })).await,
            Some(10)
        );
        let died = tokio::spawn(async { panic!("write died") });
        assert_eq!(level_written_again(died).await, Some(10));
    }

    #[test]
    fn timed_online_save_is_off_by_default_and_follows_the_interval() {
        assert!(!online_save_due(0, 0));
        assert!(!online_save_due(-5, 30));
        assert!(!online_save_due(61, 0));
        assert!(online_save_due(15, 0));
        assert!(online_save_due(15, 45));
        assert!(!online_save_due(15, 20));
        assert!(online_save_due(1, 7));
    }

    #[test]
    fn saves_commit_in_order_newest_queued_wins_and_release_waiting_login() {
        let _rt = test_runtime().enter();
        let mut world = world_with_ack_lane();

        world.queue_player_save(save_data(42, 10), "first");
        world.queue_player_save(save_data(42, 11), "second");
        world.queue_player_save(save_data(42, 12), "third");
        assert_eq!(world.player_saves.in_flight_count(), 2);
        assert_eq!(
            world.player_saves.waiting[0].players[0].player.level, 12,
            "newest queued snapshot wins"
        );

        // A relog arriving now must wait.
        let conn = ConnId(5);
        world.player_saves.note_load_started(conn);
        assert_eq!(
            world.player_saves.login_gate(PlayerGuid::new(42), conn),
            LoginSaveGate::WaitForSave
        );
        world.player_saves.wait_for_save(
            PlayerGuid::new(42),
            LoginReload {
                conn_id: conn,
                name: "Offline".into(),
                operating_system: 0,
                otclient_v8: 0,
                peer_ip: 0,
            },
        );

        // First commit starts the queued snapshot; the character is still pending.
        let out = world.apply_player_save_finished(in_flight_id(&world), true);
        assert!(out.reload.is_empty());
        let (job, _) = world.player_saves.in_flight.as_ref().unwrap();
        assert_eq!(job.players[0].player.level, 12);

        // A stale ack is ignored; a failure retries the same job.
        let out = world.apply_player_save_finished(999, true);
        assert!(out.reload.is_empty());
        let out = world.apply_player_save_finished(in_flight_id(&world), false);
        assert!(out.reload.is_empty());
        assert_eq!(world.player_saves.in_flight.as_ref().unwrap().0.retries, 1);

        // Commit releases the waiting login, which then loads again.
        let out = world.apply_player_save_finished(in_flight_id(&world), true);
        assert_eq!(out.reload.len(), 1);
        assert_eq!(world.player_saves.in_flight_count(), 0);
    }

    #[test]
    fn group_save_is_one_job_and_is_never_overtaken() {
        let _rt = test_runtime().enter();
        let mut world = world_with_ack_lane();

        world.queue_player_save(save_data(1, 10), "solo");
        world.queue_player_saves(vec![save_data(1, 11), save_data(2, 20)], "server save");
        // Newer solo snapshots of either character go behind the group, never into it.
        world.queue_player_save(save_data(1, 12), "solo");
        world.queue_player_save(save_data(2, 21), "solo");
        assert_eq!(world.player_saves.in_flight_count(), 4);
        assert_eq!(world.player_saves.waiting[0].players.len(), 2);
        assert_eq!(world.player_saves.waiting[0].players[0].player.level, 11);

        let conn = ConnId(9);
        world.player_saves.note_load_started(conn);
        assert_eq!(
            world.player_saves.login_gate(PlayerGuid::new(2), conn),
            LoginSaveGate::WaitForSave
        );

        for _ in 0..4 {
            world.apply_player_save_finished(in_flight_id(&world), true);
        }
        assert_eq!(world.player_saves.in_flight_count(), 0);
        assert!(world.player_saves.pending.is_empty());
    }

    #[test]
    fn gate_waits_while_in_flight_and_reloads_after_late_commit() {
        let mut q = PlayerSaveQueue::default();
        let conn = ConnId(7);
        q.note_load_started(conn);
        // Save committed after the load started → reload.
        q.ack_epoch += 1;
        q.last_ack
            .insert(tfs_rust_common::PlayerGuid::new(42), q.ack_epoch);
        assert_eq!(
            q.login_gate(PlayerGuid::new(42), conn),
            LoginSaveGate::Reload
        );

        // Load started after the commit → ready.
        q.note_load_started(conn);
        assert_eq!(
            q.login_gate(PlayerGuid::new(42), conn),
            LoginSaveGate::Ready
        );

        // Unrelated character → ready.
        q.note_load_started(conn);
        assert_eq!(
            q.login_gate(PlayerGuid::new(43), conn),
            LoginSaveGate::Ready
        );
    }
}
