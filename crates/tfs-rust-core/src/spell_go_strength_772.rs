//! 7.72 haste spells: `CastSpell` arms 6 (`utani hur`) and 39 (`utani gran hur`), both
//! `MagicGoStrength(Actor, Actor, ...)` (`magic.cc:3430-3433`, `:3500-3503`, `:2258`).
//!
//! The caller has already run `CheckMana` (mana, soul and the spell clock). This is the
//! rest of `MagicGoStrength`: `SetMDAct`, `SetTimer(SKILL_GO_STRENGTH, Duration, 10, 10,
//! -1)` (its `Event` sends the icons, then the speed), then the green effect on the actor
//! and the red effect on the target.

use tfs_rust_common::enums::ConditionType;

use crate::condition::{ActiveCondition, ConditionData};
use crate::creature::{CreatureKind, speed_mdact};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;

const EFFECT_MAGIC_RED: u8 = 14;
const EFFECT_MAGIC_GREEN: u8 = 15;

/// `(Percent, Duration)` of a self-cast go-strength spell, by its words.
fn go_strength_spell(words: &str) -> Option<(i32, i32)> {
    let key: String = words
        .chars()
        .filter(|c| !matches!(c, ',' | ' '))
        .collect::<String>()
        .to_ascii_lowercase();
    match key.as_str() {
        // Spell 6 "Haste": `MagicGoStrength(Actor, Actor, ManaPoints, SoulPoints, 30, 3)`.
        "utanihur" => Some((30, 3)),
        // Spell 39 "Strong Haste": `MagicGoStrength(..., 70, 2)`.
        "utanigranhur" => Some((70, 2)),
        _ => None,
    }
}

impl GameWorld {
    /// `Some(true)` when `words` is a 7.72 haste spell and it was cast natively.
    pub(crate) fn cast_go_strength_spell_772(
        &mut self,
        words: &str,
        cid: CreatureId,
    ) -> Option<bool> {
        let (percent, duration) = go_strength_spell(words)?;
        let go_act = self.creatures.get(cid)?.base().base_speed;
        let cond = ActiveCondition {
            id: 0,
            sub_id: 0,
            ctype: ConditionType::Haste,
            data: ConditionData::Speed {
                flat_delta: speed_mdact(go_act, percent),
            },
            timer_rounds_left: Some(duration),
            skill_count: 10,
            skill_max_count: 10,
            field_dot: false,
        };
        // One go-strength timer: a new one replaces haste or paralysis.
        if let Some(kind) = self.creatures.get_mut(cid) {
            kind.base_mut()
                .active_conditions
                .retain(|c| !matches!(c.ctype, ConditionType::Haste | ConditionType::Paralyze));
        }
        crate::combat::apply_condition(&mut self.creatures, cid, cond);
        if let Some(kind) = self.creatures.get_mut(cid) {
            Self::recompute_speed_from_conditions(kind.base_mut());
        }
        if matches!(self.creatures.get(cid), Some(CreatureKind::Player(_))) {
            self.send_player_icons(cid);
        }
        self.announce_creature_speed(cid);
        if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
            self.broadcast_magic_effect(pos, EFFECT_MAGIC_GREEN);
            self.broadcast_magic_effect(pos, EFFECT_MAGIC_RED);
        }
        Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::go_strength_spell;

    #[test]
    fn haste_words_map_to_7_72_arms() {
        assert_eq!(go_strength_spell("ut,ani, hur"), Some((30, 3)));
        assert_eq!(go_strength_spell("utani hur"), Some((30, 3)));
        assert_eq!(go_strength_spell("Utani Gran Hur"), Some((70, 2)));
        assert_eq!(go_strength_spell("utevo lux"), None);
    }
}
