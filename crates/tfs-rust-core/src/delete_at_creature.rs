//! 7.72 `DeleteAtCreature` (`operate.cc:2739-2761`): take objects of one type from a
//! creature, one `GetInventoryObject` at a time. A partial stack is a `Change(AMOUNT)`,
//! anything else a `Delete`; each one sends its own update and player data.

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player::inventory::util::ItemCylinder;

impl GameWorld {
    /// Remove `amount` of `item_type` (`sub_type` -1 = any) from player `cid`. `false` when
    /// the player runs out first (7.72 throws `ERROR`; the caller checked the count).
    pub(crate) fn delete_at_creature(
        &mut self,
        cid: CreatureId,
        item_type: tfs_rust_common::ItemTypeId,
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
            let entries = self.collect_items_of_type(cid, item_type, sub_type, false);
            // `GetInventoryObject` (`info.cc:458-497`) looks in the body containers
            // first and only then at the body slots themselves.
            let Some(entry) = entries
                .iter()
                .find(|e| matches!(e.cylinder, ItemCylinder::Container { .. }))
                .or_else(|| entries.first())
                .copied()
            else {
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
}
