//! 772 `TOutfitImpact` — monster `Outfit` spells and empty-outfit invisibility.
//!
//! C++ reference: `magic.cc:347-367` `TOutfitImpact::handleCreature`,
//! `crskill.cc:925-962` `TSkillIllusion::SetTimer` / `Event`.
//!
//! 7.72 keeps one illusion timer (`SKILL_ILLUSION`) per creature. The impact overwrites
//! `Outfit` with no checks and no `Damage` call, then runs `SetTimer(SKILL_ILLUSION, 1,
//! Duration, Duration)`: the timer counts `Duration` rounds, and the next round's `Event`
//! (`Cycle` 1 -> 0) restores `OrgOutfit`. Invisibility is the empty outfit `(0, 0)`.

use tfs_rust_common::Position;
use tfs_rust_common::enums::ConditionType;

use crate::condition::{ActiveCondition, ConditionData};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::npc::DialogueTrace;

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
                colors: Some([o.look_head, o.look_body, o.look_legs, o.look_feet]),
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
        // The new look also covers the empty outfit of a stealth ring, whose wearer is then
        // seen; an empty outfit leaves the ring alone.
        let list = &mut kind.base_mut().active_conditions;
        crate::condition::del_timers(list, |c| {
            is_illusion_condition(c) && (outfit.is_some() || c.timer_rounds_left.is_some())
        });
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
        self.notify_all_creatures_of_look(cid, pos);
    }

    /// `NotifyAllCreatures(OBJECT_CHANGED)`: monsters and NPCs around `cid` hear of its new
    /// look, all in map order.
    pub(crate) fn notify_all_creatures_of_look(&mut self, cid: CreatureId, pos: Position) {
        self.fill_move_spectators(pos, pos);
        let around = std::mem::take(&mut self.scratch.spectators);
        let mut npcs = Vec::new();
        let mut trace = DialogueTrace::default();
        for id in around.iter().copied() {
            if self.creatures.monster(id).is_some() {
                self.monster_on_creature_move(id, cid, pos, pos);
            } else if self.creatures.npc(id).is_some() {
                self.npc_creature_move_stimulus(id, cid, false, &mut trace);
                npcs.push(id);
            }
        }
        self.npc_fire_creature_events(&npcs, cid, pos, pos, false);
        // The loop needed `&mut self`, so the list was taken. Put the allocation back.
        Self::restore_larger_scratch(&mut self.scratch.spectators, around);
    }

    /// `Skills[SKILL_ILLUSION]->Get() > 0`: `cid` wears a stealth ring. No spell changes the
    /// look of the wearer, and an ended illusion does not give the old one back.
    pub(crate) fn wears_invisibility(&self, cid: CreatureId) -> bool {
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        (1..=10).any(|slot| {
            p.is_item_ability_enabled(slot)
                && self
                    .get_player_inventory_item(cid, slot)
                    .and_then(|iid| self.items.get(iid))
                    .and_then(|item| self.items_db.items.get(&item.item_type))
                    .is_some_and(|t| t.abilities.invisible)
        })
    }

    /// `TSkillIllusion::Event` while a ring is worn: `Outfit` stays as it is until the ring
    /// comes off.
    pub(crate) fn keep_illusion_of_ring_wearer(&mut self, cid: CreatureId) {
        let Some(kind) = self.creatures.get_mut(cid) else {
            return;
        };
        for c in &mut kind.base_mut().active_conditions {
            if is_illusion_condition(c) && c.timer_rounds_left == Some(0) {
                c.timer_rounds_left = None;
                c.skill_count = 0;
                c.skill_max_count = 0;
            }
        }
    }

    /// The changed look `cid` has now.
    fn illusion_look(&self, cid: CreatureId) -> Option<IllusionOutfit> {
        let base = self.creatures.get(cid)?.base();
        base.active_conditions.iter().find_map(|c| match c.data {
            ConditionData::Outfit {
                look_type,
                look_type_ex,
                colors,
            } => {
                let own = |v: i32| u8::try_from(v.clamp(0, 255)).unwrap_or(0);
                let o = &base.outfit;
                let [look_head, look_body, look_legs, look_feet] = colors.unwrap_or_else(|| {
                    [
                        own(o.look_head),
                        own(o.look_body),
                        own(o.look_legs),
                        own(o.look_feet),
                    ]
                });
                Some(IllusionOutfit {
                    look_type,
                    look_head,
                    look_body,
                    look_legs,
                    look_feet,
                    look_type_ex,
                })
            }
            _ => None,
        })
    }

    /// `NotifyChangeInventory` when a stealth ring goes on: a running changed look ends with
    /// one last announcement (`SetTimer(SKILL_ILLUSION, 0, …)`), a running invisibility
    /// stays.
    pub(crate) fn end_changed_look_for_ring(&mut self, cid: CreatureId) {
        let Some(look) = self.illusion_look(cid) else {
            return;
        };
        self.announce_illusion_outfit(cid, look);
        if let Some(k) = self.creatures.get_mut(cid) {
            crate::condition::del_timers(&mut k.base_mut().active_conditions, |c| {
                c.ctype == ConditionType::Outfit
            });
        }
    }

    /// `NotifyChangeInventory` when a stealth ring comes off: with no timer running the own
    /// outfit is back, and what the creature looks like now is announced either way.
    pub(crate) fn announce_look_without_ring(&mut self, cid: CreatureId) {
        if let Some(k) = self.creatures.get_mut(cid) {
            crate::condition::del_timers(&mut k.base_mut().active_conditions, |c| {
                is_illusion_condition(c) && c.timer_rounds_left.is_none()
            });
        }
        match self.illusion_look(cid) {
            Some(look) => self.announce_illusion_outfit(cid, look),
            None => {
                let visible = !self
                    .creatures
                    .get(cid)
                    .is_some_and(|k| k.base().is_invisible());
                self.announce_player_change_visible(cid, visible);
            }
        }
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
