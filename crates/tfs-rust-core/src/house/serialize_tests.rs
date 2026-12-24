use super::*;
use crate::item::Item;
use crate::item::blob::write_item_blob;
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

    let tiles = decode_tile_store_blob(&blob).expect("decode");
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

    assert!(load_tile_store_into_world(&mut world2, &rows).is_empty());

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

    assert!(load_tile_store_into_world(&mut world, &rows).is_empty());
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
    let mut loss = HouseItemLoss::default();
    let placed = place_loaded_item(
        &mut world,
        pos,
        LoadedHouseItem {
            server_id: ItemTypeId(open),
            item: loaded,
            children: Vec::new(),
        },
        &mut loss,
    );
    assert!(placed.is_none());
    assert!(loss.is_empty(), "a door belongs to the map");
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

    assert!(load_tile_store_into_world(&mut world2, &rows).is_empty());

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

const BAG: u16 = 1987;
const GOLD: u16 = 2148;
const LIT_TORCH: u16 = 2051;
const BURNT_TORCH: u16 = 2052;
const CHEST: u16 = 1740;
const CHAIR: u16 = 1650;

/// House world with a moveable bag, stackable gold, a decaying lit torch and a fixed chest.
fn furnished_house_world(house_id: u32, pos: Position) -> crate::game_world::GameWorld {
    use std::sync::Arc;
    let mut world = house_tile_world(house_id, pos, CHAIR);
    let mut db = (*world.items_db).clone();
    let mut bag = ItemType {
        server_id: BAG,
        group: ItemType::GROUP_CONTAINER,
        ..Default::default()
    };
    bag.flags |= 1 << 6; // moveable
    bag.xml_attributes
        .insert("containersize".into(), "8".into());
    let mut chest = ItemType {
        server_id: CHEST,
        group: ItemType::GROUP_CONTAINER,
        ..Default::default()
    };
    chest
        .xml_attributes
        .insert("containersize".into(), "8".into());
    let mut gold = ItemType {
        server_id: GOLD,
        ..Default::default()
    };
    gold.flags |= (1 << 6) | (1 << 7); // moveable + stackable
    let mut torch = ItemType {
        server_id: LIT_TORCH,
        decay_time: 600,
        decay_to: i32::from(BURNT_TORCH),
        ..Default::default()
    };
    torch.flags |= 1 << 6;
    let mut burnt = ItemType {
        server_id: BURNT_TORCH,
        ..Default::default()
    };
    burnt.flags |= 1 << 6;
    for it in [bag, chest, gold, torch, burnt] {
        db.items.insert(ItemTypeId(it.server_id), it);
    }
    world.items_db = Arc::new(db);
    world
}

fn new_container(world: &mut crate::game_world::GameWorld, type_id: u16) -> ItemId {
    let iid = world.items.insert(Item::new_single(type_id));
    let cap = world.container_capacity(ItemTypeId(type_id));
    world
        .container_registry
        .register(crate::container::Container::new(iid, cap));
    iid
}

fn tile_item_ids(world: &crate::game_world::GameWorld, pos: Position) -> Vec<ItemId> {
    let body = world.map.get_tile(pos).expect("tile").body();
    body.down_items()
        .iter()
        .chain(body.top_items().iter())
        .copied()
        .collect()
}

fn tile_types(world: &crate::game_world::GameWorld, pos: Position) -> Vec<u16> {
    tile_item_ids(world, pos)
        .into_iter()
        .filter_map(|id| world.items.get(id).map(|i| i.item_type.get()))
        .collect()
}

fn container_items(world: &crate::game_world::GameWorld, id: ItemId) -> Vec<ItemId> {
    world
        .container_registry
        .get(id)
        .map_or_default(|c| c.items.clone())
}

/// Nested saved objects go only into their container (`map.c` `LoadObjects`), and their
/// expiry runs after a restart.
#[test]
fn nested_house_items_reload_only_inside_their_containers() {
    use crate::cylinder::{Cylinder, CylinderFlags};

    let pos = Position::new(70, 70, 7);
    let mut world = furnished_house_world(5, pos);
    let bag = new_container(&mut world, BAG);
    let inner = new_container(&mut world, BAG);
    let gold = world.items.insert(Item::new(GOLD, 5));
    let torch = world.items.insert(Item::new_single(LIT_TORCH));
    add_child_to_container(&mut world, inner, torch);
    add_child_to_container(&mut world, bag, inner);
    add_child_to_container(&mut world, bag, gold);
    world
        .internal_add_item_to_tile(pos, bag, CylinderFlags::NO_LIMIT)
        .expect("bag on house tile");
    world.start_decay(torch);

    let rows = encode_house_tile_store(&world);

    let mut world2 = furnished_house_world(5, pos);
    assert!(load_tile_store_into_world(&mut world2, &rows).is_empty());

    let on_tile = tile_item_ids(&world2, pos);
    assert_eq!(
        tile_types(&world2, pos),
        vec![BAG],
        "only the bag is on the tile"
    );
    let bag2 = on_tile[0];
    let contents = container_items(&world2, bag2);
    let types: Vec<u16> = contents
        .iter()
        .filter_map(|&id| world2.items.get(id).map(|i| i.item_type.get()))
        .collect();
    assert_eq!(types, vec![GOLD, BAG], "bag keeps its order");
    let (gold2, inner2) = (contents[0], contents[1]);
    assert_eq!(world2.items.get(gold2).expect("gold").count, 5);
    for child in [gold2, inner2] {
        assert!(matches!(
            world2.items.get(child).and_then(|i| i.parent),
            Some(Cylinder::Container { item_id, .. }) if item_id == bag2
        ));
    }
    assert_eq!(
        world2
            .container_registry
            .get(inner2)
            .and_then(|c| c.parent_container),
        Some(bag2)
    );
    let inner_contents = container_items(&world2, inner2);
    assert_eq!(inner_contents.len(), 1);
    let torch2 = inner_contents[0];
    assert!(matches!(
        world2.items.get(torch2).and_then(|i| i.parent),
        Some(Cylinder::Container { item_id, .. }) if item_id == inner2
    ));
    assert_eq!(
        world2.items.get(torch2).expect("torch").decaying(),
        crate::item::attributes::DecayState::True
    );
    assert!(
        world2
            .decay
            .remaining_ms(torch2, world2.decay_clock_now())
            .is_some(),
        "nested torch must be scheduled to burn out"
    );
}

/// A saved house takes nothing from the map file (`map.c` `PatchSector`): an item taken
/// off a house tile stays gone, and a fixed chest the owner emptied stays empty.
#[test]
fn taken_map_item_does_not_return_after_house_save() {
    use crate::cylinder::CylinderFlags;

    let pos = Position::new(80, 80, 7);
    let chest_pos = Position::new(81, 80, 7);
    let mapper_world = |house_id| {
        let mut w = furnished_house_world(house_id, pos);
        let chest_tile = w.map.get_tile(pos).expect("tile").clone();
        w.map.insert_tile(chest_pos, chest_tile);
        if let Some(rec) = w.houses.records.get_mut(&house_id) {
            rec.tiles.push(chest_pos);
        }
        let chair = w.items.insert(Item::new_single(CHAIR));
        w.internal_add_item_to_tile(pos, chair, CylinderFlags::NO_LIMIT)
            .expect("map chair");
        let chest = new_container(&mut w, CHEST);
        let coin = w.items.insert(Item::new(GOLD, 3));
        add_child_to_container(&mut w, chest, coin);
        w.internal_add_item_to_tile(chest_pos, chest, CylinderFlags::NO_LIMIT)
            .expect("map chest");
        (w, chair, chest)
    };

    let (mut world, chair, chest) = mapper_world(6);
    world
        .internal_remove_item_from_tile(pos, chair, u16::MAX)
        .expect("take chair");
    world.delete_item_tree(chair);
    let coin = container_items(&world, chest)[0];
    if let Some(c) = world.container_registry.get_mut(chest) {
        c.items.clear();
    }
    world.delete_item_tree(coin);

    let rows = encode_house_tile_store(&world);
    assert_eq!(rows.len(), 1, "an emptied house still saves its marker row");
    assert!(rows[0].data.is_empty());

    let (mut world2, _, chest2) = mapper_world(6);
    assert!(load_tile_store_into_world(&mut world2, &rows).is_empty());
    assert!(tile_types(&world2, pos).is_empty(), "the chair stays taken");
    assert_eq!(
        tile_types(&world2, chest_pos),
        vec![CHEST],
        "fixed chest stays"
    );
    assert!(
        container_items(&world2, chest2).is_empty(),
        "the coin stays taken"
    );
}

/// A fresh database (no rows for a house) keeps the mapper's furniture, also when other
/// houses have been saved.
#[test]
fn unsaved_house_keeps_mapper_items() {
    use crate::cylinder::CylinderFlags;

    let pos = Position::new(90, 90, 7);
    let mut world = furnished_house_world(7, pos);
    let chair = world.items.insert(Item::new_single(CHAIR));
    world
        .internal_add_item_to_tile(pos, chair, CylinderFlags::NO_LIMIT)
        .expect("map chair");

    assert!(load_tile_store_into_world(&mut world, &[]).is_empty());
    assert_eq!(tile_types(&world, pos), vec![CHAIR]);

    world.houses.ensure_houses([8]);
    assert!(load_tile_store_into_world(&mut world, &[TileStoreRow::new(8, Vec::new())]).is_empty());
    assert_eq!(
        tile_types(&world, pos),
        vec![CHAIR],
        "house 8's save is not house 7's"
    );
}

/// A decaying object saves the time it has left, not its starting duration (`map.c`
/// `SaveObjects`: `CronInfo(Obj, false)`), on the field and inside a container.
#[test]
fn house_save_keeps_remaining_expire_time() {
    use crate::cylinder::CylinderFlags;
    use crate::formulas::DecayClockModel;
    use std::sync::Arc;

    const LIT_CANDELABRUM: u16 = 2912;
    const USED_CANDELABRUM: u16 = 2913;
    let with_candelabrum = |mut world: crate::game_world::GameWorld| {
        world.mechanics.profile.decay_clock = DecayClockModel::RoundNumber;
        let mut db = (*world.items_db).clone();
        let mut lit = ItemType {
            server_id: LIT_CANDELABRUM,
            decay_time: 3000,
            decay_to: i32::from(USED_CANDELABRUM),
            ..Default::default()
        };
        lit.flags |= 1 << 6;
        let mut used = ItemType {
            server_id: USED_CANDELABRUM,
            ..Default::default()
        };
        used.flags |= 1 << 6;
        for it in [lit, used] {
            db.items.insert(ItemTypeId(it.server_id), it);
        }
        world.items_db = Arc::new(db);
        world
    };

    let pos = Position::new(95, 95, 7);
    let mut world = with_candelabrum(furnished_house_world(9, pos));
    world.clock.round_nr = 100;
    let bag = new_container(&mut world, BAG);
    let nested = world.items.insert(Item::new_single(LIT_CANDELABRUM));
    add_child_to_container(&mut world, bag, nested);
    world
        .internal_add_item_to_tile(pos, bag, CylinderFlags::NO_LIMIT)
        .expect("bag on house tile");
    let on_field = world.items.insert(Item::new_single(LIT_CANDELABRUM));
    world
        .internal_add_item_to_tile(pos, on_field, CylinderFlags::NO_LIMIT)
        .expect("candelabrum on house tile");
    world.start_decay(nested);
    world.start_decay(on_field);

    // 1000 seconds burn before the save: 2000 of 3000 are left.
    world.clock.round_nr += 1000;
    let rows = encode_house_tile_store(&world);

    let mut world2 = with_candelabrum(furnished_house_world(9, pos));
    world2.clock.round_nr = 5000;
    assert!(load_tile_store_into_world(&mut world2, &rows).is_empty());

    let mut candelabra: Vec<ItemId> = tile_item_ids(&world2, pos)
        .into_iter()
        .filter(|&id| {
            world2
                .items
                .get(id)
                .is_some_and(|i| i.item_type.get() == LIT_CANDELABRUM)
        })
        .collect();
    let bag2 = tile_item_ids(&world2, pos)
        .into_iter()
        .find(|&id| {
            world2
                .items
                .get(id)
                .is_some_and(|i| i.item_type.get() == BAG)
        })
        .expect("bag reloaded");
    candelabra.extend(container_items(&world2, bag2));
    assert_eq!(candelabra.len(), 2, "both candelabra reload");
    for id in candelabra {
        assert_eq!(
            world2.item_decay_remaining_ms(id),
            Some(2_000_000),
            "the time left survives the restart"
        );
    }
}

/// A house with a bag of two gold stacks, a chair, and a chest of the map that holds a torch.
fn house_with_things(pos: Position) -> crate::game_world::GameWorld {
    use crate::cylinder::CylinderFlags;
    let mut world = furnished_house_world(9, pos);
    let chest = new_container(&mut world, CHEST);
    let bag = new_container(&mut world, BAG);
    let chair = world.items.insert(Item::new_single(CHAIR));
    for id in [chest, chair, bag] {
        world
            .internal_add_item_to_tile(pos, id, CylinderFlags::NO_LIMIT)
            .expect("place");
    }
    for (parent, kind, count) in [(bag, GOLD, 5), (bag, GOLD, 7), (chest, BURNT_TORCH, 1)] {
        let child = world.items.insert(Item::new(kind, count));
        add_child_to_container(&mut world, parent, child);
    }
    world
}

fn forget_types(world: &mut crate::game_world::GameWorld, types: &[u16]) {
    let mut db = (*world.items_db).clone();
    for &id in types {
        db.items.remove(&ItemTypeId(id));
    }
    world.items_db = std::sync::Arc::new(db);
}

#[test]
fn a_house_that_fits_loses_nothing() {
    let pos = Position::new(70, 70, 7);
    let rows = encode_house_tile_store(&house_with_things(pos));
    let mut again = furnished_house_world(9, pos);
    let chest = new_container(&mut again, CHEST);
    again
        .internal_add_item_to_tile(pos, chest, crate::cylinder::CylinderFlags::NO_LIMIT)
        .expect("the map's chest");
    assert!(load_tile_store_into_world(&mut again, &rows).is_empty());
    assert_eq!(container_items(&again, chest).len(), 1);
    // And the next save writes the same again.
    let sizes = |rows: &[TileStoreRow]| rows.iter().map(|r| r.data.len()).collect::<Vec<_>>();
    assert_eq!(sizes(&encode_house_tile_store(&again)), sizes(&rows));
}

/// A bag these rules do not have: it and its contents are counted, and the rest of the field
/// is still read. It used to take the whole field with it.
#[test]
fn an_unknown_bag_is_counted_and_spares_its_neighbours() {
    let pos = Position::new(70, 70, 7);
    let rows = encode_house_tile_store(&house_with_things(pos));
    let mut other = furnished_house_world(9, pos);
    forget_types(&mut other, &[BAG]);
    let loss = load_tile_store_into_world(&mut other, &rows);
    // The chest is the map's, but this map has none, so its torch has no place either.
    let expected = [(BAG, 1), (GOLD, 2), (BURNT_TORCH, 1)].into();
    assert_eq!((loss.items, loss.unreadable_rows), (expected, 0));
    assert_eq!(loss.houses, [9].into());
    assert!(tile_types(&other, pos).contains(&CHAIR));
}

#[test]
fn an_unknown_item_inside_a_known_bag_is_counted() {
    let pos = Position::new(70, 70, 7);
    let rows = encode_house_tile_store(&house_with_things(pos));
    let mut other = furnished_house_world(9, pos);
    forget_types(&mut other, &[GOLD, CHEST]);
    let loss = load_tile_store_into_world(&mut other, &rows);
    let expected = [(GOLD, 2), (BURNT_TORCH, 1), (CHEST, 1)].into();
    assert_eq!(loss.items, expected);
    assert!(tile_types(&other, pos).contains(&BAG));
}

/// Another map: the field is not part of a house, or does not exist. What lies there would be
/// missing from the next save.
#[test]
fn things_on_a_field_that_is_no_house_here_are_counted() {
    let pos = Position::new(70, 70, 7);
    let rows = encode_house_tile_store(&house_with_things(pos));
    for ground in [true, false] {
        let mut other = furnished_house_world(9, Position::new(90, 90, 7));
        if ground {
            crate::test_world::support::ensure_walkable_tile(&mut other.map, pos, ItemTypeId(102));
        }
        let loss = load_tile_store_into_world(&mut other, &rows);
        let expected = [(BAG, 1), (GOLD, 2), (CHAIR, 1), (BURNT_TORCH, 1)].into();
        assert_eq!(loss.items, expected, "a field there: {ground}");
    }
}

#[test]
fn a_damaged_row_is_counted() {
    let pos = Position::new(70, 70, 7);
    let mut rows = encode_house_tile_store(&house_with_things(pos));
    let half = rows[0].data.len() / 2;
    rows[0].data.truncate(half);
    let loss = load_tile_store_into_world(&mut furnished_house_world(9, pos), &rows);
    assert_eq!((loss.unreadable_rows, loss.total()), (1, 1));
    assert_eq!(loss.houses, [9].into());
}
