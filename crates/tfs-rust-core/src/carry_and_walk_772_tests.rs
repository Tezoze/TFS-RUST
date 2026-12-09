//! `GetObjectCreatureID`: an object is carried when its container chain ends in the
//! player's own inventory.

use crate::cylinder::Cylinder;
use crate::item::Item;
use crate::test_support::{insert_player, minimal_world, test_player};
use tfs_rust_common::Position;

#[test]
fn carried_follows_the_container_chain_to_the_inventory() {
    let mut world = minimal_world();
    let cid = insert_player(
        &mut world,
        test_player("Holder", Position::new(100, 100, 7)),
    );
    let other = insert_player(&mut world, test_player("Other", Position::new(102, 100, 7)));

    let bag = world.items.insert(Item::new_single(2853));
    world.items.get_mut(bag).unwrap().parent = Some(Cylinder::Inventory {
        player_id: cid,
        slot: 3,
    });
    let inner = world.items.insert(Item::new_single(2853));
    world.items.get_mut(inner).unwrap().parent = Some(Cylinder::Container {
        item_id: bag,
        index: 0,
    });
    let pick = world.items.insert(Item::new_single(3456));
    world.items.get_mut(pick).unwrap().parent = Some(Cylinder::Container {
        item_id: inner,
        index: 0,
    });
    assert!(world.item_carried_by(cid, pick));
    assert!(!world.item_carried_by(other, pick));

    let on_map = world.items.insert(Item::new_single(3456));
    world.items.get_mut(on_map).unwrap().parent = Some(Cylinder::Tile {
        pos: Position::new(101, 100, 7),
    });
    assert!(!world.item_carried_by(cid, on_map));

    // A bag lying on the map does not make its contents carried.
    world.items.get_mut(bag).unwrap().parent = Some(Cylinder::Tile {
        pos: Position::new(101, 100, 7),
    });
    assert!(!world.item_carried_by(cid, pick));
}
