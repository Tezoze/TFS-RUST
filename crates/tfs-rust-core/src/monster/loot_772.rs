//! 7.72 monster spawn inventory: `TMonster::TMonster` (crnonpl.cc:2046-2103).
//!
//! The monster first gets a bag in its container slot. Each `Inventory` entry of the
//! race is rolled in `.mon` order; a non-cumulative item is created `Amount` times.
//! Weapons, shields, bows, throwing weapons, wands and items that wear out or expire go
//! into the bag (`Create(Bag, ...)`); everything else is given to the monster the way
//! `CreateAtCreature` (operate.cc:2679-2736) gives it: the first empty body slot that
//! takes it, else the first body container. An item that would fall onto the map is
//! deleted, and so is the bag when it stays empty. Body slots follow
//! `CheckInventoryPlace` (operate.cc:734-791) and every create checks the race's
//! `CarryStrength` (`CheckWeight`, operate.cc:840-878).

use tfs_rust_common::ItemTypeId;
use tfs_rust_content::monsters::LootBlock;
use tfs_rust_content::otb::ItemType;

use crate::container::Container;
use crate::creature::CreatureKind;
use crate::creature::monster_inventory::DEFAULT_MONSTER_BAG_TYPE;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::inventory::{
    SLOTP_TWO_HAND, WEAPON_AMMO, WEAPON_NONE, WEAPON_SHIELD, item_fits_equipment_slot,
};
use crate::item::Item;
use crate::refused::LogRefused;

/// `INVENTORY_BAG`: the container slot.
const BAG_SLOT: u8 = 3;

/// Why a `Create` failed; only `TOOHEAVY` stops `CreateAtCreature`'s slot loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CreateError {
    TooHeavy,
    Refused,
}

/// Bag-bound types: `WEAPON`, `SHIELD`, `BOW`, `THROW`, `WAND`, `WEAROUT`, `EXPIRE` or
/// `EXPIRESTOP` (crnonpl.cc:2071-2078). In the item data these are the weapons other
/// than ammunition, shields, wands, and the types with charges or a duration (checked
/// against objects.srv: the same 7.72 `TAKE` types).
fn goes_into_bag(it: &ItemType) -> bool {
    (it.weapon_type != WEAPON_NONE && it.weapon_type != WEAPON_AMMO)
        || it.charges > 0
        || it.decay_time > 0
        || it.stop_time
}

/// `ObjectType::isWeapon` (objects.hh:58): `WEAPON`, `BOW`, `THROW` or `WAND`.
fn is_weapon(it: &ItemType) -> bool {
    it.weapon_type != WEAPON_NONE
        && it.weapon_type != WEAPON_SHIELD
        && it.weapon_type != WEAPON_AMMO
}

/// `ObjectType::isTwoHanded` (objects.hh:53): clothes with `BODYPOSITION` 0.
fn is_two_handed(it: &ItemType) -> bool {
    it.slot_position & SLOTP_TWO_HAND != 0
}

impl GameWorld {
    /// `draw` is `random(0, 999)`; `probability + 1` of its values drop the entry. `rateLoot`
    /// multiplies that number. A part of a value left over is drawn for on its own, so a rate
    /// of 1 draws what the original does.
    fn loot_entry_drops(&self, draw: i32, probability: i32, rate: f64) -> bool {
        let hits = f64::from((probability + 1).clamp(0, 1000)) * rate;
        let whole = hits.floor();
        let draw = f64::from(draw);
        draw < whole
            || (draw == whole
                && hits > whole
                && f64::from(self.parity_random(0, 999)) < (hits - whole) * 1000.0)
    }

    /// Roll the spawn inventory of a monster that has no master (crnonpl.cc:2050).
    pub fn roll_monster_spawn_loot(&mut self, monster_id: CreatureId, loot: &[LootBlock]) {
        match self.creatures.get(monster_id) {
            Some(CreatureKind::Monster(m)) if m.base.master.is_none() => {}
            _ => return,
        }
        if loot.is_empty() {
            return;
        }
        // An exception from creating the bag ends the whole roll (the outer `catch`).
        let Ok(bag) =
            self.monster_create_in_slot(monster_id, BAG_SLOT, DEFAULT_MONSTER_BAG_TYPE, 0)
        else {
            return;
        };
        let rate = self.config.rate_loot().unwrap_or(1.0);
        // The data pack lists each race's loot last-first relative to the 7.72 `.mon`
        // `Inventory`, which the ctor rolls in file order (crnonpl.cc:2054).
        for block in loot.iter().rev() {
            // `random(0, 999) > Probability` skips; the draw happens for every entry.
            let probability = (block.chance * 1000) / tfs_rust_content::monsters::MAX_LOOTCHANCE;
            let draw = self.parity_random(0, 999);
            if !self.loot_entry_drops(draw, probability, rate) {
                continue;
            }
            let amount = self.parity_random(1, block.countmax.max(1));
            let type_id = block.id as u16;
            let Some(it) = self.items_db.items.get(&ItemTypeId(type_id)) else {
                continue;
            };
            let (repeat, value) = if it.stackable() {
                (1, amount)
            } else {
                (amount, 0)
            };
            let into_bag = goes_into_bag(it);
            for _ in 0..repeat {
                let created = if into_bag {
                    // The original binary creates bag-bound loot with value 0, so a
                    // stackable bag item (throwing stars, spears) ignores the rolled amount
                    // (bin/game `TMonster::TMonster` `Create(Bag, Type, 0)`; fusion32 passes
                    // `Amount`).
                    self.monster_create_in_container(monster_id, bag, ItemTypeId(type_id), 0)
                        .map(Some)
                } else {
                    self.monster_create_at_creature(monster_id, ItemTypeId(type_id), value)
                };
                match created {
                    Ok(Some(iid)) => {
                        self.apply_loot_block_attributes(iid, block);
                        // `Create` enters it in the cron (`ChangeObject`, map.cc:1981): it
                        // also decays while the monster lives.
                        self.start_decay(iid);
                        let coins = if into_bag { 1 } else { value.max(1) };
                        crate::analytics::economy::note_loot_coins(
                            self,
                            ItemTypeId(type_id),
                            crate::analytics::clamp_u32(coins),
                        );
                    }
                    // The item fell onto the map and was deleted at once.
                    Ok(None) => {}
                    // `catch(RESULT)`: stop creating this entry.
                    Err(_) => break,
                }
            }
        }
        if self
            .container_registry
            .get(bag)
            .is_none_or(|c| c.items.is_empty())
        {
            if let Some(m) = self.creatures.monster_mut(monster_id) {
                m.inventory.equipment[usize::from(BAG_SLOT - 1)] = None;
            }
            self.delete_item_tree(bag);
        }
    }

    fn apply_loot_block_attributes(&mut self, iid: ItemId, block: &LootBlock) {
        let Some(item) = self.items.get_mut(iid) else {
            return;
        };
        if block.sub_type != 0 {
            item.set_duration(block.sub_type);
        }
        if block.action_id != 0 {
            item.set_action_id(block.action_id as u16);
        }
        if !block.text.is_empty() {
            item.set_text(block.text.clone());
        }
    }

    /// `CreateAtCreature` (operate.cc:2679-2736) for a monster. `Ok(None)` is an object
    /// that went to the map (`TMonster::TMonster` deletes it at once).
    fn monster_create_at_creature(
        &mut self,
        cid: CreatureId,
        type_id: ItemTypeId,
        value: i32,
    ) -> Result<Option<ItemId>, CreateError> {
        if self.monster_check_weight(cid, type_id, value).is_err() {
            self.monster_loot_falls_to_map(cid, type_id, value);
            return Ok(None);
        }
        let mut containers = self.item_has_movement_event(type_id);
        for _ in 0..2 {
            let mut too_heavy = false;
            for slot in 1u8..=10 {
                let body = self.monster_body_object(cid, slot);
                let made = if containers {
                    match body {
                        Some(b) if self.container_registry.get(b).is_some() => {
                            self.monster_create_in_container(cid, b, type_id, value)
                        }
                        _ => continue,
                    }
                } else {
                    if body.is_some() {
                        continue;
                    }
                    self.monster_create_in_slot(cid, slot, type_id, value)
                };
                match made {
                    Ok(iid) => return Ok(Some(iid)),
                    Err(CreateError::TooHeavy) => {
                        too_heavy = true;
                        break;
                    }
                    Err(CreateError::Refused) => {}
                }
            }
            if too_heavy {
                break;
            }
            containers = !containers;
        }
        self.monster_loot_falls_to_map(cid, type_id, value);
        Ok(None)
    }

    /// Loot that fits nowhere is created on the monster's tile (`Create(GetMapContainer(..))`,
    /// operate.cc:2702, :2744) and `TMonster::TMonster` deletes it at once
    /// (crnonpl.cc:2089-2093). A cumulative object merges into a matching top object first
    /// when the sum is at most 100 (`Create`, operate.cc "merge with top object"), so the
    /// deleted object is the whole merged pile: the coins already lying there vanish too.
    /// A new object that does not merge is created and deleted unseen.
    fn monster_loot_falls_to_map(&mut self, cid: CreatureId, type_id: ItemTypeId, value: i32) {
        let stackable = self
            .items_db
            .items
            .get(&type_id)
            .is_some_and(|t| t.stackable());
        if !stackable {
            return;
        }
        let Some(pos) = self.creatures.get(cid).map(|k| k.position()) else {
            return;
        };
        let Some(top) = self.get_top_object_for_move(pos, None) else {
            return;
        };
        let Some((top_type, top_count)) = self.items.get(top).map(|i| (i.item_type, i.count))
        else {
            return;
        };
        if top_type != type_id {
            return;
        }
        let count = i32::from(top_count) + value.max(1);
        if count > 100 {
            return;
        }
        // `Change(Top, AMOUNT, Count)`, then `Delete(Item, -1)`.
        self.transform_item(top, type_id, count).log_refused();
        self.remove_item_count(top, -1).log_refused();
    }

    fn monster_body_object(&self, cid: CreatureId, slot: u8) -> Option<ItemId> {
        match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => m.inventory.equipment[usize::from(slot - 1)],
            _ => None,
        }
    }

    /// `Create` into a body slot: `CheckInventoryPlace` then `CheckWeight`.
    fn monster_create_in_slot(
        &mut self,
        cid: CreatureId,
        slot: u8,
        type_id: ItemTypeId,
        value: i32,
    ) -> Result<ItemId, CreateError> {
        let it = self
            .items_db
            .items
            .get(&type_id)
            .ok_or(CreateError::Refused)?;
        if !self.monster_check_inventory_place(cid, slot, it) {
            return Err(CreateError::Refused);
        }
        self.monster_check_weight(cid, type_id, value)?;
        let iid = self.monster_new_item(type_id, value);
        if let Some(m) = self.creatures.monster_mut(cid) {
            m.inventory.equipment[usize::from(slot - 1)] = Some(iid);
        }
        // `NotifyCreature`: a shining object in a body slot changes the creature's light.
        if self.item_light_info(type_id).level > 0 {
            self.change_creature_light(cid);
        }
        Ok(iid)
    }

    /// `CheckInventoryPlace` (operate.cc:734-791) for an empty slot.
    fn monster_check_inventory_place(&self, cid: CreatureId, slot: u8, it: &ItemType) -> bool {
        let hand = slot == 5 || slot == 6;
        if !hand && slot != 10 && !item_fits_equipment_slot(slot, it) {
            return false;
        }
        let other_type = |s: u8| {
            self.monster_body_object(cid, s)
                .and_then(|o| self.items.get(o))
                .and_then(|o| self.items_db.items.get(&o.item_type))
        };
        if hand && is_two_handed(it) {
            return other_type(5).is_none() && other_type(6).is_none();
        }
        if self.monster_body_object(cid, slot).is_some() {
            return false;
        }
        if hand {
            for s in [5u8, 6] {
                if let Some(other) = other_type(s)
                    && (is_two_handed(other) || (is_weapon(other) && is_weapon(it)))
                {
                    return false;
                }
            }
        }
        true
    }

    /// `Create` into a container: `CheckContainerPlace` (operate.cc:621) then
    /// `CheckWeight`; the new object goes in front (`SetObject`).
    fn monster_create_in_container(
        &mut self,
        cid: CreatureId,
        container: ItemId,
        type_id: ItemTypeId,
        value: i32,
    ) -> Result<ItemId, CreateError> {
        let it = self
            .items_db
            .items
            .get(&type_id)
            .ok_or(CreateError::Refused)?;
        if !it.moveable() || !it.takeable() {
            return Err(CreateError::Refused);
        }
        let full = self
            .container_registry
            .get(container)
            .is_none_or(|c| c.items.len() >= c.capacity as usize);
        if full && !self.container_is_chest(container) {
            return Err(CreateError::Refused);
        }
        self.monster_check_weight(cid, type_id, value)?;
        let iid = self.monster_new_item(type_id, value);
        if let Some(c) = self.container_registry.get_mut(container) {
            c.items.insert(0, iid);
        }
        if let Some(item) = self.items.get_mut(iid) {
            item.parent = Some(crate::cylinder::Cylinder::Container {
                item_id: container,
                index: crate::cylinder::INDEX_WHEREEVER,
            });
        }
        self.refresh_container_chain(container);
        Ok(iid)
    }

    /// A new object of `type_id`; a container gets its registry entry.
    fn monster_new_item(&mut self, type_id: ItemTypeId, value: i32) -> ItemId {
        let item = match self.items_db.items.get(&type_id) {
            Some(it) => Item::from_item_type(it, value.clamp(0, i32::from(u16::MAX)) as u16),
            None => Item::new(type_id, 1),
        };
        let iid = self.items.insert(item);
        if self.items_db.is_container(type_id) {
            let cap = self.container_capacity(type_id);
            self.container_registry.register(Container::new(iid, cap));
        }
        iid
    }

    /// `CheckWeight(CreatureID, Type, Value, 0)` (operate.cc:840-878).
    fn monster_check_weight(
        &self,
        cid: CreatureId,
        type_id: ItemTypeId,
        value: i32,
    ) -> Result<(), CreateError> {
        let Some(it) = self.items_db.items.get(&type_id) else {
            return Err(CreateError::TooHeavy);
        };
        if !it.takeable() {
            return Err(CreateError::TooHeavy);
        }
        let Some(m) = self.creatures.monster(cid) else {
            return Err(CreateError::Refused);
        };
        let Some(carry) = m.carry_strength else {
            return Ok(());
        };
        let mut weight = i64::from(it.weight);
        if it.stackable() && value > 1 {
            weight *= i64::from(value);
        }
        if weight > 0 {
            let inventory: i64 = (1u8..=10)
                .filter_map(|s| m.inventory.equipment[usize::from(s - 1)])
                .map(|iid| self.monster_complete_weight(iid))
                .sum();
            if inventory + weight > i64::from(carry) * 100 {
                return Err(CreateError::TooHeavy);
            }
        }
        Ok(())
    }

    /// `GetCompleteWeight`: the object's weight (times its amount when cumulative) plus
    /// everything inside it.
    fn monster_complete_weight(&self, iid: ItemId) -> i64 {
        let Some(item) = self.items.get(iid) else {
            return 0;
        };
        let Some(it) = self.items_db.items.get(&item.item_type) else {
            return 0;
        };
        let mut weight = i64::from(it.weight);
        if it.stackable() {
            weight *= i64::from(item.count.max(1));
        }
        if let Some(c) = self.container_registry.get(iid) {
            weight += c
                .items
                .iter()
                .map(|&child| self.monster_complete_weight(child))
                .sum::<i64>();
        }
        weight
    }
}

#[cfg(test)]
#[path = "loot_772_tests.rs"]
mod tests;
