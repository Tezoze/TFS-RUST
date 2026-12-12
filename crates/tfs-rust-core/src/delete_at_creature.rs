//! 7.72 `DeleteAtCreature` (`operate.cc:2739-2761`): take objects of one type from a
//! creature, one `GetInventoryObject` at a time. A partial stack is a `Change(AMOUNT)`,
//! anything else a `Delete`; each one sends its own update and player data.

use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::inventory::{PLAYER_INVENTORY_SLOT_FIRST, PLAYER_INVENTORY_SLOT_LAST};
use crate::player::inventory::util::{InventoryItemRef, ItemCylinder};
use tfs_rust_common::ItemTypeId;

impl GameWorld {
    /// Remove `amount` of `item_type` (`sub_type` -1 = any) from player `cid`. `false` when
    /// the player runs out first (7.72 throws `ERROR`; the caller checked the count).
    pub(crate) fn delete_at_creature(
        &mut self,
        cid: CreatureId,
        item_type: ItemTypeId,
        mut amount: u32,
        sub_type: i32,
    ) -> bool {
        self.hydrate_player_equipment_containers(cid);
        let cumulative = self
            .items_db
            .items
            .get(&item_type)
            .is_some_and(|t| t.stackable());
        while amount > 0 {
            let Some(entry) = self.inventory_object(cid, item_type, sub_type) else {
                return false;
            };
            let count = self
                .items
                .get(entry.item_id)
                .map_or(0, |i| u32::from(i.count.max(1)));
            // A cumulative object loses `min(AMOUNT, Amount)`; any other object goes
            // whole, one per pass (`Delete(Obj, -1)`).
            let take = if cumulative { count.min(amount) } else { 1 };
            if self.remove_inventory_item_count(cid, entry, take) == 0 {
                return false;
            }
            amount = amount.saturating_sub(take);
        }
        true
    }

    /// `GetInventoryObject` (`info.c:437-454`): first the contents of every body container
    /// in slot order, depth-first, then the body slot objects themselves.
    fn inventory_object(
        &self,
        cid: CreatureId,
        item_type: ItemTypeId,
        sub_type: i32,
    ) -> Option<InventoryItemRef> {
        let slots = self.creatures.player(cid)?.equipment_slots;
        let slot_items = (PLAYER_INVENTORY_SLOT_FIRST..=PLAYER_INVENTORY_SLOT_LAST)
            .filter_map(|slot| Some((slot, slots[usize::from(slot - 1)]?)));
        slot_items
            .clone()
            .filter(|&(_, iid)| self.container_registry.get(iid).is_some())
            .find_map(|(_, iid)| self.row_object(iid, item_type, sub_type))
            .or_else(|| {
                slot_items
                    .filter(|&(_, iid)| self.item_count_for_type(iid, item_type, sub_type) > 0)
                    .map(|(slot, iid)| InventoryItemRef {
                        item_id: iid,
                        cylinder: ItemCylinder::Inventory { slot },
                    })
                    .next()
            })
    }

    /// `GetRowObject(.., Recurse=true)` (`info.c:414-426`): each nested container is
    /// searched before the container itself and the objects after it.
    fn row_object(
        &self,
        container: ItemId,
        item_type: ItemTypeId,
        sub_type: i32,
    ) -> Option<InventoryItemRef> {
        let children = &self.container_registry.get(container)?.items;
        children.iter().find_map(|&child| {
            self.container_registry
                .get(child)
                .and_then(|_| self.row_object(child, item_type, sub_type))
                .or_else(|| {
                    (self.item_count_for_type(child, item_type, sub_type) > 0).then_some(
                        InventoryItemRef {
                            item_id: child,
                            cylinder: ItemCylinder::Container {
                                parent_container: container,
                            },
                        },
                    )
                })
        })
    }
}
