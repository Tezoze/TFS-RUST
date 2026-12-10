use crate::item::Item;
use crate::test_support::minimal_world;

/// A chest holding a bag (with a coin) and a book, as `Map::from_otbm` leaves them.
#[test]
fn loaded_map_containers_hold_their_contents_in_slot_order() {
    let mut world = minimal_world();
    let chest = world.items.insert(Item::new_single(1987));
    let bag = world.items.insert(Item::new_single(1987));
    let coin = world.items.insert(Item::new(3031, 7));
    let book = world.items.insert(Item::new_single(2148));
    world.map.loaded_container_contents = vec![(chest, vec![bag, book]), (bag, vec![coin])];

    world.register_loaded_map_containers();

    let c = world
        .container_registry
        .get(chest)
        .expect("chest registered");
    assert_eq!(c.items, vec![bag, book], "first OTBM child is slot 0");
    assert_eq!(c.parent_container, None);
    let b = world.container_registry.get(bag).expect("bag registered");
    assert_eq!(b.items, vec![coin]);
    assert_eq!(b.parent_container, Some(chest));
    assert_eq!(
        c.total_item_count, 3,
        "holding count covers the nested coin"
    );
    assert!(world.map.loaded_container_contents.is_empty());
}
