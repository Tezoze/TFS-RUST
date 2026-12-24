//! 8.60 house furniture through the use dispatcher: construction kits unpack only inside a
//! house (`data/versions/860/scripts/actions/other/construction_kits.lua`), window shutters
//! open and close from inside (`windows.lua`, 7.9) and bed modification kits recolour a bed
//! (`bed_modification_kits.lua`).

use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::enums::ZoneType;
use tfs_rust_common::{DataPaths, ItemTypeId, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_lua::{LuaRuntime, MoveEventsRegistry, load_action_scripts, load_data_lib};

use crate::cylinder::CylinderFlags;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::lua::scope::register_lua_mutation_hooks;
use crate::test_support::{insert_player, test_player};
use crate::test_world::support::{ensure_walkable_tile, minimal_world};
use crate::tile::{HouseTile, Tile, TileBody};

const GROUND: ItemTypeId = ItemTypeId(102);
const HOUSE: u32 = 7;

fn data_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn action_ids(version: ProtocolVersion) -> Vec<u16> {
    let root = data_root();
    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(&root, version))
        .expect("data paths");
    load_action_scripts(&mut runtime, &root)
        .expect("actions")
        .into_iter()
        .flat_map(|d| d.item_ids)
        .collect()
}

/// A world on the 8.60 catalog and the 8.60 action scripts.
fn world_860() -> GameWorld {
    register_lua_mutation_hooks();
    let mut world = minimal_world();
    world.mechanics = crate::formulas::Mechanics::for_version(ProtocolVersion::V860);
    let root = data_root();
    world.items_db = Arc::new(
        ItemDatabase::load_version(&root, tfs_rust_common::ProtocolVersion::V860).expect("catalog"),
    );
    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(&root, ProtocolVersion::V860))
        .expect("data paths");
    load_data_lib(&runtime, &root).expect("data lib");
    runtime.register_data_lib_native().expect("native lib");
    let defs = load_action_scripts(&mut runtime, &root).expect("actions");
    let mut dispatcher = LuaEventDispatcher::new(runtime, MoveEventsRegistry::default());
    dispatcher.set_actions(crate::actions::ActionRegistry::from_defs(defs));
    world.events = std::rc::Rc::new(dispatcher);
    world
}

fn house_tile(world: &mut GameWorld, pos: Position) {
    world.map.insert_tile(
        pos,
        Tile::House(HouseTile {
            inner: TileBody {
                ground: Some(GROUND),
                zone: ZoneType::Protection,
                ..TileBody::new()
            },
            house_id: HOUSE,
        }),
    );
    world.houses.ensure_houses([HOUSE]);
    if let Some(rec) = world.houses.records.get_mut(&HOUSE) {
        rec.tiles.push(pos);
    }
}

fn put(world: &mut GameWorld, pos: Position, id: u16) -> ItemId {
    let iid = world.items.insert(Item::new_single(ItemTypeId(id)));
    world
        .internal_add_item_to_tile(pos, iid, CylinderFlags::NO_LIMIT)
        .expect("item on tile");
    iid
}

fn add_player(world: &mut GameWorld, pos: Position) -> CreatureId {
    if world.map.get_tile(pos).is_none() {
        ensure_walkable_tile(&mut world.map, pos, GROUND);
    }
    insert_player(world, test_player("Owner", pos))
}

fn use_on_map(world: &mut GameWorld, cid: CreatureId, item: ItemId, pos: Position) -> bool {
    crate::lua::scope::fire_on_use_action(world, cid, item, pos, None, None, pos, false)
}

fn type_of(world: &GameWorld, item: ItemId) -> Option<u16> {
    world.items.get(item).map(|i| i.item_type.get())
}

#[test]
fn house_scripts_register_for_860_only() {
    let v860 = action_ids(ProtocolVersion::V860);
    for id in [6114u16, 10288, 6439, 26435, 20831] {
        assert!(v860.contains(&id), "8.60 registers {id}");
    }
    let v772 = action_ids(ProtocolVersion::V772);
    assert!(v772.contains(&2775), "7.72 keeps its furniture packages");
    for id in [6114u16, 6439, 20831] {
        assert!(!v772.contains(&id), "7.72 does not register {id}");
    }
}

/// "Furniture Package" rev 136978: packages open only inside houses.
#[test]
fn construction_kits_unpack_only_in_a_house() {
    let mut world = world_860();
    let inside = Position::new(100, 100, 7);
    let outside = Position::new(102, 100, 7);
    house_tile(&mut world, inside);
    ensure_walkable_tile(&mut world.map, outside, GROUND);
    let cid = add_player(&mut world, Position::new(101, 100, 7));

    let kit = put(&mut world, inside, 6114); // armor rack kit
    assert!(use_on_map(&mut world, cid, kit, inside));
    assert_eq!(type_of(&world, kit), Some(6111), "an armor rack");

    let snowman = put(&mut world, inside, 10207);
    assert!(use_on_map(&mut world, cid, snowman, inside));
    assert_eq!(type_of(&world, snowman), Some(10208));

    let kit = put(&mut world, outside, 10288); // dragon throne kit
    assert!(use_on_map(&mut world, cid, kit, outside));
    assert_eq!(
        type_of(&world, kit),
        Some(10288),
        "still a kit outside a house"
    );
}

/// 7.9: shutters are closed and opened from inside the house only.
#[test]
fn window_shutters_open_and_close_from_inside() {
    let mut world = world_860();
    let room = Position::new(100, 100, 7);
    let wall = Position::new(100, 101, 7);
    let street = Position::new(100, 102, 7);
    house_tile(&mut world, room);
    ensure_walkable_tile(&mut world.map, wall, GROUND);
    ensure_walkable_tile(&mut world.map, street, GROUND);
    let window = put(&mut world, wall, 6441); // open brick window

    let passer_by = add_player(&mut world, street);
    assert!(!use_on_map(&mut world, passer_by, window, wall));
    assert_eq!(type_of(&world, window), Some(6441), "not from the street");

    let owner = add_player(&mut world, room);
    assert!(use_on_map(&mut world, owner, window, wall));
    assert_eq!(type_of(&world, window), Some(6439), "closed");
    assert!(use_on_map(&mut world, owner, window, wall));
    assert_eq!(type_of(&world, window), Some(6441), "open again");
}

/// "Bed Modification Kit" rev 271735: both halves change colour, the kit is used up.
#[test]
fn bed_modification_kit_recolours_both_halves() {
    let mut world = world_860();
    let head = Position::new(100, 100, 7);
    let foot = Position::new(100, 101, 7);
    house_tile(&mut world, head);
    house_tile(&mut world, foot);
    let cid = add_player(&mut world, Position::new(101, 100, 7));
    let top = put(&mut world, head, 2487);
    let bottom = put(&mut world, foot, 2488);
    let kit = put(&mut world, Position::new(101, 100, 7), 20831); // green bed kit

    let from = Position::new(101, 100, 7);
    assert!(crate::lua::scope::fire_on_use_action(
        &mut world,
        cid,
        kit,
        from,
        Some(bottom),
        None,
        foot,
        false
    ));
    assert_eq!(type_of(&world, top), Some(20734));
    assert_eq!(type_of(&world, bottom), Some(20735));
    assert!(world.items.get(kit).is_none(), "the kit is used up");
}
