//! Lua entry points that take a script handle (`u64`) and hand over to the typed
//! operation native code calls with an `ItemId` or `CreatureId`.

use tfs_rust_common::ItemTypeId;
#[allow(unused_imports)]
use tfs_rust_lua::ScriptError;
use tfs_rust_lua::ScriptResult;

use crate::game_world::GameWorld;

impl GameWorld {
    /// Lua entry for [`Self::send_text_message_to`].
    pub fn lua_script_player_send_text_message(
        &mut self,
        creature_u64: u64,
        msg_class: u8,
        text: String,
    ) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "sendTextMessage: creature not found".to_string())?;
        self.send_text_message_to(cid, msg_class, text)
    }

    /// Lua entry for [`Self::teleport_creature`].
    pub fn lua_script_creature_teleport(
        &mut self,
        creature_u64: u64,
        x: u16,
        y: u16,
        z: u8,
        push_movement: bool,
    ) -> ScriptResult<bool> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "teleportTo: creature not found".to_string())?;
        self.teleport_creature(cid, x, y, z, push_movement)
    }

    /// Lua entry for [`Self::transform_item`].
    pub fn lua_script_item_transform(
        &mut self,
        item_u64: u64,
        new_type: ItemTypeId,
        sub_type: i32,
    ) -> ScriptResult<bool> {
        let item_id = self
            .resolve_item_u64(item_u64)
            .ok_or(ScriptError::ItemNotFound)?;
        if !self.client_has_item(new_type) {
            return Ok(false);
        }
        self.transform_item(item_id, new_type, sub_type)
    }

    /// Lua entry for [`Self::remove_item_count`].
    pub fn lua_script_item_remove(&mut self, item_u64: u64, count: i32) -> ScriptResult<bool> {
        let item_id = self
            .resolve_item_u64(item_u64)
            .ok_or(ScriptError::ItemNotFound)?;
        self.remove_item_count(item_id, count)
    }

    /// Lua entry for [`Self::add_health`].
    pub fn lua_script_player_add_health(
        &mut self,
        creature_u64: u64,
        health_change: i32,
    ) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        self.add_health(cid, health_change)
    }

    /// Lua entry for [`Self::set_player_town`].
    pub fn lua_script_player_set_town(
        &mut self,
        creature_u64: u64,
        town_id: u32,
    ) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        self.set_player_town(cid, town_id)
    }

    /// Lua entry for [`Self::move_item_to`].
    pub fn lua_script_item_move_to(
        &mut self,
        item_u64: u64,
        dest: tfs_rust_lua::LuaMoveDestination,
        flags_bits: u32,
    ) -> ScriptResult<bool> {
        let item_id = self
            .resolve_item_u64(item_u64)
            .ok_or(ScriptError::ItemNotFound)?;
        self.move_item_to(item_id, dest, flags_bits)
    }

    /// Lua entry for [`Self::add_mana`].
    pub fn lua_script_player_add_mana(
        &mut self,
        creature_u64: u64,
        mana_change: i32,
    ) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        self.add_mana(cid, mana_change)
    }

    /// Lua entry for [`Self::add_item_to_container`].
    pub fn lua_script_container_add_item(
        &mut self,
        container_u64: u64,
        item_type: ItemTypeId,
        count: u32,
        index: i32,
        flags_bits: u32,
    ) -> ScriptResult<Option<u64>> {
        let container_id = self
            .resolve_item_u64(container_u64)
            .ok_or(ScriptError::ContainerNotFound)?;
        self.add_item_to_container(container_id, item_type, count, index, flags_bits)
    }

    /// Lua entry for [`Self::add_item_to_player`].
    pub fn lua_script_player_add_item_full(
        &mut self,
        creature_u64: u64,
        item_type: ItemTypeId,
        count: u32,
        sub_type: i32,
        can_drop_on_map: bool,
        slot: u8,
    ) -> ScriptResult<Option<u64>> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        self.add_item_to_player(cid, item_type, count, sub_type, can_drop_on_map, slot)
    }

    /// Lua entry for [`Self::set_item_action_id`].
    pub fn lua_script_set_action_id(&mut self, item_u64: u64, action_id: u16) -> ScriptResult<()> {
        let iid = self
            .resolve_item_u64(item_u64)
            .ok_or(ScriptError::ItemNotFound)?;
        self.set_item_action_id(iid, action_id)
    }

    /// Lua entry for [`Self::send_cancel_message_to`].
    pub fn lua_script_player_send_cancel_message(
        &mut self,
        creature_u64: u64,
        text: String,
    ) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        self.send_cancel_message_to(cid, text)
    }
}
