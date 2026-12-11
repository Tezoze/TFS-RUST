use super::*;
use crate::item::Item;
use std::collections::HashMap;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::PropWriteStream;
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::otb::ItemType;

#[test]
fn tile_blob_roundtrip_nested_container() {
    // Manually encode x,y,z,count + bag (container) containing a gold coin.
    let bag = 1987u16;
    let gold = 2148u16;
    let db = {
        let mut items = HashMap::new();
        let mut bag_ty = ItemType {
            server_id: bag,
            group: ItemType::GROUP_CONTAINER,
            ..Default::default()
        };
        bag_ty.flags |= 1 << 6;
        let mut gold_ty = ItemType {
            server_id: gold,
            ..Default::default()
        };
        gold_ty.flags |= (1 << 6) | (1 << 7); // moveable + stackable
        items.insert(bag, bag_ty);
        items.insert(gold, gold_ty);
        ItemDatabase {
            items: tfs_rust_content::items::key_by_item_type_id(items),
            client_to_server: HashMap::new(),
        }
    };

    let mut inner = PropWriteStream::new();
    inner.write_u16(gold);
    let gold_item = Item::new(gold, 5);
    for b in write_item_blob(&gold_item, &db) {
        inner.write_u8(b);
    }
    inner.write_u8(0);
    let inner_bytes = inner.finish();

    let mut w = PropWriteStream::new();
    w.write_u16(100);
    w.write_u16(200);
    w.write_u8(7);
    w.write_u32(1);
    w.write_u16(bag);
    for b in write_item_blob(&Item::new_single(bag), &db) {
        w.write_u8(b);
    }
    w.write_u8(AttrType::ContainerItems as u8);
    w.write_u32(1);
    for b in inner_bytes {
        w.write_u8(b);
    }
    w.write_u8(0);
    let blob = w.finish();

    let tiles = decode_tile_store_blob(&blob, &db).expect("decode");
    assert_eq!(tiles.len(), 1);
    assert_eq!(tiles[0].0, Position::new(100, 200, 7));
    assert_eq!(tiles[0].1.len(), 1);
    assert_eq!(tiles[0].1[0].server_id, ItemTypeId(bag));
    assert_eq!(tiles[0].1[0].children.len(), 1);
    assert_eq!(tiles[0].1[0].children[0].server_id, ItemTypeId(gold));
    assert_eq!(tiles[0].1[0].children[0].item.count, 5);
}

fn door_item_type(server_id: ItemTypeId) -> ItemType {
    ItemType {
        server_id: server_id.get(),
        type_tag: tfs_rust_content::items::ITEM_TYPE_DOOR,
        // Not moveable — stationary house door.
        ..Default::default()
    }
}

fn world_with_doors(closed: u16, open: u16) -> crate::game_world::GameWorld {
    use std::sync::Arc;
    let mut world = crate::test_support::minimal_world();
    let mut db = (*world.items_db).clone();
    db.items
        .insert(ItemTypeId(closed), door_item_type(ItemTypeId(closed)));
    db.items
        .insert(ItemTypeId(open), door_item_type(ItemTypeId(open)));
    world.items_db = Arc::new(db);
    world
}

#[test]
fn open_door_tile_store_transforms_closed_map_door() {
    use crate::cylinder::CylinderFlags;
    use crate::item::attributes::ItemAttributes;
    use crate::tile::{HouseTile, Tile, TileBody};
    use tfs_rust_common::enums::ZoneType;

    let closed = 1219u16;
    let open = 1220u16;
    let mut world = world_with_doors(closed, open);
    let pos = Position::new(50, 50, 7);

    world.map.insert_tile(
        pos,
        Tile::House(HouseTile {
            inner: TileBody {
                flags: 0,
                zone: ZoneType::Protection,
                ..TileBody::new()
            },
            house_id: 1,
        }),
    );
    world.houses.ensure_houses([1]);
    if let Some(rec) = world.houses.records.get_mut(&1) {
        rec.tiles.push(pos);
    }

    // OTBM-style closed door with house door id.
    let mut closed_item = Item::new_single(closed);
    let mut attrs = ItemAttributes::default();
    attrs.set_door_id(3);
    closed_item.attributes = Some(Box::new(attrs));
    let door_iid = world.items.insert(closed_item);
    world
        .internal_add_item_to_tile(pos, door_iid, CylinderFlags::NO_LIMIT)
        .expect("place closed door");
    world.houses.attach_door(1, 3, door_iid);

    // Simulate save after player opened the door (type transform keeps door_id).
    world.change_item_type(door_iid, ItemTypeId(open));
    assert_eq!(
        world.items.get(door_iid).unwrap().item_type,
        ItemTypeId(open)
    );

    let rows = encode_house_tile_store(&world);
    assert_eq!(rows.len(), 1);

    // Restart: map again has closed door; tile_store has open type.
    let mut world2 = world_with_doors(closed, open);
    world2.map.insert_tile(
        pos,
        Tile::House(HouseTile {
            inner: TileBody {
                flags: 0,
                zone: ZoneType::Protection,
                ..TileBody::new()
            },
            house_id: 1,
        }),
    );
    world2.houses.ensure_houses([1]);
    if let Some(rec) = world2.houses.records.get_mut(&1) {
        rec.tiles.push(pos);
    }
    let mut closed_item = Item::new_single(closed);
    let mut attrs = ItemAttributes::default();
    attrs.set_door_id(3);
    closed_item.attributes = Some(Box::new(attrs));
    let door_iid = world2.items.insert(closed_item);
    world2
        .internal_add_item_to_tile(pos, door_iid, CylinderFlags::NO_LIMIT)
        .expect("place closed door");

    load_tile_store_into_world(&mut world2, &rows);

    let tile = world2.map.get_tile(pos).expect("tile");
    let body = tile.body();
    let door_ids: Vec<_> = body
        .down_items()
        .iter()
        .chain(body.top_items().iter())
        .copied()
        .filter(|&id| {
            world2.items.get(id).is_some_and(|i| {
                i.item_type == ItemTypeId(closed) || i.item_type == ItemTypeId(open)
            })
        })
        .collect();
    assert_eq!(
        door_ids.len(),
        1,
        "must not spawn a second door under the open one"
    );
    let only = world2.items.get(door_ids[0]).unwrap();
    assert_eq!(only.item_type, ItemTypeId(open));
    assert_eq!(item_door_id(only), 3);
}

#[test]
fn old_passthrough_save_does_not_become_closed_door() {
    use crate::cylinder::CylinderFlags;
    use crate::tile::{HouseTile, Tile, TileBody};
    use tfs_rust_common::enums::ZoneType;

    // Pre-cutover server id 1638 is client passthrough 2338. Catalog id 1638 is a closed door.
    let passthrough = 2338u16;
    let old_save = 1638u16;
    let mut world = world_with_doors(passthrough, old_save);
    let pos = Position::new(50, 50, 7);
    world.map.insert_tile(
        pos,
        Tile::House(HouseTile {
            inner: TileBody {
                flags: 0,
                zone: ZoneType::Protection,
                ..TileBody::new()
            },
            house_id: 1,
        }),
    );
    let iid = world.items.insert(Item::new_single(passthrough));
    world
        .internal_add_item_to_tile(pos, iid, CylinderFlags::NO_LIMIT)
        .expect("place passthrough");

    let mut saved = world_with_doors(passthrough, old_save);
    saved.map.insert_tile(
        pos,
        Tile::House(HouseTile {
            inner: TileBody {
                flags: 0,
                zone: ZoneType::Protection,
                ..TileBody::new()
            },
            house_id: 1,
        }),
    );
    saved.houses.ensure_houses([1]);
    if let Some(rec) = saved.houses.records.get_mut(&1) {
        rec.tiles.push(pos);
    }
    let saved_id = saved.items.insert(Item::new_single(old_save));
    saved
        .internal_add_item_to_tile(pos, saved_id, CylinderFlags::NO_LIMIT)
        .expect("place saved id");
    let rows = encode_house_tile_store(&saved);

    load_tile_store_into_world(&mut world, &rows);
    let tile = world.map.get_tile(pos).expect("tile");
    let types: Vec<u16> = tile
        .body()
        .down_items()
        .iter()
        .chain(tile.body().top_items().iter())
        .filter_map(|&id| world.items.get(id).map(|item| item.item_type.get()))
        .collect();
    assert_eq!(types, vec![passthrough]);
}

#[test]
fn stationary_door_without_map_match_is_discarded() {
    use crate::item::attributes::ItemAttributes;
    use crate::tile::{HouseTile, Tile, TileBody};
    use tfs_rust_common::enums::ZoneType;

    let closed = 1219u16;
    let open = 1220u16;
    let mut world = world_with_doors(closed, open);
    let pos = Position::new(60, 60, 7);
    world.map.insert_tile(
        pos,
        Tile::House(HouseTile {
            inner: TileBody {
                flags: 0,
                zone: ZoneType::Protection,
                ..TileBody::new()
            },
            house_id: 2,
        }),
    );

    let mut loaded = Item::new_single(open);
    let mut attrs = ItemAttributes::default();
    attrs.set_door_id(1);
    loaded.attributes = Some(Box::new(attrs));
    let placed = place_loaded_item(
        &mut world,
        pos,
        LoadedHouseItem {
            server_id: ItemTypeId(open),
            item: loaded,
            children: Vec::new(),
        },
    );
    assert!(placed.is_none());
    let tile = world.map.get_tile(pos).unwrap();
    assert!(tile.body().down_items().is_empty());
    assert!(tile.body().top_items().is_empty());
}

fn chair_type(server_id: ItemTypeId) -> ItemType {
    let mut it = ItemType {
        server_id: server_id.get(),
        ..Default::default()
    };
    it.flags |= 1 << 6; // FLAG_MOVEABLE — stock house chairs
    it
}

fn house_tile_world(house_id: u32, pos: Position, chair: u16) -> crate::game_world::GameWorld {
    use crate::tile::{HouseTile, Tile, TileBody};
    use std::sync::Arc;
    use tfs_rust_common::enums::ZoneType;

    let mut world = crate::test_support::minimal_world();
    let mut db = (*world.items_db).clone();
    db.items
        .insert(ItemTypeId(chair), chair_type(ItemTypeId(chair)));
    world.items_db = Arc::new(db);
    world.map.insert_tile(
        pos,
        Tile::House(HouseTile {
            inner: TileBody {
                flags: 0,
                zone: ZoneType::Protection,
                ..TileBody::new()
            },
            house_id,
        }),
    );
    world.houses.ensure_houses([house_id]);
    if let Some(rec) = world.houses.records.get_mut(&house_id) {
        rec.tiles.push(pos);
    }
    world
}

/// OTBM stock chair + `tile_store` chair must not stack on restart (TVP `cleanHouseItems`).
#[test]
fn moveable_chair_tile_store_does_not_stack_on_otbm() {
    use crate::cylinder::CylinderFlags;

    let chair = 1650u16;
    let pos = Position::new(55, 55, 7);
    let mut world = house_tile_world(3, pos, chair);
    let iid = world.items.insert(Item::new_single(chair));
    world
        .internal_add_item_to_tile(pos, iid, CylinderFlags::NO_LIMIT)
        .expect("otbm chair");

    let rows = encode_house_tile_store(&world);
    assert_eq!(rows.len(), 1);

    let mut world2 = house_tile_world(3, pos, chair);
    let iid2 = world2.items.insert(Item::new_single(chair));
    world2
        .internal_add_item_to_tile(pos, iid2, CylinderFlags::NO_LIMIT)
        .expect("otbm chair again");

    load_tile_store_into_world(&mut world2, &rows);

    let tile = world2.map.get_tile(pos).expect("tile");
    let body = tile.body();
    let chairs: Vec<_> = body
        .down_items()
        .iter()
        .chain(body.top_items().iter())
        .copied()
        .filter(|&id| {
            world2
                .items
                .get(id)
                .is_some_and(|i| i.item_type == ItemTypeId(chair))
        })
        .collect();
    assert_eq!(chairs.len(), 1, "OTBM chair must be replaced, not stacked");
}
