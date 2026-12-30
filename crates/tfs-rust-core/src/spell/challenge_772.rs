//! 7.72 Challenge (`exeta res`): `CastSpell` arm 93 calls `Challenge(Actor, Mana, Soul, 2)`
//! (`magic.cc:2629-2668`, `:3620-3622`).
//!
//! The caller has already run `CheckMana`. For every `Circle` tile up to radius 2 that
//! `ThrowPossible(Actor, Field, 0)` reaches, the tile gets the blue effect and the first
//! creature there, if it is a monster, is challenged: `ChallengeMonster` is
//! `TMonster::SetTarget` in the original binary (a summon refuses it; otherwise
//! `Rotate(Challenger)`, `Target = Challenger`, `ToDoYield`). There is no target lock:
//! the monster's own target choice runs again on its next `IdleStimulus`.

use crate::combat::circles::DISC_RINGS;
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use tfs_rust_common::Position;

const EFFECT_MAGIC_BLUE: u8 = 13;

impl GameWorld {
    /// `Challenge(Actor, ManaPoints, SoulPoints, Radius)` after its `CheckMana`.
    pub(crate) fn cast_challenge_772(&mut self, cid: CreatureId, radius: usize) -> bool {
        let Some(actor) = self.creatures.get(cid).map(|k| k.position()) else {
            return false;
        };
        for ring in DISC_RINGS.iter().take(radius + 1) {
            for &(dx, dy) in *ring {
                let (x, y) = (i32::from(actor.x) + dx, i32::from(actor.y) + dy);
                let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) else {
                    continue;
                };
                let field = Position::new(x, y, actor.z);
                if !self.map.throw_possible(actor, field, 0) {
                    continue;
                }
                self.broadcast_magic_effect(field, EFFECT_MAGIC_BLUE);
                // `GetFirstSpecObject(Field, TYPEID_CREATURE_CONTAINER)`.
                let first = self
                    .map
                    .get_tile(field)
                    .and_then(|t| t.body().creatures().first().copied());
                if let Some(victim) = first
                    && matches!(self.creatures.get(victim), Some(CreatureKind::Monster(_)))
                {
                    self.monster_set_target_772(victim, cid);
                }
            }
        }
        true
    }

    /// `TMonster::SetTarget` (original binary; `crnonpl.c` `SetTarget` in the byte-exact
    /// rebuild): a summon keeps its master's orders; otherwise turn to the new target,
    /// take it and yield so `IdleStimulus` acts on it.
    pub(crate) fn monster_set_target_772(&mut self, monster: CreatureId, target: CreatureId) {
        let is_summon = self
            .creatures
            .monster(monster)
            .is_some_and(|m| m.base.is_summon());
        if is_summon {
            return;
        }
        self.monster_face_toward(monster, target, true);
        // Only `Target` changes: a monster busy with a step or an attack ends that first,
        // against whom it had chosen (`ToDoYield` does nothing while the list runs).
        if let Some(k) = self.creatures.get_mut(monster)
            && k.base().todo.locked
        {
            k.base_mut().follow_target = Some(target);
            return;
        }
        let _ = self.monster_set_follow_creature(monster, Some(target));
        self.creature_todo_yield(monster);
    }
}
