//! TFS `Player` inventory cylinder queries — `player.cpp` ~2397–2841.
// C++ reference: `Player::queryAdd`, `queryMaxCount`, `queryRemove`, `queryDestination`, `hasCapacity`.

use crate::container::ContainerIterator;
use crate::cylinder::{Cylinder, CylinderFlags, INDEX_WHEREEVER};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::inventory::{
    InventorySlot, SLOTP_AMMO, SLOTP_ARMOR, SLOTP_BACKPACK, SLOTP_FEET, SLOTP_HEAD, SLOTP_LEFT,
    SLOTP_LEGS, SLOTP_NECKLACE, SLOTP_RIGHT, SLOTP_RING, SLOTP_TWO_HAND, WEAPON_NONE,
    WEAPON_SHIELD,
};
use crate::return_value::ReturnValue;
use tfs_rust_common::ItemTypeId;
use tfs_rust_content::otb::ItemType;

/// C++ `WEAPON_AMMO` — `src/const.h`
const WEAPON_AMMO: u8 = 7;

/// `CONST_SLOT_FIRST`..=`CONST_SLOT_LAST` — `creature.h` (excludes store inbox 11).
const PLAYER_INVENTORY_SLOT_FIRST: u8 = 1;
const PLAYER_INVENTORY_SLOT_LAST: u8 = 10;

/// Result of `Player::queryDestination` — `player.cpp` ~2718–2841.
pub(crate) enum PlayerDestResolution {
    StayHere {
        slot: u8,
        dest_stack_item: Option<ItemId>,
    },
    Redirect(Cylinder),
}

/// Occupied equipment slot metadata for hand-conflict checks.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OccupiedSlot {
    item_id: ItemId,
    slot_position: u32,
    weapon_type: u8,
}

/// Default `ReturnValue` before the per-slot `switch` — `player.cpp` ~2422–2438.
fn player_query_add_default_ret(classic_equipment_slots: bool, slot_position: u32) -> ReturnValue {
    if (slot_position & SLOTP_HEAD != 0)
        || (slot_position & SLOTP_NECKLACE != 0)
        || (slot_position & SLOTP_BACKPACK != 0)
        || (slot_position & SLOTP_ARMOR != 0)
        || (slot_position & SLOTP_LEGS != 0)
        || (slot_position & SLOTP_FEET != 0)
        || (slot_position & SLOTP_RING != 0)
    {
        ReturnValue::CannotBeDressed
    } else if slot_position & SLOTP_TWO_HAND != 0 {
        ReturnValue::PutThisObjectInBothHands
    } else if (slot_position & SLOTP_RIGHT != 0) || (slot_position & SLOTP_LEFT != 0) {
        if classic_equipment_slots {
            ReturnValue::PutThisObjectInYourHand
        } else {
            ReturnValue::CannotBeDressed
        }
    } else {
        ReturnValue::NotPossible
    }
}

/// Weapon / two-hand conflict when equipping into a hand while the opposite hand is occupied.
fn hand_slot_conflict_ret(
    moving_item_id: ItemId,
    _moving_count: u16,
    weapon_type: u8,
    opposite: OccupiedSlot,
    split: bool,
) -> Result<(), ReturnValue> {
    if opposite.slot_position & SLOTP_TWO_HAND != 0 {
        return Err(ReturnValue::DropTwoHandedItem);
    }
    // 772 `CheckInventoryDestination` skips the ONEWEAPONONLY test only when not splitting
    // and the opposite slot holds the same object (`!Split && Other == Obj`).
    if !split && opposite.item_id == moving_item_id {
        return Ok(());
    }
    // L7 — 772 `isWeapon()` (`objects.hh:58-63`) is `WEAPON | BOW | THROW | WAND` — shields
    // are NOT weapons, so `CheckInventoryDestination`'s `ONEWEAPONONLY` test never fires for
    // two shields. 772 permits one shield per hand. No defensive benefit either way
    // (`GetDefendValue` reads only the last hand slot).
    if opposite.weapon_type == WEAPON_NONE
        || weapon_type == WEAPON_NONE
        || opposite.weapon_type == WEAPON_SHIELD
        || opposite.weapon_type == WEAPON_AMMO
        || weapon_type == WEAPON_SHIELD
        || weapon_type == WEAPON_AMMO
    {
        Ok(())
    } else {
        Err(ReturnValue::CanOnlyUseOneWeapon)
    }
}

/// Pure slot rules from `Player::queryAdd` `switch (index)` — `player.cpp` ~2440–2593.
pub(crate) fn evaluate_player_inventory_slot_query_with_split(
    index: u8,
    classic_equipment_slots: bool,
    item_type: &ItemType,
    moving_item_id: ItemId,
    moving_count: u16,
    left: Option<OccupiedSlot>,
    right: Option<OccupiedSlot>,
    split: bool,
) -> Result<(), ReturnValue> {
    let slot_position = item_type.slot_position;
    let weapon_type = item_type.weapon_type;
    let mut ret = Err(player_query_add_default_ret(
        classic_equipment_slots,
        slot_position,
    ));

    match index {
        x if x == InventorySlot::Head as u8 => {
            if slot_position & SLOTP_HEAD != 0 {
                ret = Ok(());
            }
        }
        x if x == InventorySlot::Necklace as u8 => {
            if slot_position & SLOTP_NECKLACE != 0 {
                ret = Ok(());
            }
        }
        x if x == InventorySlot::Backpack as u8 => {
            if slot_position & SLOTP_BACKPACK != 0 {
                ret = Ok(());
            }
        }
        x if x == InventorySlot::Armor as u8 => {
            if slot_position & SLOTP_ARMOR != 0 {
                ret = Ok(());
            }
        }
        x if x == InventorySlot::Right as u8 => {
            if slot_position & SLOTP_RIGHT != 0 {
                if !classic_equipment_slots {
                    if weapon_type != WEAPON_SHIELD {
                        ret = Err(ReturnValue::CannotBeDressed);
                    } else if let Some(left_item) = left {
                        if (left_item.slot_position | slot_position) & SLOTP_TWO_HAND != 0 {
                            ret = Err(ReturnValue::BothHandsNeedToBeFree);
                        } else {
                            ret = Ok(());
                        }
                    } else {
                        ret = Ok(());
                    }
                } else if slot_position & SLOTP_TWO_HAND != 0 {
                    if let Some(left_item) = left {
                        if left_item.item_id != moving_item_id {
                            ret = Err(ReturnValue::BothHandsNeedToBeFree);
                        } else {
                            ret = Ok(());
                        }
                    } else {
                        ret = Ok(());
                    }
                } else if let Some(left_item) = left {
                    ret = hand_slot_conflict_ret(
                        moving_item_id,
                        moving_count,
                        weapon_type,
                        left_item,
                        split,
                    );
                } else {
                    ret = Ok(());
                }
            }
        }
        x if x == InventorySlot::Left as u8 => {
            if slot_position & SLOTP_LEFT != 0 {
                if !classic_equipment_slots {
                    if matches!(weapon_type, WEAPON_NONE | WEAPON_SHIELD | WEAPON_AMMO) {
                        ret = Err(ReturnValue::CannotBeDressed);
                    } else if right.is_some() && slot_position & SLOTP_TWO_HAND != 0 {
                        ret = Err(ReturnValue::BothHandsNeedToBeFree);
                    } else {
                        ret = Ok(());
                    }
                } else if slot_position & SLOTP_TWO_HAND != 0 {
                    if let Some(right_item) = right {
                        if right_item.item_id != moving_item_id {
                            ret = Err(ReturnValue::BothHandsNeedToBeFree);
                        } else {
                            ret = Ok(());
                        }
                    } else {
                        ret = Ok(());
                    }
                } else if let Some(right_item) = right {
                    ret = hand_slot_conflict_ret(
                        moving_item_id,
                        moving_count,
                        weapon_type,
                        right_item,
                        split,
                    );
                } else {
                    ret = Ok(());
                }
            }
        }
        x if x == InventorySlot::Legs as u8 => {
            if slot_position & SLOTP_LEGS != 0 {
                ret = Ok(());
            }
        }
        x if x == InventorySlot::Feet as u8 => {
            if slot_position & SLOTP_FEET != 0 {
                ret = Ok(());
            }
        }
        x if x == InventorySlot::Ring as u8 => {
            if slot_position & SLOTP_RING != 0 {
                ret = Ok(());
            }
        }
        x if x == InventorySlot::Ammo as u8 => {
            if (slot_position & SLOTP_AMMO != 0) || classic_equipment_slots {
                ret = Ok(());
            }
        }
        x if x == InventorySlot::Wherever as u8 => {
            ret = Err(ReturnValue::NotEnoughRoom);
        }
        _ => {
            ret = Err(ReturnValue::NotPossible);
        }
    }

    ret
}

/// 7-arg wrapper used by tests; `player_query_add` uses `_with_split` directly.
#[cfg(test)]
pub(crate) fn evaluate_player_inventory_slot_query(
    index: u8,
    classic_equipment_slots: bool,
    item_type: &ItemType,
    moving_item_id: ItemId,
    moving_count: u16,
    left: Option<OccupiedSlot>,
    right: Option<OccupiedSlot>,
) -> Result<(), ReturnValue> {
    evaluate_player_inventory_slot_query_with_split(
        index,
        classic_equipment_slots,
        item_type,
        moving_item_id,
        moving_count,
        left,
        right,
        false,
    )
}

impl GameWorld {
    /// TFS `Player::queryAdd` — `player.cpp` ~2397–2617.
    pub(crate) fn player_query_add(
        &mut self,
        cid: CreatureId,
        index: u8,
        item_id: ItemId,
        count: u32,
        flags: CylinderFlags,
    ) -> Result<(), ReturnValue> {
        let (item_type, item_count, is_store_item) = {
            let Some(item) = self.items.get(item_id) else {
                return Err(ReturnValue::NotPossible);
            };
            (item.item_type, item.count, item.is_store_item())
        };

        if flags.contains(CylinderFlags::CHILD_IS_OWNER) {
            if flags.contains(CylinderFlags::NO_LIMIT)
                || self.player_has_capacity(cid, item_id, count, flags)
            {
                return Ok(());
            }
            return Err(ReturnValue::NotEnoughCapacity);
        }

        let Some(it) = self.items_db.items.get(&item_type) else {
            return Err(ReturnValue::NotPossible);
        };
        if !it.pickupable() {
            return Err(ReturnValue::CannotPickup);
        }
        if is_store_item {
            return Err(ReturnValue::ItemCannotBeMovedThere);
        }

        let classic = self.mechanics.profile.classic_equipment_slots;
        let left = self.occupied_slot(cid, InventorySlot::Left as u8);
        let right = self.occupied_slot(cid, InventorySlot::Right as u8);
        let split = count < u32::from(item_count);

        let ret = evaluate_player_inventory_slot_query_with_split(
            index, classic, it, item_id, item_count, left, right, split,
        );

        if ret.is_err() && ret != Err(ReturnValue::NotEnoughRoom) {
            return ret;
        }

        // 8.0: no second shield (`one_shield_only`).
        if self.mechanics.profile.one_shield_only && it.weapon_type == WEAPON_SHIELD {
            let opposite = if index == InventorySlot::Left as u8 {
                right
            } else if index == InventorySlot::Right as u8 {
                left
            } else {
                None
            };
            if let Some(o) = opposite
                && o.weapon_type == WEAPON_SHIELD
                && (split || o.item_id != item_id)
            {
                return Err(ReturnValue::CanOnlyUseOneShield);
            }
        }

        // 8.2: level- and vocation-limited equipment (`equipment_requirements`). Weapons
        // keep their 8.0 rule (they are wielded, at a penalty below the level).
        if self.mechanics.profile.equipment_requirements
            && matches!(it.weapon_type, WEAPON_NONE | WEAPON_SHIELD)
            && self.item_boosts_in_slot(item_type, index)
        {
            self.player_meets_equipment_requirements(cid, it)?;
        }

        // 7.72 `Move` runs `CheckInventoryDestination` before `CheckWeight`
        // (`operate.c:914-918`): an occupied slot throws `NOROOM` first, so the worn
        // object is swapped out before the weight of the new one is checked.
        if index != InventorySlot::Wherever as u8
            && let Some(dest_id) = self.get_player_inventory_item(cid, index)
        {
            let dest_stackable = self
                .items_db
                .items
                .get(
                    &self
                        .items
                        .get(dest_id)
                        .map_or(ItemTypeId(0), |i| i.item_type),
                )
                .is_some_and(|t| t.stackable());
            let dest_type = self
                .items
                .get(dest_id)
                .map_or(ItemTypeId(0), |i| i.item_type);
            if !dest_stackable || dest_type != item_type {
                return Err(ReturnValue::NeedExchange);
            }
        }

        if !self.player_has_capacity(cid, item_id, count, flags) {
            return Err(ReturnValue::NotEnoughCapacity);
        }

        if index != InventorySlot::Wherever as u8 {
            let probe = crate::lua::scope::fire_on_player_equip_check(self, cid, item_id, index);
            probe?;
        }

        ret
    }

    /// TFS 8.60 `MoveEvent::EquipItem` wield checks: vocation, then level.
    pub(crate) fn player_meets_equipment_requirements(
        &self,
        cid: CreatureId,
        it: &ItemType,
    ) -> Result<(), ReturnValue> {
        // Gamemasters ignore the checks (TFS `PlayerFlag_IgnoreWeaponCheck`).
        if self.player_is_access_player(cid) {
            return Ok(());
        }
        let Some(p) = self.creatures.player(cid) else {
            return Ok(());
        };
        if !it.voc_equip_names.is_empty() {
            let voc = self.player_active_vocation_id(cid).unwrap_or(p.vocation_id);
            let name = self
                .vocations
                .get(voc)
                .map_or_else(String::new, |v| v.name.to_ascii_lowercase());
            if !it
                .voc_equip_names
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&name))
            {
                return Err(ReturnValue::YouDontHaveRequiredProfession);
            }
        }
        if it.min_req_level > 0 && (p.level as u32) < it.min_req_level {
            return Err(ReturnValue::NotEnoughLevel);
        }
        Ok(())
    }

    /// TFS `Player::hasCapacity` — `player.cpp` ~2380–2395.
    pub(crate) fn player_has_capacity(
        &self,
        cid: CreatureId,
        item_id: ItemId,
        count: u32,
        flags: CylinderFlags,
    ) -> bool {
        if flags.contains(CylinderFlags::NO_LIMIT) {
            return true;
        }
        if self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_CANNOT_PICKUP_ITEM) {
            return false;
        }
        if self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_HAS_INFINITE_CAPACITY) {
            return true;
        }
        // 772 `CheckWeight` skips weight when `GetObjectCreatureID(Obj) == CreatureID` (T27).
        if self.item_owner(item_id) == Some(cid) {
            return true;
        }
        let Some(item) = self.items.get(item_id) else {
            return false;
        };
        let weight = self.player_query_weight_for_capacity(item_id, item, count);
        let Some(free) = self.player_free_capacity_u32(cid) else {
            return false;
        };
        weight <= free
    }

    fn player_query_weight_for_capacity(
        &self,
        item_id: ItemId,
        item: &crate::item::Item,
        count: u32,
    ) -> u32 {
        if self.items_db.is_container(item.item_type) {
            return self.item_recursive_weight_oz(item_id);
        }
        let it = self.items_db.items.get(&item.item_type);
        let tw = it.map_or(0, |t| t.weight);
        let stackable = it.is_some_and(|t| t.stackable());
        if stackable {
            let tw = self
                .items_db
                .items
                .get(&item.item_type)
                .map_or(0, |it| it.weight);
            let unit = item
                .attributes
                .as_deref()
                .map_or(tw, |a| a.base_weight_oz(tw));
            unit.saturating_mul(count.max(1))
        } else {
            item.total_weight_oz(tw, false)
        }
    }

    fn occupied_slot(&self, cid: CreatureId, slot: u8) -> Option<OccupiedSlot> {
        let dest_id = self.get_player_inventory_item(cid, slot)?;
        let dest_item = self.items.get(dest_id)?;
        let dest_type = self.items_db.items.get(&dest_item.item_type)?;
        Some(OccupiedSlot {
            item_id: dest_id,
            slot_position: dest_type.slot_position,
            weapon_type: dest_type.weapon_type,
        })
    }

    /// 772 `CheckInventoryPlace` (`operate.cc:734-790`): may `item_id` go into the empty body
    /// slot `slot`? `old_obj` is leaving the body, so it does not block a hand.
    pub(crate) fn check_inventory_place(
        &self,
        cid: CreatureId,
        slot: u8,
        item_id: ItemId,
        old_obj: ItemId,
    ) -> Result<(), ReturnValue> {
        let item = self.items.get(item_id).ok_or(ReturnValue::NotPossible)?;
        let it = self
            .items_db
            .items
            .get(&item.item_type)
            .ok_or(ReturnValue::NotPossible)?;
        let hand = |s: InventorySlot| {
            self.occupied_slot(cid, s as u8)
                .filter(|o| o.item_id != old_obj)
        };
        evaluate_player_inventory_slot_query_with_split(
            slot,
            self.mechanics.profile.classic_equipment_slots,
            it,
            item_id,
            item.count,
            hand(InventorySlot::Left),
            hand(InventorySlot::Right),
            false,
        )
    }

    /// C++ `Player::getThingIndex` — `player.cpp` ~2954–2961 (equipment slots 1–10 only).
    pub(crate) fn inventory_thing_index(
        &self,
        player_id: CreatureId,
        item_id: ItemId,
    ) -> Option<u8> {
        (PLAYER_INVENTORY_SLOT_FIRST..=PLAYER_INVENTORY_SLOT_LAST)
            .find(|&slot| self.get_player_inventory_item(player_id, slot) == Some(item_id))
    }

    /// Trade item excluded from auto-destination — `player.cpp` ~2737. Stub until trade is ported.
    fn player_trade_item(&self, player_id: CreatureId) -> Option<ItemId> {
        self.player_trade_item_id(player_id)
    }

    fn player_skip_destination_item(
        &self,
        candidate: ItemId,
        moving_item_id: ItemId,
        trade_item: Option<ItemId>,
    ) -> bool {
        candidate == moving_item_id || trade_item == Some(candidate)
    }

    /// Map inventory `Cylinder::Inventory` slot to `queryMaxCount` index (`0` → `INDEX_WHEREEVER`).
    pub(crate) fn player_max_count_index(slot: u8) -> i32 {
        if slot == InventorySlot::Wherever as u8 {
            INDEX_WHEREEVER
        } else {
            i32::from(slot)
        }
    }

    /// TFS `Player::queryRemove` — `player.cpp` ~2695–2716.
    pub(crate) fn player_query_remove(
        &self,
        player_id: CreatureId,
        item_id: ItemId,
        count: u32,
        flags: CylinderFlags,
    ) -> Result<(), ReturnValue> {
        if self.inventory_thing_index(player_id, item_id).is_none() {
            return Err(ReturnValue::NotPossible);
        }
        let Some(item) = self.items.get(item_id) else {
            return Err(ReturnValue::NotPossible);
        };
        let stackable = self
            .items_db
            .items
            .get(&item.item_type)
            .is_some_and(|t| t.stackable());
        if stackable && (count == 0 || count > u32::from(item.count)) {
            return Err(ReturnValue::NotPossible);
        }
        let moveable = self
            .items_db
            .items
            .get(&item.item_type)
            .is_some_and(|t| t.moveable());
        if !moveable && !flags.contains(CylinderFlags::IGNORE_NOT_MOVEABLE) {
            return Err(ReturnValue::NotMoveable);
        }
        Ok(())
    }

    /// TFS `Player::queryMaxCount` — `player.cpp` ~2619–2693.
    pub(crate) fn player_query_max_count(
        &mut self,
        player_id: CreatureId,
        index: i32,
        item_id: ItemId,
        count: u32,
        flags: CylinderFlags,
    ) -> Result<u32, ReturnValue> {
        let Some(item) = self.items.get(item_id) else {
            return Err(ReturnValue::NotPossible);
        };
        let item_count = u32::from(item.count);
        let stackable = self
            .items_db
            .items
            .get(&item.item_type)
            .is_some_and(|t| t.stackable());

        let max_query_count = if index == INDEX_WHEREEVER {
            let mut n = 0u32;
            for slot_index in PLAYER_INVENTORY_SLOT_FIRST..=PLAYER_INVENTORY_SLOT_LAST {
                if let Some(inventory_item) = self.get_player_inventory_item(player_id, slot_index)
                {
                    let inv_type = self
                        .items
                        .get(inventory_item)
                        .map_or(ItemTypeId(0), |i| i.item_type);
                    if self.items_db.is_container(inv_type) {
                        if let Ok(q) = self.container_query_max_count(
                            inventory_item,
                            INDEX_WHEREEVER,
                            item_id,
                            item_count,
                            flags,
                        ) {
                            n = n.saturating_add(q);
                        }
                        let nested_containers: Vec<ItemId> =
                            ContainerIterator::new(&self.container_registry, inventory_item)
                                .collect();
                        for nested in nested_containers {
                            let nested_type = self
                                .items
                                .get(nested)
                                .map_or(ItemTypeId(0), |i| i.item_type);
                            if self.items_db.is_container(nested_type)
                                && let Ok(q) = self.container_query_max_count(
                                    nested,
                                    INDEX_WHEREEVER,
                                    item_id,
                                    item_count,
                                    flags,
                                )
                            {
                                n = n.saturating_add(q);
                            }
                        }
                    } else if stackable
                        && self.items_stack_mergeable(item_id, inventory_item)
                        && self
                            .items
                            .get(inventory_item)
                            .is_some_and(|i| i.count < 100)
                    {
                        let remainder = 100u32.saturating_sub(u32::from(
                            self.items.get(inventory_item).map_or(0, |i| i.count),
                        ));
                        if self
                            .player_query_add(player_id, slot_index, item_id, remainder, flags)
                            .is_ok()
                        {
                            n = n.saturating_add(remainder);
                        }
                    }
                } else if self
                    .player_query_add(player_id, slot_index, item_id, item_count, flags)
                    .is_ok()
                {
                    if stackable {
                        n = n.saturating_add(100);
                    } else {
                        n = n.saturating_add(1);
                    }
                }
            }
            n
        } else {
            let slot = index as u8;
            let mut max = 0u32;
            if let Some(dest_id) = self.get_player_inventory_item(player_id, slot) {
                if stackable
                    && self.items_stack_mergeable(item_id, dest_id)
                    && self.items.get(dest_id).is_some_and(|d| d.count < 100)
                {
                    max = 100u32
                        .saturating_sub(u32::from(self.items.get(dest_id).map_or(0, |d| d.count)));
                }
            } else if self
                .player_query_add(player_id, slot, item_id, count, flags)
                .is_ok()
            {
                if stackable {
                    return Ok(100);
                }
                return Ok(1);
            }
            max
        };

        if max_query_count < count {
            Err(ReturnValue::NotEnoughRoom)
        } else {
            Ok(max_query_count)
        }
    }

    /// TFS `Player::queryDestination` — `player.cpp` ~2718–2841.
    pub(crate) fn player_query_destination(
        &mut self,
        player_id: CreatureId,
        slot: u8,
        item_id: ItemId,
        flags: CylinderFlags,
    ) -> Result<PlayerDestResolution, ReturnValue> {
        if slot == InventorySlot::Wherever as u8 || slot == INDEX_WHEREEVER as u8 {
            return self.player_query_destination_wherever(player_id, item_id, flags);
        }

        if let Some(dest_id) = self.get_player_inventory_item(player_id, slot) {
            if dest_id == item_id {
                return Ok(PlayerDestResolution::StayHere {
                    slot,
                    dest_stack_item: None,
                });
            }
            let dest_type = self
                .items
                .get(dest_id)
                .map_or(ItemTypeId(0), |i| i.item_type);
            if self.items_db.is_container(dest_type) {
                return Ok(PlayerDestResolution::Redirect(Cylinder::Container {
                    item_id: dest_id,
                    index: INDEX_WHEREEVER,
                }));
            }
            return Ok(PlayerDestResolution::StayHere {
                slot,
                dest_stack_item: Some(dest_id),
            });
        }

        Ok(PlayerDestResolution::StayHere {
            slot,
            dest_stack_item: None,
        })
    }

    fn player_query_destination_wherever(
        &mut self,
        player_id: CreatureId,
        item_id: ItemId,
        flags: CylinderFlags,
    ) -> Result<PlayerDestResolution, ReturnValue> {
        let Some(item) = self.items.get(item_id) else {
            return Ok(PlayerDestResolution::StayHere {
                slot: InventorySlot::Wherever as u8,
                dest_stack_item: None,
            });
        };

        let trade_item = self.player_trade_item(player_id);
        let auto_stack = !flags.contains(CylinderFlags::IGNORE_AUTO_STACK);
        let stackable = self
            .items_db
            .items
            .get(&item.item_type)
            .is_some_and(|t| t.stackable());
        let item_count = u32::from(item.count);

        let mut containers: Vec<ItemId> = Vec::new();

        for slot_index in PLAYER_INVENTORY_SLOT_FIRST..=PLAYER_INVENTORY_SLOT_LAST {
            let Some(inventory_item) = self.get_player_inventory_item(player_id, slot_index) else {
                if self
                    .player_query_add(player_id, slot_index, item_id, item_count, flags)
                    .is_ok()
                {
                    return Ok(PlayerDestResolution::StayHere {
                        slot: slot_index,
                        dest_stack_item: None,
                    });
                }
                continue;
            };

            if self.player_skip_destination_item(inventory_item, item_id, trade_item) {
                continue;
            }

            let inv_type = self
                .items
                .get(inventory_item)
                .map_or(ItemTypeId(0), |i| i.item_type);
            if self.items_db.is_container(inv_type) {
                if auto_stack && stackable {
                    if self
                        .player_query_add(
                            player_id,
                            slot_index,
                            item_id,
                            item_count,
                            CylinderFlags::NONE,
                        )
                        .is_ok()
                        && self.items_stack_mergeable(item_id, inventory_item)
                        && self
                            .items
                            .get(inventory_item)
                            .is_some_and(|i| i.count < 100)
                    {
                        return Ok(PlayerDestResolution::StayHere {
                            slot: slot_index,
                            dest_stack_item: Some(inventory_item),
                        });
                    }
                    containers.push(inventory_item);
                } else {
                    containers.push(inventory_item);
                }
            } else if auto_stack
                && stackable
                && self
                    .player_query_add(
                        player_id,
                        slot_index,
                        item_id,
                        item_count,
                        CylinderFlags::NONE,
                    )
                    .is_ok()
                && self.items_stack_mergeable(item_id, inventory_item)
                && self
                    .items
                    .get(inventory_item)
                    .is_some_and(|i| i.count < 100)
            {
                return Ok(PlayerDestResolution::StayHere {
                    slot: slot_index,
                    dest_stack_item: Some(inventory_item),
                });
            }
        }

        let mut i = 0usize;
        while i < containers.len() {
            let tmp_container = containers[i];
            i += 1;

            let Some(cont) = self.container_registry.get(tmp_container) else {
                continue;
            };
            let cont_capacity = cont.capacity;
            let cont_size = cont.size();
            let cont_items: Vec<ItemId> = cont.items.clone();

            if !auto_stack || !stackable {
                let free = cont_capacity.saturating_sub(cont_size as u32);
                let mut n = free;
                while n > 0 {
                    let try_index = cont_capacity.saturating_sub(n) as i32;
                    if self
                        .container_query_add(
                            tmp_container,
                            try_index,
                            item_id,
                            item_count,
                            flags,
                            None,
                        )
                        .is_ok()
                    {
                        return Ok(PlayerDestResolution::Redirect(Cylinder::Container {
                            item_id: tmp_container,
                            index: try_index,
                        }));
                    }
                    n -= 1;
                }
                for &list_item in &cont_items {
                    let child_type = self
                        .items
                        .get(list_item)
                        .map_or(ItemTypeId(0), |it| it.item_type);
                    if self.items_db.is_container(child_type) {
                        containers.push(list_item);
                    }
                }
                continue;
            }

            let mut n: i32 = 0;
            for &tmp_item in &cont_items {
                if self.player_skip_destination_item(tmp_item, item_id, trade_item) {
                    n += 1;
                    continue;
                }
                if self.items_stack_mergeable(item_id, tmp_item)
                    && self.items.get(tmp_item).is_some_and(|t| t.count < 100)
                {
                    return Ok(PlayerDestResolution::Redirect(Cylinder::Container {
                        item_id: tmp_container,
                        index: n,
                    }));
                }
                let child_type = self
                    .items
                    .get(tmp_item)
                    .map_or(ItemTypeId(0), |it| it.item_type);
                if self.items_db.is_container(child_type) {
                    containers.push(tmp_item);
                }
                n += 1;
            }

            if (n as u32) < cont_capacity
                && self
                    .container_query_add(tmp_container, n, item_id, item_count, flags, None)
                    .is_ok()
            {
                return Ok(PlayerDestResolution::Redirect(Cylinder::Container {
                    item_id: tmp_container,
                    index: n,
                }));
            }
        }

        Ok(PlayerDestResolution::StayHere {
            slot: InventorySlot::Wherever as u8,
            dest_stack_item: None,
        })
    }

    /// C++ `internalMoveItem` NeedExchange block — `game.cpp` ~1118–1159 (inventory destination).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn try_resolve_inventory_need_exchange(
        &mut self,
        acting_player: Option<CreatureId>,
        from_cylinder: &Cylinder,
        to_pid: CreatureId,
        to_slot: u8,
        moving_item_id: ItemId,
        to_merge_item: Option<ItemId>,
        flags: CylinderFlags,
    ) -> Result<(), ReturnValue> {
        let exchange_id = to_merge_item
            .or_else(|| self.get_player_inventory_item(to_pid, to_slot))
            .filter(|&id| id != moving_item_id);
        let Some(exchange_id) = exchange_id else {
            return Err(ReturnValue::NeedExchange);
        };
        let exchange_count = self
            .items
            .get(exchange_id)
            .map_or(1, |i| u32::from(i.count));

        let can_add_to_source = match from_cylinder {
            Cylinder::Inventory { player_id, slot } => self.player_query_add(
                *player_id,
                *slot,
                exchange_id,
                exchange_count,
                CylinderFlags::NONE,
            ),
            Cylinder::Container {
                item_id: from_cid, ..
            } => {
                let idx = self
                    .get_thing_index_in_container(*from_cid, moving_item_id)
                    .unwrap_or(INDEX_WHEREEVER);
                self.container_query_add(
                    *from_cid,
                    idx,
                    exchange_id,
                    exchange_count,
                    CylinderFlags::NONE,
                    acting_player,
                )
            }
            Cylinder::Tile { pos } => {
                self.query_add_item_to_tile(*pos, exchange_id, CylinderFlags::NONE)
            }
        };
        can_add_to_source?;

        let max_exchange = match from_cylinder {
            Cylinder::Inventory { player_id, slot } => self.player_query_max_count(
                *player_id,
                Self::player_max_count_index(*slot),
                exchange_id,
                exchange_count,
                CylinderFlags::NONE,
            ),
            Cylinder::Container {
                item_id: from_cid,
                index,
            } => self.container_query_max_count(
                *from_cid,
                *index,
                exchange_id,
                exchange_count,
                CylinderFlags::NONE,
            ),
            // C++ `Tile::queryMaxCount` — `tile.cpp` ~706–709.
            Cylinder::Tile { .. } => Ok(exchange_count),
        };
        let Ok(max_exchange) = max_exchange else {
            return Err(max_exchange.unwrap_err());
        };
        if max_exchange == 0 {
            return Err(ReturnValue::NotEnoughRoom);
        }

        if self
            .player_query_remove(to_pid, exchange_id, exchange_count, flags)
            .is_err()
        {
            return Err(ReturnValue::NotPossible);
        }

        match from_cylinder {
            Cylinder::Inventory { player_id, slot } => {
                self.internal_remove_item_from_inventory_slot(to_pid, to_slot, exchange_id)?;
                self.broadcast_player_inventory_slot(to_pid, to_slot, None);
                self.internal_add_item_to_inventory_slot(*player_id, *slot, exchange_id)?;
                self.broadcast_player_inventory_slot(*player_id, *slot, Some(exchange_id));
            }
            Cylinder::Container {
                item_id: from_cid,
                index: from_idx,
            } => {
                self.internal_remove_item_from_inventory_slot(to_pid, to_slot, exchange_id)?;
                self.broadcast_player_inventory_slot(to_pid, to_slot, None);
                self.container_add_thing(*from_cid, *from_idx, exchange_id)?;
            }
            Cylinder::Tile { pos } => {
                // 7.72 swap (`cract.c` `TCreature::Move` catch): the worn object is a
                // full `Move` to the source field: slot cleared, object on the map, then
                // `NotifyCreature` with the new weight (`operate.c` `Move`).
                self.internal_remove_item_from_inventory_slot(to_pid, to_slot, exchange_id)?;
                self.send_player_inventory_slot(to_pid, to_slot, None);
                let added = self.internal_add_item_to_tile(*pos, exchange_id, flags);
                self.player_post_remove_notification(
                    to_pid,
                    exchange_id,
                    to_slot,
                    crate::cylinder::CylinderLink::Owner,
                    crate::player_inventory_notifications::NotificationParent::Tile(*pos),
                );
                added?;
            }
        }

        let move_count = self
            .items
            .get(moving_item_id)
            .map_or(1, |i| u32::from(i.count));
        let rv = self.player_query_add(to_pid, to_slot, moving_item_id, move_count, flags);
        rv?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "query_add_tests.rs"]
mod tests;
