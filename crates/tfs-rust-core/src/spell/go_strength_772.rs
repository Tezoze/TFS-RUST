//! 7.72 haste spells: `CastSpell` arms 6 (`utani hur`) and 39 (`utani gran hur`), both
//! `MagicGoStrength(Actor, Actor, ...)` (`magic.cc:3430-3433`, `:3500-3503`, `:2258`).
//!
//! The caller has already run `CheckMana` (mana, soul and the spell clock). This is the
//! rest of `MagicGoStrength`: `SetMDAct`, `SetTimer(SKILL_GO_STRENGTH, Duration, 10, 10,
//! -1)` (its `Event` sends the icons, then the speed), then the green effect on the actor
//! and the red effect on the target.

use tfs_rust_common::enums::ConditionType;

use crate::condition::{ActiveCondition, ConditionData};
use crate::creature::speed_mdact;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;

const EFFECT_MAGIC_RED: u8 = 14;
const EFFECT_MAGIC_GREEN: u8 = 15;

/// `(Percent, Duration, ticks per round)` of a self-cast go-strength spell, by its words.
fn go_strength_spell(words: &str) -> Option<(i32, i32, i32)> {
    let key: String = words
        .chars()
        .filter(|c| !matches!(c, ',' | ' '))
        .collect::<String>()
        .to_ascii_lowercase();
    match key.as_str() {
        // Spell 6 "Haste": `MagicGoStrength(Actor, Actor, ManaPoints, SoulPoints, 30, 3)`.
        "utanihur" => Some((30, 3, 10)),
        // Spell 39 "Strong Haste": `MagicGoStrength(..., 70, 2)`.
        "utanigranhur" => Some((70, 2, 10)),
        // 8.4 "Charge" (knights only, so no 7.72 version has these words): +90% speed
        // for 5 seconds (TibiaWiki "Charge" rev 277939, 2010-01-19). A timer of Cycle
        // `c` and Count `n` lasts `c * (n + 1)` rounds (haste: 3 * 11 = 33 s).
        "utanitempohur" => Some((90, 1, 4)),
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
        let (percent, duration, ticks) = go_strength_spell(words)?;
        let go_act = self.creatures.get(cid)?.base().base_speed;
        let mut delta = speed_mdact(go_act, percent);
        // 8.60 haste: `BaseSpeed * 1.3 - 24` and `BaseSpeed * 1.7 - 56` (TibiaWiki
        // "Formulae" rev 322095, 2010-08-22). The wiki's BaseSpeed is the speed the client
        // shows, `2 * GoStrength + 80` (`sending.cc:265`), so the offsets are taken off in
        // those units and the change is halved back into GoStrength.
        if let Some((haste, strong)) = self.mechanics.profile.haste_speed_offsets {
            let offset = match percent {
                30 => Some(haste),
                70 => Some(strong),
                _ => None,
            };
            if let Some(offset) = offset {
                delta = ((2 * go_act + 80) * percent / 100 - offset) / 2;
            }
        }
        self.apply_go_strength(cid, delta.max(0), duration, ticks);
        Some(true)
    }

    /// `SetTimer(SKILL_GO_STRENGTH, Duration, ticks, ticks)` with a flat speed change, the
    /// icons, the speed and the green and red effects of a self-cast haste.
    pub(crate) fn apply_go_strength(
        &mut self,
        cid: CreatureId,
        flat_delta: i32,
        duration: i32,
        ticks: i32,
    ) {
        let cond = ActiveCondition {
            id: 0,
            sub_id: 0,
            ctype: ConditionType::Haste,
            data: ConditionData::Speed { flat_delta },
            timer_rounds_left: Some(duration),
            skill_count: ticks,
            skill_max_count: ticks,
            non_lethal: false,
            full_player_damage: false,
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
        if self.creatures.player(cid).is_some() {
            self.send_player_icons(cid);
        }
        self.announce_creature_speed(cid);
        if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
            self.broadcast_magic_effect(pos, EFFECT_MAGIC_GREEN);
            self.broadcast_magic_effect(pos, EFFECT_MAGIC_RED);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::go_strength_spell;

    #[test]
    fn haste_words_map_to_7_72_arms() {
        assert_eq!(go_strength_spell("ut,ani, hur"), Some((30, 3, 10)));
        assert_eq!(go_strength_spell("utani hur"), Some((30, 3, 10)));
        assert_eq!(go_strength_spell("Utani Gran Hur"), Some((70, 2, 10)));
        assert_eq!(go_strength_spell("ut,ani, tempo, hur"), Some((90, 1, 4)));
        assert_eq!(go_strength_spell("utevo lux"), None);
    }
}
