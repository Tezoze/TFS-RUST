//! Tokio-driven game loop: command drain + `GameWorld::tick`.
//!
//! - **One engine for every client version:** beat-driven loop + ToDoQueue —
//!   [`run_game_loop`]. Per-version differences live in `MechanicsProfile` /
//!   `ProtocolCodec` only.
//! - Client packets are routed by [`crate::receiving`].
//!
// C++ reference: `Game::gameLoop`, `ServiceManager::threadFunc` (1098);
// `tibia-game-master/src/main.cc` `LaunchGame` / `AdvanceGame` (772).

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use tokio::signal;
use tokio::sync::mpsc::{Receiver, UnboundedReceiver};
use tokio::time::{MissedTickBehavior, interval_at};

use tfs_rust_common::{ConnId, GameCommand, GamePacket, OwnedPlayerLoad};
use tracing::{debug, error, info, trace, warn};

use crate::game_world::{GameWorld, OutgoingPacket};
use crate::ids::CreatureId;
use crate::login::{self, LoginIngest, MAX_CONCURRENT_LOGIN_LOADS, MAX_QUEUED_LOGIN_LOADS};
use crate::receiving::{PendingQueue, handle_game_packet};
use tfs_rust_common::PlayerGuid;
use tfs_rust_db::death::DeathStore;
use tfs_rust_db::player::LoadedPlayerData;
use tfs_rust_net::{
    GameCmdTx, MAX_GAME_COMMANDS_PER_TURN, OutRegistry, OutboundSendError, OutboundTx,
};

/// Game-thread-owned outbound writers — lock-free flush path (GL-3).
type OutputSinkMap = HashMap<ConnId, OutboundTx>;

/// 772 `ReceiveData` — one game packet per connection per wakeup (`receiving.cc:1796`).
fn game_packet_conn(cmd: &GameCommand) -> Option<ConnId> {
    match cmd {
        GameCommand::Game { conn_id, .. } => Some(*conn_id),
        _ => None,
    }
}

/// Histogram class for one inbound game packet (OBS CPU split).
fn cmd_obs_class(packet: &GamePacket) -> crate::obs::CmdObsClass {
    use crate::obs::CmdObsClass;
    match packet {
        GamePacket::Move(_)
        | GamePacket::AutoWalk { .. }
        | GamePacket::StopAutoWalk
        | GamePacket::Turn(_) => CmdObsClass::Walk,
        GamePacket::UseItem(_) | GamePacket::UseItemEx(_) | GamePacket::UseWithCreature { .. } => {
            CmdObsClass::Use
        }
        GamePacket::Say(_) => CmdObsClass::Talk,
        _ => CmdObsClass::Other,
    }
}

fn defer_extra_same_conn_game(
    cmd: GameCommand,
    served: &HashSet<ConnId>,
    deferred: &mut VecDeque<GameCommand>,
) -> Option<GameCommand> {
    if let Some(conn) = game_packet_conn(&cmd)
        && served.contains(&conn)
    {
        deferred.push_back(cmd);
        return None;
    }
    Some(cmd)
}

/// Persist every player still tied to a live game connection. Used for SIGINT / graceful shutdown
/// (awaited; not fire-and-forget).
///
/// Spawns saves onto the I/O pool (`io_runtime`) and `.await`s them. Do **not** use
/// `block_in_place` here — the game loop runs on a `LocalSet`, which panics on blocking.
/// Fire-and-forget `spawn` + await of `JoinHandle` is fine: other runtime workers poll DB I/O
/// while this LocalSet task yields.
// C++ ref: `src/game.cpp` `Game::saveGameState`
async fn flush_online_players_to_db(world: &mut GameWorld) -> anyhow::Result<()> {
    // Older queued snapshots must land before these (audit H1).
    crate::persistence::player_save_queue::drain_player_save_queue(world).await;
    // So do the small ordered writes (deaths, VIP list, bans, online list).
    crate::persistence::db_writer::flush().await;
    // Bank transfers still looking up their target and credits not written yet.
    world.flush_bank_on_shutdown().await;
    // Every body still in the world, connected or not: `LogoutAllPlayers` has already
    // unmapped connections, and bodies that could not log out (fight) stay here.
    let cids: Vec<CreatureId> = world.player_by_guid.values().copied().collect();
    let mut datas = Vec::with_capacity(cids.len());
    for cid in cids {
        match world.build_player_save_data(cid) {
            Ok(d) => datas.push(d),
            Err(e) => {
                warn!(
                    ?e,
                    ?cid,
                    "build_player_save_data failed during shutdown flush"
                );
            }
        }
    }
    let mut any_err = false;
    if datas.is_empty() {
        info!("shutdown: no online players to flush");
    } else {
        // One transaction with the houses they exchanged items with (`house_save_links`),
        // so no house and character can land on different sides of a failure.
        let houses = world.take_linked_house_saves(&mut datas);
        let n = datas.len();
        info!(
            saved = n,
            houses = houses.house_ids.len(),
            "shutdown: flushing online players to DB"
        );
        let db = world.save_db.clone();
        let datas: Vec<_> = datas.into_iter().map(std::sync::Arc::new).collect();
        let fut = async move {
            // Retried with a short backoff: one deadlock or dropped connection here
            // would otherwise roll everyone online back to their last save (audit H4).
            crate::persistence::player_save_queue::save_on_flush(&db, &datas, &houses).await
        };
        let joined = match crate::io_runtime::io_handle() {
            Some(h) => h.spawn(fut).await,
            None => Ok(fut.await),
        };
        match joined {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                any_err = true;
                error!(?e, "player save on shutdown failed");
            }
            Err(e) => {
                any_err = true;
                error!(?e, "shutdown save task join error");
            }
        }
        info!(saved = n, "shutdown: flushed online players to DB");
    }
    if let Err(e) = flush_kill_statistics(world).await {
        any_err = true;
        error!(?e, "kill statistics flush on shutdown failed");
    }
    if any_err {
        anyhow::bail!("shutdown flush: one or more player saves failed (see error logs above)");
    }
    Ok(())
}

/// Awaited kill-stat upsert (daily save / shutdown). Zeros RAM even with no players online.
async fn flush_kill_statistics(world: &mut GameWorld) -> anyhow::Result<()> {
    let rows = world.take_kill_statistics_flush();
    if rows.is_empty() {
        return Ok(());
    }
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs().min(u64::from(u32::MAX)) as u32);
    let db = world.db.clone();
    DeathStore::new(&db)
        .upsert_kill_statistics(&rows, time)
        .await
        .map_err(|e| anyhow::anyhow!("kill statistics flush failed: {e}"))
}

async fn handle_pending_save_tick(world: &mut GameWorld) -> anyhow::Result<bool> {
    match world.take_save_tick() {
        crate::persistence::server_save::ServerSaveTick::None => Ok(false),
        crate::persistence::server_save::ServerSaveTick::FlushStay => {
            world.save_live_map();
            // The world keeps running, so nothing here may wait for the database:
            // houses and online characters are snapshotted in this round and written
            // by the ordered save queue on the I/O pool (audit H5, M1). Rent and
            // auctions are never run by a save: 7.72 settles them once per start
            // (`InitHouses`, `houses.c:1577-1587`), here at boot and at the reboot fire.
            if world.houses.pending_depot_dumps.is_empty() {
                world.queue_world_save("server save");
            } else {
                // Items of a lost house are waiting for an offline owner's depot. That
                // needs the depot read back first, so this rare save still waits.
                if let Err(e) = world.persist_houses().await {
                    tracing::warn!(error = %e, "house save on server save failed");
                }
                world.queue_online_player_saves("server save");
            }
            Ok(false)
        }
        crate::persistence::server_save::ServerSaveTick::FlushReboot => {
            crate::shutdown::run(world, true).await;
            world.save_live_map();
            // The process keeps running, so this is the start 7.72 reaches by restarting.
            if let Err(e) = world.process_houses_at_reboot().await {
                tracing::warn!(error = %e, "house process/save on reboot save failed");
            }
            flush_online_players_to_db(world).await?;
            world.game_state = crate::game_state::GameState::Normal;
            Ok(false)
        }
        crate::persistence::server_save::ServerSaveTick::FlushShutdown => {
            crate::lua::scope::fire_on_shutdown(world);
            crate::shutdown::run(world, false).await;
            world.save_live_map();
            if let Err(e) = world.persist_houses().await {
                tracing::warn!(error = %e, "house save on shutdown save failed");
            }
            flush_online_players_to_db(world).await?;
            Ok(true)
        }
    }
}

fn register_output_sink(
    conn_id: ConnId,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
) {
    let Some(reg) = out_registry.as_ref() else {
        return;
    };
    if let Ok(g) = reg.lock()
        && let Some(tx) = g.get(&conn_id)
    {
        output_sinks.insert(conn_id, tx.clone());
    }
}

fn unregister_output_sink(conn_id: ConnId, output_sinks: &mut OutputSinkMap) {
    output_sinks.remove(&conn_id);
}

/// Ensure `output_sinks` has a live `OutboundTx`, mirroring from `OutRegistry` if needed.
fn ensure_output_sink<'a>(
    conn: ConnId,
    output_sinks: &'a mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
) -> Option<&'a OutboundTx> {
    if !output_sinks.contains_key(&conn)
        && let Some(reg) = out_registry
        && let Ok(g) = reg.lock()
        && let Some(tx) = g.get(&conn)
    {
        output_sinks.insert(conn, tx.clone());
    }
    output_sinks.get(&conn)
}

fn flush_pending_outgoing(
    world: &mut GameWorld,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
    pending_output_shed: &mut Vec<ConnId>,
) {
    let flush_start = Instant::now();
    flush_pending_outgoing_inner(world, output_sinks, out_registry, pending_output_shed);
    world
        .obs
        .record_flush_outgoing_us(flush_start.elapsed().as_micros() as u64);
}

fn flush_pending_outgoing_inner(
    world: &mut GameWorld,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
    pending_output_shed: &mut Vec<ConnId>,
) {
    let flushed = world.flush_output_buffers();
    if out_registry.is_none() && output_sinks.is_empty() {
        trace!(
            batches = flushed.len(),
            "flushed outgoing (no sinks — packets dropped)"
        );
        return;
    }
    for (conn, blobs) in flushed {
        let Some(tx) = ensure_output_sink(conn, output_sinks, out_registry) else {
            warn!(
                conn_id = conn.0,
                packets = blobs.len(),
                "no output sink — re-queuing pending batch"
            );
            world
                .sessions
                .outgoing
                .entry(conn)
                .or_default()
                .extend(blobs);
            continue;
        };
        world.obs.note_output_queued_bytes(tx.queued_bytes());
        match tx.try_send(blobs) {
            Ok(()) => {}
            Err((OutboundSendError::Closed, batch)) => {
                // Writer gone — re-queue then shed so disconnect can close cleanly.
                warn!(
                    conn_id = conn.0,
                    packets = batch.len(),
                    "outbound closed — re-queuing and shedding connection"
                );
                world
                    .sessions
                    .outgoing
                    .entry(conn)
                    .or_default()
                    .extend(batch);
                output_sinks.remove(&conn);
                pending_output_shed.push(conn);
            }
            Err((OutboundSendError::Full, batch)) => {
                // Soft backpressure: do not disconnect — dropping a floor-change `0x64`
                // desyncs OTClient. Re-queue for the next flush; shed only on SlowClient.
                // Debug, not warn: this repeats every beat while a client is behind, and a
                // client can cause it at will. `record_output_full` keeps the count.
                debug!(
                    conn_id = conn.0,
                    queued_bytes = tx.queued_bytes(),
                    "output batch channel full — re-queuing (not shedding)"
                );
                world.obs.record_output_full();
                world
                    .sessions
                    .outgoing
                    .entry(conn)
                    .or_default()
                    .extend(batch);
            }
            Err((OutboundSendError::SlowClient { queued, batch }, returned)) => {
                warn!(
                    conn_id = conn.0,
                    queued,
                    batch,
                    returned_packets = returned.len(),
                    "output hard byte cap exceeded — shedding slow client"
                );
                world.obs.record_output_slow_shed();
                world
                    .sessions
                    .outgoing
                    .entry(conn)
                    .or_default()
                    .extend(returned);
                pending_output_shed.push(conn);
            }
        }
    }
}

/// Push one connection's pending packets onto its outbound writer.
/// On failure, re-queues the batch (caller may still close the connection afterward).
fn flush_conn_outgoing(
    world: &mut GameWorld,
    conn_id: ConnId,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
) {
    let Some(blobs) = world.sessions.outgoing.remove(&conn_id) else {
        return;
    };
    if blobs.is_empty() {
        return;
    }
    let Some(tx) = ensure_output_sink(conn_id, output_sinks, out_registry) else {
        // The client closed the socket: the net task unregisters the writer before it
        // reports the disconnect (audit M5), so there is nobody left to send these to.
        debug!(
            conn_id = conn_id.0,
            packets = blobs.len(),
            "disconnect flush: socket already closed — dropping"
        );
        return;
    };
    if let Err((err, batch)) = tx.try_send(blobs) {
        warn!(
            conn_id = conn_id.0,
            ?err,
            returned = batch.len(),
            "disconnect flush failed — re-queuing"
        );
        world
            .sessions
            .outgoing
            .entry(conn_id)
            .or_default()
            .extend(batch);
    }
}

/// Drop game-thread + registry `OutboundTx` so the writer task exits and TCP shuts down
/// (TFS `ProtocolGame::disconnect` / 772 `logout` → connection close).
/// Also drop `sessions.outgoing` — a re-queued batch here can never drain and would be
/// re-taken by `flush_output_buffers` every beat (`20260920T090253Z`).
fn close_output_connection(
    world: &mut GameWorld,
    conn_id: ConnId,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
) {
    output_sinks.remove(&conn_id);
    world.sessions.outgoing.remove(&conn_id);
    if let Some(reg) = out_registry
        && let Ok(mut g) = reg.lock()
    {
        g.remove(&conn_id);
    }
}

fn drain_dead_conns_on_shutdown(
    world: &mut GameWorld,
    pending_login_conns: &mut LoginIngest,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
) {
    let dead: Vec<ConnId> = world.sessions.dead_state.keys().copied().collect();
    for conn_id in dead {
        handle_player_disconnect(
            world,
            pending_login_conns,
            conn_id,
            false,
            output_sinks,
            out_registry,
        );
    }
}

fn drain_output_shed(
    world: &mut GameWorld,
    pending_login_conns: &mut LoginIngest,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
    pending_output_shed: &mut Vec<ConnId>,
) {
    for conn in pending_output_shed.drain(..) {
        handle_player_disconnect(
            world,
            pending_login_conns,
            conn,
            false, // dead connection / shed — StopFight=false
            output_sinks,
            out_registry,
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoopExit {
    Shutdown,
    ChannelClosed,
}

/// Spawn Tokio DB load; never await I/O on the game thread (GL-1).
/// Overflow waits in `LoginIngest` (TCP held) instead of `PlayerLoadFailed`.
#[allow(clippy::too_many_arguments)]
fn begin_player_login_load(
    world: &mut GameWorld,
    cmd_tx: &GameCmdTx,
    pending_login_conns: &mut LoginIngest,
    login_started: &mut HashMap<ConnId, Instant>,
    conn_id: tfs_rust_common::ConnId,
    name: String,
    operating_system: u16,
    otclient_v8: u16,
    peer_ip: u32,
) {
    if pending_login_conns.contains(&conn_id) {
        warn!(
            conn_id = conn_id.0,
            %name,
            "login load already in flight for connection"
        );
        return;
    }
    if pending_login_conns.len() >= MAX_CONCURRENT_LOGIN_LOADS {
        let queued = pending_login_conns.try_enqueue(login::QueuedLoginLoad {
            conn_id,
            name: name.clone(),
            operating_system,
            otclient_v8,
            peer_ip,
        });
        if queued {
            world.sessions.login_pending.insert(conn_id);
            debug!(
                conn_id = conn_id.0,
                %name,
                in_flight = pending_login_conns.len(),
                queued = pending_login_conns.wait_len(),
                cap = MAX_CONCURRENT_LOGIN_LOADS,
                "login load queued — concurrent cap reached"
            );
            return;
        }
        warn!(
            conn_id = conn_id.0,
            %name,
            in_flight = pending_login_conns.len(),
            queued = pending_login_conns.wait_len(),
            cap = MAX_CONCURRENT_LOGIN_LOADS,
            wait_cap = MAX_QUEUED_LOGIN_LOADS,
            "rejecting login load — wait queue full"
        );
        let _ = cmd_tx.send(GameCommand::PlayerLoadFailed {
            conn_id,
            name,
            reason: format!(
                "too many queued login loads (in-flight {MAX_CONCURRENT_LOGIN_LOADS}, wait {MAX_QUEUED_LOGIN_LOADS})"
            ),
        });
        return;
    }
    spawn_player_login_load(
        world,
        cmd_tx,
        pending_login_conns,
        login_started,
        conn_id,
        name,
        operating_system,
        otclient_v8,
        peer_ip,
    );
}

fn spawn_player_login_load(
    world: &mut GameWorld,
    cmd_tx: &GameCmdTx,
    pending_login_conns: &mut LoginIngest,
    login_started: &mut HashMap<ConnId, Instant>,
    conn_id: tfs_rust_common::ConnId,
    name: String,
    operating_system: u16,
    otclient_v8: u16,
    peer_ip: u32,
) {
    let _ = pending_login_conns.insert(conn_id);
    world.sessions.login_pending.insert(conn_id);
    login_started.insert(conn_id, Instant::now());
    world.obs.note_concurrent_logins(pending_login_conns.len());

    world.player_saves.note_load_started(conn_id);
    let db = world.db.clone();
    let tx = cmd_tx.clone();
    let load_name = name;
    let _ = crate::io_runtime::spawn_io(async move {
        match login::load_player_data(&db, &load_name).await {
            Ok(data) => {
                let _ = tx.send(GameCommand::PlayerLoaded {
                    conn_id,
                    name: load_name,
                    operating_system,
                    otclient_v8,
                    peer_ip,
                    data: OwnedPlayerLoad::new(data),
                });
            }
            Err(e) => {
                let _ = tx.send(GameCommand::PlayerLoadFailed {
                    conn_id,
                    name: load_name,
                    reason: e.to_string(),
                });
            }
        }
    });
}

/// Start the login loads that a player save held back (`player_save_queue`).
fn restart_login_loads(
    world: &mut GameWorld,
    cmd_tx: &GameCmdTx,
    pending_login_conns: &mut LoginIngest,
    login_started: &mut HashMap<ConnId, Instant>,
    reloads: Vec<crate::persistence::player_save_queue::LoginReload>,
) {
    for r in reloads {
        begin_player_login_load(
            world,
            cmd_tx,
            pending_login_conns,
            login_started,
            r.conn_id,
            r.name,
            r.operating_system,
            r.otclient_v8,
            r.peer_ip,
        );
    }
}

fn pump_login_wait_queue(
    world: &mut GameWorld,
    cmd_tx: &GameCmdTx,
    pending_login_conns: &mut LoginIngest,
    login_started: &mut HashMap<ConnId, Instant>,
    output_sinks: &OutputSinkMap,
    out_registry: &Option<OutRegistry>,
) {
    while pending_login_conns.len() < MAX_CONCURRENT_LOGIN_LOADS {
        let Some(next) = pending_login_conns.pop_wait() else {
            break;
        };
        if !conn_still_current(world, output_sinks, out_registry, next.conn_id) {
            world.sessions.login_pending.remove(&next.conn_id);
            continue;
        }
        spawn_player_login_load(
            world,
            cmd_tx,
            pending_login_conns,
            login_started,
            next.conn_id,
            next.name,
            next.operating_system,
            next.otclient_v8,
            next.peer_ip,
        );
    }
}

fn conn_still_current(
    world: &GameWorld,
    output_sinks: &OutputSinkMap,
    out_registry: &Option<OutRegistry>,
    conn_id: ConnId,
) -> bool {
    if world.sessions.conn_to_creature.contains_key(&conn_id) {
        return false;
    }
    if output_sinks.contains_key(&conn_id) {
        return true;
    }
    match out_registry {
        Some(reg) => reg.lock().is_ok_and(|g| g.contains_key(&conn_id)),
        None => true,
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_player_loaded(
    world: &mut GameWorld,
    cmd_tx: &GameCmdTx,
    pending_login_conns: &mut LoginIngest,
    login_started: &mut HashMap<ConnId, Instant>,
    conn_id: ConnId,
    name: String,
    operating_system: u16,
    otclient_v8: u16,
    peer_ip: u32,
    data: OwnedPlayerLoad,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
) {
    if let Some(started) = login_started.remove(&conn_id) {
        world.obs.record_login_load(
            started.elapsed().as_micros() as u64,
            pending_login_conns.len().saturating_sub(1),
        );
    }
    pending_login_conns.remove(&conn_id);
    world.sessions.login_pending.remove(&conn_id);
    if !conn_still_current(world, output_sinks, out_registry, conn_id) {
        warn!(
            conn_id = conn_id.0,
            %name,
            "discarding PlayerLoaded — connection no longer current"
        );
        pump_login_wait_queue(
            world,
            cmd_tx,
            pending_login_conns,
            login_started,
            output_sinks,
            out_registry,
        );
        return;
    }
    let Ok(mut loaded) = data.downcast::<LoadedPlayerData>() else {
        error!(
            conn_id = conn_id.0,
            %name,
            "PlayerLoaded payload was not LoadedPlayerData"
        );
        handle_player_disconnect(
            world,
            pending_login_conns,
            conn_id,
            true, // no in-game body / login fail — StopFight=true
            output_sinks,
            out_registry,
        );
        pump_login_wait_queue(
            world,
            cmd_tx,
            pending_login_conns,
            login_started,
            output_sinks,
            out_registry,
        );
        return;
    };
    let guid = PlayerGuid::new(u32::try_from(loaded.player.id).unwrap_or(0));
    // Relog gate (audit H1): a load that raced a save of this character is stale.
    // TakeOver keeps the live body, so the loaded row is not used there.
    if !world.player_by_guid.contains_key(&guid) {
        use crate::persistence::player_save_queue::{LoginReload, LoginSaveGate};
        let reload = LoginReload {
            conn_id,
            name: name.clone(),
            operating_system,
            otclient_v8,
            peer_ip,
        };
        match world.player_saves.login_gate(guid, conn_id) {
            LoginSaveGate::Ready => world.player_saves.note_logged_in(guid),
            LoginSaveGate::WaitForSave => {
                debug!(
                    %guid,
                    conn_id = conn_id.0,
                    "login waits for an in-flight save"
                );
                world.player_saves.wait_for_save(guid, reload);
                pump_login_wait_queue(
                    world,
                    cmd_tx,
                    pending_login_conns,
                    login_started,
                    output_sinks,
                    out_registry,
                );
                return;
            }
            LoginSaveGate::Reload => {
                debug!(
                    %guid,
                    conn_id = conn_id.0,
                    "login reloads after a save committed"
                );
                restart_login_loads(
                    world,
                    cmd_tx,
                    pending_login_conns,
                    login_started,
                    vec![reload],
                );
                return;
            }
        }
    } else {
        world.player_saves.forget_load(conn_id);
    }
    if world.mail_login_should_defer(guid) || world.bank_login_should_defer(guid) {
        // The load may have read the depot before or after the write: load again on ack.
        let superseded = world.defer_login_for_mail(
            guid,
            crate::persistence::player_save_queue::LoginReload {
                conn_id,
                name,
                operating_system,
                otclient_v8,
                peer_ip,
            },
        );
        if let Some(old_conn) = superseded {
            // A second login of the same character arrived while the first was held.
            handle_player_disconnect(
                world,
                pending_login_conns,
                old_conn,
                true,
                output_sinks,
                out_registry,
            );
        }
        pump_login_wait_queue(
            world,
            cmd_tx,
            pending_login_conns,
            login_started,
            output_sinks,
            out_registry,
        );
        return;
    }
    if !world.player_by_guid.contains_key(&guid) {
        world.apply_outbox_to_loaded(guid, &mut loaded);
        world.apply_bank_credits_to_loaded(guid, &mut loaded);
    }
    finish_loaded_player(
        world,
        pending_login_conns,
        conn_id,
        name,
        operating_system,
        otclient_v8,
        peer_ip,
        loaded,
        output_sinks,
        out_registry,
    );
    pump_login_wait_queue(
        world,
        cmd_tx,
        pending_login_conns,
        login_started,
        output_sinks,
        out_registry,
    );
}

#[allow(clippy::too_many_arguments)]
fn finish_loaded_player(
    world: &mut GameWorld,
    pending_login_conns: &mut LoginIngest,
    conn_id: ConnId,
    name: String,
    operating_system: u16,
    otclient_v8: u16,
    peer_ip: u32,
    loaded: LoadedPlayerData,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
) {
    // 772 `PerformRegistration` code 13 comes from the query manager, before the
    // waiting list (`HandleLogin`).
    if let Some(refusal) = crate::one_account_772::deny_login(world, &loaded) {
        tracing::info!(
            target: "session",
            "{} refused: another character of the account is online",
            loaded.player.name
        );
        world.enqueue_outgoing(conn_id, refusal);
        handle_player_disconnect(
            world,
            pending_login_conns,
            conn_id,
            true,
            output_sinks,
            out_registry,
        );
        return;
    }
    let queued = if world.player_by_name.contains_key(&loaded.player.name) {
        None
    } else {
        crate::waiting_list::deny_login(world, &loaded)
    };
    if let Some(notice) = queued {
        if let Some(bytes) = notice {
            world.enqueue_outgoing(conn_id, bytes);
        }
        handle_player_disconnect(
            world,
            pending_login_conns,
            conn_id,
            true,
            output_sinks,
            out_registry,
        );
        return;
    }
    match login::apply_loaded_player(world, loaded, operating_system, otclient_v8, peer_ip) {
        Ok(login::ApplyPlayerOutcome::Spawned(cid)) => {
            world.register_conn_mapping(conn_id, cid);
            crate::login_out::enqueue_initial_login_packets(world, conn_id, cid);
            login::finalize_player_login(world, cid);
            // 772 `TPlayer` ctor `FinishSendData`s only (`crplayer.cc:197-209`); `SendAll` is
            // `AdvanceGame` (`main.cc:455`). Beat-pending `SendAll` runs *before* dispatch.
        }
        Ok(login::ApplyPlayerOutcome::TakenOver { cid, old_conn }) => {
            // 772: `CharacterID = 0` then connection `Logout` — close old TCP without
            // `StartLogout` on the body (`connections.cc:244-252`).
            if let Some(old) = old_conn {
                pending_login_conns.remove(&old);
                world.sessions.login_pending.remove(&old);
                // `OldConnection->Logout(0, true)` after CharacterID is cleared
                // (`connections.cc:244-248`) — TCP on the next Process, no StartLogout.
                world.schedule_tcp_close_after(old, 0);
            }
            world.register_conn_mapping(conn_id, cid);
            crate::login_out::enqueue_initial_login_packets(world, conn_id, cid);
            login::finalize_player_login(world, cid);
            // New conn waits for beat `SendAll`, same as spawn (`crplayer.cc:765-773`).
        }
        Err(e) => {
            warn!(?e, %name, conn_id = conn_id.0, "player login apply failed");
            handle_player_disconnect(
                world,
                pending_login_conns,
                conn_id,
                true, // no in-game body / login fail — StopFight=true
                output_sinks,
                out_registry,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_player_load_failed(
    world: &mut GameWorld,
    cmd_tx: &GameCmdTx,
    pending_login_conns: &mut LoginIngest,
    login_started: &mut HashMap<ConnId, Instant>,
    conn_id: tfs_rust_common::ConnId,
    name: String,
    reason: String,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
) {
    if let Some(started) = login_started.remove(&conn_id) {
        world.obs.record_login_load(
            started.elapsed().as_micros() as u64,
            pending_login_conns.len().saturating_sub(1),
        );
    }
    pending_login_conns.remove(&conn_id);
    world.sessions.login_pending.remove(&conn_id);
    world.player_saves.forget_load(conn_id);
    warn!(
        conn_id = conn_id.0,
        %name,
        %reason,
        "player login load failed"
    );
    // GL-1: async load failure must close the game TCP (TFS `disconnectClient`), not leave
    // a half-open session with no character mapping.
    handle_player_disconnect(
        world,
        pending_login_conns,
        conn_id,
        true, // no in-game body / login fail — StopFight=true
        output_sinks,
        out_registry,
    );
    pump_login_wait_queue(
        world,
        cmd_tx,
        pending_login_conns,
        login_started,
        output_sinks,
        out_registry,
    );
}

fn handle_player_disconnect(
    world: &mut GameWorld,
    pending_login_conns: &mut LoginIngest,
    conn_id: ConnId,
    stop_fight: bool,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
) {
    pending_login_conns.remove(&conn_id);
    disconnect_game_side(world, conn_id, stop_fight);
    // TFS `ProtocolGame::logout`: flush then `disconnect()` so the client leaves the game
    // cleanly. Dropping only the game-thread sink left `OutboundTx` alive in the registry —
    // the writer never exited, TCP stayed open, OTClient desynced until idle timeout.
    flush_conn_outgoing(world, conn_id, output_sinks, out_registry);
    close_output_connection(world, conn_id, output_sinks, out_registry);
    trace!(conn_id = conn_id.0, stop_fight, "player disconnected");
}

/// World side of a disconnect: forget the connection and start the body's logout
/// (772 `TConnection::Logout` -> `StartLogout`, `connections.cc:275-296`).
fn disconnect_game_side(world: &mut GameWorld, conn_id: ConnId, stop_fight: bool) {
    world.sessions.login_pending.remove(&conn_id);
    world.sessions.logout_at_round.remove(&conn_id);
    world.sessions.attack_sequence.remove(&conn_id);
    let cid = world.sessions.conn_to_creature.get(&conn_id).copied();
    // Linger window: `Die()` already ran (`sessions.dead`) but `~TCreature` has not.
    // Closing TCP must not `remove_creature` — corpse / AoL / temple save wait for
    // `ProcessCreatures` (`crmain.cc:299-300, 1113-1124`).
    let dead_body = cid.is_some_and(|id| world.creatures.get(id).is_some_and(|k| k.base().is_dead));
    world.sessions.dead.remove(&conn_id);
    world.sessions.dead_state.remove(&conn_id);
    if dead_body {
        world.unregister_conn_mapping(conn_id);
        world.forget_known_creatures_for_conn(conn_id);
    } else if let Some(cid) = cid {
        // A body that may leave at once is saved when it does, in the next
        // `ProcessCreatures` of this round (`player_try_finalize_logout`): saving it
        // here as well wrote every logout twice (audit M5). A body that must linger
        // (logout block, no-logout tile) is saved now, so a crash meanwhile loses nothing.
        if world.logout_block(cid) != crate::game_world::lifecycle::LogoutPossible::Ok {
            match world.build_player_save_data(cid) {
                Ok(data) => {
                    // Ordered and acknowledged on the I/O pool; a relog waits for it (H1).
                    world.queue_player_save(data, "disconnect");
                }
                Err(e) => {
                    tracing::warn!(
                        ?e,
                        ?cid,
                        "build_player_save_data failed — disconnect continues"
                    );
                }
            }
        }
        // Clear connection first (772 `ClearConnection` before `StartLogout`).
        world.request_clear_connection_772(cid);
        world.unregister_conn_mapping(conn_id);
        world.forget_known_creatures_for_conn(conn_id);
        // 772 `StartLogout(false, StopFight)`: the body stays on the map until the next
        // `ProcessCreatures` finds `LogoutPossible() == 0` and deletes it; `~TPlayer`
        // shows the poff then (`crmain.cc:1113-1125`, `crplayer.cc:242-245`), not here.
        world.creature_begin_logout(cid, false, stop_fight);
    } else {
        world.unregister_conn_mapping(conn_id);
        world.forget_known_creatures_for_conn(conn_id);
    }
}

/// Drive one client packet through the live packet handler, for the differential parity
/// runner (`crates/tfs-rust-parity`). Built only with the `parity-trace` feature.
#[cfg(feature = "parity-trace")]
pub fn parity_dispatch_packet(world: &mut GameWorld, conn_id: ConnId, packet: GamePacket) {
    let (tx, mut game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
    let mut pending = PendingQueue::new();
    let mut immediate_logout = None;
    handle_game_packet(
        world,
        conn_id,
        packet,
        &mut game_rx,
        &tx,
        &mut pending,
        &mut immediate_logout,
    );
    if let Some(logout) = immediate_logout {
        disconnect_game_side(world, conn_id, logout.stop_fight);
    }
}

#[allow(clippy::too_many_arguments)]
fn dispatch_command(
    world: &mut GameWorld,
    cmd: Option<GameCommand>,
    game_rx: &mut Receiver<GameCommand>,
    cmd_tx: &GameCmdTx,
    pending: &mut PendingQueue,
    pending_login_conns: &mut LoginIngest,
    login_started: &mut HashMap<ConnId, Instant>,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
) -> ControlFlow<LoopExit> {
    let Some(cmd) = cmd else {
        return ControlFlow::Break(LoopExit::ChannelClosed);
    };
    match cmd {
        GameCommand::Shutdown => ControlFlow::Break(LoopExit::Shutdown),
        GameCommand::ScheduleClose { minutes } => {
            world.schedule_close_in(minutes, chrono::Local::now().timestamp());
            ControlFlow::Continue(())
        }
        GameCommand::PlayerLogin {
            conn_id,
            name,
            operating_system,
            otclient_v8,
            peer_ip,
        } => {
            begin_player_login_load(
                world,
                cmd_tx,
                pending_login_conns,
                login_started,
                conn_id,
                name,
                operating_system,
                otclient_v8,
                peer_ip,
            );
            ControlFlow::Continue(())
        }
        GameCommand::PlayerLoaded {
            conn_id,
            name,
            operating_system,
            otclient_v8,
            peer_ip,
            data,
        } => {
            handle_player_loaded(
                world,
                cmd_tx,
                pending_login_conns,
                login_started,
                conn_id,
                name,
                operating_system,
                otclient_v8,
                peer_ip,
                data,
                output_sinks,
                out_registry,
            );
            ControlFlow::Continue(())
        }
        GameCommand::PlayerLoadFailed {
            conn_id,
            name,
            reason,
        } => {
            handle_player_load_failed(
                world,
                cmd_tx,
                pending_login_conns,
                login_started,
                conn_id,
                name,
                reason,
                output_sinks,
                out_registry,
            );
            ControlFlow::Continue(())
        }
        GameCommand::RegisterOutputSink { conn_id } => {
            register_output_sink(conn_id, output_sinks, out_registry);
            ControlFlow::Continue(())
        }
        GameCommand::UnregisterOutputSink { conn_id } => {
            unregister_output_sink(conn_id, output_sinks);
            ControlFlow::Continue(())
        }
        GameCommand::LuaCallback { event_id } => {
            // C++ reference: `LuaEnvironment::executeTimerEvent` (`luascript.cpp:18238`).
            // Dispatch the `addEvent` callback with Lua mutation scope + read context,
            // then clean up the stale abort handle in the scheduler.
            let t0 = Instant::now();
            crate::lua::scope::fire_on_timer_event(world, event_id);
            if let Some(scheduler) = &world.scheduler {
                scheduler.forget(event_id);
            }
            world
                .obs
                .record_lua_callback_us(t0.elapsed().as_micros() as u64);
            ControlFlow::Continue(())
        }
        GameCommand::LuaAsyncResult {
            conn_id,
            request_id,
            payload,
            success,
        } => {
            world
                .protocol_hooks
                .lua_async_result(conn_id, request_id, &payload, success);
            ControlFlow::Continue(())
        }
        GameCommand::PlayerDisconnect {
            conn_id,
            // The poff comes from `~TPlayer` at `ProcessCreatures` for any live body.
            display_effect: _,
            stop_fight,
        } => {
            handle_player_disconnect(
                world,
                pending_login_conns,
                conn_id,
                stop_fight,
                output_sinks,
                out_registry,
            );
            pump_login_wait_queue(
                world,
                cmd_tx,
                pending_login_conns,
                login_started,
                output_sinks,
                out_registry,
            );
            ControlFlow::Continue(())
        }
        GameCommand::Game { conn_id, packet } => {
            // The game thread took this packet: its reader may queue another (audit H4).
            cmd_tx.release_game_slot(conn_id);
            let class = cmd_obs_class(&packet);
            let t0 = Instant::now();
            crate::analytics::security::note_packet(world, conn_id, class, t0);
            let mut immediate_logout = None;
            handle_game_packet(
                world,
                conn_id,
                packet,
                game_rx,
                cmd_tx,
                pending,
                &mut immediate_logout,
            );
            if let Some(logout) = immediate_logout {
                handle_player_disconnect(
                    world,
                    pending_login_conns,
                    conn_id,
                    logout.stop_fight,
                    output_sinks,
                    out_registry,
                );
            }
            world
                .obs
                .record_cmd_class_us(class, t0.elapsed().as_micros() as u64);
            ControlFlow::Continue(())
        }
        GameCommand::HouseNamesResolved {
            house_id,
            list_id,
            text,
            resolved,
        } => {
            world.apply_house_names_resolved(house_id, list_id, text, resolved);
            ControlFlow::Continue(())
        }
        GameCommand::VipLookupFinished {
            requester_guid,
            target_guid,
            target_name,
        } => {
            world.apply_vip_lookup_finished(requester_guid, target_guid, target_name);
            ControlFlow::Continue(())
        }
        GameCommand::ChannelNameLookupFinished {
            requester_guid,
            request,
            typed_name,
            found,
        } => {
            world.apply_channel_name_lookup(requester_guid, request, typed_name, found);
            ControlFlow::Continue(())
        }
        GameCommand::MailLookupFinished {
            item_id,
            town_id,
            guid,
        } => {
            world.apply_mail_lookup_finished(item_id, town_id, guid);
            ControlFlow::Continue(())
        }
        GameCommand::MailDeliveryFinished { guid, write, ok } => {
            world.apply_mail_delivery_finished(guid, write, ok);
            if let Some(reload) = world.take_deferred_login_if_mail_ready(guid) {
                restart_login_loads(
                    world,
                    cmd_tx,
                    pending_login_conns,
                    login_started,
                    vec![reload],
                );
            }
            ControlFlow::Continue(())
        }
        GameCommand::BankTargetLookupFinished { request, found } => {
            world.apply_bank_target_lookup_finished(request, found);
            ControlFlow::Continue(())
        }
        GameCommand::Store { guid, reply } => {
            world.apply_store_reply(guid, reply);
            ControlFlow::Continue(())
        }
        GameCommand::BankCreditFinished { guid, ok } => {
            world.apply_bank_credit_finished(guid, ok);
            if let Some(reload) = world.take_deferred_login_if_mail_ready(guid) {
                restart_login_loads(
                    world,
                    cmd_tx,
                    pending_login_conns,
                    login_started,
                    vec![reload],
                );
            }
            ControlFlow::Continue(())
        }
        GameCommand::PlayerSaveFinished { job, ok } => {
            let outcome = world.apply_player_save_finished(job, ok);
            world.resume_mail_appends();
            world.resume_bank_credits();
            restart_login_loads(
                world,
                cmd_tx,
                pending_login_conns,
                login_started,
                outcome.reload,
            );
            ControlFlow::Continue(())
        }
        GameCommand::HousePolicyScanFinished { evict } => {
            world.apply_house_policy_scan(evict);
            ControlFlow::Continue(())
        }
    }
}

async fn recv_next_command(
    game_rx: &mut Receiver<GameCommand>,
    ctrl_rx: &mut UnboundedReceiver<GameCommand>,
    pending: &mut PendingQueue,
) -> Option<GameCommand> {
    if let Some((_at, c)) = pending.pop_front() {
        return Some(c);
    }
    tokio::select! {
        biased;
        c = ctrl_rx.recv() => c,
        c = game_rx.recv() => c,
    }
}

/// Everything already waiting when the game thread wakes: `first` plus what the lanes
/// hold, at most [`MAX_GAME_COMMANDS_PER_TURN`], one game packet per connection (the rest
/// go to `deferred`). 772 `ReceiveData` (`receiving.cc:1796-1812`).
fn collect_receive_batch(
    first: Option<GameCommand>,
    game_rx: &mut Receiver<GameCommand>,
    ctrl_rx: &mut UnboundedReceiver<GameCommand>,
    pending: &mut PendingQueue,
    served: &mut HashSet<ConnId>,
    deferred: &mut VecDeque<GameCommand>,
) -> VecDeque<GameCommand> {
    let mut batch = VecDeque::new();
    let Some(first) = first else {
        return batch;
    };
    if let Some(c) = game_packet_conn(&first) {
        served.insert(c);
    }
    batch.push_back(first);
    while batch.len() < MAX_GAME_COMMANDS_PER_TURN {
        let Some(cmd) = try_recv_next_command(game_rx, ctrl_rx, pending) else {
            break;
        };
        let Some(cmd) = defer_extra_same_conn_game(cmd, served, deferred) else {
            continue;
        };
        if let Some(c) = game_packet_conn(&cmd) {
            served.insert(c);
        }
        batch.push_back(cmd);
    }
    batch
}

/// Prefer control-lane, then pending, then one game-lane try_recv.
fn try_recv_next_command(
    game_rx: &mut Receiver<GameCommand>,
    ctrl_rx: &mut UnboundedReceiver<GameCommand>,
    pending: &mut PendingQueue,
) -> Option<GameCommand> {
    if let Some((_at, c)) = pending.pop_front() {
        return Some(c);
    }
    if let Ok(c) = ctrl_rx.try_recv() {
        return Some(c);
    }
    game_rx.try_recv().ok()
}

/// A lone `SendClearTarget`: `0xA3`, with the 8.60 `u32` attack sequence or without.
/// No other server packet starts with `0xA3`.
fn is_clear_target(p: &[u8]) -> bool {
    p.first() == Some(&0xA3) && (p.len() == 1 || p.len() == 5)
}

/// Pull lone `0xA3` (`SendClearTarget`) out of `sessions.outgoing` so a raced-beat
/// `SendAll` after `ReceiveData` does not drop the client's red square in the same
/// millisecond as an NPC-attack click (lessons 344/346). Walk snapback `0xB5` stays.
fn hold_lone_clear_target_packets(world: &mut GameWorld) -> HashMap<ConnId, Vec<OutgoingPacket>> {
    let mut held = HashMap::new();
    for (conn, pkts) in &mut world.sessions.outgoing {
        let mut rest = Vec::new();
        let mut clear = Vec::new();
        for p in pkts.drain(..) {
            if is_clear_target(p.as_ref()) {
                clear.push(p);
            } else {
                rest.push(p);
            }
        }
        *pkts = rest;
        if !clear.is_empty() {
            held.insert(*conn, clear);
        }
    }
    held
}

fn restore_held_clear_target_packets(
    world: &mut GameWorld,
    held: HashMap<ConnId, Vec<OutgoingPacket>>,
) {
    for (conn, pkts) in held {
        world
            .sessions
            .outgoing
            .entry(conn)
            .or_default()
            .extend(pkts);
    }
}

/// 772 `LaunchGame` (`main.cc:488-497`): `ReceiveData` then `AdvanceGame` when both a
/// command and a beat are pending. The command arm wins Tokio `select!` (biased), so the
/// due ticks must run *after* dispatch — otherwise a mid-auto-walk arrow is processed
/// after the next `TDGo` already moved the player (skip `0x6D` + later `0xB5`).
///
/// Lone `0xA3` from this ReceiveData is held across that SendAll so an attack-deny click
/// that races a due tick still shows the red square for ~Beat ms.
#[allow(clippy::too_many_arguments)]
fn advance_due_beats_after_receive_data(
    ready: u64,
    world: &mut GameWorld,
    next_beat_deadline: &mut Instant,
    beat_ms: u64,
    pending_login_conns: &mut LoginIngest,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
    pending_output_shed: &mut Vec<ConnId>,
) {
    if ready == 0 {
        return;
    }
    let held = hold_lone_clear_target_packets(world);
    obs_advance_beats(
        world,
        next_beat_deadline,
        beat_ms,
        ready,
        pending_login_conns,
        output_sinks,
        out_registry,
        pending_output_shed,
    );
    restore_held_clear_target_packets(world, held);
}

/// Count how many beat ticks are already ready without awaiting (may be zero).
fn drain_ready_beats(interval: &mut tokio::time::Interval) -> u64 {
    use std::future::Future;
    use std::task::Poll;

    let mut beats = 0u64;
    loop {
        let next = interval.tick();
        tokio::pin!(next);
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        if matches!(next.as_mut().poll(&mut cx), Poll::Ready(_)) {
            beats += 1;
        } else {
            break;
        }
    }
    beats
}

/// TFS 1098 reactive loop — Dispatcher + Scheduler walk timers.
///
/// Count additional burst ticks already pending on `interval` after one `tick().await` fired.
fn drain_burst_beats(interval: &mut tokio::time::Interval) -> u64 {
    use std::future::Future;
    use std::task::Poll;

    let mut beats = 1u64;
    loop {
        let next = interval.tick();
        tokio::pin!(next);
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        if matches!(next.as_mut().poll(&mut cx), Poll::Ready(_)) {
            beats += 1;
        } else {
            break;
        }
    }
    beats
}

fn obs_note_ingress(
    world: &mut GameWorld,
    game_rx: &Receiver<GameCommand>,
    pending: &PendingQueue,
) {
    let depth = game_rx.len().saturating_add(pending.len());
    world.obs.note_command_depth(depth);
    if let Some((at, _)) = pending.front() {
        world
            .obs
            .record_command_age_ms(at.elapsed().as_millis() as u64);
    }
}

#[allow(clippy::too_many_arguments)]
fn obs_advance_beats(
    world: &mut GameWorld,
    next_beat_deadline: &mut Instant,
    beat_ms: u64,
    coalesced: u64,
    pending_login_conns: &mut LoginIngest,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
    pending_output_shed: &mut Vec<ConnId>,
) {
    let now = Instant::now();
    let lateness_ms = now
        .saturating_duration_since(*next_beat_deadline)
        .as_millis() as u64;
    let wall_start = Instant::now();
    world.advance_beat(beat_ms.saturating_mul(coalesced.max(1)));
    let wall_ms = wall_start.elapsed().as_millis() as u64;
    world
        .obs
        .record_beat(coalesced.max(1), lateness_ms, wall_ms);
    *next_beat_deadline = next_beat_deadline
        .checked_add(Duration::from_millis(
            beat_ms.saturating_mul(coalesced.max(1)),
        ))
        .unwrap_or(now);
    // If we fell far behind, clamp so the next lateness sample is relative to "now + beat".
    if *next_beat_deadline < now {
        *next_beat_deadline = now + Duration::from_millis(beat_ms);
    }
    while let Some((conn_id, stop_fight)) = world.sessions.idle_kicks.pop() {
        handle_player_disconnect(
            world,
            pending_login_conns,
            conn_id,
            stop_fight,
            output_sinks,
            out_registry,
        );
    }
    flush_pending_outgoing(world, output_sinks, out_registry, pending_output_shed);
    drain_output_shed(
        world,
        pending_login_conns,
        output_sinks,
        out_registry,
        pending_output_shed,
    );
}

/// `AdvanceGame` + `SendAll` when a beat is already due (`main.cc:493-497`).
///
/// Tests / login-burst probes call this directly. The live command arm uses
/// [`advance_due_beats_after_receive_data`]: drain ticks, `ReceiveData`, then
/// this simulation+flush with lone `0xA3` held (walk cancel must precede the
/// due `MoveCreatures`; red-square `0xA3` still waits for the next beat).
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn send_all_if_beat_pending(
    world: &mut GameWorld,
    beat_timer: &mut tokio::time::Interval,
    next_beat_deadline: &mut Instant,
    beat_ms: u64,
    pending_login_conns: &mut LoginIngest,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
    pending_output_shed: &mut Vec<ConnId>,
) {
    let ready = drain_ready_beats(beat_timer);
    if ready > 0 {
        obs_advance_beats(
            world,
            next_beat_deadline,
            beat_ms,
            ready,
            pending_login_conns,
            output_sinks,
            out_registry,
            pending_output_shed,
        );
    }
}

/// Build the beat timer so the first tick waits one full beat (772 `LaunchGame` waits for
/// the first alarm — `main.cc:484–497`). Tokio's `interval` fires immediately; `interval_at`
/// matches the reference.
fn new_beat_timer(beat_ms: u64) -> (tokio::time::Interval, Instant) {
    let period = Duration::from_millis(beat_ms.max(1));
    let first_deadline = Instant::now() + period;
    let mut beat_timer = interval_at(tokio::time::Instant::from_std(first_deadline), period);
    beat_timer.set_missed_tick_behavior(MissedTickBehavior::Burst);
    (beat_timer, first_deadline)
}

/// Unified beat-driven game loop — `LaunchGame` + `AdvanceGame` + `SendAll`.
///
/// Both eras run on this single engine. Beat size, think cadence, condition/skill tick
/// interval, and flush policy are read from `MechanicsProfile` — no era fork here.
// C++ ref: `tibia-game-master/src/main.cc` `LaunchGame` (477-492) + `AdvanceGame` (312-449);
// 1098 observable behavior per `src/game.cpp` `Game::gameLoop` / `checkCreatures`.
pub async fn run_game_loop(
    mut world: GameWorld,
    mut game_rx: Receiver<GameCommand>,
    mut ctrl_rx: UnboundedReceiver<GameCommand>,
    cmd_tx: GameCmdTx,
    out_registry: Option<OutRegistry>,
) -> anyhow::Result<()> {
    let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
    let (mut beat_timer, mut next_beat_deadline) = new_beat_timer(beat_ms);
    let mut pending: PendingQueue = VecDeque::new();
    let mut pending_login_conns = LoginIngest::new();
    let mut login_started: HashMap<ConnId, Instant> = HashMap::new();
    let mut output_sinks: OutputSinkMap = HashMap::new();
    let mut pending_output_shed: Vec<ConnId> = Vec::new();

    loop {
        tokio::select! {
            biased;

            cmd = recv_next_command(&mut game_rx, &mut ctrl_rx, &mut pending) => {
                // 772 `LaunchGame`: ReceiveData first, then AdvanceGame if a beat is
                // pending (`main.cc:488-497`). Drain the Tokio Interval *now* so `select!`
                // does not double-count, but do not simulate until after dispatch —
                // a due `MoveCreatures` before `CGoDirection` consumes the next auto-walk
                // tile (skip). Lone `0xA3` is held across that later SendAll.
                let ready_beats = drain_ready_beats(&mut beat_timer);
                // Save warnings poll only on the minute arm (`main.cc:379`). `/save`
                // still sets `FlushStay` directly and is applied here.
                if handle_pending_save_tick(&mut world).await? {
                    break;
                }
                obs_note_ingress(&mut world, &game_rx, &pending);
                // 772 `ReceiveData` (`receiving.cc:1796-1812`): what is already waiting is
                // one pass, one packet per connection, in connection-slot order.
                let mut served_game_conns = HashSet::new();
                let mut deferred = VecDeque::new();
                let mut batch = collect_receive_batch(
                    cmd,
                    &mut game_rx,
                    &mut ctrl_rx,
                    &mut pending,
                    &mut served_game_conns,
                    &mut deferred,
                );
                crate::receive_order::order_receive_batch(batch.make_contiguous(), |c| {
                    cmd_tx.conn_slot(c)
                });
                // Held-back packets go back now, so the walk coalescing can still see a
                // walk queued right behind a turn or stop from the same connection.
                while let Some(c) = deferred.pop_back() {
                    pending.push_front((Instant::now(), c));
                }
                let cmd = batch.pop_front();
                let dispatch_start = Instant::now();
                world.player_saves.begin_step();
                let step = crate::persistence::panic_save::guard(|| {
                    dispatch_command(
                        &mut world,
                        cmd,
                        &mut game_rx,
                        &cmd_tx,
                        &mut pending,
                        &mut pending_login_conns,
                        &mut login_started,
                        &mut output_sinks,
                        &out_registry,
                    )
                });
                if step.is_ok() {
                    world.end_save_step();
                }
                let step = match step {
                    Ok(flow) => flow,
                    Err(p) => crate::persistence::panic_save::save_after_panic(&mut world, p).await,
                };
                match step {
                    ControlFlow::Break(LoopExit::Shutdown) => {
                        crate::lua::scope::fire_on_shutdown(&mut world);
                        crate::shutdown::run_interrupt(&mut world).await;
                        world.save_live_map();
                        if let Err(e) = world.persist_houses().await {
                            tracing::warn!(error = %e, "house save on SIGINT failed");
                        }
                        flush_online_players_to_db(&mut world).await?;
                        drain_dead_conns_on_shutdown(
                            &mut world,
                            &mut pending_login_conns,
                            &mut output_sinks,
                            &out_registry,
                        );
                        break;
                    }
                    ControlFlow::Break(LoopExit::ChannelClosed) => break,
                    ControlFlow::Continue(()) => {
                        // One Game packet per connection per wakeup (`receiving.cc` WaitingForACK);
                        // 64 is a global safety valve, not the fair-share unit. The ordered
                        // batch runs first; anything that arrived since follows.
                        let mut processed = 1usize;
                        while processed < MAX_GAME_COMMANDS_PER_TURN {
                            let more = if let Some(b) = batch.pop_front() {
                                b
                            } else {
                                let Some(more) =
                                    try_recv_next_command(&mut game_rx, &mut ctrl_rx, &mut pending)
                                else {
                                    break;
                                };
                                let Some(more) = defer_extra_same_conn_game(
                                    more,
                                    &served_game_conns,
                                    &mut deferred,
                                ) else {
                                    continue;
                                };
                                if let Some(c) = game_packet_conn(&more) {
                                    served_game_conns.insert(c);
                                }
                                more
                            };
                            world.player_saves.begin_step();
                            let step = crate::persistence::panic_save::guard(|| {
                                dispatch_command(
                                    &mut world,
                                    Some(more),
                                    &mut game_rx,
                                    &cmd_tx,
                                    &mut pending,
                                    &mut pending_login_conns,
                                    &mut login_started,
                                    &mut output_sinks,
                                    &out_registry,
                                )
                            });
                            if step.is_ok() {
                                world.end_save_step();
                            }
                            let step = match step {
                                Ok(flow) => flow,
                                Err(p) => {
                                    crate::persistence::panic_save::save_after_panic(&mut world, p).await
                                }
                            };
                            match step {
                                ControlFlow::Break(LoopExit::Shutdown) => {
                                    crate::lua::scope::fire_on_shutdown(&mut world);
                                    crate::shutdown::run_interrupt(&mut world).await;
                                    world.save_live_map();
                                    if let Err(e) = world.persist_houses().await {
                                        tracing::warn!(error = %e, "house save on SIGINT failed");
                                    }
                                    flush_online_players_to_db(&mut world).await?;
                                    drain_dead_conns_on_shutdown(
                                        &mut world,
                                        &mut pending_login_conns,
                                        &mut output_sinks,
                                        &out_registry,
                                    );
                                    return Ok(());
                                }
                                ControlFlow::Break(LoopExit::ChannelClosed) => return Ok(()),
                                ControlFlow::Continue(()) => {
                                    processed += 1;
                                }
                            }
                        }
                        while let Some(c) = deferred.pop_back() {
                            pending.push_front((Instant::now(), c));
                        }
                        world.obs.record_command_dispatch_us(
                            dispatch_start.elapsed().as_micros() as u64,
                        );
                        world.obs_record_commands(processed);
                        world.obs_maybe_emit();
                        world.player_saves.begin_step();
                        let step = crate::persistence::panic_save::guard(|| {
                            advance_due_beats_after_receive_data(
                                ready_beats,
                                &mut world,
                                &mut next_beat_deadline,
                                beat_ms,
                                &mut pending_login_conns,
                                &mut output_sinks,
                                &out_registry,
                                &mut pending_output_shed,
                            );
                        });
                        if step.is_ok() {
                            world.end_save_step();
                        }
                        if let Err(p) = step {
                            crate::persistence::panic_save::save_after_panic(&mut world, p).await;
                        }
                    }
                }
            }
            _ = beat_timer.tick() => {
                let mut beats = drain_burst_beats(&mut beat_timer);
                if beats == 0 {
                    beats = 1;
                }
                world.player_saves.begin_step();
                let step = crate::persistence::panic_save::guard(|| {
                    obs_advance_beats(
                        &mut world,
                        &mut next_beat_deadline,
                        beat_ms,
                        beats,
                        &mut pending_login_conns,
                        &mut output_sinks,
                        &out_registry,
                        &mut pending_output_shed,
                    );
                });
                if step.is_ok() {
                    world.end_save_step();
                }
                if let Err(p) = step {
                    crate::persistence::panic_save::save_after_panic(&mut world, p).await;
                }
                if handle_pending_save_tick(&mut world).await? {
                    break;
                }
                world.obs_maybe_emit();
            }
        }
    }
    Ok(())
}

/// Wait for SIGINT (immediate `Shutdown`) or SIGTERM (6-minute close). On Windows: Ctrl+C, the
/// close button of the console window or the end of Windows, all an immediate `Shutdown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShutdownSignal {
    Interrupt,
    Terminate,
}

pub async fn wait_for_shutdown_signal() -> anyhow::Result<ShutdownSignal> {
    #[cfg(unix)]
    {
        let mut sigterm =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            r = signal::ctrl_c() => {
                r?;
                Ok(ShutdownSignal::Interrupt)
            }
            _ = sigterm.recv() => Ok(ShutdownSignal::Terminate),
        }
    }
    #[cfg(windows)]
    {
        // Windows ends the process about 5 seconds after it asked, whether the save is done or not.
        let mut close = signal::windows::ctrl_close()?;
        let mut system_shutdown = signal::windows::ctrl_shutdown()?;
        tokio::select! {
            r = signal::ctrl_c() => r?,
            _ = close.recv() => {}
            _ = system_shutdown.recv() => {}
        }
        Ok(ShutdownSignal::Interrupt)
    }
    #[cfg(not(any(unix, windows)))]
    {
        signal::ctrl_c().await?;
        Ok(ShutdownSignal::Interrupt)
    }
}

/// House items / info are saved from the game thread (`persist_houses`)
/// before the loop exits. This hook is reserved for pool teardown.
pub async fn graceful_shutdown(_db: &tfs_rust_db::DbPool) -> anyhow::Result<()> {
    let _ = _db;
    Ok(())
}

#[cfg(test)]
mod cmd_obs_class_tests {
    use tfs_rust_common::Position;
    use tfs_rust_common::enums::Direction;
    use tfs_rust_common::game_packet::{GamePacket, SayPayload, UseItemExPayload, UseItemPayload};

    use crate::obs::CmdObsClass;

    use super::cmd_obs_class;

    fn pos() -> Position {
        Position::new(100, 100, 7)
    }

    #[test]
    fn classifies_walk_use_talk_other() {
        let cases: &[(GamePacket, CmdObsClass)] = &[
            (GamePacket::Move(Direction::North), CmdObsClass::Walk),
            (
                GamePacket::AutoWalk {
                    path: vec![Direction::East],
                },
                CmdObsClass::Walk,
            ),
            (GamePacket::StopAutoWalk, CmdObsClass::Walk),
            (GamePacket::Turn(Direction::South), CmdObsClass::Walk),
            (
                GamePacket::UseItem(UseItemPayload {
                    pos: pos(),
                    sprite_id: 1,
                    stack_pos: 0,
                    index: 0,
                }),
                CmdObsClass::Use,
            ),
            (
                GamePacket::UseItemEx(UseItemExPayload {
                    from_pos: pos(),
                    from_sprite_id: 1,
                    from_stack_pos: 0,
                    to_pos: pos(),
                    to_sprite_id: 1,
                    to_stack_pos: 0,
                }),
                CmdObsClass::Use,
            ),
            (
                GamePacket::UseWithCreature {
                    from_pos: pos(),
                    sprite_id: 1,
                    from_stack_pos: 0,
                    creature_id: 1,
                },
                CmdObsClass::Use,
            ),
            (
                GamePacket::Say(SayPayload {
                    speak_class: 1,
                    channel_id: 0,
                    receiver: String::new(),
                    text: "hi".into(),
                }),
                CmdObsClass::Talk,
            ),
            (GamePacket::Ping, CmdObsClass::Other),
            (
                GamePacket::LookAt {
                    pos: pos(),
                    stack_pos: 0,
                },
                CmdObsClass::Other,
            ),
        ];
        for (packet, expected) in cases {
            assert_eq!(cmd_obs_class(packet), *expected, "{packet:?}");
        }
    }
}

/// F8 S6 — handler routing tests.
///
/// Verifies `handle_game_packet` routes `UseItem`/`UseItemEx`/`Throw`/`RotateItem` through
/// the ToDo builders (`enqueue_player_use`/`enqueue_player_move`/`enqueue_player_turn`) +
/// `todo_start_from_action` on the unified beat engine, instead of the reactive executors.
/// C++ ref: `receiving.cc:384/430/233/549` (`CUseObject`/`CUseTwoObjects`/`CMoveObject`/
/// `CTurnObject`) → `ToDo*` builder + `ToDoStart` (`cract.cc:955-1024`).
#[cfg(test)]
#[path = "game_loop_f8_s6_handler_routing_tests.rs"]
mod f8_s6_handler_routing_tests;

#[cfg(test)]
#[path = "game_loop_disconnect_tests.rs"]
mod game_loop_disconnect_tests;
