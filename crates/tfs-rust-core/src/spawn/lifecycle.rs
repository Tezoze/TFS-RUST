//! Spawn placement, respawn consumption, and creature appear/disappear broadcasts.
// C++ reference: `game.cpp` `internalPlaceCreature` / `placeCreature` / `removeCreature`,
// `spawn.cpp` `Spawn::spawnMonster`, `protocolgame.cpp` `sendAddCreature`.
// 772 appear/remove wire: `sending.cc` `SendMapObject` / `SendAddField` / `SendDeleteField`.
// 772 placement: `spawn/placement.rs` (`info.cc` `SearchSpawnField`, `crnonpl.cc` `LoadMonsterhomes`).

use slotmap::Key;
use std::sync::Arc;
use tfs_rust_common::ConnId;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::{BloodType, CombatType, Direction, SkullType, ZoneType};
use tfs_rust_content::monsters::{LootBlock, MonsterOutfit, MonsterType};
use tfs_rust_content::npcs::{DialoguePolicy, NpcAppearance};
use tfs_rust_net::codec::wire::{ItemTemplateArgs, TextWindowWire};
use tracing::{debug, info, warn};

use crate::creature::CreatureBase;
use crate::creature::CreatureKind;
use crate::creature::{Monster, MonsterAiConfig, Npc, NpcRuntimeState, Outfit};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::login_out::{build_add_creature_wire, creature_wire_id};
use crate::player_flags::{PLAYER_FLAG_IGNORED_BY_MONSTERS, flags_for_group, has_player_flag};
use crate::refused::LogRefused;
use crate::return_value::ReturnValue;
use crate::spawn::{SpawnEntryKind, SpawnRequest};
use crate::tile::client_creature_stack_pos;
use crate::walk::{FLAG_IGNOREBLOCKITEM, tile_query_add_creature};
use tfs_rust_lua::ScriptResult;

/// Facing of every new monster: 7.72 `TCreature::TCreature` sets `Direction = 0`
/// (north) and `TMonster::TMonster` (`crnonpl.c`) leaves it. NPCs differ: `TNPC::TNPC`
/// sets `Direction = 2` (south).
pub(crate) const MONSTER_SPAWN_DIRECTION: Direction = Direction::North;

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
        look_type_ex: o.look_type_ex,
        look_mount: 0,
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
    corpse_id: ItemTypeId,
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
        corpse_id: ItemTypeId(t.outfit.corpse_id),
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
        look_type_ex: i32::from(a.look_type_ex),
        look_mount: 0,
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
        (i32::from(center.x) + dx).max(0) as u16,
        (i32::from(center.y) + dy).max(0) as u16,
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
    /// 772 `LoadMonsterhomes` (`crnonpl.cc:1375-1406`) starts each home's timer once, after
    /// its creates, when it is still below `MaxMonsters`.
    pub fn startup_spawns(&mut self) {
        if self.spawns.started {
            return;
        }
        let requests = self.spawns.startup_requests(&self.parity_rng);
        let slot_count = requests.len();
        let creatures_before = self.creatures.len();
        let now_round = self.clock.round_nr;
        for req in requests {
            let slot_index = req.slot_index;
            self.process_spawn_request(req);
            // Arm right after the home's last slot so the draw follows that home's creates.
            if let Some(home_index) = self.spawns.slot(slot_index).and_then(|s| s.home_index)
                && self
                    .spawns
                    .homes
                    .get(home_index)
                    .and_then(|h| h.slot_indices.last())
                    == Some(&slot_index)
            {
                self.start_home_timer_if_short(home_index, now_round);
            }
        }
        // Homes whose last slot produced no request still start their timer.
        for home_index in 0..self.spawns.homes.len() {
            self.start_home_timer_if_short(home_index, now_round);
        }
        let placed = self.creatures.len().saturating_sub(creatures_before);
        info!(
            spawn_slots = slot_count,
            creatures_placed = placed,
            "startup spawns finished"
        );
        self.spawns.started = true;
    }

    /// 772 `StartMonsterhomeTimer` guards (`crnonpl.cc:1296-1312`): no draw while the timer
    /// runs or the home is full.
    fn start_home_timer_if_short(&mut self, home_index: usize, now_round: u32) {
        let Some(regen) = self
            .spawns
            .homes
            .get(home_index)
            .filter(|h| h.timer_at.is_none() && h.act_monsters < h.max_monsters)
            .map(|h| h.spawntime_ms)
        else {
            return;
        };
        let delay = self.compute_respawn_delay_rounds(regen);
        self.spawns.arm_home(home_index, now_round, delay);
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
                // 7.72 monster homes carry no direction: a new `TMonster` keeps the
                // `TCreature` constructor's `Direction = 0` (north), `crmain.c`
                // `TCreature::TCreature`; `crnonpl.c` `TMonster::TMonster` sets none.
                let _ = self.spawn_monster(
                    &name,
                    slot.position,
                    MONSTER_SPAWN_DIRECTION,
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
                .is_some_and(|s| self.spawn_find_player(s.position));
            let stall_on_player =
                self.mechanics.profile.spawn_near_player == crate::formulas::SpawnNearPlayer::Block;
            if blocked && stall_on_player {
                let regen = self
                    .spawns
                    .homes
                    .get(home_index)
                    .map_or(0, |h| h.spawntime_ms);
                let delay = self.compute_respawn_delay_rounds(regen);
                self.spawns.arm_home(home_index, now_round, delay);
                continue;
            }
            let Some(slot) = self.spawns.slot(slot_index).cloned() else {
                continue;
            };
            if let Some(req) =
                crate::spawn::build_spawn_request(slot_index, &slot, false, &self.parity_rng)
            {
                self.process_spawn_request(req);
            }
            let act_max = self
                .spawns
                .homes
                .get(home_index)
                .map(|h| (h.act_monsters, h.max_monsters));
            // `ProcessMonsterhomes` (`crnonpl.cc:1485-1487`): one `StartMonsterhomeTimer` per
            // expiry whether `SearchSpawnField` placed the monster or not.
            if let Some((act, max)) = act_max
                && act < max
            {
                let regen = self
                    .spawns
                    .homes
                    .get(home_index)
                    .map_or(0, |h| h.spawntime_ms);
                let delay = self.compute_respawn_delay_rounds(regen);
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
            let Some(p) = self.creatures.player(cid) else {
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
            attack_target_wire: 0,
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
        if let Some(m) = self.creatures.monster_mut(cid) {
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
            // `SearchSpawnField` finds no valid tile (`crnonpl.cc:1457-1483`). The callers
            // (`poll_spawn_respawns`, `startup_spawns`) restart the home timer once; arming here
            // too would spend a second `random` draw. `debug` avoids log spam.
            debug!(
                monster = %name,
                ?center,
                spawn_radius,
                "could not place spawned monster on map"
            );
            self.unindex_creature_wire(cid);
            self.creatures.remove(cid);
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
            if let Some(m) = self.creatures.monster_mut(cid) {
                m.experience = mtype.experience;
                m.corpse_id = mtype.corpse_id;
                m.wire_name = Some(mtype.wire_name.clone());
                m.blood = mtype.blood;
            }
        }
        // The monster stands on the map before it gets its things: one that shines sends its
        // light to clients that know the monster by then (`TMonster::TMonster`).
        if !startup {
            let pos = self.creatures.get(cid).map_or(center, |k| k.position());
            // No effect: `ProcessMonsterhomes` passes `ShowEffect = false` to `CreateMonster`.
            self.broadcast_creature_appear(cid, pos);
        }
        self.finish_monster_spawn(cid, &mtype.loot, startup, false);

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
        let Some(def) = resolve_npc_definition(&self.npcs_db, name) else {
            warn!(
                npc = %name,
                ?center,
                "spawn: unknown NPC type"
            );
            return None;
        };

        let max_hp = def.health_max.max(1) as i32;
        let speed = i32::from(def.movement.speed);
        let policy = def
            .dialogue
            .as_ref()
            .map_or(DialoguePolicy::QueuedSingleFocus, |d| d.policy);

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
            attack_target_wire: 0,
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
        if let Some(n) = self.creatures.npc_mut(cid) {
            n.runtime.home_position = n.base.position;
        }

        self.spawns.on_creature_spawned(slot_index, cid);
        self.spawn_slot_by_creature.insert(cid, slot_index);

        // `SetOnMap` places the NPC with `Create`, which ends with
        // `NotifyAllCreatures(OBJECT_CREATED)` (`operate.cc:1219`): a sleeping NPC in
        // range wakes (`crnonpl.cc:1863-1867`). Then the ctor's `ToDoYield` lets
        // IdleStimulus (roam/sleep) run (`crnonpl.cc:1661-1666`).
        if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
            self.npc_dispatch_creature_move(cid, pos, pos, false);
        }
        self.creature_todo_yield(cid);

        if !startup {
            let pos = self.creatures.get(cid).map_or(center, |k| k.position());
            self.broadcast_creature_appear(cid, pos);
            self.broadcast_magic_effect(pos, 4);
        }

        if let Some(cb) = def.on_appear {
            crate::lua::scope::fire_npc_appear(self, cid, cb);
        }

        Some(cid)
    }

    /// `Game.createMonster` — PC-3a Gap 5. Like [`Self::spawn_monster`] without a spawn slot.
    /// C++ `luascript.cpp` `luaGameCreateMonster` → `Monster::createMonster` + `placeCreature`.
    /// `effect` (0 = none) is 7.72 `CreateMonster(..., ShowEffect)`.
    #[allow(clippy::too_many_arguments)]
    pub fn lua_script_create_monster(
        &mut self,
        name: &str,
        x: u16,
        y: u16,
        z: u8,
        extended: bool,
        force: bool,
        effect: u8,
    ) -> ScriptResult<Option<u64>> {
        let center = Position { x, y, z };
        let Some(mtype) = self.monsters_db.get_by_name(name).map(monster_spawn_fields) else {
            return Ok(None);
        };
        let base = CreatureBase {
            name: mtype.name.clone(),
            position: center,
            direction: MONSTER_SPAWN_DIRECTION,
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
            attack_target_wire: 0,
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
        if let Some(m) = self.creatures.monster_mut(cid) {
            m.experience = mtype.experience;
            m.corpse_id = mtype.corpse_id;
            m.wire_name = Some(mtype.wire_name.clone());
            m.blood = mtype.blood;
        }
        // 772 `CreateMonster` (`crnonpl.cc:3190`): `SearchFreeField(2)` (failure keeps the
        // field), then the `TMonster` ctor's `SetOnMap`. TFS `extended` / `force` have no
        // 772 counterpart and no random shuffle.
        let _ = (extended, force);
        let at = self.search_free_field(center, 2).unwrap_or(center);
        if !self.place_created_creature_772(cid, at) {
            self.unindex_creature_wire(cid);
            self.creatures.remove(cid);
            return Ok(None);
        }
        let placed = self.creatures.get(cid).map_or(center, |k| k.position());
        self.monster_on_creature_appear_self(cid);
        self.broadcast_creature_appear(cid, placed);
        // `if (ShowEffect) GraphicalEffect(x, y, z, EFFECT_ENERGY)` on the free field, after
        // the `TMonster` ctor put the monster there (`crnonpl.cc` CreateMonster).
        if effect != 0 {
            self.broadcast_magic_effect(placed, effect);
        }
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
    ) -> ScriptResult<Option<u64>> {
        let center = Position { x, y, z };
        let Some(def) = resolve_npc_definition(&self.npcs_db, name) else {
            return Ok(None);
        };
        let max_hp = def.health_max.max(1) as i32;
        let speed = i32::from(def.movement.speed);
        let policy = def
            .dialogue
            .as_ref()
            .map_or(DialoguePolicy::QueuedSingleFocus, |d| d.policy);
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
            attack_target_wire: 0,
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
        // `TNPC` ctor `SetOnMap` (`cract.cc:314`); TFS `force` has no 772 counterpart.
        let _ = force;
        if !self.place_created_creature_772(cid, center) {
            self.unindex_creature_wire(cid);
            self.creatures.remove(cid);
            return Ok(None);
        }
        if let Some(n) = self.creatures.npc_mut(cid) {
            n.runtime.home_position = n.base.position;
        }
        let placed = self.creatures.get(cid).map_or(center, |k| k.position());
        self.broadcast_creature_appear(cid, placed);
        // `Create` notifies nearby NPCs before the ctor's `ToDoYield` (`operate.cc:1219`,
        // `crnonpl.cc:1661-1666`).
        self.npc_dispatch_creature_move(cid, placed, placed, false);
        self.creature_todo_yield(cid);
        if let Some(cb) = def.on_appear {
            crate::lua::scope::fire_npc_appear(self, cid, cb);
        }
        Ok(Some(cid.data().as_ffi()))
    }

    /// `creature:addSummon(monster)` — PC-3a Gap 5. Sets master; clears target/follow.
    pub fn lua_script_add_summon(
        &mut self,
        master_u64: u64,
        summon_u64: u64,
    ) -> ScriptResult<bool> {
        let master = self
            .resolve_creature_u64(master_u64)
            .ok_or_else(|| "addSummon: master not found".to_string())?;
        let summon = self
            .resolve_creature_u64(summon_u64)
            .ok_or_else(|| "addSummon: summon not found".to_string())?;
        let master_is_player = self.creatures.player(master).is_some();
        let previous_master = self.creatures.get(summon).and_then(|k| k.base().master);
        {
            let Some(m) = self.creatures.monster_mut(summon) else {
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

    /// 7.72 `SearchSummonField` (`info.c`). Picks a nearby free tile for a summon.
    ///
    /// Gates: BANK, !UNPASS, !AVOID, !PZ, !House, ThrowPossible from origin. Tie-break =
    /// `random(0, 99)` keeping the highest roll. The original scans x columns outermost
    /// (`for dx ... for dy ...`), which fixes the order of the tie-break draws; fusion32 scanned
    /// rows first.
    pub(crate) fn search_summon_field(&self, origin: Position, distance: i32) -> Option<Position> {
        let mut best: Option<(Position, i32)> = None;
        for dx in -distance..=distance {
            for dy in -distance..=distance {
                let tie = self.parity_random(0, 99);
                if best.is_some_and(|(_, b)| tie <= b) {
                    continue;
                }
                let x = i32::from(origin.x) + dx;
                let y = i32::from(origin.y) + dy;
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
                    if self.items_db.is_avoid(*sid) {
                        return false;
                    }
                }
                crate::tile::MapStackEntry::Item(item_id) => {
                    let Some(item) = self.items.get(*item_id) else {
                        return false;
                    };
                    let sid = item.item_type;
                    if self.items_db.is_avoid(sid) || self.items_db.is_unpassable_for_field(sid) {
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
        let master_is_player = self.creatures.player(effective_master).is_some();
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
        let _ = force;
        self.monster_create_summon_772(
            effective_master,
            master_is_player,
            race_name,
            true,
            place_at,
        )
    }

    /// `CreateMonster(Race, x, y, z, 0, Father, ShowEffect)` (`crnonpl.c`) at a field
    /// already searched: `MassRaiseDead` passes `ShowEffect` false.
    pub(crate) fn monster_create_summon_772(
        &mut self,
        effective_master: CreatureId,
        master_is_player: bool,
        race_name: &str,
        show_effect: bool,
        place_at: Position,
    ) -> Option<CreatureId> {
        let mtype = self
            .monsters_db
            .get_by_name(race_name)
            .map(monster_spawn_fields)?;
        let base = CreatureBase {
            name: mtype.name.clone(),
            position: place_at,
            direction: MONSTER_SPAWN_DIRECTION,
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
            attack_target_wire: 0,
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
        if let Some(m) = self.creatures.monster_mut(cid) {
            // Summons do not grant XP / drop loot (`setDropLoot(false)` / master gate).
            m.experience = 0;
            m.corpse_id = mtype.corpse_id;
            m.wire_name = Some(mtype.wire_name.clone());
            m.blood = mtype.blood;
        }
        // The `TMonster` ctor's `SetOnMap` (`crnonpl.cc:2042`).
        if !self.place_created_creature_772(cid, place_at) {
            self.unindex_creature_wire(cid);
            self.creatures.remove(cid);
            return None;
        }
        // `CreateMonster` ShowEffect → `EFFECT_ENERGY` (`enums.hh` = 11).
        let placed = self.creatures.get(cid).map_or(place_at, |k| k.position());
        // Same order as `spawn_monster` (non-startup): AI bookkeeping → spectator AddCreature → effect.
        // Skipping `broadcast_creature_appear` left clients with Move/effect for an unknown id → crash.
        self.monster_on_creature_appear_self(cid);
        self.broadcast_creature_appear(cid, placed);
        if show_effect {
            self.broadcast_magic_effect(placed, 11);
        }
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
            .map_or(0, |m| m.mana_cost);
        let summon = self.monster_create_summon(master, name, true, origin)?;
        if self.creatures.player(master).is_some() {
            let infinite =
                self.player_has_flag(master, crate::player_flags::PLAYER_FLAG_HAS_INFINITE_MANA);
            if !infinite && cost > 0 {
                self.add_mana(master, -(cost as i32)).log_refused();
                self.lua_script_player_add_mana_spent(master_u64, u64::from(cost))
                    .log_refused();
            }
            let now = self.clock.server_ms;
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
    ) -> ScriptResult<bool> {
        use crate::walk::{internal_teleport_player, tile_query_add_creature};
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "move: creature not found".to_string())?;
        let dest = Position { x, y, z };
        let Some(tile) = self.map.get_tile(dest) else {
            return Ok(false);
        };
        if tile_query_add_creature(self, tile, cid, flags).is_err() {
            return Ok(false);
        }
        // Prefer teleport semantics for floor change / levitate (ignore walk path).
        if let Some(conn) = self.conn_for_creature(cid) {
            let ret = internal_teleport_player(self, conn, cid, dest, false);
            return Ok(ret.is_ok());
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
    pub(crate) fn teleport_creature(
        &mut self,
        cid: CreatureId,
        x: u16,
        y: u16,
        z: u8,
        push_movement: bool,
    ) -> ScriptResult<bool> {
        use crate::walk::internal_teleport_player;
        self.creatures
            .get(cid)
            .map(|_| ())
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
        // A push move (`doRelocate`, quest tiles) is a server move: 7.72 `Move(0, Creature,
        // MapCon, ..)` (`operate.cc` `Move`, used by `moveuse.cc` `MoveTop`), with its turn,
        // move and walk packets.
        if push_movement {
            if self.map.get_tile(dest).is_none() {
                return Ok(false);
            }
            self.move_creature_772(cid, dest);
            return Ok(true);
        }

        if let Some(conn) = self.conn_for_creature(cid) {
            let ret = internal_teleport_player(self, conn, cid, dest, false);
            if ret.is_err() {
                return Ok(false);
            }
        } else {
            let left = self.move_creature_on_map(cid, old, dest);
            // Always notify spectators (walk and teleport). Skipping when `teleport` is
            // true dropped z-change packets (`areInRange<1,1,0>` requires `dz==0`), so a
            // hole `doRelocate` / `teleportTo(z+1)` left other clients on the old floor.
            // C++ `Map::moveCreature` still `sendMoveCreature`s on the teleport arm.
            self.broadcast_spectator_move(cid, old, dest, &left.snap);
            self.flush_pending_creature_step_events();
        }

        Ok(true)
    }

    /// `creature:sendTextMessage(type, text)`.
    pub(crate) fn send_text_message_to(
        &mut self,
        cid: CreatureId,
        msg_class: u8,
        text: String,
    ) -> ScriptResult<()> {
        self.creatures
            .get(cid)
            .map(|_| ())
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
    ) -> ScriptResult<bool> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "registerEvent: creature not found".to_string())?;
        let names = match self.creatures.get_mut(cid) {
            Some(CreatureKind::Player(p)) => &mut p.registered_creature_events,
            Some(CreatureKind::Monster(m)) => &mut m.registered_creature_events,
            _ => return Ok(false),
        };
        Ok(if register {
            names.insert(name)
        } else {
            names.remove(&name)
        })
    }

    /// `player:showTextDialog(itemId, text)` — E6. TFS `luaPlayerShowTextDialog`
    /// → `ProtocolGame::sendTextWindow` template-item overload.
    /// 772 wire: `gameserver/src/protocolgame.cpp:1925` (no MARK, no date).
    pub fn lua_script_show_text_dialog(
        &mut self,
        creature_u64: u64,
        item_type: ItemTypeId,
        text: String,
    ) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "showTextDialog: creature not found".to_string())?;
        let Some(conn) = self.conn_for_creature(cid) else {
            return Ok(());
        };
        self.script_env.next_window_text_id = self.script_env.next_window_text_id.wrapping_add(1);
        let window_text_id = self.script_env.next_window_text_id;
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
            .is_some_and(|t| t.body().zone == ZoneType::Protection);

        let search_radius = spawn_radius.clamp(-1, 30);
        let search_radius = if search_radius < 0 { 1 } else { search_radius };

        let mut found_pos = self.try_creature_tile(cid, center, place_in_pz, forced);

        if found_pos.is_none() {
            let mut rel: Vec<(i32, i32)> = if extended_pos {
                EXTENDED_REL[..12].to_vec()
            } else {
                NORMAL_REL.to_vec()
            };
            // TFS-only shuffle (`SpawnPlacement::TfsShuffle`), on the glibc stream.
            if extended_pos {
                self.parity_random_shuffle(&mut rel[..4]);
                self.parity_random_shuffle(&mut rel[4..]);
            } else {
                self.parity_random_shuffle(&mut rel);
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
            self.parity_random_shuffle(&mut offsets);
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
        if ret.is_ok() || ret == Err(ReturnValue::PlayerIsNotInvited) {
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
    /// `SearchLoginField` around the saved position, then around the house exit when it is a
    /// house field, else the hometown temple (`spawn/login_772.rs`). The chosen field gets a
    /// `Create` with no further checks, so a full temple still stacks. `None` only when there
    /// is no temple or its map container is missing.
    pub(crate) fn place_player_on_login(
        &mut self,
        cid: CreatureId,
        login_pos: Position,
        town_id: i32,
    ) -> Option<Position> {
        // A logging-in creature is not on the map yet in 772; drop any early registration so
        // the search does not see the player as its own blocker.
        if let Some(old) = self.creatures.get(cid).map(|k| k.position())
            && self
                .map
                .get_tile(old)
                .is_some_and(|t| t.body().creatures().contains(&cid))
        {
            self.map.unregister_creature_at(old, cid);
        }
        let temple = self
            .map
            .towns
            .get(&(town_id as u32))
            .map(|t| t.temple_position);
        let Some(pos) = self.set_on_map_field_772(login_pos, temple, true) else {
            tracing::error!(
                town_id,
                ?login_pos,
                "login position unplaceable and town_id has no temple — player will be disconnected"
            );
            return None;
        };
        // `Create(Con, TYPEID_CREATURE_CONTAINER, ID)` (`cract.cc:344-353`).
        if self.commit_set_on_map_create(cid, pos) {
            return self.notify_player_login_placed(cid);
        }
        tracing::error!(
            ?pos,
            town_id,
            "login map container missing — player will be disconnected"
        );
        None
    }

    /// Whether `conn` received a full `AddCreature` block for `wire_id`.
    pub(crate) fn is_creature_fully_sent_to_conn(&self, conn: ConnId, wire_id: u32) -> bool {
        self.sessions
            .fully_sent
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
        // The 8.60 client puts the creature exactly there, so pools before the creatures and hidden
        // bodies count as they do for a later `0x6D`. The older clients place it themselves.
        let stack_raw = if self.codec.caps().add_thing_stackpos && self.uses_cip_map_order(viewer) {
            let snap = crate::walk::capture_creature_stack_snapshot(self, pos);
            let (stack_772, stack_otc) = crate::walk::stack_indexes_for_snapshot(self, &snap, cid);
            crate::walk::stack_for_viewer(self, &stack_772, &stack_otc, viewer)
        } else {
            let oldest_first = self.codec.caps().creatures_oldest_first;
            self.map.get_tile(pos).map_or(-1, |t| {
                client_creature_stack_pos(t.body(), cid, oldest_first)
            })
        };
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
        let mut wire = build_add_creature_wire(self, cid, viewer);
        wire.id = wire_id;
        wire.check_known(&mut known, &mut can_see, limit);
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
                let viewer = *self.sessions.conn_to_creature.get(&conn)?;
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
                let viewer = *self.sessions.conn_to_creature.get(&conn)?;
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
            let delay_rounds = if self.spawns.death_starts_home_timer(slot_index) {
                let regen_ms = self.spawns.slot(slot_index).map_or(0, |s| s.spawntime_ms);
                self.compute_respawn_delay_rounds(regen_ms)
            } else {
                0
            };
            self.spawns
                .on_creature_removed(slot_index, self.clock.round_nr, delay_rounds);
        }
    }

    /// 772 `StartMonsterhomeTimer` respawn delay — `crnonpl.cc:1296`:
    /// ```text
    /// MaxTimer = RegenerationTime;
    /// if (NumPlayers > 800)      MaxTimer = MaxTimer * 2 / 5;
    /// else if (NumPlayers > 200) MaxTimer = MaxTimer * 200 / (NumPlayers/2 + 100);
    /// Timer = random(MaxTimer/2, MaxTimer);   // glibc parity stream
    /// ```
    /// The draw is in whole seconds, which are rounds. `RespawnModel::Fixed` waits `regen_ms`.
    /// `rateSpawn` divides `MaxTimer` before the draw.
    /// A one-second home always waits one round. The original can draw 0 there, which stops the
    /// timer for good, but only its trap throwers have such homes and nothing can kill them.
    pub fn compute_respawn_delay_rounds(&self, regen_ms: u64) -> u32 {
        let regen = crate::spawn::ms_to_rounds(regen_ms);
        if regen == 0 {
            return 0;
        }
        // `rateSpawn` 2 is twice as fast; the start refuses 0.
        let rate = self.config.rate_spawn().unwrap_or(1.0);
        let rated = |rounds: u64| {
            if rate == 1.0 || rate <= 0.0 {
                rounds
            } else {
                ((rounds as f64 / rate).round() as u64).max(1)
            }
        };
        if self.mechanics.profile.respawn_model != crate::formulas::RespawnModel::Monsterhome772 {
            return u32::try_from(rated(u64::from(regen))).unwrap_or(u32::MAX);
        }
        let num_players = self.player_by_name.len() as u64;
        // C++ integer math — `MaxTimer * 2 / 5` and `MaxTimer * 200 / (NumPlayers/2 + 100)`.
        let max_timer = if num_players > 800 {
            u64::from(regen) * 2 / 5
        } else if num_players > 200 {
            u64::from(regen) * 200 / (num_players / 2 + 100)
        } else {
            u64::from(regen)
        };
        let max_timer = i32::try_from(rated(max_timer)).unwrap_or(i32::MAX);
        // `parity_random(min, max)` returns `[min, max]` inclusive on glibc `random()`.
        self.parity_random(max_timer / 2, max_timer)
            .max(1)
            .unsigned_abs()
    }
}

#[cfg(test)]
#[path = "spawn_lifecycle_tests.rs"]
mod tests;
