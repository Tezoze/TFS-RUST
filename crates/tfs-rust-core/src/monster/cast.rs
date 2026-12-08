//! 772 monster spell casting: impact build and shape dispatch.
//!
//! `TMonster::IdleStimulus` CASTING (`crnonpl.cc:2590-2760`) rolls each spell's delay and
//! flee gates, then:
//! 1. builds the impact, drawing its `ComputeDamage` roll once per cast (`magic.cc:776`),
//!    before it knows whether anything will be hit;
//! 2. casts only when `!Impact->isAggressive() || (Target != 0 && Target != Master)`;
//! 3. runs the shape. Victim, Destination and Angle first `Rotate(Target)`.
//!
//! The shape primitives (`magic.cc:400-610`) apply the impact before the graphical
//! effect, and an area spell finishes each tile (field, creatures, effect) before the next.

use crate::creature::{MonsterSpell, SpellImpact, SpellShape};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::monster::ai::chebyshev;
use tfs_rust_common::Position;
use tfs_rust_common::enums::Direction;

/// 772 `ComputeDamage` for a monster (`magic.cc:776-779`): one draw only when the
/// variation is not zero. Monsters get no level multiplier.
fn compute_damage(world: &GameWorld, base: i32, variation: i32) -> i32 {
    if variation != 0 {
        base + world.parity_random(-variation, variation)
    } else {
        base
    }
}

impl GameWorld {
    /// The value the 772 impact is built with (`crnonpl.cc:2603-2667`).
    fn monster_cast_power(&self, spell: &MonsterSpell) -> i32 {
        match &spell.impact {
            SpellImpact::Damage {
                base, variation, ..
            }
            | SpellImpact::Healing { base, variation } => compute_damage(self, *base, *variation),
            SpellImpact::Strength {
                percent, variation, ..
            } => compute_damage(self, *percent, *variation),
            SpellImpact::Speed {
                percent, variation, ..
            } => compute_damage(self, *percent, *variation),
            // Data-pack conditions are 772 periodic `Damage` spells: `cycle` is the `.mon`
            // `Damage` and `min_cycle` its `Variation` (ferumbras `Damage (32, 400, 350)` is
            // `cycle = 400, min_cycle = 350`), rolled by `ComputeDamage` like any damage.
            SpellImpact::Condition {
                cycle, min_cycle, ..
            } => compute_damage(self, *cycle, *min_cycle),
            // `Drunken` variation is 0 in every `.mon`; Field, Outfit and Summon draw nothing.
            SpellImpact::Drunk { .. }
            | SpellImpact::Field { .. }
            | SpellImpact::Summon { .. }
            | SpellImpact::Outfit { .. }
            | SpellImpact::Invisible { .. } => 0,
        }
    }

    /// One spell of the CASTING loop after its delay and flee rolls passed.
    pub(crate) fn monster_cast_spell(
        &mut self,
        cid: CreatureId,
        spell: &MonsterSpell,
        target_id: Option<CreatureId>,
    ) {
        // `IMPACT_SUMMON` builds no impact for a summoned caster (`crnonpl.cc:2665-2671`), so
        // nothing is cast: no `handleField`, no effect.
        if matches!(spell.impact, SpellImpact::Summon { .. })
            && self
                .creatures
                .get(cid)
                .is_some_and(|k| k.base().is_summon())
        {
            return;
        }
        let power = self.monster_cast_power(spell);

        // `crnonpl.cc:2696`: `!isAggressive() || (Target != 0 && Target != Master)`.
        let aggressive = spell.impact.is_aggressive();
        if aggressive {
            let Some(tid) = target_id else { return };
            let master = self.creatures.get(cid).and_then(|k| k.base().master);
            if master == Some(tid) {
                return;
            }
        }
        let Some(pos) = self.creatures.get(cid).map(|k| k.position()) else {
            return;
        };
        let target = target_id.filter(|tid| self.creatures.contains_key(*tid));

        match spell.shape {
            SpellShape::Actor => {
                // `ActorShapeSpell` (`magic.cc:400-414`).
                if aggressive && self.tile_in_protection_zone(pos) {
                    return;
                }
                self.monster_idle_apply_spell_impact(cid, cid, spell, power);
                if let Some(effect) = spell.area_effect {
                    self.broadcast_magic_effect(pos, effect);
                }
            }
            SpellShape::Victim => {
                let Some(tid) = target else { return };
                self.monster_face_toward(cid, tid, true);
                self.monster_cast_victim(cid, tid, pos, spell, power, aggressive);
            }
            SpellShape::Origin => {
                // `OriginShapeSpell` (`magic.cc:503-510`).
                let tiles = Self::monster_idle_spell_tiles(spell, pos, Direction::North, pos);
                self.monster_cast_area(cid, &tiles, pos, spell, power, aggressive);
            }
            SpellShape::Destination => {
                let Some(tid) = target else { return };
                self.monster_face_toward(cid, tid, true);
                let Some(dest) = self.creatures.get(tid).map(|k| k.position()) else {
                    return;
                };
                // `CircleShapeSpell` (`magic.cc:512-534`).
                let distance = chebyshev(pos, dest);
                if distance > spell.range || pos.z != dest.z {
                    return;
                }
                if !self.map.throw_possible(pos, dest, 0) {
                    return;
                }
                if distance > 0
                    && let Some(shoot) = spell.shoot_effect
                {
                    self.broadcast_distance_shoot(pos, dest, shoot);
                }
                let tiles = Self::monster_idle_spell_tiles(spell, pos, Direction::North, dest);
                self.monster_cast_area(cid, &tiles, dest, spell, power, aggressive);
            }
            SpellShape::Angle => {
                // `crnonpl.cc:2745-2752`: rotate when there is a target, cast either way.
                if let Some(tid) = target {
                    self.monster_face_toward(cid, tid, true);
                }
                let dir = self
                    .creatures
                    .get(cid)
                    .map(|k| k.base().direction)
                    .unwrap_or(Direction::North);
                let tiles = Self::monster_idle_spell_tiles(spell, pos, dir, pos);
                self.monster_cast_area(cid, &tiles, pos, spell, power, aggressive);
            }
        }
    }

    /// `VictimShapeSpell` (`magic.cc:416-452`).
    fn monster_cast_victim(
        &mut self,
        cid: CreatureId,
        tid: CreatureId,
        pos: Position,
        spell: &MonsterSpell,
        power: i32,
        aggressive: bool,
    ) {
        let Some(victim_pos) = self.creatures.get(tid).map(|k| k.position()) else {
            return;
        };
        if pos.z != victim_pos.z {
            return;
        }
        let distance = chebyshev(pos, victim_pos);
        if distance > spell.range {
            return;
        }
        if aggressive && self.tile_in_protection_zone(victim_pos) {
            return;
        }
        if !self.map.throw_possible(pos, victim_pos, 0) {
            return;
        }
        if distance > 0
            && let Some(shoot) = spell.shoot_effect
        {
            self.broadcast_distance_shoot(pos, victim_pos, shoot);
        }
        self.monster_idle_apply_spell_impact(cid, tid, spell, power);
        if let Some(effect) = spell.area_effect {
            self.broadcast_magic_effect(victim_pos, effect);
        }
    }

    /// `ExecuteCircleSpell` (`magic.cc:458-500`) and the `AngleShapeSpell` tile body
    /// (`magic.cc:583-606`): per tile, PZ and `ThrowPossible(origin, tile)` gates, then
    /// `handleField`, `handleCreature` for each creature on the tile, then the effect.
    fn monster_cast_area(
        &mut self,
        cid: CreatureId,
        tiles: &[Position],
        los_origin: Position,
        spell: &MonsterSpell,
        power: i32,
        aggressive: bool,
    ) {
        for &tile in tiles {
            if aggressive && self.tile_in_protection_zone(tile) {
                continue;
            }
            if !self.map.throw_possible(los_origin, tile, 0) {
                continue;
            }
            self.monster_idle_apply_spell_field(cid, tile, spell);
            let victims: Vec<CreatureId> = self
                .map
                .get_tile(tile)
                .map(|t| t.body().creatures().to_vec())
                .unwrap_or_default();
            for victim in victims {
                if matches!(self.creatures.get(victim), Some(k) if k.position() == tile) {
                    self.monster_idle_apply_spell_impact(cid, victim, spell, power);
                }
            }
            if let Some(effect) = spell.area_effect {
                self.broadcast_magic_effect(tile, effect);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn healing_is_the_only_peaceful_impact() {
        // 772 `TImpact::isAggressive` returns true; only `THealingImpact` overrides it
        // (`magic.cc:119`, `magic.cc:210`).
        assert!(
            !SpellImpact::Healing {
                base: 10,
                variation: 2
            }
            .is_aggressive()
        );
        assert!(
            SpellImpact::Speed {
                percent: 60,
                variation: 5,
                duration: 3000
            }
            .is_aggressive()
        );
        assert!(SpellImpact::Invisible { duration: 1000 }.is_aggressive());
    }
}
