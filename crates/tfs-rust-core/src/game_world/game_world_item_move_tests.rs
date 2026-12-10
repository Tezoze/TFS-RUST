use super::*;
use crate::item::Item;
use crate::test_support::{ensure_walkable_tile, minimal_world};
use crate::tile::{Tile, TileBody, flags as tilestate};
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::enums::ZoneType;

fn tile_has(world: &GameWorld, pos: Position, item_id: ItemId) -> bool {
    world.map.get_tile(pos).is_some_and(|t| t.has_item(item_id))
}

/// TFS `Tile::queryDestination` (`tile.cpp` ~740–784): throw onto a hole
/// (`FLOORCHANGE_DOWN`) lands on the floor below, not on the hole.
#[test]
fn throw_onto_hole_drops_item_downstairs() {
    let mut world = minimal_world();
    let from = Position::new(99, 100, 7);
    let hole = Position::new(100, 100, 7);
    let below = Position::new(100, 100, 8);
    ensure_walkable_tile(&mut world.map, from, ItemTypeId(100));
    world.map.insert_tile(
        hole,
        Tile::Normal(TileBody {
            ground: Some(ItemTypeId(100)),
            ground_item: None,
            stacks: None,
            flags: tilestate::FLOORCHANGE_DOWN,
            zone: ZoneType::Normal,
        }),
    );
    ensure_walkable_tile(&mut world.map, below, ItemTypeId(100));

    let gold = world.items.insert(Item::new(2148, 1));
    world
        .internal_add_item_to_tile(from, gold, CylinderFlags::NONE)
        .expect("place gold");
    world
        .internal_move_item(
            None,
            Cylinder::Tile { pos: from },
            Cylinder::Tile { pos: hole },
            gold,
            1,
            CylinderFlags::NONE,
            None,
        )
        .expect("throw onto hole");
    assert!(
        !tile_has(&world, hole, gold),
        "item must not rest on the hole"
    );
    assert!(
        tile_has(&world, below, gold),
        "item must land on the floor below"
    );
}

/// TFS `Tile::queryDestination` (`tile.cpp` ~785–814): throw onto south stairs
/// relocates one floor up, one tile south.
#[test]
fn throw_onto_south_stairs_moves_item_upstairs() {
    let mut world = minimal_world();
    let from = Position::new(100, 99, 8);
    let stairs = Position::new(100, 100, 8);
    let dest = Position::new(100, 101, 7);
    ensure_walkable_tile(&mut world.map, from, ItemTypeId(100));
    world.map.insert_tile(
        stairs,
        Tile::Normal(TileBody {
            ground: Some(ItemTypeId(100)),
            ground_item: None,
            stacks: None,
            flags: tilestate::FLOORCHANGE_SOUTH,
            zone: ZoneType::Normal,
        }),
    );
    ensure_walkable_tile(&mut world.map, dest, ItemTypeId(100));

    let gold = world.items.insert(Item::new(2148, 1));
    world
        .internal_add_item_to_tile(from, gold, CylinderFlags::NONE)
        .expect("place gold");
    world
        .internal_move_item(
            None,
            Cylinder::Tile { pos: from },
            Cylinder::Tile { pos: stairs },
            gold,
            1,
            CylinderFlags::NONE,
            None,
        )
        .expect("throw onto stairs");
    assert!(!tile_has(&world, stairs, gold));
    assert!(tile_has(&world, dest, gold));
}

#[test]
fn add_item_directly_on_hole_also_falls_through() {
    let mut world = minimal_world();
    let hole = Position::new(100, 100, 7);
    let below = Position::new(100, 100, 8);
    world.map.insert_tile(
        hole,
        Tile::Normal(TileBody {
            ground: Some(ItemTypeId(100)),
            ground_item: None,
            stacks: None,
            flags: tilestate::FLOORCHANGE_DOWN,
            zone: ZoneType::Normal,
        }),
    );
    ensure_walkable_tile(&mut world.map, below, ItemTypeId(100));

    let gold = world.items.insert(Item::new(2148, 1));
    world
        .internal_add_item_to_tile(hole, gold, CylinderFlags::NONE)
        .expect("add onto hole");
    assert!(!tile_has(&world, hole, gold));
    assert!(tile_has(&world, below, gold));
}

/// Empty vials store `FLUID_NONE` in `Item::count` (`0`). That is not a stack size —
/// throwing one onto a tile must still `queryRemove`/`Move` the object.
#[test]
fn throw_empty_vial_from_hand_onto_tile() {
    use crate::inventory::InventorySlot;
    use crate::test_support::{insert_player, test_player};
    use tfs_rust_content::otb::ItemType;

    let mut world = minimal_world();
    let from = Position::new(100, 100, 7);
    let to = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, from, ItemTypeId(100));
    ensure_walkable_tile(&mut world.map, to, ItemTypeId(100));
    let cid = insert_player(&mut world, test_player("Thrower", from));
    world.map.register_creature_at(from, cid);

    const VIAL: ItemTypeId = ItemTypeId(2006);
    let mut it = ItemType {
        id: VIAL.get(),
        server_id: VIAL.get(),
        client_id: VIAL.get(),
        group: ItemType::GROUP_FLUID,
        ..ItemType::default()
    };
    it.moveable_override = Some(true);
    it.allow_pickupable = true;
    let mut items = std::collections::HashMap::clone(&world.items_db.items);
    items.insert(VIAL, it);
    let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
    world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
        items,
        client_to_server,
    });

    let mut vial = Item::new(VIAL, 0);
    vial.set_fluid_type(0);
    let vial_id = world.items.insert(vial);
    world
        .internal_add_item_to_inventory_slot(cid, InventorySlot::Left as u8, vial_id)
        .expect("equip empty vial");

    world
        .internal_move_item(
            Some(cid),
            Cylinder::Inventory {
                player_id: cid,
                slot: InventorySlot::Left as u8,
            },
            Cylinder::Tile { pos: to },
            vial_id,
            0,
            CylinderFlags::NONE,
            None,
        )
        .expect("throw empty vial");
    assert!(
        tile_has(&world, to, vial_id),
        "empty vial must land on the destination tile"
    );
    assert_eq!(
        world.items.get(vial_id).map(|i| i.count),
        Some(0),
        "empty subtype must survive the move"
    );
}

fn register_moveable(
    world: &mut GameWorld,
    type_id: ItemTypeId,
    take: bool,
    allow_pickupable: bool,
) {
    use tfs_rust_content::otb::ItemType;
    let mut it = ItemType {
        id: type_id.get(),
        server_id: type_id.get(),
        client_id: type_id.get(),
        flags: if take { 1 << 5 } else { 0 }, // FLAG_PICKUPABLE / TAKE
        allow_pickupable,
        ..ItemType::default()
    };
    it.moveable_override = Some(true);
    let db = std::sync::Arc::make_mut(&mut world.items_db);
    db.items.insert(type_id, it);
}

/// Non-TAKE furniture (`allowpickupable` tables) is `ObjectInRange(2)` only.
/// Message is 772 `OUTOFRANGE`: `"Destination is out of range."` (`sending.cc:297`).
#[test]
fn non_takeable_table_cannot_throw_beyond_two_tiles() {
    use crate::test_support::{insert_player, test_player};

    let mut world = minimal_world();
    const TABLE: ItemTypeId = ItemTypeId(1622);
    register_moveable(&mut world, TABLE, false, true);
    let from = Position::new(100, 100, 7);
    let dest = Position::new(103, 100, 7);
    ensure_walkable_tile(&mut world.map, from, ItemTypeId(100));
    ensure_walkable_tile(&mut world.map, dest, ItemTypeId(100));
    let cid = insert_player(&mut world, test_player("Hauler", from));
    world.map.register_creature_at(from, cid);

    let iid = world.items.insert(Item::new_single(TABLE));
    world
        .internal_add_item_to_tile(from, iid, CylinderFlags::NONE)
        .expect("place table");
    let rv = world.internal_move_item(
        Some(cid),
        Cylinder::Tile { pos: from },
        Cylinder::Tile { pos: dest },
        iid,
        1,
        CylinderFlags::NONE,
        None,
    );
    assert_eq!(rv, Err(ReturnValue::DestinationOutOfReach));
    assert_eq!(
        ReturnValue::DestinationOutOfReach.description(),
        "Destination is out of range."
    );
}

#[test]
fn non_takeable_table_can_throw_two_tiles() {
    use crate::test_support::{insert_player, test_player};

    let mut world = minimal_world();
    const TABLE: ItemTypeId = ItemTypeId(1622);
    register_moveable(&mut world, TABLE, false, true);
    let from = Position::new(100, 100, 7);
    let mid = Position::new(101, 100, 7);
    let dest = Position::new(102, 100, 7);
    ensure_walkable_tile(&mut world.map, from, ItemTypeId(100));
    ensure_walkable_tile(&mut world.map, mid, ItemTypeId(100));
    ensure_walkable_tile(&mut world.map, dest, ItemTypeId(100));
    let cid = insert_player(&mut world, test_player("Hauler", from));
    world.map.register_creature_at(from, cid);

    let iid = world.items.insert(Item::new_single(TABLE));
    world
        .internal_add_item_to_tile(from, iid, CylinderFlags::NONE)
        .expect("place table");
    world
        .internal_move_item(
            Some(cid),
            Cylinder::Tile { pos: from },
            Cylinder::Tile { pos: dest },
            iid,
            1,
            CylinderFlags::NONE,
            None,
        )
        .expect("throw table two tiles");
    assert!(tile_has(&world, dest, iid));
}

/// 772 TAKE objects have no throw-distance cap (`operate.cc:489` only gates `!TAKE`).
#[test]
fn takeable_item_can_throw_beyond_two_tiles() {
    use crate::test_support::{insert_player, test_player};

    let mut world = minimal_world();
    const GOLD: ItemTypeId = ItemTypeId(2148);
    register_moveable(&mut world, GOLD, true, false);
    let from = Position::new(100, 100, 7);
    let dest = Position::new(105, 100, 7);
    for x in 100..=105 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), ItemTypeId(100));
    }
    let cid = insert_player(&mut world, test_player("Thrower", from));
    world.map.register_creature_at(from, cid);

    let iid = world.items.insert(Item::new(GOLD, 1));
    world
        .internal_add_item_to_tile(from, iid, CylinderFlags::NONE)
        .expect("place gold");
    world
        .internal_move_item(
            Some(cid),
            Cylinder::Tile { pos: from },
            Cylinder::Tile { pos: dest },
            iid,
            1,
            CylinderFlags::NONE,
            None,
        )
        .expect("TAKE item has no range-2 cap");
    assert!(tile_has(&world, dest, iid));
}
