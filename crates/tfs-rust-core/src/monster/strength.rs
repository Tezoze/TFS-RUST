//! 772 `TStrengthImpact` — monster spells that raise or lower combat skills for a while.
//!
//! C++ reference: `magic.cc:289-340` (`TStrengthImpact::handleCreature`), `crnonpl.cc:2647-2654`
//! (CASTING builds it with `ComputeDamage(Percent, Variation)`), `crskill.cc:567-583`
//! (`TSkillProbe::SetTimer` sends the player data), `crskill.cc:641-658` (`TSkillProbe::Event` zeroes `MDAct`
//! and sends the skills when the timer runs out), `crskill.cc:1206-1223` (`DelTimer` +
//! `SetTimer` re-append the skill to the timer list).

use tfs_rust_common::enums::ConditionType;

use crate::condition::{ActiveCondition, ConditionData};
use crate::creature::{CreatureKind, creature_immune_paralyze, duration_ms_to_rounds};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player::combat::SkillNr;

/// 772 skill numbers handled by `TStrengthImpact` (`enums.hh:561-566`).
pub(crate) const SKILL_SHIELDING: u32 = 6;
pub(crate) const SKILL_DISTANCE: u32 = 7;
pub(crate) const SKILL_SWORD: u32 = 8;
pub(crate) const SKILL_CLUB: u32 = 9;
pub(crate) const SKILL_AXE: u32 = 10;
pub(crate) const SKILL_FIST: u32 = 11;

/// The Rust skill for a 772 combat skill number.
pub(crate) fn skill_nr_from_772(skill: u32) -> Option<SkillNr> {
    match skill {
        SKILL_SHIELDING => Some(SkillNr::Shielding),
        SKILL_DISTANCE => Some(SkillNr::Distance),
        SKILL_SWORD => Some(SkillNr::Sword),
        SKILL_CLUB => Some(SkillNr::Club),
        SKILL_AXE => Some(SkillNr::Axe),
        SKILL_FIST => Some(SkillNr::Fist),
        _ => None,
    }
}

/// Whether a `TStrengthImpact` with these `Skills` bits touches the 772 skill `skill`
/// (`magic.cc:318-331`).
fn strength_skill_selected(skills: i32, skill: u32) -> bool {
    match skill {
        SKILL_SWORD | SKILL_CLUB | SKILL_AXE | SKILL_FIST => skills & 1 != 0,
        SKILL_DISTANCE => skills & 2 != 0,
        SKILL_SHIELDING => skills & 4 != 0,
        _ => false,
    }
}

/// `SetMDAct` value: `Percent` of `Act`, or `-Act - 20` below -100 % (`magic.cc:333-337`).
fn strength_mdact(act: i32, percent: i32) -> i32 {
    if percent < -100 {
        -act - 20
    } else {
        (act * percent) / 100
    }
}

impl GameWorld {
    /// `TStrengthImpact::handleCreature` (`magic.cc:302-340`).
    pub(crate) fn strength_impact_handle_creature(
        &mut self,
        actor: CreatureId,
        victim: CreatureId,
        skills: i32,
        percent: i32,
        duration_ms: i32,
    ) {
        let Some(kind) = self.creatures.get(victim) else {
            return;
        };
        if matches!(kind, CreatureKind::Npc(_)) {
            return;
        }
        // `IsAggressionValid` (`magic.cc:87-106`): not the actor itself, not a `NoParalyze`
        // race, not an invulnerable player.
        if percent < 0
            && (actor == victim
                || creature_immune_paralyze(kind)
                || self.player_is_invulnerable(victim))
        {
            return;
        }
        // `SetTimer(SkillNr, Duration, 1, 1, -1)`: Cycle = seconds, Count = MaxCount = 1.
        let cycle = duration_ms_to_rounds(duration_ms).unwrap_or(0);
        for skill in SKILL_SHIELDING..=SKILL_FIST {
            if !strength_skill_selected(skills, skill) {
                continue;
            }
            let Some(skill_nr) = skill_nr_from_772(skill) else {
                continue;
            };
            let Some(kind) = self.creatures.get_mut(victim) else {
                return;
            };
            match kind {
                CreatureKind::Player(p) => {
                    let act = p.skill_act(skill_nr);
                    p.mdact_skills[skill_nr.try_index()] = strength_mdact(act, percent);
                }
                // A monster's only trained combat skill is `FistFighting`; its other skills
                // have `Act` 0, so their `MDAct` stays 0.
                CreatureKind::Monster(m) if skill == SKILL_FIST => {
                    m.fist_mdact = strength_mdact(m.melee_skill, percent);
                }
                CreatureKind::Monster(_) | CreatureKind::Npc(_) => {}
            }
            let base = kind.base_mut();
            crate::condition::set_timer_swap_pop(
                &mut base.active_conditions,
                ActiveCondition {
                    id: 0,
                    sub_id: skill,
                    ctype: ConditionType::Attributes,
                    data: ConditionData::Generic { ticks: duration_ms },
                    timer_rounds_left: Some(cycle),
                    skill_count: 1,
                    skill_max_count: 1,
                    non_lethal: false,
                    full_player_damage: false,
                },
            );
            // `TSkillProbe::SetTimer` runs `CheckState` (no state bit changes) and sends
            // `SendPlayerData`, not the skills, once per skill (`crskill.cc:567-583`).
            if self.creatures.player(victim).is_some() {
                self.send_player_stats(victim);
            }
        }
    }

    /// `TSkillProbe::Event` at `Cycle == 0` (`crskill.cc:641-658`): `MDAct = 0`, then
    /// `SendPlayerSkills` for a player.
    pub(crate) fn strength_timer_ended(&mut self, cid: CreatureId, skill: u32) {
        let Some(skill_nr) = skill_nr_from_772(skill) else {
            return;
        };
        match self.creatures.get_mut(cid) {
            Some(CreatureKind::Player(p)) => {
                p.clear_skill_mdact(skill_nr);
                self.send_player_skills(cid);
            }
            Some(CreatureKind::Monster(m)) if skill == SKILL_FIST => m.fist_mdact = 0,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strength_bits_pick_the_772_skills() {
        assert!(strength_skill_selected(1, SKILL_FIST));
        assert!(strength_skill_selected(1, SKILL_SWORD));
        assert!(!strength_skill_selected(1, SKILL_DISTANCE));
        assert!(strength_skill_selected(2, SKILL_DISTANCE));
        assert!(!strength_skill_selected(2, SKILL_SHIELDING));
        assert!(strength_skill_selected(5, SKILL_SHIELDING));
        assert!(strength_skill_selected(5, SKILL_AXE));
    }

    #[test]
    fn strength_mdact_matches_set_md_act() {
        assert_eq!(strength_mdact(50, -70), -35);
        assert_eq!(strength_mdact(80, 60), 48);
        assert_eq!(strength_mdact(40, -101), -60);
    }
}
