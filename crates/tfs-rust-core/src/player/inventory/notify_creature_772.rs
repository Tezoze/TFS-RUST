//! 7.72 `NotifyCreature` for body objects (`operate.cc` `NotifyCreature`) and the
//! `Change` of an object that sits in a body slot (`operate.cc` `Change`).
//!
//! `NotifyCreature(CreatureID, Obj, Inventory)` announces `CREATURE_LIGHT_CHANGED` for
//! every object with the `LIGHT` flag that enters, leaves or changes in a body slot,
//! whether or not the brightness changes, then runs `TCreature::NotifyChangeInventory`
//! (`cract.cc`): skills (`SendPlayerSkills`) when a skill boost changed, then the
//! player data (`SendPlayerData`).

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use tfs_rust_common::ItemTypeId;

impl GameWorld {
    /// Whether `item_type` has the 7.72 `LIGHT` flag (`objects.srv`).
    pub(crate) fn item_type_has_light_flag(&self, item_type: ItemTypeId) -> bool {
        self.items_db
            .items
            .get(&item_type)
            .is_some_and(|it| it.has_light_flag())
    }

    /// Whether an object of `item_type` in body slot `slot` gets its boosts: 7.72 checks
    /// `BODYPOSITION == Position` (`cract.cc` `NotifyChangeInventory`). Every object fits
    /// a hand, so a hand only counts for objects that have no other body position.
    pub(crate) fn item_boosts_in_slot(&self, item_type: ItemTypeId, slot: u8) -> bool {
        const HANDS: u32 = (1 << 4) | (1 << 5) | (1 << 11);
        let Some(it) = self.items_db.items.get(&item_type) else {
            return false;
        };
        if !(1..=10).contains(&slot) {
            return false;
        }
        if slot == 5 || slot == 6 {
            return it.slot_position & !HANDS == 0;
        }
        it.slot_position & (1 << (slot - 1)) != 0
    }

    /// The light part of `NotifyCreature` with `Inventory` true (`operate.cc`): the
    /// creature light is recomputed and, for a `LIGHT` object, announced to everyone
    /// who knows the creature even when it did not change.
    pub(crate) fn notify_body_light_772(&mut self, cid: CreatureId, item_type: ItemTypeId) {
        self.update_player_items_light(cid, true);
        if self.item_type_has_light_flag(item_type) {
            self.change_creature_light(cid);
        }
    }

    /// 7.72 `Change(Obj, NewType, Value)` on an object in a body slot (`operate.cc`):
    /// `AnnounceChangedObject` sends the slot, then `NotifyCreature` sends the light
    /// (`LIGHT` objects), the skills when the skill boosts changed, and the player data.
    pub(crate) fn notify_body_object_changed_772(
        &mut self,
        cid: CreatureId,
        slot: u8,
        item_id: ItemId,
        old_type: ItemTypeId,
    ) {
        let new_type = self.items.get(item_id).map_or(old_type, |i| i.item_type);
        self.send_player_inventory_slot(cid, slot, Some(item_id));
        self.recompute_player_inventory_weight(cid);
        self.notify_body_light_772(cid, new_type);
        let boosted = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.is_item_ability_enabled(slot),
            _ => false,
        };
        if boosted {
            self.swap_equip_item_abilities(cid, slot, old_type, new_type);
        }
        self.send_player_stats(cid);
    }
}
