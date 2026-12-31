//! Free a departing player's item trees (inventory, depot chests, virtual lockers,
//! inbox) when the body leaves the world.
//!
//! Login inserts every inventory and depot row into `world.items` and registers their
//! containers (`player/inventory/load.rs`). Before this, `remove_creature` closed the
//! player's windows but left those trees, their container registry entries and their
//! decay entries behind, so every login leaked memory and decay work (audit H3).
//!
//! 772 reference: `TPlayer::~TPlayer` deletes the inventory and depot objects after
//! copying them to the player pool (`crplayer.cc` `SavePlayerData` / `FreePlayerPoolSlot`).
//! Callers must have built the save snapshot before the body is removed.

use std::collections::HashSet;

use crate::creature::CreatureKind;
use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};

impl GameWorld {
    /// Remove every item owned by player `cid` from `items`, the container registry and
    /// decay. Roots that somehow sit on a map tile are left alone.
    pub(crate) fn release_player_item_trees(&mut self, cid: CreatureId) -> usize {
        let roots: Vec<ItemId> = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p
                .equipment_slots
                .iter()
                .flatten()
                .copied()
                .chain(p.depot_lockers.values().copied())
                .chain(p.depot_chests.values().copied())
                .chain(p.inbox_root)
                .chain(p.store_inbox_root)
                .collect(),
            _ => return 0,
        };

        let mut seen: HashSet<ItemId> = HashSet::new();
        let mut stack: Vec<ItemId> = Vec::new();
        for root in roots {
            let on_map = self
                .items
                .get(root)
                .is_some_and(|i| matches!(i.parent, Some(Cylinder::Tile { .. })));
            if on_map {
                tracing::warn!(?cid, ?root, "player item root is on the map; not freed");
                continue;
            }
            stack.push(root);
        }

        let mut freed = 0usize;
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            let (container, _closed) = self.container_registry.remove(id);
            if let Some(c) = container {
                stack.extend(c.items.iter().copied());
            }
            self.cancel_item_decay(id);
            if self.items.remove(id).is_some() {
                freed += 1;
            }
        }
        freed
    }
}

#[cfg(test)]
mod tests {
    use tfs_rust_common::Position;

    use crate::container::Container;
    use crate::item::Item;
    use crate::test_world::support::{
        beat_driven_test_world, ensure_walkable_tile, insert_player, test_player,
    };

    #[test]
    fn logout_frees_inventory_and_depot_trees() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, tfs_rust_common::ItemTypeId(150));
        let baseline_items = world.items.len();
        let baseline_containers = world.container_registry.registered_container_ids().count();

        let cid = insert_player(&mut world, test_player("Leaver", pos));
        // Backpack with one coin in the bag slot, plus a depot chest with one item.
        let bag = world.items.insert(Item::new_single(1987));
        let coin = world.items.insert(Item::new_single(2148));
        let mut bag_c = Container::new(bag, 8);
        bag_c.items.push(coin);
        world.container_registry.register(bag_c);
        let chest = world.items.insert(Item::new_single(2594));
        let stored = world.items.insert(Item::new_single(2148));
        let mut chest_c = Container::new(chest, 30);
        chest_c.items.push(stored);
        world.container_registry.register(chest_c);
        if let Some(p) = world.creatures.player_mut(cid) {
            p.equipment_slots[3] = Some(bag);
            p.depot_chests.insert(1, chest);
        }

        world.remove_creature(cid);

        assert_eq!(
            world.items.len(),
            baseline_items,
            "item trees must be freed"
        );
        assert_eq!(
            world.container_registry.registered_container_ids().count(),
            baseline_containers,
            "container registry entries must be freed"
        );
    }
}
