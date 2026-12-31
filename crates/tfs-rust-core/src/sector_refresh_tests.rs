use super::*;
use crate::cylinder::CylinderFlags;
use crate::item::Item;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_world_with_synthetic_ground_data, insert_monster,
    insert_player, synthetic_ground_type_for_waypoints, test_player,
};
use crate::tile::flags as tile_flags;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;

const CHEST: ItemTypeId = ItemTypeId(2472);
const BAG: ItemTypeId = ItemTypeId(2853);
const DOCUMENT: u16 = 2834;
const GOLD: u16 = 3031;
const MOUNTAIN: u16 = 1112;

/// A beat world with the data pack's 7.72 item types (chest, coins, mountain, ...).
fn world() -> GameWorld {
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let mut world =
        beat_driven_world_with_synthetic_ground_data(&data, Some(TEST_SYNTHETIC_GROUND_WP.get()))
            .expect("data-pack world");
    world.seed_parity_rng(42);
    world
}

fn ground_type() -> u16 {
    synthetic_ground_type_for_waypoints(TEST_SYNTHETIC_GROUND_WP.get())
}

/// A walkable field with a ground item instance, like an OTBM field.
fn lay_field(world: &mut GameWorld, pos: Position, refresh: bool) {
    let g = ground_type();
    crate::test_support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(g));
    let gid = world.items.insert(Item::new_single(g));
    if let Some(item) = world.items.get_mut(gid) {
        item.parent = Some(crate::cylinder::Cylinder::Tile { pos });
    }
    let t = world.map.get_tile_mut(pos).expect("tile");
    t.body_mut().ground_item = Some(gid);
    if refresh {
        t.body_mut().flags |= tile_flags::REFRESH;
        world.map.refresh_positions.insert(pos);
    }
}

fn lay_area(world: &mut GameWorld, center: Position, r: i32) {
    for dx in -r..=r {
        for dy in -r..=r {
            let p = Position::new(
                (i32::from(center.x) + dx) as u16,
                (i32::from(center.y) + dy) as u16,
                center.z,
            );
            if world.map.get_tile(p).is_none() {
                lay_field(world, p, false);
            }
        }
    }
}

/// Put an OTBM object on a field the way `Map::from_otbm` does (no events).
fn place_original(world: &mut GameWorld, pos: Position, item: Item) -> ItemId {
    let id = world.items.insert(item);
    if let Some(i) = world.items.get_mut(id) {
        i.parent = Some(crate::cylinder::Cylinder::Tile { pos });
    }
    let it = world
        .items_db
        .items
        .get(&world.items[id].item_type)
        .cloned();
    let body = world.map.get_tile_mut(pos).expect("tile").body_mut();
    if it.as_ref().is_some_and(|t| t.always_on_top()) {
        body.top_items_mut().push(id);
    } else {
        body.down_items_mut().insert(0, id);
    }
    if let Some(it) = it {
        let db = std::sync::Arc::clone(&world.items_db);
        crate::map::apply_item_tile_flags(body, &it, &db);
    }
    id
}

fn stack_types(world: &GameWorld, pos: Position) -> (Vec<u16>, Vec<u16>) {
    let body = world.map.get_tile(pos).expect("tile").body();
    let types = |ids: &[ItemId]| {
        ids.iter()
            .map(|&i| world.items[i].item_type.get())
            .collect()
    };
    (types(body.down_items()), types(body.top_items()))
}

fn drop_on(world: &mut GameWorld, pos: Position, item: Item) -> ItemId {
    let id = world.items.insert(item);
    world
        .internal_add_item_to_tile(pos, id, CylinderFlags::NO_LIMIT)
        .expect("drop")
}

#[test]
fn refresh_restores_dropped_item_away() {
    let mut world = world();
    let pos = Position::new(80, 80, 7);
    lay_field(&mut world, pos, true);
    let junk = drop_on(&mut world, pos, Item::new(GOLD, 5));
    assert!(
        world.map.refresh_snapshots.contains_key(&pos),
        "first change snapshots"
    );
    assert_eq!(world.refresh_map(), 1);
    assert_eq!(stack_types(&world, pos), (vec![], vec![]));
    assert!(world.items.get(junk).is_none());
}

/// The 8.60 map has fields in opposite corners: 18 billion places in the box. Going through all
/// of them took 21 minutes.
#[test]
fn refresh_map_of_a_wide_map_goes_only_to_the_changed_fields() {
    let mut world = world();
    let start = std::time::Instant::now();
    let near = Position::new(80, 80, 7);
    let far = Position::new(33_800, 33_800, 0);
    let watched = Position::new(20_000, 300, 12);
    for pos in [far, watched, near] {
        lay_field(&mut world, pos, true);
        drop_on(&mut world, pos, Item::new(GOLD, 5));
    }
    insert_player(&mut world, test_player("Watcher", watched));

    assert_eq!(world.refresh_map(), 2);
    assert_eq!(stack_types(&world, near), (vec![], vec![]));
    assert_eq!(stack_types(&world, far), (vec![], vec![]));
    assert_eq!(stack_types(&world, watched), (vec![GOLD], vec![]));
    assert!(start.elapsed() < std::time::Duration::from_secs(10));
}

/// `LoadObjects` appends in file order: the stack comes back in its original order, two
/// piles of coins stay two piles, and nothing is merged.
#[test]
fn refresh_keeps_stack_order_and_does_not_merge() {
    let mut world = world();
    let pos = Position::new(80, 80, 7);
    lay_field(&mut world, pos, true);
    place_original(&mut world, pos, Item::new(GOLD, 10));
    place_original(&mut world, pos, Item::new_single(DOCUMENT));
    place_original(&mut world, pos, Item::new(GOLD, 20));
    let before = stack_types(&world, pos);
    let counts_before: Vec<u16> = world
        .map
        .get_tile(pos)
        .unwrap()
        .body()
        .down_items()
        .iter()
        .map(|&i| world.items[i].count)
        .collect();

    drop_on(&mut world, pos, Item::new_single(BAG));
    assert_eq!(world.refresh_map(), 1);
    assert_eq!(stack_types(&world, pos), before);
    let counts_after: Vec<u16> = world
        .map
        .get_tile(pos)
        .unwrap()
        .body()
        .down_items()
        .iter()
        .map(|&i| world.items[i].count)
        .collect();
    assert_eq!(counts_after, counts_before);
    assert_eq!(
        world.refresh_map(),
        1,
        "a second refresh keeps the same order"
    );
    assert_eq!(stack_types(&world, pos), before);
}

/// A startup script gives a chest its number and takes a thing away. A refresh keeps both.
#[test]
fn refresh_keeps_what_the_startup_scripts_did() {
    let mut world = world();
    let (pos, other) = (Position::new(80, 80, 7), Position::new(81, 80, 7));
    lay_field(&mut world, pos, true);
    lay_field(&mut world, other, true);
    let chest = place_original(&mut world, pos, Item::new_single(CHEST));
    let coins = place_original(&mut world, other, Item::new(GOLD, 7));
    world.register_loaded_map_containers();
    world.snapshot_in_place_refresh_tiles();

    world.items[chest].set_action_id(4711);
    world
        .internal_remove_item_from_tile(other, coins, 7)
        .expect("a script takes the coins");
    world.keep_startup_changes();
    drop_on(&mut world, pos, Item::new(GOLD, 5));
    drop_on(&mut world, other, Item::new(GOLD, 5));

    assert_eq!(world.refresh_map(), 2);
    let chest = world.map.get_tile(pos).unwrap().body().down_items()[0];
    assert_eq!(world.items[chest].item_type, CHEST);
    assert_eq!(world.items[chest].action_id(), 4711);
    assert_eq!(stack_types(&world, other), (vec![], vec![]));
}

/// A chest's contents change in place, never through the tile stack. The boot snapshot
/// still has them, so the refresh refills the chest.
#[test]
fn refresh_refills_a_map_container_that_was_only_emptied() {
    let mut world = world();
    let pos = Position::new(80, 80, 7);
    lay_field(&mut world, pos, true);
    let chest = place_original(&mut world, pos, Item::new_single(CHEST));
    let bag = world.items.insert(Item::new_single(BAG));
    let coins = world.items.insert(Item::new(GOLD, 7));
    world.map.loaded_container_contents = vec![(chest, vec![bag]), (bag, vec![coins])];
    world.register_loaded_map_containers();
    world.snapshot_in_place_refresh_tiles();
    assert!(
        world.map.refresh_snapshots.contains_key(&pos),
        "boot snapshot"
    );

    // Take the bag out of the chest: a container change only.
    world
        .container_registry
        .get_mut(chest)
        .unwrap()
        .items
        .clear();
    world.delete_item_tree(bag);

    assert_eq!(world.refresh_map(), 1);
    let new_chest = world.map.get_tile(pos).unwrap().body().down_items()[0];
    assert_eq!(world.items[new_chest].item_type, CHEST);
    let c = world
        .container_registry
        .get(new_chest)
        .expect("chest is a container again");
    assert_eq!(c.items.len(), 1);
    let new_bag = c.items[0];
    assert_eq!(world.items[new_bag].item_type, BAG);
    let b = world
        .container_registry
        .get(new_bag)
        .expect("bag registered");
    assert_eq!(b.parent_container, Some(new_chest));
    assert_eq!(world.items[b.items[0]].count, 7);
    assert_eq!(c.total_item_count, 2);
}

/// Restored objects bring their tile flags back: the chest blocks again.
#[test]
fn refresh_rebuilds_tile_flags_from_the_restored_objects() {
    let mut world = world();
    let pos = Position::new(80, 80, 7);
    lay_field(&mut world, pos, true);
    let chest = place_original(&mut world, pos, Item::new_single(CHEST));
    assert!(world.map.get_tile(pos).unwrap().body().flags & tile_flags::BLOCKSOLID != 0);
    world
        .internal_remove_item_from_tile(pos, chest, 1)
        .expect("take");
    assert_eq!(
        world.map.get_tile(pos).unwrap().body().flags & tile_flags::BLOCKSOLID,
        0
    );
    assert_eq!(world.refresh_map(), 1);
    let f = world.map.get_tile(pos).unwrap().body().flags;
    assert!(f & tile_flags::BLOCKSOLID != 0);
    assert!(f & tile_flags::REFRESH != 0, "map flags stay");
}

/// `RefreshCylinders` walks every column of the sector box, x inner and y outer, starting
/// at the box minimum, one column a call.
#[test]
fn refresh_cylinders_walk_the_whole_box_in_row_order() {
    let mut state = RefreshCylinderState::default();
    let steps: Vec<_> = (0..7).map(|_| state.advance((2, 5), (4, 6))).collect();
    assert_eq!(
        steps,
        vec![(2, 5), (3, 5), (4, 5), (2, 6), (3, 6), (4, 6), (2, 5)]
    );
}

#[test]
fn refresh_cylinders_reach_a_field_only_on_its_column() {
    let mut world = world();
    // Box sectors x 2..=3, y 2..=2; the refresh field is in (3, 2).
    lay_field(&mut world, Position::new(70, 70, 7), false);
    let pos = Position::new(100, 70, 7);
    lay_field(&mut world, pos, true);
    let junk = drop_on(&mut world, pos, Item::new(GOLD, 1));
    assert_eq!(world.refresh_next_cylinder(), 0, "column (2, 2) first");
    assert!(world.items.get(junk).is_some());
    assert_eq!(world.refresh_next_cylinder(), 1, "then column (3, 2)");
    assert!(world.items.get(junk).is_none());
}

/// `RefreshCylinders` (`operate.c`) does `RefreshedCylinders` columns a minute, 8 in the
/// original `map.dat`: the eighth column is reached in the first minute, the ninth in the
/// second.
#[test]
fn refresh_cylinders_do_eight_columns_a_minute() {
    let mut world = world();
    // Box sectors x 2..=10, y 2..=2: nine columns.
    lay_field(&mut world, Position::new(70, 70, 7), false);
    let eighth = Position::new(9 * 32 + 6, 70, 7);
    let ninth = Position::new(10 * 32 + 6, 70, 7);
    lay_field(&mut world, eighth, true);
    lay_field(&mut world, ninth, true);
    let junk8 = drop_on(&mut world, eighth, Item::new(GOLD, 1));
    let junk9 = drop_on(&mut world, ninth, Item::new(GOLD, 1));
    assert_eq!(world.refresh_cylinders(), 1, "columns 2..=9 in minute one");
    assert!(world.items.get(junk8).is_none());
    assert!(world.items.get(junk9).is_some());
    assert_eq!(world.refresh_cylinders(), 1, "column 10, then 2..=8 again");
    assert!(world.items.get(junk9).is_none());
}

#[test]
fn sector_refreshable_floor_rules() {
    let p = |x, y, z| Position::new(x, y, z);
    assert!(!sector_refreshable(2, 2, 7, &[p(80, 80, 7)]));
    assert!(
        !sector_refreshable(2, 2, 3, &[p(80, 80, 6)]),
        "surface sees all surface floors"
    );
    assert!(sector_refreshable(2, 2, 7, &[p(80, 80, 11)]));
    assert!(!sector_refreshable(2, 2, 9, &[p(80, 80, 11)]));
    assert!(
        !sector_refreshable(2, 2, 7, &[p(80, 80, 8)]),
        "z 8 sees z 7 (|7-8| <= 2)"
    );
    assert!(
        sector_refreshable(2, 2, 7, &[p(112, 80, 7)]),
        "dx 32 is outside 31"
    );
}

/// A logged-out body that is still in the world (no connection) stops the refresh.
#[test]
fn a_player_body_without_a_connection_blocks_the_refresh() {
    let mut world = world();
    let pos = Position::new(80, 80, 7);
    lay_field(&mut world, pos, true);
    let junk = drop_on(&mut world, pos, Item::new(GOLD, 1));
    let player_pos = Position::new(85, 80, 7);
    lay_field(&mut world, player_pos, false);
    let pid = insert_player(&mut world, test_player("Body", player_pos));
    world.map.register_creature_role_at(player_pos, pid, true);
    assert!(!world.sessions.creature_to_conn.contains_key(&pid));
    assert_eq!(world.refresh_map(), 0);
    assert!(world.items.get(junk).is_some());
}

/// `RefreshSector` second half: a monster on a field that gets its blocking object back
/// is moved to a free field next to it.
#[test]
fn refresh_moves_a_monster_off_a_restored_blocking_field() {
    let mut world = world();
    let pos = Position::new(80, 80, 7);
    lay_area(&mut world, pos, 2);
    world.map.get_tile_mut(pos).unwrap().body_mut().flags |= tile_flags::REFRESH;
    world.map.refresh_positions.insert(pos);
    let rock = place_original(&mut world, pos, Item::new_single(MOUNTAIN));
    world
        .internal_remove_item_from_tile(pos, rock, 1)
        .expect("remove the rock");
    let mon = insert_monster(&mut world, "Rat", pos, 100);
    assert_eq!(world.refresh_cylinder(2, 2), 1);
    let now = world.creatures.get(mon).expect("monster kept").position();
    assert_ne!(now, pos);
    assert!(now.x.abs_diff(pos.x) <= 1 && now.y.abs_diff(pos.y) <= 1);
    assert_eq!(stack_types(&world, pos).1, vec![MOUNTAIN]);
}

/// No free field within one step: the monster is deleted.
#[test]
fn refresh_deletes_a_boxed_in_monster() {
    let mut world = world();
    let pos = Position::new(80, 80, 7);
    lay_field(&mut world, pos, true);
    let rock = place_original(&mut world, pos, Item::new_single(MOUNTAIN));
    world
        .internal_remove_item_from_tile(pos, rock, 1)
        .expect("remove the rock");
    let mon = insert_monster(&mut world, "Rat", pos, 100);
    world.refresh_cylinder(2, 2);
    assert!(world.creatures.get(mon).is_none());
}

/// `RefreshMap` calls the `map.c` `RefreshSector`, which moves no creature.
#[test]
fn refresh_map_leaves_creatures_where_they_stand() {
    let mut world = world();
    let pos = Position::new(80, 80, 7);
    lay_field(&mut world, pos, true);
    let rock = place_original(&mut world, pos, Item::new_single(MOUNTAIN));
    world
        .internal_remove_item_from_tile(pos, rock, 1)
        .expect("remove the rock");
    let mon = insert_monster(&mut world, "Rat", pos, 100);
    assert_eq!(world.refresh_map(), 1);
    assert_eq!(world.creatures.get(mon).map(|c| c.position()), Some(pos));
}
