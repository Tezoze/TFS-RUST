//! Monster push-before-step — the 772 `TMonster::MovePossible` kick gate (both eras).
//!
//! The execute side-effects of `TMonster::MovePossible`
//! (`crnonpl.cc:2141–2291`) — `TMonster::KickCreature` (`crnonpl.cc:3036`) and
//! `TMonster::KickBoxes` (`crnonpl.cc:2994`). An ATTACKING/PANIC monster that has a target and
//! the `KickCreatures` race flag shoves a blocking **pushable monster** aside in fixed
//! **N, S, W, E** order, killing it when no adjacent tile is free. A monster with
//! `CanKickBoxes()` (race flag, or inherited from a monster master) shoves a blocking movable
//! **box/field** aside (same N,S,W,E order, `BANK && !UNPASS` destination), deleting it on
//! failure. Stepping onto a **player** tile, or a `KickCreature` that has to kill, is the C++
//! `EXHAUSTED` case → [`MonsterKickOutcome::Exhausted`] (kick-kill: target preserved, C++
//! `Execute` catch `cract.cc:870-877`) or [`MonsterKickOutcome::ExhaustedDropTarget`]
//! (player-tile: target cleared, C++ `crnonpl.cc:2236-2238`). The caller waits 1000 ms in both
//! cases.
//!
//! Called from [`crate::walk::GameWorld::on_walk`] before the mover steps. A successful kick
//! relocates via `::Move` parity: `0x6D` broadcast + `NotifyTurn`/`NotifyGo` (dest floor speed).

use tfs_rust_common::Position;
use tfs_rust_common::enums::{CombatType, Direction};

use crate::creature::{CreatureKind, MonsterState};
use crate::cylinder::{Cylinder, CylinderFlags};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::monster::ai::SquareVerdict;
use crate::refused::LogRefused;
use crate::tile::flags as tilestate;

/// 772 `TMonster::KickCreature` / `KickBoxes` shove order — `crnonpl.cc:3057-3058`, `:3014-3015`
/// (`OffsetX={0,0,-1,1}, OffsetY={-1,1,0,0}` = North, South, West, East). Deterministic, no RNG.
const KICK_DIRS: [Direction; 4] = [
    Direction::North,
    Direction::South,
    Direction::West,
    Direction::East,
];

/// `y - 1 != posy`, `y + 1 != posy`, `x - 1 != posx`, `x + 1 != posx` (`crnonpl.c`
/// `KickBoxes`, `KickCreature`): nothing is kicked into the kicker's own row or column, so a
/// diagonal kicker leaves two of the four directions.
fn kicks_towards_kicker(dir: Direction, target: Position, kicker: Position) -> bool {
    match dir {
        Direction::North | Direction::South => target.y == kicker.y,
        _ => target.x == kicker.x,
    }
}

/// CipSoft `EFFECT_BLOCK_HIT` — graphical effect on a kick-kill / box delete
/// (`crnonpl.cc:3071`, `:3025`). This is the raw client wire byte: `encode_magic_effect` writes
/// `effect_id` verbatim on both eras (matching tvp-772 `ProtocolGame::sendMagicEffect`), so this
/// must be the on-wire value, **not** the 0-indexed `MagicEffect` enum.
///
/// Wire id `4` = `CONST_ME_BLOCKHIT` (the gray "spark"): CipSoft `EFFECT_BLOCK_HIT = 4`
/// (`tibia-game-master/src/enums.hh:180`) and tvp-772 `CONST_ME_BLOCKHIT = 4`
/// (`gameserver/src/const.h:14`). Was `3`, which is `CONST_ME_POFF` — the client rendered a poff
/// instead of the block-hit spark on kick-kills / box deletes.
const EFFECT_BLOCK_HIT: u8 = 4;

/// F2: cycle guard for recursive chain-push. C++ `KickCreature` has no explicit depth guard —
/// it relies on the fixed N,S,W,E offset order + `skip kicker's tile` check (`crnonpl.cc:3062-3064`)
/// to terminate. Rust is explicit: 8 levels is deeper than any realistic chain-push (a 5-monster
/// convoy only needs depth 4) while bounding pathological cycles (A→B→C→A).
const MAX_KICK_DEPTH: u8 = 8;

/// Outcome of the 772 pre-step kick gate — mirrors the `Execute=true` side of
/// `TMonster::MovePossible` (`crnonpl.cc:2225-2244`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MonsterKickOutcome {
    /// Not a 772 kick situation, or the destination was cleared — proceed with the normal step.
    Proceed,
    /// `MovePossible` returned false: a creature the mover may not kick stands there (its
    /// target, its master, an NPC, somebody it cannot see). The step fails with
    /// `MOVENOTPOSSIBLE`.
    Refused,
    /// 772 `EXHAUSTED` — a `KickCreature` kill (blocker boxed in). The mover must **not** step
    /// this beat; the caller runs `ToDoClear; Wait(1000); ToDoStart` (**Target preserved** —
    /// C++ `Execute` catch `cract.cc:870-877`; throw site `crnonpl.cc:2241-2242`).
    Exhausted,
    /// 772 `EXHAUSTED` — a player blocker on the destination tile. The mover must **not** step
    /// this beat; the caller runs `Target=0; ToDoClear; Wait(1000); ToDoStart` (**Target
    /// cleared** — C++ `crnonpl.cc:2236-2238` clears `Target` before `throw EXHAUSTED`).
    ExhaustedDropTarget,
}

impl GameWorld {
    /// 772 `TMonster::MovePossible(x, y, z, Execute=true)` (`crnonpl.c`): looks at the square
    /// from the top, kicks or shoves the first thing in the way and looks again, until the
    /// square is free, something refuses the step, or the monster is `EXHAUSTED`.
    ///
    /// For [`MonsterKickOutcome::ExhaustedDropTarget`] the caller clears `Target`.
    pub(crate) fn monster_push_before_step(
        &mut self,
        mover: CreatureId,
        dest: Position,
    ) -> MonsterKickOutcome {
        self.monster_clear_square(mover, dest, 0)
    }

    fn monster_clear_square(
        &mut self,
        mover: CreatureId,
        dest: Position,
        depth: u8,
    ) -> MonsterKickOutcome {
        if self.summon_blocked_next_to_master(mover, dest) {
            return MonsterKickOutcome::Refused;
        }
        for _ in 0..100 {
            let Some(from) = self.creatures.get(mover).map(CreatureKind::position) else {
                return MonsterKickOutcome::Refused;
            };
            match self.monster_square_verdict(mover, dest, true) {
                SquareVerdict::Free => return MonsterKickOutcome::Proceed,
                SquareVerdict::Refused => return MonsterKickOutcome::Refused,
                SquareVerdict::Player => return MonsterKickOutcome::ExhaustedDropTarget,
                SquareVerdict::Kick(blocker) => {
                    if !self.monster_kick_creature(mover, blocker, from, depth) {
                        return MonsterKickOutcome::Exhausted;
                    }
                }
                SquareVerdict::Shove(item) => {
                    self.monster_kick_single_box(mover, item, dest, from);
                }
            }
        }
        // `Try > 100`: `throw EXHAUSTED`.
        MonsterKickOutcome::Exhausted
    }

    /// [`Self::monster_push_before_step`] for the idle arms that test a single step (dance,
    /// roam). `Err` is the `EXHAUSTED` throw (player tile or kick-kill).
    pub(crate) fn monster_move_possible_execute(
        &mut self,
        mover: CreatureId,
        dest: Position,
    ) -> Result<bool, ()> {
        match self.monster_push_before_step(mover, dest) {
            MonsterKickOutcome::Proceed => Ok(true),
            MonsterKickOutcome::Refused => Ok(false),
            MonsterKickOutcome::Exhausted | MonsterKickOutcome::ExhaustedDropTarget => Err(()),
        }
    }

    // ───────────────────────── 772 (`MovePossible` / `KickCreature`) ─────────────────────────

    /// 772 `CanKickBoxes()` — race `KickBoxes` flag, or inherited from a monster master
    /// (`crnonpl.cc:2984-2992`).
    pub(crate) fn monster_can_kick_boxes(&self, mover: CreatureId) -> bool {
        let mut current = mover;
        // Bounded walk up the master chain to avoid cycles (summon-of-summon is shallow in 772).
        for _ in 0..8 {
            match self.creatures.get(current) {
                Some(CreatureKind::Monster(m)) => {
                    if m.can_push_items {
                        return true;
                    }
                    match m.base.master {
                        Some(master) => current = master,
                        None => return false,
                    }
                }
                _ => return false,
            }
        }
        false
    }

    /// Whether an `AVOID` item on `tile` stops `mover` (`crnonpl.cc:2262-2280`): a damaging
    /// field is ignored when PANIC or immune to its damage type; the rest block unless
    /// movable and the mover kicks boxes.
    pub(crate) fn monster_blocked_by_avoid(
        &self,
        mover: CreatureId,
        tile: &crate::tile::Tile,
        can_kick_boxes: bool,
    ) -> bool {
        let Some(m) = self.creatures.monster(mover) else {
            return true;
        };
        let panic = m.state == MonsterState::Panic;
        let body = tile.body();
        body.ground
            .into_iter()
            .chain(
                body.down_items()
                    .iter()
                    .chain(body.top_items().iter())
                    .filter_map(|&iid| self.items.get(iid))
                    .map(|item| item.item_type),
            )
            .any(|sid| {
                if !self.items_db.is_avoid(sid) {
                    return false;
                }
                let ignored = match self.items_db.avoid_damage_type(sid) {
                    Some(tfs_rust_content::items::FieldDamageType::Poison) => {
                        panic || m.immunity_poison
                    }
                    Some(tfs_rust_content::items::FieldDamageType::Fire) => {
                        panic || m.immunity_fire
                    }
                    Some(tfs_rust_content::items::FieldDamageType::Energy) => {
                        panic || m.immunity_energy
                    }
                    None => false,
                };
                !ignored && (self.items_db.is_immovable(sid) || !can_kick_boxes)
            })
    }

    /// Move one box to an adjacent `BANK && !UNPASS` tile, or delete it (`crnonpl.cc:3001-3027`).
    fn monster_kick_single_box(
        &mut self,
        mover: CreatureId,
        item_id: ItemId,
        item_pos: Position,
        mover_pos: Position,
    ) {
        let count = self.items.get(item_id).map_or(1, |i| i.count);
        for dir in KICK_DIRS {
            let target = item_pos.offset(dir);
            if kicks_towards_kicker(dir, target, mover_pos) {
                continue;
            }
            if !self.tile_is_bank_and_passable(target) {
                continue;
            }
            if self
                .internal_move_item(
                    Some(mover),
                    Cylinder::Tile { pos: item_pos },
                    Cylinder::Tile { pos: target },
                    item_id,
                    count,
                    CylinderFlags::default(),
                    None,
                )
                .is_ok()
            {
                return;
            }
        }

        // C++ KickBoxes: "Kein Platz zum Verschieben => löschen." Delete with the block-hit effect.
        self.broadcast_magic_effect(item_pos, EFFECT_BLOCK_HIT);
        self.internal_remove_item_from_tile(item_pos, item_id, count)
            .log_refused();
    }

    /// 772 `CoordinateFlag(Dest, BANK) && !CoordinateFlag(Dest, UNPASS)` — a walkable terrain tile
    /// with no solid blocker (`crnonpl.cc:3018-3019`).
    pub(crate) fn tile_is_bank_and_passable(&self, pos: Position) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        let Some(ground) = body.ground else {
            return false;
        };
        if !self.items_db.is_terrain_bank(ground) {
            return false;
        }
        // Any UNPASS item (or a solid-blocking tile flag) makes the tile non-passable.
        if (body.flags & tilestate::BLOCKSOLID) != 0 {
            return false;
        }
        // D1: 772 `objects.srv` TypeID 99 (creature container) = `{Container,Unpass}`
        // (`objects.srv:61-64`), so any creature on the tile makes
        // `CoordinateFlag(UNPASS)` true. Without this, a player/NPC Gate B wrongly
        // *passes* on an occupied tile and the block lands later (wrong error code).
        if !body.creatures().is_empty() {
            return false;
        }
        !body
            .down_items()
            .iter()
            .chain(body.top_items().iter())
            .any(|&iid| {
                self.items
                    .get(iid)
                    .is_some_and(|it| self.items_db.is_unpassable(it.item_type))
            })
    }

    /// 772 `TMonster::KickCreature` (`crnonpl.c`): moves the blocker to the first of north,
    /// south, west and east that its own `MovePossible(Execute=true)` allows, so it kicks in
    /// turn what stands there. With no such square the blocker is killed, credited to the
    /// kicker. When the blocker's own check throws (a player there, or a kill further on),
    /// the kick just fails: no other side is tried and the blocker lives.
    ///
    /// `true` if the blocker moved. `depth` bounds the chain; the original has no bound.
    fn monster_kick_creature(
        &mut self,
        kicker: CreatureId,
        blocker: CreatureId,
        kicker_pos: Position,
        depth: u8,
    ) -> bool {
        if depth >= MAX_KICK_DEPTH {
            return false;
        }
        let Some(CreatureKind::Monster(m)) = self.creatures.get(blocker) else {
            return false;
        };
        let blocker_pos = m.base.position;
        for dir in KICK_DIRS {
            let try_pos = blocker_pos.offset(dir);
            if kicks_towards_kicker(dir, try_pos, kicker_pos) {
                continue;
            }
            match self.monster_clear_square(blocker, try_pos, depth + 1) {
                MonsterKickOutcome::Proceed => {}
                MonsterKickOutcome::Refused => continue,
                MonsterKickOutcome::Exhausted => return false,
                MonsterKickOutcome::ExhaustedDropTarget => {
                    if let Some(k) = self.creatures.get_mut(blocker) {
                        k.base_mut().follow_target = None;
                    }
                    return false;
                }
            }
            // `!CoordinateAvoid(Dest)`, after the kicks of `MovePossible`: nobody is shoved
            // onto a field, even one that would not hurt.
            if self.tile_has_avoid(try_pos) {
                continue;
            }
            // `::Move`: `NotifyTurn` (facing only, no `0x6B`), then the announced moves.
            // It does not clear the kicked creature's list: its next `Go` finds the old
            // destination out of reach and throws `NOTACCESSIBLE` (`cract.c` `Go`). Its wakeup
            // and `EarliestWalkTime` go on as they were.
            if let Some(k) = self.creatures.get_mut(blocker) {
                crate::walk::set_direction_from_step_for_kick(blocker_pos, try_pos, k);
            }
            self.push_moves_announced_one_by_one(blocker, blocker_pos, try_pos);
            return true;
        }

        // "Kein Platz zum Verschieben => Töten."
        self.monster_kick_creature_kill(kicker, blocker, blocker_pos);
        false
    }

    /// KickCreature kill arm — `crnonpl.cc:3074-3080`:
    /// `GraphicalEffect(EFFECT_BLOCK_HIT); Combat.AddDamageToCombatList(kicker, fullHP); Kill()`.
    /// Used when no N/S/W/E escape tile is free.
    fn monster_kick_creature_kill(
        &mut self,
        kicker: CreatureId,
        blocker: CreatureId,
        blocker_pos: Position,
    ) {
        self.broadcast_magic_effect(blocker_pos, EFFECT_BLOCK_HIT);
        let victim_hp = self.creatures.get(blocker).map_or(0, |k| k.base().health);
        if victim_hp > 0 {
            crate::combat::execute(
                &mut self.creatures,
                Some(kicker),
                blocker,
                &crate::combat::CombatDamage {
                    primary: (CombatType::Physical, -victim_hp),
                    secondary: (CombatType::Physical, 0),
                },
                &crate::combat::CombatParams::default(),
            );
        }
        // C++ `Kill()` — HP 0 + `Death()` flags; ProcessCreatures destructor removes.
        // `Skills[2]->Set(0)` sends the health bar even when the blocker was dead already.
        if self.creature_is_dead(blocker) {
            self.announce_health_zero(blocker);
        } else {
            self.mark_dead(blocker);
        }
    }
}

#[cfg(test)]
#[path = "monster_push_tests.rs"]
mod tests;
