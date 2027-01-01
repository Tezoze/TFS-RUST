//! Inventory cylinder moves, equip UI updates, quick-equip, look-at.
// C++ reference: `src/game.cpp` `internalMoveItem`, `playerEquipItem`, `playerLookAt`.

/// 772 `SKILL_FED` `Max` — food counter cap. The decompile defaults `Max` to
/// `INT_MAX` (`crskill.cc:234`), but `food.lua` uses `1200` as the "full"
/// threshold (`data/scripts/actions/other/food.lua:52`). We cap at 1200 to
/// match the Lua script's observable behavior.
pub(crate) const MAX_FOOD: u32 = 1200;

/// `addItem` count byte. Stackables always. On classic 8.0, every spell rune
/// too: the client dat `multiCharge` flag (0x08) is spell runes 2261–2316,
/// including ones without `type="rune"`. Charge jewelry and wands do not
/// have that flag. 7.72 omits the rune byte.
pub(crate) fn wire_item_has_count(for_800: bool, stackable: bool, spell_rune: bool) -> bool {
    stackable || (for_800 && spell_rune)
}

fn spell_rune_on_wire(it: &tfs_rust_content::otb::ItemType) -> bool {
    it.is_rune() || it.name == "spell rune"
}

use tfs_rust_common::ConnId;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_net::codec::ItemTemplateArgs;
use tfs_rust_net::outgoing_extra::{send_inventory_slot_empty, send_text_message_simple};

use crate::container::ui::ContainerContentChange;
use crate::creature::CreatureKind;
use crate::cylinder::{Cylinder, CylinderFlags, INDEX_WHEREEVER};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::inventory::{InventorySlot, slot_type_for_item_type};
use crate::item::Item;
use crate::item::look::{
    LookWording, classic_item_look, format_gm_item_look_suffix, item_get_name_description_cpp,
    item_look_description_with, look_distance_tfs,
};
use crate::player_inventory_notifications::NotificationParent;
use crate::player_inventory_util::{InventoryItemRef, ItemCylinder};
use crate::return_value::ReturnValue;
use crate::script_events::{creature_arg, item_arg};
use crate::thing::LookTarget;
use slotmap::Key;
use tfs_rust_common::script_event::{CallbackKind, EventArg};
use tfs_rust_lua::{ScriptError, ScriptResult};

impl GameWorld {
    /// O(1) reverse lookup via `creature_to_conn` (audit #4).
    pub(crate) fn conn_id_for_creature(&self, cid: CreatureId) -> Option<ConnId> {
        self.sessions.creature_to_conn.get(&cid).copied()
    }

    /// Wire count/fluid byte — fluids may be `0` (empty); stacks use at least `1`.
    pub(crate) fn item_wire_count(&self, item: &Item) -> u8 {
        self.items_db
            .items
            .get(&item.item_type)
            .map_or_else(|| item.client_count().max(1), |t| item.wire_count_byte(t))
    }

    /// `addItem` writes a count byte for stackables. Classic 8.0 also writes it
    /// for every spell rune. 7.72 does not.
    pub(crate) fn item_wire_has_count(&self, server_id: ItemTypeId) -> bool {
        let Some(it) = self.items_db.items.get(&server_id) else {
            return false;
        };
        wire_item_has_count(
            matches!(self.codec, tfs_rust_net::Codec::V800(_)),
            it.stackable(),
            spell_rune_on_wire(it),
        )
    }

    /// Remaining duration for look `showduration` — scheduler when decaying, else raw attr.
    pub(crate) fn item_look_duration_ms(&self, item_id: ItemId) -> Option<i32> {
        let item = self.items.get(item_id)?;
        let attrs = item.attributes.as_ref()?;
        if !attrs.has_duration() {
            return None;
        }
        if item.decaying() == crate::item::attributes::DecayState::True
            && let Some(rem) = self.item_decay_remaining_ms(item_id)
        {
            return Some(rem.min(i32::MAX as u64) as i32);
        }
        Some(attrs.get_duration_raw())
    }

    /// `Player` inventory slot item — `Game::internalGetThing` inventory branch (`game.cpp` ~320–326).
    pub fn get_player_inventory_item(&self, cid: CreatureId, slot: u8) -> Option<ItemId> {
        let p = self.creatures.player(cid)?;
        if slot == crate::inventory::InventorySlot::StoreInbox as u8 {
            return p.store_inbox_root;
        }
        let idx = crate::inventory::slot_to_array_index(slot)?;
        p.equipment_slots[idx]
    }

    pub(crate) fn validate_inventory_item(
        &self,
        cid: CreatureId,
        slot: u8,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        if slot == crate::inventory::InventorySlot::StoreInbox as u8 {
            return Err(ReturnValue::NotPossible);
        }
        let Some(have) = self.get_player_inventory_item(cid, slot) else {
            return Err(ReturnValue::NotPossible);
        };
        if have != item_id {
            return Err(ReturnValue::NotPossible);
        }
        Ok(())
    }

    /// Capacity-only path for child containers (`Player::queryAdd` + `FLAG_CHILDISOWNER`).
    pub(crate) fn query_add_item_to_inventory(
        &mut self,
        cid: CreatureId,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        let count = self.items.get(item_id).map_or(1, |i| u32::from(i.count));
        self.player_query_add(
            cid,
            crate::inventory::InventorySlot::Wherever as u8,
            item_id,
            count,
            CylinderFlags::CHILD_IS_OWNER,
        )
    }

    pub(crate) fn internal_remove_item_from_inventory_slot(
        &mut self,
        cid: CreatureId,
        slot: u8,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        self.validate_inventory_item(cid, slot, item_id)?;
        let idx = crate::inventory::slot_to_array_index(slot).ok_or(ReturnValue::NotPossible)?;
        if let Some(p) = self.creatures.player_mut(cid) {
            p.equipment_slots[idx] = None;
        }
        if let Some(item) = self.items.get_mut(item_id) {
            item.parent = None;
        }
        Ok(())
    }

    pub(crate) fn internal_add_item_to_inventory_slot(
        &mut self,
        cid: CreatureId,
        slot: u8,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        let idx = crate::inventory::slot_to_array_index(slot).ok_or(ReturnValue::NotPossible)?;
        if let Some(p) = self.creatures.player_mut(cid) {
            p.equipment_slots[idx] = Some(item_id);
        }
        if let Some(item) = self.items.get_mut(item_id) {
            item.parent = Some(crate::cylinder::Cylinder::Inventory {
                player_id: cid,
                slot,
            });
        }
        // C++: carrying a bag updates parent chain / `totalWeight` — ground→inventory must keep registry in sync for look/capacity.
        self.hydrate_container_if_needed(item_id);
        Ok(())
    }

    /// Slot mutation + `postAddNotification` (Owner) + 0x78.
    pub(crate) fn equip_item_to_inventory_slot(
        &mut self,
        cid: CreatureId,
        slot: u8,
        item_id: ItemId,
        old_parent: crate::player_inventory_notifications::NotificationParent,
    ) -> Result<(), ReturnValue> {
        self.internal_add_item_to_inventory_slot(cid, slot, item_id)?;
        self.notify_player_inventory_slot_add(cid, slot, item_id, old_parent);
        self.start_decay(item_id);
        Ok(())
    }

    /// Slot mutation + `postRemoveNotification` (Owner) + 0x78 empty.
    pub(crate) fn unequip_item_from_inventory_slot(
        &mut self,
        cid: CreatureId,
        slot: u8,
        item_id: ItemId,
        new_parent: crate::player_inventory_notifications::NotificationParent,
    ) -> Result<(), ReturnValue> {
        self.internal_remove_item_from_inventory_slot(cid, slot, item_id)?;
        self.notify_player_inventory_slot_remove(cid, slot, item_id, new_parent);
        Ok(())
    }

    /// Remove a specific item instance from a registered container (`container.cpp`).
    // Parity helper; pairs with the inventory-slot remove path. Retained ahead of caller.
    #[allow(dead_code)]
    pub(crate) fn internal_remove_item_from_container(
        &mut self,
        container_item_id: ItemId,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        self.container_detach_item(container_item_id, item_id)
    }

    /// Resolve `CreatureId` from Lua / protocol `KeyData::as_ffi` bits.
    /// O(1) via `KeyData::from_ffi` — `.get()` validates the generation.
    pub(crate) fn resolve_creature_u64(&self, id: u64) -> Option<CreatureId> {
        let key = CreatureId::from(slotmap::KeyData::from_ffi(id));
        if self.creatures.get(key).is_some() {
            Some(key)
        } else {
            None
        }
    }

    /// Lua `Player:addItem` — adds a new stack into the backpack container (`luascript.cpp` `Player::addItem` subset).
    pub fn lua_script_add_item(
        &mut self,
        creature_u64: u64,
        item_type: ItemTypeId,
        count: u16,
    ) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        if !self.client_has_item(item_type) {
            return Err("the client does not have this item".into());
        }
        let count = count.max(1);
        let new_item = Item::new(item_type, count);
        let iid = self.items.insert(new_item);
        if self.query_add_item_to_inventory(cid, iid).is_err() {
            self.items.remove(iid);
            return Err("not enough capacity".into());
        }
        let backpack = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.equipment_slots[2],
            _ => None,
        };
        let Some(bp) = backpack else {
            self.items.remove(iid);
            return Err("no backpack".into());
        };
        let mut registry = std::mem::take(&mut self.container_registry);
        self.ensure_container_registered_simple(&mut registry, bp, cid);
        self.container_registry = registry;
        // C++ `Container::addThing` does `push_front` + `onAddContainerItem`
        // (`container.cpp:524-530`). `container_add_thing` mirrors both: insert at index 0 and
        // notify all viewers (`0x70` addContainerItem) + owner carry-weight/stats. The previous
        // `cont.add_item` (push to end) + `refresh_container_chain` (weights only) sent no
        // client notification and used the wrong slot order.
        if self.container_add_thing(bp, 0, iid).is_err() {
            self.items.remove(iid);
            return Err("backpack full".into());
        }
        Ok(())
    }

    /// Lua `Player:removeItem` — `luascript.cpp` `luaPlayerRemoveItem` → `removeItemOfType`.
    /// Returns `Ok(false)` when the player lacks `count` (TFS `pushBoolean`, not a Lua error).
    pub fn lua_script_remove_item(
        &mut self,
        creature_u64: u64,
        item_type: ItemTypeId,
        count: u32,
        sub_type: i32,
        ignore_equipped: bool,
    ) -> ScriptResult<bool> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        Ok(self.player_remove_item_of_type(cid, item_type, count, sub_type, ignore_equipped))
    }

    /// Default Lua `item:moveTo` flags — `luascript.cpp` `luaItemMoveTo`.
    pub(crate) fn lua_default_move_flags() -> CylinderFlags {
        CylinderFlags::NO_LIMIT
            .union(CylinderFlags::IGNORE_BLOCK_ITEM)
            .union(CylinderFlags::IGNORE_BLOCK_CREATURE)
            .union(CylinderFlags::IGNORE_NOT_MOVEABLE)
    }

    /// Lua `player:getDepotChest` — `luascript.cpp` `luaPlayerGetDepotChest`.
    pub fn lua_script_get_depot_chest(
        &mut self,
        creature_u64: u64,
        depot_id: u32,
        auto_create: bool,
    ) -> ScriptResult<Option<u64>> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        let chest = self.player_get_depot_chest(cid, depot_id, auto_create);
        if let Some(iid) = chest {
            self.player_set_last_depot_id(cid, depot_id);
            Ok(Some(iid.data().as_ffi()))
        } else {
            Ok(None)
        }
    }

    /// Lua `player:getDepotLocker(depotId)` — `Player::getDepotLocker` (`player.cpp:826`).
    /// Always auto-creates (matches TFS data-pack usage `getDepotLocker(depotId, true)`).
    pub fn lua_script_get_depot_locker(
        &mut self,
        creature_u64: u64,
        depot_id: u32,
    ) -> ScriptResult<Option<u64>> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        Ok(self
            .player_get_depot_locker(cid, depot_id)
            .map(|i| i.data().as_ffi()))
    }

    /// Lua `player:getInbox` — `luascript.cpp` `luaPlayerGetInbox`.
    pub fn lua_script_get_inbox(&mut self, creature_u64: u64) -> ScriptResult<Option<u64>> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        Ok(self.player_get_inbox(cid, true).map(|i| i.data().as_ffi()))
    }

    /// Lua `item:moveTo` — `luascript.cpp` `luaItemMoveTo`.
    pub(crate) fn move_item_to(
        &mut self,
        item_id: ItemId,
        dest: tfs_rust_lua::LuaMoveDestination,
        flags_bits: u32,
    ) -> ScriptResult<bool> {
        use tfs_rust_lua::LuaMoveDestination;
        self.items
            .get(item_id)
            .map(|_| ())
            .ok_or(ScriptError::ItemNotFound)?;
        let from = self
            .resolve_or_repair_item_parent(item_id)
            .ok_or_else(|| "item has no parent".to_string())?;
        let flags = if flags_bits == 0 {
            Self::lua_default_move_flags()
        } else {
            CylinderFlags { bits: flags_bits }
        };
        let acting = self
            .resolve_creature_u64(match from {
                Cylinder::Inventory { player_id, .. } => player_id.data().as_ffi(),
                Cylinder::Tile { .. } | Cylinder::Container { .. } => 0,
            })
            .or_else(|| dest_player_creature(&dest).and_then(|u| self.resolve_creature_u64(u)));
        let to = match dest {
            LuaMoveDestination::Container { item_id: cid_u64 } => {
                let cid = self
                    .resolve_item_u64(cid_u64)
                    .ok_or(ScriptError::ContainerNotFound)?;
                Cylinder::Container {
                    item_id: cid,
                    index: INDEX_WHEREEVER,
                }
            }
            LuaMoveDestination::Player { creature_id } => {
                let pid = self
                    .resolve_creature_u64(creature_id)
                    .ok_or(ScriptError::PlayerNotFound)?;
                Cylinder::Inventory {
                    player_id: pid,
                    slot: InventorySlot::Wherever as u8,
                }
            }
            LuaMoveDestination::Tile { x, y, z } => Cylinder::Tile {
                pos: tfs_rust_common::Position::new(x, y, z),
            },
        };
        if from == to {
            return Ok(true);
        }
        let count = self.items.get(item_id).map_or(1, |i| i.count);
        let ok = self
            .internal_move_item(acting, from, to, item_id, count, flags, None)
            .is_ok();
        Ok(ok)
    }

    /// Lua `item:remove` — `luascript.cpp` `luaItemRemove`.
    pub(crate) fn remove_item_count(&mut self, item_id: ItemId, count: i32) -> ScriptResult<bool> {
        self.items
            .get(item_id)
            .map(|_| ())
            .ok_or(ScriptError::ItemNotFound)?;
        let parent = self
            .resolve_or_repair_item_parent(item_id)
            .ok_or_else(|| "item has no parent".to_string())?;
        // An empty mug an NPC gave has count 0 (`npc_give_to`), but is one thing all the same.
        let item_count = i32::from(self.items.get(item_id).map_or(1, |i| i.count)).max(1);
        let remove_count = if count < 0 {
            item_count
        } else {
            count.min(item_count)
        };
        if remove_count <= 0 {
            return Ok(true);
        }
        let rv = match parent {
            Cylinder::Tile { pos } => {
                self.internal_remove_item_from_tile(pos, item_id, remove_count as u16)
            }
            Cylinder::Inventory { player_id, slot } => {
                let taken =
                    self.remove_from_inventory_slot(player_id, slot, item_id, remove_count as u32);
                if taken > 0 {
                    Ok(())
                } else {
                    Err(ReturnValue::NotPossible)
                }
            }
            Cylinder::Container {
                item_id: container_id,
                ..
            } => self.container_remove_thing(container_id, item_id, remove_count as u32),
        };
        Ok(rv.is_ok())
    }

    /// Lua `container:addItem` — `luascript.cpp` `luaContainerAddItem`.
    pub(crate) fn add_item_to_container(
        &mut self,
        container_id: ItemId,
        item_type: ItemTypeId,
        count: u32,
        index: i32,
        flags_bits: u32,
    ) -> ScriptResult<Option<u64>> {
        self.items
            .get(container_id)
            .map(|_| ())
            .ok_or(ScriptError::ContainerNotFound)?;
        if !self.client_has_item(item_type) {
            return Ok(None);
        }
        self.hydrate_container_if_needed(container_id);
        let stackable = self
            .items_db
            .items
            .get(&item_type)
            .is_some_and(|t| t.stackable());
        let stack_count = if stackable {
            count.clamp(1, 100) as u16
        } else {
            count.clamp(1, u32::from(u16::MAX)) as u16
        };
        // With its liquid and its charges: an amulet without charges protects nobody.
        let new_item = match self.items_db.items.get(&item_type) {
            Some(it) => Item::from_item_type(it, stack_count),
            None => Item::new(item_type, stack_count),
        };
        let iid = self.items.insert(new_item);
        let flags = CylinderFlags { bits: flags_bits };
        let rv = self.container_query_add(
            container_id,
            index,
            iid,
            u32::from(stack_count),
            flags,
            None,
        );
        if rv.is_err() {
            self.items.remove(iid);
            return Ok(None);
        }
        if self.container_add_thing(container_id, index, iid).is_err() {
            self.items.remove(iid);
            return Ok(None);
        }
        Ok(Some(iid.data().as_ffi()))
    }

    /// Lua `Player:addItem` full — `luascript.cpp` `luaPlayerAddItem`.
    pub(crate) fn add_item_to_player(
        &mut self,
        cid: CreatureId,
        item_type: ItemTypeId,
        count: u32,
        sub_type: i32,
        can_drop_on_map: bool,
        slot: u8,
    ) -> ScriptResult<Option<u64>> {
        self.creatures
            .get(cid)
            .map(|_| ())
            .ok_or(ScriptError::CreatureNotFound)?;
        if !self.client_has_item(item_type) {
            return Ok(None);
        }
        let stackable = self
            .items_db
            .items
            .get(&item_type)
            .is_some_and(|t| t.stackable());
        let stack_count = if stackable {
            count.clamp(1, 100) as u16
        } else {
            count.clamp(1, u32::from(u16::MAX)) as u16
        };
        let mut new_item = match self.items_db.items.get(&item_type) {
            Some(it) => Item::from_item_type(it, stack_count),
            None => Item::new(item_type, stack_count),
        };
        if sub_type > 0 && !stackable {
            // 772 / TFS: `subType` is fluid type for liquid containers/splashes, key number
            // for keys, and charges for charge-bearing items. The client-visible `count`
            // field on the wire is the same value for fluids/charges, so `count` must be
            // updated along with the attribute (TFS `Item::setFluidType` / `setCharges`
            // both assign `count`).
            let it = self.items_db.items.get(&item_type);
            if it.is_some_and(|t| t.is_fluid_container() || t.is_splash()) {
                new_item.set_fluid_type(sub_type as u16);
                new_item.count = sub_type as u16;
            } else if it.is_some_and(|t| t.is_key()) {
                crate::item::look_772::set_key_number(&mut new_item, sub_type as u16);
            } else if it.is_some_and(|t| t.charges != 0) {
                new_item.set_charges(sub_type as u16);
                new_item.count = sub_type as u16;
            } else {
                new_item.count = sub_type as u16;
            }
        }
        let iid = self.items.insert(new_item);
        if self
            .lua_place_detached_item_on_player(cid, iid, can_drop_on_map, slot, CylinderFlags::NONE)
            .is_ok()
        {
            // TFS `Item::CreateItem` / `internalPlayerAddItem` hydrates bags so
            // `player:addItem(1987)` returns Container (`firstlogin.lua`).
            self.hydrate_container_if_needed(iid);
            Ok(Some(iid.data().as_ffi()))
        } else {
            self.items.remove(iid);
            Ok(None)
        }
    }

    /// Place a detached item onto a player (slot / backpack / optional map drop).
    /// TFS `Game::internalPlayerAddItem` / `internalAddItem(player)` (`game.cpp`).
    /// Does **not** destroy the item on failure — `addItem` removes, `addItemEx` keeps it.
    pub(crate) fn lua_place_detached_item_on_player(
        &mut self,
        cid: CreatureId,
        iid: ItemId,
        can_drop_on_map: bool,
        slot: u8,
        flags: CylinderFlags,
    ) -> Result<(), ReturnValue> {
        let stack_count = self.items.get(iid).map_or(1, |i| i.count);
        self.hydrate_player_equipment_containers(cid);

        let target_slot = if slot == 0 {
            InventorySlot::Wherever as u8
        } else {
            slot
        };

        if target_slot != InventorySlot::Wherever as u8 {
            let rv = self.player_query_add(cid, target_slot, iid, u32::from(stack_count), flags);
            if rv.is_ok()
                && self
                    .internal_add_item_to_inventory_slot(cid, target_slot, iid)
                    .is_ok()
            {
                self.notify_player_inventory_slot_add(
                    cid,
                    target_slot,
                    iid,
                    NotificationParent::None,
                );
                return Ok(());
            }
        }

        // No slot asked for: 7.72 `CreateAtCreature` (`operate.c`): the first empty body
        // slot that takes it, then the first body container, then (if allowed) the floor.
        // Before, only the backpack was tried, so an item fell to the floor with a free hand.
        if self.place_at_creature(cid, iid, can_drop_on_map).is_some() {
            return Ok(());
        }
        if can_drop_on_map {
            return Err(ReturnValue::NotPossible);
        }
        self.query_add_item_to_inventory(cid, iid)
            .and(Err(ReturnValue::NotEnoughRoom))
    }

    /// `player:addItemEx` / `container:addItemEx` / `tile:addItemEx`.
    /// TFS `luaPlayerAddItemEx` / `luaContainerAddItemEx` / `luaTileAddItemEx`.
    /// Item must be detached (`parent == None` = VirtualCylinder). Returns `RETURNVALUE_*`.
    pub fn lua_script_add_item_ex(
        &mut self,
        item_u64: u64,
        dest: tfs_rust_lua::LuaMoveDestination,
        can_drop_on_map: bool,
        index: i32,
        flags_bits: u32,
    ) -> ScriptResult<i32> {
        use tfs_rust_lua::LuaMoveDestination;
        let item_id = self
            .resolve_item_u64(item_u64)
            .ok_or(ScriptError::ItemNotFound)?;
        if self.items.get(item_id).and_then(|i| i.parent).is_some() {
            return Ok(ReturnValue::NotPossible as i32);
        }
        let flags = CylinderFlags { bits: flags_bits };
        let rv = match dest {
            LuaMoveDestination::Player { creature_id } => {
                let Some(cid) = self.resolve_creature_u64(creature_id) else {
                    return Ok(ReturnValue::CreatureDoesNotExist as i32);
                };
                let slot = if index <= 0 { 0 } else { index as u8 };
                self.lua_place_detached_item_on_player(cid, item_id, can_drop_on_map, slot, flags)
            }
            LuaMoveDestination::Container { item_id: cid_u64 } => {
                let Some(container_id) = self.resolve_item_u64(cid_u64) else {
                    return Ok(ReturnValue::NotPossible as i32);
                };
                self.hydrate_container_if_needed(container_id);
                let count = self.items.get(item_id).map_or(1, |i| u32::from(i.count));
                let q = self.container_query_add(container_id, index, item_id, count, flags, None);
                if q.is_err() {
                    q
                } else {
                    self.container_add_thing(container_id, index, item_id)
                }
            }
            LuaMoveDestination::Tile { x, y, z } => {
                let pos = Position::new(x, y, z);
                self.internal_add_item_to_tile(pos, item_id, flags)
                    .map(|_| ())
            }
        };
        Ok(ReturnValue::from_result(rv) as i32)
    }

    pub(crate) fn set_item_action_id(&mut self, iid: ItemId, action_id: u16) -> ScriptResult<()> {
        self.items
            .get(iid)
            .map(|_| ())
            .ok_or(ScriptError::ItemNotFound)?;
        if let Some(item) = self.items.get_mut(iid) {
            item.set_action_id(action_id);
            Ok(())
        } else {
            Err(ScriptError::ItemNotFound)
        }
    }

    pub fn lua_script_set_unique_id(&mut self, item_u64: u64, unique_id: u16) -> ScriptResult<()> {
        let iid = self
            .resolve_item_u64(item_u64)
            .ok_or(ScriptError::ItemNotFound)?;
        if let Some(item) = self.items.get_mut(iid) {
            item.set_unique_id(unique_id);
            Ok(())
        } else {
            Err(ScriptError::ItemNotFound)
        }
    }

    pub fn lua_script_set_store_item(&mut self, item_u64: u64, store: bool) -> ScriptResult<()> {
        let iid = self
            .resolve_item_u64(item_u64)
            .ok_or(ScriptError::ItemNotFound)?;
        if let Some(item) = self.items.get_mut(iid) {
            item.attributes
                .get_or_insert_with(|| Box::new(crate::item::attributes::ItemAttributes::new()))
                .set_store_item(if store { 1 } else { 0 });
            Ok(())
        } else {
            Err(ScriptError::ItemNotFound)
        }
    }

    /// `item:setAttribute("keynumber", n)` — Remere OTBM custom attrs.
    pub fn lua_script_set_custom_attribute(
        &mut self,
        item_u64: u64,
        key: String,
        value: i64,
    ) -> ScriptResult<()> {
        let iid = self
            .resolve_item_u64(item_u64)
            .ok_or(ScriptError::ItemNotFound)?;
        if let Some(item) = self.items.get_mut(iid) {
            item.attributes
                .get_or_insert_with(|| Box::new(crate::item::attributes::ItemAttributes::new()))
                .set_custom_attribute(
                    key,
                    crate::item::attributes::CustomAttrValue::Integer(value),
                );
            Ok(())
        } else {
            Err(ScriptError::ItemNotFound)
        }
    }

    /// 772 `player:feed(amount)` — refill `food_remaining` (`moveuse.cc:1846`
    /// `SetTimer(SKILL_FED, CurFoodTime + ObjFoodTime, ...)`).
    ///
    /// Capped at `MAX_FOOD` (1200) matching the `food.lua` "full" threshold.
    /// Eating does **not** arm Creatures-arm item regen (`SKILL_FED` Act stays 0).
    pub fn lua_script_player_feed(&mut self, creature_u64: u64, amount: u32) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        if let Some(p) = self.creatures.player_mut(cid) {
            p.food_remaining = (p.food_remaining.saturating_add(amount)).min(MAX_FOOD);
            Ok(())
        } else {
            Err(ScriptError::NotAPlayer)
        }
    }

    /// `player:setStorageValue(key, value)` — `Player::addStorageValue` (`player.cpp`).
    /// Doors Phase 4 / quest scripts. `value == -1` erases the key.
    pub fn lua_script_player_set_storage(
        &mut self,
        creature_u64: u64,
        key: u32,
        value: i32,
    ) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        self.player_set_storage(cid, key, value)
    }

    /// `player:setTown(town)` — TFS `luaPlayerSetTown` / `Player::setTown`.
    /// Assigns `players.town_id` in memory; does not teleport. Persist on save.
    pub(crate) fn set_player_town(&mut self, cid: CreatureId, town_id: u32) -> ScriptResult<()> {
        self.creatures
            .get(cid)
            .map(|_| ())
            .ok_or(ScriptError::CreatureNotFound)?;
        let Some(p) = self.creatures.player_mut(cid) else {
            return Err(ScriptError::NotAPlayer);
        };
        p.town_id = town_id as i32;
        Ok(())
    }

    /// `player:setVocation(vocation)` — TFS `luaPlayerSetVocation`.
    pub fn lua_script_set_vocation(
        &mut self,
        creature_u64: u64,
        vocation_id: i32,
    ) -> ScriptResult<bool> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "setVocation: creature not found".to_string())?;
        let Some(def) = self.vocations.get(vocation_id) else {
            return Ok(false);
        };
        let profile = crate::creature::vocation::VocationProfile::from_def(def);
        let Some(p) = self.creatures.player_mut(cid) else {
            return Err("setVocation: not a player".into());
        };
        {
            p.vocation_id = vocation_id;
            p.vocation_profile = profile;
            if let Some(persist) = p.persist.as_mut() {
                persist.player_row.vocation = vocation_id;
            }
        }
        self.refresh_player_active_vocation_profile(cid);
        if self.conn_for_creature(cid).is_some() {
            self.send_player_stats(cid);
            self.send_player_skills(cid);
        }
        Ok(true)
    }

    /// `creature:setDirection(dir)` — TFS `luaCreatureSetDirection`.
    pub fn lua_script_set_direction(
        &mut self,
        creature_u64: u64,
        direction: u8,
    ) -> ScriptResult<bool> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "setDirection: creature not found".to_string())?;
        let dir = match direction {
            0 => tfs_rust_common::enums::Direction::North,
            1 => tfs_rust_common::enums::Direction::East,
            2 => tfs_rust_common::enums::Direction::South,
            3 => tfs_rust_common::enums::Direction::West,
            4 => tfs_rust_common::enums::Direction::SouthWest,
            5 => tfs_rust_common::enums::Direction::SouthEast,
            6 => tfs_rust_common::enums::Direction::NorthWest,
            7 => tfs_rust_common::enums::Direction::NorthEast,
            _ => return Ok(false),
        };
        let Some(kind) = self.creatures.get_mut(cid) else {
            return Err("setDirection: creature not found".into());
        };
        kind.base_mut().direction = dir;
        Ok(true)
    }

    /// Lua `player:addMana(manaChange)` — `luascript.cpp` `luaPlayerAddMana`
    /// with `animationOnLoss=false` → `Player::changeMana`.
    /// PC-3a Phase 5: `conjureItem` dual-hand mana deduction.
    pub(crate) fn add_mana(&mut self, cid: CreatureId, mana_change: i32) -> ScriptResult<()> {
        self.creatures
            .get(cid)
            .map(|_| ())
            .ok_or(ScriptError::CreatureNotFound)?;
        let Some(p) = self.creatures.player_mut(cid) else {
            return Err(ScriptError::NotAPlayer);
        };
        let new_mana = (p.mana + mana_change).clamp(0, p.max_mana);
        p.mana = new_mana;
        self.send_player_stats(cid);
        Ok(())
    }

    /// Lua `player:addSoul(soulChange)` — TFS `luaPlayerAddSoul` → `Player::changeSoul`:
    /// a gain stops at the vocation's soul max, a loss at 0.
    pub(crate) fn add_soul(&mut self, cid: CreatureId, soul_change: i32) -> ScriptResult<()> {
        let Some(p) = self.creatures.player_mut(cid) else {
            return Err(ScriptError::NotAPlayer);
        };
        let soul = p.economy.soul + soul_change;
        p.economy.soul = if soul_change > 0 {
            soul.min(p.vocation_profile.soul_max.max(p.economy.soul))
        } else {
            soul.max(0)
        };
        self.send_player_stats(cid);
        Ok(())
    }

    /// Lua `creature:addHealth(healthChange)` — TFS `luaCreatureAddHealth`.
    /// E4: HP clamp like `addMana` (not `combatChangeHealth` / death) **for players**.
    /// 772 `Heal` in `DrinkPotion` (`magic.cc:2086`) → `TSkill::Change`
    /// (`crskill.cc:58`) clamps Act to Max; no-op when hitpoints are already 0.
    /// Monsters / NPCs: same clamp; HP ≤ 0 runs [`Self::mark_dead`]
    /// so `/killall` (`addHealth(-getMaxHealth())`) flags them for ProcessCreatures.
    pub(crate) fn add_health(&mut self, cid: CreatureId, health_change: i32) -> ScriptResult<()> {
        self.creatures
            .get(cid)
            .map(|_| ())
            .ok_or(ScriptError::CreatureNotFound)?;
        let is_player = self.creatures.player(cid).is_some();
        // A player at 0 hit points is not killed here, so nothing is asked.
        if !is_player && !self.script_allows_death(cid, None, health_change.saturating_neg()) {
            return Ok(());
        }
        let max_hp = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.effective_max_health(),
            Some(kind) => kind.base().max_health,
            None => return Err(ScriptError::CreatureNotFound),
        };
        let (before, after) = {
            let kind = self
                .creatures
                .get_mut(cid)
                .ok_or(ScriptError::CreatureNotFound)?;
            if kind.base().health <= 0 && health_change > 0 {
                return Ok(());
            }
            // A script of `onDeath` or `onKill` that hits the body must not kill it again.
            if !is_player && kind.base().is_dead {
                return Ok(());
            }
            let before = kind.base().health;
            let after = (before + health_change).clamp(0, max_hp);
            kind.base_mut().health = after;
            (before, after)
        };
        if !is_player && after == 0 {
            self.mark_dead(cid);
            // Lua `addHealth` returns after `~TCreature` — scripts must not see the body.
            self.finalize_creature_death(cid);
            return Ok(());
        }
        if is_player {
            if after > before {
                if let Some(snap) = self.combat_notify_snapshot(cid) {
                    self.notify_creature_healed(cid, snap);
                } else {
                    self.send_player_stats(cid);
                }
            } else {
                self.send_player_stats(cid);
            }
        }
        Ok(())
    }

    /// Lua `player:addManaSpent(amount)` — `luascript.cpp` `luaPlayerAddManaSpent`.
    /// PC-3a Phase 5: advances magic level via `Player::magic_increase`.
    pub fn lua_script_player_add_mana_spent(
        &mut self,
        creature_u64: u64,
        amount: u64,
    ) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        let magic_tries = self.natural_magic_tries(cid, amount);
        let profile = self.mechanics.profile;
        let (levels_gained, new_maglevel) = {
            let hooks = &self.mechanics.hooks;
            if let Some(p) = self.creatures.player_mut(cid) {
                let gained = p.magic_increase(magic_tries, &profile, hooks);
                (gained, p.skills.maglevel)
            } else {
                return Err(ScriptError::NotAPlayer);
            }
        };
        self.notify_magic_tries_gained(cid, levels_gained, new_maglevel);
        Ok(())
    }

    /// Lua `item:transform(itemId[, count/subType])` — pragmatic subset of
    /// `Game::transformItem` (`game.cpp:1612`). PC-3a Phase 5: in-place type
    /// + subtype change with inventory/container/tile notify.
    pub(crate) fn transform_item(
        &mut self,
        item_id: ItemId,
        new_type: ItemTypeId,
        sub_type: i32,
    ) -> ScriptResult<bool> {
        self.items
            .get(item_id)
            .map(|_| ())
            .ok_or(ScriptError::ItemNotFound)?;
        let old_type = self
            .items
            .get(item_id)
            .map(|i| i.item_type)
            .ok_or(ScriptError::ItemNotFound)?;
        let old_sub = {
            let item = self.items.get(item_id).ok_or(ScriptError::ItemNotFound)?;
            self.items_db
                .items
                .get(&item.item_type)
                .map_or(item.count, |t| item.get_sub_type(t))
        };
        if old_type == new_type && (sub_type < 0 || sub_type as u16 == old_sub) {
            return Ok(true);
        }
        if !self.items_db.items.contains_key(&new_type) {
            return Ok(true);
        }
        if sub_type >= 0 {
            let n = sub_type as u16;
            let kind = self.items_db.items.get(&new_type).map(|t| {
                (
                    t.is_fluid_container() || t.is_splash(),
                    t.stackable(),
                    t.charges,
                )
            });
            if let Some(item) = self.items.get_mut(item_id) {
                match kind {
                    Some((true, _, _)) => {
                        item.set_fluid_type(n);
                        item.count = n;
                    }
                    Some((_, true, _)) => item.count = n.clamp(1, 100),
                    Some((_, _, charges)) if charges != 0 => {
                        item.set_charges(n);
                        item.count = n.max(1);
                    }
                    _ => item.count = n.max(1),
                }
            }
        }
        if old_type != new_type {
            let becoming_unlay = self
                .items_db
                .items
                .get(&old_type)
                .is_some_and(|t| !t.is_unlay())
                && self
                    .items_db
                    .items
                    .get(&new_type)
                    .is_some_and(|t| t.is_unlay())
                && self
                    .items_db
                    .items
                    .get(&new_type)
                    .is_some_and(|t| !t.block_solid());
            if becoming_unlay {
                self.unlay_shuffle(item_id);
            }
            self.change_item_type(item_id, new_type);
        } else if let Some(parent) = self.resolve_item_parent_cylinder(item_id) {
            match parent {
                Cylinder::Inventory { player_id, slot } => {
                    self.broadcast_player_inventory_slot(player_id, slot, Some(item_id));
                }
                Cylinder::Container {
                    item_id: container_id,
                    ..
                } => {
                    if let Some(slot) = self.get_thing_index_in_container(container_id, item_id) {
                        self.notify_container_content_changed(
                            container_id,
                            ContainerContentChange::Update { slot: slot as u16 },
                        );
                    } else {
                        self.notify_container_content_changed(
                            container_id,
                            ContainerContentChange::FullRefresh,
                        );
                    }
                }
                Cylinder::Tile { pos } => {
                    let (tvp_stack_pos, cip_stack_pos) = self.item_stack_pos_pair(pos, item_id);
                    if self
                        .map
                        .get_tile(pos)
                        .and_then(|t| t.get_item_stack_pos(item_id))
                        .is_some()
                    {
                        self.broadcast_tile_item_update(pos, item_id, tvp_stack_pos, cip_stack_pos);
                    }
                }
            }
        }
        Ok(true)
    }

    /// TFS `Player::removeItemOfType` — `player.cpp` ~2998–3047.
    pub fn player_remove_item_of_type(
        &mut self,
        cid: CreatureId,
        item_id: ItemTypeId,
        amount: u32,
        sub_type: i32,
        ignore_equipped: bool,
    ) -> bool {
        if amount == 0 {
            return true;
        }
        self.hydrate_player_equipment_containers(cid);
        let entries = self.collect_items_of_type(cid, item_id, sub_type, ignore_equipped);
        let total = self.sum_collected_item_counts(&entries, item_id, sub_type);
        if total < amount {
            return false;
        }
        let stackable = self
            .items_db
            .items
            .get(&item_id)
            .is_some_and(|t| t.stackable());
        self.internal_remove_items(cid, entries, amount, stackable)
    }

    /// TFS `Game::internalRemoveItems` — `game.cpp` ~5785–5801.
    pub(crate) fn internal_remove_items(
        &mut self,
        cid: CreatureId,
        entries: Vec<InventoryItemRef>,
        mut amount: u32,
        stackable: bool,
    ) -> bool {
        if amount == 0 {
            return true;
        }
        let mut removed_any = false;
        // Only items taken out of a container still need the player data: a slot removal
        // already sent it with its slot packet (7.72 `Delete`, `operate.cc:1685`, sends it once).
        let mut from_container = false;
        if stackable {
            for entry in entries {
                if amount == 0 {
                    break;
                }
                let item_count = self
                    .items
                    .get(entry.item_id)
                    .map_or(0, |i| u32::from(i.count.max(1)));
                if item_count > amount {
                    from_container |= matches!(entry.cylinder, ItemCylinder::Container { .. });
                    let taken = self.remove_inventory_item_count(cid, entry, amount);
                    if taken > 0 {
                        amount = 0;
                        removed_any = true;
                    }
                    break;
                }
                from_container |= matches!(entry.cylinder, ItemCylinder::Container { .. });
                let taken = self.remove_inventory_item_count(cid, entry, item_count);
                if taken > 0 {
                    amount = amount.saturating_sub(taken);
                    removed_any = true;
                }
            }
        } else {
            for entry in entries {
                if amount == 0 {
                    break;
                }
                let item_count = self
                    .items
                    .get(entry.item_id)
                    .map_or(0, |i| u32::from(i.count.max(1)));
                let take = item_count.min(amount);
                from_container |= matches!(entry.cylinder, ItemCylinder::Container { .. });
                let taken = self.remove_inventory_item_count(cid, entry, take);
                if taken > 0 {
                    amount = amount.saturating_sub(taken);
                    removed_any = true;
                }
            }
        }
        if removed_any {
            self.recompute_player_inventory_weight(cid);
            self.update_player_items_light(cid, false);
            if from_container {
                self.send_player_stats(cid);
            }
        }
        amount == 0
    }

    pub(crate) fn remove_inventory_item_count(
        &mut self,
        cid: CreatureId,
        entry: InventoryItemRef,
        count: u32,
    ) -> u32 {
        if count == 0 {
            return 0;
        }
        match entry.cylinder {
            ItemCylinder::Inventory { slot } => {
                self.remove_from_inventory_slot(cid, slot, entry.item_id, count)
            }
            ItemCylinder::Container { parent_container } => {
                // `container_remove_thing` already tells the carrier about the new weight
                // (`notify_container_owner_carry_weight`): 7.72 `Change`/`Delete` send the
                // player data once (`operate.cc:1651-1700`).
                if self
                    .container_remove_thing(parent_container, entry.item_id, count)
                    .is_ok()
                {
                    count
                } else {
                    0
                }
            }
        }
    }

    fn remove_from_inventory_slot(
        &mut self,
        cid: CreatureId,
        slot: u8,
        item_id: ItemId,
        count: u32,
    ) -> u32 {
        let item_count = self
            .items
            .get(item_id)
            .map_or(0, |i| u32::from(i.count.max(1)));
        let stackable = self
            .items
            .get(item_id)
            .and_then(|i| self.items_db.items.get(&i.item_type))
            .is_some_and(|t| t.stackable());
        if stackable && count < item_count {
            if let Some(item) = self.items.get_mut(item_id) {
                item.count = item.count.saturating_sub(count as u16);
            }
            // 7.72 `Change(Obj, AMOUNT, ..)` sends the slot, then the player data with
            // the new weight (`operate.cc:1651-1683`).
            self.recompute_player_inventory_weight(cid);
            self.broadcast_player_inventory_slot(cid, slot, Some(item_id));
            count
        } else {
            let removed = item_count.min(count);
            let _ =
                self.unequip_item_from_inventory_slot(cid, slot, item_id, NotificationParent::None);
            // 772 `Delete` closes windows and deletes the contents (`operate.cc:1685`).
            self.delete_item_tree(item_id);
            removed
        }
    }

    pub(crate) fn broadcast_player_inventory_slot(
        &mut self,
        cid: CreatureId,
        slot: u8,
        item_id: Option<ItemId>,
    ) {
        self.send_player_inventory_slot(cid, slot, item_id);
        self.send_player_stats(cid);
    }

    /// The slot packet alone (0x78 / 0x79), without the player data that follows it.
    pub(crate) fn send_player_inventory_slot(
        &mut self,
        cid: CreatureId,
        slot: u8,
        item_id: Option<ItemId>,
    ) {
        let Some(conn) = self.conn_id_for_creature(cid) else {
            return;
        };
        let with_desc = self
            .creatures
            .get(cid)
            .and_then(|k| match k {
                CreatureKind::Player(p) => Some(p.item_with_description()),
                CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
            })
            .unwrap_or(false);

        if let Some(iid) = item_id {
            let Some(item) = self.items.get(iid) else {
                self.enqueue_outgoing(conn, send_inventory_slot_empty(slot).into_bytes());
                return;
            };
            let sid = item.item_type;
            if !self.items_db.items.contains_key(&sid) {
                self.enqueue_outgoing(conn, send_inventory_slot_empty(slot).into_bytes());
                return;
            }
            let cid_client = ItemTypeId(self.items_db.wire_id_for_server(sid));
            if cid_client == ItemTypeId(0) {
                self.enqueue_outgoing(conn, send_inventory_slot_empty(slot).into_bytes());
                return;
            }
            let cnt = self.item_wire_count(item);
            let stackable = self.item_wire_has_count(sid);
            let splash = self.items_db.is_splash_or_fluid_for_server(sid);
            let anim = self.items_db.is_animation_for_server(sid);
            self.enqueue_encoded(
                conn,
                self.codec.encode_inventory_item(
                    slot,
                    ItemTemplateArgs {
                        client_id: cid_client.get(),
                        count: cnt,
                        stackable,
                        is_splash_or_fluid: splash && !stackable,
                        is_animation: anim,
                        with_description: with_desc,
                    },
                ),
            );
        } else {
            self.enqueue_outgoing(conn, send_inventory_slot_empty(slot).into_bytes());
        }
    }

    /// `Game::playerEquipItem` — `game.cpp` ~1851–1877.
    pub fn player_quick_equip(&mut self, conn_id: ConnId, cid: CreatureId, sprite_id: u16) {
        let wire_type = self.items_db.server_for_wire(sprite_id);
        let Some(server_id) = self
            .items_db
            .items
            .contains_key(&wire_type)
            .then_some(wire_type.get())
        else {
            self.send_cancel_message(conn_id, ReturnValue::NotPossible);
            return;
        };
        let Some(it) = self.items_db.items.get(&ItemTypeId(server_id)) else {
            self.send_cancel_message(conn_id, ReturnValue::NotPossible);
            return;
        };
        let target_slot = slot_type_for_item_type(it);
        let backpack_id = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.equipment_slots[2],
            _ => None,
        };
        let Some(backpack_id) = backpack_id else {
            self.send_cancel_message(conn_id, ReturnValue::NotPossible);
            return;
        };
        let bp_type = self
            .items
            .get(backpack_id)
            .map_or(ItemTypeId(0), |i| i.item_type);
        if !self.items_db.is_container(bp_type) {
            self.send_cancel_message(conn_id, ReturnValue::NotPossible);
            return;
        }
        let mut registry = std::mem::take(&mut self.container_registry);
        self.ensure_container_registered_simple(&mut registry, backpack_id, cid);
        self.container_registry = registry;

        let Some(found_id) =
            self.search_item_in_container_by_type(backpack_id, ItemTypeId(server_id))
        else {
            self.send_cancel_message(conn_id, ReturnValue::NotPossible);
            return;
        };

        if let Some(equipped_id) = self.get_player_inventory_item(cid, target_slot) {
            if self.items.get(equipped_id).map(|i| i.item_type) == Some(ItemTypeId(server_id)) {
                let n = self.items.get(equipped_id).map_or(1, |i| i.count);
                let from = Cylinder::Inventory {
                    player_id: cid,
                    slot: target_slot,
                };
                let to = Cylinder::Container {
                    item_id: backpack_id,
                    index: INDEX_WHEREEVER,
                };
                if self
                    .internal_move_item(
                        Some(cid),
                        from,
                        to,
                        equipped_id,
                        n,
                        CylinderFlags::NONE,
                        None,
                    )
                    .is_err()
                {
                    self.send_cancel_message(conn_id, ReturnValue::NotPossible);
                }
                return;
            }
            self.send_cancel_message(conn_id, ReturnValue::NeedExchange);
            return;
        }

        let n = self.items.get(found_id).map_or(1, |i| i.count);
        let from = Cylinder::Container {
            item_id: backpack_id,
            index: INDEX_WHEREEVER,
        };
        let to = Cylinder::Inventory {
            player_id: cid,
            slot: target_slot,
        };
        if self
            .internal_move_item(Some(cid), from, to, found_id, n, CylinderFlags::NONE, None)
            .is_err()
        {
            self.send_cancel_message(conn_id, ReturnValue::NotPossible);
        }
    }

    /// C++ `ITEM_STACK_SIZE` — `items.h`.
    const ITEM_STACK_MAX: u16 = 100;

    /// Remaining count that can merge into `merge_id` before hitting the stack cap.
    pub(crate) fn stack_merge_room(&self, merge_id: ItemId) -> u16 {
        Self::ITEM_STACK_MAX.saturating_sub(self.items.get(merge_id).map_or(0, |i| i.count))
    }

    /// 772 `Merge` compatibility gate — `operate.cc:1449`.
    ///
    /// Validates that `count` of the source stack can be merged into `merge_id`.
    /// Returns the original `count` on success, or the exact 772 `Merge` error:
    /// - `NotCumulable` when the source is not stackable.
    /// - `NoMatch` when the two items are different types or incompatible fluids.
    /// - `TooManyParts` when `dest.count + count > 100`.
    pub(crate) fn merge_check(
        &self,
        source_id: ItemId,
        merge_id: ItemId,
        count: u16,
    ) -> Result<u16, ReturnValue> {
        let Some(source) = self.items.get(source_id) else {
            return Err(ReturnValue::NotPossible);
        };
        let Some(dest) = self.items.get(merge_id) else {
            return Err(ReturnValue::NotPossible);
        };
        let source_stackable = self
            .items_db
            .items
            .get(&source.item_type)
            .is_some_and(|t| t.stackable());
        let dest_stackable = self
            .items_db
            .items
            .get(&dest.item_type)
            .is_some_and(|t| t.stackable());
        if !source_stackable {
            return Err(ReturnValue::NotCumulable);
        }
        if !dest_stackable || source.item_type != dest.item_type {
            return Err(ReturnValue::NoMatch);
        }
        if self
            .items_db
            .is_splash_or_fluid_for_server(source.item_type)
            && source.fluid_type() != dest.fluid_type()
        {
            return Err(ReturnValue::NoMatch);
        }
        if u32::from(dest.count).saturating_add(u32::from(count)) > u32::from(Self::ITEM_STACK_MAX)
        {
            return Err(ReturnValue::TooManyParts);
        }
        Ok(count)
    }

    /// Partial stack merge — source item **still on its cylinder** (tile, hand slot, container).
    ///
    /// Subtracts `m_move` from `source_id` and adds it to `merge_id`. Call this when the
    /// source stack remains in place (e.g. tile `broadcast_tile_item_update`, hand slot still
    /// holds the item). Do **not** use after `remove_item_by_id`, `internal_remove_item_from_inventory_slot`,
    /// or `container_remove_thing` — use [`Self::merge_detached_stack_counts`] instead.
    pub(crate) fn merge_partial_stack_counts(
        &mut self,
        source_id: ItemId,
        merge_id: ItemId,
        m_move: u16,
    ) {
        if let Some(src) = self.items.get_mut(source_id) {
            src.count = src.count.saturating_sub(m_move);
        }
        if let Some(t) = self.items.get_mut(merge_id) {
            t.count = t.count.saturating_add(m_move);
        }
    }

    /// Full stack merge — source **already detached** from its cylinder.
    ///
    /// Adds `m_move` to `merge_id` only. The caller must have removed the source from tile,
    /// inventory, or container (and optionally `items.remove`) before calling — never pair this
    /// with a prior subtract on the same move.
    pub(crate) fn merge_detached_stack_counts(&mut self, merge_id: ItemId, m_move: u16) {
        if let Some(t) = self.items.get_mut(merge_id) {
            t.count = t.count.saturating_add(m_move);
        }
    }

    /// Hydrate container registry and notify clients that a stack slot changed.
    pub(crate) fn notify_container_stack_merge(&mut self, container_id: ItemId, merge_id: ItemId) {
        self.hydrate_container_if_needed(container_id);
        let merge_slot = self
            .get_thing_index_in_container(container_id, merge_id)
            .map_or(0, |i| i as u16);
        self.notify_container_content_changed(
            container_id,
            ContainerContentChange::Update { slot: merge_slot },
        );
    }

    fn search_item_in_container_by_type(
        &self,
        container_item_id: ItemId,
        server_type: ItemTypeId,
    ) -> Option<ItemId> {
        let c = self.container_registry.get(container_item_id)?;
        for &iid in &c.items {
            if self.items.get(iid).map(|i| i.item_type) == Some(server_type) {
                return Some(iid);
            }
            let child_type = self.items.get(iid).map(|i| i.item_type)?;
            if self.items_db.is_container(child_type)
                && let Some(found) = self.search_item_in_container_by_type(iid, server_type)
            {
                return Some(found);
            }
        }
        None
    }

    /// `Game::playerLookAt` — `game.cpp` ~3156–3187.
    pub fn player_look_at(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        pos: Position,
        stack_pos: u8,
    ) {
        // 7.72 `CLookAtPoint` returns without an answer when there is nothing to look at
        // (`receiving.c:227`).
        let Some(target) = self.internal_get_thing_look(cid, pos, stack_pos) else {
            return;
        };

        let player_pos = self.creatures.get(cid).map_or(pos, |k| k.position());
        // C++ `thing->getPosition()` for map targets; inventory/container use player tile.
        let thing_pos = if pos.x == 0xFFFF { player_pos } else { pos };
        // `CLookAtPoint` drops a square the client does not show (`receiving.c`
        // `CheckVisibility`): no answer.
        if !self.can_see_position(cid, thing_pos) {
            return;
        }
        let look_d = look_distance_tfs(player_pos, thing_pos);
        let thing = match &target {
            LookTarget::Creature(id) => creature_arg(*id),
            LookTarget::Item(id) => item_arg(*id),
            LookTarget::Ground(_) => self
                .map
                .get_tile(thing_pos)
                .and_then(|t| t.body().ground_item)
                .map_or(EventArg::Nil, item_arg),
        };
        let looks_at_self = matches!(&target, LookTarget::Creature(id) if *id == cid);

        // Track item ids for GM/God extras (ItemID / ActionID / UniqueID).
        let mut gm_item_type: Option<u16> = None;
        let mut gm_action_id: u16 = 0;
        let mut gm_unique_id: u16 = 0;

        let msg = match target {
            LookTarget::Creature(target_cid) => self.player_look_description(cid, target_cid),
            LookTarget::Ground(ground_type) => {
                gm_item_type = Some(ground_type.get());
                if let Some(g) = self
                    .map
                    .get_tile(thing_pos)
                    .and_then(|t| t.body().ground_item)
                    .and_then(|gid| self.items.get(gid))
                {
                    gm_action_id = g.action_id();
                    gm_unique_id = g.unique_id();
                }
                let ephemeral = Item::new_single(ground_type);
                if let Some(it) = self.items_db.items.get(&ground_type) {
                    let rune_vocs = self
                        .spells
                        .get_rune(ground_type.get())
                        .map(|r| r.vocations.as_slice());
                    let fluid_name = self.fluid_look_type_name(&ephemeral, it);
                    format!(
                        "You see {}",
                        item_look_description_with(
                            &ephemeral,
                            it,
                            it.weight,
                            look_d,
                            None,
                            None,
                            rune_vocs,
                            fluid_name.as_deref(),
                            classic_item_look(&self.codec),
                            LookWording::of(&self.mechanics.profile),
                        )
                    )
                } else {
                    format!("You see an item of type {ground_type}.")
                }
            }
            LookTarget::Item(item_id) => {
                self.hydrate_container_if_needed(item_id);
                let w = self.item_recursive_weight_oz(item_id);
                let show_duration_ms = self.item_look_duration_ms(item_id);
                let Some(item) = self.items.get(item_id) else {
                    self.send_cancel_message(conn_id, ReturnValue::NotPossible);
                    return;
                };
                gm_item_type = Some(item.item_type.get());
                gm_action_id = item.action_id();
                gm_unique_id = item.unique_id();
                let door_id = item.attributes.as_deref().map_or(0, |a| a.get_door_id());
                let container_capacity = self.container_registry.get(item_id).map(|c| c.capacity);
                let rune_vocs = self
                    .spells
                    .get_rune(item.item_type.get())
                    .map(|r| r.vocations.clone());
                if let Some(it) = self.items_db.items.get(&item.item_type) {
                    let fluid_name = self.fluid_look_type_name(item, it);
                    let is_door = it.is_door();
                    let mut desc = item_look_description_with(
                        item,
                        it,
                        w,
                        look_d,
                        container_capacity,
                        show_duration_ms,
                        rune_vocs.as_deref(),
                        fluid_name.as_deref(),
                        classic_item_look(&self.codec),
                        LookWording::of(&self.mechanics.profile),
                    );
                    // 772 `operate.cc` NAMEDOOR — map tiles only (not inventory).
                    if pos.x != 0xFFFF && (is_door || door_id != 0) {
                        desc = self.apply_namedoor_house_look(thing_pos, desc);
                    }
                    format!("You see {desc}")
                } else {
                    format!("You see an item of type {}.", item.item_type)
                }
            }
        };

        // GM/God look: append ItemID / ActionID / UniqueID / XYZ.
        // TFS `default_onLook.lua` — UniqueID is OTBM `ATTR_UNIQUE_ID` (map-editor uid).
        // Rust builds look text natively, so this is appended for access players.
        let msg = if let Some(item_type) = gm_item_type {
            if self.player_is_access_player(cid) {
                format!(
                    "{msg}\n{}",
                    format_gm_item_look_suffix(
                        ItemTypeId(item_type),
                        gm_action_id,
                        gm_unique_id,
                        thing_pos,
                    )
                )
            } else {
                msg
            }
        } else {
            msg
        };

        let args = [
            creature_arg(cid),
            thing,
            EventArg::Position(pos),
            // TFS `Game::playerLookAt`: -1 for the player's own body.
            EventArg::int(if looks_at_self { -1 } else { look_d }),
            EventArg::Text(msg.clone()),
        ];
        let Some(msg) = self.script_look_text(CallbackKind::Look, &args, msg) else {
            return;
        };
        self.enqueue_outgoing(conn_id, send_text_message_simple(22, &msg).into_bytes());
    }

    /// `items[subType].name` for fluid/splash look — TFS `item.cpp` ~1408–1419.
    fn fluid_look_type_name(
        &self,
        item: &Item,
        it: &tfs_rust_content::otb::ItemType,
    ) -> Option<String> {
        if !it.is_fluid_container() && !it.is_splash() {
            return None;
        }
        let sub = item.get_sub_type(it);
        if sub == 0 {
            return None;
        }
        self.items_db
            .items
            .get(&ItemTypeId(sub))
            .map(|t| t.name.clone())
            .filter(|n| !n.is_empty())
    }

    /// Lua `Item:getDescription(lookDistance)` — `item.cpp` / `data/lib/core/item.lua`.
    pub(crate) fn lua_item_get_description(
        &self,
        item_u64: u64,
        look_distance: i32,
    ) -> Option<String> {
        let item_id = self.resolve_item_u64(item_u64)?;
        let item = self.items.get(item_id)?;
        let it = self.items_db.items.get(&item.item_type)?;
        let weight = self.item_recursive_weight_oz(item_id);
        let show_duration_ms = self.item_look_duration_ms(item_id);
        let container_capacity = self.container_registry.get(item_id).map(|c| c.capacity);
        let rune_vocs = self
            .spells
            .get_rune(item.item_type.get())
            .map(|r| r.vocations.as_slice());
        let fluid_name = self.fluid_look_type_name(item, it);
        Some(item_look_description_with(
            item,
            it,
            weight,
            look_distance,
            container_capacity,
            show_duration_ms,
            rune_vocs,
            fluid_name.as_deref(),
            classic_item_look(&self.codec),
            LookWording::of(&self.mechanics.profile),
        ))
    }

    /// Lua `Item:getNameDescription([subType], addArticle)` — `item.cpp` ~1582–1615.
    pub(crate) fn lua_item_get_name_description(
        &self,
        item_u64: u64,
        add_article: bool,
    ) -> Option<String> {
        let item_id = self.resolve_item_u64(item_u64)?;
        let item = self.items.get(item_id)?;
        let it = self.items_db.items.get(&item.item_type)?;
        Some(item_get_name_description_cpp(item, it, add_article))
    }

    /// Lua `ItemType:getDescription(lookDistance[, subType])`.
    pub(crate) fn lua_item_type_get_description(
        &self,
        item_type: ItemTypeId,
        look_distance: i32,
        sub_type: u16,
    ) -> String {
        let Some(it) = self.items_db.items.get(&item_type) else {
            return format!("an item of type {item_type}.");
        };
        let item = if sub_type > 1 || it.is_fluid_container() || it.is_splash() {
            Item::new(item_type, sub_type)
        } else {
            Item::new_single(item_type)
        };
        let count = item.count.max(1);
        let weight = it.weight.saturating_mul(u32::from(count));
        let rune_vocs = self
            .spells
            .get_rune(item_type.get())
            .map(|r| r.vocations.as_slice());
        let fluid_name = self.fluid_look_type_name(&item, it);
        item_look_description_with(
            &item,
            it,
            weight,
            look_distance,
            if it.is_container() {
                Some(u32::from(it.max_items))
            } else {
                None
            },
            None,
            rune_vocs,
            fluid_name.as_deref(),
            classic_item_look(&self.codec),
            LookWording::of(&self.mechanics.profile),
        )
    }

    /// Lua `ItemType:getNameDescription([subType], addArticle)`.
    pub(crate) fn lua_item_type_get_name_description(
        &self,
        item_type: ItemTypeId,
        sub_type: u16,
        add_article: bool,
    ) -> String {
        let Some(it) = self.items_db.items.get(&item_type) else {
            return if add_article {
                format!("an item of type {item_type}")
            } else {
                format!("item of type {item_type}")
            };
        };
        let item = if sub_type > 1 || it.is_fluid_container() || it.is_splash() {
            Item::new(item_type, sub_type)
        } else {
            Item::new_single(item_type)
        };
        item_get_name_description_cpp(&item, it, add_article)
    }

    /// `Player::getDescription` for the creature-look branch of `playerLookAt`.
    ///
    /// C++ reference (772 outcomes): `reference/cipsoft-772/tibia-game-master/src/operate.cc:1849-1916`
    /// — builds `"You see %s. %s."` with `Name`/`Vocation` split by self-vs-other and sex pronoun.
    /// TFS 1.4.2 `src/player.cpp:91-125` `Player::getDescription` confirms the same shape; the
    /// `default_onLook.lua` callback prepends `"You see "` to the returned description, yielding
    /// identical wire text for both eras in the no-guild case.
    ///
    /// - Self:  `You see yourself. You are a sorcerer.` (or `You have no vocation.`)
    /// - Other: `You see <Name> (Level <N>). He is a sorcerer.` (or `She` / `has no vocation`)
    ///
    /// Non-player creatures (monsters/npcs) fall back to `You see <Name>.` — matches the
    /// decompile `else` branch at `operate.cc:1917-1918` (`"You see %s.", Target->Name`).
    fn player_look_description(&self, viewer_cid: CreatureId, target_cid: CreatureId) -> String {
        let Some(target) = self.creatures.get(target_cid) else {
            return "You see nothing special.".to_string();
        };
        match target {
            CreatureKind::Player(p) => {
                // C++ `lookDistance == -1` ⇔ `thing == player` (`game.cpp:3178-3184`).
                let looking_at_self = target_cid == viewer_cid;

                // TFS `Player::getDescription` (`player.cpp:98-124`): access groups
                // (gamemaster / community manager / god) show the group name instead
                // of vocation, and omit the level for other-player looks.
                let access_group = self
                    .groups
                    .groups
                    .get(&p.group_id)
                    .filter(|g| g.access)
                    .map(|g| g.name.as_str());

                if looking_at_self {
                    let role_clause = match access_group {
                        Some(name) => format!("You are {name}."),
                        None => {
                            let active_voc = self
                                .player_active_vocation_id(target_cid)
                                .unwrap_or(p.vocation_id);
                            let voc_desc = self
                                .vocations
                                .get(active_voc)
                                .filter(|v| v.id != 0)
                                .map(|v| v.description.as_str());
                            match voc_desc {
                                Some(d) => format!("You are {d}."),
                                None => "You have no vocation.".to_string(),
                            }
                        }
                    };
                    let membership = crate::chat::talk::guild_membership_clause(
                        true,
                        "He",
                        &p.social.guild_name,
                        &p.social.guild_rank,
                        &p.social.guild_nick,
                    );
                    match membership {
                        Some(m) => format!("You see yourself. {role_clause} {m}."),
                        None => format!("You see yourself. {role_clause}"),
                    }
                } else {
                    // C++ pronoun: `PLAYERSEX_FEMALE` ⇒ "She", else "He" (`player.cpp:112-116`).
                    let pronoun = if p.sex == crate::creature::PlayerSex::Female {
                        "She"
                    } else {
                        "He"
                    };
                    let look = match access_group {
                        Some(group_name) => {
                            format!("You see {}. {pronoun} is {group_name}.", p.base.name)
                        }
                        None => {
                            let active_voc = self
                                .player_active_vocation_id(target_cid)
                                .unwrap_or(p.vocation_id);
                            let voc_desc = self
                                .vocations
                                .get(active_voc)
                                .filter(|v| v.id != 0)
                                .map(|v| v.description.as_str());
                            let vocation_clause = match voc_desc {
                                Some(d) => format!("{pronoun} is {d}."),
                                None => format!("{pronoun} has no vocation."),
                            };
                            format!(
                                "You see {} (Level {}). {vocation_clause}",
                                p.base.name, p.level
                            )
                        }
                    };
                    let membership = crate::chat::talk::guild_membership_clause(
                        false,
                        pronoun,
                        &p.social.guild_name,
                        &p.social.guild_rank,
                        &p.social.guild_nick,
                    );
                    match membership {
                        Some(m) => format!("{look} {m}."),
                        None => look,
                    }
                }
            }
            // Monster: TFS `Monster::getDescription` returns `nameDescription + '.'`
            // (`monster.h:62-64`); `nameDescription` defaults to `"a " + lowercase(name)`
            // (`monsters.cpp:860`). The 772 decompile uses `Target->Name` directly
            // (`operate.cc:1918`) which is already lowercase in `.mon` files — both
            // produce lowercase output. We look up `name_description` from `MonsterType`
            // for the article + lowercase form, falling back to lowercased `base.name`.
            CreatureKind::Monster(m) => {
                let desc = self
                    .monsters_db
                    .monsters
                    .get(&m.base.name.to_lowercase())
                    .map(|t| t.name_description.as_str())
                    .filter(|d| !d.is_empty())
                    .map_or_else(|| m.base.name.to_lowercase(), str::to_string);
                format!("You see {desc}.")
            }
            // Npc: TFS `Npc::getDescription` returns `name + '.'` (`npc.cpp:365-371`);
            // 772 decompile uses `Target->Name` (`operate.cc:1918`). Both use the name
            // as-is (NPC names are proper nouns — "Leeland", not "leeland").
            CreatureKind::Npc(_) => format!("You see {}.", target.base().name),
        }
    }
}

fn dest_player_creature(dest: &tfs_rust_lua::LuaMoveDestination) -> Option<u64> {
    match dest {
        tfs_rust_lua::LuaMoveDestination::Player { creature_id } => Some(*creature_id),
        tfs_rust_lua::LuaMoveDestination::Container { .. }
        | tfs_rust_lua::LuaMoveDestination::Tile { .. } => None,
    }
}

#[cfg(test)]
mod wire_count_tests {
    use super::wire_item_has_count;

    #[test]
    fn rune_count_byte_is_800_only() {
        // Third flag is "spell rune" (dat multiCharge), not the charges attribute.
        assert!(wire_item_has_count(true, false, true));
        assert!(!wire_item_has_count(false, false, true));
        assert!(wire_item_has_count(false, true, false));
        assert!(!wire_item_has_count(true, false, false));
    }
}

#[cfg(test)]
#[path = "game_world_inventory_look_tests.rs"]
mod look_tests;

#[cfg(test)]
mod add_health_tests {
    use super::*;
    use crate::test_support::{insert_player, minimal_world, test_player};
    use slotmap::Key;
    use tfs_rust_common::Position;
    use tfs_rust_content::item_abilities::STAT_MAXHITPOINTS;

    fn player_health(world: &GameWorld, cid: crate::ids::CreatureId) -> i32 {
        match world.creatures.get(cid).expect("player") {
            CreatureKind::Player(p) => p.base.health,
            _ => panic!("not a player"),
        }
    }

    /// E4: `addHealth` clamps like `addMana`; 772 `Heal` (`magic.cc:2086`)
    /// `TSkill::Change` (`crskill.cc:58`) caps Act at Max.
    #[test]
    fn e4_add_health_clamps_to_effective_max_and_zero() {
        let mut world = minimal_world();
        let pos = Position::new(50, 50, 7);
        let mut player = test_player("Healed", pos);
        player.base.health = 40;
        player.base.max_health = 100;
        let cid = insert_player(&mut world, player);
        let id = cid.data().as_ffi();

        world.lua_script_player_add_health(id, 25).expect("heal");
        assert_eq!(player_health(&world, cid), 65);

        world
            .lua_script_player_add_health(id, 1000)
            .expect("overheal");
        assert_eq!(player_health(&world, cid), 100);

        world.lua_script_player_add_health(id, -30).expect("hurt");
        assert_eq!(player_health(&world, cid), 70);

        world
            .lua_script_player_add_health(id, -10_000)
            .expect("floor");
        assert_eq!(player_health(&world, cid), 0);

        // 772 `Heal` (`magic.cc:2107`) no-ops when hitpoints are already 0.
        world
            .lua_script_player_add_health(id, 50)
            .expect("dead skip");
        assert_eq!(player_health(&world, cid), 0);
    }

    /// Clamp uses `effective_max_health` (equipment `STAT_MAXHITPOINTS`), not
    /// base `max_health` — TFS `getMaxHealth` / 772 `TSkill::Max` + DAct.
    #[test]
    fn e4_add_health_clamps_to_equipment_bonus_max() {
        let mut world = minimal_world();
        let pos = Position::new(50, 50, 7);
        let mut player = test_player("Ring", pos);
        player.base.health = 100;
        player.base.max_health = 100;
        player.var_stats[STAT_MAXHITPOINTS] = 20;
        let cid = insert_player(&mut world, player);
        world.add_health(cid, 50).expect("heal");
        assert_eq!(player_health(&world, cid), 120);
    }

    #[test]
    fn add_health_on_monster_kills_at_zero() {
        let mut world = minimal_world();
        let pos = Position::new(50, 50, 7);
        let cid = crate::test_support::insert_monster(&mut world, "Demon", pos, 200);
        let id = cid.data().as_ffi();
        world.lua_script_player_add_health(id, -40).expect("hurt");
        assert_eq!(world.creatures.get(cid).unwrap().base().health, 60);
        world
            .lua_script_player_add_health(id, -10_000)
            .expect("kill");
        assert!(
            world.creatures.get(cid).is_none(),
            "monster at 0 HP must be removed"
        );
    }
}
