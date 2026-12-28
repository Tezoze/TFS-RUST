//! 772 `TOutfitImpact` — monster `Outfit` spells and empty-outfit invisibility.
//!
//! C++ reference: `magic.cc:347-367` `TOutfitImpact::handleCreature`,
//! `crskill.cc:925-962` `TSkillIllusion::SetTimer` / `Event`.
//!
//! 7.72 keeps one illusion timer (`SKILL_ILLUSION`) per creature. The impact overwrites
//! `Outfit` with no checks and no `Damage` call, then runs `SetTimer(SKILL_ILLUSION, 1,
//! Duration, Duration)`: the timer counts `Duration` rounds, and the next round's `Event`
//! (`Cycle` 1 -> 0) restores `OrgOutfit`. Invisibility is the empty outfit `(0, 0)`.

use tfs_rust_common::enums::ConditionType;

use crate::condition::{ActiveCondition, ConditionData};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;

/// The outfit a `TOutfitImpact` puts on its victim. `None` is `TOutfit::Invisible()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct IllusionOutfit {
    pub look_type: i32,
    pub look_head: u8,
    pub look_body: u8,
    pub look_legs: u8,
    pub look_feet: u8,
    pub look_type_ex: u16,
}

/// Whether a condition is the creature's illusion timer (`SKILL_ILLUSION`).
pub(crate) fn is_illusion_condition(c: &ActiveCondition) -> bool {
    matches!(c.ctype, ConditionType::Outfit | ConditionType::Invisible)
}

/// `TSkillIllusion::SetTimer(1, Duration, Duration)` as an [`ActiveCondition`].
pub(crate) fn illusion_timer(outfit: Option<IllusionOutfit>, duration_s: i32) -> ActiveCondition {
    let (ctype, data) = match outfit {
        Some(o) => (
            ConditionType::Outfit,
            ConditionData::Outfit {
                look_type: o.look_type,
                look_type_ex: o.look_type_ex,
            },
        ),
        None => (
            ConditionType::Invisible,
            ConditionData::Generic {
                ticks: duration_s.saturating_mul(1000),
            },
        ),
    };
    ActiveCondition {
        id: 0,
        sub_id: 0,
        ctype,
        data,
        timer_rounds_left: Some(1),
        skill_count: duration_s,
        skill_max_count: duration_s,
        non_lethal: false,
        full_player_damage: false,
    }
}

impl GameWorld {
    /// `TOutfitImpact::handleCreature` (`magic.cc:359-367`) with `TSkillIllusion::SetTimer`
    /// (`crskill.cc:925-946`): replace the illusion timer and always announce the outfit.
    pub(crate) fn outfit_impact_handle_creature(
        &mut self,
        victim: CreatureId,
        outfit: Option<IllusionOutfit>,
        duration_s: i32,
    ) {
        let Some(kind) = self.creatures.get_mut(victim) else {
            return;
        };
        // `TSkillBase::SetTimer` = `DelTimer` (swap-and-pop) + append (`crskill.cc:1206-1247`).
        let list = &mut kind.base_mut().active_conditions;
        if let Some(i) = list.iter().position(is_illusion_condition) {
            list.swap_remove(i);
        }
        list.push(illusion_timer(outfit, duration_s));
        // `AnnounceChangedCreature(CREATURE_OUTFIT_CHANGED)`.
        match outfit {
            None => self.announce_player_change_visible(victim, false),
            Some(o) => self.announce_illusion_outfit(victim, o),
        }
    }

    /// `TSkillIllusion::Event` at `Cycle == 0` (`crskill.cc:948-962`): `Outfit = OrgOutfit`
    /// and `AnnounceChangedCreature(CREATURE_OUTFIT_CHANGED)`, then
    /// `NotifyAllCreatures(OBJECT_CHANGED)`: a sleeping monster wakes on its own change
    /// (`crnonpl.cc:2976-2980`) and nearby creatures get a move stimulus.
    pub(crate) fn restore_illusion_outfit(&mut self, cid: CreatureId) {
        self.announce_player_change_visible(cid, true);
        let Some(pos) = self.creatures.get(cid).map(|k| k.position()) else {
            return;
        };
        self.monster_dispatch_creature_move(cid, pos, pos);
        self.npc_dispatch_creature_move(cid, pos, pos, false);
    }

    fn announce_illusion_outfit(&mut self, cid: CreatureId, o: IllusionOutfit) {
        let Some(kind) = self.creatures.get(cid) else {
            return;
        };
        let pos = kind.position();
        let wire_id = crate::login_out::creature_wire_id(cid, kind);
        let wire = tfs_rust_net::creature_encode::OutfitWire {
            look_type: o.look_type.max(0) as u16,
            look_head: o.look_head,
            look_body: o.look_body,
            look_legs: o.look_legs,
            look_feet: o.look_feet,
            look_addons: 0,
            look_mount: 0,
            look_type_ex: crate::login_out::wire_look_type_ex(self, o.look_type_ex),
        };
        let msg = self
            .codec
            .encode_creature_outfit(wire_id, &self.codec.known_look(wire));
        // `AnnounceChangedCreature(CREATURE_OUTFIT_CHANGED)` (`operate.cc:61-90`): knowers in
        // game state only.
        self.broadcast_to_knowers(cid, pos, wire_id, msg.into_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill_timer::TimerStep;

    #[test]
    fn illusion_restores_after_duration_plus_one_rounds() {
        let mut c = illusion_timer(None, 2);
        let mut rounds = 0;
        loop {
            rounds += 1;
            let mut t = c.skill_timer();
            let step = t.process();
            c.set_skill_timer(t);
            if step == TimerStep::Event {
                assert_eq!(t.cycle, 0);
                break;
            }
        }
        assert_eq!(rounds, 3);
    }
}
