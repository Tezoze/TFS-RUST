//! TFS 1.4.2 walking (1:1 targets in this repo’s `src/` tree):
//!
//! - `Game::playerMove` / `playerAutoWalk` / `playerStopAutoWalk` — `game.cpp` (~1880, ~2075, ~2087).
//! - `Creature::startAutoWalk`, `addEventWalk`, `onWalk`, `getNextStep`, `getEventStepTicks`,
//!   `getWalkDelay`, `getStepDuration` — `creature.cpp` (~200–322, ~1485–1547).
//! - `Player::onWalk(Direction&)` (`nextAction` / `getStepDuration(dir)` **before** move) — `player.cpp` (~1339–1343).
//! - `Creature::onCreatureMove` (`lastStep` / `lastStepCost`) — `creature.cpp` (~485–499).
//! - `Map::moveCreature` (facing from dx/dy) — `map.cpp` (~295–306).
//! - `Game::checkCreatureWalk` — `game.cpp` (~3773–3779).
//!
//! **Partial:** cardinal **floor change** after a failed flat `MovePossible` (`cract.cc` ~415–431);
//! `queryDestination` chaining (`game.cpp` ~863–880), full PZ / `Tile::queryAdd`, Lua — not ported.
//!
//! **Timing:** `get_walk_delay` uses `last_step_ground_speed` (**destination** tile of the completed step,
//! OTCv8 / TFS `getWalkDelay`). When `walk_delay <= 0`, `get_event_step_ticks` uses the **current** tile for
//! the *next* step. Wall `Instant::now()` samples (C++ `OTSYS_TIME()`).
//! `NotifyGo` (`cract.cc:1472`, `:1586–1595`) multiplies destination waypoints by 3 on a same-floor
//! diagonal, then ceils `(Waypoints * 1000) / GetSpeed()` to the beat. A floor change stays ×1.
//! 1098 players use the log-speed formula with that same waypoint scale.
//! `next_walk_check` stores the **logical** deadline. Initial arms from a new move use `walk_sched_base`;
//! reschedules after a step match C++ `addEventWalk` by anchoring to `Instant::now()` at reschedule time
//! (`tasks/walk-audit.md` Issue 3).
//!
//! **Scheduling:** every client version schedules steps through the 772 ToDo queue
//! (`schedule_creature_wakeup` + `next_wakeup`, see [`crate::todo_engine`]).
//!
//! Speed/timing: [`walk_timing`]. Tile traversal: [`walk_tile`].

use std::sync::Arc;
use std::time::Instant;
use tfs_rust_common::ItemTypeId;

use slotmap::Key;
use tfs_rust_common::Position;
use tfs_rust_common::enums::{ConditionType, Direction};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_net::map_description::{
    TileContent, notify_go_replaces_view, send_move_creature_player_fill,
    send_move_creature_spectator, send_notify_go_fill,
};
use tfs_rust_net::outgoing_extra::send_text_message_simple;

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::login_out::{
    MapDescribeCtx, creature_omitted_from_other_clients, creature_wire_id, map_tile_content_into,
};
use crate::return_value::ReturnValue;
use crate::script_events::creature_arg;
use crate::tile::{CreatureStackIndex, CreatureStackSnapshot, creature_stack_pos_for_viewer};
use tfs_rust_common::ConnId;
use tfs_rust_common::script_event::{CallbackKind, EventArg};

/// C++ `cylinder.h` — `Tile::queryAdd` / `internalMoveCreature` flags.
pub(crate) const FLAG_NOLIMIT: u32 = 1 << 0;
pub(crate) const FLAG_IGNOREBLOCKITEM: u32 = 1 << 1;
const FLAG_IGNOREBLOCKCREATURE: u32 = 1 << 2;
const FLAG_PATHFINDING: u32 = 1 << 4;
const FLAG_IGNOREFIELDDAMAGE: u32 = 1 << 5;

/// Pathfinding query flags — `Map::canWalkTo` (`map.cpp` ~638).
///
/// Does NOT include `FLAG_IGNOREFIELDDAMAGE` — the 772 `MovePossible(Execute=false)`
/// (`crmain.cc:893`) blocks on `AVOID` (magic fields) during pathfinding. Actual walk
/// execution (line ~1713) passes `FLAG_IGNOREFIELDDAMAGE` directly so the player can
/// walk through fields but takes damage, matching `MovePossible(Execute=true)` which
/// skips the `AVOID` check.
pub(crate) const PATHFIND_WALK_FLAGS: u32 = FLAG_PATHFINDING;

/// Self-move / segment `oldStackPos` for the moving creature's own connection.
fn self_move_stack_pos(world: &GameWorld, cid: CreatureId, body: &crate::tile::TileBody) -> i32 {
    let snap = CreatureStackSnapshot {
        creatures: body.creatures().to_vec(),
        ground_present: body.ground.is_some(),
        bottom_down_count: cip_bottom_down_count(world, body),
        top_item_count: body.top_items().len(),
    };
    let (stack_772, stack_otc) = stack_indexes_for_snapshot(world, &snap, cid);
    stack_for_viewer(world, &stack_772, &stack_otc, cid)
}

/// Count `down_items` that are Cip `PRIORITY_BOTTOM` (fields / pools).
fn cip_bottom_down_count(world: &GameWorld, body: &crate::tile::TileBody) -> usize {
    body.down_items()
        .iter()
        .filter(|&&id| {
            world
                .items
                .get(id)
                .and_then(|it| world.items_db.items.get(&it.item_type))
                .is_some_and(|t| t.is_cip_priority_bottom())
        })
        .count()
}

/// Origin-tile chain captured before `MoveObject` (`GetObjectRNum` / `operate.cc:1422`).
pub(crate) fn capture_creature_stack_snapshot(
    world: &GameWorld,
    pos: Position,
) -> CreatureStackSnapshot {
    world.map.get_tile(pos).map_or_default(|t| {
        let body = t.body();
        CreatureStackSnapshot {
            creatures: body.creatures().to_vec(),
            ground_present: body.ground.is_some(),
            bottom_down_count: cip_bottom_down_count(world, body),
            top_item_count: body.top_items().len(),
        }
    })
}

fn occupies_shared_map_slot(world: &GameWorld, cid: CreatureId) -> bool {
    world.creatures.get(cid).is_some_and(|k| {
        !creature_omitted_from_other_clients(k, world.codec.caps().monster_invis_removes_from_tile)
    })
}

/// One 772 index and one OTC index. Hidden bodies above the target are
/// `own_client_only` on both (same creature walk, different item prefix).
pub(crate) fn stack_indexes_for_snapshot(
    world: &GameWorld,
    snap: &CreatureStackSnapshot,
    target: CreatureId,
) -> (CreatureStackIndex, CreatureStackIndex) {
    let stack_772 = creature_stack_pos_for_viewer(
        snap.ground_present,
        snap.bottom_down_count + snap.top_item_count,
        &snap.creatures,
        target,
        |c| occupies_shared_map_slot(world, c),
    );
    let stack_otc = creature_stack_pos_for_viewer(
        snap.ground_present,
        snap.top_item_count,
        &snap.creatures,
        target,
        |c| occupies_shared_map_slot(world, c),
    );
    (stack_772, stack_otc)
}

/// Encode `0x6D` once per stack index. Later viewers with that index share the allocation.
fn shared_move_packet(
    cache: &mut Vec<(i32, Arc<[u8]>)>,
    stack: i32,
    encode: impl FnOnce() -> Option<Arc<[u8]>>,
) -> Option<Arc<[u8]>> {
    if let Some((_, pkt)) = cache.iter().find(|(s, _)| *s == stack) {
        return Some(Arc::clone(pkt));
    }
    let pkt = encode()?;
    cache.push((stack, Arc::clone(&pkt)));
    Some(pkt)
}

pub(crate) fn stack_for_viewer(
    world: &GameWorld,
    stack_772: &CreatureStackIndex,
    stack_otc: &CreatureStackIndex,
    viewer: CreatureId,
) -> i32 {
    let idx = if world.uses_cip_map_order(viewer) {
        stack_772
    } else {
        stack_otc
    };
    if idx.shared < 0 {
        return -1;
    }
    // Hidden bodies above the target are off normal clients. The hidden
    // creature's own client still has that one body. Access clients also keep
    // every ghost (`creature_hidden_from_map`).
    let access = world.player_is_access_player(viewer);
    let mut extra = 0i32;
    for &hidden in &idx.own_client_only {
        if hidden == viewer {
            extra += 1;
            continue;
        }
        if access
            && world.creatures.get(hidden).is_some_and(
                |k| matches!(k, crate::creature::CreatureKind::Player(p) if p.ghost_mode),
            )
        {
            extra += 1;
        }
    }
    idx.shared + extra
}

fn stack_u8_for_turn(stack: i32) -> u8 {
    if (0..10).contains(&stack) {
        stack as u8
    } else {
        10u8
    }
}

/// One movement segment emitted by `internal_move_creature_step`.
/// C++ `map.moveCreature` emits a packet per call; we collect segments and emit afterwards.
struct MoveSegment {
    from: Position,
    to: Position,
    old_stack: i32,
    /// C++ `Map::moveCreature`: `teleport = forceTeleport || !ground || !areInRange<1,1,0>`
    teleport: bool,
    /// The `from` field's stack before this move, for the spectators' packets.
    snap: CreatureStackSnapshot,
}

/// Pending chain turn deferred from `internal_move_creature_step` — the direction
/// is set immediately (matching C++ `internalCreatureTurn` state mutation), but the
/// `0x6B` broadcast is deferred until AFTER move packets are emitted in `on_walk`.
/// C++ order: `Map::moveCreature` sends `sendMoveCreature` during the move loop
/// (`map.cpp:316`), THEN `Game::internalMoveCreature` calls `internalCreatureTurn`
/// → `sendCreatureTurn` (`0x6B`) after the loop (`game.cpp:888`). Rust previously
/// emitted `0x6B` inside `internal_move_creature_step` (before move packets in
/// `on_walk`), causing the client to receive `0x6B` for a position it hasn't seen
/// the creature move to yet → "no thing at pos" errors.
struct PendingChainTurn {
    cid: CreatureId,
    dir: Direction,
}

/// What a successful `internal_move_creature_step` leaves for its caller to send and tell.
struct CreatureStep {
    /// One per C++ `Map::moveCreature` call; each needs its own move packet.
    segments: Vec<MoveSegment>,
    /// A direction change after the chain (`game.cpp:882-891`). Its `0x6B` goes out after the
    /// move packets (`map.cpp:316` before `game.cpp:888`).
    pending_turn: Option<PendingChainTurn>,
    /// Where each `Move` of the step started. Once the step's collision events have run, the
    /// caller passes it to [`GameWorld::tell_creatures_of_step`].
    told_from: Vec<Position>,
}

/// C++ `Position::areInRange<1,1,0>` — dx<=1, dy<=1, dz==0.
pub(crate) fn are_in_range_1_1_0(a: Position, b: Position) -> bool {
    let dx = (i32::from(a.x) - i32::from(b.x)).unsigned_abs();
    let dy = (i32::from(a.y) - i32::from(b.y)).unsigned_abs();
    let dz = (i32::from(a.z) - i32::from(b.z)).unsigned_abs();
    dx <= 1 && dy <= 1 && dz == 0
}

/// 772 `NotifyGo` adjacent condition: `DistanceX <= 1 && DistanceY <= 1 && DistanceZ <= 1`
/// (`cract.cc:1421`). 772 uses `SendFloors` (0xBE/0xBF) + `SendRow` (0x65-0x68) for
/// adjacent z-changes — an incremental floor update. Only `DistanceZ > 1` (or dx/dy > 1)
/// triggers `SendFullScreen` (0x64). 1098 uses `areInRange<1,1,0>` (dz==0) — z-changes
/// are always teleports (full screen 0x64). See `docs/772_FLOOR_CHANGE_DESYNC.md`.
fn are_in_range_1_1_1(a: Position, b: Position) -> bool {
    let dx = (i32::from(a.x) - i32::from(b.x)).unsigned_abs();
    let dy = (i32::from(a.y) - i32::from(b.y)).unsigned_abs();
    let dz = (i32::from(a.z) - i32::from(b.z)).unsigned_abs();
    dx <= 1 && dy <= 1 && dz <= 1
}

/// Era- and client-aware teleport range check.
///
/// - **1098** (`move_creature_self_packet == true`): TVP `areInRange<1,1,0>` — `dz == 0`
///   required, so any z-change is a teleport (full-screen `0x64`).
/// - **772 real client** (`!otclient`): decompile `NotifyGo` adjacent condition —
///   `DistanceZ <= 1` uses incremental `SendFloors`/`SendRow`; only `dz > 1` (or
///   dx/dy > 1) is a teleport.
/// - **772 OTClient** (`otclient`): TVP contract — OTClient tracks the local player
///   as a tile creature and cannot reconcile the decompile's incremental floor/row
///   stream, so it gets the same `dz == 0` rule as 1098 (z-changes → `0x64`).
///   See `docs/772_FLOOR_CHANGE_CLIENT_TARGETS.md` §6.
///
/// `otclient` is the connection's OTClient flag (`Player::is_otclient`); the dispatch
/// site owns the policy decision and threads the bool in here rather than reaching
/// into world state from a free function.
fn is_adjacent_move(
    codec: &tfs_rust_net::codec::Codec,
    otclient: bool,
    a: Position,
    b: Position,
) -> bool {
    if codec.caps().move_creature_self_packet {
        // 1098: `areInRange<1,1,0>` — z-changes are teleports.
        are_in_range_1_1_0(a, b)
    } else if otclient {
        // 772 OTClient: TVP contract — z-changes are teleports (full-screen 0x64).
        are_in_range_1_1_0(a, b)
    } else {
        // 772 real client: `NotifyGo` adjacent condition — `DistanceZ <= 1` uses
        // SendFloors/SendRow.
        are_in_range_1_1_1(a, b)
    }
}

mod box_climb_740;
mod floor_rules;
pub(crate) mod walk_tile;
mod walk_timing;

#[cfg(test)]
mod elevation_climb_tests;

use walk_tile::{
    tile_query_add_monster, tile_query_add_npc, tile_query_add_player, try_player_elevation_climb,
};
#[cfg(test)]
pub(crate) use walk_timing::get_step_duration_ms_with_direction;
pub(crate) use walk_timing::{
    WalkSpeedRole, get_step_duration_ms_with_waypoint_cost, notify_go_waypoint_cost,
    wire_step_speed,
};
use walk_timing::{
    get_event_step_ticks, last_step_cost_for_move, peek_next_walk_direction, walk_timing_speed_kind,
};

#[inline]
pub(crate) fn is_diagonal(direction: Direction) -> bool {
    matches!(
        direction,
        Direction::NorthEast | Direction::NorthWest | Direction::SouthEast | Direction::SouthWest
    )
}

/// 772 `GoExec` throws `MOVENOTPOSSIBLE` for a blocked walk (`cract.cc:434`).
/// TFS `queryAdd` may return `NotEnoughRoom` (`NOROOM`); remap only on this walk-step
/// path so item-move `queryAdd` NOROOM is unchanged. PZ/house throws pass through.
fn remap_walk_step_err(ret: ReturnValue) -> ReturnValue {
    match ret {
        ReturnValue::NotEnoughRoom => ReturnValue::NotPossible,
        other => other,
    }
}

fn has_drunk_condition(base: &crate::creature::CreatureBase) -> bool {
    // `TimerValue() > 0`: in the second after the last level is gone the timer is still
    // listed, but nobody staggers.
    base.drunkenness > 0
        || base
            .active_conditions
            .iter()
            .any(|c| c.ctype == ConditionType::Drunk && c.skill_timer().cycle > 0)
}

/// 772 drunk stagger — `cract.cc:392-413`: `DrunkLevel = Skills[SKILL_DRUNKEN]->TimerValue()`,
/// `StaggerChance = max(7 - DrunkLevel, 1)`, `rand() % StaggerChance == 0` → random cardinal.
///
/// `DrunkLevel` maps to `base.drunkenness` (772 `TSkill::TimerValue` / Cycle from beer
/// stack or spell Power). The `Get() == 0` suppression check is the dwarven-ring path.
/// Returns `Some(dir)` when the step should be replaced with a random cardinal stagger.
fn try_drunk_walk_direction(
    world: &GameWorld,
    base: &crate::creature::CreatureBase,
) -> Option<Direction> {
    if !has_drunk_condition(base) {
        return None;
    }
    let drunk_level = base.drunkenness as i32;
    let stagger_chance = (7 - drunk_level).max(1) as u32;
    let _trace = crate::sim_glibc_rand::sim_rng_trace_site("drunk_stagger");
    if world.parity_rand_mod(stagger_chance) != 0 {
        return None;
    }
    // The original binary maps `rand() % 4` to east, west, south, north (bin/game
    // `TCreature::Go`); fusion32 maps it to north, east, south, west.
    Some(match world.parity_rand_mod(4) {
        0 => Direction::East,
        1 => Direction::West,
        2 => Direction::South,
        _ => Direction::North,
    })
}

pub(crate) fn ground_speed_for_tile_body(
    body: &crate::tile::TileBody,
    items_db: &ItemDatabase,
) -> u32 {
    let Some(gid) = body.ground else {
        return 150;
    };
    items_db.ground_speed_for_item(gid)
}

/// TFS `Position::getDirectionTo` — cardinal/diagonal direction between two positions.
/// C++ ref: src/position.h getDirectionTo
pub(crate) fn direction_from_positions(from: Position, to: Position) -> Direction {
    let dx = i32::from(to.x) - i32::from(from.x);
    let dy = i32::from(to.y) - i32::from(from.y);
    match (dx.signum(), dy.signum()) {
        (0, -1) => Direction::North,
        (0, 1) => Direction::South,
        (1, 0) => Direction::East,
        (-1, 0) => Direction::West,
        (1, -1) => Direction::NorthEast,
        (-1, -1) => Direction::NorthWest,
        (1, 1) => Direction::SouthEast,
        (-1, 1) => Direction::SouthWest,
        _ => Direction::South, // fallback
    }
}

/// TFS `Game::internalTeleport` for players — `game.cpp` ~1784–1804.
///
/// `push_movement` maps to `Map::moveCreature(..., forceTeleport = !pushMove)` (`map.cpp` ~255–262).
/// Adjacent push shows a walk animation; otherwise (or when `push_movement` is false) the
/// client gets the teleport remove + map-description blink. Domain: `creature:teleportTo`
/// (`luascript.cpp` `luaCreatureTeleportTo`) — doors.lua quest/level doors use `true`.
pub(crate) fn internal_teleport_player(
    world: &mut GameWorld,
    conn_id: ConnId,
    cid: CreatureId,
    new_pos: Position,
    push_movement: bool,
) -> Result<(), ReturnValue> {
    let old_pos = match world.creatures.get(cid) {
        Some(k) => k.position(),
        None => return Err(ReturnValue::NotPossible),
    };
    if old_pos == new_pos {
        return Ok(());
    }
    let Some(to_tile) = world.map.get_tile(new_pos) else {
        return Err(ReturnValue::NotPossible);
    };
    if tile_query_add_player(world, to_tile, cid, FLAG_NOLIMIT).is_err() {
        return Err(ReturnValue::NotPossible);
    }

    let old_stack = world
        .map
        .get_tile(old_pos)
        .map(|t| self_move_stack_pos(world, cid, t.body()))
        .filter(|s| *s >= 0)
        .unwrap_or(1);
    let old_snap = capture_creature_stack_snapshot(world, old_pos);

    // C++ `Map::moveCreature`: `teleport = forceTeleport || !ground || !areInRange<1,1,0>`.
    let has_ground = to_tile.body().ground.is_some();
    let teleport = !push_movement || !has_ground || !are_in_range_1_1_0(old_pos, new_pos);

    if !teleport && let Some(k) = world.creatures.get_mut(cid) {
        set_direction_from_step(old_pos, new_pos, k);
    }

    world.move_creature_on_map(cid, old_pos, new_pos);

    if teleport {
        world.emit_teleport_move_packet(cid, conn_id, old_pos, new_pos, old_stack);
        // Self is excluded from spectator fan-out (`viewer == mover`).
        world.broadcast_spectator_move(cid, old_pos, new_pos, &old_snap);
        // Every `Move` of a creature ends in `NotifyGo` (`operate.c` `Move`): a jump that
        // changes x and y on one floor delays the next step like a diagonal one.
        let dir = direction_from_positions(old_pos, new_pos);
        world.apply_notify_go_after_relocate(cid, old_pos, new_pos, dir, false);
    } else {
        // Walk animation path — same self-packet routing as `on_walk`.
        let is_772 = !world.codec.caps().move_creature_self_packet;
        let is_otclient = world
            .creatures
            .get(cid)
            .is_some_and(|k| matches!(k, CreatureKind::Player(p) if p.is_otclient()));
        if is_772 && !is_otclient {
            world.emit_notify_go(cid, conn_id, old_pos, new_pos, old_stack);
        } else {
            world.emit_move_packet(cid, conn_id, old_pos, new_pos, old_stack);
        }
        let step_dir = direction_from_positions(old_pos, new_pos);
        world.apply_notify_go_after_relocate(cid, old_pos, new_pos, step_dir, false);
        world.reschedule_wakeup_for_earliest_walk(cid);
    }
    // 772 `operate.cc` Move: CollisionEvent fires AFTER NotifyCreature (self move
    // packet, emitted above) and BEFORE NotifyAllCreatures (spectator broadcast
    // below).  See `on_walk` path for the full rationale.
    world.flush_pending_creature_step_events();
    if !teleport {
        world.broadcast_spectator_move(cid, old_pos, new_pos, &old_snap);
    }
    // `NotifyGo` player tail once spectators saw the move (`cract.cc:1528-1572`): a trade
    // partner gets the move before "Trade cancelled.", as in 7.72.
    world.check_player_reach_after_move(cid);
    Ok(())
}

/// TFS `Tile::queryAdd` dispatch for creatures (`tile.cpp` ~484–628).
pub(crate) fn tile_query_add_creature(
    world: &GameWorld,
    tile: &crate::tile::Tile,
    mover: CreatureId,
    flags: u32,
) -> Result<(), ReturnValue> {
    match world.creatures.get(mover) {
        Some(CreatureKind::Player(_)) => tile_query_add_player(world, tile, mover, flags),
        Some(CreatureKind::Monster(_)) => tile_query_add_monster(world, tile, mover, flags),
        Some(CreatureKind::Npc(_)) => tile_query_add_npc(world, tile, mover, flags),
        None => Err(ReturnValue::NotPossible),
    }
}

fn set_direction_from_step(old_pos: Position, new_pos: Position, creature: &mut CreatureKind) {
    let teleport = old_pos.z != new_pos.z
        || (i32::from(old_pos.x) - i32::from(new_pos.x)).abs() > 1
        || (i32::from(old_pos.y) - i32::from(new_pos.y)).abs() > 1;
    if teleport {
        return;
    }
    let mut d = None;
    if old_pos.y > new_pos.y {
        d = Some(Direction::North);
    } else if old_pos.y < new_pos.y {
        d = Some(Direction::South);
    }
    if old_pos.x < new_pos.x {
        d = Some(Direction::East);
    } else if old_pos.x > new_pos.x {
        d = Some(Direction::West);
    }
    if let Some(dir) = d {
        creature.base_mut().direction = dir;
    }
}

/// 772 `NotifyTurn` facing update for KickCreature (`cract.cc:1566–1581`) — state only.
///
/// `NotifyTurn` compares x and y only, on any floor and at any distance, so a creature
/// pushed up or down a floor still turns toward the push.
pub(crate) fn set_direction_from_step_for_kick(
    old_pos: Position,
    new_pos: Position,
    creature: &mut CreatureKind,
) {
    let dir = if new_pos.x > old_pos.x {
        Direction::East
    } else if new_pos.x < old_pos.x {
        Direction::West
    } else if new_pos.y < old_pos.y {
        Direction::North
    } else if new_pos.y > old_pos.y {
        Direction::South
    } else {
        return;
    };
    creature.base_mut().direction = dir;
}

/// TFS `Game::internalCreatureTurn` (`game.cpp` ~3703–3721).
///
/// Sets the creature's direction **and** broadcasts a `0x6B` creature-turn packet to every
/// player-spectator that can see the position.  No-op when direction is already equal
/// (mirrors the C++ `if (creature->getDirection() == dir) return false;` guard).
///
/// Called exclusively from the post-`queryDestination` chain step in
/// `internal_move_creature_step` — post-`queryDestination` chain turn (`game.cpp` ~882–891).
/// Broadcast creature turn (`0x6B`) — used by walk chain and monster look-at-target.
pub(crate) fn creature_turn_with_broadcast(world: &mut GameWorld, cid: CreatureId, dir: Direction) {
    internal_creature_turn_with_broadcast(world, cid, dir);
}

/// 7.72 `TCreature::Rotate(int)` (`cract.cc:447-450`): set the direction and announce
/// it, even when it does not change.
pub(crate) fn creature_rotate_announce(world: &mut GameWorld, cid: CreatureId, dir: Direction) {
    match world.creatures.get_mut(cid) {
        Some(k) => k.base_mut().direction = dir,
        None => return,
    }
    internal_creature_turn_broadcast_only(world, cid, dir);
}

fn internal_creature_turn_with_broadcast(world: &mut GameWorld, cid: CreatureId, dir: Direction) {
    // Guard: no-op when direction unchanged — matches C++ early-return.
    let old_dir = match world.creatures.get(cid) {
        Some(k) => k.base().direction,
        None => return,
    };
    if old_dir == dir {
        return;
    }

    // Mutate direction in creature state.
    if let Some(k) = world.creatures.get_mut(cid) {
        k.base_mut().direction = dir;
    }

    internal_creature_turn_broadcast_only(world, cid, dir);
}

/// Emit the `0x6B` turn broadcast WITHOUT mutating direction state. Used by
/// `on_walk` to emit the deferred chain turn AFTER move packets — the direction
/// was already set in `internal_move_creature_step` (matching C++ state mutation
/// order); this only sends the wire packet.
fn internal_creature_turn_broadcast_only(world: &mut GameWorld, cid: CreatureId, dir: Direction) {
    // Gather wire id, position, stack position (needed for the 0x6B wire format).
    let (wire_id, pos) = match world.creatures.get(cid) {
        Some(k) => (creature_wire_id(cid, k), k.position()),
        None => return,
    };
    let snap = capture_creature_stack_snapshot(world, pos);
    let (stack_772, stack_otc) = stack_indexes_for_snapshot(world, &snap, cid);

    // Broadcast `0x6B` to ALL spectators (inc. the mover) that can see the position.
    // C++ `map.getSpectators(spectators, pos, true, true)` → players only.
    // Grid-based fan-out (audit #4) — `spectator_conns_via_grid` applies `can_see_position`.
    let spectators: Vec<ConnId> = world.spectator_conns_via_grid(pos);

    for conn in spectators {
        let Some(&viewer) = world.sessions.conn_to_creature.get(&conn) else {
            continue;
        };
        if !world.viewer_has_creature_on_client(viewer, cid) {
            continue;
        }
        if !world.is_creature_fully_sent_to_conn(conn, wire_id) {
            continue;
        }
        let stack_u8 = stack_u8_for_turn(stack_for_viewer(world, &stack_772, &stack_otc, viewer));
        let packet = world
            .codec
            .encode_creature_turn(wire_id, stack_u8, pos, dir as u8, false)
            .into_bytes();
        world.enqueue_outgoing(conn, packet);
    }
}

impl GameWorld {
    /// O(1) reverse lookup via `creature_to_conn` (audit #4). Replaces the previous
    /// O(players) linear scan of `conn_to_creature`.
    pub(crate) fn conn_for_creature(&self, cid: CreatureId) -> Option<ConnId> {
        self.sessions.creature_to_conn.get(&cid).copied()
    }

    /// TFS `Game::playerMove` (`game.cpp` ~1880–1895).
    ///
    /// **772** (`receiving.cc:120-199` `CGoDirection`, `cract.cc:1050-1107` `ToDoGo`/`ToDoStart`):
    /// `ToDoClear()` → `SendSnapback` if pending → `TDGo(dir)` → `ToDoStart()`. Every new move
    /// clears pending execution and reschedules from scratch via the unified ToDo engine.
    pub fn player_move_request(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        direction: Direction,
        now: Instant,
    ) {
        // TFS `Game::playerMove` clears pending walk-action (`game.cpp` ~1893).
        self.clear_player_walk_action(cid);
        let Some(p) = self.creatures.player(cid) else {
            return;
        };
        if p.base.movement_blocked {
            self.enqueue_outgoing(
                conn_id,
                self.codec
                    .encode_cancel_walk(p.base.direction as u8)
                    .into_bytes(),
            );
            return;
        }

        // 772 unified ToDo path — `CGoDirection` (`receiving.cc:120-199`).
        let push = self.take_push_kept_by_walk(cid);
        self.player_todo_clear_with_snapback(conn_id, cid);
        self.keep_push(push);
        let cur_pos = self.creatures.get(cid).map(|k| k.position());
        if let (Some(CreatureKind::Player(pl)), Some(pos)) = (self.creatures.get_mut(cid), cur_pos)
        {
            pl.last_activity = now;
            pl.base.walk_queue.push_back(direction);
            // C++ `TDGo` stores absolute coordinates (`receiving.cc:189-192`); Rust stores
            // `Direction`s. Track the absolute destination alongside so `on_walk` can verify
            // adjacency after a mid-walk push (audit #4 — `cract.cc:386-389`).
            pl.base.walk_destinations.push_back(pos.offset(direction));
        }
        // `ToDoGo` → `ToDoStart` (`cract.cc:1050-1107`, `:991-1024`).
        let _ = self.enqueue_creature_go(cid);
        if self.todo_start_go_delay(cid, true) {
            self.schedule_immediate_todo_wakeup(cid);
        }
    }

    /// TFS `Game::playerAutoWalk` (`game.cpp` ~2075–2084).
    ///
    /// **772** (`receiving.cc:120-199` `CGoPath`, `cract.cc:1050-1107`): `ToDoClear()` →
    /// `SendSnapback` if pending → enqueue N `TDGo` entries (one per step) → single `ToDoStart()`.
    /// Same clear-and-restart pattern as `playerMove`, via the unified ToDo engine.
    pub fn player_auto_walk_path(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        path: Vec<Direction>,
        now: Instant,
    ) {
        let Some(p) = self.creatures.player(cid) else {
            return;
        };
        if p.base.movement_blocked {
            self.enqueue_outgoing(
                conn_id,
                self.codec
                    .encode_cancel_walk(p.base.direction as u8)
                    .into_bytes(),
            );
            return;
        }

        // 772 unified ToDo path — `CGoPath` (`receiving.cc:120-199`).
        let push = self.take_push_kept_by_walk(cid);
        self.player_todo_clear_with_snapback(conn_id, cid);
        self.keep_push(push);
        // No valid step: `ToDoStart` on an empty list does nothing (`cract.cc:1061-1062`).
        if path.is_empty() {
            return;
        }
        let cur_pos = self.creatures.get(cid).map(|k| k.position());
        if let (Some(CreatureKind::Player(pl)), Some(pos)) = (self.creatures.get_mut(cid), cur_pos)
        {
            pl.last_activity = now;
            // C++ `CGoPath` accumulates absolute coordinates from `Player->posx/y/z`
            // (`receiving.cc:141-160`); Rust stores `Direction`s. Track the absolute
            // destination of each step alongside so `on_walk` can verify adjacency after a
            // mid-walk push (audit #4 — `cract.cc:386-389`).
            //
            // `path` is in reverse execution order (packet parser `.rev()`), and
            // `walk_queue` uses `push_back` + `pop_back` (LIFO), so `pop_back` yields the
            // first-to-execute step. Accumulate destinations in execution order (rev of
            // `path`) and `push_front` so `pop_back` on both queues stays in sync.
            for d in &path {
                pl.base.walk_queue.push_back(*d);
            }
            let mut acc = pos;
            for d in path.iter().rev() {
                acc = acc.offset(*d);
                pl.base.walk_destinations.push_front(acc);
            }
        }
        // `CGoPath` builds N entries then a single `ToDoStart` — one `Go` action drains the
        // whole `walk_queue` via `finish_creature_todo_execute` re-arm (`cract.cc:1050-1107`).
        let _go_enqueued = self.enqueue_creature_go(cid);
        let immediate = self.todo_start_go_delay(cid, true);
        // OTClient auto-walk workaround: record the beat when this walk was armed.
        // OTClient sends `0x69` (StopAutoWalk) 2–200 ms after each `0x64` (AutoWalk) on
        // map-click; the stop is meant for the *previous* walk, not the fresh one.
        // `player_stop_auto_walk` ignores stops that arrive within 400 ms of a fresh arm.
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().last_auto_walk_armed_ms = self.clock.server_ms;
        }
        if immediate {
            self.schedule_immediate_todo_wakeup(cid);
        }
    }

    /// 7.72 `CRotate` (`receiving.cc:213-231`): `ToDoRotate(Direction)` then `ToDoStart`.
    ///
    /// The turn is queued, not run at once. `ToDoAdd` clears a locked list first, so a turn
    /// during a walk drops the rest of the walk with a snapback (`cract.cc:1042-1051`). The
    /// queued `TDRotate` runs on the next wakeup (`CalculateDelay` default 0, clamped to 1 by
    /// `ToDoStart`, `cract.cc:1061-1077`) and calls `TCreature::Rotate(int)`, which announces
    /// the direction even when it does not change (`cract.cc:447-450`). A step command that
    /// arrives before that wakeup clears the queued turn (`CGoDirection` `ToDoClear`).
    pub fn player_turn_request(&mut self, cid: CreatureId, dir: Direction, now: Instant) {
        match self.creatures.get_mut(cid) {
            Some(CreatureKind::Player(p)) => p.last_activity = now,
            _ => return,
        }
        // Asked before the turn is queued, so a refused one leaves a walk alone.
        if self
            .run_callback(
                CallbackKind::Turn,
                &[creature_arg(cid), EventArg::int(dir as u8)],
            )
            .refuses()
            || self.creatures.player(cid).is_none()
        {
            return;
        }
        self.creature_todo_add(cid, crate::creature::todo::CreatureAction::Rotate { dir });
        self.todo_start(cid);
    }

    /// TFS `Player::stopWalk` (`player.cpp` ~3398); 772 `CGoStop` → `ToDoStop`
    /// (`receiving.cc:201-211`, `cract.cc:1002-1008`).
    ///
    /// 772 `ToDoStop` (`cract.cc:1002-1008`):
    /// - **Locked** (walk in progress, wakeup armed): set `Stop = true` — the in-flight step
    ///   lands on the next beat, then `Execute` checks `Stop` and does `ToDoClear + SendSnapback`
    ///   (`cract.cc:891-897`, `:797-801`). The client always gets a snapback.
    /// - **Not locked** (no walk): immediate `SendSnapback` (queue is empty, nothing to clear).
    ///
    /// 1098 sets `cancel_next_walk` which is processed in `onWalk`.
    pub fn player_stop_auto_walk(&mut self, cid: CreatureId) {
        // OTClient auto-walk workaround: OTClient sends `0x69` (StopAutoWalk) 2–200 ms
        // after each `0x64` (AutoWalk) on map-click. The stop is meant for the *previous*
        // walk, not the fresh one — `player_auto_walk_path` already cleared the previous
        // walk via `player_todo_clear_with_snapback`. If the new walk was armed within
        // a short window, ignore the stop entirely.
        //
        // The official client never sends that stray stop, and 7.72 `CGoStop` has no such
        // window (`receiving.cc:201-211`), so the skip applies to OTClient connections only.
        let last_armed = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) if p.is_otclient() => p.base.last_auto_walk_armed_ms,
            _ => u64::MAX,
        };
        if last_armed != u64::MAX {
            let since_armed = self.clock.server_ms.saturating_sub(last_armed);
            if since_armed <= 400 {
                return;
            }
        }

        self.drop_kept_push(cid);
        // C++ `LockToDo` is true from `ToDoStart` until `ToDoClear` (`cract.cc:1010-1012`).
        // Rust mirrors that with `todo.locked` for the whole batch (plus wakeup / Go /
        // walk_queue as belt-and-suspenders).
        let walk_in_progress = self.creatures.get(cid).is_some_and(|k| {
            let b = k.base();
            b.todo.locked || b.next_wakeup.is_some() || b.todo.has_go() || !b.walk_queue.is_empty()
        });
        if walk_in_progress {
            // C++ `ToDoStop` locked branch: `this->Stop = true` (`cract.cc:1003-1004`).
            // The in-flight step lands on the next beat; `finish_creature_todo_execute`
            // checks `todo_stop` and does `ToDoClear + SendSnapback` (`cract.cc:891-897`).
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().todo.todo_stop = true;
            }
        } else {
            // C++ `ToDoStop` not-locked branch: immediate `SendSnapback` (`cract.cc:1005-1006`).
            // Queue is empty; `creature_todo_clear` is a harmless no-op that also resets flags.
            if let Some(conn) = self.conn_for_creature(cid) {
                let dir_byte = self
                    .creatures
                    .get(cid)
                    .map_or(0, |k| k.base().direction as u8);
                self.enqueue_encoded(conn, self.codec.encode_cancel_walk(dir_byte));
            }
            self.creature_todo_clear(cid);
        }
    }

    /// 1098 self-move (`ProtocolGame::sendMoveCreature`, `creature == player`, non-teleport).
    /// 772 self-moves use [`Self::emit_notify_go`] instead.
    fn emit_move_packet(
        &mut self,
        cid: CreatureId,
        conn_id: ConnId,
        old_pos: Position,
        new_pos: Position,
        old_stack: i32,
    ) {
        let Some(p) = self.creatures.player(cid) else {
            return;
        };
        let with_description = p.item_with_description();
        let guid = p.guid;

        let mut known = self.take_known_creatures_for_send(conn_id);
        self.reconcile_known_creatures_for_send(conn_id, &mut known);
        let Some(ctx) = MapDescribeCtx::from_world(self, cid, new_pos) else {
            self.commit_known_creatures_after_send(conn_id, &known);
            return;
        };
        let packet = {
            let mut get_tile = |tx: i32, ty: i32, tz: i32, out: &mut TileContent| -> bool {
                map_tile_content_into(self, &ctx, tx, ty, tz, out)
            };
            let mut can_see = |id: u32| self.can_see_creature_for_known_set(cid, id);
            send_move_creature_player_fill(
                &self.codec,
                old_pos,
                new_pos,
                old_stack,
                guid.get(),
                &mut get_tile,
                &mut known,
                &mut can_see,
                with_description,
            )
            .into_bytes()
        };
        self.commit_known_creatures_after_send(conn_id, &known);
        self.enqueue_outgoing(conn_id, packet);
        let replaced = (i32::from(new_pos.x) - i32::from(old_pos.x)).abs() > 1
            || (i32::from(new_pos.y) - i32::from(old_pos.y)).abs() > 1
            || (i32::from(new_pos.z) - i32::from(old_pos.z)).abs() > 1;
        self.sync_client_bodies_after_viewer_step(conn_id, cid, old_pos, new_pos, replaced);
    }

    /// 772 self-move — decompile `TCreature::NotifyGo` (`cract.cc:1400-1465`).
    ///
    /// Emits a single packet for the **overall** `old_pos → new_pos` move (never per segment):
    /// no `0x6D`/`0x6C` self-packet; adjacent moves stream `SendFloors`/`SendRow`, non-adjacent
    /// moves use `SendFullScreen` (0x64). Fixes the combined diagonal+z stair desync (§16.3):
    /// walking perpendicular onto a stair (e.g. west onto south-facing stairs) leaves a leftover
    /// delta on both axes, which per-segment emission cannot encode as a valid row sequence.
    fn emit_notify_go(
        &mut self,
        cid: CreatureId,
        conn_id: ConnId,
        old_pos: Position,
        new_pos: Position,
        old_stack: i32,
    ) {
        let Some(p) = self.creatures.player(cid) else {
            return;
        };
        let with_description = p.item_with_description();
        let guid = p.guid;

        let mut known = self.take_known_creatures_for_send(conn_id);
        self.reconcile_known_creatures_for_send(conn_id, &mut known);
        let Some(ctx) = MapDescribeCtx::from_world(self, cid, new_pos) else {
            self.commit_known_creatures_after_send(conn_id, &known);
            return;
        };
        let packet = {
            let mut get_tile = |tx: i32, ty: i32, tz: i32, out: &mut TileContent| -> bool {
                map_tile_content_into(self, &ctx, tx, ty, tz, out)
            };
            let mut can_see = |id: u32| self.can_see_creature_for_known_set(cid, id);
            send_notify_go_fill(
                &self.codec,
                old_pos,
                new_pos,
                old_stack,
                guid.get(),
                &mut get_tile,
                &mut known,
                &mut can_see,
                with_description,
            )
            .into_bytes()
        };
        self.commit_known_creatures_after_send(conn_id, &known);
        self.enqueue_outgoing(conn_id, packet);
        let replaced = notify_go_replaces_view(&self.codec, old_pos, new_pos, old_stack);
        self.sync_client_bodies_after_viewer_step(conn_id, cid, old_pos, new_pos, replaced);
    }

    /// C++ `sendCreatureMove` teleport path: `sendRemoveTileCreature` + `sendMapDescription`.
    /// Used for queryDestination chain steps where `areInRange` fails (>1 tile or, for 1098, any z-change).
    ///
    /// TVP (`protocolgame.cpp:1768-1790`): for self-teleport, sends `sendRemoveTileCreature`
    /// UNLESS `newPos.z == 8 && oldPos.z == 7` (surface→underground skips remove), then
    /// `sendMapDescription(newPos)` (0x64). Both eras use the same logic. §6 experiment
    /// confirmed the self-packet and remove are required for both clients.
    fn emit_teleport_move_packet(
        &mut self,
        cid: CreatureId,
        conn_id: ConnId,
        old_pos: Position,
        new_pos: Position,
        old_stack: i32,
    ) {
        let Some(p) = self.creatures.player(cid) else {
            return;
        };
        let with_description = p.item_with_description();

        // 1) sendRemoveTileCreature — TVP: skip when leaving surface (oldPos.z == 7)
        // in either direction OR going down to underground (newPos.z == 8).
        // `protocolgame.cpp:1770`: `if (newPos.z != 8 && oldPos.z != 7)` — send remove
        // only when BOTH conditions hold; skip when EITHER is false.
        let skip_remove = old_pos.z == 7 || new_pos.z == 8;
        if !skip_remove {
            let remove_pkt = if (0..10).contains(&old_stack) {
                self.codec
                    .encode_remove_tile_thing(old_pos, old_stack as u8)
                    .into_bytes()
            } else {
                self.codec
                    .encode_remove_tile_creature_by_id(p.guid.get())
                    .into_bytes()
            };
            // 772/8.0 have no by-id remove: nothing to send at index >= 10
            // (`protocolgame.cpp:2428-2432` `RemoveTileThing`).
            if !remove_pkt.is_empty() {
                self.enqueue_outgoing(conn_id, remove_pkt);
            }
        }

        // 2) sendMapDescription(newPos)
        let mut known = self.take_known_creatures_for_send(conn_id);
        self.reconcile_known_creatures_for_send(conn_id, &mut known);
        let Some(ctx) = MapDescribeCtx::from_world(self, cid, new_pos) else {
            self.commit_known_creatures_after_send(conn_id, &known);
            return;
        };
        let map_pkt = crate::map_point::encode_fullscreen(self, &ctx, &mut known, with_description);
        self.commit_known_creatures_after_send(conn_id, &known);
        self.enqueue_outgoing(conn_id, map_pkt);
        self.replace_client_bodies_with_viewport(conn_id, cid);
    }

    /// C++ `::Move` → `NotifyTurn` + `NotifyGo` (`operate.cc:1407–1431`, `cract.cc:1400–1564`).
    ///
    /// Shared by normal `on_walk` steps and `KickCreature` forced relocate. Locks
    /// `EarliestWalkTime` from the **destination** tile's BANK WAYPOINTS (`NotifyGo`).
    /// When `apply_notify_turn` is true (kick path), also sets facing (`NotifyTurn`).
    /// Walk steps pass `false` — direction was already set in `internal_move_creature_step`
    /// (including post-`queryDestination` chain turns) and must not be overwritten.
    pub(crate) fn apply_notify_go_after_relocate(
        &mut self,
        cid: CreatureId,
        old_pos: Position,
        new_pos: Position,
        _step_dir: Direction,
        apply_notify_turn: bool,
    ) {
        // `NotifyTurn` — state only; C++ does not broadcast `0x6B` here (`cract.cc:1566–1581`).
        if apply_notify_turn && let Some(k) = self.creatures.get_mut(cid) {
            set_direction_from_step(old_pos, new_pos, k);
        }

        let gs_dest = self.map.get_tile(new_pos).map_or(150, |t| {
            ground_speed_for_tile_body(t.body(), self.items_db.as_ref())
        });
        // `DiagonalMove` needs both axes and the same Z (`cract.cc:1472`). The queued
        // direction ignores Z, so a diagonal stair must not wait ×3.
        let waypoint_cost = notify_go_waypoint_cost(old_pos, new_pos);
        let notify_go_ms = self.creatures.get(cid).map_or(0, |k| {
            get_step_duration_ms_with_waypoint_cost(
                k,
                k.base(),
                waypoint_cost,
                gs_dest,
                &self.mechanics,
            )
        });
        if let Some(k) = self.creatures.get_mut(cid) {
            let base = k.base_mut();
            base.last_step = Some(Instant::now());
            base.last_step_cost = last_step_cost_for_move(old_pos, new_pos);
            base.last_step_ground_speed = gs_dest;
            base.last_step_server_ms = Some(self.clock.server_ms);
            if notify_go_ms > 0 {
                let new_earliest = self
                    .clock
                    .server_ms
                    .saturating_add(notify_go_ms.max(1) as u64);
                base.earliest_walk_server_ms = new_earliest;
            }
        }
    }

    /// Self `oldStackPos` at `pos` for relocate packets (`Tile::getClientIndexOfCreature`).
    /// C++ ref: `map.cpp` ~292–301 (captured before `moveCreature` removes the body).
    pub(crate) fn creature_self_stack_at(&self, cid: CreatureId, pos: Position) -> i32 {
        self.map
            .get_tile(pos)
            .map(|t| self_move_stack_pos(self, cid, t.body()))
            .filter(|s| *s >= 0)
            .unwrap_or(1)
    }

    /// TFS `Game::internalMoveCreature` `queryDestination` while-loop (`game.cpp` ~863–880).
    ///
    /// Chains `Tile::queryDestination` (`tile.cpp` ~735–830) up to `MAP_MAX_LAYERS` (16).
    /// Each hop that yields a different tile calls `move_creature_on_map`. Used by push/kick
    /// so the creature is downstairs before spectator packets (walk already has this loop
    /// inside `internal_move_creature_step`).
    pub(crate) fn apply_query_destination_chain(
        &mut self,
        cid: CreatureId,
        landed: Position,
    ) -> Position {
        const MAP_MAX_LAYERS: usize = 16;
        let mut pos = landed;
        for _ in 0..MAP_MAX_LAYERS {
            // 7.72 `MoveTopRel` per type, else TFS flags (`floor_rules.rs`).
            let Some((new_pos, _extra)) = self.floor_change_step(pos, true) else {
                break;
            };
            if new_pos == pos {
                break;
            }
            self.move_creature_on_map(cid, pos, new_pos);
            pos = new_pos;
        }
        pos
    }

    /// Self-view packets after a forced relocate (push onto a hole, Lua `teleportTo` walk arm).
    ///
    /// Mirrors `on_walk` / `internal_teleport_player` walk routing: 772 real client
    /// `NotifyGo` (`cract.cc:1400–1465`); otherwise `sendMoveCreature` teleport vs adjacent
    /// (`protocolgame.cpp` ~1766–1829). No-op when there is no connection or `old_pos == new_pos`.
    pub(crate) fn emit_player_relocate_self_packets(
        &mut self,
        cid: CreatureId,
        old_pos: Position,
        new_pos: Position,
        old_stack: i32,
    ) {
        if old_pos == new_pos {
            return;
        }
        let Some(conn) = self.conn_for_creature(cid) else {
            return;
        };
        let is_772 = !self.codec.caps().move_creature_self_packet;
        let otclient = self
            .creatures
            .get(cid)
            .is_some_and(|k| matches!(k, CreatureKind::Player(p) if p.is_otclient()));
        if is_772 && !otclient {
            self.emit_notify_go(cid, conn, old_pos, new_pos, old_stack);
        } else if !is_adjacent_move(&self.codec, otclient, old_pos, new_pos) {
            self.emit_teleport_move_packet(cid, conn, old_pos, new_pos, old_stack);
        } else {
            self.emit_move_packet(cid, conn, old_pos, new_pos, old_stack);
        }
    }

    /// After KickCreature `NotifyGo`, push any armed wakeup out to `EarliestWalkTime`.
    ///
    /// A pre-kick `next_wakeup` can fire a `Go` before the client finishes the push
    /// `0x6D` animation (OTC `getStepDuration` from dest ground speed). Premature steps
    /// look like dashes/skips. C++ `CalculateDelay(TDGo)` waits on `EarliestWalkTime`
    /// (`cract.cc:918–923`); this keeps the heap in sync when kick extends that time.
    pub(crate) fn reschedule_wakeup_for_earliest_walk(&mut self, cid: CreatureId) {
        let earliest = self
            .creatures
            .get(cid)
            .map_or(0, |k| k.base().earliest_walk_server_ms);
        if earliest <= self.clock.server_ms {
            return;
        }
        let armed = self
            .creatures
            .get(cid)
            .and_then(|k| k.base().next_wakeup)
            .unwrap_or(0);
        // Only bump when a wakeup is already armed for sooner than the new walk lock,
        // or when the creature still has walk/todo work that will need a wake.
        let has_work = self.creatures.get(cid).is_some_and(|k| {
            let b = k.base();
            !b.walk_queue.is_empty() || !b.todo.is_empty()
        });
        if !has_work && armed == 0 {
            return;
        }
        if armed != 0 && armed >= earliest {
            return;
        }
        self.schedule_creature_wakeup(cid, earliest);
    }

    /// `ProtocolGame::sendMoveCreature` for other clients (`protocolgame.cpp` ~2872–2893).
    pub(crate) fn broadcast_spectator_move(
        &mut self,
        mover: CreatureId,
        old_pos: Position,
        new_pos: Position,
        old_stack: &CreatureStackSnapshot,
    ) {
        if self.flushing_step_creature == Some(mover) {
            // Nested `doRelocate`/`teleportTo` during StepIn: spectators still have
            // this creature on the *walk origin*. A 0x6D from the land tile is
            // stock 772 `bug0000017` (`Communication.cpp:1879`). Outer walk/kick
            // broadcasts origin → live after flush.
            return;
        }
        let wire_id = match self.creatures.get(mover) {
            Some(k) => creature_wire_id(mover, k),
            None => return,
        };

        // C++ spectator branch: remove+add on teleport or surface→underground (7→8+).
        let surface_to_underground = old_pos.z == 7 && new_pos.z >= 8;
        let z_changed = old_pos.z != new_pos.z;
        // 7.72 `SendMoveCreature` sends `0x6D` for every move seen on both ends.
        let plain_move_underground = self.codec.version() == tfs_rust_common::ProtocolVersion::V772;

        // Grid-based fan-out (audit #4): collect spectators from both old and new
        // position viewports, union + dedup, then apply per-viewer can_see checks.
        // C++ `Map::getSpectators` collects the union of old+new spectator sets
        // (`map.cpp` ~264–323).
        let mut spectator_conns = std::mem::take(&mut self.scratch.conn_ids);
        let mut grid_players = std::mem::take(&mut self.scratch.grid_players);
        spectator_conns.clear();
        self.append_spectator_conns(old_pos, &mut grid_players, &mut spectator_conns);
        self.append_spectator_conns(new_pos, &mut grid_players, &mut spectator_conns);
        spectator_conns.sort_by_key(|c| c.0);
        spectator_conns.dedup();
        let spectators: Vec<(ConnId, CreatureId)> = spectator_conns
            .iter()
            .copied()
            .filter_map(|conn| {
                let viewer = *self.sessions.conn_to_creature.get(&conn)?;
                if viewer == mover {
                    return None;
                }
                Some((conn, viewer))
            })
            .collect();
        // Nested sends must not see an empty scratch. Keep the larger buffer.
        Self::restore_larger_scratch(&mut self.scratch.conn_ids, spectator_conns);
        Self::restore_larger_scratch(&mut self.scratch.grid_players, grid_players);

        // Pre-move snapshot (`GetObjectRNum` before `MoveObject`, `operate.cc:1422`).
        // One 772 index (BOTTOM + tops) and one OTC index (tops only). Hidden bodies
        // above the mover occupy a slot only on that hidden creature's own client.
        let (stack_772, stack_otc) = stack_indexes_for_snapshot(self, old_stack, mover);

        // First pass: per-viewer visibility only (`&self`). Non-access clients
        // never have a ghost (`map.cpp` `canSeeCreature` → stackpos -1). Access
        // clients do, and must get `0x6D`.
        let viewer_data: Vec<(ConnId, CreatureId, i32, bool, bool)> = spectators
            .into_iter()
            .filter_map(|(conn, viewer)| {
                // Ghosts stay on access clients. Invisible players stay off every
                // other client. 772 invisible monsters stay on the tile (empty
                // outfit). `can_see_creature` alone would `0x6D` an invisible
                // player onto the next object.
                if !self.viewer_has_creature_on_client(viewer, mover) {
                    return None;
                }
                let viewer_stack = stack_for_viewer(self, &stack_772, &stack_otc, viewer);
                let can_see_old = self.can_see_position(viewer, old_pos);
                let can_see_new = self.can_see_position(viewer, new_pos);
                Some((conn, viewer, viewer_stack, can_see_old, can_see_new))
            })
            .collect();

        // Second pass: send packets (`&mut self` borrows).
        // One `0x6D` allocation per distinct stack index. 772 vs OTC, and a hidden
        // body on that body's own client, still get their own bytes.
        let mut shared_move: Vec<(i32, Arc<[u8]>)> = Vec::new();
        for (conn, viewer, viewer_stack, can_see_old, can_see_new) in viewer_data {
            if can_see_old && can_see_new {
                // The client map-shift drops a column without `0x6C`. Viewport
                // math still says the body is visible, but the tile is empty.
                // `0x6D` then asserts `bug0000017`. Place it with `0x6A` instead.
                if !self.creature_is_on_client(conn, wire_id)
                    && self.send_creature_appear_to_conn(conn, viewer, mover, new_pos)
                {
                    continue;
                }
                // Surface→underground still needs remove+appear (TVP `protocolgame.cpp:1831`).
                // For same-viewport adjacent moves — including KickCreature — ALWAYS send
                // `0x6D`. TVP's `oldStackPos >= 10` branch used remove+`sendAddCreature`,
                // which has **no** OTClient `allowAppearWalk` → creature teleports (looks
                // like a skip). Prefer `0x6D` with `0xFFFF+creature_id` fallback when the
                // stack index is out of `0..9` (`send_move_creature_spectator`); that path
                // still runs `allowAppearWalk` and uses the dest-tile ground-speed formula.
                // Real 772 client: `sending.cc` `SendMoveCreature` treats
                // `OrigIndex >= 10` as not visible at origin and sends only
                // `SendAddField` (`0x6A`) at the destination — never `0xFFFF`.
                // The real 8.0 client has no by-id form either: 8.0 sends a remove
                // (nothing at index >= 10) and `sendAddCreature` (`protocolgame.cpp:2061-2063`),
                // the same `0x6A`. OTClient and 1098 keep the `0xFFFF + id` form below.
                let real_772_client = !self.codec.caps().move_creature_self_packet
                    && !self
                        .creatures
                        .get(viewer)
                        .is_some_and(|k| matches!(k, CreatureKind::Player(p) if p.is_otclient()));
                if real_772_client && !(0..10).contains(&viewer_stack) {
                    self.send_creature_appear_to_conn(conn, viewer, mover, new_pos);
                } else if z_changed && surface_to_underground && !plain_move_underground {
                    self.send_creature_remove_to_conn(conn, mover, old_pos, viewer_stack);
                    self.send_creature_appear_to_conn(conn, viewer, mover, new_pos);
                } else if let Some(pkt) = shared_move_packet(&mut shared_move, viewer_stack, || {
                    send_move_creature_spectator(
                        &self.codec,
                        old_pos,
                        new_pos,
                        viewer_stack,
                        wire_id,
                    )
                    .map(|m| Arc::<[u8]>::from(m.into_bytes()))
                }) {
                    self.enqueue_outgoing(conn, pkt);
                }
            } else if can_see_old {
                self.send_creature_remove_to_conn(conn, mover, old_pos, viewer_stack);
            } else if can_see_new {
                self.send_creature_appear_to_conn(conn, viewer, mover, new_pos);
            }
        }
    }

    /// After synchronous `checkCreatureWalk` when `addEventWalk`'s initial `ticks == 1` and
    /// `first_step` is true — set `next_walk_check` from **post-`on_walk`** timing (`getEventStepTicks(false)`).
    ///
    /// C++ uses the **same** pre-sync `ticks` for `scheduler.addEvent(ticks)` (`creature.cpp` ~311–321),
    /// which is always `1` on that branch and adds an extra 1ms poll before the real walk delay elapses
    /// (`tasks/walk-smoothness-audit` Bug 1 / 8). Recomputing after `last_step` is set tightens rhythm.
    /// C++ `addEventWalk()` after the sync `ticks == 1` path — delay is from **now** when the callback runs
    /// (`creature.cpp`), not from the pre-`on_walk` logical instant.
    fn schedule_walk_followup_deadline(&mut self, cid: CreatureId) {
        let wall_now = Instant::now();
        let (pos, timing_speed) = {
            let Some(k) = self.creatures.get(cid) else {
                return;
            };
            (
                k.position(),
                walk_timing_speed_kind(k, k.base(), &self.mechanics),
            )
        };
        if timing_speed <= 0 {
            return;
        }
        if self
            .creatures
            .get(cid)
            .is_some_and(|k| !k.base().walk_timer_idle())
        {
            return;
        }
        let ground_speed = self.map.get_tile(pos).map_or(150, |t| {
            ground_speed_for_tile_body(t.body(), self.items_db.as_ref())
        });
        let server_ms_opt = Some(self.clock.server_ms);
        let ticks = {
            let Some(k) = self.creatures.get(cid) else {
                return;
            };
            get_event_step_ticks(
                k,
                k.base(),
                false,
                ground_speed,
                peek_next_walk_direction(k.base()),
                wall_now,
                &self.mechanics,
                server_ms_opt,
            )
        };
        if ticks <= 0 {
            return;
        }
        let delay_ms = ticks.max(1) as u64;
        self.schedule_creature_wakeup(cid, self.clock.server_ms.saturating_add(delay_ms));
    }

    /// Queue one step and arm the walk timer (monster/NPC AI and tests).
    // Parity helper for monster/NPC AI; currently exercised by tests. Retained ahead of caller.
    #[allow(dead_code)]
    pub(crate) fn creature_queue_walk_step(&mut self, cid: CreatureId, direction: Direction) {
        if let Some(k) = self.creatures.get_mut(cid) {
            let pos = k.base().position;
            let base = k.base_mut();
            base.walk_queue.clear();
            base.walk_destinations.clear();
            base.walk_queue.push_back(direction);
            base.walk_destinations.push_back(pos.offset(direction));
        }
        self.add_event_walk(cid, true);
    }

    /// TFS `Creature::startAutoWalk` + `addEventWalk` — all creature kinds (`creature.cpp` ~274–297).
    pub(crate) fn creature_start_auto_walk(&mut self, cid: CreatureId) {
        // Every version uses the 7.72 corpus walk scheduling; the TFS-only 1098 path is gone.
        self.add_event_walk(cid, true);
    }

    /// TFS `Creature::addEventWalk` (`creature.cpp` ~299–322).
    ///
    /// Phase 5: the 1098 `scheduling_base` anchor (for the `Instant`-based initial timer) is gone;
    /// both eras schedule via `schedule_creature_wakeup` on the logical `server_ms` clock.
    fn add_event_walk(&mut self, cid: CreatureId, first_step: bool) {
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().cancel_next_walk = false;
        }
        let (pos, timing_speed) = {
            let Some(k) = self.creatures.get(cid) else {
                return;
            };
            (
                k.position(),
                walk_timing_speed_kind(k, k.base(), &self.mechanics),
            )
        };
        if timing_speed <= 0 {
            return;
        }
        if self
            .creatures
            .get(cid)
            .is_some_and(|k| !k.base().walk_timer_idle())
        {
            return;
        }

        let wall_now = Instant::now();
        let server_ms_opt = Some(self.clock.server_ms);

        let ground_speed = self.map.get_tile(pos).map_or(150, |t| {
            ground_speed_for_tile_body(t.body(), self.items_db.as_ref())
        });

        let ticks = {
            let Some(k) = self.creatures.get(cid) else {
                return;
            };
            get_event_step_ticks(
                k,
                k.base(),
                first_step,
                ground_speed,
                peek_next_walk_direction(k.base()),
                wall_now,
                &self.mechanics,
                server_ms_opt,
            )
        };

        if ticks <= 0 {
            return;
        }

        if ticks == 1 {
            self.check_creature_walk_from_add_event_walk(cid, wall_now);
            if first_step {
                self.schedule_walk_followup_deadline(cid);
            } else {
                self.schedule_creature_wakeup(cid, self.clock.server_ms.saturating_add(1));
            }
            return;
        }

        let delay_ms = ticks.max(1) as u64;
        let execution_time = self.clock.server_ms.saturating_add(delay_ms);
        self.schedule_creature_wakeup(cid, execution_time);
    }

    pub(crate) fn stop_event_walk(&mut self, cid: CreatureId) {
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().next_wakeup = None;
        }
    }

    /// Same as the old `check_creature_walk`, but the walk was **not** triggered by a prior
    /// `next_walk_check` (sync branch inside `add_event_walk` when `ticks == 1`). Matches
    /// `eventWalk == 0` at `onWalk` exit in C++.
    ///
    /// Phase 5: the 1098 `check_creature_walk` (wake from `next_walk_check` deadline) is deleted —
    /// both eras schedule steps via the ToDo queue. This sync entry point remains for the
    /// `ticks == 1` fast path inside `add_event_walk`.
    fn check_creature_walk_from_add_event_walk(&mut self, cid: CreatureId, now: Instant) {
        let runnable = self
            .creatures
            .get(cid)
            .is_some_and(|k| k.base().health > 0 && !k.base().is_dead);
        if !runnable {
            return;
        }

        self.on_walk(cid, false, now, None);
        self.cleanup();
    }

    /// 772 `Execute` catch — `cract.cc:870-889`: on a rejected step (`NOTACCESSIBLE` /
    /// `MOVENOTPOSSIBLE` / etc.), send `SendResult` + `SendSnapback` (player), clear the
    /// ToDo/walk queue (`ToDoClear`), and request an idle stimulus (`ToDoYield`).
    ///
    /// Shared by the adjacency-abort path (audit #4 — `cract.cc:386-389` `NOTACCESSIBLE`)
    /// and the `internal_move_creature_step` `Err` path.
    ///
    /// **Snapback parity note (S3):** C++ splits the snapback across `SendResult` (sends
    /// it unconditionally for `MOVENOTPOSSIBLE`, `sending.cc:353-355`) and the `Execute`
    /// catch's explicit snapback (gated on `SnapbackNecessary` for non-exempt results like
    /// `NOTACCESSIBLE`). Both `NOTACCESSIBLE` and `MOVENOTPOSSIBLE` map to
    /// `ReturnValue::NotPossible` here, so they can't be distinguished. Always sending the
    /// snapback is the safer divergence: an extra snapback for `NOTACCESSIBLE` without
    /// remaining Gos is harmless (client resyncs to same position), while gating on
    /// `SnapbackNecessary` would risk **missing** the unconditional snapback for
    /// `MOVENOTPOSSIBLE` (client desync). The extra-snapback case only arises on a
    /// mid-walk push (adjacency fail) with no remaining steps — rare and harmless.
    pub(crate) fn on_walk_step_rejected(&mut self, cid: CreatureId, ret: ReturnValue) {
        self.on_walk_step_rejected_snapback(cid, ret, true);
    }

    /// `Go` adjacency abort: 7.72 throws `NOTACCESSIBLE` (`cract.cc:386-389`), which
    /// `SendResult` does not snap back for (`sending.cc:354`). The `Execute` catch then
    /// snaps back only when `SnapbackNecessary` (`cract.cc:871,880-886`): a later `TDGo`
    /// was cleared, or `Stop` was set.
    fn on_walk_step_not_accessible(&mut self, cid: CreatureId) {
        let necessary = self.creatures.get(cid).is_some_and(|k| {
            let b = k.base();
            !b.walk_queue.is_empty()
        });
        self.on_walk_step_rejected_snapback(cid, ReturnValue::NotPossible, necessary);
    }

    fn on_walk_step_rejected_snapback(
        &mut self,
        cid: CreatureId,
        ret: ReturnValue,
        snapback: bool,
    ) {
        if let Some(conn) = self.conn_for_creature(cid) {
            let d = self
                .creatures
                .get(cid)
                .map_or(Direction::North, |k| k.base().direction);
            let msg = ret.description();
            crate::analytics::security::note_refusal(self, conn);
            self.enqueue_outgoing(
                conn,
                send_text_message_simple(self.codec.failure_message_type(), msg).into_bytes(),
            );
            if snapback {
                self.enqueue_outgoing(conn, self.codec.encode_cancel_walk(d as u8).into_bytes());
            }
        }
        // TFS `Creature::onWalk` — `listWalkDir` is **not** cleared on failed move; step was already
        // popped in `getNextStep` (`src/creature.cpp` ~205–213).
        // 772: `ToDoClear` + `ToDoYield` on blocked step (`cract.cc:870-889`).
        // Phase 1.3: widened from monster-only to all creatures on the unified
        // ToDo path (players + monsters). `ToDoClear` is unconditional — clears
        // the whole queue regardless of attack state (`cract.cc:871`).
        if self.creature_uses_todo_execute(cid) {
            // C++ `Execute` catch: `SnapbackNecessary = ToDoClear() || Stop`
            // (`cract.cc:871`). The snapback above already fired for players.
            // `ToDoClear` resets `Stop`; the yield follows either way.
            let is_monster = self
                .creatures
                .get(cid)
                .is_some_and(|k| matches!(k, CreatureKind::Monster(_)));
            if let Some(k) = self.creatures.get_mut(cid) {
                let base = k.base_mut();
                base.walk_queue.clear();
                base.walk_destinations.clear();
                base.has_follow_path = false;
                // `force_update_follow_path` is a **monster chase-repath** flag
                // (`crnonpl.cc` `IdleStimulus` repath). C++ `Execute` catch
                // (`cract.cc:870-889`) only calls `ToDoClear + ToDoYield` — it does
                // NOT set any follow-path flag. Setting it for players strands them:
                // `finish_creature_todo_execute` clears `walk_queue` on every
                // subsequent step, and `monster_idle_stimulus` (the only clearer)
                // is a no-op for players. Only set it for monsters that may need
                // to repath toward a follow/attack target.
                if is_monster {
                    base.force_update_follow_path = true;
                }
                base.todo.queue.clear();
                base.todo.locked = false;
                base.todo.todo_stop = false;
            }
            // `ToDoYield`: a `TDWait` in a running list, which a stop can still end. A drunk
            // creature that staggered into a wall loses its "Hicks!" with the list.
            self.creature_todo_yield(cid);
        } else if let Some(k) = self.creatures.get_mut(cid) {
            // 1098: TFS keeps `listWalkDir` and sets `forceUpdateFollowPath` only
            // when following (`creature.cpp` ~213).
            if k.base().follow_target.is_some() {
                k.base_mut().force_update_follow_path = true;
            }
        }
    }

    /// TFS `Creature::onWalk` (`creature.cpp` ~200–234).
    /// `reschedule_after` = C++ `eventWalk != 0` before the end block — only then does `onWalk` call `addEventWalk()`.
    ///
    /// `fired_deadline`: logical `next_walk_check` that triggered this `on_walk` (scheduler path); used to
    /// chain the next deadline without cumulative timer jitter.
    pub(crate) fn on_walk(
        &mut self,
        cid: CreatureId,
        reschedule_after: bool,
        now: Instant,
        _fired_deadline: Option<Instant>,
    ) {
        let walk_delay = self.creatures.get(cid).map_or(0, |k| {
            // Phase 4: 1098 `get_walk_delay` path deleted — both eras use `EarliestWalkTime`.
            // C++ has a single source of truth: `EarliestWalkTime`, fixed by `NotifyGo`
            // at step-completion and consumed by `CalculateDelay` (`cract.cc:918-923`,
            // `:1515-1525`). Derive the gate from `earliest_walk_server_ms` directly
            // instead of recomputing `completed_step_duration_ms` from **current**
            // speed/conditions (audit #5/#6 — the recomputation applied `last_step_cost
            // = 2` on z-change and re-read speed, both diverging from C++ which fixes
            // the delay at step-completion time).
            let d = k
                .base()
                .earliest_walk_server_ms
                .saturating_sub(self.clock.server_ms) as i64;
            tracing::debug!(
                ?cid,
                earliest_walk_ms = k.base().earliest_walk_server_ms,
                server_ms = self.clock.server_ms,
                walk_delay = d,
                queue_len = k.base().walk_queue.len(),
            );
            d
        });

        let mut stopped_without_reschedule = false;

        if walk_delay <= 0 {
            // Pop the next step direction. For both players and monsters, also pop the
            // parallel `walk_destinations` entry (absolute destination of this step) so the
            // adjacency check below can verify it against the current position (audit #4,
            // `cract.cc:386-389`). Monsters now track absolute destinations too — matching
            // C++ TDGo absolute coordinates — so a mid-step kick displacement is detected
            // on the next `on_walk` and triggers `on_walk_step_rejected` (the decompile's
            // `Go` → `NOTACCESSIBLE` → `ToDoClear + ToDoYield` path, `cract.cc:870-877`).
            let (pop_dir, pop_dest) = if self
                .creatures
                .get(cid)
                .is_some_and(|k| matches!(k, CreatureKind::Monster(_)))
            {
                if self
                    .creatures
                    .get(cid)
                    .is_some_and(|k| !k.base().walk_queue.is_empty())
                {
                    let mut dest = None;
                    let dir = self.creatures.get_mut(cid).and_then(|k| {
                        let base = k.base_mut();
                        let d = base.walk_queue.pop_back();
                        if d.is_some() {
                            dest = base.walk_destinations.pop_back();
                        }
                        d
                    });
                    (dir, dest)
                } else {
                    (self.monster_next_walk_step(cid, now), None)
                }
            } else {
                let mut dest = None;
                let dir = self.creatures.get_mut(cid).and_then(|k| {
                    let base = k.base_mut();
                    let d = base.walk_queue.pop_back();
                    // Phase 4: both eras pop walk_destinations (772 absolute-destination tracking).
                    if d.is_some() {
                        dest = base.walk_destinations.pop_back();
                    }
                    d
                });
                (dir, dest)
            };

            if let Some(mut dir) = pop_dir {
                tracing::debug!(?cid, ?dir, ?pop_dest, server_ms = self.clock.server_ms,);
                // 772 absolute-destination adjacency check — `cract.cc:386-389`:
                // `Distance = max(abs(OrigX - DestX), abs(OrigY - DestY)); if(Distance > 1 || OrigZ != DestZ) throw NOTACCESSIBLE`.
                // C++ `TDGo` stores absolute coordinates; if the player was pushed mid-walk the
                // stored dest is no longer adjacent → `Execute` catch (`cract.cc:870-889`):
                // `SendResult("Sorry, not possible.")` + `SendSnapback` + `ToDoClear` + `ToDoYield`
                // (audit #4). The check runs before drunk stagger, matching C++ order.
                if let Some(dest) = pop_dest
                    && let Some(cur_pos) = self.creatures.get(cid).map(|k| k.position())
                {
                    let dx = (i32::from(cur_pos.x) - i32::from(dest.x)).unsigned_abs();
                    let dy = (i32::from(cur_pos.y) - i32::from(dest.y)).unsigned_abs();
                    if dx > 1 || dy > 1 || cur_pos.z != dest.z {
                        self.on_walk_step_not_accessible(cid);
                        return;
                    }
                    // 772 `Go(DestX, DestY, DestZ)` moves to the EXACT destination
                    // coordinates from the TDGo entry, not the queued Direction
                    // (`cract.cc:443-446`: `Object Dest = GetMapContainer(DestX, DestY,
                    // DestZ); ::Move(this->ID, this->CrObject, Dest, -1, false, NONE)`).
                    // If the creature was pushed mid-walk, the queued Direction no longer
                    // matches the absolute destination — recompute the step direction from
                    // the current position to the stored destination. Without this, the
                    // 0x6D `new_pos` is wrong: the creature slides in the old direction
                    // from its new (kicked) position, landing on a different tile than the
                    // decompile's `Go` → `::Move` to the exact dest.
                    if cur_pos == dest {
                        // Shoved onto the very tile it was walking to: `MovePossible` finds
                        // that tile taken, by the creature itself, and `Go` throws
                        // `MOVENOTPOSSIBLE` (`cract.c` `Go`).
                        self.on_walk_step_rejected(cid, ReturnValue::NotPossible);
                        return;
                    }
                    dir = direction_from_positions(cur_pos, dest);
                }
                // 772 drunk stagger — `cract.cc:392-413`: on stagger, replace the step direction
                // with a random cardinal, `ToDoClear` + `SendSnapback` (player) + `ToDoTalk("Hicks!")`
                // + `ToDoStart`, then continue with the staggered step.
                let mut drunk_staggered = false;
                if let Some(k) = self.creatures.get(cid)
                    && let Some(new_dir) = try_drunk_walk_direction(self, k.base())
                {
                    dir = new_dir;
                    drunk_staggered = true;
                }
                if drunk_staggered {
                    // `ToDoClear` + `SendSnapback` (player) — `cract.cc:405-407`.
                    let push = self.take_push_kept_by_walk(cid);
                    if let Some(conn) = self.conn_for_creature(cid) {
                        self.player_todo_clear_with_snapback(conn, cid);
                    } else {
                        self.creature_todo_clear(cid);
                    }
                    self.keep_push(push);
                    // `ToDoTalk("Hicks!")` + `ToDoStart()` — `cract.cc:409-411`.
                    let _ = self.enqueue_creature_talk(cid, "Hicks!");
                    self.todo_start_from_action(cid, 1);
                    // The list was re-armed, so `Execute` stops here and the talk runs at
                    // the new wakeup (`cract.cc:784` `NextWakeup > ServerMilliseconds`).
                    if let Some(k) = self.creatures.get_mut(cid) {
                        k.base_mut().todo.catch_break = true;
                    }
                }
                let old_pos = match self.creatures.get(cid) {
                    Some(k) => k.position(),
                    None => return,
                };
                // 772 pre-step kick (`MovePossible(Execute=true)` side-effects). An `EXHAUSTED`
                // outcome (player tile / kick-kill) means the mover does **not** step this beat —
                // `ToDoClear + Wait(1000) + ToDoStart` (`cract.cc:870-877`). F3: the player-tile
                // case clears `Target` (`crnonpl.cc:2236-2238`); the kick-kill case preserves it
                // (`crnonpl.cc:2241-2242`).
                let kick_outcome = if self
                    .creatures
                    .get(cid)
                    .is_some_and(|k| matches!(k, CreatureKind::Monster(_)))
                {
                    self.monster_push_before_step(cid, old_pos.offset(dir))
                } else {
                    crate::monster::push::MonsterKickOutcome::Proceed
                };
                match kick_outcome {
                    crate::monster::push::MonsterKickOutcome::Exhausted => {
                        // Kick-kill: Target preserved (C++ Execute catch + `crnonpl.cc:2241-2242`).
                        self.monster_exhausted_wait(cid, false);
                        return;
                    }
                    crate::monster::push::MonsterKickOutcome::ExhaustedDropTarget => {
                        // Player-tile: Target cleared (C++ `crnonpl.cc:2237`).
                        self.monster_exhausted_wait(cid, true);
                        return;
                    }
                    crate::monster::push::MonsterKickOutcome::Refused => {
                        self.on_walk_step_rejected(cid, ReturnValue::NotPossible);
                        return;
                    }
                    crate::monster::push::MonsterKickOutcome::Proceed => {}
                }
                // Snapshot the old tile before the step removes the mover.
                // `broadcast_spectator_move` uses it for one `GetObjectRNum` (`info.cc:205`),
                // shared by every spectator. Prefix counts are taken here so StepIn
                // cannot change the origin byte (`operate.cc:1422` before `MoveObject`).
                let old_snap = capture_creature_stack_snapshot(self, old_pos);
                let result = self.internal_move_creature_step(cid, dir, now);
                match result {
                    Err(ret) => {
                        tracing::debug!(?cid, ?dir, ?ret, server_ms = self.clock.server_ms,);
                        self.on_walk_step_rejected(cid, ret);
                    }
                    Ok(CreatureStep {
                        segments,
                        pending_turn,
                        told_from,
                    }) => {
                        let new_pos = match self.creatures.get(cid) {
                            Some(k) => k.position(),
                            None => return,
                        };

                        // Emit move packets to self.
                        // 772 real client (decompile `NotifyGo`, `cract.cc:1400-1465`): ONE
                        //   combined packet for the overall old→final move. `AnnounceMovingCreature`
                        //   sends `SendMoveCreature` (0x6D) to all players including self, THEN
                        //   `NotifyGo` sends `SendFloors` (0xBE/0xBF) + `SendRow` (0x65-0x68) to
                        //   self only. The 0x6D self-packet is REQUIRED — without it the client
                        //   doesn't update its central position, only the view shifts → desync
                        //   (§6 experiment). Per-segment emission produces an invalid row sequence
                        //   for combined diagonal+z stair moves (§16.3), so 772 must emit from the
                        //   overall delta.
                        // 772 OTClient: TVP contract — OTClient tracks the local player as a tile
                        //   creature and cannot reconcile the decompile's incremental floor/row
                        //   stream after the leading 0x6D pre-jumps the self to the final tile.
                        //   Route through the per-segment TVP path (teleport = remove + 0x64 for
                        //   z-changes), matching `protocolgame.cpp:1766-1829`. Fixes the
                        //   perpendicular-approach stair desync (west onto south-facing stairs):
                        //   `docs/772_FLOOR_CHANGE_CLIENT_TARGETS.md` §6.
                        // 1098 (TVP `sendMoveCreature`): per-segment emission — each
                        //   `map.moveCreature` call sends its own packet (teleport for z-changes).
                        let is_772 = !self.codec.caps().move_creature_self_packet;
                        let is_otclient = self.creatures.get(cid).is_some_and(
                            |k| matches!(k, CreatureKind::Player(p) if p.is_otclient()),
                        );
                        let use_notify_go = is_772 && !is_otclient;
                        let overall_old_stack = segments.first().map_or(1, |s| s.old_stack);
                        if let Some(conn) = self.conn_for_creature(cid) {
                            // A step onto stairs is two 7.72 `Move`s: the step, then the
                            // collision's `MoveTopRel` (`moveuse.cc` MoveTopRel -> `::Move`),
                            // each with its own `SendMoveCreature` + `NotifyGo`
                            // (`operate.cc:1407-1456`, `cract.cc:1462-1522`).
                            let per_move = segments.len() > 1
                                && segments.iter().all(|s| are_in_range_1_1_1(s.from, s.to));
                            if use_notify_go && per_move {
                                for seg in &segments {
                                    self.emit_notify_go(cid, conn, seg.from, seg.to, seg.old_stack);
                                }
                            } else if use_notify_go {
                                self.emit_notify_go(cid, conn, old_pos, new_pos, overall_old_stack);
                            } else {
                                for seg in &segments {
                                    if seg.teleport {
                                        // C++ teleport path: sendRemoveTileCreature + sendMapDescription
                                        self.emit_teleport_move_packet(
                                            cid,
                                            conn,
                                            seg.from,
                                            seg.to,
                                            seg.old_stack,
                                        );
                                    } else {
                                        self.emit_move_packet(
                                            cid,
                                            conn,
                                            seg.from,
                                            seg.to,
                                            seg.old_stack,
                                        );
                                    }
                                }
                            }
                        }
                        // 7.72 `Move` (`operate.c`): `AnnounceMovingCreature` sends every
                        // spectator the move before `MoveObject`, `NotifyGo`, `MovementEvent`
                        // and `CollisionEvent`, so a collision rule's changes (a depot switch
                        // lighting up, a hole relocating the walker) reach spectators after
                        // the step, as they reach the walker. Field collisions ("Trap
                        // Damage") follow the other step events.
                        // A step onto stairs or a hole is two `Move`s and each announces
                        // itself: a spectator sees the walker step onto the hole and then
                        // leave it, not vanish from the tile before.
                        let per_move = is_772
                            && segments.len() > 1
                            && segments.iter().all(|s| are_in_range_1_1_1(s.from, s.to));
                        if per_move {
                            for seg in &segments {
                                self.broadcast_spectator_move(cid, seg.from, seg.to, &seg.snap);
                            }
                        } else {
                            self.broadcast_spectator_move(cid, old_pos, new_pos, &old_snap);
                        }
                        // `NotifyGo` runs after every spectator saw the move and before
                        // `CollisionEvent`: close out-of-reach containers, re-check the trade
                        // (`cract.cc:1528-1572`).
                        self.check_player_reach_after_move(cid);
                        let field_landings = self.take_field_landings();
                        let npc_stimuli = self.flush_step_events_after_announce(Some(cid));
                        self.apply_field_landings(field_landings);

                        // TFS `Tile::postAddNotification` teleport — after walk packets.
                        // Pad specials must not emit 0x64 before NotifyGo (official 772 crash).
                        if let Some(landed) = self.creatures.get(cid).map(|k| k.position()) {
                            self.apply_tile_creature_specials(cid, landed);
                        }
                        // `NotifyAllCreatures` closes `Move`, after `CollisionEvent`.
                        self.tell_creatures_of_step(cid, &told_from);
                        for (moved, from, to) in npc_stimuli {
                            self.npc_dispatch_creature_move(moved, from, to, false);
                        }

                        // Emit deferred chain turn `0x6B` AFTER move packets — matches C++ wire
                        // order: `Map::moveCreature` sends `sendMoveCreature` during the move
                        // loop (`map.cpp:316`), THEN `Game::internalMoveCreature` calls
                        // `internalCreatureTurn` → `sendCreatureTurn` (`0x6B`) after the loop
                        // (`game.cpp:888`). The direction was already set in
                        // `internal_move_creature_step`; this only emits the `0x6B` broadcast.
                        if let Some(pt) = pending_turn {
                            internal_creature_turn_broadcast_only(self, pt.cid, pt.dir);
                        }

                        // Player-only walk debug — before NotifyGo mutates `earliest_walk_server_ms`.
                        // Matches decompile `NotifyGo` (`cract.cc:1518-1534`) + `GetSpeed` (`crmain.cc:477`).
                        if self
                            .creatures
                            .get(cid)
                            .is_some_and(|k| matches!(k, CreatureKind::Player(_)))
                        {
                            let gs_dest = self.map.get_tile(new_pos).map_or(150, |t| {
                                ground_speed_for_tile_body(t.body(), self.items_db.as_ref())
                            });
                            let (go_dbg, eff_dbg, wire_dbg, step_ms) =
                                self.creatures.get(cid).map_or((0, 0, 0, 0), |k| {
                                    let base = k.base();
                                    let go = crate::walk::walk_timing::go_strength_for_walk_pub(
                                        crate::walk::walk_timing::WalkSpeedRole::Player,
                                        base,
                                        &self.mechanics,
                                    );
                                    let eff = crate::formulas::linear_go_effective_speed(go);
                                    let wire = crate::walk::wire_step_speed(
                                        crate::walk::walk_timing::WalkSpeedRole::Player,
                                        base,
                                        &self.mechanics,
                                    );
                                    let ms = get_step_duration_ms_with_waypoint_cost(
                                        k,
                                        base,
                                        notify_go_waypoint_cost(old_pos, new_pos),
                                        gs_dest,
                                        &self.mechanics,
                                    );
                                    (go, eff, wire, ms)
                                });
                            let ground_id = self
                                .map
                                .get_tile(new_pos)
                                .and_then(|t| t.body().ground)
                                .unwrap_or(ItemTypeId(0));
                            tracing::debug!(
                                cid = ?cid,
                                from = ?old_pos,
                                to = ?new_pos,
                                ?dir,
                                ground_item_id = %ground_id,
                                ground_speed = gs_dest,
                                go_strength = go_dbg,
                                effective_speed = eff_dbg,
                                wire_speed = wire_dbg,
                                step_duration_ms = step_ms,
                                server_ms = self.clock.server_ms,
                                earliest_walk_ms = self
                                    .creatures
                                    .get(cid)
                                    .map_or(0, |k| k.base().earliest_walk_server_ms),
                                "player walk step",
                            );
                        }
                        // TFS `lastStep` after `sendCreatureMove` (`map.cpp` ~309–324);
                        // 772 `NotifyGo` (`cract.cc:1515–1535`) — also used by KickCreature.
                        // Facing already set in `internal_move_creature_step` — do not NotifyTurn.
                        // A teleport run by the step's collision events has set its own delay.
                        if self
                            .creatures
                            .get(cid)
                            .is_some_and(|k| k.position() == new_pos)
                        {
                            self.apply_notify_go_after_relocate(cid, old_pos, new_pos, dir, false);
                        }
                    }
                }
            } else {
                // TFS: `getNextStep` false → `stopEventWalk`, `onWalkComplete` if queue empty (`src/creature.cpp` ~215–219).
                self.stop_event_walk(cid);
                if self
                    .creatures
                    .get(cid)
                    .is_some_and(|k| matches!(k, CreatureKind::Monster(_)))
                {
                    // 772 idle drain owns chase repath — no TFS walk-timer poll (X5).
                    // When inside todo execute, `finish_creature_todo_execute` calls `idle_stimulus`;
                    // do not arm `schedule_walk_followup_deadline` (blocks `walk_timer_idle` gate).
                    let in_todo_execute = self
                        .creatures
                        .get(cid)
                        .is_some_and(|k| k.base().todo.locked);
                    if !in_todo_execute
                        && (self.monster_should_keep_chase_walk_alive(cid)
                            || self.monster_should_keep_dance_walk_alive(cid))
                    {
                        self.request_idle_stimulus(cid);
                    }
                } else {
                    stopped_without_reschedule = true;
                }
                self.events.on_walk_complete(cid);
                if self
                    .creatures
                    .get(cid)
                    .is_some_and(|k| matches!(k, CreatureKind::Monster(_)))
                {
                    self.monster_on_walk_complete(cid);
                }
            }
        }

        if self
            .creatures
            .get(cid)
            .is_some_and(|k| matches!(k, CreatureKind::Player(p) if p.base.cancel_next_walk))
        {
            let dir_byte = self.creatures.get(cid).and_then(|k| match k {
                CreatureKind::Player(p) => Some(p.base.direction as u8),
                CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
            });
            let conn = self.conn_for_creature(cid);
            if let Some(p) = self.creatures.player_mut(cid) {
                p.base.walk_queue.clear();
                p.base.walk_destinations.clear();
                p.base.cancel_next_walk = false;
            }
            // TFS `Player::onWalkAborted` — `sendCancelWalk` (`player.cpp` ~3384–3387).
            if let (Some(conn), Some(db)) = (conn, dir_byte) {
                self.enqueue_encoded(conn, self.codec.encode_cancel_walk(db));
            }
            self.clear_player_walk_action(cid);
        }

        if !stopped_without_reschedule && reschedule_after {
            // Phase 4: 1098 `commit_next_walk_deadline` + `add_event_walk` reschedule deleted —
            // both eras use the ToDo queue for step chaining.
            if self.creature_uses_todo_execute(cid) {
                // Step chain owned by the per-creature action queue.
            } else {
                self.add_event_walk(cid, false);
            }
        }
    }

    /// TFS `Game::internalMoveCreature` — both overloads combined.
    /// C++ ref: src/game.cpp:797-894
    ///
    /// Returns `Err(ret)` when the move is rejected.
    fn internal_move_creature_step(
        &mut self,
        cid: CreatureId,
        direction: Direction,
        _now: Instant,
    ) -> Result<CreatureStep, ReturnValue> {
        let current_pos = match self.creatures.get(cid) {
            Some(k) => k.position(),
            None => return Err(ReturnValue::NotPossible),
        };
        let is_player = self
            .creatures
            .get(cid)
            .is_some_and(|k| matches!(k, CreatureKind::Player(_)));
        // Only a player walks into a field that appeared on the path. An NPC refuses it, and so
        // does a monster that is neither immune nor in panic (`crnonpl.c` `MovePossible`).
        let flags_in = if is_player { FLAG_IGNOREFIELDDAMAGE } else { 0 };

        // OTClient flag for era-aware teleport detection. OTClient-on-772 uses TVP's
        // `areInRange<1,1,0>` (z-changes are teleports); the real 7.72 client uses the
        // decompile `NotifyGo` `DistanceZ <= 1` rule (adjacent z-changes are incremental).
        // See `is_adjacent_move` and `docs/772_FLOOR_CHANGE_CLIENT_TARGETS.md` §6.
        let otclient = self
            .creatures
            .get(cid)
            .is_some_and(|k| matches!(k, CreatureKind::Player(p) if p.is_otclient()));

        // Phase 1: destination. Flat dest first; 772 `GoExec` climbs only when
        // `MovePossible(Dest, Execute=true, Jump=false)` fails (`cract.cc:415-431`).
        // Monsters/NPCs never climb (`Type == PLAYER`).
        let mut dest_pos = current_pos.offset(direction);
        let mut flags = flags_in;
        if is_player {
            match self.player_move_possible_push(cid, dest_pos, current_pos, false) {
                Ok(true) if box_climb_740::stack_too_high(self, current_pos, dest_pos) => {
                    return Err(ReturnValue::NotPossible);
                }
                Ok(true) => {}
                Ok(false) if !is_diagonal(direction) => {
                    match try_player_elevation_climb(self, cid, current_pos, dest_pos) {
                        Ok(Some(climbed)) => {
                            dest_pos = climbed;
                            // `JumpPossible` rejects only UNPASS∧UNMOVE; TFS climb sets the
                            // same ignore flags (`game.cpp` ~817) so queryAdd does not re-block
                            // movable items / creatures that 772 already allowed.
                            flags |= FLAG_IGNOREBLOCKITEM | FLAG_IGNOREBLOCKCREATURE;
                        }
                        Ok(None) => {}
                        Err(e) => return Err(remap_walk_step_err(e)),
                    }
                }
                Ok(false) => {}
                Err(e) => return Err(remap_walk_step_err(e)),
            }
        }
        let is_floor_change = dest_pos.z != current_pos.z;
        // 8.53 Optional PvP: the second step into characters walks through them.
        if is_player && self.optional_pvp_walk_through(cid, dest_pos) {
            flags |= FLAG_IGNOREBLOCKCREATURE;
        }
        let Some(to_tile) = self.map.get_tile(dest_pos) else {
            tracing::warn!(
                ?cid,
                ?direction,
                from = ?current_pos,
                dest = ?dest_pos,
                "destination tile is None (not loaded)"
            );
            return Err(ReturnValue::NotPossible);
        };

        let ret = tile_query_add_creature(self, to_tile, cid, flags);
        if let Err(ret) = ret {
            return Err(remap_walk_step_err(ret));
        }

        let old_pos = current_pos;
        // Phase 4: `gs_next_action` (source tile ground speed for 1098 `nextAction` lockout)
        // is no longer needed — both eras use `EarliestWalkTime` ToDo delay.

        let mut segments: Vec<MoveSegment> = Vec::new();

        // Collect old_stack for the initial move BEFORE moving the creature.
        let raw_initial_stack = self
            .map
            .get_tile(old_pos)
            .map_or(-1, |t| self_move_stack_pos(self, cid, t.body()));
        let initial_old_stack = if raw_initial_stack >= 0 {
            raw_initial_stack
        } else {
            1
        };

        // C++ map.cpp:262 — teleport detection for initial step.
        // 772: adjacent z-changes (dz ≤ 1) use `SendFloors`/`SendRow` (not teleport).
        // 1098: z-changes (dz != 0) are always teleports.
        let has_ground = self
            .map
            .get_tile(dest_pos)
            .is_some_and(|t| t.body().ground.is_some());
        let initial_teleport =
            !has_ground || !is_adjacent_move(&self.codec, otclient, old_pos, dest_pos);
        let initial_snap = capture_creature_stack_snapshot(self, old_pos);
        // Move creature to initial destination. 7.72 `Move` runs `CollisionEvent` before
        // `NotifyAllCreatures` (operate.c), so a stair or hole on the destination moves the
        // creature on first, and that inner `Move` tells its neighbours before this one
        // does. Each `Move` reads the creature's position when it tells them, which by
        // then is the final tile: the inner step is told as (stairs, final), then the
        // outer as (start, final). The caller does so after the collision scripts, which
        // can drop the creature further (a trapdoor).
        let mut told_from: Vec<Position> = Vec::new();
        if self.move_creature_on_map_untold(cid, old_pos, dest_pos) {
            told_from.push(old_pos);
        }

        segments.push(MoveSegment {
            from: old_pos,
            to: dest_pos,
            old_stack: initial_old_stack,
            teleport: initial_teleport,
            snap: initial_snap,
        });

        // Phase 2: queryDestination while-loop (game.cpp ~863-880).
        // C++ ref: src/tile.cpp:735-830 — chain floor changes up to MAP_MAX_LAYERS (16).
        const MAP_MAX_LAYERS: usize = 16;
        let mut final_pos = dest_pos;
        let mut from_pos: Option<Position> = None;
        for _ in 0..MAP_MAX_LAYERS {
            // 7.72 `MoveTopRel` per type, else TFS flags (`floor_rules.rs`).
            let Some((new_pos, _new_flags)) = self.floor_change_step(final_pos, true) else {
                break;
            };

            // Collect old_stack for this chain step BEFORE moving.
            let chain_old_stack = self
                .map
                .get_tile(final_pos)
                .map(|t| self_move_stack_pos(self, cid, t.body()))
                .filter(|s| *s >= 0)
                .unwrap_or(1);

            let chain_has_ground = self
                .map
                .get_tile(new_pos)
                .is_some_and(|t| t.body().ground.is_some());
            let chain_teleport =
                !chain_has_ground || !is_adjacent_move(&self.codec, otclient, final_pos, new_pos);

            let chain_snap = capture_creature_stack_snapshot(self, final_pos);
            // Move creature to the chained destination.
            if self.move_creature_on_map_untold(cid, final_pos, new_pos) {
                told_from.push(final_pos);
            }

            segments.push(MoveSegment {
                from: final_pos,
                to: new_pos,
                old_stack: chain_old_stack,
                teleport: chain_teleport,
                snap: chain_snap,
            });

            from_pos = Some(final_pos);
            final_pos = new_pos;
        }
        // ── Direction setting (must match C++ order) ──
        //
        // C++ `Map::moveCreature` (map.cpp ~295-306): sets direction from dx/dy of the
        // *initial* move (old_pos → dest_pos), but only when NOT a teleport (same z, ≤1 tile).
        // C++ `game.cpp:815,829`: height-based z-change → direction = walk input direction.
        // C++ `game.cpp:882-891`: after queryDestination chain → direction from chain from→to.
        if let Some(k) = self.creatures.get_mut(cid) {
            // Step 1: direction from the initial move (same as Map::moveCreature).
            // C++ ref: src/map.cpp:295-306
            set_direction_from_step(old_pos, dest_pos, k);

            // Step 2: height-based z-change overrides with walk input direction (player height walk only).
            // C++ ref: src/game.cpp:815,829
            if is_player && old_pos.z != dest_pos.z {
                k.base_mut().direction = direction;
            }
        }

        // Set the authoritative position FIRST — must happen before any broadcast so that
        // `can_see_position(viewer=self, pos=final_pos)` reads the correct z-level and
        // includes the moving player themselves in the `0x6B` spectator set.
        if let Some(k) = self.creatures.get_mut(cid) {
            k.set_position(final_pos);
            // Phase 4: 1098 `nextAction` lockout deleted (P9 dissolves) — both eras use
            // `EarliestWalkTime` ToDo delay for walk step gating.
        }

        if let Some(k) = self.creatures.get(cid)
            && matches!(k, CreatureKind::Monster(_))
        {
            tracing::trace!(
                target: "chase",
                event = "go_exec",
                tick = self.chase_trace_tick(),
                id = cid.data().as_ffi(),
                name = k.base().name.as_str(),
                from_x = old_pos.x,
                from_y = old_pos.y,
                from_z = old_pos.z,
                to_x = final_pos.x,
                to_y = final_pos.y,
                to_z = final_pos.z,
            );
        }

        // Step 3: post-queryDestination chain turn — set direction NOW (matching C++
        // `internalCreatureTurn` state mutation at `game.cpp:888`), but DEFER the `0x6B`
        // broadcast. C++ wire order: `Map::moveCreature` sends `sendMoveCreature` during
        // the move loop (`map.cpp:316`), THEN `internalCreatureTurn` sends `0x6B`
        // (`game.cpp:888`). Rust emits move packets in `on_walk` AFTER this function
        // returns, so the `0x6B` must be deferred to the caller to avoid sending it
        // before the client knows the creature moved to the new position.
        let mut pending_turn: Option<PendingChainTurn> = None;
        // OTClient on 7.72 keeps the TVP move/turn contract (see `use_notify_go` in `on_walk`).
        let is_772 = !self.codec.caps().move_creature_self_packet && !otclient;
        if is_772 {
            // 7.72 `::Move` calls `NotifyTurn` for each move (`operate.cc:1414-1420`): it only
            // sets `Direction`, east/west before north/south (`cract.cc:1628-1644`), and no
            // `0x6B` goes out. Replay it for the collision moves after the step.
            for seg in segments.iter().skip(1) {
                let (ox, oy) = (
                    i32::from(seg.to.x) - i32::from(seg.from.x),
                    i32::from(seg.to.y) - i32::from(seg.from.y),
                );
                let dir = match (ox.signum(), oy.signum()) {
                    (1, _) => Some(Direction::East),
                    (-1, _) => Some(Direction::West),
                    (0, -1) => Some(Direction::North),
                    (0, 1) => Some(Direction::South),
                    _ => None,
                };
                if let Some(dir) = dir
                    && let Some(k) = self.creatures.get_mut(cid)
                {
                    k.base_mut().direction = dir;
                }
            }
        } else if let Some(fp) = from_pos
            && fp.z != final_pos.z
            && (fp.x != final_pos.x || fp.y != final_pos.y)
        {
            let dir = direction_from_positions(fp, final_pos);
            if !is_diagonal(dir) {
                // Set direction immediately (state mutation only).
                if let Some(k) = self.creatures.get_mut(cid) {
                    k.base_mut().direction = dir;
                }
                pending_turn = Some(PendingChainTurn { cid, dir });
            }
        }

        // 772 field collisions (`moveuse.dat` "Trap Damage") run from `CollisionEvent`,
        // after the mover's own move packets (`operate.cc` Move), so they ride the
        // deferred step events of the landing segment.
        match self
            .pending_creature_step_events
            .iter_mut()
            .rev()
            .find(|ev| ev.cid == cid && ev.to == final_pos)
        {
            Some(ev) => ev.land_fields = true,
            None => self.apply_magic_fields_under_creature(cid, final_pos),
        }
        // Teleport pads run *after* walk self/spectator packets (`on_walk` /
        // `try_walk`). Emitting 0x64 here crashes official 772
        // (remove/map-refresh before NotifyGo). TFS `postAddNotification` is
        // after `sendCreatureMove`; 772 `CollisionEvent` is after NotifyCreature.

        // Ghost diagnostic: after all moves, verify the creature is ONLY on the final tile.
        // Scan the old position and any intermediate positions for stale registrations.
        let mut ghost_positions: Vec<Position> = Vec::new();
        for seg in &segments {
            if seg.from != final_pos
                && self
                    .map
                    .get_tile(seg.from)
                    .is_some_and(|t| t.body().creatures().contains(&cid))
            {
                ghost_positions.push(seg.from);
            }
        }
        if !ghost_positions.is_empty() {
            tracing::error!(
                ?cid,
                final_pos = ?final_pos,
                ?ghost_positions,
                "GHOST DETECTED: creature still registered on old/intermediate tile(s) after move"
            );
            debug_assert!(
                ghost_positions.is_empty(),
                "GHOST: creature {cid:?} still on tiles {ghost_positions:?} after move to {final_pos:?}"
            );
        }

        // Final sanity: creature must be on the final tile.
        let on_final = self
            .map
            .get_tile(final_pos)
            .is_some_and(|t| t.body().creatures().contains(&cid));
        if !on_final && is_player && (is_floor_change || segments.len() > 1) {
            tracing::error!(
                ?cid,
                final_pos = ?final_pos,
                "GHOST DETECTED: creature NOT on final tile after move!"
            );
            debug_assert!(
                on_final,
                "GHOST: creature {cid:?} not on final tile {final_pos:?} after move"
            );
        }

        Ok(CreatureStep {
            segments,
            pending_turn,
            told_from,
        })
    }

    /// One walk step — C++ `Game::internalMoveCreature` (`game.cpp` ~797) / `TCreature::Move`.
    ///
    /// Production player input uses [`Self::player_move_request`] (ToDo `Go`). This is the
    /// synchronous step used by `on_walk` execution and headless kite `Move()`.
    pub fn try_walk(&mut self, cid: CreatureId, direction: Direction) -> bool {
        match self.internal_move_creature_step(cid, direction, Instant::now()) {
            Ok(CreatureStep {
                pending_turn,
                told_from,
                ..
            }) => {
                self.tell_creatures_of_step(cid, &told_from);
                self.check_player_reach_after_move(cid);
                if let Some(pt) = pending_turn {
                    internal_creature_turn_with_broadcast(self, pt.cid, pt.dir);
                }
                if let Some(landed) = self.creatures.get(cid).map(|k| k.position()) {
                    self.apply_tile_creature_specials(cid, landed);
                }
                true
            }
            Err(_) => false,
        }
    }

    /// Move a creature between tiles on the map (unregister from old, register at new).
    /// C++ `Map::moveCreature` — position follows the tile (`newTile.addThing`) before
    /// `onCreatureMove` fan-out (`map.cpp` ~293–324).
    ///
    /// Also fires TFS `MoveEvents::onCreatureMove` StepOut (old tile) / StepIn (new tile)
    /// — `tile.cpp` postRemove/postAddNotification (`movement.cpp` `onCreatureMove`).
    pub(crate) fn move_creature_on_map(&mut self, cid: CreatureId, from: Position, to: Position) {
        if self.move_creature_on_map_untold(cid, from, to) {
            self.tell_creatures_of_move(cid, from, to);
        }
    }

    /// `NotifyAllCreatures(Obj, 3, OldCon)` at the end of `Move` (operate.c): every creature
    /// near the step gets `CreatureMoveStimulus`.
    pub(crate) fn tell_creatures_of_move(&mut self, cid: CreatureId, from: Position, to: Position) {
        self.fill_move_spectators(from, to);
        let watchers = std::mem::take(&mut self.scratch.spectators);
        for id in watchers.iter().copied() {
            match self.creatures.get(id) {
                Some(CreatureKind::Monster(_)) => self.monster_on_creature_move(id, cid, from, to),
                Some(CreatureKind::Player(_)) if id != cid => {
                    self.player_combat_creature_move_stimulus(id, cid);
                }
                _ => {}
            }
        }
        // The loop needed `&mut self`, so the list was taken. Put the allocation back.
        Self::restore_larger_scratch(&mut self.scratch.spectators, watchers);
    }

    /// [`Self::tell_creatures_of_move`] for every `Move` of one step, the innermost first,
    /// each with the place where the creature is by now.
    pub(crate) fn tell_creatures_of_step(&mut self, cid: CreatureId, from: &[Position]) {
        let Some(landed) = self.creatures.get(cid).map(|k| k.position()) else {
            return;
        };
        for &from in from.iter().rev() {
            self.tell_creatures_of_move(cid, from, landed);
        }
    }

    /// [`Self::move_creature_on_map`] without the `CreatureMoveStimulus` fan-out, for a
    /// caller that sends it later. Returns whether the creature moved.
    pub(crate) fn move_creature_on_map_untold(
        &mut self,
        cid: CreatureId,
        from: Position,
        to: Position,
    ) -> bool {
        if from == to {
            return false;
        }
        // Ghost diagnostic: verify the creature is actually on the `from` tile.
        // If not, unregister is a silent no-op and the creature stays on its real
        // tile → ghost (creature on two tiles simultaneously).
        let on_from = self
            .map
            .get_tile(from)
            .is_some_and(|t| t.body().creatures().contains(&cid));
        if !on_from {
            let actual = self.creatures.get(cid).map(|k| k.position());
            tracing::error!(
                ?cid,
                from = ?from,
                to = ?to,
                actual_pos = ?actual,
                "move_creature_on_map: creature NOT on `from` tile — \
                 unregister will be a no-op → ghost on real tile"
            );
            debug_assert!(
                on_from,
                "move_creature_on_map: creature {cid:?} not on `from` tile {from:?} (actual {actual:?})"
            );
        }

        // A dead body stays on the map until the next creature pass and can still be shoved
        // aside (`crnonpl.c` `KickCreature`). Only a death caused by leaving stops the move.
        let was_dead = self.creatures.get(cid).is_some_and(|k| k.base().is_dead);
        // 772 `Move`: `SeparationEvent(Obj, OldCon)` before the creature leaves
        // (`operate.cc:1397`): an open level or quest door it stands in closes, and a switch
        // floor goes dark.
        crate::doors::close_doors_on_separation(self, cid, from);
        crate::stepping_tiles::on_creature_leave(self, cid, from);
        if !self
            .creatures
            .get(cid)
            .is_some_and(|k| k.position() == from && (was_dead || !k.base().is_dead))
        {
            return false;
        }

        // Step-off scripts are 7.72 `Separation` rules: they run before the creature
        // leaves (`operate.cc:1397`), so their changes reach clients before the move.
        let step_out_items = self.tile_move_event_items(from);
        crate::lua::scope::fire_creature_step_events(self, cid, from, to, &step_out_items, &[]);
        if !self
            .creatures
            .get(cid)
            .is_some_and(|k| k.position() == from && (was_dead || !k.base().is_dead))
        {
            return false;
        }
        let step_out_items = Vec::new();
        let is_player = self.creatures.player(cid).is_some();
        self.map.move_creature_between(from, to, cid, is_player);
        if let Some(k) = self.creatures.get_mut(cid) {
            k.set_position(to);
        }
        // 8.41: a floor change or teleport holds off attacks (`pvp_rules.rs`).
        if is_player {
            self.note_player_relocated(cid, from, to);
        }
        let step_in_items = self.tile_move_event_items(to);

        // Defer StepOut/StepIn until after move packets — C++ `Map::moveCreature`
        // (`map.cpp` ~309–327): sendCreatureMove, then postRemove/postAdd → scripts.
        // Immediate fire lets closing_doors transform emit 0x6B before NotifyGo and
        // crash stock 772.
        self.pending_creature_step_events
            .push(crate::game_world::PendingCreatureStepEvent {
                cid,
                from,
                to,
                step_out_items,
                step_in_items,
                land_fields: false,
                npc_stimulus: true,
            });

        true
    }

    /// Takes the field collisions of the pending step events, for a caller that runs
    /// them after the spectator move packets (`operate.cc:1418-1456`).
    pub(crate) fn take_field_landings(&mut self) -> Vec<(CreatureId, Position)> {
        let mut out = Vec::new();
        for ev in &mut self.pending_creature_step_events {
            if ev.land_fields {
                ev.land_fields = false;
                out.push((ev.cid, ev.to));
            }
        }
        out
    }

    /// Runs field collisions taken by [`Self::take_field_landings`] on creatures still
    /// alive on the landing tile.
    pub(crate) fn apply_field_landings(&mut self, landings: Vec<(CreatureId, Position)>) {
        for (cid, to) in landings {
            if self
                .creatures
                .get(cid)
                .is_some_and(|k| k.position() == to && !k.base().is_dead)
            {
                self.apply_magic_fields_under_creature(cid, to);
            }
        }
    }

    /// Fire deferred StepOut/StepIn after move packets (C++ postRemove/postAdd order).
    ///
    /// Loops until empty so a StepOut script that relocates another creature still flushes.
    pub(crate) fn flush_pending_creature_step_events(&mut self) {
        for (cid, from, to) in self.flush_step_events_keep_npc_stimuli() {
            self.npc_dispatch_creature_move(cid, from, to, false);
        }
    }

    /// [`Self::flush_pending_creature_step_events`] without the NPC move stimuli, which
    /// come back for the caller to run once the spectators have the move
    /// (`NotifyAllCreatures` closes 7.72 `Move`, `operate.cc:1456`).
    pub(crate) fn flush_step_events_keep_npc_stimuli(
        &mut self,
    ) -> Vec<(CreatureId, Position, Position)> {
        self.flush_step_events_after_announce(None)
    }

    /// The flush for a caller that has already sent `announced`'s step to the spectators,
    /// as 7.72 `Move` does (`AnnounceMovingCreature` before `CollisionEvent`, operate.c). A
    /// script that moves that creature on (a closed trapdoor or pitfall dropping it a
    /// floor) is then a second `Move`, and its own announce must go out: without it a
    /// spectator who cannot see the landing floor keeps the body on the trapdoor.
    pub(crate) fn flush_step_events_after_announce(
        &mut self,
        announced: Option<CreatureId>,
    ) -> Vec<(CreatureId, Position, Position)> {
        let mut npc_stimuli = Vec::new();
        while !self.pending_creature_step_events.is_empty() {
            let pending = std::mem::take(&mut self.pending_creature_step_events);
            for ev in pending {
                if ev.land_fields
                    && self
                        .creatures
                        .get(ev.cid)
                        .is_some_and(|k| k.position() == ev.to && !k.base().is_dead)
                {
                    self.apply_magic_fields_under_creature(ev.cid, ev.to);
                }
                let prev = if announced == Some(ev.cid) {
                    self.flushing_step_creature.take()
                } else {
                    self.flushing_step_creature.replace(ev.cid)
                };
                crate::lua::scope::fire_creature_step_events(
                    self,
                    ev.cid,
                    ev.from,
                    ev.to,
                    &ev.step_out_items,
                    &ev.step_in_items,
                );
                self.flushing_step_creature = prev;
                // 7.72 `Move` ends with `NotifyAllCreatures(Obj, OBJECT_MOVED, ..)`, after
                // the move packets and the movement/collision events (`operate.cc:1454-1456`):
                // an NPC turns to a walking interlocutor only then.
                if ev.npc_stimulus {
                    npc_stimuli.push((ev.cid, ev.from, ev.to));
                }
            }
        }
        npc_stimuli
    }

    /// Item ids + types + action ids on a tile for `MoveEvents::onCreatureMove`.
    /// Includes the ground item — TFS `MoveEvents::onCreatureMove` iterates from
    /// `getFirstIndex` which includes the ground (`tile.cpp` postAddNotification).
    pub(crate) fn tile_move_event_items(
        &self,
        pos: Position,
    ) -> Vec<crate::game_world::TileMoveEventItem> {
        let Some(tile) = self.map.get_tile(pos) else {
            return Vec::new();
        };
        let body = tile.body();
        let mut out = Vec::new();
        // Ground first — TFS iterates ground before top/down items.
        if let Some(gid) = body.ground_item {
            out.push(self.snapshot_tile_move_event_item(gid));
        }
        for &iid in body.top_items().iter().chain(body.down_items().iter()) {
            out.push(self.snapshot_tile_move_event_item(iid));
        }
        out
    }

    fn snapshot_tile_move_event_item(
        &self,
        item_id: ItemId,
    ) -> crate::game_world::TileMoveEventItem {
        let (item_type, action_id, unique_id) =
            self.items.get(item_id).map_or((ItemTypeId(0), 0, 0), |i| {
                (i.item_type, i.action_id(), i.unique_id())
            });
        crate::game_world::TileMoveEventItem {
            item_id,
            item_type,
            action_id,
            unique_id,
        }
    }

    /// TFS `Creature::getPathTo` / `Map::getPathMatching` for walk-to-item (`creature.cpp` ~1735).
    ///
    /// 772 player viewport is `VisibleX/Y = 7` (`cract.cc:1093-1094`), not the monster `10`.
    /// Path is trimmed via `truncate_tshortway_go_queue` — matching C++ `TShortway::Calculate`
    /// (`cract.cc:282-301`): `while(Node != NULL && MaxSteps > 0 && (MustReach || CurDistance > 1))`.
    /// `path_matching_tshortway` returns the full predecessor chain; the trim here is the
    /// equivalent of the C++ reconstruction loop's `MaxSteps` + `CurDistance` checks.
    ///
    /// `max_steps` maps to C++ `ToDoGo(..., MaxSteps)`:
    /// - Walk-to-use: `INT_MAX` → `usize::MAX` (`cract.cc:1282`)
    /// - Close chase: `3` (`crcombat.cc:499`)
    /// - Range chase: `Distance - 4` (`crcombat.cc:503`)
    ///
    /// `max_target_dist = 0` → `MustReach = true` (walk to exact target).
    /// `max_target_dist > 0` → `MustReach = false`, stop at Chebyshev ≤ 1 (C++ `CurDistance > 1`).
    pub(crate) fn get_creature_path_to(
        &self,
        cid: CreatureId,
        target: Position,
        min_target_dist: i32,
        max_target_dist: i32,
        max_steps: usize,
    ) -> Option<Vec<Direction>> {
        use crate::pathfinding::{
            CREATURE_ON_TILE_PATH_COST, FindPathParams, PLAYER_PATH_VIEW_RADIUS, get_path_matching,
            truncate_tshortway_go_queue,
        };

        let start = self.creatures.get(cid)?.position();
        let fpp = FindPathParams {
            min_target_dist,
            max_target_dist,
            clear_sight: true,
            allow_diagonal: true,
            full_path_search: true,
            max_search_dist: 0,
        };
        struct PathCtx<'a> {
            world: &'a GameWorld,
            cid: CreatureId,
        }
        let ctx = PathCtx { world: self, cid };
        let is_player = self.creatures.player(cid).is_some();
        let mut scratch = self.scratch.tshortway.borrow_mut();
        let path = get_path_matching(
            &self.map,
            start,
            target,
            &fpp,
            self.mechanics.profile.path_cost,
            PLAYER_PATH_VIEW_RADIUS,
            |pos| {
                let Some(tile) = ctx.world.map.get_tile(pos) else {
                    return false;
                };
                // The search does not know the step's origin, so 7.4 heights are measured from
                // where the player stands now.
                tile_query_add_creature(ctx.world, tile, ctx.cid, PATHFIND_WALK_FLAGS).is_ok()
                    && !(is_player && box_climb_740::stack_too_high(ctx.world, start, pos))
            },
            |pos| {
                let Some(tile) = ctx.world.map.get_tile(pos) else {
                    return 0;
                };
                let mut cost = 0u32;
                for &c in tile.body().creatures() {
                    if c != ctx.cid {
                        cost += CREATURE_ON_TILE_PATH_COST;
                    }
                }
                cost
            },
            |pos| {
                ctx.world
                    .map
                    .get_tile(pos)
                    .map_or(150, |t| ctx.world.tile_ground_speed(t.body()))
            },
            Some(&mut *scratch),
        )?;

        let must_reach = max_target_dist == 0;
        let trimmed = truncate_tshortway_go_queue(start, target, path, max_steps, must_reach);
        Some(trimmed)
    }
}

#[cfg(test)]
mod step_speed_tests;

#[cfg(test)]
mod monster_walk_tests;
#[cfg(test)]
mod self_move_tests;

#[cfg(test)]
mod drunk_stagger_tests;
