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
const CHALLENGE_RADIUS: usize = 2;

fn is_challenge_words(words: &str) -> bool {
    let key: String = words
        .chars()
        .filter(|c| !matches!(c, ',' | ' '))
        .collect::<String>()
        .to_ascii_lowercase();
    key == "exetares"
}

impl GameWorld {
    /// `Some(true)` when `words` is the 7.72 Challenge spell and it was cast natively.
    pub(crate) fn cast_challenge_spell_772(
        &mut self,
        words: &str,
        cid: CreatureId,
    ) -> Option<bool> {
        if !is_challenge_words(words) {
            return None;
        }
        let actor = self.creatures.get(cid)?.position();
        for ring in &DISC_RINGS[..=CHALLENGE_RADIUS] {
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
        Some(true)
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
        let _ = self.monster_set_follow_creature(monster, Some(target));
        self.creature_todo_yield(monster);
    }
}

#[cfg(test)]
mod tests {
    use super::is_challenge_words;

    #[test]
    fn challenge_words() {
        assert!(is_challenge_words("exeta res"));
        assert!(is_challenge_words("ex,eta, res"));
        assert!(!is_challenge_words("exura"));
    }
}
