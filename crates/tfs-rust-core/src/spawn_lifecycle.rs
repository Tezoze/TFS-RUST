//! Spawn placement, respawn consumption, and creature appear/disappear broadcasts.
// C++ reference: `game.cpp` `internalPlaceCreature` / `placeCreature` / `removeCreature`,
// `spawn.cpp` `Spawn::spawnMonster`, `protocolgame.cpp` `sendAddCreature`.
// 772 appear/remove wire: `sending.cc` `SendMapObject` / `SendAddField` / `SendDeleteField`.
// 772 placement: `spawn_placement.rs` (`info.cc` `SearchSpawnField`, `crnonpl.cc` `LoadMonsterhomes`).

use rand::seq::SliceRandom;
use slotmap::Key;
use std::sync::Arc;
use tfs_rust_common::ConnId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::{BloodType, CombatType, Direction, SkullType, ZoneType};
use tfs_rust_content::monsters::{LootBlock, MonsterOutfit, MonsterType};
use tfs_rust_content::npcs::{DialoguePolicy, NpcAppearance};
use tfs_rust_net::codec::wire::{ItemTemplateArgs, TextWindowWire};
use tfs_rust_net::creature_known::check_creature_known;
use tracing::{debug, info, warn};

use crate::creature::CreatureBase;
use crate::creature::CreatureKind;
use crate::creature::{Monster, MonsterAiConfig, Npc, NpcRuntimeState, Outfit};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::login_out::{build_add_creature_wire, creature_wire_id};
use crate::player_flags::{PLAYER_FLAG_IGNORED_BY_MONSTERS, flags_for_group, has_player_flag};
use crate::return_value::ReturnValue;
use crate::spawn::{SpawnEntryKind, SpawnRequest};
use crate::tile::client_creature_stack_pos;
use crate::walk::{FLAG_IGNOREBLOCKITEM, tile_query_add_creature};

fn direction_from_spawn(dir: Option<u16>) -> Direction {
    match dir.unwrap_or(2) {
        0 => Direction::North,
        1 => Direction::East,
        2 => Direction::South,
        3 => Direction::West,
        _ => Direction::South,
    }
}

fn monster_outfit_to_base(o: &MonsterOutfit) -> Outfit {
    Outfit {
        look_type: o.look_type,
        look_head: o.look_head,
        look_body: o.look_body,
        look_legs: o.look_legs,
        look_feet: o.look_feet,
        look_addons: o.look_addons,
    }
}

/// Spawn-time copy of a monster type: combat/AI snapshot + loot, without cloning
/// the full spell/summon/defense tree twice (`MonsterType::clone` then `from_monster_type`).
struct MonsterSpawnFields {
    name: String,
    wire_name: String,
    now_hp: i32,
    max_hp: i32,
    speed: i32,
    outfit: MonsterOutfit,
    ai_config: MonsterAiConfig,
    experience: u32,
    corpse_id: u16,
    blood: BloodType,
    loot: Vec<LootBlock>,
}

fn monster_spawn_fields(t: &MonsterType) -> MonsterSpawnFields {
    let max_hp = t.health_max.max(1) as i32;
    let now_hp = if t.health_now > 0 {
        t.health_now as i32
    } else {
        max_hp
    };
    MonsterSpawnFields {
        name: t.name.clone(),
        wire_name: crate::login_out::monster_wire_name(&t.name, &t.name_description),
        now_hp,
        max_hp,
        speed: t.speed,
        outfit: t.outfit.clone(),
        ai_config: MonsterAiConfig::from_monster_type(t),
        experience: t.experience,
        corpse_id: t.outfit.corpse_id,
        blood: t.blood_type(),
        loot: t.loot.clone(),
    }
}

pub(crate) fn npc_appearance_to_outfit(a: &NpcAppearance) -> Outfit {
    Outfit {
        look_type: i32::from(a.look_type),
        look_head: i32::from(a.look_head),
        look_body: i32::from(a.look_body),
        look_legs: i32::from(a.look_legs),
        look_feet: i32::from(a.look_feet),
        look_addons: i32::from(a.look_addons),
    }
}

/// Resolve spawn XML name → definition (case-insensitive).
///
/// TVP-era spawn files sometimes append `" npc"` (`cobra npc`); strip that once
/// if the primary lookup misses.
pub(crate) fn resolve_npc_definition(
    db: &tfs_rust_content::npcs::NpcDatabase,
    name: &str,
) -> Option<std::sync::Arc<tfs_rust_content::npcs::NpcDefinition>> {
    if let Some(d) = db.get_by_name(name) {
        return Some(Arc::clone(d));
    }
    let lower = name.to_ascii_lowercase();
    if let Some(stem) = lower.strip_suffix(" npc")
        && !stem.is_empty()
    {
        return db.get_by_name(stem).map(Arc::clone);
    }
    None
}

const EXTENDED_REL: [(i32, i32); 13] = [
    (0, -2),
    (-1, -1),
    (0, -1),
    (1, -1),
    (-2, 0),
    (-1, 0),
    (1, 0),
    (2, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
    (0, 2),
    (0, 0),
];

const NORMAL_REL: [(i32, i32); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

fn offset_position(center: Position, dx: i32, dy: i32) -> Position {
    Position::new(
        (center.x as i32 + dx).max(0) as u16,
        (center.y as i32 + dy).max(0) as u16,
        center.z,
    )
}

/// Chebyshev ring offsets inside `radius`, excluding (0, 0) (handled separately).
fn spawn_radius_offsets(radius: i32) -> Vec<(i32, i32)> {
    let r = radius.clamp(1, 30);
    let mut out = Vec::new();
    for dx in -r..=r {
        for dy in -r..=r {
            if dx == 0 && dy == 0 {
                continue;
            }
            if dx.abs().max(dy.abs()) <= r {
                out.push((dx, dy));
            }
        }
    }
    out
}

impl GameWorld {
    /// C++ `Spawns::startup` — force-spawn all slots once after map load (`spawn.cpp` ~197).
    pub fn startup_spawns(&mut self) {
        if self.spawns.started {
            return;
        }
        let requests = self.spawns.startup_requests();
        let slot_count = requests.len();
        let creatures_before = self.creatures.len();
        for req in requests {
            self.process_spawn_request(req);
        }
        let placed = self.creatures.len().saturating_sub(creatures_before);
        info!(
            spawn_slots = slot_count,
            creatures_placed = placed,
            "startup spawns finished"
        );
        self.spawns.started = true;
    }

    /// Execute one spawn plan entry from [`crate::spawn::SpawnManager`].
    pub fn process_spawn_request(&mut self, req: SpawnRequest) {
        if self
            .spawns
            .slot(req.slot_index)
            .and_then(|s| s.current)
            .is_some()
        {
            return;
        }

        let Some(slot) = self.spawns.slot(req.slot_index).cloned() else {
            return;
        };
        let radius = slot.radius;
        match &slot.entry {
            SpawnEntryKind::Npc { name } => {
                let _ = self.spawn_npc(
                    name,
                    slot.position,
                    direction_from_spawn(slot.direction),
                    slot.position,
                    req.slot_index,
                    radius,
                    req.startup,
                    req.startup,
                );
            }
            SpawnEntryKind::Monster { .. } | SpawnEntryKind::Monsters { .. } => {
                let Some(name) = req.monster_name else {
                    return;
                };
                let _ = self.spawn_monster(
                    &name,
                    slot.position,
                    direction_from_spawn(slot.direction),
                    slot.position,
                    req.slot_index,
                    radius,
                    req.startup,
                    req.startup,
                );
            }
        }
    }

    /// Poll respawn timers — C++ `ProcessMonsterhomes` (`crnonpl.cc:1409`).
    /// `now_round` is `RoundNr` after Other increments (`main.cc:350–354`).
    pub fn poll_spawn_respawns(&mut self, now_round: u32) {
        if !self.spawns.should_run_check(now_round) {
            return;
        }
        let homes = self.spawns.due_home_indices(now_round);
        self.spawns.mark_checked(now_round);
        for home_index in homes {
            let Some(slot_index) = self.spawns.empty_slot_in_home(home_index) else {
                continue;
            };
            if self
                .spawns
                .slot(slot_index)
                .and_then(|s| s.current)
                .is_some()
            {
                continue;
            }
            let blocked = self
                .spawns
                .slot(slot_index)
                .map(|s| self.spawn_find_player(s.position))
                .unwrap_or(false);
            let stall_on_player =
                self.mechanics.profile.spawn_near_player == crate::formulas::SpawnNearPlayer::Block;
            if blocked && stall_on_player {
                let regen = self
                    .spawns
                    .homes
                    .get(home_index)
                    .map(|h| h.spawntime_ms)
                    .unwrap_or(0);
                let delay = crate::spawn::ms_to_rounds(self.compute_respawn_delay_ms(regen));
                self.spawns.arm_home(home_index, now_round, delay);
                continue;
            }
            let Some(slot) = self.spawns.slot(slot_index).cloned() else {
                continue;
            };
            if let Some(req) = crate::spawn::build_spawn_request(slot_index, &slot, false) {
                self.process_spawn_request(req);
            }
            let act_max = self
                .spawns
                .homes
                .get(home_index)
                .map(|h| (h.act_monsters, h.max_monsters));
            if let Some((act, max)) = act_max
                && act < max
            {
                let regen = self
                    .spawns
                    .homes
                    .get(home_index)
                    .map(|h| h.spawntime_ms)
                    .unwrap_or(0);
                let delay = crate::spawn::ms_to_rounds(self.compute_respawn_delay_ms(regen));
                self.spawns.arm_home(home_index, now_round, delay);
            }
        }
    }

    /// C++ `Spawn::findPlayer` — player on spawn tile blocks respawn (`spawn.cpp` ~256).
    pub fn spawn_find_player(&self, pos: Position) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        for &cid in tile.body().creatures() {
            let Some(CreatureKind::Player(p)) = self.creatures.get(cid) else {
                continue;
            };
            if p.ghost_mode {
                continue;
            }
            let flags = flags_for_group(&self.groups, p.group_id);
            if has_player_flag(flags, PLAYER_FLAG_IGNORED_BY_MONSTERS) {
                continue;
            }
            return true;
        }
        false
    }

    /// C++ `Spawn::spawnMonster` + `Game::internalPlaceCreature` / `placeCreature`.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_monster(
        &mut self,
        name: &str,
        center: Position,
        dir: Direction,
        spawn_pos: Position,
        slot_index: usize,
        spawn_radius: i32,
        startup: bool,
        extended_pos: bool,
    ) -> Option<CreatureId> {
        if self.monsters_db.get_by_name(name).is_none() {
            warn!(monster = %name, "spawn: unknown monster type");
            return None;
        }
        if !self.events.on_monster_spawn(name, center, startup) {
            return None;
        }
        let mtype = self
            .monsters_db
            .get_by_name(name)
            .map(monster_spawn_fields)?;

        let base = CreatureBase {
            name: mtype.name.clone(),
            position: center,
            direction: dir,
            health: mtype.now_hp,
            max_health: mtype.max_hp,
            outfit: monster_outfit_to_base(&mtype.outfit),
            speed: mtype.speed,
            base_speed: mtype.speed,
            var_speed: 0,
            skull: SkullType::None,
            drunkenness: 0,
            active_conditions: Vec::new(),
            walk_queue: Default::default(),
            walk_destinations: Default::default(),
            last_step: None,
            last_step_cost: 1,
            last_step_ground_speed: 150,
            next_wakeup: None,
            last_step_server_ms: None,
            earliest_walk_server_ms: 0,
            earliest_spell_server_ms: 0,
            earliest_multiuse_server_ms: 0,
            cancel_next_walk: false,
            force_update_follow_path: false,
            walk_update_ticks: 0,
            is_updating_path: false,
            has_follow_path: false,
            movement_blocked: false,
            stairhop_blocked_until: None,
            follow_target: None,
            attack_target: None,
            master: None,
            master_is_player: false,
            summoned_creatures: 0,
            damage_map: Default::default(),
            last_hit_by: None,
            last_damage_type: CombatType::Physical,
            poison_damage_origin: None,
            fire_damage_origin: None,
            energy_damage_origin: None,
            earliest_attack_ms: 0,
            latest_attack_round: 0,
            earliest_defend_ms: 0,
            last_defend_ms: 0,
            learning_points: 0,
            todo: Default::default(),
            chase_mode: Default::default(),
            last_auto_walk_armed_ms: u64::MAX,
            drop_loot: true,
            skill_loss: true,
            is_dead: false,
            logging_out: false,
            logout_allowed: false,
        };

        let cid = self
            .creatures
            .insert(CreatureKind::Monster(Monster::with_config(
                base,
                spawn_pos,
                mtype.ai_config,
            )));
        crate::login_out::assign_creature_wire_id(self, cid);
        // CipSoft `TMonsterhome::Radius` — per-home roam leash (`crnonpl.cc:2157`). Carried from the
        // spawn zone radius; ≤0 (TVP `-1` / no radius) falls back to the global despawn radius.
        if let Some(CreatureKind::Monster(m)) = self.creatures.get_mut(cid) {
            m.home_radius = spawn_radius;
        }

        // TFS `placeCreature(..., force)` is true on startup; Classic772Bfs ignores `forced`
        // (`SearchSpawnField` has no force path). Never invert — `!startup` made respawns
        // treat every ground tile as placeable (walls).
        let placed = self.place_spawn_creature(
            cid,
            slot_index,
            center,
            spawn_radius,
            startup,
            startup,
            extended_pos,
        );
        if !placed {
            // C++ `ProcessMonsterhomes` silently skips when `MaxRadius < 0` (player nearby) or
            // `SearchSpawnField` finds no valid tile (`crnonpl.cc:1457-1483`). No warning is
            // emitted — the timer is simply reset via `StartMonsterhomeTimer`. Use `debug` to
            // avoid log spam when a player stands near a spawn point after killing the monster.
            debug!(
                monster = %name,
                ?center,
                spawn_radius,
                "could not place spawned monster on map"
            );
            self.unindex_creature_wire(cid);
            self.creatures.remove(cid);
            let regen = self
                .spawns
                .slot(slot_index)
                .map(|s| s.spawntime_ms)
                .unwrap_or(0);
            let delay = crate::spawn::ms_to_rounds(self.compute_respawn_delay_ms(regen));
            self.spawns.stall_respawn(slot_index, self.round_nr, delay);
            return None;
        }

        self.spawns.on_creature_spawned(slot_index, cid);
        self.spawn_slot_by_creature.insert(cid, slot_index);
        // TVP `internalPlaceCreature` at boot does not run appear-self / target-list /
        // ToDoYield (`spawn.cpp` startup, `game.cpp` ~498-511). Respawn still does.
        if !startup {
            self.monster_on_creature_appear_self(cid);
        }

        // Phase 3: both eras run the 772 spawn loot / combat recompute path.
        {
            if let Some(CreatureKind::Monster(m)) = self.creatures.get_mut(cid) {
                m.experience = mtype.experience;
                m.corpse_id = mtype.corpse_id;
                m.wire_name = Some(mtype.wire_name.clone());
                m.blood = mtype.blood;
            }
            self.finish_monster_spawn(cid, &mtype.loot, startup, false);
        }

        if !startup {
            let pos = self
                .creatures
                .get(cid)
                .map(|k| k.position())
                .unwrap_or(center);
            self.broadcast_creature_appear(cid, pos);
            self.broadcast_magic_effect(pos, 4);
        }

        Some(cid)
    }

    /// NPC spawn from spawn XML — no respawn timer (C++ `Spawns::startup` NPC path).
    /// Resolves `name` case-insensitively against [`GameWorld::npcs_db`] (NPC-3).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_npc(
        &mut self,
        name: &str,
        center: Position,
        dir: Direction,
        _spawn_pos: Position,
        slot_index: usize,
        spawn_radius: i32,
        startup: bool,
        extended_pos: bool,
    ) -> Option<CreatureId> {
        let def = match resolve_npc_definition(&self.npcs_db, name) {
            Some(d) => d,
            None => {
                warn!(
                    npc = %name,
                    ?center,
                    "spawn: unknown NPC type"
                );
                return None;
            }
        };

        let max_hp = def.health_max.max(1) as i32;
        let speed = i32::from(def.movement.speed.max(1));
        let policy = def
            .dialogue
            .as_ref()
            .map(|d| d.policy)
            .unwrap_or(DialoguePolicy::QueuedSingleFocus);

        let base = CreatureBase {
            name: def.name.clone(),
            position: center,
            direction: dir,
            health: max_hp,
            max_health: max_hp,
            outfit: npc_appearance_to_outfit(&def.appearance),
            speed,
            base_speed: speed,
            var_speed: 0,
            skull: SkullType::None,
            drunkenness: 0,
            active_conditions: Vec::new(),
            walk_queue: Default::default(),
            walk_destinations: Default::default(),
            last_step: None,
            last_step_cost: 1,
            last_step_ground_speed: 150,
            next_wakeup: None,
            last_step_server_ms: None,
            earliest_walk_server_ms: 0,
            earliest_spell_server_ms: 0,
            earliest_multiuse_server_ms: 0,
            cancel_next_walk: false,
            force_update_follow_path: false,
            walk_update_ticks: 0,
            is_updating_path: false,
            has_follow_path: false,
            movement_blocked: false,
            stairhop_blocked_until: None,
            follow_target: None,
            attack_target: None,
            master: None,
            master_is_player: false,
            summoned_creatures: 0,
            damage_map: Default::default(),
            last_hit_by: None,
            last_damage_type: CombatType::Physical,
            poison_damage_origin: None,
            fire_damage_origin: None,
            energy_damage_origin: None,
            earliest_attack_ms: 0,
            latest_attack_round: 0,
            earliest_defend_ms: 0,
            last_defend_ms: 0,
            learning_points: 0,
            todo: Default::default(),
            chase_mode: Default::default(),
            last_auto_walk_armed_ms: u64::MAX,
            drop_loot: true,
            skill_loss: true,
            is_dead: false,
            logging_out: false,
            logout_allowed: false,
        };

        let cid = self.creatures.insert(CreatureKind::Npc(Npc {
            base,
            definition: def.id,
            speech_bubble: def.speech_bubble,
            wire_id: 0,
            runtime: NpcRuntimeState::at_home(center, def.movement.radius, policy),
        }));
        crate::login_out::assign_creature_wire_id(self, cid);

        let placed = self.place_spawn_creature(
            cid,
            slot_index,
            center,
            spawn_radius,
            startup,
            startup,
            extended_pos,
        );
        if !placed {
            warn!(
                npc = %def.name,
                ?center,
                spawn_radius,
                "could not place spawned NPC on map"
            );
            self.unindex_creature_wire(cid);
            self.creatures.remove(cid);
            return None;
        }

        // Placement may offset from center — pin home to the final tile.
        if let Some(CreatureKind::Npc(n)) = self.creatures.get_mut(cid) {
            n.runtime.home_position = n.base.position;
        }

        self.spawns.on_creature_spawned(slot_index, cid);
        self.spawn_slot_by_creature.insert(cid, slot_index);

        // C++ `TNPC` ctor ends with `ToDoYield` so IdleStimulus (roam/sleep) can run
        // (`crnonpl.cc:1665`).
        self.creature_todo_yield(cid);

        if !startup {
            let pos = self
                .creatures
                .get(cid)
                .map(|k| k.position())
                .unwrap_or(center);
            self.broadcast_creature_appear(cid, pos);
            self.broadcast_magic_effect(pos, 4);
        }

        if let Some(cb) = def.on_appear {
            crate::lua_scope::fire_npc_appear(self, cid, cb);
        }

        Some(cid)
    }

    /// `Game.createMonster` — PC-3a Gap 5. Like [`Self::spawn_monster`] without a spawn slot.
    /// C++ `luascript.cpp` `luaGameCreateMonster` → `Monster::createMonster` + `placeCreature`.
    pub fn lua_script_create_monster(
        &mut self,
        name: &str,
        x: u16,
        y: u16,
        z: u8,
        extended: bool,
        force: bool,
    ) -> Result<Option<u64>, String> {
        let center = Position { x, y, z };
        let Some(mtype) = self.monsters_db.get_by_name(name).map(monster_spawn_fields) else {
            return Ok(None);
        };
        let base = CreatureBase {
            name: mtype.name.clone(),
            position: center,
            direction: Direction::South,
            health: mtype.now_hp,
            max_health: mtype.max_hp,
            outfit: monster_outfit_to_base(&mtype.outfit),
            speed: mtype.speed,
            base_speed: mtype.speed,
            var_speed: 0,
            skull: SkullType::None,
            drunkenness: 0,
            active_conditions: Vec::new(),
            walk_queue: Default::default(),
            walk_destinations: Default::default(),
            last_step: None,
            last_step_cost: 1,
            last_step_ground_speed: 150,
            next_wakeup: None,
            last_step_server_ms: None,
            earliest_walk_server_ms: 0,
            earliest_spell_server_ms: 0,
            earliest_multiuse_server_ms: 0,
            cancel_next_walk: false,
            force_update_follow_path: false,
            walk_update_ticks: 0,
            is_updating_path: false,
            has_follow_path: false,
            movement_blocked: false,
            stairhop_blocked_until: None,
            follow_target: None,
            attack_target: None,
            master: None,
            master_is_player: false,
            summoned_creatures: 0,
            damage_map: Default::default(),
            last_hit_by: None,
            last_damage_type: CombatType::Physical,
            poison_damage_origin: None,
            fire_damage_origin: None,
            energy_damage_origin: None,
            earliest_attack_ms: 0,
            latest_attack_round: 0,
            earliest_defend_ms: 0,
            last_defend_ms: 0,
            learning_points: 0,
            todo: Default::default(),
            chase_mode: Default::default(),
            last_auto_walk_armed_ms: u64::MAX,
            drop_loot: true,
            skill_loss: true,
            is_dead: false,
            logging_out: false,
            logout_allowed: false,
        };
        let cid = self
            .creatures
            .insert(CreatureKind::Monster(Monster::with_config(
                base,
                center,
                mtype.ai_config,
            )));
        crate::login_out::assign_creature_wire_id(self, cid);
        if let Some(CreatureKind::Monster(m)) = self.creatures.get_mut(cid) {
            m.experience = mtype.experience;
            m.corpse_id = mtype.corpse_id;
            m.wire_name = Some(mtype.wire_name.clone());
            m.blood = mtype.blood;
        }
        if !self.find_and_place_creature_tfs(cid, center, extended, force, 0) {
            self.unindex_creature_wire(cid);
            self.creatures.remove(cid);
            return Ok(None);
        }
        let placed = self
            .creatures
            .get(cid)
            .map(|k| k.position())
            .unwrap_or(center);
        self.monster_on_creature_appear_self(cid);
        self.broadcast_creature_appear(cid, placed);
        self.finish_monster_spawn(cid, &mtype.loot, false, true);
        Ok(Some(cid.data().as_ffi()))
    }

    /// `Game.createNpc(name, pos[, force])` — TFS `luaGameCreateNpc` (no spawn slot).
    pub fn lua_script_create_npc(
        &mut self,
        name: &str,
        x: u16,
        y: u16,
        z: u8,
        force: bool,
    ) -> Result<Option<u64>, String> {
        let center = Position { x, y, z };
        let Some(def) = resolve_npc_definition(&self.npcs_db, name) else {
            return Ok(None);
        };
        let max_hp = def.health_max.max(1) as i32;
        let speed = i32::from(def.movement.speed.max(1));
        let policy = def
            .dialogue
            .as_ref()
            .map(|d| d.policy)
            .unwrap_or(DialoguePolicy::QueuedSingleFocus);
        let base = CreatureBase {
            name: def.name.clone(),
            position: center,
            direction: Direction::South,
            health: max_hp,
            max_health: max_hp,
            outfit: npc_appearance_to_outfit(&def.appearance),
            speed,
            base_speed: speed,
            var_speed: 0,
            skull: SkullType::None,
            drunkenness: 0,
            active_conditions: Vec::new(),
            walk_queue: Default::default(),
            walk_destinations: Default::default(),
            last_step: None,
            last_step_cost: 1,
            last_step_ground_speed: 150,
            next_wakeup: None,
            last_step_server_ms: None,
            earliest_walk_server_ms: 0,
            earliest_spell_server_ms: 0,
            earliest_multiuse_server_ms: 0,
            cancel_next_walk: false,
            force_update_follow_path: false,
            walk_update_ticks: 0,
            is_updating_path: false,
            has_follow_path: false,
            movement_blocked: false,
            stairhop_blocked_until: None,
            follow_target: None,
            attack_target: None,
            master: None,
            master_is_player: false,
            summoned_creatures: 0,
            damage_map: Default::default(),
            last_hit_by: None,
            last_damage_type: CombatType::Physical,
            poison_damage_origin: None,
            fire_damage_origin: None,
            energy_damage_origin: None,
            earliest_attack_ms: 0,
            latest_attack_round: 0,
            earliest_defend_ms: 0,
            last_defend_ms: 0,
            learning_points: 0,
            todo: Default::default(),
            chase_mode: Default::default(),
            last_auto_walk_armed_ms: u64::MAX,
            drop_loot: true,
            skill_loss: true,
            is_dead: false,
            logging_out: false,
            logout_allowed: false,
        };
        let cid = self.creatures.insert(CreatureKind::Npc(Npc {
            base,
            definition: def.id,
            speech_bubble: def.speech_bubble,
            wire_id: 0,
            runtime: NpcRuntimeState::at_home(center, def.movement.radius, policy),
        }));
        crate::login_out::assign_creature_wire_id(self, cid);
        if !self.find_and_place_creature_tfs(cid, center, false, force, 0) {
            self.unindex_creature_wire(cid);
            self.creatures.remove(cid);
            return Ok(None);
        }
        if let Some(CreatureKind::Npc(n)) = self.creatures.get_mut(cid) {
            n.runtime.home_position = n.base.position;
        }
        let placed = self
            .creatures
            .get(cid)
            .map(|k| k.position())
            .unwrap_or(center);
        self.broadcast_creature_appear(cid, placed);
        self.creature_todo_yield(cid);
        if let Some(cb) = def.on_appear {
            crate::lua_scope::fire_npc_appear(self, cid, cb);
        }
        Ok(Some(cid.data().as_ffi()))
    }

    /// `creature:addSummon(monster)` — PC-3a Gap 5. Sets master; clears target/follow.
    pub fn lua_script_add_summon(
        &mut self,
        master_u64: u64,
        summon_u64: u64,
    ) -> Result<bool, String> {
        let master = self
            .resolve_creature_u64(master_u64)
            .ok_or_else(|| "addSummon: master not found".to_string())?;
        let summon = self
            .resolve_creature_u64(summon_u64)
            .ok_or_else(|| "addSummon: summon not found".to_string())?;
        let master_is_player = matches!(self.creatures.get(master), Some(CreatureKind::Player(_)));
        let previous_master = self.creatures.get(summon).and_then(|k| k.base().master);
        {
            let Some(CreatureKind::Monster(m)) = self.creatures.get_mut(summon) else {
                return Ok(false);
            };
            m.base.clear_targets();
            m.base.bind_master(master, master_is_player);
            m.base.drop_loot = false;
            m.base.skill_loss = false;
        }
        if previous_master != Some(master) {
            if let Some(previous) = previous_master {
                self.note_summon_released(previous);
            }
            self.note_summon_bound(master);
        }
        Ok(true)
    }

    /// 772 `SearchSummonField` — `info.cc:1118`. Picks a nearby free tile for `TSummonImpact`.
    ///
    /// Gates: BANK, !UNPASS, !AVOID, !PZ, !House, ThrowPossible from origin. Tie-break =
    /// `random(0, 99)` keeping the highest roll (`info.cc:1124–1140`).
    pub(crate) fn search_summon_field(&self, origin: Position, distance: i32) -> Option<Position> {
        let mut best: Option<(Position, i32)> = None;
        for dy in -distance..=distance {
            for dx in -distance..=distance {
                let tie = self.parity_random(0, 99);
                if best.is_some_and(|(_, b)| tie <= b) {
                    continue;
                }
                let x = origin.x as i32 + dx;
                let y = origin.y as i32 + dy;
                if x < 0 || y < 0 || x > i32::from(u16::MAX) || y > i32::from(u16::MAX) {
                    continue;
                }
                let pos = Position::new(x as u16, y as u16, origin.z);
                if !self.summon_field_tile_ok(origin, pos) {
                    continue;
                }
                best = Some((pos, tie));
            }
        }
        best.map(|(p, _)| p)
    }

    fn summon_field_tile_ok(&self, origin: Position, pos: Position) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        if matches!(tile, crate::tile::Tile::House(_)) {
            return false;
        }
        if tile.body().zone == ZoneType::Protection {
            return false;
        }
        let chain = tile.body().map_object_chain();
        let Some(crate::tile::MapStackEntry::Ground(server_id)) = chain.first() else {
            return false;
        };
        if !self.items_db.is_terrain_bank(*server_id)
            || self.items_db.is_unpassable_for_field(*server_id)
        {
            return false;
        }
        // Any stack object with AVOID / UNPASS blocks (decompile `!CoordinateFlag(…, AVOID)`).
        for entry in &chain {
            match entry {
                crate::tile::MapStackEntry::Ground(sid) => {
                    if self.items_db.is_avoid_hazard(*sid) {
                        return false;
                    }
                }
                crate::tile::MapStackEntry::Item(item_id) => {
                    let Some(item) = self.items.get(*item_id) else {
                        return false;
                    };
                    let sid = item.item_type;
                    if self.items_db.is_avoid_hazard(sid)
                        || self.items_db.is_unpassable_for_field(sid)
                    {
                        return false;
                    }
                }
                crate::tile::MapStackEntry::Creature(_) => {}
            }
        }
        if !tile.body().creatures().is_empty() {
            return false;
        }
        self.monster_sight_clear(origin, pos)
    }

    /// 772 `TSummonImpact::handleField` → `CreateMonster(…, MasterID, ShowEffect)` —
    /// `magic.cc:385–395`, `crnonpl.cc:3158`.
    ///
    /// `search_origin` is the field tile from `ExecuteCircleSpell` (Origin r=0 = actor).
    /// `SearchSummonField` → `SearchFreeField` nudge → place; wire `EFFECT_ENERGY` (11).
    pub(crate) fn monster_create_summon(
        &mut self,
        master_id: CreatureId,
        race_name: &str,
        force: bool,
        search_origin: Position,
    ) -> Option<CreatureId> {
        if !self.creatures.contains_key(master_id) {
            return None;
        }
        // `TMonster` ctor reparents summon-of-summon up to the wild/player ancestor
        // (`crnonpl.cc:2012–2028`). CASTING still only *builds* IMPACT_SUMMON when Master==0.
        let effective_master = self.effective_summon_master(master_id)?;
        let master_is_player = matches!(
            self.creatures.get(effective_master),
            Some(CreatureKind::Player(_))
        );
        let summon_field = self.search_summon_field(search_origin, 2)?;
        // `CreateMonster` ignores `SearchFreeField` failure — keep SearchSummonField coords
        // (`crnonpl.cc:3169`).
        let place_at = self
            .search_free_field(summon_field, 2)
            .unwrap_or(summon_field);
        self.monster_create_summon_at(
            effective_master,
            master_is_player,
            race_name,
            force,
            place_at,
        )
    }

    /// `new TMonster(Race, x, y, z, 0, MasterID)` plus `CreateMonster`'s `EFFECT_ENERGY`
    /// (`crnonpl.cc:3190-3206`) once the field is chosen.
    pub(crate) fn monster_create_summon_at(
        &mut self,
        effective_master: CreatureId,
        master_is_player: bool,
        race_name: &str,
        force: bool,
        place_at: Position,
    ) -> Option<CreatureId> {
        let mtype = self
            .monsters_db
            .get_by_name(race_name)
            .map(monster_spawn_fields)?;
        let base = CreatureBase {
            name: mtype.name.clone(),
            position: place_at,
            direction: Direction::South,
            health: mtype.now_hp,
            max_health: mtype.max_hp,
            outfit: monster_outfit_to_base(&mtype.outfit),
            speed: mtype.speed,
            base_speed: mtype.speed,
            var_speed: 0,
            skull: SkullType::None,
            drunkenness: 0,
            active_conditions: Vec::new(),
            walk_queue: Default::default(),
            walk_destinations: Default::default(),
            last_step: None,
            last_step_cost: 1,
            last_step_ground_speed: 150,
            next_wakeup: None,
            last_step_server_ms: None,
            earliest_walk_server_ms: 0,
            earliest_spell_server_ms: 0,
            earliest_multiuse_server_ms: 0,
            cancel_next_walk: false,
            force_update_follow_path: false,
            walk_update_ticks: 0,
            is_updating_path: false,
            has_follow_path: false,
            movement_blocked: false,
            stairhop_blocked_until: None,
            follow_target: None,
            attack_target: None,
            master: Some(effective_master),
            master_is_player,
            summoned_creatures: 0,
            damage_map: Default::default(),
            last_hit_by: None,
            last_damage_type: CombatType::Physical,
            poison_damage_origin: None,
            fire_damage_origin: None,
            energy_damage_origin: None,
            earliest_attack_ms: 0,
            latest_attack_round: 0,
            earliest_defend_ms: 0,
            last_defend_ms: 0,
            learning_points: 0,
            todo: Default::default(),
            chase_mode: Default::default(),
            last_auto_walk_armed_ms: u64::MAX,
            drop_loot: false,
            skill_loss: true,
            is_dead: false,
            logging_out: false,
            logout_allowed: false,
        };
        let cid = self
            .creatures
            .insert(CreatureKind::Monster(Monster::with_config(
                base,
                place_at,
                mtype.ai_config,
            )));
        crate::login_out::assign_creature_wire_id(self, cid);
        if let Some(CreatureKind::Monster(m)) = self.creatures.get_mut(cid) {
            // Summons do not grant XP / drop loot (`setDropLoot(false)` / master gate).
            m.experience = 0;
            m.corpse_id = mtype.corpse_id;
            m.wire_name = Some(mtype.wire_name.clone());
            m.blood = mtype.blood;
        }
        if !self.find_and_place_creature_tfs(cid, place_at, false, force, 0) {
            self.unindex_creature_wire(cid);
            self.creatures.remove(cid);
            return None;
        }
        // `CreateMonster` ShowEffect → `EFFECT_ENERGY` (`enums.hh` = 11).
        let placed = self
            .creatures
            .get(cid)
            .map(|k| k.position())
            .unwrap_or(place_at);
        // Same order as `spawn_monster` (non-startup): AI bookkeeping → spectator AddCreature → effect.
        // Skipping `broadcast_creature_appear` left clients with Move/effect for an unknown id → crash.
        self.monster_on_creature_appear_self(cid);
        self.broadcast_creature_appear(cid, placed);
        self.broadcast_magic_effect(placed, 11);
        self.finish_monster_spawn(cid, &mtype.loot, false, true);
        self.note_summon_bound(effective_master);
        Some(cid)
    }

    /// Player summon spell — `SearchSummonField` plus `GetRaceSummonCost` and the
    /// `CheckMana` 1000 ms spell delay (`magic.cc:770`).
    pub fn lua_script_summon_creature(&mut self, master_u64: u64, name: &str) -> Option<u64> {
        let master = self.resolve_creature_u64(master_u64)?;
        let origin = self.creatures.get(master)?.position();
        let cost = self
            .monsters_db
            .get_by_name(name)
            .map(|m| m.mana_cost)
            .unwrap_or(0);
        let summon = self.monster_create_summon(master, name, true, origin)?;
        if matches!(self.creatures.get(master), Some(CreatureKind::Player(_))) {
            let infinite =
                self.player_has_flag(master, crate::player_flags::PLAYER_FLAG_HAS_INFINITE_MANA);
            if !infinite && cost > 0 {
                let _ = self.lua_script_player_add_mana(master_u64, -(cost as i32));
                let _ = self.lua_script_player_add_mana_spent(master_u64, u64::from(cost));
            }
            let now = self.server_ms;
            if let Some(k) = self.creatures.get_mut(master) {
                k.base_mut().delay_spell_ms(now, 1000);
            }
        }
        Some(summon.data().as_ffi())
    }

    /// 772 `TMonster` master-chain walk (`crnonpl.cc:2012–2028`).
    ///
    /// Rebases summon-of-summon up to the first non-monster-summon ancestor (wild monster or
    /// player). Returns `None` if the chain is broken (missing creature).
    fn effective_summon_master(&self, master_id: CreatureId) -> Option<CreatureId> {
        let mut current = master_id;
        for _ in 0..8 {
            match self.creatures.get(current) {
                Some(CreatureKind::Monster(m)) if m.base.master.is_some() => {
                    tracing::debug!(
                        ?current,
                        parent = ?m.base.master,
                        "CreateMonster: reparent summon-of-summon to grandparent"
                    );
                    current = m.base.master?;
                }
                Some(_) => return Some(current),
                None => return None,
            }
        }
        Some(current)
    }

    /// `creature:move(tile, flags)` — returns true on `RETURNVALUE_NOERROR`.
    pub fn lua_script_creature_move_to_tile(
        &mut self,
        creature_u64: u64,
        x: u16,
        y: u16,
        z: u8,
        flags: u32,
    ) -> Result<bool, String> {
        use crate::return_value::ReturnValue;
        use crate::walk::{internal_teleport_player, tile_query_add_creature};
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "move: creature not found".to_string())?;
        let dest = Position { x, y, z };
        let Some(tile) = self.map.get_tile(dest) else {
            return Ok(false);
        };
        if tile_query_add_creature(self, tile, cid, flags) != ReturnValue::NoError {
            return Ok(false);
        }
        // Prefer teleport semantics for floor change / levitate (ignore walk path).
        if let Some(conn) = self.conn_for_creature(cid) {
            let ret = internal_teleport_player(self, conn, cid, dest, false);
            return Ok(ret == ReturnValue::NoError);
        }
        // Non-player: move on map directly.
        let old = self
            .creatures
            .get(cid)
            .map(|k| k.position())
            .ok_or_else(|| "move: creature missing".to_string())?;
        self.move_creature_on_map(cid, old, dest);
        self.flush_pending_creature_step_events();
        Ok(true)
    }

    /// `creature:teleportTo(pos[, pushMovement])`.
    ///
    /// C++ reference: `luascript.cpp` `luaCreatureTeleportTo` → `Game::internalTeleport`
    /// (`game.cpp` ~1784) with `Map::moveCreature(..., !pushMovement)`. When
    /// `push_movement` and destination is adjacent, clients get a walk animation
    /// (doors.lua quest/level doors); otherwise the teleport blink path.
    pub fn lua_script_creature_teleport(
        &mut self,
        creature_u64: u64,
        x: u16,
        y: u16,
        z: u8,
        push_movement: bool,
    ) -> Result<bool, String> {
        use crate::return_value::ReturnValue;
        use crate::walk::{
            are_in_range_1_1_0, creature_turn_with_broadcast, internal_teleport_player,
            set_direction_from_step_for_kick,
        };
        use tfs_rust_common::enums::Direction;
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "teleportTo: creature not found".to_string())?;
        let dest = Position { x, y, z };
        let old = self
            .creatures
            .get(cid)
            .map(|k| k.position())
            .ok_or_else(|| "teleportTo: creature missing".to_string())?;
        if old == dest {
            return Ok(true);
        }

        if let Some(conn) = self.conn_for_creature(cid) {
            let ret = internal_teleport_player(self, conn, cid, dest, push_movement);
            if ret != ReturnValue::NoError {
                return Ok(false);
            }
        } else {
            // Non-player: same forceTeleport = !pushMove rule as Map::moveCreature.
            let has_ground = self
                .map
                .get_tile(dest)
                .map(|t| t.body().ground.is_some())
                .unwrap_or(false);
            let teleport = !push_movement || !has_ground || !are_in_range_1_1_0(old, dest);
            let old_snap = crate::walk::capture_creature_stack_snapshot(self, old);
            if !teleport && let Some(k) = self.creatures.get_mut(cid) {
                set_direction_from_step_for_kick(old, dest, k);
            }
            self.move_creature_on_map(cid, old, dest);
            // Always notify spectators (walk and teleport). Skipping when `teleport` is
            // true dropped z-change packets (`areInRange<1,1,0>` requires `dz==0`), so a
            // hole `doRelocate` / `teleportTo(z+1)` left other clients on the old floor.
            // C++ `Map::moveCreature` still `sendMoveCreature`s on the teleport arm.
            self.broadcast_spectator_move(cid, old, dest, &old_snap);
            self.flush_pending_creature_step_events();
        }

        // C++ `luaCreatureTeleportTo` post-move facing when pushMovement (`luascript.cpp` ~8220–8231).
        if push_movement {
            let dir = if old.x == dest.x {
                if old.y < dest.y {
                    Direction::South
                } else {
                    Direction::North
                }
            } else if old.x > dest.x {
                Direction::West
            } else {
                Direction::East
            };
            creature_turn_with_broadcast(self, cid, dir);
        }
        Ok(true)
    }

    /// `creature:sendTextMessage(type, text)`.
    pub fn lua_script_player_send_text_message(
        &mut self,
        creature_u64: u64,
        msg_class: u8,
        text: String,
    ) -> Result<(), String> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "sendTextMessage: creature not found".to_string())?;
        if let Some(conn) = self.conn_for_creature(cid) {
            let msg = tfs_rust_net::outgoing_extra::send_text_message_simple(msg_class, &text);
            self.enqueue_outgoing(conn, msg.into_bytes());
        }
        Ok(())
    }

    /// `player:registerEvent(name)` / `unregisterEvent(name)` — TFS `Player::registerCreatureEvent`.
    pub fn lua_script_player_register_creature_event(
        &mut self,
        creature_u64: u64,
        name: String,
        register: bool,
    ) -> Result<bool, String> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "registerEvent: creature not found".to_string())?;
        let Some(CreatureKind::Player(player)) = self.creatures.get_mut(cid) else {
            return Ok(false);
        };
        let changed = if register {
            player.registered_creature_events.insert(name)
        } else {
            player.registered_creature_events.remove(&name)
        };
        Ok(changed)
    }

    /// `player:showTextDialog(itemId, text)` — E6. TFS `luaPlayerShowTextDialog`
    /// → `ProtocolGame::sendTextWindow` template-item overload.
    /// 772 wire: `gameserver/src/protocolgame.cpp:1925` (no MARK, no date).
    pub fn lua_script_show_text_dialog(
        &mut self,
        creature_u64: u64,
        item_type: u16,
        text: String,
    ) -> Result<(), String> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "showTextDialog: creature not found".to_string())?;
        let Some(conn) = self.conn_for_creature(cid) else {
            return Ok(());
        };
        self.next_window_text_id = self.next_window_text_id.wrapping_add(1);
        let window_text_id = self.next_window_text_id;
        let client_id = self.items_db.wire_id_for_server(item_type);
        let stackable = self.items_db.stackable_for_server(item_type);
        let splash = self.items_db.is_splash_or_fluid_for_server(item_type);
        let anim = self.items_db.is_animation_for_server(item_type);
        let msg = self.codec.encode_text_window(&TextWindowWire {
            window_text_id,
            item: ItemTemplateArgs {
                client_id,
                count: 1,
                stackable,
                is_splash_or_fluid: splash && !stackable,
                is_animation: anim,
                with_description: false,
            },
            text,
            writer: String::new(),
            written_date: None,
            can_write: false,
            max_text_len: 0,
        });
        self.enqueue_encoded(conn, msg);
        Ok(())
    }

    /// C++ `Map::placeCreature` tile search (`map.cpp` ~183); TVP uses `searchSpawnField` /
    /// `searchFreeField` within spawn radius (`gameserver/src/game.cpp`, `spawn.cpp`).
    pub(crate) fn find_and_place_creature_tfs(
        &mut self,
        cid: CreatureId,
        center: Position,
        extended_pos: bool,
        forced: bool,
        spawn_radius: i32,
    ) -> bool {
        let place_in_pz = self
            .map
            .get_tile(center)
            .map(|t| t.body().zone == ZoneType::Protection)
            .unwrap_or(false);

        let search_radius = spawn_radius.clamp(-1, 30);
        let search_radius = if search_radius < 0 { 1 } else { search_radius };

        let mut found_pos = self.try_creature_tile(cid, center, place_in_pz, forced);

        if found_pos.is_none() {
            let mut rel: Vec<(i32, i32)> = if extended_pos {
                EXTENDED_REL[..12].to_vec()
            } else {
                NORMAL_REL.to_vec()
            };
            let mut rng = rand::rng();
            if extended_pos {
                rel[..4].shuffle(&mut rng);
                rel[4..].shuffle(&mut rng);
            } else {
                rel.shuffle(&mut rng);
            }

            for (dx, dy) in rel {
                let try_pos = offset_position(center, dx, dy);
                if self
                    .try_creature_tile(cid, try_pos, place_in_pz, false)
                    .is_some()
                {
                    found_pos = Some(try_pos);
                    break;
                }
            }
        }

        if found_pos.is_none() && search_radius >= 2 {
            let mut offsets = spawn_radius_offsets(search_radius);
            let mut rng = rand::rng();
            offsets.shuffle(&mut rng);
            for (dx, dy) in offsets {
                let try_pos = offset_position(center, dx, dy);
                if self
                    .try_creature_tile(cid, try_pos, place_in_pz, false)
                    .is_some()
                {
                    found_pos = Some(try_pos);
                    break;
                }
            }
        }

        let Some(pos) = found_pos else {
            return false;
        };

        if let Some(k) = self.creatures.get_mut(cid) {
            k.set_position(pos);
        }
        self.map.register_creature_role_at(pos, cid, true);
        true
    }

    fn try_creature_tile(
        &self,
        cid: CreatureId,
        pos: Position,
        place_in_pz: bool,
        forced: bool,
    ) -> Option<Position> {
        let tile = self.map.get_tile(pos)?;
        if place_in_pz && tile.body().zone != ZoneType::Protection {
            return None;
        }
        // `forced` only sets `FLAG_IGNOREBLOCKITEM` (TFS startup / temple fallback). Never
        // treat a failed `queryAdd` as success — that placed creatures on UNPASS walls.
        let flags = if forced { FLAG_IGNOREBLOCKITEM } else { 0 };
        let ret = tile_query_add_creature(self, tile, cid, flags);
        if ret == ReturnValue::NoError || ret == ReturnValue::PlayerIsNotInvited {
            Some(pos)
        } else {
            None
        }
    }

    /// TVP `CONST_ME_TELEPORT` (`const.h:21`) — `Game::placeCreature` player spawn sparkle
    /// (`game.cpp:537-540`). Self login burst also sends this (772 after icons; 1098 after map).
    const MAGIC_EFFECT_TELEPORT: u8 = 11;

    fn notify_player_login_placed(&mut self, cid: CreatureId) -> Option<Position> {
        let pos = self.creatures.get(cid).map(|k| k.position())?;
        // `Game::placeCreature` spectator `sendAddCreature` then player-only teleport.
        self.broadcast_creature_appear(cid, pos);
        self.broadcast_magic_effect(pos, Self::MAGIC_EFFECT_TELEPORT);
        // `SetOnMap` places the player with `Create`, which ends with
        // `NotifyAllCreatures(OBJECT_CREATED)` (`operate.cc:1219`): a sleeping NPC in
        // range wakes (`TNPC::CreatureMoveStimulus`, `crnonpl.cc:1863-1867`).
        self.npc_dispatch_creature_move(cid, pos, pos, false);
        Some(pos)
    }

    /// Place a player on login — 772 `TCreature::SetOnMap` (`cract.cc:314-358`).
    ///
    /// Saved pos: TFS-shaped `placeCreature` neighbor search (`find_and_place_creature_tfs`).
    /// If that fails, hometown temple is a **Create** onto the temple tile (`CheckMapPlace(0)`),
    /// not a second `queryAdd` (TFS `protocolgame.cpp:258-263` disconnects when the temple is
    /// full; TVP `map.cpp:258-271` `internalAddThing` stacks). `None` only when the temple
    /// map container is missing or has no BANK.
    pub(crate) fn place_player_on_login(
        &mut self,
        cid: CreatureId,
        login_pos: Position,
        town_id: i32,
    ) -> Option<Position> {
        if self.find_and_place_creature_tfs(cid, login_pos, false, false, 0) {
            return self.notify_player_login_placed(cid);
        }

        let temple_pos = self
            .map
            .towns
            .get(&(town_id as u32))
            .map(|t| t.temple_position);

        if let Some(temple) = temple_pos {
            tracing::warn!(
                ?login_pos,
                temple = ?temple,
                town_id,
                "login position unplaceable — falling back to town temple"
            );
            if self.commit_set_on_map_create(cid, temple) {
                return self.notify_player_login_placed(cid);
            }
            tracing::error!(
                ?temple,
                town_id,
                "town temple map container missing — player will be disconnected"
            );
        } else {
            tracing::error!(
                town_id,
                ?login_pos,
                "login position unplaceable and town_id has no temple — player will be disconnected"
            );
        }

        None
    }

    /// Whether `conn` received a full `AddCreature` block for `wire_id`.
    pub(crate) fn is_creature_fully_sent_to_conn(&self, conn: ConnId, wire_id: u32) -> bool {
        self.creature_fully_sent_by_conn
            .get(&conn)
            .is_some_and(|s| s.contains(&wire_id))
    }

    /// C++ `ProtocolGame::sendAddCreature` for one viewer (`protocolgame.cpp` ~2730).
    pub(crate) fn send_creature_appear_to_conn(
        &mut self,
        conn: ConnId,
        viewer: CreatureId,
        cid: CreatureId,
        pos: Position,
    ) -> bool {
        let wire_id = match self.creatures.get(cid) {
            Some(k) => creature_wire_id(cid, k),
            None => return false,
        };
        let stack_raw = self
            .map
            .get_tile(pos)
            .map(|t| client_creature_stack_pos(t.body(), cid))
            .unwrap_or(-1);
        if !(0..10).contains(&stack_raw) {
            tracing::warn!(
                ?cid,
                stack_raw,
                "creature appear stackpos out of range; skipping 0x6A"
            );
            return false;
        }
        let stack_pos = stack_raw as u8;
        let mut known = self.take_known_creatures_for_send(conn);
        self.reconcile_known_creatures_for_send(conn, &mut known);
        let mut can_see = |id: u32| self.can_see_creature_for_known_set(viewer, id);
        let limit = self.codec.caps().known_creature_limit as usize;
        let (known_flag, remove_known) =
            check_creature_known(wire_id, &mut known, &mut can_see, limit);
        let mut wire = build_add_creature_wire(self, cid, viewer);
        wire.apply_known_check(known_flag, remove_known);
        wire.id = wire_id;
        let packet = self
            .codec
            .encode_add_tile_creature(pos, stack_pos, &wire, false)
            .into_bytes();
        // Commit keeps `remove_known` eviction in both sets (table slot reuse).
        self.commit_known_creatures_after_send(conn, &known);
        self.note_creature_on_client(conn, wire_id);
        self.enqueue_outgoing(conn, packet);
        true
    }

    /// C++ `ProtocolGame::sendRemoveTileCreature` for one viewer.
    pub(crate) fn send_creature_remove_to_conn(
        &mut self,
        conn: ConnId,
        cid: CreatureId,
        pos: Position,
        stack_raw: i32,
    ) {
        let wire_id = match self.creatures.get(cid) {
            Some(k) => creature_wire_id(cid, k),
            None => return,
        };
        let packet = if (0..10).contains(&stack_raw) {
            self.codec
                .encode_remove_tile_thing(pos, stack_raw as u8)
                .into_bytes()
        } else {
            self.codec
                .encode_remove_tile_creature_by_id(wire_id)
                .into_bytes()
        };
        self.enqueue_outgoing(conn, packet);
        // The known slot stays. The sprite does not: the next step must be `0x6A`.
        self.forget_creature_on_client(conn, wire_id);
        // Decompile `SendDeleteField` (`sending.cc` ~637) does **not** FREE/unchain the
        // 150-slot table. Erasing here made the next `SendAddField` a 0x61 while the
        // 772 client still had the id → blank name/HP, cannot target (until 0x64).
    }

    /// C++ `Game::placeCreature` → `sendAddCreature` for spectators (`game.cpp` ~552).
    pub fn broadcast_creature_appear(&mut self, cid: CreatureId, pos: Position) {
        // Grid-based fan-out (audit #4) — `spectator_conns_via_grid` already applies
        // `can_see_position(viewer, pos)`, so every conn here can see the target tile.
        // C++ reference: `Game::addCreature` spectator fan-out via `Map::getSpectators`
        // (`game.cpp` ~463, `map.cpp` ~386–474).
        let spectators: Vec<(ConnId, CreatureId)> = self
            .spectator_conns_via_grid(pos)
            .into_iter()
            .filter_map(|conn| {
                let viewer = *self.conn_to_creature.get(&conn)?;
                if viewer == cid {
                    return None;
                }
                Some((conn, viewer))
            })
            .collect();

        for (conn, viewer) in spectators {
            if !self.viewer_has_creature_on_client(viewer, cid) {
                continue;
            }
            self.send_creature_appear_to_conn(conn, viewer, cid, pos);
        }
    }

    /// C++ `Game::removeCreature` spectator strip (`game.cpp` ~545–578).
    ///
    /// Grid-based fan-out (audit #4): spatial collection via `spectator_conns_via_grid`
    /// (which applies `can_see_position`), then the per-creature `canSeeCreature` check
    /// for ghost/invisibility filtering — matching C++ `getSpectators` + `canSeeCreature`.
    ///
    /// **Includes the removed creature's own connection** when they are a player spectator
    /// on that tile (TVP sends `sendRemoveTileCreature` to every spectator player, including
    /// the dying/logging-out body). OTClient keeps the local player as a tile creature and
    /// needs this `0x6C`/`remove-by-id` or the model stays after death.
    pub(crate) fn broadcast_creature_disappear(&mut self, cid: CreatureId, pos: Position) {
        let snap = crate::walk::capture_creature_stack_snapshot(self, pos);
        let (stack_772, stack_otc) = crate::walk::stack_indexes_for_snapshot(self, &snap, cid);
        let spectators: Vec<(ConnId, CreatureId)> = self
            .spectator_conns_via_grid(pos)
            .into_iter()
            .filter_map(|conn| {
                let viewer = *self.conn_to_creature.get(&conn)?;
                // Includes the removed body (`viewer == target`). Skips clients that
                // never drew an invisible or non-access ghost.
                self.viewer_has_creature_on_client(viewer, cid)
                    .then_some((conn, viewer))
            })
            .collect();

        for (conn, viewer) in spectators {
            let stack_raw = crate::walk::stack_for_viewer(self, &stack_772, &stack_otc, viewer);
            self.send_creature_remove_to_conn(conn, cid, pos, stack_raw);
        }
    }

    /// Spawn-slot cleanup + disappear broadcast hook for [`GameWorld::remove_creature`].
    /// `now_ms` is the logical clock (audit Finding 13).
    pub(crate) fn on_creature_removed_for_spawn(&mut self, cid: CreatureId, _now_ms: u64) {
        if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
            // Players included — skipping left ghosts on death/logout (spectators + OTClient self).
            self.broadcast_creature_disappear(cid, pos);
        }
        self.notify_monsterhome_of_death(cid);
    }

    /// 772 `NotifyMonsterhomeOfDeath` (`crnonpl.cc:1491`): the monster leaves its spawn
    /// slot, on death (`crnonpl.cc:2137`) or when convinced (`crnonpl.cc:3139`).
    pub(crate) fn notify_monsterhome_of_death(&mut self, cid: CreatureId) {
        if let Some(slot_index) = self.spawn_slot_by_creature.remove(&cid) {
            // The respawn draw happens only when this death starts the home timer
            // (`crnonpl.cc:1510`); a death while the timer runs draws nothing.
            let delay_ms = if self.spawns.death_starts_home_timer(slot_index) {
                let regen_ms = self
                    .spawns
                    .slot(slot_index)
                    .map(|s| s.spawntime_ms)
                    .unwrap_or(0);
                self.compute_respawn_delay_ms(regen_ms)
            } else {
                0
            };
            self.spawns.on_creature_removed(
                slot_index,
                self.round_nr,
                crate::spawn::ms_to_rounds(delay_ms),
            );
        }
    }

    /// 772 `StartMonsterhomeTimer` respawn delay — `crnonpl.cc:1296`:
    /// ```text
    /// MaxTimer = RegenerationTime;
    /// if (NumPlayers > 800)      MaxTimer = MaxTimer * 2 / 5;
    /// else if (NumPlayers > 200) MaxTimer = MaxTimer * 200 / (NumPlayers/2 + 100);
    /// Timer = random(MaxTimer/2, MaxTimer);   // glibc parity stream
    /// ```
    /// 1098 (`RespawnModel::Fixed`) returns `regen_ms` unchanged. The parity draw runs on the
    /// game thread (this is called from `remove_creature` → `on_creature_removed_for_spawn`).
    pub fn compute_respawn_delay_ms(&self, regen_ms: u64) -> u64 {
        if self.mechanics.profile.respawn_model != crate::formulas::RespawnModel::Monsterhome772 {
            return regen_ms;
        }
        if regen_ms == 0 {
            return 0;
        }
        let num_players = self.player_by_name.len() as u64;
        // C++ integer math — `MaxTimer * 2 / 5` and `MaxTimer * 200 / (NumPlayers/2 + 100)`.
        let max_timer = if num_players > 800 {
            regen_ms.saturating_mul(2) / 5
        } else if num_players > 200 {
            let denom = (num_players / 2).saturating_add(100).max(1);
            regen_ms.saturating_mul(200) / denom
        } else {
            regen_ms
        };
        let max_timer = max_timer.max(1);
        let half = max_timer / 2;
        // `parity_random(min, max)` returns `[min, max]` inclusive on glibc `random()`.
        let draw = self.parity_random(half as i32, max_timer as i32);
        draw.max(0) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spawn::SpawnManager;
    use crate::test_world::support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
        insert_player, insert_spectator_player, minimal_world, test_player,
    };
    use std::collections::HashMap;
    use std::sync::Arc;
    use tfs_rust_common::ConnId;
    use tfs_rust_common::ProtocolVersion;
    use tfs_rust_content::items::ItemDatabase;
    use tfs_rust_content::monsters::{
        LootBlock, MAX_LOOTCHANCE, MonsterDatabase, MonsterDefenses, MonsterOutfit,
        MonsterSpellNode, MonsterType, MonsterTypeFlags,
    };
    use tfs_rust_content::otb::ItemType;
    use tfs_rust_content::spawns::{SpawnEntry, SpawnZone};
    use tfs_rust_net::Codec;
    use tfs_rust_net::creature_known::KnownCreatureTable;

    fn rat_type() -> MonsterType {
        let mut melee_attrs = HashMap::new();
        melee_attrs.insert("name".into(), "melee".into());
        melee_attrs.insert("skill".into(), "15".into());
        melee_attrs.insert("attack".into(), "7".into());
        MonsterType {
            name: "Rat".into(),
            filename: "rat.xml".into(),
            name_description: "a rat".into(),
            race: "blood".into(),
            experience: 5,
            carry_strength: None,
            speed: 200,
            health_now: 20,
            health_max: 20,
            outfit: MonsterOutfit::default(),
            flags: MonsterTypeFlags::default(),
            mana_cost: 0,
            loot: Vec::new(),
            attack_spells: vec![MonsterSpellNode {
                element: "attack".into(),
                attributes: melee_attrs,
                attribute_children: Vec::new(),
            }],
            defenses: MonsterDefenses {
                armor: Some(1),
                defense: Some(3),
                spells: Vec::new(),
                immunity_poison: false,
                immunity_fire: false,
                immunity_energy: false,
                immunity_life_drain: false,
                see_invisible: false,
                immunity_physical: false,
                immunity_paralyze: false,
                immunity_outfit: false,
            },
            max_summons: 0,
            summons: Vec::new(),
            talk_texts: Vec::new(),
        }
    }

    fn world_with_spawn() -> GameWorld {
        let mut world = minimal_world();
        let mut monsters = HashMap::new();
        monsters.insert("rat".into(), rat_type());
        world.monsters_db = Arc::new(MonsterDatabase { monsters });

        let home = Position::new(100, 100, 7);
        let zone = SpawnZone {
            center: home,
            radius: 3,
            entries: vec![SpawnEntry::Monster {
                name: "Rat".into(),
                position: home,
                spawntime_ms: 5_000,
                direction: Some(2),
            }],
        };
        world.spawns = SpawnManager::from_zones(vec![zone]);
        ensure_walkable_tile(&mut world.map, home, 100);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                ensure_walkable_tile(
                    &mut world.map,
                    Position::new(
                        (home.x as i32 + dx).max(0) as u16,
                        (home.y as i32 + dy).max(0) as u16,
                        home.z,
                    ),
                    100,
                );
            }
        }
        world
    }

    fn gold_loot_rat() -> MonsterType {
        let mut t = rat_type();
        t.loot = vec![LootBlock {
            id: 2148,
            countmax: 4,
            chance: MAX_LOOTCHANCE,
            sub_type: 0,
            action_id: 0,
            text: String::new(),
            child_loot: Vec::new(),
        }];
        t
    }

    fn stackable_gold_type() -> ItemType {
        let mut it = crate::test_support::pickup_item_type(2148);
        it.flags |= 1 << 7;
        it
    }

    /// `/m` → `Game.createMonster` must roll the same spawn inventory as map `spawn_monster`.
    /// Pack: `data/scripts/talkactions/god/place_monster.lua` (force = place, not summon).
    #[test]
    fn lua_create_monster_rolls_spawn_loot_like_map_spawn() {
        let mut world = world_with_spawn();
        let mut monsters = HashMap::new();
        monsters.insert("rat".into(), gold_loot_rat());
        world.monsters_db = Arc::new(MonsterDatabase { monsters });
        let mut items = HashMap::new();
        items.insert(2853u16, crate::test_support::bag_item_type(2853));
        items.insert(2148u16, stackable_gold_type());
        world.items_db = Arc::new(ItemDatabase {
            items,
            client_to_server: HashMap::new(),
        });
        world.seed_parity_rng(42);

        let home = Position::new(100, 100, 7);
        let id = world
            .lua_script_create_monster("Rat", home.x, home.y, home.z, false, true)
            .expect("createMonster")
            .expect("placed");
        let cid = world.resolve_creature_u64(id).expect("created creature");
        let Some(CreatureKind::Monster(m)) = world.creatures.get(cid) else {
            panic!("expected monster");
        };
        assert!(m.base.master.is_none(), "/m must not attach a master");
        let has_loot = m.inventory.equipment.iter().any(|s| s.is_some());
        assert!(
            has_loot,
            "Game.createMonster must roll spawn loot like map spawn"
        );
    }

    #[test]
    fn test_e0_spawn_monster_carries_combat() {
        let mut world = world_with_spawn();
        world.startup_spawns();
        assert_eq!(world.creatures.len(), 1);
        let (_, kind) = world.creatures.iter().next().unwrap();
        let crate::creature::CreatureKind::Monster(m) = kind else {
            panic!("expected monster");
        };
        assert_eq!(m.melee_skill, 15);
        assert_eq!(m.melee_attack, 7);
        assert_eq!(m.defense, 3);
        assert_eq!(m.armor, 1);
        assert_eq!(m.poison_cycles, 0);
        assert!(m.spells.is_empty());
    }

    #[test]
    fn startup_spawns_skips_appear_self_idle_yield() {
        let mut world = world_with_spawn();
        world.startup_spawns();
        let (_, kind) = world.creatures.iter().next().unwrap();
        let crate::creature::CreatureKind::Monster(m) = kind else {
            panic!("expected monster");
        };
        assert!(m.is_idle);
        assert_eq!(m.state, crate::creature::MonsterState::Sleeping);
        assert!(
            m.base.todo.is_empty(),
            "TVP internalPlaceCreature does not ToDoYield at boot"
        );
    }

    #[test]
    fn spawn_monster_respawn_still_appear_self_yields() {
        let mut world = world_with_spawn();
        let home = Position::new(100, 100, 7);
        let cid = world
            .spawn_monster("Rat", home, Direction::South, home, 0, 3, false, false)
            .expect("respawn spawn");
        assert!(
            !world
                .creatures
                .get(cid)
                .expect("monster")
                .base()
                .todo
                .is_empty(),
            "respawn placeCreature still appear-self / ToDoYield"
        );
    }

    #[test]
    fn startup_spawns_places_monster_without_appear_packet() {
        let mut world = world_with_spawn();
        world.startup_spawns();
        assert_eq!(world.creatures.len(), 1);
        assert!(world.pending_outgoing.is_empty());
    }

    #[test]
    fn respawn_skips_when_slot_still_occupied() {
        let mut world = world_with_spawn();
        world.startup_spawns();
        assert_eq!(world.creatures.len(), 1);

        let req = world.spawns.startup_requests();
        assert!(req.is_empty(), "slot should be occupied after startup");

        // Force a respawn request while the live monster still holds the slot.
        let forced = crate::spawn::SpawnRequest {
            slot_index: 0,
            monster_name: Some("Rat".into()),
            startup: false,
        };
        world.process_spawn_request(forced);
        assert_eq!(
            world.creatures.len(),
            1,
            "must not spawn duplicate while slot.current is set"
        );
    }

    #[test]
    fn respawn_queues_appear_packet() {
        let mut world = world_with_spawn();
        world.mechanics.profile.spawn_near_player = crate::formulas::SpawnNearPlayer::Block;
        world.startup_spawns();
        let (monster_cid, _) = world.creatures.iter().next().unwrap();
        let conn = ConnId(1);
        let viewer = insert_spectator_player(
            &mut world,
            conn,
            test_player("Spec", Position::new(101, 100, 7)),
        );
        world
            .known_creatures_by_conn
            .insert(conn, KnownCreatureTable::default());

        world.remove_creature(monster_cid);
        world.pending_outgoing.clear();

        world.round_nr = 0;
        // 5s XML delay → 5 Other fires (`ms_to_rounds`). 30 × 200 ms = 6 Other ticks.
        for _ in 0..30 {
            world.advance_beat(200);
        }

        let packets = world.pending_outgoing.get(&conn);
        assert!(packets.is_some_and(|p| p.iter().any(|b| !b.is_empty() && b[0] == 0x6A)));
    }

    /// OTCv8 772 `parseTileAddThing`: position then `getThing()` — no stackpos byte (`GameTileAddThingWithStackpos` is 841+).
    #[test]
    fn respawn_appear_772_creature_marker_follows_position() {
        let mut world = world_with_spawn();
        world.codec = Codec::from_version(ProtocolVersion::V772).expect("772 codec");
        world.mechanics = crate::formulas::Mechanics::for_version(ProtocolVersion::V772);
        // Spectator must see the spawn tile but stay off the home coord; radius-shrink
        // suppresses respawns when any player is within the C++ search window.
        world.mechanics.profile.spawn_near_player = crate::formulas::SpawnNearPlayer::Block;
        world.startup_spawns();
        let (monster_cid, _) = world.creatures.iter().next().unwrap();
        let conn = ConnId(3);
        let viewer = insert_spectator_player(
            &mut world,
            conn,
            test_player("Spec", Position::new(101, 100, 7)),
        );
        world
            .known_creatures_by_conn
            .insert(conn, KnownCreatureTable::default());

        world.remove_creature(monster_cid);
        world.pending_outgoing.clear();

        world.round_nr = 0;
        for _ in 0..30 {
            world.advance_beat(200);
        }
        let monsters = world
            .creatures
            .iter()
            .filter(|(_, k)| matches!(k, CreatureKind::Monster(_)))
            .count();
        assert_eq!(monsters, 1, "772 classic respawn should place one monster");

        let packets = world.pending_outgoing.get(&conn);
        let appear = packets
            .and_then(|packets| packets.iter().find(|b| !b.is_empty() && b[0] == 0x6A))
            .expect("0x6A appear packet");
        assert_eq!(
            appear[6], 0x61,
            "creature marker low byte must follow position"
        );
        assert_eq!(appear[7], 0x00, "unknown creature marker is 0x0061");
    }

    #[test]
    fn lag_skip_still_decrements_monsterhome_timer() {
        let mut world = world_with_spawn();
        world.startup_spawns();
        let (monster_cid, _) = world.creatures.iter().next().unwrap();
        world.remove_creature(monster_cid);
        world.server_ms = 50;
        world.round_nr = 0;
        for _ in 0..8 {
            world.advance_beat(2000);
        }
        assert_eq!(world.server_ms, 50, "lag skip must freeze movement clock");
        assert!(world.lag);
        let monsters = world
            .creatures
            .iter()
            .filter(|(_, k)| matches!(k, CreatureKind::Monster(_)))
            .count();
        assert_eq!(
            monsters, 1,
            "RoundNr Other must still expire monsterhome Timer while server_ms is frozen"
        );
    }

    #[test]
    fn classic772_first_slot_spawns_within_one_tile_of_home() {
        let mut world = minimal_world();
        world.mechanics = crate::formulas::Mechanics::for_version(ProtocolVersion::V772);
        let mut monsters = HashMap::new();
        monsters.insert("rat".into(), rat_type());
        world.monsters_db = Arc::new(MonsterDatabase { monsters });

        let home = Position::new(100, 100, 7);
        for dx in -2..=2 {
            for dy in -2..=2 {
                ensure_walkable_tile(
                    &mut world.map,
                    Position::new(
                        (home.x as i32 + dx).max(0) as u16,
                        (home.y as i32 + dy).max(0) as u16,
                        home.z,
                    ),
                    100,
                );
            }
        }

        let zone = SpawnZone {
            center: home,
            radius: 10,
            entries: vec![
                SpawnEntry::Monster {
                    name: "Rat".into(),
                    position: home,
                    spawntime_ms: 5_000,
                    direction: Some(2),
                },
                SpawnEntry::Monster {
                    name: "Rat".into(),
                    position: home,
                    spawntime_ms: 5_000,
                    direction: Some(2),
                },
            ],
        };
        world.spawns = SpawnManager::from_zones(vec![zone]);
        world.startup_spawns();
        assert_eq!(world.creatures.len(), 2);

        let mut positions = Vec::new();
        for (cid, kind) in world.creatures.iter() {
            let CreatureKind::Monster(_) = kind else {
                continue;
            };
            positions.push(kind.position());
            let _ = cid;
        }
        let cheb = |p: Position| {
            (p.x as i32 - home.x as i32)
                .abs()
                .max((p.y as i32 - home.y as i32).abs())
        };
        assert!(
            positions.iter().any(|p| cheb(*p) <= 1),
            "first slot should land within radius-1 search of home, got {positions:?}"
        );
    }

    #[test]
    fn disappear_on_death_broadcasts_remove() {
        let mut world = world_with_spawn();
        world.startup_spawns();
        let (monster_cid, _) = world.creatures.iter().next().unwrap();
        let conn = ConnId(2);
        let viewer = insert_spectator_player(
            &mut world,
            conn,
            test_player("Spec", Position::new(101, 100, 7)),
        );
        world
            .known_creatures_by_conn
            .insert(conn, KnownCreatureTable::default());

        world.remove_creature(monster_cid);

        let packets = world.pending_outgoing.get(&conn);
        assert!(packets.is_some_and(|p| p.iter().any(|b| !b.is_empty() && b[0] == 0x6C)));
        let _ = viewer;
    }

    /// Player remove must emit `0x6C` to spectators **and** the dying player's own conn
    /// (TVP `Game::removeCreature`; OTClient keeps local player as a tile creature).
    #[test]
    fn player_death_broadcasts_remove_including_self() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let conn = ConnId(1);
        let victim = insert_spectator_player(&mut world, conn, test_player("Victim", pos));
        world
            .known_creatures_by_conn
            .insert(conn, KnownCreatureTable::default());

        // Spec watches the death.
        let spec_conn = ConnId(2);
        let _spec = insert_spectator_player(
            &mut world,
            spec_conn,
            test_player("Spec", Position::new(101, 100, 7)),
        );
        world
            .known_creatures_by_conn
            .insert(spec_conn, KnownCreatureTable::default());

        // Lethal HP → full death path (message + CONNECTION_DEAD + remove).
        if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(victim) {
            p.base.health = 0;
        }
        world.apply_creature_death(victim);

        let logout_round = world.round_nr.saturating_add(30);
        assert!(
            !world.dead_connections.contains(&conn),
            "destructor Logout(30) is CONNECTION_LOGOUT, not DEAD"
        );
        assert_eq!(world.logout_at_round.get(&conn), Some(&logout_round));
        assert!(
            world.conn_to_creature.get(&conn).is_none(),
            "dead session must drop ConnId↔CreatureId mapping"
        );
        assert!(world.creatures.get(victim).is_none());

        let self_pkts = world
            .pending_outgoing
            .get(&conn)
            .cloned()
            .unwrap_or_default();
        assert!(
            self_pkts.iter().any(|b| !b.is_empty() && b[0] == 0x6C),
            "dying player must receive self remove (OTClient tile creature)"
        );
        // MESSAGE_EVENT_ADVANCE / TALK_EVENT_MESSAGE = 0xB4 then type 0x13
        assert!(
            self_pkts.iter().any(|b| {
                b.len() >= 3 && b[0] == 0xB4 && b[1] == 0x13 && {
                    let text = String::from_utf8_lossy(&b[4..]);
                    text.contains("You are dead.")
                }
            }),
            "must send 'You are dead.\\n' event message, got {self_pkts:?}"
        );

        let spec_pkts = world
            .pending_outgoing
            .get(&spec_conn)
            .cloned()
            .unwrap_or_default();
        assert!(
            spec_pkts.iter().any(|b| !b.is_empty() && b[0] == 0x6C),
            "spectators must see the player model removed"
        );
    }

    /// Death save must write temple + full vitals, not the death tile / HP=1.
    /// TFS `Player::death` sets `loginPosition = temple` and `health = healthMax` before save.
    #[test]
    fn death_save_uses_temple_and_full_vitals() {
        use crate::condition::{ActiveCondition, ConditionData};
        use tfs_rust_common::enums::ConditionType;

        let mut world = beat_driven_test_world();
        let death_pos = Position::new(200, 200, 7);
        ensure_walkable_tile(&mut world.map, death_pos, TEST_SYNTHETIC_GROUND_WP);
        let mut player = test_player("DeadHero", death_pos);
        player.town_id = 1;
        player.base.health = 0;
        player.base.max_health = 185;
        player.mana = 0;
        player.max_mana = 35;
        player.base.active_conditions.push(ActiveCondition::new(
            1,
            0,
            ConditionType::Fire,
            ConditionData::Damage {
                total_rank: 10,
                factor_percent: 0,
            },
            Some(3),
        ));
        let victim = insert_spectator_player(&mut world, ConnId(9), player);

        world.prepare_player_death_save(victim);
        let mut data = world.build_player_save_data(victim).expect("save data");
        let temple = world.player_temple_position(victim).expect("town temple");
        data.player.posx = i32::from(temple.x);
        data.player.posy = i32::from(temple.y);
        data.player.posz = i32::from(temple.z);

        // Live body must stay on the death tile until remove (client remove packet).
        let CreatureKind::Player(p) = world.creatures.get(victim).unwrap() else {
            panic!("player");
        };
        assert_eq!(p.base.position, death_pos);

        assert_eq!(data.player.posx, i32::from(temple.x));
        assert_eq!(data.player.posy, i32::from(temple.y));
        assert_eq!(data.player.posz, i32::from(temple.z));
        assert_eq!(data.player.health, 185);
        assert_eq!(data.player.mana, 35);
        assert!(
            data.player.conditions.as_ref().is_none_or(|b| b.is_empty()),
            "death must not persist DoT conditions into the next login"
        );
    }

    #[test]
    fn dead_connection_allows_logout() {
        let mut world = beat_driven_test_world();
        let conn = ConnId(7);
        world.dead_connections.insert(conn);
        assert!(world.player_logout_allowed(conn, CreatureId::default(), false));
    }

    // --- Phase 6: 772 respawn timing (Finding 18, `crnonpl.cc:1296` StartMonsterhomeTimer) ---

    /// 772 respawn delay falls in `[regen/2, regen]` with no players online.
    #[test]
    fn respawn_772_randomized_in_regen_band() {
        let mut world = beat_driven_test_world();
        world.mechanics.profile.respawn_model = crate::formulas::RespawnModel::Monsterhome772;
        // regen = 60s; no players → max_timer = 60s; draw ∈ [30s, 60s].
        let regen = 60_000u64;
        for _ in 0..50 {
            let delay = world.compute_respawn_delay_ms(regen);
            assert!(
                delay >= regen / 2 && delay <= regen,
                "delay {delay} outside [{}, {}]",
                regen / 2,
                regen
            );
        }
    }

    /// 772 respawn scales down above 200 players: `max_timer = regen * 200 / (n/2 + 100)`.
    #[test]
    fn respawn_772_scales_down_above_200_players() {
        let mut world = beat_driven_test_world();
        world.mechanics.profile.respawn_model = crate::formulas::RespawnModel::Monsterhome772;
        // Insert 300 fake players by name to drive `player_by_name.len()`.
        for i in 0..300 {
            world
                .player_by_name
                .insert(format!("P{i}"), CreatureId::default());
        }
        let regen = 60_000u64;
        // n=300 → denom = 150+100 = 250 → max_timer = 60000*200/250 = 48000.
        // draw ∈ [24000, 48000] — strictly below the no-load [30000, 60000] band.
        for _ in 0..50 {
            let delay = world.compute_respawn_delay_ms(regen);
            assert!(
                delay >= 24_000 && delay <= 48_000,
                "delay {delay} outside [24000, 48000] for 300 players"
            );
        }
    }

    /// 772 respawn halves above 800 players: `max_timer = regen * 2 / 5`.
    #[test]
    fn respawn_772_halves_above_800_players() {
        let mut world = beat_driven_test_world();
        world.mechanics.profile.respawn_model = crate::formulas::RespawnModel::Monsterhome772;
        for i in 0..900 {
            world
                .player_by_name
                .insert(format!("P{i}"), CreatureId::default());
        }
        let regen = 60_000u64;
        // n=900 → max_timer = 60000*2/5 = 24000. draw ∈ [12000, 24000].
        for _ in 0..50 {
            let delay = world.compute_respawn_delay_ms(regen);
            assert!(
                delay >= 12_000 && delay <= 24_000,
                "delay {delay} outside [12000, 24000] for 900 players"
            );
        }
    }

    /// 1098 respawn stays fixed at `spawntime_ms` regardless of player count.
    #[test]
    fn respawn_1098_stays_fixed() {
        let mut world = beat_driven_test_world();
        world.mechanics.profile.respawn_model = crate::formulas::RespawnModel::Fixed;
        for i in 0..500 {
            world
                .player_by_name
                .insert(format!("P{i}"), CreatureId::default());
        }
        let regen = 60_000u64;
        for _ in 0..10 {
            assert_eq!(world.compute_respawn_delay_ms(regen), regen);
        }
    }

    fn poison_spider_type() -> MonsterType {
        MonsterType {
            name: "Poison Spider".into(),
            filename: "poison spider.xml".into(),
            name_description: "a poison spider".into(),
            race: "venom".into(),
            experience: 0,
            carry_strength: None,
            speed: 40,
            health_now: 26,
            health_max: 26,
            outfit: MonsterOutfit::default(),
            flags: MonsterTypeFlags::default(),
            mana_cost: 0,
            loot: Vec::new(),
            attack_spells: Vec::new(),
            defenses: MonsterDefenses {
                armor: None,
                defense: None,
                spells: Vec::new(),
                immunity_poison: false,
                immunity_fire: false,
                immunity_energy: false,
                immunity_life_drain: false,
                see_invisible: false,
                immunity_physical: false,
                immunity_paralyze: false,
                immunity_outfit: false,
            },
            max_summons: 0,
            summons: Vec::new(),
            talk_texts: Vec::new(),
        }
    }

    /// 772 `TSummonImpact` / `CreateMonster` — master link + no XP.
    #[test]
    fn monster_create_summon_links_master() {
        use crate::creature::CreatureKind;
        use crate::test_world::support::{TEST_SYNTHETIC_GROUND_WP, insert_monster};

        let mut world = beat_driven_test_world();
        let mut monsters = HashMap::new();
        monsters.insert("poison spider".into(), poison_spider_type());
        world.monsters_db = Arc::new(MonsterDatabase { monsters });

        let mpos = Position::new(100, 100, 7);
        for dx in -2i32..=2 {
            for dy in -2i32..=2 {
                let p = Position::new((100 + dx) as u16, (100 + dy) as u16, 7);
                ensure_walkable_tile(&mut world.map, p, TEST_SYNTHETIC_GROUND_WP);
            }
        }
        let master = insert_monster(&mut world, "Giant Spider", mpos, 80);
        world.map.register_creature_at(mpos, master);

        let first = world
            .monster_create_summon(master, "Poison Spider", false, mpos)
            .expect("first summon");
        assert_eq!(
            world.creatures.get(first).and_then(|k| k.base().master),
            Some(master)
        );
        assert_eq!(
            world.creatures.get(first).and_then(|k| match k {
                CreatureKind::Monster(m) => Some(m.experience),
                _ => None,
            }),
            Some(0),
            "summons grant no XP"
        );

        let second = world
            .monster_create_summon(master, "Poison Spider", false, mpos)
            .expect("second summon");
        assert_ne!(first, second);
        let summoned = world
            .creatures
            .iter()
            .filter(|(_, k)| k.base().master == Some(master))
            .count();
        assert_eq!(summoned, 2);
    }

    /// 772 `TMonster` ctor reparents summon-of-summon (`crnonpl.cc:2012–2028`).
    #[test]
    fn monster_create_summon_reparents_summon_of_summon() {
        use crate::creature::CreatureKind;
        use crate::test_world::support::{TEST_SYNTHETIC_GROUND_WP, insert_monster};

        let mut world = beat_driven_test_world();
        let mut monsters = HashMap::new();
        monsters.insert("poison spider".into(), poison_spider_type());
        world.monsters_db = Arc::new(MonsterDatabase { monsters });

        let mpos = Position::new(100, 100, 7);
        for dx in -2i32..=2 {
            for dy in -2i32..=2 {
                let p = Position::new((100 + dx) as u16, (100 + dy) as u16, 7);
                ensure_walkable_tile(&mut world.map, p, TEST_SYNTHETIC_GROUND_WP);
            }
        }
        let wild = insert_monster(&mut world, "Giant Spider", mpos, 80);
        world.map.register_creature_at(mpos, wild);

        let mid = world
            .monster_create_summon(wild, "Poison Spider", false, mpos)
            .expect("mid summon");
        let child = world
            .monster_create_summon(mid, "Poison Spider", false, mpos)
            .expect("child of summon");
        assert_eq!(
            world.creatures.get(child).and_then(|k| k.base().master),
            Some(wild),
            "summon-of-summon must reparent to wild ancestor"
        );
        let under_wild = world
            .creatures
            .iter()
            .filter(|(_, k)| k.base().master == Some(wild))
            .count();
        assert_eq!(
            under_wild, 2,
            "wild master's summon count includes reparented child"
        );
        assert!(matches!(
            world.creatures.get(mid),
            Some(CreatureKind::Monster(_))
        ));
    }

    /// `CreateMonster` `SearchFreeField` after `SearchSummonField` (`crnonpl.cc:3169`).
    #[test]
    fn search_free_field_nudges_off_occupied_center() {
        use crate::test_world::support::{TEST_SYNTHETIC_GROUND_WP, insert_monster};

        let mut world = beat_driven_test_world();
        let center = Position::new(100, 100, 7);
        let east = Position::new(101, 100, 7);
        for dx in -2i32..=2 {
            for dy in -2i32..=2 {
                let p = Position::new((100 + dx) as u16, (100 + dy) as u16, 7);
                ensure_walkable_tile(&mut world.map, p, TEST_SYNTHETIC_GROUND_WP);
            }
        }
        assert_eq!(
            world.search_free_field(center, 2),
            Some(center),
            "clear center stays put"
        );
        let blocker = insert_monster(&mut world, "Blocker", center, 80);
        world.map.register_creature_at(center, blocker);
        assert_eq!(
            world.search_free_field(center, 2),
            Some(east),
            "occupied center nudges east-first spiral"
        );
    }

    // --- NPC-3: spawn from NpcDatabase ---

    fn quentin_pending() -> tfs_rust_content::npcs::PendingNpcDefinition {
        use tfs_rust_content::npcs::{
            DialogueAction, DialoguePolicy, DialoguePredicate, DialogueProgram, DialogueRule,
            DialogueSituation, NpcAppearance, NpcMovement, PendingNpcDefinition, SourceSpan,
        };
        let span = SourceSpan::lua("quentin.lua", 1);
        PendingNpcDefinition {
            name: "Quentin".into(),
            source_file: "quentin.lua".into(),
            appearance: NpcAppearance {
                look_type: 57,
                look_head: 0,
                look_body: 0,
                look_legs: 0,
                look_feet: 0,
                look_addons: 0,
                look_type_ex: 0,
                look_mount: 0,
            },
            health_max: 100,
            movement: NpcMovement {
                radius: 4,
                speed: 10,
            },
            speech_bubble: 1,
            sex: 1,
            race: 1,
            dialogue: Some(DialogueProgram {
                policy: DialoguePolicy::QueuedSingleFocus,
                rules: vec![DialogueRule {
                    predicates: vec![DialoguePredicate::Situation {
                        kind: DialogueSituation::Address,
                        span: span.clone(),
                    }],
                    actions: vec![DialogueAction::Say {
                        text: "Welcome".into(),
                        span: span.clone(),
                    }],
                    span,
                }],
            }),
            ..Default::default()
        }
    }

    fn world_with_npc_db(pending: Vec<tfs_rust_content::npcs::PendingNpcDefinition>) -> GameWorld {
        use tfs_rust_content::npcs::validate_pending_definitions;
        use tfs_rust_content::spawns::{SpawnEntry, SpawnZone};

        let mut world = minimal_world();
        world.npcs_db =
            Arc::new(validate_pending_definitions(pending, None).expect("npc db validate"));

        let home = Position::new(100, 100, 7);
        let zone = SpawnZone {
            center: home,
            radius: 3,
            entries: vec![SpawnEntry::Npc {
                name: "Quentin".into(),
                position: home,
                spawntime_ms: 60_000,
                direction: Some(2),
            }],
        };
        world.spawns = SpawnManager::from_zones(vec![zone]);
        ensure_walkable_tile(&mut world.map, home, 100);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                ensure_walkable_tile(
                    &mut world.map,
                    Position::new(
                        (home.x as i32 + dx).max(0) as u16,
                        (home.y as i32 + dy).max(0) as u16,
                        home.z,
                    ),
                    100,
                );
            }
        }
        world
    }

    #[test]
    fn spawn_npc_applies_definition_appearance() {
        use crate::creature::CreatureKind;
        use tfs_rust_content::npcs::NpcTypeId;

        let mut world = world_with_npc_db(vec![quentin_pending()]);
        let home = Position::new(100, 100, 7);
        let cid = world
            .spawn_npc("Quentin", home, Direction::South, home, 0, 3, true, true)
            .expect("spawn Quentin");

        let CreatureKind::Npc(n) = world.creatures.get(cid).expect("npc") else {
            panic!("expected Npc");
        };
        assert_eq!(n.base.name, "Quentin");
        assert_eq!(n.base.outfit.look_type, 57);
        assert_eq!(n.base.health, 100);
        assert_eq!(n.base.max_health, 100);
        assert_eq!(n.base.speed, 10);
        assert_eq!(n.base.base_speed, 10);
        assert_eq!(n.definition, NpcTypeId(0));
        assert_ne!(
            n.definition,
            NpcTypeId(u32::MAX),
            "must not be a sentinel placeholder"
        );
        assert_eq!(n.speech_bubble, 1);
        assert_eq!(n.runtime.radius, 4);
        assert_eq!(n.runtime.home_position, n.base.position);
        assert_eq!(
            n.runtime.policy,
            tfs_rust_content::npcs::DialoguePolicy::QueuedSingleFocus
        );
    }

    #[test]
    fn spawn_npc_lookup_case_insensitive() {
        use crate::creature::CreatureKind;

        let mut world = world_with_npc_db(vec![quentin_pending()]);
        let home = Position::new(100, 100, 7);
        // Clear first spawn slot claim by spawning via lowercase then removing isn't needed —
        // call spawn with alternate casing on a fresh world for each.
        let cid = world
            .spawn_npc("quentin", home, Direction::South, home, 0, 3, true, true)
            .expect("lowercase quentin");
        let CreatureKind::Npc(n) = world.creatures.get(cid).expect("npc") else {
            panic!("expected Npc");
        };
        assert_eq!(n.base.name, "Quentin");
        assert_eq!(n.base.outfit.look_type, 57);

        // Second world: Title Case already covered by applies_definition; try mixed.
        let mut world2 = world_with_npc_db(vec![quentin_pending()]);
        let cid2 = world2
            .spawn_npc("QUENTIN", home, Direction::South, home, 0, 3, true, true)
            .expect("uppercase QUENTIN");
        assert!(matches!(
            world2.creatures.get(cid2),
            Some(CreatureKind::Npc(_))
        ));
    }

    #[test]
    fn spawn_npc_unknown_name_returns_none() {
        let mut world = world_with_npc_db(vec![quentin_pending()]);
        let home = Position::new(100, 100, 7);
        let before = world.creatures.len();
        assert!(
            world
                .spawn_npc("Nobody", home, Direction::South, home, 0, 3, true, true)
                .is_none()
        );
        assert_eq!(world.creatures.len(), before);
        assert!(world.spawns.slot(0).unwrap().current.is_none());
    }

    #[test]
    fn lua_script_create_npc_places_without_spawn_slot() {
        use crate::creature::CreatureKind;

        let mut world = world_with_npc_db(vec![quentin_pending()]);
        let home = Position::new(100, 100, 7);
        let id = world
            .lua_script_create_npc("Quentin", home.x, home.y, home.z, true)
            .expect("create")
            .expect("npc id");
        let cid = world.resolve_creature_u64(id).expect("cid");
        let CreatureKind::Npc(n) = world.creatures.get(cid).expect("npc") else {
            panic!("expected Npc");
        };
        assert_eq!(n.base.name, "Quentin");
        assert_eq!(n.runtime.home_position, n.base.position);
        assert!(world.spawn_slot_by_creature.get(&cid).is_none());
        assert!(
            world
                .lua_script_create_npc("Nobody", home.x, home.y, home.z, true)
                .expect("unknown")
                .is_none()
        );
        world.lua_script_npc_set_master_pos(id, 101, 102, 7, Some(5));
        let CreatureKind::Npc(n) = world.creatures.get(cid).expect("npc") else {
            panic!("expected Npc");
        };
        assert_eq!(n.runtime.home_position, Position::new(101, 102, 7));
        assert_eq!(n.runtime.radius, 5);
    }

    #[test]
    fn spawn_npc_default_movement_when_minimal_def() {
        use crate::creature::CreatureKind;
        use tfs_rust_content::npcs::{
            DialogueAction, DialoguePolicy, DialoguePredicate, DialogueProgram, DialogueRule,
            DialogueSituation, NpcAppearance, NpcMovement, PendingNpcDefinition, SourceSpan,
        };

        let span = SourceSpan::lua("min.lua", 1);
        let pending = PendingNpcDefinition {
            name: "Minimal".into(),
            source_file: "min.lua".into(),
            appearance: NpcAppearance::default(),
            health_max: 100,
            movement: NpcMovement::default(),
            dialogue: Some(DialogueProgram {
                policy: DialoguePolicy::QueuedSingleFocus,
                rules: vec![DialogueRule {
                    predicates: vec![DialoguePredicate::Situation {
                        kind: DialogueSituation::Address,
                        span: span.clone(),
                    }],
                    actions: vec![DialogueAction::Say {
                        text: "hi".into(),
                        span: span.clone(),
                    }],
                    span,
                }],
            }),
            ..Default::default()
        };

        let mut world = world_with_npc_db(vec![pending]);
        // Replace spawn slot name to Minimal.
        let home = Position::new(100, 100, 7);
        world.spawns = SpawnManager::from_zones(vec![tfs_rust_content::spawns::SpawnZone {
            center: home,
            radius: 3,
            entries: vec![tfs_rust_content::spawns::SpawnEntry::Npc {
                name: "Minimal".into(),
                position: home,
                spawntime_ms: 60_000,
                direction: Some(2),
            }],
        }]);
        ensure_walkable_tile(&mut world.map, home, 100);

        let cid = world
            .spawn_npc("Minimal", home, Direction::South, home, 0, 3, true, true)
            .expect("spawn Minimal");
        let CreatureKind::Npc(n) = world.creatures.get(cid).expect("npc") else {
            panic!("expected Npc");
        };
        assert_eq!(n.base.outfit.look_type, 136);
        assert_eq!(n.base.speed, 100);
        assert_eq!(n.runtime.radius, 0);
        assert_eq!(n.speech_bubble, 0);
    }

    #[test]
    fn spawn_npc_places_on_protection_zone() {
        use crate::creature::CreatureKind;
        use crate::tile::{Tile, TileBody, flags as tilestate};
        use tfs_rust_common::enums::ZoneType;

        let mut world = world_with_npc_db(vec![quentin_pending()]);
        let home = Position::new(100, 100, 7);
        // Temple-style PZ tile (Classic772 place_in_pz requires zone match).
        world.map.insert_tile(
            home,
            Tile::Normal(TileBody {
                ground: Some(100),

                ground_item: None,
                stacks: None,
                flags: tilestate::PROTECTIONZONE,
                zone: ZoneType::Protection,
            }),
        );
        for dx in -1..=1 {
            for dy in -1..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let p = Position::new(
                    (home.x as i32 + dx) as u16,
                    (home.y as i32 + dy) as u16,
                    home.z,
                );
                world.map.insert_tile(
                    p,
                    Tile::Normal(TileBody {
                        ground: Some(100),

                        ground_item: None,
                        stacks: None,
                        flags: tilestate::PROTECTIONZONE,
                        zone: ZoneType::Protection,
                    }),
                );
            }
        }

        let cid = world
            .spawn_npc("Quentin", home, Direction::South, home, 0, 3, true, true)
            .expect("Quentin must place on PZ");
        assert!(matches!(
            world.creatures.get(cid),
            Some(CreatureKind::Npc(_))
        ));
    }

    #[test]
    fn spawn_npc_strips_tvp_npc_suffix() {
        use crate::creature::CreatureKind;
        use tfs_rust_content::npcs::{
            DialogueAction, DialoguePolicy, DialoguePredicate, DialogueProgram, DialogueRule,
            DialogueSituation, NpcAppearance, NpcMovement, PendingNpcDefinition, SourceSpan,
        };

        let span = SourceSpan::lua("cobra.lua", 1);
        let pending = PendingNpcDefinition {
            name: "Cobra".into(),
            source_file: "cobra.lua".into(),
            appearance: NpcAppearance {
                look_type: 0,
                ..NpcAppearance::default()
            },
            health_max: 100,
            movement: NpcMovement {
                radius: 0,
                speed: 1,
            },
            dialogue: Some(DialogueProgram {
                policy: DialoguePolicy::QueuedSingleFocus,
                rules: vec![DialogueRule {
                    predicates: vec![DialoguePredicate::Situation {
                        kind: DialogueSituation::Address,
                        span: span.clone(),
                    }],
                    actions: vec![DialogueAction::Idle { span: span.clone() }],
                    span,
                }],
            }),
            ..Default::default()
        };

        let mut world = world_with_npc_db(vec![pending]);
        let home = Position::new(100, 100, 7);
        world.spawns = SpawnManager::from_zones(vec![SpawnZone {
            center: home,
            radius: 2,
            entries: vec![SpawnEntry::Npc {
                name: "cobra npc".into(),
                position: home,
                spawntime_ms: 60_000,
                direction: Some(2),
            }],
        }]);
        ensure_walkable_tile(&mut world.map, home, 100);

        let cid = world
            .spawn_npc("cobra npc", home, Direction::South, home, 0, 2, true, true)
            .expect("cobra npc → Cobra");
        let CreatureKind::Npc(n) = world.creatures.get(cid).expect("npc") else {
            panic!("expected Npc");
        };
        assert_eq!(n.base.name, "Cobra");
    }

    /// Non-player `creature:teleportTo` with `dz != 0` must still notify spectators
    /// (`Map::moveCreature` teleport arm). Previously `areInRange<1,1,0>` skipped the
    /// broadcast and other clients kept the creature on the old floor.
    #[test]
    fn lua_monster_teleport_z_plus_one_notifies_spectator() {
        let mut world = beat_driven_test_world();
        let old = Position::new(100, 100, 7);
        let dest = Position::new(100, 100, 8);
        let spec_pos = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, old, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, dest, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, spec_pos, TEST_SYNTHETIC_GROUND_WP);

        let monster = insert_monster(&mut world, "Rat", old, 200);
        let conn = ConnId(4);
        let _viewer = insert_spectator_player(&mut world, conn, test_player("Spec", spec_pos));
        world.pending_outgoing.clear();

        let ok = world
            .lua_script_creature_teleport(monster.data().as_ffi(), dest.x, dest.y, dest.z, true)
            .expect("teleportTo");
        assert!(ok);
        assert_eq!(
            world.creatures.get(monster).map(|k| k.position()),
            Some(dest)
        );
        let pkts = world.pending_outgoing.get(&conn);
        assert!(
            pkts.is_some_and(|p| p.iter().any(|b| !b.is_empty())),
            "spectator must receive a remove/appear for teleportTo z+1"
        );
    }

    #[test]
    fn failed_placement_rearms_with_random_half_to_full() {
        let mut world = minimal_world();
        let mut monsters = HashMap::new();
        monsters.insert("rat".into(), rat_type());
        world.monsters_db = Arc::new(MonsterDatabase { monsters });
        let zone = SpawnZone {
            center: Position::new(100, 100, 7),
            radius: 3,
            entries: vec![SpawnEntry::Monster {
                name: "Rat".into(),
                position: Position::new(100, 100, 7),
                spawntime_ms: 60_000,
                direction: None,
            }],
        };
        world.spawns = SpawnManager::from_zones(vec![zone]);
        world.mechanics.profile.respawn_model = crate::formulas::RespawnModel::Monsterhome772;
        world.seed_parity_rng(42);
        world.round_nr = 10;
        world.process_spawn_request(crate::spawn::SpawnRequest {
            slot_index: 0,
            monster_name: Some("Rat".into()),
            startup: false,
        });
        let at = world.spawns.homes[0]
            .timer_at
            .expect("failed place must arm");
        let delay = at.saturating_sub(10);
        assert!(
            (30..=60).contains(&delay),
            "stall delay {delay} outside half-to-full [30, 60]"
        );
    }
}
