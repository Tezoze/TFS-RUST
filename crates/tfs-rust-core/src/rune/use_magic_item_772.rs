//! 7.72 `UseMagicItem` details (`magic.cc:4067`) that the data pack's rune scripts
//! cannot see.

/// Damage variation of the single-target damage runes, whose `UseMagicItem` arm rolls
/// `ComputeDamage` (one `random(-Variation, Variation)`, `magic.cc:776`) before
/// `Combat` finds there is no creature and throws `NOCREATURE` (`magic.cc:872`).
/// Light and heavy magic missile, sudden death, soulfire and envenom.
pub(crate) fn rune_damage_variation(rune_id: ItemTypeId) -> Option<i32> {
    match rune_id {
        ItemTypeId(3174) => Some(5),
        ItemTypeId(3198) => Some(10),
        ItemTypeId(3155 | 3195 | 3179) => Some(20),
        _ => None,
    }
}

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::ConditionType;

use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::monster::illusion::{IllusionOutfit, is_illusion_condition};
use crate::refused::LogRefused;
use crate::return_value::ReturnValue;

const DESTROY_FIELD: ItemTypeId = ItemTypeId(3148);
const ANTIDOTE: ItemTypeId = ItemTypeId(3153);
const CHAMELEON: ItemTypeId = ItemTypeId(3178);
const EFFECT_POFF: u8 = 3;
const EFFECT_MAGIC_BLUE: u8 = 13;
/// `ObjectIllusion(Actor, 0, 0, Dest, 200)` (`magic.cc:4183`).
const CHAMELEON_DURATION: i32 = 200;

/// Whether `rune_id` has a native 7.72 arm here rather than a data pack script.
/// `damage_runes` is `MechanicsProfile::classic_damage_runes`: off, the damage runes
/// run their scripts.
pub(crate) fn is_native_rune(rune_id: ItemTypeId, damage_runes: bool) -> bool {
    matches!(
        rune_id,
        DESTROY_FIELD
            | ANTIDOTE
            | CHAMELEON
            | crate::rune::support_772::PARALYZE
            | crate::rune::support_772::CONVINCE
            | crate::rune::support_772::ANIMATE_DEAD
            | crate::rune::support_772::DESINTEGRATE
    ) || (damage_runes && crate::rune::combat_772::combat_rune(rune_id).is_some())
        || crate::rune::field_772::field_rune(rune_id).is_some()
}

impl GameWorld {
    /// The `UseMagicItem` arms of destroy field (30), antidote (31) and chameleon (14)
    /// (`magic.cc:4183`, `:4236`, `:4250`). `Err` is a result thrown inside the arm's
    /// `try`: the caller answers it and keeps the rune.
    pub(crate) fn cast_native_rune_772(
        &mut self,
        cid: CreatureId,
        rune_id: ItemTypeId,
        dest: Position,
        dest_item: Option<ItemId>,
        target: Option<CreatureId>,
    ) -> Result<(), ReturnValue> {
        match rune_id {
            DESTROY_FIELD => self.rune_delete_field(cid, dest),
            ANTIDOTE => {
                // `if(Target == NULL) throw NOCREATURE;` (`magic.cc:4252`).
                let target = target.ok_or(ReturnValue::CanOnlyUseThisRuneOnCreatures)?;
                self.rune_negate_poison(cid, target);
                Ok(())
            }
            CHAMELEON => self.rune_object_illusion(cid, dest, dest_item, target),
            crate::rune::support_772::PARALYZE => self.rune_paralyze(cid, target),
            crate::rune::support_772::CONVINCE => self.rune_convince(cid, target),
            crate::rune::support_772::ANIMATE_DEAD => self.rune_raise_dead(cid, dest),
            crate::rune::support_772::DESINTEGRATE => self.rune_cleanup_field(cid, dest),
            _ => {
                if let Some(rune) = crate::rune::combat_772::combat_rune(rune_id) {
                    return self.cast_combat_rune_772(cid, rune, dest, target);
                }
                match crate::rune::field_772::field_rune(rune_id) {
                    Some(rune) => self.cast_field_rune_772(cid, rune, dest),
                    None => Err(ReturnValue::NotPossible),
                }
            }
        }
    }

    /// `CheckMana(Actor, 0, 0, Delay)` (`magic.cc:731`): player data for the mana and
    /// the soul `Change(0)`, then the spell clock.
    pub(crate) fn rune_check_mana(&mut self, cid: CreatureId, delay_ms: u64) {
        self.spell_spend_mana(cid, 0, 0);
        self.player_apply_spell_exhaust_ms(cid, delay_ms);
    }

    /// `DeleteField` (`magic.cc:1316`): `NOROOM` unless a field could lie there, then
    /// every magic field on it goes and the field gets a POFF.
    fn rune_delete_field(&mut self, cid: CreatureId, dest: Position) -> Result<(), ReturnValue> {
        if dest.x == 0xFFFF || !self.monster_field_possible(dest) {
            return Err(ReturnValue::NotEnoughRoom);
        }
        self.rune_check_mana(cid, 1000);
        let fields: Vec<ItemId> = self
            .map
            .get_tile(dest)
            .map_or_default(|t| t.body().script_stack_item_ids().collect::<Vec<_>>())
            .into_iter()
            .filter(|id: &ItemId| {
                self.items
                    .get(*id)
                    .and_then(|i| self.items_db.items.get(&i.item_type))
                    .is_some_and(|t| t.is_magic_field())
            })
            .collect();
        for id in fields {
            self.remove_item_count(id, -1).log_refused();
        }
        self.broadcast_magic_effect(dest, EFFECT_POFF);
        Ok(())
    }

    /// `NegatePoison` (`magic.cc:2312`): `SetTimer(SKILL_POISON, 0, ...)` drops the
    /// poison timer (swap-and-pop, `crskill.cc:1206`) and the target gets the blue sparkles.
    fn rune_negate_poison(&mut self, cid: CreatureId, target: CreatureId) {
        self.rune_check_mana(cid, 1000);
        let removed = self.creatures.get_mut(target).is_some_and(|k| {
            let list = &mut k.base_mut().active_conditions;
            match list.iter().position(|c| c.ctype == ConditionType::Poison) {
                Some(i) => {
                    list.swap_remove(i);
                    true
                }
                None => false,
            }
        });
        if removed {
            self.on_condition_ended(target, ConditionType::Poison);
        }
        if let Some(pos) = self.creatures.get(target).map(|k| k.position()) {
            self.broadcast_magic_effect(pos, EFFECT_MAGIC_BLUE);
        }
    }

    /// `ObjectIllusion` (`magic.cc:2481`): a creature or an unmovable object (grounds
    /// included) is `NOTMOVABLE`; otherwise, unless an illusion is already running, the
    /// caster looks like the object for 200 rounds. `UseMagicItem` aims at a creature on
    /// the field whenever there is one (`magic.cc:4103-4118`).
    fn rune_object_illusion(
        &mut self,
        cid: CreatureId,
        dest: Position,
        dest_item: Option<ItemId>,
        target: Option<CreatureId>,
    ) -> Result<(), ReturnValue> {
        let on_creature = target.is_some()
            || (dest.x != 0xFFFF
                && self
                    .map
                    .get_tile(dest)
                    .is_some_and(|t| !t.body().creatures().is_empty()));
        let item_type = dest_item
            .and_then(|id| self.items.get(id))
            .map(|i| i.item_type);
        let movable = item_type
            .and_then(|t| self.items_db.items.get(&t))
            .is_some_and(|t| t.moveable());
        let Some(item_type) = item_type.filter(|_| movable && !on_creature) else {
            return Err(ReturnValue::NotMoveable);
        };
        self.rune_check_mana(cid, 1000);
        let has_illusion = self
            .creatures
            .get(cid)
            .is_some_and(|k| k.base().active_conditions.iter().any(is_illusion_condition));
        if !has_illusion {
            let outfit = IllusionOutfit {
                look_type: 0,
                look_head: 0,
                look_body: 0,
                look_legs: 0,
                look_feet: 0,
                look_type_ex: self.items_db.wire_id_for_server(item_type),
            };
            self.outfit_impact_handle_creature(cid, Some(outfit), CHAMELEON_DURATION);
        }
        if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
            self.broadcast_magic_effect(pos, EFFECT_MAGIC_BLUE);
        }
        Ok(())
    }
}
