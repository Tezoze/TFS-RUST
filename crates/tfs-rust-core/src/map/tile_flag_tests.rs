use std::collections::HashMap;
use tfs_rust_common::ItemTypeId;

use slotmap::SlotMap;
use tfs_rust_common::Position;
use tfs_rust_content::items::{ITEM_TYPE_TELEPORT, ItemDatabase};
use tfs_rust_content::otb::ItemType;
use tfs_rust_content::otbm::{MapData, TileData, TileThing};

use crate::ids::ItemId;
use crate::tile::flags;

fn ground_item_type(id: u16) -> ItemType {
    ItemType {
        id,
        server_id: id,
        group: ItemType::GROUP_GROUND,
        ..ItemType::default()
    }
}

fn item_db(entries: Vec<(u16, ItemType)>) -> ItemDatabase {
    ItemDatabase {
        items: entries
            .into_iter()
            .map(|(id, t)| (ItemTypeId(id), t))
            .collect(),
        client_to_server: HashMap::new(),
    }
}

fn empty_meta() -> MapData {
    MapData {
        width: 256,
        height: 256,
        spawn_file: None,
        house_file: None,
        spawn_zones: Vec::new(),
        houses: HashMap::new(),
        towns: HashMap::new(),
        waypoints: HashMap::new(),
    }
}

fn map_from_single_tile(pos: Position, things: Vec<TileThing>, db: &ItemDatabase) -> super::Map {
    let mut items: SlotMap<ItemId, crate::item::Item> = SlotMap::with_key();
    super::Map::from_map_data(
        empty_meta(),
        [TileData {
            position: pos,
            house_id: None,
            tile_flags: 0,
            things,
        }],
        db,
        &mut items,
    )
}

fn map_and_items_from_single_tile(
    pos: Position,
    things: Vec<TileThing>,
    db: &ItemDatabase,
) -> (super::Map, SlotMap<ItemId, crate::item::Item>) {
    let mut items: SlotMap<ItemId, crate::item::Item> = SlotMap::with_key();
    let map = super::Map::from_map_data(
        empty_meta(),
        [TileData {
            position: pos,
            house_id: None,
            tile_flags: 0,
            things,
        }],
        db,
        &mut items,
    );
    (map, items)
}

#[test]
fn otbm_item_node_props_load_attr_text() {
    // OTBM_ITEM props: u16 id + ATTR_TEXT(6) + u16 len + bytes — `item.cpp` ATTR_TEXT.
    const SIGN: ItemTypeId = ItemTypeId(1429);
    let text = b"Depot";
    let mut raw = Vec::new();
    raw.extend_from_slice(&SIGN.get().to_le_bytes());
    raw.push(6); // ATTR_TEXT
    raw.extend_from_slice(&(text.len() as u16).to_le_bytes());
    raw.extend_from_slice(text);

    let db = item_db(vec![(
        SIGN.get(),
        ItemType {
            id: SIGN.get(),
            server_id: SIGN.get(),
            name: "sign".into(),
            allow_dist_read_override: Some(true),
            ..ItemType::default()
        },
    )]);
    let pos = Position::new(100, 100, 7);
    let (map, items) =
        map_and_items_from_single_tile(pos, vec![TileThing::ItemNodeProps(raw)], &db);
    let tile = map.get_tile(pos).expect("tile");
    let item_id = tile
        .body()
        .top_items()
        .first()
        .or_else(|| tile.body().down_items().first())
        .copied()
        .expect("sign item");
    let item = items.get(item_id).expect("item");
    assert_eq!(item.item_type, SIGN);
    assert_eq!(item.text(), "Depot");
}

#[test]
fn otbm_ground_item_node_keeps_action_and_unique_id() {
    // OTBM_ITEM props: u16 id + ATTR_ACTION_ID(4) + u16 + ATTR_UNIQUE_ID(5) + u16.
    const GROUND: ItemTypeId = ItemTypeId(100);
    let mut raw = Vec::new();
    raw.extend_from_slice(&GROUND.get().to_le_bytes());
    raw.push(4); // ATTR_ACTION_ID
    raw.extend_from_slice(&1001u16.to_le_bytes());
    raw.push(5); // ATTR_UNIQUE_ID
    raw.extend_from_slice(&2001u16.to_le_bytes());

    let db = item_db(vec![(GROUND.get(), ground_item_type(GROUND.get()))]);
    let pos = Position::new(100, 100, 7);
    let (map, items) =
        map_and_items_from_single_tile(pos, vec![TileThing::ItemNodeProps(raw)], &db);
    let tile = map.get_tile(pos).expect("tile");
    let gid = tile.body().ground_item.expect("ground_item");
    let item = items.get(gid).expect("item");
    assert_eq!(item.item_type, GROUND);
    assert_eq!(item.action_id(), 1001);
    assert_eq!(item.unique_id(), 2001);
}

#[test]
fn otbm_teleport_dest_only_is_kept() {
    // Dest-only OTBM_ITEM: u16 id + ATTR_TELE_DEST(8) + x/y/z. No action/unique bits.
    const GROUND: ItemTypeId = ItemTypeId(100);
    const TELEPORT: ItemTypeId = ItemTypeId(1387);
    let dest = Position::new(110, 120, 7);
    let mut raw = Vec::new();
    raw.extend_from_slice(&TELEPORT.get().to_le_bytes());
    raw.push(8); // ATTR_TELE_DEST
    raw.extend_from_slice(&dest.x.to_le_bytes());
    raw.extend_from_slice(&dest.y.to_le_bytes());
    raw.push(dest.z);

    let db = item_db(vec![
        (GROUND.get(), ground_item_type(GROUND.get())),
        (
            TELEPORT.get(),
            ItemType {
                id: TELEPORT.get(),
                server_id: TELEPORT.get(),
                type_tag: ITEM_TYPE_TELEPORT,
                ..ItemType::default()
            },
        ),
    ]);
    let pos = Position::new(100, 100, 7);
    let (map, items) = map_and_items_from_single_tile(
        pos,
        vec![
            TileThing::EmbeddedItemId(GROUND.get()),
            TileThing::ItemNodeProps(raw),
        ],
        &db,
    );
    let tile = map.get_tile(pos).expect("tile");
    assert_ne!(tile.body().flags & flags::TELEPORT, 0);
    let tele_id = tile
        .body()
        .down_items()
        .first()
        .copied()
        .or_else(|| tile.body().top_items().first().copied())
        .expect("teleport item");
    let item = items.get(tele_id).expect("item");
    assert_eq!(item.item_type, TELEPORT);
    assert_eq!(item.tele_dest(), Some(dest));
}

#[test]
fn teleport_item_sets_tile_teleport_flag() {
    const GROUND: ItemTypeId = ItemTypeId(100);
    const TELEPORT: ItemTypeId = ItemTypeId(1387);
    let pos = Position::new(100, 100, 7);
    let db = item_db(vec![
        (GROUND.get(), ground_item_type(GROUND.get())),
        (
            TELEPORT.get(),
            ItemType {
                id: TELEPORT.get(),
                server_id: TELEPORT.get(),
                type_tag: ITEM_TYPE_TELEPORT,
                ..ItemType::default()
            },
        ),
    ]);
    let map = map_from_single_tile(
        pos,
        vec![
            TileThing::EmbeddedItemId(GROUND.get()),
            TileThing::EmbeddedItemId(TELEPORT.get()),
        ],
        &db,
    );
    let tile = map.get_tile(pos).expect("tile");
    assert_ne!(tile.body().flags & flags::TELEPORT, 0);
}

#[test]
fn floorchange_item_sets_tile_floorchange_flag() {
    const GROUND: ItemTypeId = ItemTypeId(100);
    const STAIR: u16 = 459;
    let pos = Position::new(100, 100, 7);
    let db = item_db(vec![
        (GROUND.get(), ground_item_type(GROUND.get())),
        (
            STAIR,
            ItemType {
                id: STAIR,
                server_id: STAIR,
                floor_change: 1 << 0,
                ..ItemType::default()
            },
        ),
    ]);
    let map = map_from_single_tile(
        pos,
        vec![
            TileThing::EmbeddedItemId(GROUND.get()),
            TileThing::EmbeddedItemId(STAIR),
        ],
        &db,
    );
    let tile = map.get_tile(pos).expect("tile");
    assert_ne!(tile.body().flags & flags::FLOORCHANGE_DOWN, 0);
}

/// OTB `FLAG_VERTICAL` (1<<17) on a wall → 772 `HOOKEAST` (`objects.srv` 1270).
#[test]
fn vertical_wall_sets_hookeast() {
    let mut body = crate::tile::TileBody::default();
    let wall = ItemType {
        flags: (1 << 17) | (1 << 0), // FLAG_VERTICAL | FLAG_BLOCK_SOLID
        ..ItemType::default()
    };
    let db = item_db(vec![]);
    super::apply_item_tile_flags(&mut body, &wall, &db);
    assert_ne!(body.flags & flags::HOOKEAST, 0);
    assert_eq!(body.flags & flags::HOOKSOUTH, 0);
    assert_ne!(body.flags & flags::SUPPORTS_HANGABLE, 0);
}

/// OTB `FLAG_HORIZONTAL` (1<<18) on a wall → 772 `HOOKSOUTH` (`objects.srv` 1271).
#[test]
fn horizontal_wall_sets_hooksouth() {
    let mut body = crate::tile::TileBody::default();
    let wall = ItemType {
        flags: (1 << 18) | (1 << 0), // FLAG_HORIZONTAL | FLAG_BLOCK_SOLID
        ..ItemType::default()
    };
    let db = item_db(vec![]);
    super::apply_item_tile_flags(&mut body, &wall, &db);
    assert_ne!(body.flags & flags::HOOKSOUTH, 0);
    assert_eq!(body.flags & flags::HOOKEAST, 0);
}

/// Hangables carry `Hang` only (`objects.srv` wall lamp 2907) — they must not stamp hooks.
#[test]
fn hangable_without_orientation_does_not_set_hooks() {
    let mut body = crate::tile::TileBody::default();
    let lamp = ItemType {
        flags: 1 << 16, // FLAG_HANGABLE
        ..ItemType::default()
    };
    let db = item_db(vec![]);
    super::apply_item_tile_flags(&mut body, &lamp, &db);
    assert_eq!(body.flags & flags::HOOKEAST, 0);
    assert_eq!(body.flags & flags::HOOKSOUTH, 0);
}

#[test]
fn from_map_data_indexes_otbm_house_tiles() {
    const GROUND: ItemTypeId = ItemTypeId(100);
    let pos = Position::new(100, 100, 7);
    let db = item_db(vec![(GROUND.get(), ground_item_type(GROUND.get()))]);
    let mut items: SlotMap<ItemId, crate::item::Item> = SlotMap::with_key();
    let map = super::Map::from_map_data(
        empty_meta(),
        [
            TileData {
                position: pos,
                house_id: Some(7),
                tile_flags: 0,
                things: vec![TileThing::EmbeddedItemId(GROUND.get())],
            },
            TileData {
                position: Position::new(101, 100, 7),
                house_id: None,
                tile_flags: 0,
                things: vec![TileThing::EmbeddedItemId(GROUND.get())],
            },
        ],
        &db,
        &mut items,
    );
    assert_eq!(map.house_tiles.len(), 1);
    assert_eq!(map.house_tiles[0].0, 7);
    assert_eq!(map.house_tiles[0].1, pos);
}
