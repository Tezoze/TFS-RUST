//! Stacks (`CUMULATIVE` objects) moved by part, or onto a stack of the same type.
//!
//! 7.72 `TCreature::Move` (`cract.c`): when the aimed inventory slot or container slot
//! holds the same type, as much as fits is merged (`Merge`, `operate.c`), and what is
//! left over goes into the destination as a stack of its own (`::Move`), which fails
//! with `NOROOM` on an occupied body slot. An aimed object that is a container takes
//! the stack inside it.
//!
//! Order of the announcements, which the client sees as packets:
//! - `Merge`, part of the stack: the source with its new amount, then the target.
//! - `Merge`, the whole stack: the source is removed, then the target.
//! - `::Move` of a part (`SplitObject`): the new stack at the destination, then the
//!   remainder at the source.
//! - Last, `NotifyCreature` for the old and for the new carrier: the player data, once
//!   for each side a player carries.

use tfs_rust_common::Position;

use crate::container::ui::ContainerContentChange;
use crate::cylinder::{Cylinder, CylinderFlags};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::player_inventory_notifications::NotificationParent;
use crate::return_value::ReturnValue;

/// Where a stack lies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    Tile(Position),
    Container(ItemId),
    Slot(CreatureId, u8),
}

impl Place {
    fn of(parent: Option<Cylinder>) -> Option<Self> {
        match parent? {
            Cylinder::Tile { pos } => Some(Self::Tile(pos)),
            Cylinder::Container { item_id, .. } => Some(Self::Container(item_id)),
            Cylinder::Inventory { player_id, slot } => Some(Self::Slot(player_id, slot)),
        }
    }

    fn as_parent(self) -> NotificationParent {
        match self {
            Self::Tile(pos) => NotificationParent::Tile(pos),
            Self::Container(c) => NotificationParent::Container(c),
            Self::Slot(..) => NotificationParent::Player,
        }
    }
}

impl GameWorld {
    /// Run a client move of a stack the 7.72 way when it is a merge or a move of a part
    /// into an inventory slot or a container. `None` leaves the move to the general
    /// code: other objects, a whole stack onto a free place, and every move onto the map.
    pub(crate) fn try_stack_move_772(
        &mut self,
        actor: Option<CreatureId>,
        from: &Cylinder,
        to: &Cylinder,
        item_id: ItemId,
        count: u16,
        flags: CylinderFlags,
    ) -> Option<Result<ItemId, ReturnValue>> {
        let item = self.items.get(item_id)?;
        if !self.items_db.items.get(&item.item_type)?.stackable() {
            return None;
        }
        let item_type = item.item_type;
        let count = count.min(item.count);
        if count == 0 {
            return None;
        }
        // The aimed slot's object and the place a stack of its own would go to.
        let (aimed, mut dest) = match *to {
            Cylinder::Tile { .. } => return None,
            Cylinder::Inventory { player_id, slot } => {
                crate::inventory::slot_to_array_index(slot)?;
                (
                    self.get_player_inventory_item(player_id, slot),
                    Place::Slot(player_id, slot),
                )
            }
            Cylinder::Container {
                item_id: container,
                index,
            } => {
                let aimed = usize::try_from(index).ok().and_then(|i| {
                    self.container_registry
                        .get(container)
                        .and_then(|c| c.items.get(i).copied())
                });
                (aimed, Place::Container(container))
            }
        };
        if aimed == Some(item_id) {
            return None;
        }
        let mut merge_into = None;
        if let Some(aimed_id) = aimed {
            let aimed_type = self.items.get(aimed_id)?.item_type;
            if self.items_db.is_container(aimed_type) {
                dest = Place::Container(aimed_id);
            } else if aimed_type == item_type {
                merge_into = Some(aimed_id);
            }
        }
        // 8.60 auto-stacking (`container_autostack_any_slot`): a part that would make a
        // stack of its own in a container joins a stack of its kind anywhere in it, as
        // `Container::queryDestination` does for whole stacks (not within one container).
        if merge_into.is_none()
            && self.mechanics.profile.container_autostack_any_slot
            && let Place::Container(c) = dest
            && from.as_container() != Some(c)
            && !flags.contains(CylinderFlags::IGNORE_AUTO_STACK)
        {
            merge_into = self.container_registry.get(c).and_then(|cont| {
                cont.items.iter().copied().find(|&other| {
                    other != item_id
                        && self.items_stack_mergeable(item_id, other)
                        && self.items.get(other).is_some_and(|o| o.count < 100)
                })
            });
        }
        if merge_into.is_none() && count >= self.items.get(item_id)?.count {
            return None;
        }
        Some(self.stack_move_772(actor, from, to, item_id, count, flags, merge_into, dest))
    }

    #[allow(clippy::too_many_arguments)]
    fn stack_move_772(
        &mut self,
        actor: Option<CreatureId>,
        from: &Cylinder,
        to: &Cylinder,
        item_id: ItemId,
        count: u16,
        flags: CylinderFlags,
        merge_into: Option<ItemId>,
        dest: Place,
    ) -> Result<ItemId, ReturnValue> {
        match *from {
            Cylinder::Container { item_id: c, .. } => {
                self.container_query_remove(c, item_id, u32::from(count), flags, actor)?;
            }
            Cylinder::Inventory { player_id, .. } => {
                self.player_query_remove(player_id, item_id, u32::from(count), flags)?;
            }
            Cylinder::Tile { .. } => {}
        }
        if let Some(actor) = actor
            && self.creatures.player(actor).is_some()
        {
            crate::lua::scope::fire_on_player_move_item(self, actor, item_id, count, *from, *to)?;
        }
        let mut left = count;
        let mut moved = item_id;
        if let Some(target) = merge_into {
            let room = self.stack_merge_room(target);
            let part = left.min(room);
            if part > 0 {
                match self.stack_merge_772(actor, item_id, target, part, flags) {
                    Ok(()) => {
                        left -= part;
                        moved = target;
                    }
                    // `TCreature::Move`: only `TOOHEAVY` ends the move here.
                    Err(ReturnValue::NotEnoughCapacity) => {
                        return Err(ReturnValue::NotEnoughCapacity);
                    }
                    Err(_) => {}
                }
            }
        }
        if left > 0 {
            moved = self.stack_move_rest_772(actor, item_id, left, dest, flags)?;
        }
        if let Some(actor) = actor
            && self.creatures.player(actor).is_some()
        {
            crate::lua::scope::fire_on_player_item_moved(self, actor, moved, count, *from, *to);
        }
        Ok(moved)
    }

    /// `Merge(CreatureID, Obj, Dest, Count)` (`operate.cc:1490-1530`).
    pub(crate) fn stack_merge_772(
        &mut self,
        actor: Option<CreatureId>,
        obj: ItemId,
        target: ItemId,
        count: u16,
        flags: CylinderFlags,
    ) -> Result<(), ReturnValue> {
        self.merge_check(obj, target, count)?;
        let from = Place::of(self.items.get(obj).and_then(|i| i.parent))
            .ok_or(ReturnValue::NotPossible)?;
        let to = Place::of(self.items.get(target).and_then(|i| i.parent))
            .ok_or(ReturnValue::NotPossible)?;
        self.stack_merge_depot_space(actor, obj, to, flags)?;
        // `CheckWeight(newCreature, Obj, Count)`; the carrier's own objects weigh nothing more.
        if let Some(carrier) = self.stack_place_carrier(to)
            && !self.player_has_capacity(carrier, obj, u32::from(count), flags)
        {
            return Err(ReturnValue::NotEnoughCapacity);
        }
        let whole = count >= self.items.get(obj).map_or(0, |i| i.count);
        if whole {
            self.stack_take_out(obj, from)?;
            self.merge_detached_stack_counts(target, count);
        } else {
            self.merge_partial_stack_counts(obj, target, count);
            self.stack_announce_amount(obj, from);
        }
        self.stack_announce_amount(target, to);
        if whole {
            self.stack_notify_taken_out(obj, from, to);
            self.items.remove(obj);
        } else {
            self.stack_notify_carrier(from);
        }
        self.stack_notify_carrier(to);
        Ok(())
    }

    /// `CheckDepotSpace(CreatureID, Obj, DestCon, 0)` (`operate.cc:646-672`, called from
    /// `Merge` at `:1507`): a merge adds no depot object, but a depot already over its limit
    /// (e.g. after premium lapses) still refuses objects coming from outside it.
    fn stack_merge_depot_space(
        &self,
        actor: Option<CreatureId>,
        obj: ItemId,
        to: Place,
        flags: CylinderFlags,
    ) -> Result<(), ReturnValue> {
        let Place::Container(dest) = to else {
            return Ok(());
        };
        if actor.is_none() || flags.contains(CylinderFlags::NO_LIMIT) {
            return Ok(());
        }
        let Some((holder, _)) = self.depot_space_holder(dest, actor) else {
            return Ok(());
        };
        let source_holder = match self.items.get(obj).and_then(|i| i.parent) {
            Some(Cylinder::Container { item_id: c, .. }) => {
                self.depot_space_holder(c, actor).map(|(h, _)| h)
            }
            _ => None,
        };
        if source_holder == Some(holder) {
            return Ok(());
        }
        self.check_depot_space(dest, 0, actor)
    }

    /// `::Move(CreatureID, Obj, Con, Count)` for what a merge left over, or for a part
    /// that had no stack to join: a stack of its own in `dest`.
    fn stack_move_rest_772(
        &mut self,
        actor: Option<CreatureId>,
        obj: ItemId,
        count: u16,
        dest: Place,
        flags: CylinderFlags,
    ) -> Result<ItemId, ReturnValue> {
        let from = Place::of(self.items.get(obj).and_then(|i| i.parent))
            .ok_or(ReturnValue::NotPossible)?;
        match dest {
            Place::Container(c) => {
                self.hydrate_container_if_needed(c);
                self.container_query_add(
                    c,
                    crate::cylinder::INDEX_WHEREEVER,
                    obj,
                    u32::from(count),
                    flags,
                    actor,
                )?;
            }
            Place::Slot(cid, slot) => {
                // `CheckInventoryDestination`: an occupied body slot has no room, but whether
                // the object belongs there at all comes first.
                if self.get_player_inventory_item(cid, slot).is_some() {
                    return Err(self.taken_slot_refusal(cid, obj, slot));
                }
                match self.player_query_add(cid, slot, obj, u32::from(count), flags) {
                    Err(ReturnValue::NeedExchange) => return Err(ReturnValue::NotEnoughRoom),
                    other => other?,
                }
            }
            Place::Tile(_) => return Err(ReturnValue::NotPossible),
        }
        if count >= self.items.get(obj).map_or(0, |i| i.count) {
            self.move_whole_object_772(obj, from, dest)?;
            return Ok(obj);
        }
        let part = self.split_stack_part(obj, count)?;
        if let Err(rv) = self.put_object_772(part, dest) {
            self.unsplit_stack_part(obj, part, count);
            return Err(rv);
        }
        self.stack_announce_amount(obj, from);
        self.stack_notify_carrier(from);
        self.notify_put_object_772(part, from, dest);
        Ok(part)
    }

    /// The end of `::Move` for a whole object between body slots and containers: it is
    /// announced as gone, then at its new place, and only then does `NotifyCreature` send
    /// the player data to the old and to the new carrier. The caller has checked the move.
    pub(crate) fn move_whole_object_772(
        &mut self,
        obj: ItemId,
        from: Place,
        dest: Place,
    ) -> Result<(), ReturnValue> {
        self.stack_take_out(obj, from)?;
        self.put_object_772(obj, dest)?;
        self.stack_notify_taken_out(obj, from, dest);
        self.notify_put_object_772(obj, from, dest);
        Ok(())
    }

    /// `MoveObject(Obj, Con)`, `AnnounceChangedObject(Obj, 1)` and `NotifyTrades(Obj)`.
    fn put_object_772(&mut self, item_id: ItemId, dest: Place) -> Result<(), ReturnValue> {
        match dest {
            Place::Container(c) => self.container_add_thing_quiet(c, 0, item_id)?,
            Place::Slot(cid, slot) => {
                self.internal_add_item_to_inventory_slot(cid, slot, item_id)?;
                self.send_player_inventory_slot(cid, slot, Some(item_id));
            }
            Place::Tile(_) => return Err(ReturnValue::NotPossible),
        }
        self.notify_trades(item_id);
        Ok(())
    }

    /// `NotifyCreature` for the new carrier after [`Self::put_object_772`].
    fn notify_put_object_772(&mut self, item_id: ItemId, from: Place, dest: Place) {
        match dest {
            Place::Slot(cid, slot) => self.player_post_add_notification(
                cid,
                item_id,
                slot,
                crate::cylinder::CylinderLink::Owner,
                from.as_parent(),
            ),
            _ => self.stack_notify_carrier(dest),
        }
        self.start_decay(item_id);
    }

    /// `AnnounceChangedObject(Obj, 2)` and `NotifyTrades(Obj)` for a new amount.
    fn stack_announce_amount(&mut self, item_id: ItemId, place: Place) {
        match place {
            Place::Tile(pos) => {
                let (tvp_stack_pos, cip_stack_pos) = self.item_stack_pos_pair(pos, item_id);
                self.broadcast_tile_item_update(pos, item_id, tvp_stack_pos, cip_stack_pos);
            }
            Place::Container(c) => {
                self.refresh_container_chain(c);
                if let Some(slot) = self.get_thing_index_in_container(c, item_id) {
                    self.announce_container_content_changed(
                        c,
                        ContainerContentChange::Update { slot: slot as u16 },
                    );
                }
            }
            Place::Slot(cid, slot) => {
                self.send_player_inventory_slot(cid, slot, Some(item_id));
                self.notify_trades(item_id);
            }
        }
    }

    /// `AnnounceChangedObject(Obj, 0)` and `NotifyTrades(Obj)`: the object leaves its
    /// place. It stays alive, without a parent, for the caller to place or delete.
    fn stack_take_out(&mut self, item_id: ItemId, place: Place) -> Result<(), ReturnValue> {
        match place {
            Place::Tile(pos) => self.detach_item_from_tile(pos, item_id)?,
            Place::Container(c) => self.container_detach_item_quiet(c, item_id)?,
            Place::Slot(cid, slot) => {
                self.internal_remove_item_from_inventory_slot(cid, slot, item_id)?;
                self.send_player_inventory_slot(cid, slot, None);
            }
        }
        self.notify_trades(item_id);
        Ok(())
    }

    /// `NotifyCreature(oldCreature, ...)` after [`Self::stack_take_out`].
    fn stack_notify_taken_out(&mut self, item_id: ItemId, from: Place, to: Place) {
        match from {
            Place::Slot(cid, slot) => self.player_post_remove_notification(
                cid,
                item_id,
                slot,
                crate::cylinder::CylinderLink::Owner,
                to.as_parent(),
            ),
            _ => self.stack_notify_carrier(from),
        }
    }

    /// `NotifyCreature` for a place whose stack changed its amount: the carrier's weight
    /// and player data.
    fn stack_notify_carrier(&mut self, place: Place) {
        match place {
            Place::Tile(_) => {}
            Place::Container(c) => self.notify_container_owner_carry_weight(c),
            Place::Slot(cid, _) => {
                self.recompute_player_inventory_weight(cid);
                self.send_player_stats(cid);
            }
        }
    }

    fn stack_place_carrier(&self, place: Place) -> Option<CreatureId> {
        match place {
            Place::Tile(_) => None,
            Place::Container(c) => self.get_container_owner(c),
            Place::Slot(cid, _) => Some(cid),
        }
    }

    /// Part of a carried stack (in a hand or a container) onto the map. Onto the same
    /// type it is a `Merge` (the source is announced first, then the stack on the map);
    /// otherwise the part is laid down and announced before the remainder.
    pub(crate) fn move_stack_part_to_tile(
        &mut self,
        item_id: ItemId,
        count: u16,
        to_pos: Position,
        flags: CylinderFlags,
    ) -> Result<ItemId, ReturnValue> {
        let from = Place::of(self.items.get(item_id).and_then(|i| i.parent))
            .ok_or(ReturnValue::NotPossible)?;
        if let Some(merge_id) = self.stack_merge_target_on_tile(item_id, to_pos, count, flags) {
            self.merge_partial_stack_counts(item_id, merge_id, count);
            self.stack_announce_amount(item_id, from);
            self.stack_announce_amount(merge_id, Place::Tile(to_pos));
            self.stack_notify_carrier(from);
            return Ok(merge_id);
        }
        let part_id = self.split_stack_part(item_id, count)?;
        if let Err(rv) = self.internal_add_item_to_tile(to_pos, part_id, flags) {
            self.unsplit_stack_part(item_id, part_id, count);
            return Err(rv);
        }
        self.stack_announce_amount(item_id, from);
        self.stack_notify_carrier(from);
        Ok(part_id)
    }

    /// The stack on `pos` that `::Move` merges a carried stack into: the top object, when
    /// it is the same type and has room for `count` more.
    pub(crate) fn stack_merge_target_on_tile(
        &self,
        item_id: ItemId,
        pos: Position,
        count: u16,
        flags: CylinderFlags,
    ) -> Option<ItemId> {
        if flags.contains(CylinderFlags::NO_MERGE)
            || flags.contains(CylinderFlags::IGNORE_AUTO_STACK)
        {
            return None;
        }
        self.tile_merge_target(item_id, pos, count)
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
