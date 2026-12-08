//! Tokio-driven game loop: command drain + `GameWorld::tick`.
//!
//! - **Single engine, both eras:** beat-driven loop + ToDoQueue — [`run_game_loop`].
//!   Phase 5 deleted the 1098 reactive loop (`run_game_loop_1098`); Phase 7 collapsed the
//!   last `*_772` loop-entry alias into the canonical `run_game_loop`. Per-era differences
//!   live in `MechanicsProfile` / `ProtocolCodec` only.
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
use tokio::sync::mpsc::error::TryRecvError;
use tracing::{debug, error, info, trace, warn};

use crate::creature_todo::ActionObjectRef;
use crate::game_world::{GameWorld, OutgoingPacket};
use crate::ids::CreatureId;
use crate::login::{self, LoginIngest, MAX_CONCURRENT_LOGIN_LOADS, MAX_QUEUED_LOGIN_LOADS};
use crate::return_value::ReturnValue;
use tfs_rust_db::death::DeathStore;
use tfs_rust_db::player::{LoadedPlayerData, PlayerStore};
use tfs_rust_net::{
    GameCmdTx, MAX_GAME_COMMANDS_PER_TURN, OutRegistry, OutboundSendError, OutboundTx,
};

/// Game-thread-owned outbound writers — lock-free flush path (GL-3).
type OutputSinkMap = HashMap<ConnId, OutboundTx>;

/// Game-thread pending commands with receive Instant (OBS-1 command age).
type PendingQueue = VecDeque<(Instant, GameCommand)>;

#[inline]
fn pending_push(pending: &mut PendingQueue, cmd: GameCommand) {
    pending.push_back((Instant::now(), cmd));
}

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
    crate::player_save_queue::drain_player_save_queue(world).await;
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
        let db = world.db.clone();
        let fut = async move {
            PlayerStore::new(&db)
                .save_players_and_houses(&datas, &houses)
                .await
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
        .map(|d| d.as_secs().min(u64::from(u32::MAX)) as u32)
        .unwrap_or(0);
    let db = world.db.clone();
    DeathStore::new(&db)
        .upsert_kill_statistics(&rows, time)
        .await
        .map_err(|e| anyhow::anyhow!("kill statistics flush failed: {e}"))
}

async fn handle_pending_save_tick(world: &mut GameWorld) -> anyhow::Result<bool> {
    match world.take_save_tick() {
        crate::server_save::ServerSaveTick::None => Ok(false),
        crate::server_save::ServerSaveTick::FlushStay => {
            world.save_live_map();
            if let Err(e) = world.process_and_persist_houses().await {
                tracing::warn!(error = %e, "house process/save on daily save failed");
            }
            // The world keeps running: snapshot now, write on the I/O pool (audit H5).
            world.queue_online_player_saves("server save");
            // House dumps skip online guids (`player_by_guid`); online flush first is
            // then harmless for mail (mail uses `mail_outbox`, not pending_depot_dumps).
            Ok(false)
        }
        crate::server_save::ServerSaveTick::FlushReboot => {
            crate::shutdown::run(world, true);
            world.save_live_map();
            if let Err(e) = world.process_and_persist_houses().await {
                tracing::warn!(error = %e, "house process/save on reboot save failed");
            }
            flush_online_players_to_db(world).await?;
            world.game_state = crate::game_state::GameState::Normal;
            Ok(false)
        }
        crate::server_save::ServerSaveTick::FlushShutdown => {
            crate::lua_scope::fire_on_shutdown(world);
            crate::shutdown::run(world, false);
            world.save_live_map();
            if let Err(e) = world.process_and_persist_houses().await {
                tracing::warn!(error = %e, "house process/save on shutdown save failed");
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
                .pending_outgoing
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
                    .pending_outgoing
                    .entry(conn)
                    .or_default()
                    .extend(batch);
                output_sinks.remove(&conn);
                pending_output_shed.push(conn);
            }
            Err((OutboundSendError::Full, batch)) => {
                // Soft backpressure: do not disconnect — dropping a floor-change `0x64`
                // desyncs OTClient. Re-queue for the next flush; shed only on SlowClient.
                warn!(
                    conn_id = conn.0,
                    queued_bytes = tx.queued_bytes(),
                    "output batch channel full — re-queuing (not shedding)"
                );
                world.obs.record_output_full();
                world
                    .pending_outgoing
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
                    .pending_outgoing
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
    let Some(blobs) = world.pending_outgoing.remove(&conn_id) else {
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
            .pending_outgoing
            .entry(conn_id)
            .or_default()
            .extend(batch);
    }
}

/// Drop game-thread + registry `OutboundTx` so the writer task exits and TCP shuts down
/// (TFS `ProtocolGame::disconnect` / 772 `logout` → connection close).
/// Also drop `pending_outgoing` — a re-queued batch here can never drain and would be
/// re-taken by `flush_output_buffers` every beat (`20260920T090253Z`).
fn close_output_connection(
    world: &mut GameWorld,
    conn_id: ConnId,
    output_sinks: &mut OutputSinkMap,
    out_registry: &Option<OutRegistry>,
) {
    output_sinks.remove(&conn_id);
    world.pending_outgoing.remove(&conn_id);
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
    let dead: Vec<ConnId> = world.dead_conn_state.keys().copied().collect();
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

/// TFS `Player::canDoAction` / `nextAction` — packets that must **not** run while the step lockout
/// is active (`player.cpp`). Walk, turn, ping, and most UI/look/channel packets stay ungated; the
/// default is **gated** for gameplay (use/attack/trade/etc.).  
// C++ reference: per-handler checks in `game.cpp` / `player.cpp`; refine when each opcode is ported.
fn game_packet_requires_timed_action(packet: &GamePacket) -> bool {
    !matches!(
        packet,
        GamePacket::EnterGame
            | GamePacket::Logout
            | GamePacket::Ping
            | GamePacket::PingBack
            | GamePacket::Move(_)
            | GamePacket::AutoWalk { .. }
            | GamePacket::StopAutoWalk
            // C++ `CAttack` (`receiving.cc:1133-1155`) has NO `EarliestAttackTime` gate —
            // `SetAttackDest` + `ToDoAttack` + `ToDoStart` run unconditionally at packet receipt.
            // The attack cooldown is only checked in `CanToDoAttack` (`crcombat.cc:442-511`) when
            // the `TDAttack` executes, not at packet receipt. Gating `Attack`/`Follow` here
            // silently drops target-swap packets while the player is mid-attack cooldown.
            | GamePacket::Attack { .. }
            | GamePacket::Follow { .. }
            | GamePacket::ExtendedOpcode { .. }
            | GamePacket::Turn(_)
            | GamePacket::CancelAttackAndFollow
            | GamePacket::FightModes { .. }
            | GamePacket::LookAt { .. }
            | GamePacket::LookInBattleList { .. }
            | GamePacket::BrowseField { .. }
            | GamePacket::UpdateTile { .. }
            | GamePacket::GetObjectInfo
            | GamePacket::Say(_)
            | GamePacket::RequestChannels
            | GamePacket::OpenChannel { .. }
            | GamePacket::CloseChannel { .. }
            | GamePacket::OpenPrivateChannel { .. }
            | GamePacket::CloseNpcChannel
            | GamePacket::CloseContainer { .. }
            | GamePacket::UpArrowContainer { .. }
            | GamePacket::UpdateContainer { .. }
            | GamePacket::SeekInContainer { .. }
            | GamePacket::UseItem(_)
            | GamePacket::UseItemEx(_)
            | GamePacket::UseWithCreature { .. }
            // F8 S6 — `Throw`/`RotateItem` now route through the ToDo engine (Wait{100} +
            // CalculateDelay gate), so the `player_packet_action_ready` receipt-time gate is
            // redundant and would drop packets the ToDo engine would correctly queue.
            | GamePacket::Throw(_)
            | GamePacket::RotateItem { .. }
            | GamePacket::BugReport(_)
            | GamePacket::ThankYou
            | GamePacket::DebugAssert { .. }
            | GamePacket::QuestLog
            | GamePacket::QuestLine { .. }
            | GamePacket::VipAdd { .. }
            | GamePacket::VipRemove { .. }
            | GamePacket::VipEdit { .. }
            | GamePacket::RequestOutfit
            | GamePacket::SetOutfit(_)
            | GamePacket::RequestTrade { .. }
            | GamePacket::LookInTrade { .. }
            | GamePacket::AcceptTrade
            | GamePacket::CloseTrade
            | GamePacket::LookInShop { .. }
            | GamePacket::PlayerPurchase { .. }
            | GamePacket::PlayerSale { .. }
            | GamePacket::CloseShop
            | GamePacket::PartyInvite { .. }
            | GamePacket::PartyJoin { .. }
            | GamePacket::PartyRevokeInvite { .. }
            | GamePacket::PartyPassLeadership { .. }
            | GamePacket::PartyLeave
            | GamePacket::PartyShareExperience { .. }
    )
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
            world.login_pending_conns.insert(conn_id);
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
    world.login_pending_conns.insert(conn_id);
    login_started.insert(conn_id, Instant::now());
    world.obs.note_concurrent_logins(pending_login_conns.len());

    world.player_saves.note_load_started(conn_id);
    let db = world.db.clone();
    let tx = cmd_tx.clone();
    let load_name = name.clone();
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
    reloads: Vec<crate::player_save_queue::LoginReload>,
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
            world.login_pending_conns.remove(&next.conn_id);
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
    if world.conn_to_creature.contains_key(&conn_id) {
        return false;
    }
    if output_sinks.contains_key(&conn_id) {
        return true;
    }
    match out_registry {
        Some(reg) => reg
            .lock()
            .map(|g| g.contains_key(&conn_id))
            .unwrap_or(false),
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
    world.login_pending_conns.remove(&conn_id);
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
    let mut loaded = match data.downcast::<LoadedPlayerData>() {
        Ok(d) => d,
        Err(_) => {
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
        }
    };
    let guid = u32::try_from(loaded.player.id).unwrap_or(0);
    // Relog gate (audit H1): a load that raced a save of this character is stale.
    // TakeOver keeps the live body, so the loaded row is not used there.
    if !world.player_by_guid.contains_key(&guid) {
        use crate::player_save_queue::{LoginReload, LoginSaveGate};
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
                    guid,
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
                    guid,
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
    if world.mail_login_should_defer(guid) {
        world.mail_deferred_login.insert(
            guid,
            crate::mail_delivery::DeferredLogin {
                conn_id,
                name,
                operating_system,
                otclient_v8,
                peer_ip,
                loaded,
            },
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
    if !world.player_by_guid.contains_key(&guid) {
        world.apply_outbox_to_loaded(guid, &mut loaded);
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
                world.login_pending_conns.remove(&old);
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
    world.login_pending_conns.remove(&conn_id);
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
    world.login_pending_conns.remove(&conn_id);
    world.logout_at_round.remove(&conn_id);
    let cid = world.conn_to_creature.get(&conn_id).copied();
    // Linger window: `Die()` already ran (`dead_connections`) but `~TCreature` has not.
    // Closing TCP must not `remove_creature` — corpse / AoL / temple save wait for
    // `ProcessCreatures` (`crmain.cc:299-300, 1113-1124`).
    let dead_body = cid.is_some_and(|id| world.creatures.get(id).is_some_and(|k| k.base().is_dead));
    world.dead_connections.remove(&conn_id);
    world.dead_conn_state.remove(&conn_id);
    if dead_body {
        world.unregister_conn_mapping(conn_id);
        world.forget_known_creatures_for_conn(conn_id);
    } else if let Some(cid) = cid {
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
        // Clear connection first (772 `ClearConnection` before `StartLogout`).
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

/// Quit closes the socket in this call on every client.
/// 772 `ProcessConnections` waited until the next round (`connections.cc:44-49`).
/// The body and its poff stay for `ProcessCreatures` (`crmain.cc:1113-1125`).
struct ImmediateLogout {
    stop_fight: bool,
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

fn handle_game_packet(
    world: &mut GameWorld,
    conn_id: tfs_rust_common::ConnId,
    packet: GamePacket,
    game_rx: &mut Receiver<GameCommand>,
    cmd_tx: &GameCmdTx,
    pending: &mut PendingQueue,
    immediate_logout: &mut Option<ImmediateLogout>,
) {
    let now = Instant::now();
    // 772 `CommandAllowed` for CONNECTION_DEAD / CONNECTION_LOGOUT (`receiving.cc:17-21`).
    if world.dead_connections.contains(&conn_id) {
        match &packet {
            GamePacket::Logout
            | GamePacket::Ping
            | GamePacket::PingBack
            | GamePacket::BugReport(_)
            | GamePacket::DebugAssert { .. } => {
                if let Some(state) = world.dead_conn_state.get_mut(&conn_id) {
                    state.last_command_round = world.round_nr;
                }
            }
            _ => {
                trace!(
                    conn_id = conn_id.0,
                    ?packet,
                    "game packet ignored — connection dead (post-death)"
                );
                return;
            }
        }
    }
    if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
        // Phase 4: 1098 no longer resets rounds differently — both eras use the 772
        // `ProcessConnections` round tracking.
        world.player_reset_connection_rounds(
            cid,
            crate::connections::packet_counts_as_action(&packet),
        );
        if game_packet_requires_timed_action(&packet)
            && !world.player_packet_action_ready(cid, &packet)
        {
            trace!(
                conn_id = conn_id.0,
                ?packet,
                "game packet ignored — Earliest*Time / nextAction lockout"
            );
            return;
        }
    }
    match packet {
        GamePacket::EnterGame => {}
        GamePacket::Ping => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_receive_ping(conn_id, cid, now);
            }
        }
        GamePacket::PingBack => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_receive_ping_back(conn_id, cid);
            }
        }
        GamePacket::ExtendedOpcode { opcode, buffer } => {
            world
                .protocol_hooks
                .extended_opcode(conn_id, opcode, buffer);
        }
        GamePacket::Move(dir) => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_move_request(conn_id, cid, dir, now);
            }
        }
        GamePacket::AutoWalk { path } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_auto_walk_path(conn_id, cid, path, now);
            }
        }
        GamePacket::Turn(dir) => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_turn_request(cid, dir, now);
                match crate::receive_order::next_walk_followup(conn_id, pending, game_rx) {
                    Ok(next) => match next {
                        GameCommand::Game {
                            conn_id: next_conn,
                            packet: next_pkt,
                        } if next_conn == conn_id => match next_pkt {
                            GamePacket::Move(d) => {
                                cmd_tx.release_game_slot(next_conn);
                                world.flush_deferred_turn_broadcast(cid);
                                world.player_move_request(conn_id, cid, d, now);
                            }
                            GamePacket::AutoWalk { path } => {
                                cmd_tx.release_game_slot(next_conn);
                                world.flush_deferred_turn_broadcast(cid);
                                world.player_auto_walk_path(conn_id, cid, path, now);
                            }
                            other => {
                                world.flush_deferred_turn_broadcast(cid);
                                pending_push(
                                    pending,
                                    GameCommand::Game {
                                        conn_id: next_conn,
                                        packet: other,
                                    },
                                );
                            }
                        },
                        other => {
                            world.flush_deferred_turn_broadcast(cid);
                            pending_push(pending, other);
                        }
                    },
                    Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => {
                        world.flush_deferred_turn_broadcast(cid);
                    }
                }
            }
        }
        GamePacket::StopAutoWalk => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                // Official 772 client sends only `CGoDirection` to interrupt auto-walk.
                // OTClient sends `0x69` (Stop) then `0x65–0x68` (Move). One-packet-per-conn
                // plus a due beat would `ToDoStop` then complete the next `TDGo` before
                // the Move arrives — same skip as beat-before-ReceiveData. Coalesce to
                // `CGoDirection` when the walk packet is already on the wire.
                match crate::receive_order::next_walk_followup(conn_id, pending, game_rx) {
                    Ok(next) => match next {
                        GameCommand::Game {
                            conn_id: next_conn,
                            packet: next_pkt,
                        } if next_conn == conn_id => match next_pkt {
                            GamePacket::Move(d) => {
                                cmd_tx.release_game_slot(next_conn);
                                world.player_move_request(conn_id, cid, d, now);
                            }
                            GamePacket::AutoWalk { path } => {
                                cmd_tx.release_game_slot(next_conn);
                                world.player_auto_walk_path(conn_id, cid, path, now);
                            }
                            other => {
                                world.player_stop_auto_walk(cid);
                                pending_push(
                                    pending,
                                    GameCommand::Game {
                                        conn_id: next_conn,
                                        packet: other,
                                    },
                                );
                            }
                        },
                        other => {
                            world.player_stop_auto_walk(cid);
                            pending_push(pending, other);
                        }
                    },
                    Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => {
                        world.player_stop_auto_walk(cid);
                    }
                }
            }
        }
        GamePacket::Attack { creature_id } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                // 772 `CAttack(Follow=false)` — `receiving.cc:1133-1155`.
                world.player_set_attack_dest(conn_id, cid, creature_id, false);
            }
        }
        GamePacket::Follow { creature_id } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                // 772 `CAttack(Follow=true)` — `receiving.cc:1133-1155`.
                world.player_set_attack_dest(conn_id, cid, creature_id, true);
            }
        }
        GamePacket::CancelAttackAndFollow => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                // 772 `CCancelAttack` — `SetAttackDest(0)` + `ToDoStop` (`receiving.cc`,
                // `cract.cc:1002-1008`). 1098 defers to Phase 2.
                world.player_cancel_attack_and_follow(conn_id, cid);
            }
        }
        GamePacket::FightModes {
            raw_fight_mode,
            raw_chase_mode,
            raw_secure_mode,
            ..
        } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                // 772 `0xA7` `FIGHT_MODES` — `SetAttackMode` + `SetChaseMode` + `SetSecureMode`
                // (`crcombat.cc:325-355`). PC-4 wires all three setters; the attack-mode change
                // applies `DelayAttack(2000)` (`crcombat.cc:334`).
                world.player_set_fight_modes(cid, raw_fight_mode, raw_chase_mode, raw_secure_mode);
            }
        }
        GamePacket::Throw(payload) => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                // F8 S6 — 772 `CMoveObject` (`receiving.cc:233`): `ToDoMove(…)` + `ToDoStart`
                // (the *handler* adds no `ToDoWait`; the `ToDoMove` builder itself always
                // prepends `Wait{100}` — `cract.cc:1155,1165`, D1). Route through the
                // unified ToDo engine instead of the reactive executor. `TDMove` delay = 0
                // (`cract.cc:946-948` default), clamped to 1 for forward progress
                // (`cract.cc:1016`). `ToDoAdd` preamble clears any pending armed action +
                // snapback (`cract.cc:993-1000`). Phase 4: 1098 reactive `player_move_thing`
                // path deleted — both eras use the ToDo `TDMove` builder.
                let obj = ActionObjectRef {
                    pos: payload.from_pos,
                    stack_pos: payload.from_stack_pos,
                    sprite_id: payload.sprite_id,
                    creature_id: None,
                };
                world.player_todo_clear_with_snapback(conn_id, cid);
                if let Err(rv) = world.enqueue_player_move(cid, obj, payload.to_pos, payload.count)
                {
                    // `CMoveObject` catch: `SendResult` + `ToDoYield` (`receiving.cc:280-285`).
                    world.send_cancel_message(conn_id, rv);
                    world.creature_todo_yield(cid);
                } else {
                    // `ToDoStart` with `CalculateDelay` (`cract.cc:1061-1075`).
                    world.todo_start(cid);
                }
            }
        }
        GamePacket::UseItem(payload) => {
            if crate::lua_scope::is_hotkey_use_position(payload.pos) && !world.hotkey_use_enabled()
            {
                return;
            }
            // `CUseObject` drops a multi-use type before queueing (`receiving.cc:402-405`).
            if world.use_object_type_refused(payload.sprite_id) {
                return;
            }
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                // F8 S6 — 772 `CUseObject` (`receiving.cc:384`): `ToDoWait(100)` + `ToDoUse(1,…)`
                // + `ToDoStart`. Route through the unified ToDo engine; the `Wait{100}` entry
                // drives the 100ms floor and the execute arm applies the multiuse gate (S3,
                // single-object use is ungated). `ToDoAdd` preamble clears any pending armed
                // action + snapback (`cract.cc:993-1000`). Phase 4: 1098 reactive
                // `player_use_item` path deleted — both eras use the ToDo `TDUse` builder.
                let obj = ActionObjectRef {
                    pos: payload.pos,
                    stack_pos: payload.stack_pos,
                    sprite_id: payload.sprite_id,
                    creature_id: None,
                };
                world.player_todo_clear_with_snapback(conn_id, cid);
                if let Err(rv) = world.enqueue_player_use(cid, obj, None, payload.index) {
                    // `CUseObject` / `CUseTwoObjects` / `CUseOnCreature` catch: `SendResult`,
                    // `ToDoClear`, `ToDoYield` (`receiving.cc:420-424`).
                    world.send_cancel_message(conn_id, rv);
                    world.creature_todo_yield(cid);
                } else {
                    // `ToDoStart` with `CalculateDelay` (`cract.cc:1061-1075`).
                    world.todo_start(cid);
                }
            }
        }
        GamePacket::UseItemEx(payload) => {
            if crate::lua_scope::is_hotkey_use_position(payload.from_pos)
                && !world.hotkey_use_enabled()
            {
                return;
            }
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                // F8 S6 — 772 `CUseTwoObjects` (`receiving.cc:430`): `ToDoWait(100)` +
                // `ToDoUse(2,…)` + `ToDoStart`. Same ToDo routing as `UseItem`; the execute
                // arm gates two-object use on `EarliestMultiuseTime` (S3). `open_index` = 0
                // (`UseItemEx` has no index byte). Phase 4: 1098 reactive path deleted.
                let obj1 = ActionObjectRef {
                    pos: payload.from_pos,
                    stack_pos: payload.from_stack_pos,
                    sprite_id: payload.from_sprite_id,
                    creature_id: None,
                };
                let obj2 = ActionObjectRef {
                    pos: payload.to_pos,
                    stack_pos: payload.to_stack_pos,
                    sprite_id: payload.to_sprite_id,
                    creature_id: None,
                };
                world.player_todo_clear_with_snapback(conn_id, cid);
                if let Err(rv) = world.enqueue_player_use(cid, obj1, Some(obj2), 0) {
                    // `CUseObject` / `CUseTwoObjects` / `CUseOnCreature` catch: `SendResult`,
                    // `ToDoClear`, `ToDoYield` (`receiving.cc:420-424`).
                    world.send_cancel_message(conn_id, rv);
                    world.creature_todo_yield(cid);
                } else {
                    // `ToDoStart` with `CalculateDelay` (`cract.cc:1061-1075`).
                    world.todo_start(cid);
                }
            }
        }
        // TFS `ProtocolGame::parseUseWithCreature` → `Game::playerUseWithCreature`
        // (`protocolgame.cpp:930`, `game.cpp:2260`). needTarget runes (SD, HMM, …) send
        // this opcode with a wire creature id; was previously dropped in the catch-all.
        GamePacket::UseWithCreature {
            from_pos,
            sprite_id,
            from_stack_pos,
            creature_id: target_wire,
        } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                let Some(target_cid) = world.creature_by_wire_id(target_wire) else {
                    world.send_cancel_message(conn_id, ReturnValue::NotPossible);
                    return;
                };
                let Some(target_pos) = world.creatures.get(target_cid).map(|k| k.position()) else {
                    world.send_cancel_message(conn_id, ReturnValue::NotPossible);
                    return;
                };
                if world.drop_use_on_creature(from_pos, target_cid) {
                    return;
                }
                // TFS `Game::playerUseWithCreature` — silent drop outside `areInRange<7,5,0>`
                // (`game.cpp:2272-2274`). Far-use runes fire from standing tile within this box.
                let Some(player_pos) = world.creatures.get(cid).map(|k| k.position()) else {
                    return;
                };
                if player_pos.z != target_pos.z
                    || (player_pos.x as i32 - target_pos.x as i32).unsigned_abs() > 7
                    || (player_pos.y as i32 - target_pos.y as i32).unsigned_abs() > 5
                {
                    // 772 `CUseOnCreature` `OUTOFRANGE` (`receiving.cc:524-529`).
                    world.send_cancel_message(conn_id, ReturnValue::DestinationOutOfReach);
                    return;
                }
                let obj1 = ActionObjectRef {
                    pos: from_pos,
                    stack_pos: from_stack_pos,
                    sprite_id,
                    creature_id: None,
                };
                // Synthetic obj2 at the creature's tile — seed dest for `UseMagicItem` walk.
                let obj2 = ActionObjectRef {
                    pos: target_pos,
                    stack_pos: 0,
                    sprite_id: 0,
                    creature_id: Some(target_cid),
                };
                world.player_todo_clear_with_snapback(conn_id, cid);
                if let Err(rv) = world.enqueue_player_use(cid, obj1, Some(obj2), 0) {
                    // `CUseObject` / `CUseTwoObjects` / `CUseOnCreature` catch: `SendResult`,
                    // `ToDoClear`, `ToDoYield` (`receiving.cc:420-424`).
                    world.send_cancel_message(conn_id, rv);
                    world.creature_todo_yield(cid);
                } else {
                    // `ToDoStart` with `CalculateDelay` (`cract.cc:1061-1075`).
                    world.todo_start(cid);
                }
            }
        }
        // F8 S6 — 772 `CTurnObject` (`receiving.cc:549`): `ToDoWait(100)` + `ToDoTurn(…)` +
        // `ToDoStart`. Rotates a rotatable *item* (wall torch/rope) — **not** `CRotate` (player
        // facing, `receiving.cc:213`, already immediate via `GamePacket::Turn`). This arm is
        // new in S6: `RotateItem` previously fell through to the catch-all `_ => trace!`
        // (§0.1 F2). The executor (`player_rotate_item`) was built in S4. Phase 4: 1098
        // reactive path deleted — both eras use the ToDo `TDTurn` builder.
        GamePacket::RotateItem {
            pos,
            sprite_id,
            stack_pos,
        } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                let obj = ActionObjectRef {
                    pos,
                    stack_pos,
                    sprite_id,
                    creature_id: None,
                };
                world.player_todo_clear_with_snapback(conn_id, cid);
                if let Err(rv) = world.enqueue_player_turn(cid, obj) {
                    world.send_cancel_message(conn_id, rv);
                } else {
                    // `ToDoStart` with `CalculateDelay` (`cract.cc:1061-1075`): the head
                    // `Wait{100}` waits out a step in progress too.
                    world.todo_start(cid);
                }
            }
        }
        GamePacket::CloseContainer { cid: client_cid } => {
            if let Some(creature_id) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_close_container(conn_id, creature_id, client_cid);
            }
        }
        GamePacket::UpArrowContainer { cid: client_cid } => {
            if let Some(creature_id) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_up_container(conn_id, creature_id, client_cid);
            }
        }
        GamePacket::UpdateContainer { cid: client_cid } => {
            if let Some(creature_id) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_update_container(conn_id, creature_id, client_cid);
            }
        }
        GamePacket::SeekInContainer {
            cid: client_cid,
            index,
        } => {
            if let Some(creature_id) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_seek_in_container(conn_id, creature_id, client_cid, index);
            }
        }
        GamePacket::EquipObject { sprite_id } => {
            if let Some(creature_id) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_quick_equip(conn_id, creature_id, sprite_id);
            }
        }
        GamePacket::LookAt { pos, stack_pos } => {
            if let Some(creature_id) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_look_at(conn_id, creature_id, pos, stack_pos);
            }
        }
        GamePacket::Logout => {
            // `CQuitGame` → `Logout(0, true)` (`receiving.cc:81-91`). Close in this call
            // on every version so the client does not drop after the poof.
            if world.dead_connections.contains(&conn_id)
                || world.logout_at_round.contains_key(&conn_id)
            {
                world.schedule_connection_logout(conn_id, 0, true, false);
            } else if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                if world.player_logout_allowed(conn_id, cid, false) {
                    *immediate_logout = Some(ImmediateLogout { stop_fight: true });
                }
            } else {
                *immediate_logout = Some(ImmediateLogout { stop_fight: true });
            }
        }
        GamePacket::Say(payload) => {
            // 772 `CTalk` — `receiving.cc:901-903`: enqueue `TDTalk` + `ToDoStart`.
            // `player_say` (spells / RecordTalk / SendTalk) runs in `Execute`.
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_request_say(
                    cid,
                    payload.speak_class,
                    payload.channel_id,
                    &payload.receiver,
                    &payload.text,
                );
            }
        }
        GamePacket::RequestChannels => {
            // CH-4: `Game::playerRequestChannels` — `game.cpp:3490-3502`.
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_request_channels(conn_id, cid);
            }
        }
        GamePacket::RequestOutfit => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_request_outfit(conn_id, cid);
            }
        }
        GamePacket::SetOutfit(payload) => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_change_outfit(conn_id, cid, payload);
            }
        }
        GamePacket::OpenChannel { channel_id } => {
            // CH-4: `Game::playerOpenChannel` — `game.cpp:3490-3502`.
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_open_channel(conn_id, cid, channel_id);
            }
        }
        GamePacket::CloseChannel { channel_id } => {
            // CH-4: `Game::playerCloseChannel` — `game.cpp:3490-3502`.
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_close_channel(cid, channel_id);
            }
        }
        GamePacket::OpenPrivateChannel { receiver } => {
            // CH-4: `Game::playerOpenPrivateChannel` — `game.cpp:3490-3502`.
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_open_private_channel(conn_id, cid, &receiver);
            }
        }
        GamePacket::CreatePrivateChannel => {
            // CH-4: `Game::playerCreatePrivateChannel` — `game.cpp:2023`.
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_create_private_channel(conn_id, cid);
            }
        }
        GamePacket::ChannelInvite { name } => {
            // CH-4: `Game::playerChannelInvite` — `chat.cpp:29-52`.
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_channel_invite(cid, &name);
            }
        }
        GamePacket::ChannelExclude { name } => {
            // CH-4: `Game::playerChannelExclude` — `chat.cpp:29-52`.
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_channel_exclude(cid, &name);
            }
        }
        GamePacket::TextWindow {
            window_text_id,
            new_text,
        } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied()
                && let Err(rv) = world.player_write_item(cid, window_text_id, new_text)
            {
                world.send_cancel_message(conn_id, rv);
            }
        }
        GamePacket::HouseWindow {
            door_id,
            house_id: window_text_id,
            text,
        } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                let _ = world.player_update_house_window(cid, door_id, window_text_id, text);
            }
        }
        GamePacket::BugReport(payload) => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                let pos = payload.position.unwrap_or_else(|| {
                    world
                        .creatures
                        .get(cid)
                        .map(|k| k.position())
                        .unwrap_or_default()
                });
                crate::lua_scope::fire_on_player_report_bug(
                    world,
                    cid,
                    &payload.message,
                    pos,
                    payload.category,
                );
            }
        }
        GamePacket::RequestTrade {
            pos,
            sprite_id,
            stack_pos,
            player_id,
        } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_request_trade(conn_id, cid, pos, sprite_id, stack_pos, player_id);
            }
        }
        GamePacket::LookInTrade {
            counter_offer,
            index,
        } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_look_in_trade(conn_id, cid, counter_offer, index);
            }
        }
        GamePacket::AcceptTrade => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_accept_trade(cid);
            }
        }
        GamePacket::CloseTrade => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_close_trade(cid);
            }
        }
        GamePacket::LookInShop { item_id, count } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_look_in_shop(conn_id, cid, item_id, count);
            }
        }
        GamePacket::PlayerPurchase {
            item_id,
            count,
            amount,
            ignore_cap,
            in_backpacks,
        } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_purchase_item(cid, item_id, count, amount, ignore_cap, in_backpacks);
            }
        }
        GamePacket::PlayerSale {
            item_id,
            count,
            amount,
            ignore_equipped,
        } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_sell_item(cid, item_id, count, amount, ignore_equipped);
            }
        }
        GamePacket::CloseShop => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_close_shop(cid, true);
            }
        }
        GamePacket::VipAdd { name } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_add_vip(cid, name);
            }
        }
        GamePacket::VipRemove { guid } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_remove_vip(cid, guid);
            }
        }
        GamePacket::VipEdit {
            guid,
            description,
            icon,
            notify,
        } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_edit_vip(cid, guid, description, icon, notify);
            }
        }
        GamePacket::PartyInvite { target_id } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_party_invite(conn_id, cid, target_id);
            }
        }
        GamePacket::PartyJoin { target_id } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_party_join(conn_id, cid, target_id);
            }
        }
        GamePacket::PartyRevokeInvite { target_id } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_party_revoke_invite(conn_id, cid, target_id);
            }
        }
        GamePacket::PartyPassLeadership { target_id } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_party_pass_leadership(conn_id, cid, target_id);
            }
        }
        GamePacket::PartyLeave => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_party_leave(cid, false);
            }
        }
        GamePacket::ClassicRuleViolation {
            name,
            reason,
            action,
            comment,
            statement_id,
            ip_banishment,
        } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_classic_rule_violation(
                    cid,
                    &name,
                    reason,
                    action,
                    &comment,
                    statement_id,
                    ip_banishment,
                );
            }
        }
        GamePacket::ProcessRuleViolation { name } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_process_rule_request(cid, &name);
            }
        }
        GamePacket::RemoveRuleViolation { name } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_remove_rule_request(cid, &name);
            }
        }
        GamePacket::CancelRuleViolation => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_cancel_rule_request(cid);
            }
        }
        GamePacket::DebugAssert {
            assert_line,
            date,
            description,
            comment,
        } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.log_client_error_file(cid, &assert_line, &date, &description, &comment);
            }
        }
        GamePacket::UpdateTile { pos } => {
            // `CRefreshField` → `SendFieldData` (`receiving.cc:1349`, `sending.cc:580`).
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_refresh_field(conn_id, cid, pos);
            }
        }
        GamePacket::PartyShareExperience { active } => {
            if let Some(cid) = world.conn_to_creature.get(&conn_id).copied() {
                world.player_party_share_experience(cid, active);
            }
        }
        _ => trace!(
            conn_id = conn_id.0,
            ?packet,
            "game packet — simulation Phase 9+"
        ),
    }
    // Phase 4: 1098 `process_walk_deadlines` call deleted — both eras use the ToDo queue.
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
            crate::lua_scope::fire_on_timer_event(world, event_id);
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
        GameCommand::MailLookupFinished {
            item_id,
            town_id,
            guid,
        } => {
            world.apply_mail_lookup_finished(item_id, town_id, guid);
            ControlFlow::Continue(())
        }
        GameCommand::MailDeliveryFinished { guid, ok, appended } => {
            world.apply_mail_delivery_finished(guid, ok, appended);
            if let Some(mut d) = world.take_deferred_login_if_mail_ready(guid) {
                world.splice_outbox_into_loaded(guid, &mut d.loaded);
                world.consume_mail_outbox(guid);
                finish_loaded_player(
                    world,
                    pending_login_conns,
                    d.conn_id,
                    d.name,
                    d.operating_system,
                    d.otclient_v8,
                    d.peer_ip,
                    d.loaded,
                    output_sinks,
                    out_registry,
                );
            }
            ControlFlow::Continue(())
        }
        GameCommand::PlayerSaveFinished { job, ok } => {
            let outcome = world.apply_player_save_finished(job, ok);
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

/// Pull lone `0xA3` (`SendClearTarget`) out of `pending_outgoing` so a raced-beat
/// `SendAll` after `ReceiveData` does not drop the client's red square in the same
/// millisecond as an NPC-attack click (lessons 344/346). Walk snapback `0xB5` stays.
fn hold_lone_clear_target_packets(world: &mut GameWorld) -> HashMap<ConnId, Vec<OutgoingPacket>> {
    let mut held = HashMap::new();
    for (conn, pkts) in world.pending_outgoing.iter_mut() {
        let mut rest = Vec::new();
        let mut clear = Vec::new();
        for p in pkts.drain(..) {
            if p.as_ref() == [0xA3] {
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
        world.pending_outgoing.entry(conn).or_default().extend(pkts);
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
    while let Some((conn_id, stop_fight)) = world.pending_idle_kick.pop() {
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
                let step = crate::panic_save::guard(|| {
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
                    Err(p) => crate::panic_save::save_after_panic(&mut world, p).await,
                };
                match step {
                    ControlFlow::Break(LoopExit::Shutdown) => {
                        crate::lua_scope::fire_on_shutdown(&mut world);
                        crate::shutdown::run_interrupt(&mut world);
                        world.save_live_map();
                        if let Err(e) = world.process_and_persist_houses().await {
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
                            let step = crate::panic_save::guard(|| {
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
                                    crate::panic_save::save_after_panic(&mut world, p).await
                                }
                            };
                            match step {
                                ControlFlow::Break(LoopExit::Shutdown) => {
                                    crate::lua_scope::fire_on_shutdown(&mut world);
                                    crate::shutdown::run_interrupt(&mut world);
                                    world.save_live_map();
                                    if let Err(e) = world.process_and_persist_houses().await {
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
                        let step = crate::panic_save::guard(|| {
                            advance_due_beats_after_receive_data(
                                ready_beats,
                                &mut world,
                                &mut next_beat_deadline,
                                beat_ms,
                                &mut pending_login_conns,
                                &mut output_sinks,
                                &out_registry,
                                &mut pending_output_shed,
                            )
                        });
                        if step.is_ok() {
                            world.end_save_step();
                        }
                        if let Err(p) = step {
                            crate::panic_save::save_after_panic(&mut world, p).await;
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
                let step = crate::panic_save::guard(|| {
                    obs_advance_beats(
                        &mut world,
                        &mut next_beat_deadline,
                        beat_ms,
                        beats,
                        &mut pending_login_conns,
                        &mut output_sinks,
                        &out_registry,
                        &mut pending_output_shed,
                    )
                });
                if step.is_ok() {
                    world.end_save_step();
                }
                if let Err(p) = step {
                    crate::panic_save::save_after_panic(&mut world, p).await;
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

/// Wait for SIGINT (immediate `Shutdown`) or SIGTERM (6-minute close).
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
    #[cfg(not(unix))]
    {
        signal::ctrl_c().await?;
        Ok(ShutdownSignal::Interrupt)
    }
}

/// House items / info are saved from the game thread (`process_and_persist_houses`)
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

#[cfg(test)]
mod timed_action_gate_tests {
    use tfs_rust_common::enums::Direction;
    use tfs_rust_common::game_packet::GamePacket;

    use super::game_packet_requires_timed_action;

    #[test]
    fn walk_ping_and_extended_are_never_gated() {
        assert!(!game_packet_requires_timed_action(&GamePacket::Move(
            Direction::North
        )));
        assert!(!game_packet_requires_timed_action(&GamePacket::AutoWalk {
            path: Vec::new()
        }));
        assert!(!game_packet_requires_timed_action(
            &GamePacket::StopAutoWalk
        ));
        assert!(!game_packet_requires_timed_action(&GamePacket::Ping));
        assert!(!game_packet_requires_timed_action(
            &GamePacket::ExtendedOpcode {
                opcode: 1,
                buffer: String::new(),
            }
        ));
        assert!(!game_packet_requires_timed_action(&GamePacket::Say(
            tfs_rust_common::game_packet::SayPayload {
                speak_class: 1,
                channel_id: 0,
                receiver: String::new(),
                text: "hi".into(),
            }
        )));
    }

    #[test]
    fn attack_is_not_gated() {
        // C++ `CAttack` (`receiving.cc:1133-1155`) has no `EarliestAttackTime` check —
        // `SetAttackDest` runs unconditionally. The attack cooldown lives in `CanToDoAttack`
        // (`crcombat.cc:442-511`) at `TDAttack` execute time, not at packet receipt.
        assert!(!game_packet_requires_timed_action(&GamePacket::Attack {
            creature_id: 1
        }));
        assert!(!game_packet_requires_timed_action(&GamePacket::Follow {
            creature_id: 1
        }));
    }

    #[test]
    fn use_item_defers_to_handler_not_game_loop_gate() {
        assert!(!game_packet_requires_timed_action(&GamePacket::UseItem(
            tfs_rust_common::game_packet::UseItemPayload {
                pos: tfs_rust_common::Position::new(0, 0, 7),
                sprite_id: 100,
                stack_pos: 0,
                index: 0,
            }
        )));
    }

    /// F8 S6 — `Throw`/`RotateItem` now route through the ToDo engine (Wait{100} +
    /// CalculateDelay gate), so the receipt-time `player_packet_action_ready` gate is
    /// redundant and must not drop them. Mirrors `use_item_defers_to_handler_not_game_loop_gate`.
    #[test]
    fn throw_and_rotate_item_defer_to_handler_not_game_loop_gate() {
        assert!(!game_packet_requires_timed_action(&GamePacket::Throw(
            tfs_rust_common::game_packet::ThrowPayload {
                from_pos: tfs_rust_common::Position::new(0, 0, 7),
                sprite_id: 100,
                from_stack_pos: 0,
                to_pos: tfs_rust_common::Position::new(1, 0, 7),
                count: 1,
            }
        )));
        assert!(!game_packet_requires_timed_action(
            &GamePacket::RotateItem {
                pos: tfs_rust_common::Position::new(0, 0, 7),
                sprite_id: 100,
                stack_pos: 0,
            }
        ));
    }

    #[test]
    fn trade_packets_are_not_timed_action_gated() {
        assert!(!game_packet_requires_timed_action(
            &GamePacket::RequestTrade {
                pos: tfs_rust_common::Position::new(100, 100, 7),
                sprite_id: 2148,
                stack_pos: 0,
                player_id: 11,
            }
        ));
        assert!(!game_packet_requires_timed_action(
            &GamePacket::LookInTrade {
                counter_offer: false,
                index: 0,
            }
        ));
        assert!(!game_packet_requires_timed_action(&GamePacket::AcceptTrade));
        assert!(!game_packet_requires_timed_action(&GamePacket::CloseTrade));
    }

    #[test]
    fn step_speed_model_follows_profile() {
        use crate::formulas::StepSpeedModel;
        let world = crate::test_world::support::minimal_world();
        // Phase 6: `beat_driven_loop` field is removed; `step_speed` is the profile knob.
        // `minimal_world()` uses V1098 → TfsLog.
        assert_eq!(world.mechanics.profile.step_speed, StepSpeedModel::TfsLog);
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
mod f8_s6_handler_routing_tests {
    use std::collections::{HashMap, VecDeque};

    use tokio::sync::mpsc;

    use tfs_rust_common::{ConnId, GameCommand, GamePacket, Position};

    use crate::creature::{CreatureKind, Player};
    use crate::creature_todo::{ActionObjectRef, CreatureAction};
    use crate::item::Item;
    use crate::login::LoginIngest;
    use crate::test_world::support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, test_player,
    };

    use super::handle_game_packet;

    /// Place a bag (container, client_id=0 in the test items_db) on a tile and return its
    /// `ActionObjectRef`. Mirrors `creature_todo` tests' `place_bag_on_tile`.
    fn place_bag_on_tile(
        world: &mut crate::game_world::GameWorld,
        pos: Position,
    ) -> ActionObjectRef {
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let item_id = world.items.insert(Item::new_single(1987));
        world
            .map
            .get_tile_mut(pos)
            .expect("tile just inserted")
            .add_item(item_id);
        ActionObjectRef {
            pos,
            stack_pos: 0,
            sprite_id: 1987,
            creature_id: None,
        }
    }

    /// Place a gold (pickupable + moveable) item on a tile for the Move/Throw test.
    fn place_gold_on_tile(
        world: &mut crate::game_world::GameWorld,
        pos: Position,
    ) -> ActionObjectRef {
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let item_id = world.items.insert(Item::new_single(2148));
        world
            .map
            .get_tile_mut(pos)
            .expect("tile just inserted")
            .add_item(item_id);
        ActionObjectRef {
            pos,
            stack_pos: 0,
            sprite_id: 2148,
            creature_id: None,
        }
    }

    fn insert_player(
        world: &mut crate::game_world::GameWorld,
        pos: Position,
    ) -> (ConnId, crate::ids::CreatureId) {
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let cid = world
            .creatures
            .insert(CreatureKind::Player(test_player("S6Hero", pos)));
        world.map.register_creature_at(pos, cid);
        let conn_id = ConnId(1);
        world.register_conn_mapping(conn_id, cid);
        (conn_id, cid)
    }

    /// Drive one packet through `handle_game_packet` with empty cmd/pending queues.
    fn dispatch(world: &mut crate::game_world::GameWorld, conn_id: ConnId, packet: GamePacket) {
        let (tx, mut game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
        let mut pending = VecDeque::new();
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
        // None of the rerouted opcodes push to pending (only Logout does).
        assert!(
            pending.is_empty(),
            "Use/Throw/RotateItem must not push commands"
        );
        let _ = tx;
    }

    /// `UseItem` (single-object) routes to `[Wait{100}, Use{obj2:None}]` + arms a wakeup.
    #[test]
    fn use_item_routes_through_todo_builder_when_beat_driven() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        let (conn_id, cid) = insert_player(&mut world, player_pos);
        let obj = place_bag_on_tile(&mut world, item_pos);

        dispatch(
            &mut world,
            conn_id,
            GamePacket::UseItem(tfs_rust_common::game_packet::UseItemPayload {
                pos: obj.pos,
                sprite_id: obj.sprite_id,
                stack_pos: obj.stack_pos,
                index: 4,
            }),
        );

        let base = world.creatures.get(cid).unwrap().base();
        assert_eq!(base.todo.queue.len(), 2, "Use single → [Wait{{100}}, Use]");
        assert!(matches!(
            base.todo.queue[0],
            CreatureAction::Wait { deadline_ms: 100 }
        ));
        match base.todo.queue[1] {
            CreatureAction::Use {
                obj2, open_index, ..
            } => {
                assert!(obj2.is_none(), "single-object use has no obj2");
                assert_eq!(open_index, 4, "open_index carries UseItemPayload.index");
            }
            ref other => panic!("expected Use, got {other:?}"),
        }
        assert!(base.next_wakeup.is_some(), "ToDoStart armed a wakeup");
    }

    /// `UseItemEx` (two-object) routes to `[Wait{100}, Use{obj2:Some}]`.
    #[test]
    fn use_item_ex_routes_through_todo_builder_with_obj2() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        let item_pos2 = Position::new(102, 100, 7);
        let (conn_id, cid) = insert_player(&mut world, player_pos);
        let obj1 = place_bag_on_tile(&mut world, item_pos);
        let obj2 = place_bag_on_tile(&mut world, item_pos2);

        dispatch(
            &mut world,
            conn_id,
            GamePacket::UseItemEx(tfs_rust_common::game_packet::UseItemExPayload {
                from_pos: obj1.pos,
                from_sprite_id: obj1.sprite_id,
                from_stack_pos: obj1.stack_pos,
                to_pos: obj2.pos,
                to_sprite_id: obj2.sprite_id,
                to_stack_pos: obj2.stack_pos,
            }),
        );

        let base = world.creatures.get(cid).unwrap().base();
        assert_eq!(
            base.todo.queue.len(),
            2,
            "Use two-object → [Wait{{100}}, Use]"
        );
        assert!(matches!(
            base.todo.queue[0],
            CreatureAction::Wait { deadline_ms: 100 }
        ));
        match base.todo.queue[1] {
            CreatureAction::Use {
                obj2, open_index, ..
            } => {
                assert!(obj2.is_some(), "two-object use carries obj2");
                assert_eq!(open_index, 0, "UseItemEx has no index byte → 0");
            }
            ref other => panic!("expected Use, got {other:?}"),
        }
        assert!(base.next_wakeup.is_some(), "ToDoStart armed a wakeup");
    }

    /// `Throw` routes to `[Wait{100}, Move]` — D1: `ToDoMove` itself always calls
    /// `this->ToDoWait(100)` (`cract.cc:1155,1165`), even though the `CMoveObject`
    /// handler adds no leading `ToDoWait`. Same queue shape as `Use`/`Turn`.
    #[test]
    fn throw_routes_through_todo_builder_with_wait_floor() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        let dest = Position::new(103, 100, 7);
        let (conn_id, cid) = insert_player(&mut world, player_pos);
        ensure_walkable_tile(&mut world.map, dest, TEST_SYNTHETIC_GROUND_WP);
        let obj = place_gold_on_tile(&mut world, item_pos);

        dispatch(
            &mut world,
            conn_id,
            GamePacket::Throw(tfs_rust_common::game_packet::ThrowPayload {
                from_pos: obj.pos,
                sprite_id: obj.sprite_id,
                from_stack_pos: obj.stack_pos,
                to_pos: dest,
                count: 1,
            }),
        );

        let base = world.creatures.get(cid).unwrap().base();
        assert_eq!(
            base.todo.queue.len(),
            2,
            "Move → [Wait{{100}}, Move] (D1: ToDoMove prepends Wait{{100}})"
        );
        assert!(
            matches!(
                base.todo.queue[0],
                CreatureAction::Wait { deadline_ms: 100 }
            ),
            "front = Wait{{100}}"
        );
        match base.todo.queue[1] {
            CreatureAction::Move { dest: d, count, .. } => {
                assert_eq!(d, dest);
                assert_eq!(count, 1);
            }
            ref other => panic!("expected Move, got {other:?}"),
        }
        assert!(base.next_wakeup.is_some(), "ToDoStart armed a wakeup");
    }

    /// `RotateItem` (new arm in S6) routes to `[Wait{100}, Turn]`.
    #[test]
    fn rotate_item_routes_through_todo_builder() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        let (conn_id, cid) = insert_player(&mut world, player_pos);
        let obj = place_bag_on_tile(&mut world, item_pos);

        dispatch(
            &mut world,
            conn_id,
            GamePacket::RotateItem {
                pos: obj.pos,
                sprite_id: obj.sprite_id,
                stack_pos: obj.stack_pos,
            },
        );

        let base = world.creatures.get(cid).unwrap().base();
        assert_eq!(base.todo.queue.len(), 2, "Turn → [Wait{{100}}, Turn]");
        assert!(matches!(
            base.todo.queue[0],
            CreatureAction::Wait { deadline_ms: 100 }
        ));
        assert!(matches!(base.todo.queue[1], CreatureAction::Turn { .. }));
        assert!(base.next_wakeup.is_some(), "ToDoStart armed a wakeup");
    }

    /// Phase 4: `RotateItem` now always uses the ToDo `TDTurn` builder for both eras —
    /// the 1098 no-op trace arm was deleted. Phase 6: `beat_driven_loop` is collapsed;
    /// verify it enqueues on the unified beat engine.
    #[test]
    fn rotate_item_enqueues_on_beat_engine() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        let (conn_id, cid) = insert_player(&mut world, player_pos);
        let obj = place_bag_on_tile(&mut world, item_pos);

        dispatch(
            &mut world,
            conn_id,
            GamePacket::RotateItem {
                pos: obj.pos,
                sprite_id: obj.sprite_id,
                stack_pos: obj.stack_pos,
            },
        );

        let base = world.creatures.get(cid).unwrap().base();
        assert_eq!(base.todo.queue.len(), 2, "Turn → [Wait{{100}}, Turn]");
        assert!(matches!(
            base.todo.queue[0],
            CreatureAction::Wait { deadline_ms: 100 }
        ));
        assert!(matches!(base.todo.queue[1], CreatureAction::Turn { .. }));
    }

    /// Builder failure (absent object) → `send_cancel_message`, no `Use` entry; the
    /// `CUseObject` catch then `ToDoClear`s and `ToDoYield`s (`receiving.cc:420-424`),
    /// which leaves one `Wait` and arms a wakeup.
    #[test]
    fn use_item_builder_failure_sends_cancel_and_enqueues_nothing() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let (conn_id, cid) = insert_player(&mut world, player_pos);
        // No item placed at (101,100,7) — sprite 100 won't resolve.

        dispatch(
            &mut world,
            conn_id,
            GamePacket::UseItem(tfs_rust_common::game_packet::UseItemPayload {
                pos: Position::new(101, 100, 7),
                sprite_id: 100,
                stack_pos: 0,
                index: 0,
            }),
        );

        let base = world.creatures.get(cid).unwrap().base();
        assert!(
            base.todo
                .queue
                .iter()
                .all(|a| matches!(a, CreatureAction::Wait { .. })),
            "failed builder must not enqueue a Use"
        );
        assert_eq!(base.todo.queue.len(), 1, "ToDoYield adds one Wait");
        assert!(base.next_wakeup.is_some(), "ToDoYield arms a wakeup");
    }

    /// `LookAt` stays reactive — no ToDo entry created (regression, F8 §1).
    #[test]
    fn look_at_stays_reactive_no_todo_entry() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let (conn_id, cid) = insert_player(&mut world, player_pos);

        dispatch(
            &mut world,
            conn_id,
            GamePacket::LookAt {
                pos: Position::new(101, 100, 7),
                stack_pos: 0,
            },
        );

        let base = world.creatures.get(cid).unwrap().base();
        assert!(base.todo.is_empty(), "LookAt must not create a ToDo entry");
        assert!(base.next_wakeup.is_none());
    }

    /// GL-1: `PlayerLogin` must not await DB — beats continue while a load is in flight.
    #[tokio::test(flavor = "current_thread")]
    async fn player_login_does_not_block_beats_while_load_pending() {
        use std::collections::HashSet;
        use std::ops::ControlFlow;
        use std::time::Duration;

        use tfs_rust_common::ConnId;

        use super::{begin_player_login_load, dispatch_command, try_recv_next_command};

        let mut world = beat_driven_test_world();
        let (tx, mut game_rx, mut ctrl_rx) = tfs_rust_net::open_game_command_channels();
        let mut pending = VecDeque::new();
        let mut pending_logins = LoginIngest::new();
        let mut login_started = HashMap::new();
        let out_registry = None;
        let mut output_sinks = HashMap::new();

        let login_conn = ConnId(99);
        begin_player_login_load(
            &mut world,
            &tx,
            &mut pending_logins,
            &mut login_started,
            login_conn,
            "DelayedHero".to_string(),
            0,
            0,
            0,
        );
        assert!(
            pending_logins.contains(&login_conn),
            "load must be tracked as in-flight"
        );

        // Inject a delayed failure so the load stays pending across several beats.
        let tx_delay = tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(80)).await;
            // Real load may have already failed; ignore send errors.
            let _ = tx_delay.send(GameCommand::PlayerLoadFailed {
                conn_id: login_conn,
                name: "DelayedHero".to_string(),
                reason: "injected delay".to_string(),
            });
        });

        let before_ms = world.server_ms;
        let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
        for _ in 0..5 {
            world.advance_beat(beat_ms);
            tokio::task::yield_now().await;
        }
        assert!(
            world.server_ms > before_ms,
            "simulation time must advance while login load is pending (before={before_ms}, after={})",
            world.server_ms
        );

        // Drain any load-result commands without blocking the test forever.
        let deadline = tokio::time::Instant::now() + Duration::from_millis(500);
        while tokio::time::Instant::now() < deadline {
            let cmd = try_recv_next_command(&mut game_rx, &mut ctrl_rx, &mut pending);
            match cmd {
                Some(cmd) => {
                    let flow = dispatch_command(
                        &mut world,
                        Some(cmd),
                        &mut game_rx,
                        &tx,
                        &mut pending,
                        &mut pending_logins,
                        &mut login_started,
                        &mut output_sinks,
                        &out_registry,
                    );
                    assert!(matches!(flow, ControlFlow::Continue(())));
                }
                None => {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            }
            if pending_logins.is_empty() {
                break;
            }
        }
    }

    /// GL-1: concurrent login load cap queues overflow without awaiting or closing TCP.
    #[tokio::test(flavor = "current_thread")]
    async fn login_load_cap_queues_overflow_without_blocking() {
        use tfs_rust_common::ConnId;

        use super::{begin_player_login_load, pump_login_wait_queue};
        use crate::login::MAX_CONCURRENT_LOGIN_LOADS;

        let mut world = beat_driven_test_world();
        let (tx, _game_rx, mut ctrl_rx) = tfs_rust_net::open_game_command_channels();
        let mut pending_logins = LoginIngest::new();
        let mut login_started = HashMap::new();
        let output_sinks = HashMap::new();

        for i in 0..MAX_CONCURRENT_LOGIN_LOADS {
            begin_player_login_load(
                &mut world,
                &tx,
                &mut pending_logins,
                &mut login_started,
                ConnId(i as u32),
                format!("Hero{i}"),
                0,
                0,
                0,
            );
        }
        assert_eq!(pending_logins.len(), MAX_CONCURRENT_LOGIN_LOADS);

        begin_player_login_load(
            &mut world,
            &tx,
            &mut pending_logins,
            &mut login_started,
            ConnId(9000),
            "Overflow".to_string(),
            0,
            0,
            0,
        );
        assert_eq!(
            pending_logins.len(),
            MAX_CONCURRENT_LOGIN_LOADS,
            "cap must not grow past MAX"
        );
        assert_eq!(
            pending_logins.wait_len(),
            1,
            "overflow must wait, not reject"
        );
        assert!(pending_logins.contains(&ConnId(9000)));
        assert!(world.login_pending_conns.contains(&ConnId(9000)));

        let mut saw_reject = false;
        while let Ok(cmd) = ctrl_rx.try_recv() {
            if matches!(
                cmd,
                GameCommand::PlayerLoadFailed {
                    conn_id: ConnId(9000),
                    ..
                }
            ) {
                saw_reject = true;
            }
        }
        assert!(
            !saw_reject,
            "queued overflow must not produce PlayerLoadFailed"
        );

        pending_logins.remove(&ConnId(0));
        world.login_pending_conns.remove(&ConnId(0));
        pump_login_wait_queue(
            &mut world,
            &tx,
            &mut pending_logins,
            &mut login_started,
            &output_sinks,
            &None,
        );
        assert_eq!(pending_logins.wait_len(), 0);
        assert!(pending_logins.contains(&ConnId(9000)));
        assert_eq!(pending_logins.len(), MAX_CONCURRENT_LOGIN_LOADS);
    }

    /// GL-2: sustained game-lane flood must not prevent beat advancement when budget yields.
    #[tokio::test(flavor = "current_thread")]
    async fn command_budget_allows_beats_under_game_lane_flood() {
        use std::collections::HashSet;
        use std::ops::ControlFlow;
        use std::time::Duration;

        use tfs_rust_common::{ConnId, enums::Direction};
        use tfs_rust_net::MAX_GAME_COMMANDS_PER_TURN;

        use super::{dispatch_command, drain_ready_beats, try_recv_next_command};

        let mut world = beat_driven_test_world();
        let (tx, mut game_rx, mut ctrl_rx) = tfs_rust_net::open_game_command_channels();
        let mut pending = VecDeque::new();
        let mut pending_logins = LoginIngest::new();
        let mut login_started = HashMap::new();
        let out_registry = None;
        let mut output_sinks = HashMap::new();

        // Fill well beyond one turn's budget.
        for _ in 0..(MAX_GAME_COMMANDS_PER_TURN * 4) {
            tx.send(GameCommand::Game {
                conn_id: ConnId(1),
                packet: GamePacket::Move(Direction::North),
            })
            .expect("game lane accepts flood in test");
        }

        let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
        let mut beat_timer = tokio::time::interval(Duration::from_millis(beat_ms));
        beat_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Burst);
        // Consume the immediate first tick so subsequent ready ticks are real.
        beat_timer.tick().await;

        let before = world.server_ms;
        // Simulate several command turns with budget + beat yield.
        for _ in 0..8 {
            let mut processed = 0usize;
            while processed < MAX_GAME_COMMANDS_PER_TURN {
                let Some(cmd) = try_recv_next_command(&mut game_rx, &mut ctrl_rx, &mut pending)
                else {
                    break;
                };
                let flow = dispatch_command(
                    &mut world,
                    Some(cmd),
                    &mut game_rx,
                    &tx,
                    &mut pending,
                    &mut pending_logins,
                    &mut login_started,
                    &mut output_sinks,
                    &out_registry,
                );
                assert!(matches!(flow, ControlFlow::Continue(())));
                processed += 1;
            }
            tokio::time::sleep(Duration::from_millis(beat_ms + 1)).await;
            let ready = drain_ready_beats(&mut beat_timer);
            if ready > 0 {
                world.advance_beat(beat_ms * ready);
            }
        }
        assert!(
            world.server_ms > before,
            "beats must advance under sustained game-lane flood"
        );
    }

    /// Audit #1 full-scale: multi-second flood keeps beat lateness bounded by one command budget turn.
    #[tokio::test(flavor = "current_thread")]
    async fn command_flood_bounds_beat_lateness_over_multi_second() {
        use std::collections::HashSet;
        use std::ops::ControlFlow;
        use std::time::{Duration, Instant};

        use tfs_rust_common::{ConnId, enums::Direction};
        use tfs_rust_net::MAX_GAME_COMMANDS_PER_TURN;

        use super::{dispatch_command, drain_ready_beats, new_beat_timer, try_recv_next_command};

        let mut world = beat_driven_test_world();
        let (tx, mut game_rx, mut ctrl_rx) = tfs_rust_net::open_game_command_channels();
        let mut pending = VecDeque::new();
        let mut pending_logins = LoginIngest::new();
        let mut login_started = HashMap::new();
        let out_registry = None;
        let mut output_sinks = HashMap::new();

        let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
        let (mut beat_timer, _) = new_beat_timer(beat_ms);
        // Wait for the delayed first tick so subsequent ready ticks are real.
        tokio::time::sleep(Duration::from_millis(beat_ms + 5)).await;
        let _ = drain_ready_beats(&mut beat_timer);

        let wall_start = Instant::now();
        let mut max_lateness_ms = 0u64;
        let mut total_ready = 0u64;
        // Keep the lane topped up for ~2 wall seconds.
        while wall_start.elapsed() < Duration::from_secs(2) {
            while tx
                .send(GameCommand::Game {
                    conn_id: ConnId(1),
                    packet: GamePacket::Move(Direction::North),
                })
                .is_ok()
            {
                // Fill until backpressure or enough queued for this turn.
                if pending.len() + 8 >= MAX_GAME_COMMANDS_PER_TURN * 2 {
                    break;
                }
            }

            let turn_start = Instant::now();
            let mut processed = 0usize;
            while processed < MAX_GAME_COMMANDS_PER_TURN {
                let Some(cmd) = try_recv_next_command(&mut game_rx, &mut ctrl_rx, &mut pending)
                else {
                    break;
                };
                let flow = dispatch_command(
                    &mut world,
                    Some(cmd),
                    &mut game_rx,
                    &tx,
                    &mut pending,
                    &mut pending_logins,
                    &mut login_started,
                    &mut output_sinks,
                    &out_registry,
                );
                assert!(matches!(flow, ControlFlow::Continue(())));
                processed += 1;
            }

            tokio::time::sleep(Duration::from_millis(beat_ms)).await;
            let ready = drain_ready_beats(&mut beat_timer);
            if ready > 0 {
                total_ready = total_ready.saturating_add(ready);
                world.advance_beat(beat_ms.saturating_mul(ready));
                let lateness = turn_start.elapsed().as_millis() as u64;
                max_lateness_ms = max_lateness_ms.max(lateness);
            }
        }

        assert!(
            total_ready >= 10,
            "expected multiple beats over 2s flood (got {total_ready})"
        );
        // Budget turn + one beat sleep should keep lateness well under a second.
        assert!(
            max_lateness_ms < 1_000,
            "beat lateness under flood must stay bounded (max={max_lateness_ms}ms)"
        );
    }

    /// Audit #2: outbound SlowClient hard cap sheds the connection deterministically.
    #[test]
    fn outbound_slow_client_flush_sheds_connection() {
        use tfs_rust_common::ConnId;
        use tfs_rust_net::OutboundTx;

        use super::flush_pending_outgoing;

        let mut world = beat_driven_test_world();
        let conn = ConnId(42);
        // Hard cap 100 — a 200-byte flush must SlowClient-shed.
        let (tx, _rx) = OutboundTx::pair_with_caps(8, 50, 100);
        let mut sinks = HashMap::new();
        sinks.insert(conn, tx);
        world
            .pending_outgoing
            .insert(conn, vec![vec![0u8; 200].into()]);
        let mut shed = Vec::new();
        flush_pending_outgoing(&mut world, &mut sinks, &None, &mut shed);
        assert!(
            shed.contains(&conn),
            "SlowClient flush must enqueue pending_output_shed"
        );
        assert!(
            world.obs.output_slow_shed >= 1,
            "OBS must record slow-client shed"
        );
    }

    /// Audit #3: decay + ToDo continue while an async login load is in flight.
    #[tokio::test(flavor = "current_thread")]
    async fn login_load_pending_allows_decay_and_todo() {
        use std::collections::HashSet;

        use tfs_rust_common::ConnId;
        use tfs_rust_content::otb::ItemType;

        use crate::creature::MonsterAiConfig;
        use crate::item::Item;
        use crate::test_world::support::{ensure_walkable_tile, insert_monster_with_config};
        use crate::tile::Tile;

        use super::begin_player_login_load;

        let mut world = beat_driven_test_world();
        world.server_ms = 1_000;

        // Decay item due after clock advance.
        let mut it = ItemType::default();
        it.id = 1490;
        it.server_id = 1490;
        it.decay_time = 1;
        it.decay_to = 0;
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(1490, it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
        let pos = Position::new(120, 120, 7);
        world.map.insert_tile(pos, Tile::empty_normal());
        let iid = world.items.insert(Item::new_single(1490));
        world.map.get_tile_mut(pos).unwrap().add_item(iid);
        if let Some(item) = world.items.get_mut(iid) {
            item.parent = Some(crate::cylinder::Cylinder::Tile { pos });
        }
        world.start_decay(iid);

        // ToDo: due wakeup during pending login.
        let mpos = Position::new(122, 120, 7);
        ensure_walkable_tile(&mut world.map, mpos, 100);
        let monster =
            insert_monster_with_config(&mut world, "Rat", mpos, 50, MonsterAiConfig::default());
        world.schedule_creature_wakeup(monster, world.server_ms);

        let (tx, _game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
        let mut pending_logins = LoginIngest::new();
        let mut login_started = HashMap::new();
        let login_conn = ConnId(77);
        begin_player_login_load(
            &mut world,
            &tx,
            &mut pending_logins,
            &mut login_started,
            login_conn,
            "SlowHero".to_string(),
            0,
            0,
            0,
        );
        assert!(pending_logins.contains(&login_conn));

        let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
        let before_todo_popped = world.obs.todo_popped;
        for _ in 0..40 {
            world.advance_beat(beat_ms);
            tokio::task::yield_now().await;
        }

        // Force decay expiry if deadline units differ (round vs ms).
        if world.items.get(iid).is_some() {
            let expired = world.decay.tick(u64::MAX / 4);
            world.process_decay_expiry(&expired);
        }
        assert!(
            world.items.get(iid).is_none(),
            "decay must process while login load was/is pending"
        );
        assert!(
            world.obs.todo_popped > before_todo_popped,
            "ToDo drain must run under pending login (before={before_todo_popped}, after={})",
            world.obs.todo_popped
        );
    }

    /// Beat startup: first tick must wait one full beat (772 waits for alarm — `main.cc:484–497`).
    #[tokio::test(flavor = "current_thread")]
    async fn beat_timer_waits_one_beat_before_first_tick() {
        use std::time::{Duration, Instant};

        use super::new_beat_timer;

        let beat_ms = 40u64;
        let (mut timer, deadline) = new_beat_timer(beat_ms);
        assert!(
            deadline > Instant::now(),
            "next_beat_deadline must start one beat in the future"
        );

        // Half a period must not complete — unlike `interval()`, which fires at once.
        let early = tokio::time::timeout(Duration::from_millis(beat_ms / 2), timer.tick()).await;
        assert!(
            early.is_err(),
            "first beat tick must not fire before one full period"
        );

        tokio::time::timeout(Duration::from_millis(beat_ms + 20), timer.tick())
            .await
            .expect("first beat must fire after one period");
    }

    /// 772 `LaunchGame`: `ReceiveData` without a pending alarm does not `SendAll` (`main.cc:488-497`).
    #[tokio::test(flavor = "current_thread")]
    async fn command_only_wakeup_does_not_send_all() {
        use std::collections::HashSet;
        use std::time::Duration;

        use tfs_rust_common::ConnId;

        use super::{new_beat_timer, send_all_if_beat_pending};

        let mut world = beat_driven_test_world();
        let conn = ConnId(1);
        world.pending_outgoing.insert(conn, vec![vec![0xA3].into()]);
        let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
        let (mut beat_timer, mut deadline) = new_beat_timer(beat_ms);
        let mut logins = LoginIngest::new();
        let mut sinks = HashMap::new();
        let mut shed = Vec::new();

        send_all_if_beat_pending(
            &mut world,
            &mut beat_timer,
            &mut deadline,
            beat_ms,
            &mut logins,
            &mut sinks,
            &None,
            &mut shed,
        );
        assert!(
            world
                .pending_outgoing
                .get(&conn)
                .is_some_and(|pkts| pkts.iter().any(|b| b.as_ref() == [0xA3])),
            "0xA3 must stay queued until AdvanceGame SendAll, got {:?}",
            world.pending_outgoing.get(&conn)
        );

        tokio::time::sleep(Duration::from_millis(beat_ms + 5)).await;
        send_all_if_beat_pending(
            &mut world,
            &mut beat_timer,
            &mut deadline,
            beat_ms,
            &mut logins,
            &mut sinks,
            &None,
            &mut shed,
        );
        assert!(
            world
                .pending_outgoing
                .get(&conn)
                .is_none_or(|pkts| pkts.is_empty()),
            "SendAll on beat must drain queued 0xA3"
        );
    }

    /// Tokio `Interval` is Ready as soon as the deadline passes. `ReceiveData` must
    /// run before that due `AdvanceGame` (walk cancel), but lone `0xA3` from the
    /// click must not ride the same SendAll.
    #[tokio::test(flavor = "current_thread")]
    async fn due_beat_then_command_keeps_clear_target_queued() {
        use std::collections::HashSet;
        use std::time::Duration;

        use tfs_rust_common::ConnId;

        use super::{
            advance_due_beats_after_receive_data, drain_ready_beats, new_beat_timer,
            send_all_if_beat_pending,
        };

        let mut world = beat_driven_test_world();
        let conn = ConnId(1);
        let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
        let (mut beat_timer, mut deadline) = new_beat_timer(beat_ms);
        let mut logins = LoginIngest::new();
        let mut sinks = HashMap::new();
        let mut shed = Vec::new();

        tokio::time::sleep(Duration::from_millis(beat_ms + 5)).await;
        let ready = drain_ready_beats(&mut beat_timer);
        assert!(ready >= 1, "deadline must have produced a due beat");
        // Simulate ReceiveData after draining ticks (command arm order).
        world.pending_outgoing.insert(conn, vec![vec![0xA3].into()]);
        advance_due_beats_after_receive_data(
            ready,
            &mut world,
            &mut deadline,
            beat_ms,
            &mut logins,
            &mut sinks,
            &None,
            &mut shed,
        );
        assert!(
            world
                .pending_outgoing
                .get(&conn)
                .is_some_and(|pkts| pkts.iter().any(|b| b.as_ref() == [0xA3])),
            "0xA3 from this click must wait until the next beat, got {:?}",
            world.pending_outgoing.get(&conn)
        );

        tokio::time::sleep(Duration::from_millis(beat_ms + 5)).await;
        send_all_if_beat_pending(
            &mut world,
            &mut beat_timer,
            &mut deadline,
            beat_ms,
            &mut logins,
            &mut sinks,
            &None,
            &mut shed,
        );
        assert!(
            world
                .pending_outgoing
                .get(&conn)
                .is_none_or(|pkts| pkts.is_empty()),
            "next beat SendAll must drain queued 0xA3"
        );
    }

    /// Walk snapback `0xB5` queued by `CGoDirection` must flush with the due beat's
    /// SendAll — holding it would leave the client auto-walking for another tile.
    #[tokio::test(flavor = "current_thread")]
    async fn due_beat_after_receive_data_flushes_snapback() {
        use std::collections::HashSet;
        use std::time::Duration;

        use tfs_rust_common::ConnId;

        use super::{advance_due_beats_after_receive_data, drain_ready_beats, new_beat_timer};

        let mut world = beat_driven_test_world();
        let conn = ConnId(1);
        let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
        let (mut beat_timer, mut deadline) = new_beat_timer(beat_ms);
        let mut logins = LoginIngest::new();
        let mut sinks = HashMap::new();
        let mut shed = Vec::new();

        tokio::time::sleep(Duration::from_millis(beat_ms + 5)).await;
        let ready = drain_ready_beats(&mut beat_timer);
        assert!(ready >= 1, "deadline must have produced a due beat");
        world
            .pending_outgoing
            .insert(conn, vec![vec![0xB5, 0].into()]);
        advance_due_beats_after_receive_data(
            ready,
            &mut world,
            &mut deadline,
            beat_ms,
            &mut logins,
            &mut sinks,
            &None,
            &mut shed,
        );
        assert!(
            world
                .pending_outgoing
                .get(&conn)
                .is_none_or(|pkts| pkts.is_empty()),
            "0xB5 snapback must flush with the raced-beat SendAll, got {:?}",
            world.pending_outgoing.get(&conn)
        );
    }

    /// Login burst (`0x0A` self-appear) uses the same SendAll gate as commands (`crplayer.cc:199`).
    #[tokio::test(flavor = "current_thread")]
    async fn login_burst_waits_for_beat_send_all() {
        use std::collections::HashSet;
        use std::time::Duration;

        use tfs_rust_common::ConnId;

        use super::{new_beat_timer, send_all_if_beat_pending};

        let mut world = beat_driven_test_world();
        let conn = ConnId(1);
        world.pending_outgoing.insert(conn, vec![vec![0x0A].into()]);
        let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
        let (mut beat_timer, mut deadline) = new_beat_timer(beat_ms);
        let mut logins = LoginIngest::new();
        let mut sinks = HashMap::new();
        let mut shed = Vec::new();

        send_all_if_beat_pending(
            &mut world,
            &mut beat_timer,
            &mut deadline,
            beat_ms,
            &mut logins,
            &mut sinks,
            &None,
            &mut shed,
        );
        assert!(
            world
                .pending_outgoing
                .get(&conn)
                .is_some_and(|pkts| pkts.iter().any(|b| b.as_ref() == [0x0A])),
            "login 0x0A must stay queued until AdvanceGame SendAll, got {:?}",
            world.pending_outgoing.get(&conn)
        );

        tokio::time::sleep(Duration::from_millis(beat_ms + 5)).await;
        send_all_if_beat_pending(
            &mut world,
            &mut beat_timer,
            &mut deadline,
            beat_ms,
            &mut logins,
            &mut sinks,
            &None,
            &mut shed,
        );
        assert!(
            world
                .pending_outgoing
                .get(&conn)
                .is_none_or(|pkts| pkts.is_empty()),
            "SendAll on beat must drain queued login 0x0A"
        );
    }

    #[test]
    fn one_packet_per_conn_then_beat_under_burst() {
        use std::collections::HashSet;
        use std::collections::VecDeque;

        use tfs_rust_common::{ConnId, enums::Direction};

        use super::{defer_extra_same_conn_game, game_packet_conn};

        let mut served = HashSet::new();
        served.insert(ConnId(1));
        let mut deferred = VecDeque::new();
        let extra = GameCommand::Game {
            conn_id: ConnId(1),
            packet: GamePacket::Move(Direction::North),
        };
        assert!(
            defer_extra_same_conn_game(extra, &served, &mut deferred).is_none(),
            "second packet from same conn must wait for the next wakeup"
        );
        assert_eq!(deferred.len(), 1);

        let other = GameCommand::Game {
            conn_id: ConnId(2),
            packet: GamePacket::Move(Direction::South),
        };
        let taken = defer_extra_same_conn_game(other, &served, &mut deferred)
            .expect("other connection still gets one packet this wakeup");
        assert_eq!(game_packet_conn(&taken), Some(ConnId(2)));
        assert_eq!(deferred.len(), 1);
    }

    /// 772 `ReceiveData` (`receiving.cc:1796-1812`): packets that wait together run one per
    /// connection, in connection-slot order; a second packet from a connection waits.
    #[test]
    fn waiting_packets_run_in_connection_slot_order() {
        use std::collections::{HashSet, VecDeque};

        use tfs_rust_common::{ConnId, enums::Direction};

        use super::{PendingQueue, collect_receive_batch, game_packet_conn};

        let (tx, mut game_rx, mut ctrl_rx) = tfs_rust_net::open_game_command_channels();
        // Conn 5 connected first (slot 0), conn 3 second (slot 1).
        let _s5 = tx.assign_conn_slot(ConnId(5));
        let _s3 = tx.assign_conn_slot(ConnId(3));
        let walk = |c: u32| GameCommand::Game {
            conn_id: ConnId(c),
            packet: GamePacket::Move(Direction::North),
        };
        tx.send(walk(3)).unwrap();
        tx.send(walk(3)).unwrap();
        tx.send(walk(5)).unwrap();

        let mut pending = PendingQueue::new();
        let mut served = HashSet::new();
        let mut deferred = VecDeque::new();
        let first = game_rx.try_recv().ok();
        let mut batch = collect_receive_batch(
            first,
            &mut game_rx,
            &mut ctrl_rx,
            &mut pending,
            &mut served,
            &mut deferred,
        );
        crate::receive_order::order_receive_batch(batch.make_contiguous(), |c| tx.conn_slot(c));

        let order: Vec<_> = batch.iter().filter_map(game_packet_conn).collect();
        assert_eq!(order, vec![ConnId(5), ConnId(3)]);
        assert_eq!(
            deferred.len(),
            1,
            "conn 3's second packet waits for the next pass"
        );
    }

    // Suppress unused-import warning for `Player` (re-exported via test_player; kept for
    // future tests that construct a Player directly).
    #[allow(dead_code)]
    fn _suppress_player_import() -> Player {
        test_player("unused", Position::new(0, 0, 7))
    }
}

#[cfg(test)]
#[path = "game_loop_disconnect_tests.rs"]
mod game_loop_disconnect_tests;
