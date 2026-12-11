//! Part of a stack moved where the general move code had no path: from the map into a
//! container slot with no stack to join, and out of a hand onto the map or into another
//! inventory slot.
//!
//! 7.72 `Move` (`operate.c`): `SplitObject(Obj, Count)` takes the part off, `MoveObject`
//! puts it in the container and announces it there (`AnnounceChangedObject(Obj, 1)`),
//! then the remainder on the map is announced (`AnnounceChangedObject(Rest, 2)`).

use tfs_rust_common::Position;

use crate::cylinder::CylinderFlags;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::return_value::ReturnValue;

impl GameWorld {
    pub(crate) fn move_stack_part_from_tile_into_container(
        &mut self,
        from_pos: Position,
        item_id: ItemId,
        count: u16,
        dest_cid: ItemId,
        dest_idx: i32,
    ) -> Result<ItemId, ReturnValue> {
        let has_room = self
            .container_registry
            .get(dest_cid)
            .map(|c| !c.is_full())
            .ok_or(ReturnValue::NotPossible)?;
        if !has_room {
            return Err(ReturnValue::ContainerNotEnoughRoom);
        }
        let part_id = self.split_stack_part(item_id, count)?;
        if let Err(rv) = self.container_add_thing(dest_cid, dest_idx, part_id) {
            self.unsplit_stack_part(item_id, part_id, count);
            return Err(rv);
        }
        let (tvp_stack_pos, cip_stack_pos) = self.item_stack_pos_pair(from_pos, item_id);
        self.broadcast_tile_item_update(from_pos, item_id, tvp_stack_pos, cip_stack_pos);
        Ok(part_id)
    }
}

impl GameWorld {
    /// Part of a hand stack onto the map. Onto the same type it is a `Merge` (the hand is
    /// announced first, then the stack on the map); otherwise the part is laid down and
    /// announced before the hand.
    pub(crate) fn move_stack_part_from_hand_to_tile(
        &mut self,
        cid: CreatureId,
        slot: u8,
        item_id: ItemId,
        count: u16,
        to_pos: Position,
        flags: CylinderFlags,
    ) -> Result<ItemId, ReturnValue> {
        let merge_into = (!flags.contains(CylinderFlags::NO_MERGE))
            .then(|| self.tile_merge_target(item_id, to_pos, count))
            .flatten();
        if let Some(merge_id) = merge_into {
            self.merge_partial_stack_counts(item_id, merge_id, count);
            self.send_player_inventory_slot(cid, slot, Some(item_id));
            let (tvp_stack_pos, cip_stack_pos) = self.item_stack_pos_pair(to_pos, merge_id);
            self.broadcast_tile_item_update(to_pos, merge_id, tvp_stack_pos, cip_stack_pos);
            self.send_player_stats(cid);
            return Ok(merge_id);
        }
        let part_id = self.split_stack_part(item_id, count)?;
        if let Err(rv) = self.internal_add_item_to_tile(to_pos, part_id, flags) {
            self.unsplit_stack_part(item_id, part_id, count);
            return Err(rv);
        }
        self.send_player_inventory_slot(cid, slot, Some(item_id));
        self.send_player_stats(cid);
        Ok(part_id)
    }

    /// Part of a hand stack into another inventory slot of the same player: onto the same
    /// type (`Merge`, source slot announced first) or into an empty slot (the new slot is
    /// announced first). `NotifyCreature` sends the player data once per changed slot.
    pub(crate) fn move_stack_part_between_slots(
        &mut self,
        cid: CreatureId,
        from_slot: u8,
        to_slot: u8,
        item_id: ItemId,
        count: u16,
    ) -> Result<ItemId, ReturnValue> {
        if let Some(merge_id) = self.get_player_inventory_item(cid, to_slot) {
            self.merge_check(item_id, merge_id, count)?;
            self.merge_partial_stack_counts(item_id, merge_id, count);
            self.send_player_inventory_slot(cid, from_slot, Some(item_id));
            self.send_player_inventory_slot(cid, to_slot, Some(merge_id));
            self.send_player_stats(cid);
            self.send_player_stats(cid);
            return Ok(merge_id);
        }
        let part_id = self.split_stack_part(item_id, count)?;
        if let Err(rv) = self.internal_add_item_to_inventory_slot(cid, to_slot, part_id) {
            self.unsplit_stack_part(item_id, part_id, count);
            return Err(rv);
        }
        self.send_player_inventory_slot(cid, to_slot, Some(part_id));
        self.send_player_inventory_slot(cid, from_slot, Some(item_id));
        self.send_player_stats(cid);
        self.send_player_stats(cid);
        self.start_decay(part_id);
        Ok(part_id)
    }

    /// `SplitObject`: a new object holding `count` of the stack; the stack keeps the rest.
    fn split_stack_part(&mut self, item_id: ItemId, count: u16) -> Result<ItemId, ReturnValue> {
        let item = self
            .items
            .get_mut(item_id)
            .ok_or(ReturnValue::NotPossible)?;
        if count == 0 || count >= item.count {
            return Err(ReturnValue::NotPossible);
        }
        let part = item.clone_for_split(count);
        item.count -= count;
        Ok(self.items.insert(part))
    }

    fn unsplit_stack_part(&mut self, item_id: ItemId, part_id: ItemId, count: u16) {
        self.items.remove(part_id);
        if let Some(item) = self.items.get_mut(item_id) {
            item.count += count;
        }
    }
}
