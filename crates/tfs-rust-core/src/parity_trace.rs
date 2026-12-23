//! Differential parity trace hooks for the `tfs-rust-parity` lab.
//!
//! The decompile oracle emits the same events from `cract.cc` `ToDoStart` / `Execute`
//! (`ToDoQueue.insert`), `crmain.cc` `MoveCreatures` (pop) and glibc `rand()`. Without the
//! `parity-trace` feature every hook is an empty inline function, so release builds pay nothing.

use crate::ids::CreatureId;

/// One scheduler-level (L0) event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParityEvent {
    /// `ToDoQueue.insert(key, creature)`.
    HeapInsert { key: u64, creature: CreatureId },
    /// `MoveCreatures` popped `key`; `ran` is whether `Execute` ran for it.
    HeapPop {
        key: u64,
        creature: CreatureId,
        ran: bool,
    },
    /// One raw glibc `rand()` draw.
    Rng { value: i32 },
}

#[cfg(feature = "parity-trace")]
mod imp {
    use std::cell::RefCell;

    use super::ParityEvent;

    type Sink = Box<dyn FnMut(ParityEvent)>;

    thread_local! {
        static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
    }

    pub fn install(sink: Sink) {
        SINK.with(|s| *s.borrow_mut() = Some(sink));
    }

    pub fn clear() {
        SINK.with(|s| *s.borrow_mut() = None);
    }

    pub fn active() -> bool {
        SINK.with(|s| s.borrow().is_some())
    }

    pub fn emit(event: ParityEvent) {
        SINK.with(|s| {
            if let Some(sink) = s.borrow_mut().as_mut() {
                sink(event);
            }
        });
    }
}

/// Route this thread's events to `sink` until [`clear`]. Runner-only.
#[cfg(feature = "parity-trace")]
pub fn install(sink: Box<dyn FnMut(ParityEvent)>) {
    imp::install(sink);
}

/// Stop routing this thread's events.
#[cfg(feature = "parity-trace")]
pub fn clear() {
    imp::clear();
}

/// Whether a parity lab run is tracing this thread. The oracle's stand-in for
/// `ProcessConnections` keeps only the ping and logout arms (lab connections have no
/// client sending commands), so the idle and command-timeout logouts stay off here too.
#[inline]
pub(crate) fn lab_active() -> bool {
    #[cfg(feature = "parity-trace")]
    {
        imp::active()
    }
    #[cfg(not(feature = "parity-trace"))]
    {
        false
    }
}

#[inline]
pub(crate) fn heap_insert(key: u64, creature: CreatureId) {
    #[cfg(feature = "parity-trace")]
    imp::emit(ParityEvent::HeapInsert { key, creature });
    #[cfg(not(feature = "parity-trace"))]
    let _ = (key, creature);
}

#[inline]
pub(crate) fn heap_pop(key: u64, creature: CreatureId, ran: bool) {
    #[cfg(feature = "parity-trace")]
    imp::emit(ParityEvent::HeapPop { key, creature, ran });
    #[cfg(not(feature = "parity-trace"))]
    let _ = (key, creature, ran);
}

#[inline]
pub(crate) fn rng(value: i32) {
    #[cfg(feature = "parity-trace")]
    imp::emit(ParityEvent::Rng { value });
    #[cfg(not(feature = "parity-trace"))]
    let _ = value;
}

/// Speed the client is told for `creature` (772 `GetSpeed`, `crmain.cc:477`), for the
/// runner's per-beat state lines.
#[cfg(feature = "parity-trace")]
pub fn wire_speed(world: &crate::game_world::GameWorld, creature: CreatureId) -> Option<u16> {
    use crate::creature::CreatureKind;
    use crate::walk::{WalkSpeedRole, wire_step_speed};

    let kind = world.creatures.get(creature)?;
    let role = match kind {
        CreatureKind::Player(_) => WalkSpeedRole::Player,
        CreatureKind::Monster(_) | CreatureKind::Npc(_) => WalkSpeedRole::MonsterOrNpc,
    };
    Some(wire_step_speed(role, kind.base(), &world.mechanics))
}

/// Runner-only: count `cid` as a live member of spawn slot `slot_index` and give it the
/// home box `MonsterhomeInRange` checks (`crnonpl.cc:1515`), as a monster made by
/// `TMonster(Race, x, y, z, Home, 0)` plus `ActMonsters += 1` is in 7.72.
#[cfg(feature = "parity-trace")]
pub fn bind_home_member(
    world: &mut crate::game_world::GameWorld,
    cid: CreatureId,
    slot_index: usize,
    home_center: tfs_rust_common::Position,
    home_radius: i32,
) {
    if let Some(m) = world.creatures.monster_mut(cid) {
        m.spawn_position = home_center;
        m.home_radius = home_radius;
    }
    world.spawns.on_creature_spawned(slot_index, cid);
    world.spawn_slot_by_creature.insert(cid, slot_index);
}

/// Compile the data pack's natively run spells into the world, as `run_server` does
/// after the spell scripts load (with the version's overlays; 7.72 has none).
#[cfg(feature = "parity-trace")]
pub fn install_native_spell_combats(
    world: &mut crate::game_world::GameWorld,
    data_dir: &std::path::Path,
    version: tfs_rust_common::ProtocolVersion,
) {
    world.native_spell_combats =
        crate::native_spell_combat::NativeSpellCombatRegistry::from_compiled(
            tfs_rust_lua::compile_native_spell_combats_in(
                &tfs_rust_common::DataPaths::for_version(data_dir, version),
                &tfs_rust_lua::ScriptFiles::default(),
            ),
        );
}

/// The data pack's action scripts and tool tables, as `run_server` loads them: map
/// objects used by the player (levers, tools) run their pack script.
#[cfg(feature = "parity-trace")]
pub fn install_actions(
    world: &mut crate::game_world::GameWorld,
    dispatcher: &mut crate::lua::event_dispatcher::LuaEventDispatcher,
    defs: Vec<tfs_rust_lua::ActionDef>,
    data_dir: &std::path::Path,
) {
    dispatcher.set_actions(crate::actions::ActionRegistry::from_defs(defs));
    world.tool_ids = crate::tool_use::load_from_data_dir(data_dir);
}

/// The rest of a live login after `apply_loaded_player` spawns the body, as
/// `game_loop` runs it: map the connection, queue the login packets, then
/// `finalize_player_login`.
#[cfg(feature = "parity-trace")]
pub fn complete_login(
    world: &mut crate::game_world::GameWorld,
    conn: tfs_rust_common::ConnId,
    cid: crate::ids::CreatureId,
) {
    world.register_conn_mapping(conn, cid);
    crate::login_out::enqueue_initial_login_packets(world, conn, cid);
    crate::login::finalize_player_login(world, cid);
}

/// Pin the world light, as the oracle pins the game clock to noon.
pub fn pin_world_light(world: &mut crate::game_world::GameWorld, level: u8, color: u8) {
    world.world_light_override = Some((level, color));
}

/// Runner-only: pin the real clock of the minute arm to `minutes` past midnight UTC at
/// round 0, one second per round, as the oracle pins `GetRealTime`. The daily save
/// is the oracle runtime's `RebootTime` 09:00 with `Reboot` false (no `main` start):
/// "going down" wording and the 5-minute `CloseGame`.
pub fn pin_real_clock(world: &mut crate::game_world::GameWorld, minutes: u32) {
    let base = i64::from(minutes) * 60;
    world.clock.lab_real_base_unix = Some(base);
    let now = world.clock.real_unix();
    world.server_save = crate::persistence::server_save::ServerSaveController::for_lab(9 * 60, now);
}

/// Runner-only: pin the game clock (`GetTime`) to `minutes` past midnight, as the oracle
/// pins it to noon.
pub fn pin_world_time(world: &mut crate::game_world::GameWorld, minutes: i16) {
    world.world_time_override = Some(minutes);
}
