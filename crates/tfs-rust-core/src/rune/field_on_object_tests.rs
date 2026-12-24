//! Field runes on objects: a field lies on what you can walk on, such as a box or a parcel, and not
//! on a chest, a trough or a wall. The same in every version.

use std::path::PathBuf;

use tfs_rust_common::{ConnId, ItemTypeId, MechanicsVersion, Position, ProtocolVersion};

use crate::cylinder::CylinderFlags;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::item::Item;
use crate::return_value::ReturnValue;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
    insert_spectator_player, load_sim_content_dbs, test_player,
};

const POISON_FIELD: ItemTypeId = ItemTypeId(3172);
const ENERGY_FIELD: ItemTypeId = ItemTypeId(3164);
const FIRE_FIELD: ItemTypeId = ItemTypeId(3188);
const FIRE_BOMB: ItemTypeId = ItemTypeId(3192);

/// Two boxes, a fixed box, a crate, a parcel, a stamped parcel.
const WALKABLE: [u16; 6] = [2469, 2473, 2470, 2471, 3503, 3504];
/// Chest, quest chest, quest box, big table, trough, stone wall, dead tree.
const BLOCKING: [u16; 7] = [2472, 2479, 2543, 2314, 2524, 1294, 2552];

const HERE: Position = Position {
    x: 100,
    y: 100,
    z: 7,
};
const THERE: Position = Position {
    x: 102,
    y: 100,
    z: 7,
};

/// A caster two tiles from `object`.
fn scene(version: MechanicsVersion, object: u16) -> (GameWorld, CreatureId) {
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let mut world = beat_driven_test_world();
    crate::test_pack::load_spells(&mut world, version);
    let (items_db, _) =
        load_sim_content_dbs(&data, Some(TEST_SYNTHETIC_GROUND_WP.get())).expect("items");
    world.items_db = items_db;
    for x in 98..=104 {
        for y in 98..=102 {
            let pos = Position::new(x, y, 7);
            ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        }
    }
    let cid = insert_spectator_player(&mut world, ConnId(1), test_player("Kay", HERE));
    let item = world.items.insert(Item::new_single(ItemTypeId(object)));
    world
        .internal_add_item_to_tile(THERE, item, CylinderFlags::NO_LIMIT)
        .expect("object on tile");
    (world, cid)
}

fn cast(world: &mut GameWorld, cid: CreatureId, rune: ItemTypeId) -> Result<(), ReturnValue> {
    let spells = world.spells.clone();
    let rune = spells.get_rune(rune.get()).expect("rune");
    let rule = rune.rule.as_ref().expect("rule");
    world.cast_rune_rule_772(cid, rune, rule, THERE, None, None)
}

fn field_lies_there(world: &GameWorld) -> bool {
    let tile = world.map.get_tile(THERE).expect("tile");
    tile.body().down_items().iter().any(|id| {
        let item = world.items.get(*id).expect("item");
        world.items_db.items[&item.item_type].is_magic_field()
    })
}

fn versions() -> [MechanicsVersion; 3] {
    [
        MechanicsVersion::V740,
        ProtocolVersion::V772.into(),
        ProtocolVersion::V860.into(),
    ]
}

#[test]
fn fields_lie_on_boxes_crates_and_parcels() {
    for version in versions() {
        for object in WALKABLE {
            for rune in [FIRE_FIELD, POISON_FIELD, ENERGY_FIELD, FIRE_BOMB] {
                let (mut world, cid) = scene(version, object);
                assert_eq!(
                    cast(&mut world, cid, rune),
                    Ok(()),
                    "{object} {rune:?} {version:?}"
                );
                assert!(field_lies_there(&world), "{object} {rune:?} {version:?}");
            }
        }
    }
}

#[test]
fn fields_do_not_lie_on_chests_troughs_or_walls() {
    for version in versions() {
        for object in BLOCKING {
            let (mut world, cid) = scene(version, object);
            assert!(
                cast(&mut world, cid, FIRE_FIELD).is_err(),
                "{object} {version:?}"
            );
            assert!(!field_lies_there(&world), "{object} {version:?}");
        }
    }
}
