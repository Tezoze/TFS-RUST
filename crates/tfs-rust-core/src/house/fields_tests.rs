use std::sync::Arc;

use tfs_rust_common::{ItemTypeId, PlayerGuid, Position};
use tfs_rust_content::otb::ItemType;

use super::{house_clean_fields, house_field_owner, house_saved_fields};
use crate::cylinder::CylinderFlags;
use crate::game_world::GameWorld;
use crate::ids::ItemId;
use crate::item::Item;
use crate::test_support::{insert_player, minimal_world, test_player};
use crate::tile::flags::{HOOKEAST, HOOKSOUTH};
use crate::tile::{HouseTile, Tile, TileBody};

const PICTURE: u16 = 1852;
const ROOM_A: Position = Position { x: 50, y: 51, z: 7 };
const ROOM_B: Position = Position { x: 51, y: 51, z: 7 };
/// `HOOKSOUTH` wall north of the house: hangs into (49..51, 51).
const SOUTH_HOOK: Position = Position { x: 50, y: 50, z: 7 };
/// `HOOKEAST` wall west of the house: hangs into (50, 50..52).
const EAST_HOOK: Position = Position { x: 49, y: 51, z: 7 };
/// A wall next to the house without a hook.
const PLAIN_WALL: Position = Position { x: 51, y: 50, z: 7 };

fn house_tile(house_id: u32) -> Tile {
    Tile::House(HouseTile {
        inner: TileBody::new(),
        house_id,
    })
}

fn wall(flags: u32) -> Tile {
    Tile::Normal(TileBody {
        flags,
        ..TileBody::new()
    })
}

/// House 1 (two fields, town 1) owned by guid 10, a south-hook wall north of it, an
/// east-hook wall west of it and a plain wall, plus a takeable picture type.
fn hooked_house_world() -> GameWorld {
    let mut world = minimal_world();
    let mut db = (*world.items_db).clone();
    db.items.insert(
        ItemTypeId(PICTURE),
        ItemType {
            server_id: PICTURE,
            flags: (1 << 5) | (1 << 6), // pickupable + moveable
            ..ItemType::default()
        },
    );
    world.items_db = Arc::new(db);
    for pos in [ROOM_A, ROOM_B] {
        world.map.insert_tile(pos, house_tile(1));
        world.houses.attach_tile(1, pos);
    }
    world.map.insert_tile(SOUTH_HOOK, wall(HOOKSOUTH));
    world.map.insert_tile(EAST_HOOK, wall(HOOKEAST));
    world.map.insert_tile(PLAIN_WALL, wall(0));
    if let Some(rec) = world.houses.records.get_mut(&1) {
        rec.town_id = 1;
    }
    world.houses.set_owner(1, PlayerGuid::new(10));
    world
}

fn put_picture(world: &mut GameWorld, pos: Position) -> ItemId {
    let id = world.items.insert(Item::new_single(PICTURE));
    world
        .internal_add_item_to_tile(pos, id, CylinderFlags::NO_LIMIT)
        .expect("picture on field");
    id
}

fn pictures_on(world: &GameWorld, pos: Position) -> usize {
    let body = world.map.get_tile(pos).expect("tile").body();
    body.down_items()
        .iter()
        .chain(body.top_items().iter())
        .filter(|&&id| {
            world
                .items
                .get(id)
                .is_some_and(|i| i.item_type == ItemTypeId(PICTURE))
        })
        .count()
}

/// `CleanHouse` (`houses.c:758-765`): house fields plus the hooked walls that hang into
/// them, in floor, x, y order; a wall without a hook is not part of the house.
#[test]
fn clean_fields_add_hooked_walls_in_corpus_order() {
    let world = hooked_house_world();
    assert_eq!(
        house_clean_fields(&world, 1),
        vec![EAST_HOOK, SOUTH_HOOK, ROOM_A, ROOM_B]
    );
}

/// `CleanHouse` → `CleanField` goes field by field, each object moved to the front of
/// the depot locker: the first field's object ends at the bottom. A picture on the
/// south-hook wall goes to the depot with the rest.
#[test]
fn eviction_moves_hooked_wall_items_to_depot_in_field_order() {
    let mut world = hooked_house_world();
    world.mechanics.profile.depot_locker_structure =
        crate::formulas::DepotLockerStructure::ClassicDepotChest;
    let mut owner = test_player("Owner", Position::new(60, 60, 7));
    owner.guid = PlayerGuid::new(10);
    let owner = insert_player(&mut world, owner);
    world.player_by_guid.insert(PlayerGuid::new(10), owner);
    // Placed against field order, so the stored tile order cannot pass for it.
    let in_room_b = put_picture(&mut world, ROOM_B);
    let on_south_hook = put_picture(&mut world, SOUTH_HOOK);
    let on_east_hook = put_picture(&mut world, EAST_HOOK);
    let on_plain_wall = put_picture(&mut world, PLAIN_WALL);

    world.house_set_owner(1, PlayerGuid::new(0), 1_000);

    assert_eq!(pictures_on(&world, SOUTH_HOOK), 0);
    assert_eq!(pictures_on(&world, EAST_HOOK), 0);
    assert_eq!(pictures_on(&world, PLAIN_WALL), 1, "not a house field");
    let locker = world.player_get_depot_locker(owner, 1).expect("locker");
    let order: Vec<ItemId> = world
        .container_registry
        .get(locker)
        .map_or_default(|c| c.items.clone())
        .into_iter()
        .filter(|&id| id == in_room_b || id == on_south_hook || id == on_east_hook)
        .collect();
    assert_eq!(order, vec![in_room_b, on_south_hook, on_east_hook]);
    assert!(
        !order.contains(&on_plain_wall),
        "the plain wall keeps its item"
    );
}

/// `PatchSector` (`map.c:1763-1767`): a hooked wall is a house field, loaded only from
/// the house save. The saved picture comes back once, not next to the map file's copy.
#[test]
fn hooked_wall_item_survives_save_and_reload_once() {
    let mut world = hooked_house_world();
    put_picture(&mut world, SOUTH_HOOK);
    let rows = crate::house::encode_house_tile_store(&world);

    let mut world2 = hooked_house_world();
    put_picture(&mut world2, SOUTH_HOOK);
    assert!(world2.load_house_tile_store(&rows).is_empty());
    assert_eq!(pictures_on(&world2, SOUTH_HOOK), 1);

    // The picture taken off before the save stays gone after the reload.
    let world3 = hooked_house_world();
    let rows = crate::house::encode_house_tile_store(&world3);
    let mut world4 = hooked_house_world();
    put_picture(&mut world4, SOUTH_HOOK);
    assert!(world4.load_house_tile_store(&rows).is_empty());
    assert_eq!(pictures_on(&world4, SOUTH_HOOK), 0);
}

/// `CleanHouseField` (`houses.c:1203-1216`) gives a hook wall to the field due south
/// first, so a wall between two houses is saved by one house only.
#[test]
fn hook_wall_between_houses_is_saved_by_one() {
    let mut world = hooked_house_world();
    // House 2 right under the south-hook wall; house 1 keeps (51,51) to its south-east.
    world.map.insert_tile(ROOM_A, house_tile(2));
    if let Some(rec) = world.houses.records.get_mut(&1) {
        rec.tiles.retain(|&p| p != ROOM_A);
    }
    world.houses.attach_tile(2, ROOM_A);
    assert_eq!(house_field_owner(&world, SOUTH_HOOK), Some(2));
    assert!(house_saved_fields(&world, 2).contains(&SOUTH_HOOK));
    assert!(!house_saved_fields(&world, 1).contains(&SOUTH_HOOK));
    // Either eviction cleans it (`CleanHouse` checks all three fields).
    assert!(house_clean_fields(&world, 1).contains(&SOUTH_HOOK));
}
