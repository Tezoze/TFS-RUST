//! Delete an item and everything inside it: close the windows on it, drop its decay,
//! its container registry entry and its `world.items` slot.
//!
//! 772 reference: `Delete` (`operate.cc:1685-1740`) calls `CloseContainer(Obj, true)` on
//! a container, which closes every open window on the container or on anything it holds
//! (`operate.cc:1057-1105`, `IsHeldByContainer`), then deletes each content object with
//! `DeleteObject` (`map.cc:1898`). Before this, a deleted corpse or bag kept its registry
//! entry for good and a window open on the corpse itself stayed open.

use crate::game_world::GameWorld;
use crate::ids::ItemId;

impl GameWorld {
    /// Remove `root` and its whole subtree from the world. The caller has already taken
    /// `root` out of its tile, container or inventory slot.
    pub(crate) fn delete_item_tree(&mut self, root: ItemId) {
        let mut stack = vec![root];
        let mut order = Vec::new();
        while let Some(id) = stack.pop() {
            order.push(id);
            if let Some(c) = self.container_registry.get(id) {
                stack.extend(c.items.iter().copied());
            }
        }
        // Outer containers first: `CloseContainer` closes nested windows as well.
        for &id in &order {
            if self.container_registry.get(id).is_some() {
                self.auto_close_all_containers_for_item(id);
            }
        }
        for id in order.into_iter().rev() {
            let _ = self.container_registry.remove(id);
            self.cancel_item_decay(id);
            self.items.remove(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use tfs_rust_common::Position;

    use crate::container::Container;
    use crate::cylinder::CylinderFlags;
    use crate::item::Item;
    use crate::test_world::support::{
        beat_driven_test_world, ensure_walkable_tile, insert_player, test_player,
    };

    /// A corpse holding a bag disappears from its tile: both registry entries, all three
    /// items and the window a player had open on the corpse go with it.
    #[test]
    fn deleting_a_corpse_frees_its_tree_and_closes_its_window() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, tfs_rust_common::ItemTypeId(150));
        let looter = insert_player(
            &mut world,
            test_player("Looter", Position::new(101, 100, 7)),
        );
        let baseline_items = world.items.len();
        let baseline_containers = world.container_registry.registered_container_ids().count();

        let corpse = world.items.insert(Item::new_single(1987));
        let bag = world.items.insert(Item::new_single(1987));
        let coin = world.items.insert(Item::new_single(2148));
        let mut bag_c = Container::new(bag, 8);
        bag_c.items.push(coin);
        bag_c.parent_container = Some(corpse);
        world.container_registry.register(bag_c);
        let mut corpse_c = Container::new(corpse, 8);
        corpse_c.items.push(bag);
        world.container_registry.register(corpse_c);
        world
            .internal_add_item_to_tile(pos, corpse, CylinderFlags::NO_LIMIT)
            .expect("place corpse");
        world
            .container_registry
            .add_container(looter, corpse, None, 0)
            .expect("open corpse");

        world
            .internal_remove_item_from_tile(pos, corpse, u16::MAX)
            .expect("remove corpse");

        assert_eq!(
            world.items.len(),
            baseline_items,
            "corpse, bag and coin freed"
        );
        assert_eq!(
            world.container_registry.registered_container_ids().count(),
            baseline_containers,
            "corpse and bag registry entries freed"
        );
        assert_eq!(
            world.container_registry.open_container_entries(looter),
            Vec::new(),
            "the looter's corpse window is closed"
        );
    }

    /// A second window on the same container keeps the player listed as a viewer, so a
    /// later delete still finds and closes it.
    #[test]
    fn closing_one_of_two_windows_keeps_the_viewer() {
        let mut world = beat_driven_test_world();
        let player = insert_player(
            &mut world,
            test_player("Viewer", Position::new(100, 100, 7)),
        );
        let bag = world.items.insert(Item::new_single(1987));
        world.container_registry.register(Container::new(bag, 8));
        let reg = &mut world.container_registry;
        let first = reg.add_container(player, bag, None, 0).expect("open");
        let second = reg.add_container(player, bag, None, 0).expect("open again");
        assert_ne!(first, second);
        reg.close_container_for_player(player, first);
        assert!(reg.get(bag).is_some_and(|c| c.is_viewer(player)));
        let (_, closed) = reg.remove(bag);
        assert_eq!(closed, vec![(player, second)]);
    }
}
