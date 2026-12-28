//! 7.72 `CreateAtCreature` (`operate.cc:2679-2736`): give a creature a new object.
//! Too heavy goes to the floor at once; otherwise the first empty body slot that takes
//! it (slots 1 to 10 in order), then the first body container, then the floor.

use crate::creature::CreatureKind;
use crate::cylinder::{CylinderFlags, CylinderLink};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::player::inventory::notifications::NotificationParent;
use crate::return_value::ReturnValue;
use tfs_rust_common::ItemTypeId;

/// Body slots in `INVENTORY_FIRST..=INVENTORY_LAST` order.
const BODY_SLOTS: std::ops::RangeInclusive<u8> = 1..=10;

impl GameWorld {
    /// Create `count` of `item_type` at player `cid` as `CreateAtCreature` does.
    ///
    /// Objects with a movement event (`MOVEMENTEVENT`) try the body containers first,
    /// everything else the empty body slots first; the other pass runs second.
    pub(crate) fn create_at_creature(
        &mut self,
        cid: CreatureId,
        item_type: ItemTypeId,
        count: u16,
    ) -> Option<ItemId> {
        self.creatures.get(cid)?;
        if !self.client_has_item(item_type) {
            return None;
        }
        let item = match self.items_db.items.get(&item_type) {
            Some(it) => Item::from_item_type(it, count),
            None => Item::new(item_type, count),
        };
        let iid = self.items.insert(item);
        match self.place_at_creature(cid, iid, true) {
            Some(placed) => Some(placed),
            None => {
                self.items.remove(iid);
                None
            }
        }
    }

    /// Put the detached item `iid` on player `cid` the way `CreateAtCreature` places a new
    /// object: too heavy or not takeable goes to the floor, otherwise the first empty body
    /// slot that takes it (body containers first for `MOVEMENTEVENT` objects), then the
    /// first body container, then the floor. With `floor` false nothing goes to the floor:
    /// `None` and the item stays detached (Lua `addItem` without `canDropOnMap`).
    pub(crate) fn place_at_creature(
        &mut self,
        cid: CreatureId,
        iid: ItemId,
        floor: bool,
    ) -> Option<ItemId> {
        let pos = self.creatures.get(cid).map(|k| k.position())?;
        let (item_type, amount) = self
            .items
            .get(iid)
            .map(|i| (i.item_type, u32::from(i.count.max(1))))?;

        // `CheckWeight(CreatureID, Type, Value, 0)` first (`operate.cc:2700-2704`, `:840-880`):
        // an object without `TAKE` or one over the carry limit goes straight to the floor.
        let takeable = self
            .items_db
            .items
            .get(&item_type)
            .is_some_and(|it| it.pickupable());
        if takeable && self.player_has_capacity(cid, iid, amount, CylinderFlags::NONE) {
            let slots = match self.creatures.get(cid) {
                Some(CreatureKind::Player(p)) => p.equipment_slots,
                _ => [None; 11],
            };
            if let Some(joined) = self.autostack_at_creature(cid, &slots, iid) {
                return Some(joined);
            }
            let mut containers_first = self.item_has_movement_event(item_type);
            for _ in 0..2 {
                let placed = if containers_first {
                    self.create_in_body_container(&slots, iid)
                } else {
                    self.create_in_empty_body_slot(cid, &slots, iid, amount)
                };
                match placed {
                    Placed::Done => return Some(iid),
                    Placed::TooHeavy => break,
                    Placed::NotYet => containers_first = !containers_first,
                }
            }
        }
        if !floor {
            return None;
        }
        self.internal_add_item_to_tile(pos, iid, CylinderFlags::NO_LIMIT)
            .ok()
    }

    /// 8.60 auto-stacking (`container_autostack_any_slot`; TibiaWiki `Updates/8.60` rev
    /// 320953: "Items will automatically stack (food and money from npcs, creature products
    /// skinned)"): a new stackable object first fills the stacks of its kind in the body
    /// slots, then in the body containers and the containers inside them. `Some` with the
    /// last stack it joined when nothing is left over (the new object is dropped); `None`
    /// leaves the rest to the 7.72 placement.
    fn autostack_at_creature(
        &mut self,
        cid: CreatureId,
        slots: &[Option<ItemId>; 11],
        iid: ItemId,
    ) -> Option<ItemId> {
        if !self.mechanics.profile.container_autostack_any_slot {
            return None;
        }
        let item_type = self.items.get(iid)?.item_type;
        if !self.items_db.items.get(&item_type)?.stackable() {
            return None;
        }
        // Stacks with room, in the order they are filled: body slots, then containers
        // breadth first.
        let mut targets: Vec<(Option<u8>, Option<ItemId>, ItemId)> = Vec::new();
        let mut queue: Vec<ItemId> = Vec::new();
        for slot in BODY_SLOTS {
            let Some(body) = slots[usize::from(slot - 1)] else {
                continue;
            };
            if self.items_stack_mergeable(iid, body) {
                targets.push((Some(slot), None, body));
            } else if self
                .items
                .get(body)
                .is_some_and(|b| self.items_db.is_container(b.item_type))
            {
                queue.push(body);
            }
        }
        let mut next = 0;
        while next < queue.len() && queue.len() < 64 {
            let container = queue[next];
            next += 1;
            self.hydrate_container_if_needed(container);
            let inside = self
                .container_registry
                .get(container)
                .map_or_else(Vec::new, |c| c.items.clone());
            for child in inside {
                if self.items_stack_mergeable(iid, child) {
                    targets.push((None, Some(container), child));
                } else if self
                    .items
                    .get(child)
                    .is_some_and(|c| self.items_db.is_container(c.item_type))
                {
                    queue.push(child);
                }
            }
        }
        let mut joined = None;
        for (slot, container, target) in targets {
            let left = self.items.get(iid).map_or(0, |i| i.count);
            let part = left.min(self.stack_merge_room(target));
            if part == 0 {
                continue;
            }
            self.merge_detached_stack_counts(target, part);
            if let Some(item) = self.items.get_mut(iid) {
                item.count -= part;
            }
            match (slot, container) {
                (Some(slot), _) => self.broadcast_player_inventory_slot(cid, slot, Some(target)),
                (None, Some(container)) => self.notify_container_stack_merge(container, target),
                (None, None) => {}
            }
            joined = Some(target);
            if part == left {
                break;
            }
        }
        joined?;
        self.recompute_player_inventory_weight(cid);
        self.send_player_stats(cid);
        if self.items.get(iid).is_some_and(|i| i.count == 0) {
            self.items.remove(iid);
            return joined;
        }
        None
    }

    /// 7.72 `MOVEMENTEVENT` (objects.srv): in the 7.72 item set these are the rings
    /// that transform on equip / de-equip (`moveuse.dat` movement rules), which the
    /// item data carries as `transformequipto` / `transformdeequipto`.
    pub(crate) fn item_has_movement_event(&self, item_type: ItemTypeId) -> bool {
        self.items_db.items.get(&item_type).is_some_and(|it| {
            it.xml_attributes.contains_key("transformequipto")
                || it.xml_attributes.contains_key("transformdeequipto")
        })
    }

    /// The slot pass: the first empty body slot that takes the object.
    fn create_in_empty_body_slot(
        &mut self,
        cid: CreatureId,
        slots: &[Option<ItemId>; 11],
        iid: ItemId,
        amount: u32,
    ) -> Placed {
        for slot in BODY_SLOTS {
            if slots[usize::from(slot - 1)].is_some() {
                continue;
            }
            match self.player_query_add(cid, slot, iid, amount, CylinderFlags::NONE) {
                Ok(()) => {
                    if self
                        .internal_add_item_to_inventory_slot(cid, slot, iid)
                        .is_ok()
                    {
                        // 7.72 `Create` into a body slot sends the slot, then the
                        // player data for the new weight, once.
                        self.recompute_player_inventory_weight(cid);
                        self.broadcast_player_inventory_slot(cid, slot, Some(iid));
                        self.player_post_add_notification_with(
                            cid,
                            iid,
                            slot,
                            CylinderLink::Owner,
                            NotificationParent::None,
                            false,
                        );
                        // `ChangeObject` of a new object puts it on the cron (`CronExpire`).
                        self.start_decay(iid);
                        return Placed::Done;
                    }
                }
                Err(ReturnValue::NotEnoughCapacity) => return Placed::TooHeavy,
                _ => {}
            }
        }
        Placed::NotYet
    }

    /// The container pass: the first body container that takes the object.
    fn create_in_body_container(&mut self, slots: &[Option<ItemId>; 11], iid: ItemId) -> Placed {
        for slot in BODY_SLOTS {
            let Some(body) = slots[usize::from(slot - 1)] else {
                continue;
            };
            let is_container = self
                .items
                .get(body)
                .is_some_and(|b| self.items_db.is_container(b.item_type));
            if is_container {
                self.hydrate_container_if_needed(body);
                if self.container_add_thing(body, 0, iid).is_ok() {
                    return Placed::Done;
                }
            }
        }
        Placed::NotYet
    }
}

/// Outcome of one `CreateAtCreature` pass.
enum Placed {
    Done,
    TooHeavy,
    NotYet,
}
