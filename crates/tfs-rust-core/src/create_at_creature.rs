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

/// Body slots in `INVENTORY_FIRST..=INVENTORY_LAST` order.
const BODY_SLOTS: std::ops::RangeInclusive<u8> = 1..=10;

impl GameWorld {
    /// Create `count` of `item_type` at player `cid` as `CreateAtCreature` does.
    ///
    /// Objects with a movement event look in containers first; the data pack's food,
    /// runes and arrows have none, so the body-slot pass always runs first here.
    pub(crate) fn create_at_creature(
        &mut self,
        cid: CreatureId,
        item_type: u16,
        count: u16,
    ) -> Option<ItemId> {
        let pos = self.creatures.get(cid).map(|k| k.position())?;
        let item = match self.items_db.items.get(&item_type) {
            Some(it) => Item::from_item_type(it, count),
            None => Item::new(item_type, count),
        };
        let iid = self.items.insert(item);
        let amount = u32::from(count);

        let slots = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.equipment_slots,
            _ => [None; 11],
        };
        let mut too_heavy = false;
        for slot in BODY_SLOTS {
            if slots[usize::from(slot - 1)].is_some() {
                continue;
            }
            match self.player_query_add(cid, slot, iid, amount, CylinderFlags::NONE) {
                ReturnValue::NoError => {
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
                        return Some(iid);
                    }
                }
                ReturnValue::NotEnoughCapacity => {
                    too_heavy = true;
                    break;
                }
                _ => {}
            }
        }
        if !too_heavy {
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
                        return Some(iid);
                    }
                }
            }
        }
        match self.internal_add_item_to_tile(pos, iid, CylinderFlags::NO_LIMIT) {
            Ok(placed) => Some(placed),
            Err(_) => {
                self.items.remove(iid);
                None
            }
        }
    }
}
