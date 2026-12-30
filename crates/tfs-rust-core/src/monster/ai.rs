//! Monster native AI — TFS `Monster::onThink`, target list, chase/flee/return.
//!
//! - `Monster::onThink` — `monster.cpp` (~732).
//! - `Monster::searchTarget` — `monster.cpp` (~517).
//! - `Creature::goToFollowCreature` — `creature.cpp` (~1011).
//! - `Monster::walkToSpawn` — `monster.cpp` (~1087).
//! - `MonsterhomeInRange` — `crnonpl.cc:1515` (IdleStimulus home despawn, not TFS `deSpawnRadius`).
//! - `Monster::updateLookDirection` — `monster.cpp` (~1967).
//! - `Monster::doAttacking` — `monster.cpp` (~806).
//!
//! Target list / search: [`crate::monster::targets`]. Move/appear fan-out: [`crate::monster::events`].

#[allow(unused_imports)]
pub use crate::monster::targets::TargetSearchType;

use slotmap::Key;
use tfs_rust_common::Position;
use tfs_rust_common::enums::{CombatType, Direction, ZoneType};

use crate::combat::{CombatDamage, CombatParams, FightMode, weapon_damage};
use crate::creature::{ChaseMode, CreatureKind, MonsterState};
use crate::creature::{melee_poison_on_hit, roll_target_defense};
use crate::game_world::{GameWorld, monster_can_see};
use crate::ids::{CreatureId, ItemId};
use crate::monster::distance_step::{
    distance_x, distance_y, offset_x, offset_y, search_flight_field,
};
use crate::pathfinding::{
    CHASE_PATH_MAX_STEPS, FindPathParams, REVERSE_PATH_VIEW_RADIUS, scan_min_terrain_waypoints,
    uses_reverse_terrain_path,
};
use crate::player_flags::{PLAYER_FLAG_IGNORED_BY_MONSTERS, flags_for_group, has_player_flag};
use crate::tile::{MapStackEntry, flags as tilestate};
use crate::walk::creature_turn_with_broadcast;

/// C++ `Map::maxViewportX` (`map.h`).
pub(crate) const MAP_MAX_VIEWPORT: u16 = 11;

/// All map directions for brute-force chase steps when A* / `getDistanceStep` fail.
#[allow(dead_code)]
const CHASE_STEP_DIRECTIONS: [Direction; 8] = [
    Direction::North,
    Direction::East,
    Direction::South,
    Direction::West,
    Direction::NorthEast,
    Direction::SouthEast,
    Direction::SouthWest,
    Direction::NorthWest,
];

pub(crate) fn chebyshev(a: Position, b: Position) -> i32 {
    distance_x(a, b).max(distance_y(a, b))
}

/// 772 idle `ToDoGo` batch size — `crnonpl.cc:2732–2733` (melee `must:false, max:3`),
/// `crnonpl.cc` dist chase `ToDoGo(..., MaxSteps = Distance − keep)`; trim is `cheb≤1`
/// only (`cract.cc:282-301`). Melee chase uses `max:3, must:false`.
pub(crate) fn monster_idle_chase_step_budget(
    _is_melee_chase: bool,
    is_dist_chase: bool,
    cheb_to_target: i32,
    target_distance: i32,
) -> (usize, bool) {
    if is_dist_chase {
        // C++ `Distance - 4` can be 0 at exact band (`crnonpl.cc`); do not `.max(1)`.
        let steps = (cheb_to_target - target_distance).max(0) as usize;
        (steps, false)
    } else {
        (CHASE_PATH_MAX_STEPS, false)
    }
}

/// Result of 772 idle chase repath (`TShortway` via `monster_idle_chase_repath`).
///
/// C++ reference: `ToDoGo` / `TShortway::Calculate` — `cract.cc:1067`; NOWAY → roam — `crnonpl.cc:2813`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MonsterIdleChaseRepathOutcome {
    /// Already in melee / keep-distance band — no walk queue needed.
    AtGoal,
    /// `TShortway` succeeded — `walk_queue` populated.
    PathQueued,
    /// `TShortway` failed on non-flee chase — caller clears target and roams.
    Noway,
}

/// Result of `CanToDoAttack` close-chase enqueue — `crcombat.cc:496-498`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MonsterCombatCloseChaseEnqueue {
    Queued,
    Skipped,
    /// Transient path failure — yield and retry next beat; target retained (`cract.cc:845-852`).
    Retry,
    /// Idle walk-branch path failure — target cleared (`crnonpl.cc:2813`).
    Noway,
}

/// Result of `ToDoAttack` action list enqueue — `cract.cc:1325-1334`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MonsterEnqueueAttackResult {
    Enqueued,
    Failed,
    /// Close-chase path blocked — yield and retry; target retained.
    Retry,
    /// Idle walk-branch NOWAY — target cleared, roam fallback.
    Noway,
}

pub(crate) fn manhattan(a: Position, b: Position) -> i32 {
    distance_x(a, b) + distance_y(a, b)
}

/// 772 master follow wait-only band — `crnonpl.cc:2766` (Manhattan 2 → `ToDoWait` only).
pub(crate) fn monster_master_follow_wait_only_band(manhattan_dist: i32) -> bool {
    manhattan_dist == 2
}

/// 772 master follow includes `ToDoWait` before `ToDoGo` — `crnonpl.cc:2769`.
pub(crate) fn monster_master_follow_wait_before_go(manhattan_dist: i32) -> bool {
    manhattan_dist == 3
}

/// TFS `Monster::isFleeing` gate — `monster.h` ~154.
// Parity helper; wired into monster AI flee logic (see todo.md). Retained ahead of caller.
#[allow(dead_code)]
pub fn is_fleeing(health: i32, run_away_health: i32, is_summon: bool) -> bool {
    !is_summon && run_away_health > 0 && health <= run_away_health
}

/// TFS `Monster::isInSpawnRange` — `monster.cpp` ~1931.
pub fn is_in_spawn_range(
    pos: Position,
    master_pos: Position,
    despawn_radius: i32,
    despawn_z_range: i32,
) -> bool {
    if despawn_radius == 0 {
        return true;
    }
    if chebyshev(pos, master_pos) > despawn_radius {
        return false;
    }
    if despawn_z_range == 0 {
        return true;
    }
    let z_dist = (i32::from(pos.z) - i32::from(master_pos.z)).unsigned_abs() as i32;
    z_dist <= despawn_z_range
}

/// 772 `MonsterhomeInRange` — `crnonpl.cc:1515`.
/// `home_radius <= 0` ≡ `Home == 0` → always in range.
pub fn monsterhome_in_range(pos: Position, home: Position, home_radius: i32) -> bool {
    if home_radius <= 0 {
        return true;
    }
    let dz = (i32::from(pos.z) - i32::from(home.z)).unsigned_abs() as i32;
    if dz > 2 {
        return false;
    }
    distance_x(pos, home) <= home_radius && distance_y(pos, home) <= home_radius
}

/// TFS `Position::areInRange` for walk-back — `position.h` ~38, `monster.cpp` ~510.
#[allow(dead_code)]
pub fn is_within_walk_to_spawn_range(pos: Position, spawn: Position, radius: i32) -> bool {
    if radius <= 0 {
        return true;
    }
    distance_x(pos, spawn) <= radius && distance_y(pos, spawn) <= radius
}

/// TFS `Monster::updateLookDirection` — `monster.cpp` ~1967.
/// C++ `getOffsetX(attackedCreaturePos, pos)` = target.x − monster.x → `offset_x(target, from)`.
pub fn compute_look_toward_target(
    from: Position,
    target: Position,
    _current: Direction,
) -> Direction {
    let ox = offset_x(target, from);
    let oy = offset_y(target, from);
    let dx = ox.unsigned_abs() as i32;
    let dy = oy.unsigned_abs() as i32;

    if dx > dy {
        if ox < 0 {
            Direction::West
        } else {
            Direction::East
        }
    } else if dx < dy {
        if oy < 0 {
            Direction::North
        } else {
            Direction::South
        }
    } else {
        // C++ `TCreature::Rotate(TCreature*)` — `cract.cc:463-466` (`DistanceY > DistanceX` else horizontal).
        if ox < 0 {
            Direction::West
        } else {
            Direction::East
        }
    }
}

/// One tile from [`GameWorld::dump_tshortway_fill_walkable_viewport`] — P2.5 FillMap parity probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TShortwayFillTile {
    pub pos: Position,
    /// `true` when `MovePossible(Execute=false)` would allow planning through the tile.
    pub walkable: bool,
    /// Ground `WAYPOINTS` when walkable terrain exists; `-1` when blocked or no bank.
    pub wp: i32,
}

/// What a monster finds on a square it wants to step on
/// ([`GameWorld::monster_square_verdict`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SquareVerdict {
    /// Nothing in the way.
    Free,
    /// `return false`: something it can neither ignore nor shove.
    Refused,
    /// A player stands there: `Target = 0; throw EXHAUSTED`.
    Player,
    /// A monster it kicks away (`KickCreature`).
    Kick(CreatureId),
    /// A box or field it shoves away (`KickBoxes`).
    Shove(ItemId),
}

impl GameWorld {
    /// Monster keep-distance from the type's XML `targetDistance` (`monsters.xml`).
    ///
    /// [`DistanceKeep::Fixed`] forces a fixed band for
    /// all types; default is [`DistanceKeep::PerType`] for both 772 and 1098.
    #[inline]
    pub(crate) fn monster_effective_target_distance(&self, per_type: i32) -> i32 {
        match self.mechanics.profile.distance_keep {
            crate::formulas::DistanceKeep::PerType => per_type,
            crate::formulas::DistanceKeep::Fixed(n) => n,
        }
    }

    /// Whether this idle may roll spells.
    ///
    /// `machineGun` always allows the 772 CASTING loop. `round` allows one pass, then
    /// stamps `spell_round_ready_ms` before any delay roll, so a miss still waits.
    pub(crate) fn monster_spell_round_allows_cast(&mut self, cid: CreatureId) -> bool {
        use crate::formulas::MonsterSpellCadence;

        let tuning = self.mechanics.profile.monster_spells;
        if tuning.cadence == MonsterSpellCadence::MachineGun {
            return true;
        }
        let now = self.server_ms();
        let Some((ready, fleeing, pos, follow, has_path, keep)) =
            self.creatures.get(cid).and_then(|k| match k {
                CreatureKind::Monster(m) => Some((
                    m.spell_round_ready_ms,
                    m.is_fleeing(),
                    m.base.position,
                    m.base.follow_target,
                    m.base.has_follow_path,
                    m.target_distance,
                )),
                CreatureKind::Player(_) | CreatureKind::Npc(_) => None,
            })
        else {
            return false;
        };
        if now < ready {
            return false;
        }
        let distance = follow.and_then(|tid| {
            self.creatures
                .get(tid)
                .map(|k| chebyshev(pos, k.position()))
        });
        let keep = self.monster_effective_target_distance(keep);
        let interval = tuning.round_interval_ms(fleeing, distance, has_path, keep);
        if let Some(m) = self.creatures.monster_mut(cid) {
            m.spell_round_ready_ms = now.saturating_add(u64::from(interval));
        }
        true
    }

    /// 772 idle distance-fighting branch — `DistanceFighting && Target != Master &&
    /// ThrowPossible(..., 0)` (`crnonpl.cc:1840`): line of sight only, whatever spells the
    /// race has (the Halloween Hare keeps its distance with nothing but outfit spells).
    pub(crate) fn monster_idle_uses_dist_branch(
        &self,
        cid: CreatureId,
        pos: Position,
        follow_id: CreatureId,
        target_distance: i32,
    ) -> bool {
        if target_distance <= 1 {
            return false;
        }
        let master = self.creatures.monster(cid).and_then(|m| m.base.master);
        if master == Some(follow_id) {
            return false;
        }
        self.creatures
            .get(follow_id)
            .is_some_and(|k| self.monster_sight_clear(pos, k.position()))
    }

    /// True when a **non-empty** `walk_queue` no longer reaches the follow band or sight is blocked.
    ///
    /// Empty queue is not stale here — 772 batch replan runs from idle segment drain / `off_band`,
    /// not from every target tile (`crnonpl.cc` `ToDoGo` after drain).
    #[allow(dead_code)]
    pub(crate) fn monster_chase_queue_stale(
        &self,
        monster_id: CreatureId,
        target_pos: Position,
    ) -> bool {
        let Some(m) = self.creatures.monster(monster_id) else {
            return true;
        };
        if m.base.walk_queue.is_empty() {
            return false;
        }
        let mut expected_pos = m.base.position;
        for &dir in m.base.walk_queue.iter().rev() {
            expected_pos = expected_pos.offset(dir);
        }
        let target_distance = self.monster_effective_target_distance(m.target_distance);
        let expected_dist = chebyshev(expected_pos, target_pos);
        let wrong_distance = if target_distance <= 1 {
            expected_dist > 1
        } else {
            expected_dist != target_distance
        };
        wrong_distance || !self.monster_sight_clear(expected_pos, target_pos)
    }

    /// True when the monster is already in the desired follow/attack band (C++ empty `listWalkDir` at goal).
    pub(crate) fn monster_at_follow_goal(
        &self,
        _cid: CreatureId,
        _follow_id: CreatureId,
        pos: Position,
        target_pos: Position,
        fleeing: bool,
        target_distance: i32,
    ) -> bool {
        if fleeing {
            return false;
        }
        let dist = chebyshev(pos, target_pos);
        if target_distance <= 1 {
            return dist <= 1;
        }
        // 772 keep-distance — per-type band from monsters.xml (`crnonpl.cc` dist branches).
        dist == target_distance
    }

    /// Mark chase path satisfied at the current follow goal — no walk queue needed.
    fn monster_mark_at_follow_goal(&mut self, cid: CreatureId, follow_id: CreatureId) {
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().has_follow_path = true;
        }
        if self
            .creatures
            .get(cid)
            .is_some_and(|k| matches!(k, CreatureKind::Monster(_)))
        {
            self.monster_on_follow_creature_complete(cid, follow_id);
        }
    }

    /// 772 `TSkillProbe::ProbeValue` Increase(1) then Get (`crskill.cc:532`), with
    /// `LearningPoints` decremented after it (`crcombat.cc:220` GetAttackDamage).
    fn monster_fist_probe_increase(&mut self, cid: CreatureId) {
        let Some(m) = self.creatures.monster_mut(cid) else {
            return;
        };
        if m.base.learning_points <= 0 {
            return;
        }
        m.base.learning_points -= 1;
        crate::monster::skill_772::fist_increase(m, 1);
    }

    /// B3.1 — lowest-health opponent from `candidates`, using the profile's [`WeakestTargetMetric`]
    /// (current HP for 772, max HP for TFS). Ties keep the first candidate.
    ///
    /// C++ `Monster::onCreatureAppear` self branch — `monster.cpp` ~159–166.
    ///
    /// C++ `TCombat::Attack` / `CloseAttack` / `DistanceAttack` — `crcombat.cc:530`, `:609`, `:647`.
    pub fn monster_do_attacking(&mut self, cid: CreatureId, _interval_ms: u32) {
        // Shared `TCombat::Attack` gate — delayed StopAttack expire (`crcombat.cc:551-553`).
        if self.combat_expire_delayed_stop_attack(cid) {
            return;
        }

        // 772 `TCombat::Attack` never turns the attacker (`crcombat.cc:530-607`); the only
        // attack-side turn is `Rotate(Target)` in `IdleStimulus` (`crnonpl.cc:2902`).

        let server_ms = self.clock.server_ms;
        let profile = self.mechanics.profile;

        let (target_id, monster_pos, melee_skill, melee_attack, poison_cycles) = {
            let Some(m) = self.creatures.monster(cid) else {
                return;
            };
            let Some(target_id) = m.base.attack_target else {
                return;
            };
            (
                target_id,
                m.base.position,
                m.melee_skill,
                m.melee_attack,
                m.poison_cycles,
            )
        };

        // A target that died this round is still in the creature list: 7.72 `Attack` runs
        // `CloseAttack` on it (attack and defense rolls, then `Damage` returns 0 at
        // `IsDead`), delays the next attack by 2000 ms and only then calls `StopAttack`
        // (`crcombat.cc:530-645`, `crmain.cc:487-489`).

        let Some(target_pos) = self.creatures.get(target_id).map(|k| k.position()) else {
            return;
        };
        // `ObjectDistance` is `INT_MAX` on other floors (`info.cc:313`) and Chebyshev
        // otherwise. `Distance > 8` or PZ → `StopAttack(0)` (`crcombat.cc:574-598`), no
        // 200 ms retry with a stale dest.
        let cheb = chebyshev(monster_pos, target_pos);
        // Fist-only Attack — `GetDistance=1` (`crcombat.cc:309-318`). Spellcasters with
        // melee_skill=0 do not hit; out of reach their swing counts like any other.
        if melee_skill <= 0 && cheb <= 1 {
            return;
        }
        let object_lost = monster_pos.z != target_pos.z || cheb > 8;
        let in_pz = self.monster_tile_in_protection_zone(monster_pos)
            || self.monster_tile_in_protection_zone(target_pos);
        // A player's summon, that is.
        let protected = self.protection_level_blocks(cid, target_id);
        if object_lost || in_pz || protected {
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().attack_target = None;
            }
            return;
        }
        // `Master->BlockLogout` (a no-op for a monster) and `Target->BlockLogout(60, false)`
        // before the range dispatch (`crcombat.cc:601-602`).
        self.player_block_logout_infight(target_id, false);

        if cheb > 1 {
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().delay_attack_ms(server_ms, 200);
            }
            return;
        }

        // C++ `ResyncHarnessRng` at appear + one lose/talk prelude per idle (`crnonpl.cc:2429`, `:2440`).
        // Rust harness drains can run extra idle preambles before the first strike — realign probes.
        // Dual-monster real-map bowl: C++ draw order differs from one_real; skip global realign (T5).
        // 1098-only realign removed (era gating eliminated in Phase 5).

        let _trace_atk = crate::sim_glibc_rand::sim_rng_trace_site("melee_attack_probe");

        let defense_snap = self.melee_defense_snapshot_for(target_id);
        if self.creatures.get(target_id).is_none() {
            return;
        }

        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().delay_attack_ms(server_ms, 200);
        }

        // `ProbeValue(..., Increase)` — Increase(1) before Get when LearningPoints > 0
        // (`crskill.cc:532`, `crcombat.cc:220`).
        self.monster_fist_probe_increase(cid);
        let melee_skill = self
            .creatures
            .get(cid)
            .and_then(|k| match k {
                // `Skills[SKILL_FIST]->Get()` includes `MDAct` (`crskill.cc:19-25`).
                CreatureKind::Monster(m) => Some(m.melee_skill + m.fist_mdact),
                CreatureKind::Player(_) | CreatureKind::Npc(_) => None,
            })
            .unwrap_or(melee_skill);

        let attack_roll = {
            let hooks = &self.mechanics.hooks;
            weapon_damage(
                &profile,
                hooks,
                melee_skill,
                melee_attack,
                FightMode::Balanced,
                0,
                &self.parity_rng,
            )
        };

        // M11 — shield wearout gate check: capture whether the defense gate will pass before
        // `roll_target_defense` updates the timestamps. Shield wearout happens only when the
        // gate passes (`crcombat.cc:265-281`). Player targets only (monsters have no shields).
        let defense_gate_passed = self
            .creatures
            .get(target_id)
            .is_some_and(|k| server_ms >= k.base().earliest_defend_ms);
        let mut defense_snap = defense_snap;
        // ProbeValue Increase before Get when the defend gate will fire (`crcombat.cc:259-263`).
        if defense_gate_passed
            && defense_snap.has_shield
            && self.creatures.player(target_id).is_some()
        {
            self.player_shield_skill_learning(target_id, true);
            defense_snap = self.melee_defense_snapshot_for(target_id);
        }
        let hooks = &self.mechanics.hooks;
        let defense_roll = {
            let Some(kind) = self.creatures.get_mut(target_id) else {
                return;
            };
            let _trace = crate::sim_glibc_rand::sim_rng_trace_site("melee_defense_probe");
            roll_target_defense(
                kind.base_mut(),
                server_ms,
                &profile,
                hooks,
                defense_snap,
                &self.parity_rng,
            )
        };

        // H1 — Armor moves into the shared path (`combat_execute_with_stimulus`), after
        // PvP-half/absorb. Pass the raw armor value via `CombatParams`.
        let armor_value = defense_snap.armor;
        // M11 — Shield wearout: decrement the player defender's shield `REMAININGUSES` when the
        // defense gate passed (`crcombat.cc:265-281`). Player-only. Called after `hooks` is last
        // used to avoid borrow conflict with `&mut self`.
        if defense_gate_passed && self.creatures.player(target_id).is_some() {
            self.player_shield_wearout(target_id);
        }
        let dmg = (attack_roll - defense_roll).max(0);

        let Some(hp_before) = self.creatures.get(target_id).map(|k| k.base().health) else {
            return;
        };
        let damage = CombatDamage {
            primary: (CombatType::Physical, -dmg),
            secondary: (CombatType::Physical, 0),
        };
        let damage_scalar = self.combat_execute_with_stimulus(
            Some(cid),
            target_id,
            &damage,
            &CombatParams {
                origin: crate::combat::HitOrigin::Melee,
                armor: Some(armor_value),
                ..CombatParams::default()
            },
        );
        // A blocked hit gets its poff inside `combat_execute_with_stimulus`, after the
        // attacker mark (`crmain.cc:494`, `577-579`).
        // M2 — Use the real `Damage` scalar (includes mana-shield absorb and remaining-HP clamp)
        // for `ActivateLearning` and damage text instead of the HP delta.
        let damage_done = damage_scalar;
        let _hp_after = self
            .creatures
            .get(target_id)
            .map_or(hp_before, |k| k.base().health);

        // A2 — `if (DamageDone > 0) ActivateLearning()` (`crcombat.cc:664-666`). Mirrors the
        // player strike path; monsters rarely live long enough to level, but the C++ `CloseAttack`
        // fires `ActivateLearning` for all attacker types. The `LearningPoints = 30` window gates
        // the (PC-5) per-skill `Increase(1)` accumulation in `ProbeValue`.
        if damage_done > 0
            && let Some(k) = self.creatures.get_mut(cid)
        {
            k.base_mut().activate_learning();
        }

        // The rolls come before `Damage` finds the target immune.
        if let Some(cond) = melee_poison_on_hit(
            poison_cycles,
            attack_roll,
            defense_roll,
            damage_done,
            &self.parity_rng,
        ) {
            // 772 CloseAttack poison → `Damage(…, DAMAGE_POISON_PERIODIC)` (`crcombat.cc:660`).
            let strength = match cond.data {
                crate::condition::ConditionData::Damage { total_rank, .. } => total_rank,
                _ => 0,
            };
            if strength > 0 {
                let _ = self.combat_execute_with_stimulus(
                    Some(cid),
                    target_id,
                    &crate::combat::CombatDamage {
                        primary: (
                            tfs_rust_common::enums::CombatType::PoisonPeriodic,
                            -strength,
                        ),
                        secondary: (CombatType::Undefined, 0),
                    },
                    &CombatParams::default(),
                );
            }
            // M10 — `SendMessage(Target->Connection, TALK_STATUS_MESSAGE, "You are poisoned.")`
            // (`crcombat.cc:674-676`). Sent to a player target after the poison condition lands.
            if self.creatures.player(target_id).is_some() {
                self.send_player_status_message(target_id, "You are poisoned.");
            }
        }

        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().delay_attack_ms(server_ms, 2000);
        }

        // A1 — `if (Target->IsDead) this->StopAttack(0)` (`crcombat.cc:643-645`). `StopAttack`
        // clears `Combat.AttackDest` only; `TMonster::Target` stays until the idle range checks
        // find the creature gone (`crnonpl.cc:2436-2452`).
        if self.creature_is_dead(target_id)
            && let Some(k) = self.creatures.get_mut(cid)
        {
            k.base_mut().attack_target = None;
        }

        if let Some(m) = self.creatures.monster(cid) {
            let earliest = m.base.earliest_attack_ms;
            tracing::trace!(
                target: "chase",
                event = "melee_hit",
                tick = self.chase_trace_tick(),
                id = cid.data().as_ffi(),
                name = m.base.name.as_str(),
                target_id = target_id.data().as_ffi(),
                attack = attack_roll,
                defense = defense_roll,
                armor = armor_value,
                damage = dmg,
                hp_before,
                hp_after = _hp_after,
                earliest_attack_ms = earliest,
            );
        }
    }

    fn monster_tile_in_protection_zone(&self, pos: Position) -> bool {
        self.map
            .get_tile(pos)
            .is_some_and(|t| t.body().zone == ZoneType::Protection)
    }

    /// 772 idle chase repath — `TShortway` only, no TFS fallbacks (`cract.cc:1067`, `crnonpl.cc:2676`).
    ///
    /// Called from idle `MeleeChase` / `DistChase` / `MasterFollow` arms only — not from flee or roam.
    /// On path failure (non-flee) returns [`MonsterIdleChaseRepathOutcome::Noway`].
    ///
    /// `goal_band`: `None` uses the type keep-distance. `CanToDoAttack` close chase passes `Some(1)`
    /// so a failed throw walks to the creature, not the distance-4 band (`crcombat.cc:496-498`).
    pub(crate) fn monster_idle_chase_repath(
        &mut self,
        cid: CreatureId,
        repath_reason: Option<&str>,
        max_steps: usize,
        must_reach: bool,
    ) -> MonsterIdleChaseRepathOutcome {
        self.monster_idle_chase_repath_band(cid, repath_reason, max_steps, must_reach, None)
    }

    pub(crate) fn monster_idle_chase_repath_band(
        &mut self,
        cid: CreatureId,
        _repath_reason: Option<&str>,
        max_steps: usize,
        must_reach: bool,
        goal_band: Option<i32>,
    ) -> MonsterIdleChaseRepathOutcome {
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().force_update_follow_path = false;
        }
        let Some(follow_id) = self.creatures.get(cid).and_then(|k| k.base().follow_target) else {
            return MonsterIdleChaseRepathOutcome::AtGoal;
        };
        let target_pos = match self.creatures.get(follow_id) {
            Some(k) => k.position(),
            None => return MonsterIdleChaseRepathOutcome::AtGoal,
        };
        let (target_distance, fleeing, is_summon, has_follow_path) = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => (
                goal_band
                    .unwrap_or_else(|| self.monster_effective_target_distance(m.target_distance)),
                // A given band is `CanToDoAttack`'s walk to the target, which a monster hurt
                // below its flight limit still makes for an attack queued earlier.
                goal_band.is_none() && m.is_fleeing(),
                m.base.is_summon(),
                m.base.has_follow_path,
            ),
            _ => return MonsterIdleChaseRepathOutcome::AtGoal,
        };

        let fpp = self.monster_path_search_params(
            cid,
            follow_id,
            fleeing,
            target_distance,
            is_summon,
            has_follow_path,
        );

        let pos = match self.creatures.get(cid) {
            Some(k) => k.position(),
            None => return MonsterIdleChaseRepathOutcome::AtGoal,
        };
        if self.monster_at_follow_goal(cid, follow_id, pos, target_pos, fleeing, target_distance) {
            self.monster_mark_at_follow_goal(cid, follow_id);
            return MonsterIdleChaseRepathOutcome::AtGoal;
        }

        if self.monster_try_apply_chase_path(
            cid,
            target_pos,
            fleeing,
            target_distance,
            &fpp,
            max_steps,
            must_reach,
        ) {
            if self
                .creatures
                .get(cid)
                .is_some_and(|k| matches!(k, CreatureKind::Monster(_)))
            {
                self.monster_on_follow_creature_complete(cid, follow_id);
            }
            return MonsterIdleChaseRepathOutcome::PathQueued;
        }

        if fleeing {
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().has_follow_path = false;
            }
            if self
                .creatures
                .get(cid)
                .is_some_and(|k| matches!(k, CreatureKind::Monster(_)))
            {
                self.monster_on_follow_creature_complete(cid, follow_id);
            }
            return MonsterIdleChaseRepathOutcome::AtGoal;
        }

        MonsterIdleChaseRepathOutcome::Noway
    }

    /// 772 NOWAY handler — clear chase target and fall through to roam (`crnonpl.cc:2813`).
    pub(crate) fn monster_on_chase_noway(&mut self, cid: CreatureId) {
        if let Some(k) = self.creatures.get_mut(cid) {
            let base = k.base_mut();
            // The `IdleStimulus` catch sets only `Target = 0`; NOWAY comes from `ToDoGo`,
            // which never calls `StopAttack`, so `AttackDest` stays (`crnonpl.cc:2909-2911`).
            base.follow_target = None;
            base.has_follow_path = false;
            base.walk_queue.clear();
            base.walk_destinations.clear();
            base.force_update_follow_path = false;
        }
    }

    /// 772 idle roam — random cardinal step (`crnonpl.cc:2827–2850`).
    ///
    /// Returns true when a single step was queued into `walk_queue`.
    pub(crate) fn monster_idle_roam_step(&mut self, cid: CreatureId) -> bool {
        let pos = match self.creatures.get(cid) {
            Some(k) => k.position(),
            None => return false,
        };
        const ROAM_DIRS: [Direction; 4] = [
            Direction::West,
            Direction::East,
            Direction::North,
            Direction::South,
        ];
        for _ in 0..10 {
            // C++ `switch(rand()%4)` (`crnonpl.cc:2833`) — glibc parity stream, not `ai_rng` (Finding 10).
            let dir = ROAM_DIRS[self.parity_rand_mod(4) as usize];
            // `MovePossible(Execute=true)`: a roaming box kicker shoves boxes right away; the
            // loop's catch is a no-op (`crnonpl.cc:2944-2953`).
            if self.monster_move_possible_execute(cid, pos.offset(dir)) != Ok(true) {
                continue;
            }
            let dest = pos.offset(dir);
            if let Some(k) = self.creatures.get_mut(cid) {
                let base = k.base_mut();
                base.walk_queue.clear();
                base.walk_destinations.clear();
                base.walk_queue.push_back(dir);
                base.walk_destinations.push_back(dest);
                base.has_follow_path = false;
                base.force_update_follow_path = false;
            }
            if let Some(m) = self.creatures.monster(cid) {
                tracing::trace!(
                    target: "chase",
                    event = "branch",
                    tick = self.chase_trace_tick(),
                    id = cid.data().as_ffi(),
                    name = m.base.name.as_str(),
                    branch = "roam",
                    from_x = pos.x,
                    from_y = pos.y,
                    from_z = pos.z,
                    dest_x = dest.x,
                    dest_y = dest.y,
                    dest_z = dest.z,
                    must = true,
                    max = i32::MAX,
                );
            }
            return true;
        }
        false
    }

    /// 772 idle flee / dist-flee — `SearchFlightField` (`crnonpl.cc:2680`, `2762`).
    ///
    /// `SearchFlightField` returns one adjacent tile (`info.cc:1030`), and `ToDoGo(must: true,
    /// INT_MAX)` takes the monster there: one step to a straight neighbour, the cheapest path
    /// (`TShortway`) to a diagonal one, which mostly is two straight steps.
    /// Returns true when steps were queued.
    pub(crate) fn monster_idle_flee_step(&mut self, cid: CreatureId) -> bool {
        let (pos, follow_id) = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => {
                let Some(follow_id) = m.base.follow_target else {
                    return false;
                };
                (m.base.position, follow_id)
            }
            _ => return false,
        };
        let target_pos = match self.creatures.get(follow_id) {
            Some(k) => k.position(),
            None => return false,
        };
        // `SearchFlightField` shuffles on the glibc parity stream internally (Finding 9) — no `ai_rng`.
        let Some(dir) = search_flight_field(
            pos,
            target_pos,
            |dir| self.monster_can_walk_to(cid, pos, dir),
            |buf| self.parity_rng.random_shuffle(buf),
        ) else {
            return false;
        };
        let dest = pos.offset(dir);
        if crate::walk::is_diagonal(dir) {
            let exactly_there = FindPathParams {
                min_target_dist: 0,
                max_target_dist: 0,
                clear_sight: false,
                allow_diagonal: true,
                full_path_search: true,
                max_search_dist: 0,
            };
            if !self.monster_try_apply_chase_path(
                cid,
                dest,
                true,
                0,
                &exactly_there,
                usize::MAX,
                true,
            ) {
                return false;
            }
        } else if let Some(k) = self.creatures.get_mut(cid) {
            let base = k.base_mut();
            base.walk_queue.clear();
            base.walk_destinations.clear();
            base.walk_queue.push_back(dir);
            base.walk_destinations.push_back(dest);
            base.has_follow_path = true;
        }
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().force_update_follow_path = false;
        }
        if let Some(m) = self.creatures.monster(cid) {
            let branch = if m.is_fleeing() { "flee" } else { "dist_flee" };
            tracing::trace!(
                target: "chase",
                event = "branch",
                tick = self.chase_trace_tick(),
                id = cid.data().as_ffi(),
                name = m.base.name.as_str(),
                branch,
                from_x = pos.x,
                from_y = pos.y,
                from_z = pos.z,
                dest_x = dest.x,
                dest_y = dest.y,
                dest_z = dest.z,
                must = true,
                max = i32::MAX,
            );
        }
        true
    }

    /// Whether idle `MeleeChase` at cheb>1 must not run — `crnonpl.cc:2731` (`ATTACKING`/`PANIC`).
    ///
    /// Close walk at distance comes from `ToDoAttack` → `CanToDoAttack` (`crcombat.cc:496`), not idle chase.
    pub(crate) fn monster_idle_skip_idle_melee_chase(&self, cid: CreatureId) -> bool {
        let Some(m) = self.creatures.monster(cid) else {
            return false;
        };
        if m.is_fleeing() {
            return false;
        }
        matches!(m.state, MonsterState::Attacking | MonsterState::Panic)
    }

    /// 772 `ATTACKING`/`PANIC` at melee band (cheb==1) — stick-fight wait gate only.
    ///
    /// Dist>1 chase skip uses [`Self::monster_idle_skip_idle_melee_chase`]; `melee_dance` still runs at cheb==1.
    pub(crate) fn monster_idle_is_attacking_posture(
        &self,
        cid: CreatureId,
        target_distance: i32,
    ) -> bool {
        if target_distance > 1 {
            return false;
        }
        self.monster_idle_skip_idle_melee_chase(cid)
    }

    /// Empty `walk_queue` while ATTACKING close-chase must repath on target move (`crmain.cc:888`).
    pub(crate) fn monster_chase_needs_attacking_close_repath(
        &self,
        monster_id: CreatureId,
        target_pos: Position,
    ) -> bool {
        let Some(m) = self.creatures.monster(monster_id) else {
            return false;
        };
        if !matches!(m.state, MonsterState::Attacking | MonsterState::Panic) {
            return false;
        }
        if m.is_fleeing() || !m.base.walk_queue.is_empty() {
            return false;
        }
        let target_distance = self.monster_effective_target_distance(m.target_distance);
        let uses_dist_branch = m.base.follow_target.is_some_and(|follow_id| {
            self.monster_idle_uses_dist_branch(
                monster_id,
                m.base.position,
                follow_id,
                target_distance,
            )
        });
        if uses_dist_branch || m.melee_skill <= 0 {
            return false;
        }
        chebyshev(m.base.position, target_pos) > 1
    }

    /// C++ `TCombat::CanToDoAttack` close branch — `crcombat.cc:441`, `:496-498`.
    ///
    /// When `CHASE_MODE_CLOSE` and cheb>1, queues `ToDoGo(false, 3)` ahead of `TDAttack`.
    pub(crate) fn monster_combat_enqueue_close_chase_go(
        &mut self,
        cid: CreatureId,
    ) -> MonsterCombatCloseChaseEnqueue {
        let (chase_mode, attack_id, pos) = {
            let Some(m) = self.creatures.monster(cid) else {
                return MonsterCombatCloseChaseEnqueue::Skipped;
            };
            (m.base.chase_mode, m.base.attack_target, m.base.position)
        };
        // A monster hurt below its flight limit while an attack was already queued still
        // follows (`CanToDoAttack` does not ask); it turns to flee at its next idle turn.
        if chase_mode != ChaseMode::Close {
            return MonsterCombatCloseChaseEnqueue::Skipped;
        }
        let Some(attack_id) = attack_id else {
            return MonsterCombatCloseChaseEnqueue::Skipped;
        };
        // `AttackDest` counts here, not `Target`: a challenge gives a monster a new target
        // while the attack on the old one is still queued.
        // No alive check: `CanToDoAttack` chases a player who just died while the body is
        // still on the map (`crcombat.cc:454-498`).
        let Some(target_pos) = self.creatures.get(attack_id).map(|k| k.position()) else {
            return MonsterCombatCloseChaseEnqueue::Skipped;
        };
        let cheb = chebyshev(pos, target_pos);
        // C++ `CanToDoAttack` close `ToDoGo` at cheb>1 — LOS gates strike only (`crcombat.cc:496`).
        if cheb <= 1 {
            return MonsterCombatCloseChaseEnqueue::Skipped;
        }
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().has_follow_path = false;
        }
        // `ToDoGo(target, false, 3)` — melee goal, not the type's keep-distance
        // (`crcombat.cc:496-498`). Band 4 is only the distance arm, and only while
        // `ThrowPossible` is true (`crnonpl.cc:2797-2838`).
        let outcome = self.monster_idle_chase_repath_band(
            cid,
            Some("attack_close_chase"),
            CHASE_PATH_MAX_STEPS,
            false,
            Some(1),
        );
        if outcome == MonsterIdleChaseRepathOutcome::Noway {
            // C++ `CanToDoAttack` close-chase `ToDoGo` throws NOWAY when `TShortway::Calculate`
            // finds no path (`cract.cc:1104`). This propagates up to the `IdleStimulus`
            // `catch(RESULT r)` block (`crnonpl.cc:2890-2898`) which clears `Target` and, for
            // NOWAY (non-EXHAUSTED), falls through to the idle-wandering roam tail. The caller
            // (`monster_idle_maybe_enqueue_attack` / execute-Attack path) performs the
            // clear-target + roam fall-through — mirroring C++. Was: `Retry` (keep target +
            // wait), which left the monster parked indefinitely re-failing the same pathfind.
            return MonsterCombatCloseChaseEnqueue::Noway;
        }
        if outcome != MonsterIdleChaseRepathOutcome::PathQueued {
            return MonsterCombatCloseChaseEnqueue::Skipped;
        }
        // `ToDoGo` appends to the list (`cract.cc:1105-1160`): after a `ToDoWait(200)` from
        // `CreatureMoveStimulus` (`crmain.cc:955`), before the `TDAttack` that follows.
        if !self.enqueue_creature_go_at(cid, false) {
            if self.monster_close_chase_go_already_armed(cid) {
                return MonsterCombatCloseChaseEnqueue::Queued;
            }
            return MonsterCombatCloseChaseEnqueue::Skipped;
        }
        if let Some(m) = self.creatures.monster(cid) {
            tracing::trace!(
                target: "chase",
                event = "todo_go",
                tick = self.chase_trace_tick(),
                id = cid.data().as_ffi(),
                name = m.base.name.as_str(),
                from_x = pos.x,
                from_y = pos.y,
                from_z = pos.z,
                dest_x = target_pos.x,
                dest_y = target_pos.y,
                dest_z = target_pos.z,
                must = false,
                max = CHASE_PATH_MAX_STEPS as i32,
                arm = "attack_close_chase",
            );
        }
        MonsterCombatCloseChaseEnqueue::Queued
    }

    /// Close-chase repath populated `walk_queue` and `ToDoGo` is already queued (mid-batch re-arm).
    pub(crate) fn monster_close_chase_go_already_armed(&self, cid: CreatureId) -> bool {
        self.creatures.get(cid).is_some_and(|k| {
            let base = k.base();
            base.todo.has_go() && !base.walk_queue.is_empty()
        })
    }

    /// Close-chase `ToDoGo` batch mid-drain — do not idle-repath on target kite steps.
    ///
    /// C++ executes the initial chase path without per-tile `IdleStimulus` while segment
    /// pacing holds the next step (`crmain.cc:920-966`, `crnonpl.cc:2959`).
    pub(crate) fn monster_close_chase_batch_in_flight(&self, cid: CreatureId) -> bool {
        self.creatures.get(cid).is_some_and(|k| {
            let base = k.base();
            base.todo.locked
                || base.next_wakeup.is_some()
                || !base.walk_queue.is_empty()
                || self.monster_close_chase_go_already_armed(cid)
                || (base.todo.has_attack() && !base.todo.has_go())
        })
    }

    /// Follower stalled with no todo/walk/wakeup while still off the follow band.
    pub(crate) fn monster_chase_stalled_without_wakeup(&self, cid: CreatureId) -> bool {
        let Some(m) = self.creatures.monster(cid) else {
            return false;
        };
        if m.is_idle || m.is_fleeing() {
            return false;
        }
        // A killed or sleeping monster (summon despawn: `Kill(); State = SLEEPING`,
        // `crnonpl.cc:2403-2409`) only wakes through the sleep branch of
        // `TMonster::CreatureMoveStimulus` (`crnonpl.cc:2994-3009`), and a dead one never
        // (`crmain.cc:921`).
        if m.base.is_dead || m.state == MonsterState::Sleeping {
            return false;
        }
        let base = &m.base;
        let chase_target = base.follow_target.or(base.attack_target);
        if chase_target.is_none() {
            return false;
        }
        if !base.todo.is_empty() || base.next_wakeup.is_some() {
            return false;
        }
        let Some(follow_id) = chase_target else {
            return false;
        };
        let Some(target_pos) = self.creatures.get(follow_id).map(|k| k.position()) else {
            return false;
        };
        let target_distance = self.monster_effective_target_distance(m.target_distance);
        if self.monster_at_follow_goal(
            cid,
            follow_id,
            base.position,
            target_pos,
            false,
            target_distance,
        ) {
            return false;
        }
        chebyshev(base.position, target_pos) > 1
    }

    /// Combat monster lost its self-refresh cadence — dead todo queue or parked on target.
    pub(crate) fn monster_combat_scheduler_needs_refresh(&self, cid: CreatureId) -> bool {
        let Some(m) = self.creatures.monster(cid) else {
            return false;
        };
        if m.is_idle || m.is_fleeing() {
            return false;
        }
        let base = &m.base;
        if base.next_wakeup.is_some() {
            return false;
        }
        if !base.todo.is_empty() {
            return true;
        }
        let has_combat_target = base.follow_target.is_some() || base.attack_target.is_some();
        if !has_combat_target {
            return false;
        }
        let Some(target_id) = base.follow_target.or(base.attack_target) else {
            return false;
        };
        let Some(target_pos) = self.creatures.get(target_id).map(|k| k.position()) else {
            return false;
        };
        let target_distance = self.monster_effective_target_distance(m.target_distance);
        if !self.monster_at_follow_goal(
            cid,
            target_id,
            base.position,
            target_pos,
            false,
            target_distance,
        ) {
            return true;
        }
        // At melee band with live target — reference idle tail keeps re-arming attack/dance.
        target_distance <= 1 && m.melee_skill > 0 && has_combat_target
    }

    /// Re-arm todo drain or idle when [`Self::monster_combat_scheduler_needs_refresh`] is set.
    pub(crate) fn monster_combat_reschedule_if_stalled(&mut self, cid: CreatureId) {
        if !self.monster_combat_scheduler_needs_refresh(cid) {
            return;
        }
        if !self.creature_todo_queue_empty(cid) {
            self.schedule_immediate_todo_wakeup(cid);
            return;
        }
        // Stalled mid-batch: walk_queue has steps but no armed Go (`cract.cc:728`).
        if self.creatures.get(cid).is_some_and(|k| {
            let base = k.base();
            !base.walk_queue.is_empty() && !base.todo.has_go()
        }) {
            let _ = self.enqueue_creature_go_at(cid, true);
            if self.todo_start_go_delay(cid, false) {
                self.schedule_immediate_todo_wakeup(cid);
            }
            return;
        }
        self.request_idle_stimulus(cid);
    }

    /// 772 idle melee/dist dance — `crnonpl.cc:2736`, `2772` (rand(0,4) cardinal sidestep).
    ///
    /// 1098 `getDanceStep` / `staticAttackChance` must not be used on this path — see
    /// `monster_next_walk_step` 772 early return (X4).
    ///
    /// Returns true when a single lateral step was queued.
    pub(crate) fn monster_idle_dance_step(&mut self, cid: CreatureId) -> bool {
        let (pos, follow_id, target_distance) = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => {
                let Some(follow_id) = m.base.follow_target else {
                    return false;
                };
                (
                    m.base.position,
                    follow_id,
                    self.monster_effective_target_distance(m.target_distance),
                )
            }
            _ => return false,
        };
        let target_pos = match self.creatures.get(follow_id) {
            Some(k) => k.position(),
            None => return false,
        };
        let band = if target_distance > 1 {
            target_distance
        } else {
            1
        };
        let distance = chebyshev(pos, target_pos);
        if distance > band || (band > 1 && distance != band) {
            return false;
        }
        // The dance roll and sidestep go by `Target` alone, attacking or not
        // (`crnonpl.cc:1846-1874`): a race with no attack (the Halloween Hare) still dances.
        let choice = self.dance_choice();
        let dir = crate::sim_glibc_rand::DANCE_DIR_ORDER[choice as usize];
        // Hold (`rand()%5` case 4) stays on the tile and never calls `MovePossible`. A
        // sidestep runs `MovePossible(Execute=true)` first (it may kick boxes or creatures)
        // and only then checks the band: `<= 1` in melee, `== 4` at range (original binary
        // `TMonster::IdleStimulus`; fusion32 checks the band first, `crnonpl.cc:2826-2832`).
        let stepped = {
            match dir {
                Some(step) => {
                    let dest = pos.offset(step);
                    match self.monster_move_possible_execute(cid, dest) {
                        Ok(true) => {
                            let dest_distance = chebyshev(dest, target_pos);
                            let in_band = if band == 1 {
                                dest_distance <= 1
                            } else {
                                dest_distance == band
                            };
                            in_band.then_some(dest)
                        }
                        Ok(false) => None,
                        Err(()) => {
                            // `IdleStimulus` catch (`crnonpl.cc:2909-2917`): Target = 0,
                            // ToDoClear, ToDoWait(1000), ToDoStart, return.
                            self.monster_exhausted_wait(cid, true);
                            return false;
                        }
                    }
                }
                None => None,
            }
        };
        // `crnonpl.cc:2834` — PANIC → ATTACKING after the melee roll, including hold
        // and a failed `MovePossible`. Dist dance does not promote.
        if band == 1
            && let Some(m) = self.creatures.monster_mut(cid)
            && m.state == MonsterState::Panic
        {
            m.state = MonsterState::Attacking;
        }
        let Some(dest) = stepped else {
            return false;
        };
        if let Some(k) = self.creatures.get_mut(cid) {
            let base = k.base_mut();
            base.walk_queue.clear();
            base.walk_destinations.clear();
            if let Some(step) = dir {
                base.walk_queue.push_back(step);
                base.walk_destinations.push_back(dest);
            }
            base.has_follow_path = true;
            base.force_update_follow_path = false;
        }
        if let Some(m) = self.creatures.monster(cid) {
            let branch = if target_distance > 1 {
                "dist_dance"
            } else {
                "melee_dance"
            };
            tracing::trace!(
                target: "chase",
                event = "branch",
                tick = self.chase_trace_tick(),
                id = cid.data().as_ffi(),
                name = m.base.name.as_str(),
                branch,
                from_x = pos.x,
                from_y = pos.y,
                from_z = pos.z,
                dest_x = dest.x,
                dest_y = dest.y,
                dest_z = dest.z,
                must = true,
                max = i32::MAX,
            );
        }
        true
    }

    /// 772 idle master follow — `crnonpl.cc:2760-2773` (`ToDoGo` max 3 when Manhattan ≥ 3).
    ///
    /// Caller must gate Manhattan ≤ 2 / empty `walk_queue` before invoking.
    pub(crate) fn monster_idle_master_follow(
        &mut self,
        cid: CreatureId,
        repath_reason: Option<&str>,
    ) -> MonsterIdleChaseRepathOutcome {
        let (pos, follow_id) = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => {
                let Some(follow_id) = m.base.follow_target else {
                    return MonsterIdleChaseRepathOutcome::AtGoal;
                };
                (m.base.position, follow_id)
            }
            _ => return MonsterIdleChaseRepathOutcome::AtGoal,
        };
        let target_pos = match self.creatures.get(follow_id) {
            Some(k) => k.position(),
            None => return MonsterIdleChaseRepathOutcome::AtGoal,
        };
        let dist = manhattan(pos, target_pos);
        debug_assert!(
            dist >= 3,
            "monster_idle_master_follow is for Manhattan ≥ 3 only (got {dist})"
        );
        if let Some(m) = self.creatures.monster(cid) {
            match repath_reason {
                Some(reason) => {
                    tracing::trace!(
                        target: "chase",
                        event = "branch",
                        tick = self.chase_trace_tick(),
                        id = cid.data().as_ffi(),
                        name = m.base.name.as_str(),
                        branch = "master_follow",
                        from_x = pos.x,
                        from_y = pos.y,
                        from_z = pos.z,
                        dest_x = target_pos.x,
                        dest_y = target_pos.y,
                        dest_z = target_pos.z,
                        must = false,
                        max = CHASE_PATH_MAX_STEPS as i32,
                        reason,
                    );
                }
                None => {
                    tracing::trace!(
                        target: "chase",
                        event = "branch",
                        tick = self.chase_trace_tick(),
                        id = cid.data().as_ffi(),
                        name = m.base.name.as_str(),
                        branch = "master_follow",
                        from_x = pos.x,
                        from_y = pos.y,
                        from_z = pos.z,
                        dest_x = target_pos.x,
                        dest_y = target_pos.y,
                        dest_z = target_pos.z,
                        must = false,
                        max = CHASE_PATH_MAX_STEPS as i32,
                    );
                }
            }
        }
        // `ToDoGo(master, MustReach=false, 3)`: a distance fighter walks up to its master too.
        self.monster_idle_chase_repath_band(
            cid,
            repath_reason,
            CHASE_PATH_MAX_STEPS,
            false,
            Some(1),
        )
    }

    /// Apply A* path or return false so caller can try one-tile fallbacks.
    #[allow(clippy::too_many_arguments)]
    fn monster_try_apply_chase_path(
        &mut self,
        cid: CreatureId,
        target_pos: Position,
        _fleeing: bool,
        target_distance: i32,
        fpp: &FindPathParams,
        max_steps: usize,
        must_reach: bool,
    ) -> bool {
        let pos = match self.creatures.get(cid) {
            Some(k) => k.position(),
            None => return false,
        };
        let tries: &[&FindPathParams] = &[fpp];
        for &try_fpp in tries {
            let Some(mut steps) = self.get_creature_path_to_with_fpp(cid, target_pos, try_fpp)
            else {
                continue;
            };
            if steps.is_empty() {
                let dist = chebyshev(pos, target_pos);
                if dist > 1.max(target_distance) {
                    continue;
                }
                // Already in goal band — C++ `ToDoGo` early-return / Calculate with 0 Gos.
                return true;
            }
            // 772 `TShortway::Calculate` trim — `cract.cc:282-301` (`CurDistance > 1` + MaxSteps).
            // Dist keep-band is MaxSteps only (`cheb − target_distance`), not a trim stop.
            // Predecessor-chain order (first hop first).
            steps = crate::pathfinding::truncate_tshortway_go_queue(
                pos, target_pos, steps, max_steps, must_reach,
            );
            if tracing::enabled!(target: "chase", tracing::Level::TRACE)
                && let Some(k) = self.creatures.get(cid)
            {
                let name = k.base().name.clone();
                let mut path_positions = Vec::with_capacity(steps.len());
                let mut cursor = pos;
                for &dir in &steps {
                    cursor = cursor.offset(dir);
                    path_positions.push(cursor);
                }
                let min_wp =
                    scan_min_terrain_waypoints(&self.map, pos, REVERSE_PATH_VIEW_RADIUS, |p| {
                        self.map
                            .get_tile(p)
                            .filter(|_| self.map.is_walkable(p))
                            .map_or(0, |t| self.tile_ground_speed(t.body()))
                    });
                let steps_json: String = path_positions
                    .iter()
                    .map(|p| format!("{{\"x\":{},\"y\":{},\"z\":{}}}", p.x, p.y, p.z))
                    .collect::<Vec<_>>()
                    .join(",");
                tracing::trace!(
                    target: "chase",
                    event = "shortway",
                    tick = self.chase_trace_tick(),
                    id = cid.data().as_ffi(),
                    name = name.as_str(),
                    start_x = pos.x,
                    start_y = pos.y,
                    start_z = pos.z,
                    dest_x = target_pos.x,
                    dest_y = target_pos.y,
                    dest_z = target_pos.z,
                    visible = 10,
                    min_wp,
                    must = must_reach,
                    max = max_steps as i32,
                    ok = true,
                    steps = steps_json.as_str(),
                );
            }
            // Path reachable but MaxSteps/adjacent trim yielded no Go — C++ still returns true.
            if steps.is_empty() {
                return true;
            }
            if let Some(k) = self.creatures.get_mut(cid) {
                let base = k.base_mut();
                base.walk_queue.clear();
                base.walk_destinations.clear();
                // `listWalkDir` — `getNextStep` pops from the back (`creature.cpp`).
                // Accumulate absolute destinations in execution order (matching C++ TDGo
                // absolute coords — `cract.cc:286-288`), then push in reverse so `pop_back`
                // on both queues stays in sync.
                let mut acc = pos;
                let dests: Vec<Position> = steps
                    .iter()
                    .map(|&d| {
                        acc = acc.offset(d);
                        acc
                    })
                    .collect();
                for d in steps.iter().rev() {
                    base.walk_queue.push_back(*d);
                }
                for dest in dests.iter().rev() {
                    base.walk_destinations.push_back(*dest);
                }
                base.has_follow_path = true;
            }
            // 772 idle executor owns `Go` enqueue via `monster_idle_prepare_and_enqueue_go`.
            return true;
        }
        if tracing::enabled!(target: "chase", tracing::Level::TRACE)
            && let Some(k) = self.creatures.get(cid)
        {
            let name = k.base().name.clone();
            tracing::trace!(
                target: "chase",
                event = "shortway",
                tick = self.chase_trace_tick(),
                id = cid.data().as_ffi(),
                name = name.as_str(),
                start_x = pos.x,
                start_y = pos.y,
                start_z = pos.z,
                dest_x = target_pos.x,
                dest_y = target_pos.y,
                dest_z = target_pos.z,
                visible = 10,
                min_wp = scan_min_terrain_waypoints(&self.map, pos, REVERSE_PATH_VIEW_RADIUS, |p| {
                    self.map
                        .get_tile(p)
                        .filter(|_| self.map.is_walkable(p))
                        .map_or(0, |t| self.tile_ground_speed(t.body()))
                }),
                must = false,
                max = CHASE_PATH_MAX_STEPS as i32,
                ok = false,
                steps = "",
            );
        }
        false
    }

    pub fn monster_path_search_params(
        &self,
        cid: CreatureId,
        follow_id: CreatureId,
        fleeing: bool,
        target_distance: i32,
        is_summon: bool,
        has_follow_path: bool,
    ) -> FindPathParams {
        let pos = self
            .creatures
            .get(cid)
            .map_or_else(|| Position::new(0, 0, 7), |k| k.position());
        let target_pos = self.creatures.get(follow_id).map(|k| k.position());
        let mut fpp = FindPathParams {
            min_target_dist: 1,
            max_target_dist: target_distance,
            clear_sight: true,
            // 772 `TShortway::Expand` always considers all 8 neighbors; diagonals are
            // discouraged by 3× waypoint cost, not by removing them from the search graph.
            allow_diagonal: true,
            full_path_search: !has_follow_path,
            // 772: `TShortway` uses VisibleX/Y=10 internally — not TFS `maxSearchDist=12` (`creature.cpp`).
            max_search_dist: 0,
        };

        if is_summon {
            let master = self.creatures.get(cid).and_then(|k| k.base().master);
            if master == Some(follow_id) {
                // 772 master follow is `ToDoGo(master, MustReach=false, 3)`
                // (`crnonpl.cc:2789`): `TShortway::Calculate` walks the path until the
                // summon is next to its master (`cract.cc:282-283`), even from two away.
                fpp.max_target_dist = 1;
                fpp.full_path_search = true;
            } else if target_distance <= 1 {
                fpp.full_path_search = true;
            } else {
                fpp.full_path_search =
                    target_pos.is_some_and(|tp| chebyshev(pos, tp) != target_distance);
            }
        } else if fleeing {
            fpp.max_target_dist = i32::from(MAP_MAX_VIEWPORT);
            fpp.clear_sight = false;
            fpp.full_path_search = false;
        } else if target_distance <= 1 {
            fpp.full_path_search = true;
        } else {
            // 772 `DistanceFighting` — cheb band, not TFS `canUseAttack` (`crnonpl.cc:2723`).
            fpp.full_path_search =
                target_pos.is_some_and(|tp| chebyshev(pos, tp) != target_distance);
        }

        fpp
    }

    pub fn get_creature_path_to_with_fpp(
        &mut self,
        cid: CreatureId,
        target: Position,
        fpp: &FindPathParams,
    ) -> Option<Vec<Direction>> {
        use crate::pathfinding::{
            CREATURE_ON_TILE_PATH_COST, REVERSE_PATH_VIEW_RADIUS, get_path_matching_with_fill,
        };

        let start = self.creatures.get(cid)?.position();
        let uses_reverse_terrain = uses_reverse_terrain_path(
            self.mechanics.profile.path_cost,
            self.mechanics.profile.path_search,
        );
        debug_assert!(
            uses_reverse_terrain,
            "772 monster chase requires reverse TShortway + terrain costs (check MechanicsProfile / formulas lua)"
        );
        let path_cost = self.mechanics.profile.path_cost;
        let path_t0 = std::time::Instant::now();
        let path = {
            let world = &*self;
            struct PathCtx<'a> {
                world: &'a GameWorld,
                cid: CreatureId,
            }
            let ctx = PathCtx { world, cid };
            let fill_walkable = |pos: Position| {
                if uses_reverse_terrain {
                    ctx.world
                        .monster_tshortway_fill_walkable(ctx.cid, pos, target)
                } else {
                    ctx.world.monster_can_occupy_chase_tile(ctx.cid, pos)
                }
            };
            let mut scratch = world.scratch.tshortway.borrow_mut();
            get_path_matching_with_fill(
                &world.map,
                start,
                target,
                fpp,
                path_cost,
                REVERSE_PATH_VIEW_RADIUS,
                fill_walkable,
                |pos| {
                    if uses_reverse_terrain {
                        return 0;
                    }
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
                    let Some(tile) = ctx.world.map.get_tile(pos) else {
                        return 0;
                    };
                    ctx.world.tile_ground_speed(tile.body())
                },
                |pos| ctx.world.fillmap_terrain_waypoints_at(pos),
                Some(&mut *scratch),
            )
        };
        let expanded = self.scratch.tshortway.borrow().last_expanded;
        let path_us = path_t0.elapsed().as_micros() as u64;
        self.obs
            .record_path_search(path_us, expanded, path.is_some());
        path
    }

    /// Re-arm walk timer while actively chasing with an empty queue so `getNextStep` can repath.
    pub(crate) fn monster_should_keep_chase_walk_alive(&self, cid: CreatureId) -> bool {
        let Some(m) = self.creatures.monster(cid) else {
            return false;
        };
        !m.is_idle
            && m.base.health > 0
            && m.base.walk_queue.is_empty()
            && m.base.follow_target.is_some()
            && !m.walking_to_spawn
    }

    /// True when an active melee chase should keep polling `getDanceStep` with an armed walk timer.
    pub(crate) fn monster_should_keep_dance_walk_alive(&self, cid: CreatureId) -> bool {
        let Some(m) = self.creatures.monster(cid) else {
            return false;
        };
        !m.is_idle
            && m.base.health > 0
            && m.base.walk_queue.is_empty()
            && m.base.follow_target.is_some()
            && m.base.follow_target == m.base.attack_target
    }

    /// TFS `Monster::updateLookDirection` + `0x6B` broadcast.
    ///
    /// NOTE: the ATTACKING/PANIC rotate-toward-attack-target path no longer calls this
    /// function — it calls [`GameWorld::monster_face_toward`] directly via
    /// [`GameWorld::monster_idle_rotate_toward_attack_target`], which has NO
    /// `walk_timer_idle` gate (matching C++'s unconditional `Rotate(Target)` at
    /// `crnonpl.cc:2872-2873`). This function is still used by the casting turn
    /// (`monster_idle_try_casting`) and the 1098 `onThink` path, where the
    /// `walk_timer_idle` gate remains correct.
    pub fn monster_update_look_direction(&mut self, cid: CreatureId) {
        let (pos, target_id, current, is_idle) = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => (
                m.base.position,
                m.base.attack_target,
                m.base.direction,
                m.base.walk_timer_idle(),
            ),
            _ => return,
        };
        if !is_idle {
            return;
        }
        let Some(target_id) = target_id else {
            return;
        };
        let target_pos = match self.creatures.get(target_id) {
            Some(k) => k.position(),
            None => return,
        };
        let new_dir = compute_look_toward_target(pos, target_pos, current);
        if new_dir != current {
            creature_turn_with_broadcast(self, cid, new_dir);
            if let Some(m) = self.creatures.monster(cid) {
                tracing::trace!(
                    target: "chase",
                    event = "rotate",
                    tick = self.chase_trace_tick(),
                    id = cid.data().as_ffi(),
                    name = m.base.name.as_str(),
                    dir = new_dir as u8,
                    target_id = target_id.data().as_ffi(),
                );
            }
        }
    }

    /// TFS `Monster::walkToSpawn` — `monster.cpp` ~1087.
    pub fn monster_walk_to_spawn(&mut self, cid: CreatureId) {
        let (pos, spawn, walking, has_opponents) = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => (
                m.base.position,
                m.spawn_position,
                m.walking_to_spawn,
                !m.opponent_ids.is_empty(),
            ),
            _ => return,
        };
        if walking || has_opponents {
            return;
        }
        let dist = chebyshev(pos, spawn);
        if dist == 0 {
            return;
        }
        let max_dist = 0_i32.max(dist - 5);
        let path = self.get_creature_path_to(cid, spawn, 0, max_dist, usize::MAX);
        if path.is_none() {
            return;
        }
        if let Some(m) = self.creatures.monster_mut(cid) {
            m.walking_to_spawn = true;
            m.base.walk_queue.clear();
            m.base.walk_destinations.clear();
            if let Some(path) = path {
                // `get_creature_path_to` returns forward execution order (first step first).
                // `walk_queue` uses `push_back` + `pop_back` (LIFO), so push in reverse to
                // make `pop_back` yield the first step. Accumulate absolute destinations
                // in execution order (matching C++ TDGo — `cract.cc:286-288`), then push
                // both in reverse so `pop_back` on each queue stays in sync.
                let mut acc = pos;
                let dests: Vec<Position> = path
                    .iter()
                    .map(|&d| {
                        acc = acc.offset(d);
                        acc
                    })
                    .collect();
                for d in path.iter().rev() {
                    m.base.walk_queue.push_back(*d);
                }
                for dest in dests.iter().rev() {
                    m.base.walk_destinations.push_back(*dest);
                }
            }
            m.base.has_follow_path = true;
        }
        self.creature_start_auto_walk(cid);
    }

    /// TFS `Monster::onWalkComplete` spawn continuation — `monster.cpp` ~1113.
    pub fn monster_on_walk_complete(&mut self, cid: CreatureId) {
        let (walking_to_spawn, follow, queue_empty) = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => (
                m.walking_to_spawn,
                m.base.follow_target,
                m.base.walk_queue.is_empty(),
            ),
            _ => return,
        };

        if walking_to_spawn {
            if let Some(m) = self.creatures.monster_mut(cid) {
                m.walking_to_spawn = false;
            }
            self.monster_walk_to_spawn(cid);
            return;
        }

        if queue_empty && let Some(target_id) = follow {
            self.monster_on_follow_creature_complete(cid, target_id);
            // 772: band reconcile + look runs from idle.
        }
    }

    /// TFS `Monster::getNextStep` — `monster.cpp` ~1224.
    pub(crate) fn monster_next_walk_step(
        &mut self,
        cid: CreatureId,
        _now: std::time::Instant,
    ) -> Option<Direction> {
        let (
            walking_to_spawn,
            is_idle,
            health,
            follow,
            attack,
            _has_path,
            is_summon,
            master,
            pos,
            _fleeing,
            _static_attack_chance,
            _target_distance,
        ) = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => (
                m.walking_to_spawn,
                m.is_idle,
                m.base.health,
                m.base.follow_target,
                m.base.attack_target,
                m.base.has_follow_path,
                m.base.is_summon(),
                m.base.master,
                m.base.position,
                m.is_fleeing(),
                m.static_attack_chance,
                self.monster_effective_target_distance(m.target_distance),
            ),
            _ => return None,
        };

        if !walking_to_spawn && (is_idle || health <= 0) {
            return None;
        }

        let master_in_range = master.is_some_and(|mid| {
            self.creatures.get(mid).is_some_and(|master_kind| {
                monster_can_see(
                    pos,
                    master_kind.position(),
                    i32::from(MAP_MAX_VIEWPORT),
                    i32::from(MAP_MAX_VIEWPORT),
                )
            })
        });

        if (is_summon && master_in_range) || follow.is_some() || walking_to_spawn {
            if let Some(k) = self.creatures.get_mut(cid)
                && let Some(dir) = k.base_mut().walk_queue.pop_back()
            {
                return Some(dir);
            }

            // C++ `Creature::getNextStep` returns false when the queue is empty (`creature.cpp` ~251–260);
            // repath runs from `onThink` / target-move only, not synchronously from `getNextStep`.

            // C++ target dancing when follow queue empty — `monster.cpp` ~1244–1256.
            if follow == attack && follow.is_some() {
                // 772 idle drain owns flee/dance/chase — no TFS getNextStep poll (X4).
                return None;
            }
        }

        None
    }

    /// 772 `TShortway::FillMap` stack-head BANK `WAYPOINTS` (`cract.cc:89-99`) — OTB only, no `MovePossible`.
    ///
    /// Raw OTB speed `0` → `-1` (C++ invalid Waypoints / mountain Bank Unpass). Passable Clip borders
    /// used as sole OTBM ground should be patched to 150 offline (`build_passable_zero_speed_defaults`).
    pub fn fillmap_terrain_waypoints_at(&self, pos: Position) -> i32 {
        let Some(tile) = self.map.get_tile(pos) else {
            return -1;
        };
        let chain = tile.body().map_object_chain();
        let Some(MapStackEntry::Ground(server_id)) = chain.first() else {
            return -1;
        };
        if !self.items_db.is_terrain_bank(*server_id)
            || self.items_db.is_unpassable_for_field(*server_id)
        {
            return -1;
        }
        let wp = self
            .items_db
            .waypoints_raw_for_item(*server_id)
            .unwrap_or(0);
        // Non-Bank Unpass already rejected above; remaining wp0 is invalid terrain.
        if wp == 0 {
            return -1;
        }
        i32::from(wp)
    }

    /// 772 `TShortway::FillMap` per-tile weight after `MovePossible(Execute=false)` (`cract.cc:89-103`).
    pub fn fillmap_waypoints_at(&self, cid: CreatureId, pos: Position, target: Position) -> i32 {
        let wp = self.fillmap_terrain_waypoints_at(pos);
        if wp <= 0 || !self.monster_tshortway_fill_walkable(cid, pos, target) {
            return -1;
        }
        wp
    }

    /// Dump `TShortway::FillMap` viewport walkability for parity diff vs C++ (`cract.cc:80-114`).
    ///
    /// `radius` is typically [`REVERSE_PATH_VIEW_RADIUS`] (10). `state` is the monster posture
    /// at dump time (same for all tiles).
    pub fn dump_tshortway_fill_walkable_viewport(
        &self,
        cid: CreatureId,
        target: Position,
        radius: i32,
    ) -> (MonsterState, Vec<TShortwayFillTile>) {
        let state = self
            .creatures
            .get(cid)
            .and_then(|k| match k {
                CreatureKind::Monster(m) => Some(m.state),
                CreatureKind::Player(_) | CreatureKind::Npc(_) => None,
            })
            .unwrap_or(MonsterState::Idle);
        let origin = self.creatures.get(cid).map_or(target, |k| k.position());
        let mut tiles = Vec::new();
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let x = i32::from(origin.x) + dx;
                let y = i32::from(origin.y) + dy;
                if x < 0 || y < 0 || x > i32::from(u16::MAX) || y > i32::from(u16::MAX) {
                    continue;
                }
                let pos = Position::new(x as u16, y as u16, origin.z);
                let wp = self.fillmap_waypoints_at(cid, pos, target);
                let walkable = wp > 0;
                tiles.push(TShortwayFillTile { pos, walkable, wp });
            }
        }
        (state, tiles)
    }

    /// 772 `TShortway::FillMap` walkability — `TMonster::MovePossible(Execute=false)` (`crnonpl.cc:2141`).
    ///
    /// Chase fill may plan through pushable creatures when `can_push_creatures`; unpushable
    /// monsters always block. Follow/attack target tile is **not** walkable (`Target` match).
    /// 772 `TMonster::MovePossible(Execute=false)` creature/item gate — `crnonpl.cc:2141–2293`.
    ///
    /// This is the planning-phase `MovePossible` check (no side effects). It validates:
    /// - Home-radius leash (non-ATTACKING/PANIC only)
    /// - PZ / house tile blocks
    /// - Creature-block gate (772 model: no `!is_summon`, player plannable-through, invisibility,
    ///   IGNORED_BY_MONSTERS)
    /// - Item-block gate (UNPASS/AVOID with per-damage-type hazard immunity)
    ///
    /// It does **not** include the `TShortway::FillMap` terrain checks (`BANK`, waypoint chain) —
    /// those are [`Self::monster_tshortway_fill_walkable`]'s responsibility. Used by
    /// [`Self::monster_can_occupy_chase_tile`] for single-step gates (dance/roam/flee/chase).
    pub(crate) fn monster_move_possible_planning(&self, cid: CreatureId, pos: Position) -> bool {
        self.monster_square_verdict(cid, pos, false) == SquareVerdict::Free
    }

    /// `TMonster::MovePossible` over the square's things, in their order (`crnonpl.c`). With
    /// `execute` it ends at the first thing the monster has to shove or at a player: the
    /// original acts on that one before it sees what lies under it (a player on a fire field
    /// is `EXHAUSTED`, a box on a fire field is shoved away before the step is refused).
    pub(crate) fn monster_square_verdict(
        &self,
        cid: CreatureId,
        pos: Position,
        execute: bool,
    ) -> SquareVerdict {
        let (
            spawn,
            start,
            cfg,
            home_radius,
            creature_radius,
            can_push_creatures,
            immunity_poison,
            immunity_fire,
            immunity_energy,
            see_invisible,
            state,
            target,
            master,
        ) = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => (
                m.spawn_position,
                m.start_position,
                self.settings.monster_world,
                match self.mechanics.profile.overspawn_range {
                    Some(range) if m.home_radius > 0 => crate::overspawn_740::roam_radius(m, range),
                    _ => m.home_radius,
                },
                m.radius,
                m.can_push_creatures,
                m.immunity_poison,
                m.immunity_fire,
                m.immunity_energy,
                m.see_invisible,
                m.state,
                m.base.follow_target,
                m.base.master,
            ),
            _ => return SquareVerdict::Refused,
        };
        // `CanKickBoxes`: a summon kicks what its master can (`crnonpl.c`).
        let can_push_items = self.monster_can_kick_boxes(cid);
        // C++ skips home and creature Radius when `ATTACKING|PANIC` (`crnonpl.cc:2148-2159`).
        // `Home == 0` (`home_radius <= 0`) is never leashed (`crnonpl.cc:1516`).
        if state != MonsterState::Attacking && state != MonsterState::Panic {
            if let Some(leash) = Self::monster_roam_leash_radius(home_radius)
                && !is_in_spawn_range(pos, spawn, leash, cfg.despawn_z_range)
            {
                return SquareVerdict::Refused;
            }
            // `TCreature::Radius` — Chebyshev from `startx/starty`, the creation tile (original
            // binary `TMonster::MovePossible` reads `this+0x264/0x268`; fusion32 uses `posx`).
            if chebyshev(pos, start) > creature_radius {
                return SquareVerdict::Refused;
            }
        }
        // `Skills[SKILL_GO_STRENGTH]->Act < 0`: the monster may not move at all
        // (`crnonpl.cc:2162-2166`), e.g. a spit nettle (GoStrength -1).
        if self
            .creatures
            .get(cid)
            .is_some_and(|k| k.base().base_speed < 0)
        {
            return SquareVerdict::Refused;
        }
        let Some(tile) = self.map.get_tile(pos) else {
            return SquareVerdict::Refused;
        };
        // C++ `MovePossible` blocks house tiles (`crnonpl.cc:2168` `IsHouse(x,y,z)`).
        if matches!(tile, crate::tile::Tile::House(_)) {
            return SquareVerdict::Refused;
        }
        let body = tile.body();
        // Only protection zones (and houses, above): a trapdoor or pitfall without an `Avoid`
        // flag is a floor like any other, and the monster falls. Stairs, holes and teleporters
        // have the flag and are refused below.
        if (body.flags & tilestate::PROTECTIONZONE) != 0
            || crate::walk::walk_tile::refuses_monster_floor_change(body)
        {
            return SquareVerdict::Refused;
        }

        let chain = self.cip_object_chain(body);
        // `GetFirstObject` must be a BANK ground (`crnonpl.cc:2187-2189`).
        if body.ground.is_none() {
            return SquareVerdict::Refused;
        }
        for entry in &chain {
            match entry {
                // Ground BANK with objects.srv Unpass (incl. Bank+wp0 after cliff clear-solid).
                MapStackEntry::Ground(server_id) => {
                    if self.items_db.is_unpassable_for_field(*server_id) {
                        return SquareVerdict::Refused;
                    }
                    // Ground AVOID: Bank+Avoid grounds (trapdoors, stairs with `Avoid`
                    // in objects.srv) map to OTB `blockPathFind`. Monsters treat these
                    // like item AVOID — kick or block (`crnonpl.cc:2249-2271`).
                    if self.items_db.is_avoid(*server_id) {
                        let ignore_hazard = match self.items_db.avoid_damage_type(*server_id) {
                            Some(tfs_rust_content::items::FieldDamageType::Poison) => {
                                state == MonsterState::Panic || immunity_poison
                            }
                            Some(tfs_rust_content::items::FieldDamageType::Fire) => {
                                state == MonsterState::Panic || immunity_fire
                            }
                            Some(tfs_rust_content::items::FieldDamageType::Energy) => {
                                state == MonsterState::Panic || immunity_energy
                            }
                            None => false,
                        };
                        if !ignore_hazard
                            && (self.items_db.is_immovable(*server_id) || !can_push_items)
                        {
                            return SquareVerdict::Refused;
                        }
                    }
                }
                MapStackEntry::Creature(tile_c) => {
                    if *tile_c == cid {
                        // C++ `MovePossible(Execute=false)` — own tile keeps terrain wp (`crnonpl.cc:2191-2287`).
                        continue;
                    }
                    if state != MonsterState::Attacking && state != MonsterState::Panic {
                        return SquareVerdict::Refused;
                    }
                    if target.is_none() {
                        return SquareVerdict::Refused;
                    }
                    if !can_push_creatures {
                        return SquareVerdict::Refused;
                    }
                    if Some(*tile_c) == target {
                        return SquareVerdict::Refused;
                    }
                    if master == Some(*tile_c) {
                        return SquareVerdict::Refused;
                    }
                    let Some(other) = self.creatures.get(*tile_c) else {
                        return SquareVerdict::Refused;
                    };
                    // C++ `MovePossible` invisibility gate (`crnonpl.cc:2221-2223`): a blocker
                    // the mover can't see (no SeeInvisible + blocker invisible) is a hard block.
                    if !see_invisible && other.base().is_invisible() {
                        return SquareVerdict::Refused;
                    }
                    match other {
                        CreatureKind::Monster(m) => {
                            if !m.is_pushable() {
                                return SquareVerdict::Refused;
                            }
                            // C++ `MovePossible` has no summon gate — a summon with KickCreatures
                            // plans through pushable monsters like any other kicker (`crnonpl.cc:2202`).
                            // P1-A1: the old `!is_summon` gate is dropped.
                            if execute {
                                return SquareVerdict::Kick(*tile_c);
                            }
                            continue;
                        }
                        CreatureKind::Player(p) if p.ghost_mode => continue,
                        // C++ `crnonpl.cc:2230`: a summon (Master != 0) treats a player tile as a
                        // hard block. `IGNORED_BY_MONSTERS` players are also hard blocks.
                        CreatureKind::Player(_) if master.is_some() => {
                            return SquareVerdict::Refused;
                        }
                        CreatureKind::Player(p)
                            if has_player_flag(
                                flags_for_group(&self.groups, p.group_id),
                                PLAYER_FLAG_IGNORED_BY_MONSTERS,
                            ) =>
                        {
                            return SquareVerdict::Refused;
                        }
                        // C++ `crnonpl.cc:2229-2233`: a non-summon kicker facing a normal player
                        // falls past the creature (plannable-through); EXHAUSTED fires at Execute.
                        CreatureKind::Player(_) if execute => return SquareVerdict::Player,
                        CreatureKind::Player(_) => continue,
                        CreatureKind::Npc(_) => return SquareVerdict::Refused,
                    }
                }
                MapStackEntry::Item(item_id) => {
                    let Some(item) = self.items.get(*item_id) else {
                        return SquareVerdict::Refused;
                    };
                    let server_id = item.item_type;
                    // Field Unpass includes Bank+wp0 cliffs (lesson 171) — players walk them via
                    // cleared blockSolid; monsters still see objects.srv Unpass (`crnonpl.cc:2249`).
                    if self.items_db.is_unpassable_for_field(server_id) {
                        if self.items_db.is_immovable(server_id) || !can_push_items {
                            return SquareVerdict::Refused;
                        }
                        if execute {
                            return SquareVerdict::Shove(*item_id);
                        }
                        continue;
                    }
                    if self.items_db.is_avoid(server_id) {
                        // C++ `MovePossible` AVOID branch (`crnonpl.cc:2264-2267`): per-damage-type
                        // immunity — PANIC ignores **damaging** hazards only (`AvoidDamageTypes != 0`);
                        // NoPoison/NoBurning/NoEnergy ignore matching fields only. Furniture
                        // (`AvoidDamageTypes=0` → `avoid_damage_type() == None`) is never ignored,
                        // even in PANIC. P1-B1: was poison-only, now per-type.
                        let ignore_hazard = match self.items_db.avoid_damage_type(server_id) {
                            Some(tfs_rust_content::items::FieldDamageType::Poison) => {
                                state == MonsterState::Panic || immunity_poison
                            }
                            Some(tfs_rust_content::items::FieldDamageType::Fire) => {
                                state == MonsterState::Panic || immunity_fire
                            }
                            Some(tfs_rust_content::items::FieldDamageType::Energy) => {
                                state == MonsterState::Panic || immunity_energy
                            }
                            // Furniture/terrain AVOID (`AvoidDamageTypes=0`) — never ignored.
                            None => false,
                        };
                        if ignore_hazard {
                            continue;
                        }
                        if self.items_db.is_immovable(server_id) || !can_push_items {
                            return SquareVerdict::Refused;
                        }
                        if execute {
                            return SquareVerdict::Shove(*item_id);
                        }
                    }
                }
            }
        }
        SquareVerdict::Free
    }

    /// 772 `TShortway::FillMap` walkable gate — `cract.cc` `FillMap` + `MovePossible(Execute=false)`.
    ///
    /// Adds the TShortway-specific terrain checks (`BANK` ground, waypoint chain) on top of
    /// [`Self::monster_move_possible_planning`]. Used by the A*/TShortway pathfinder only.
    pub(crate) fn monster_tshortway_fill_walkable(
        &self,
        cid: CreatureId,
        pos: Position,
        _target: Position,
    ) -> bool {
        // `MovePossible` creature/item gate (PZ, house, leash, creatures, items).
        if !self.monster_move_possible_planning(cid, pos) {
            return false;
        }
        // TShortway `FillMap` terrain gate — `BANK` ground required for waypoint overlay.
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        let chain = body.map_object_chain();
        let Some(MapStackEntry::Ground(head_id)) = chain.first() else {
            return false;
        };
        self.items_db.is_terrain_bank(*head_id)
    }

    /// Spawn leash + pathfinding tile check — shared by A* and step selection (`monster.cpp` `canWalkTo`).
    ///
    /// Delegates to [`Self::monster_tshortway_fill_walkable`] which mirrors `MovePossible(Execute=false)`
    /// (`crnonpl.cc:2141–2293`): the 772 creature/item gate with per-damage-type hazard immunity,
    /// invisibility, house, and player-plannable-through semantics.
    fn monster_can_occupy_chase_tile(&self, cid: CreatureId, pos: Position) -> bool {
        // P1-A3: route single-step gates (dance/roam/flee/chase) through the 772 `MovePossible`
        // planning model. Uses `monster_move_possible_planning` (no TShortway terrain checks).
        self.monster_move_possible_planning(cid, pos)
    }

    /// Per-home roam leash (axis box, non-attacking). `home_radius <= 0` is `Home == 0`
    /// (`crnonpl.cc:1516`) — no leash. A positive radius is the `MonsterhomeInRange` box.
    fn monster_roam_leash_radius(home_radius: i32) -> Option<i32> {
        if home_radius > 0 {
            Some(home_radius)
        } else {
            None
        }
    }

    fn monster_can_walk_to(&self, cid: CreatureId, from: Position, dir: Direction) -> bool {
        self.monster_can_occupy_chase_tile(cid, from.offset(dir))
    }
}

#[cfg(test)]
#[path = "monster_ai_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "monster_ai_world_tests.rs"]
mod world_tests;
