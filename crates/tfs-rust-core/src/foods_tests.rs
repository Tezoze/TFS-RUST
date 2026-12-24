use tfs_rust_common::{ConnId, ItemTypeId, MechanicsVersion, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;

use super::*;
use crate::creature::CreatureKind;
use crate::cylinder::CylinderFlags;
use crate::edited_pack_tests::edited_pack::EditedPack;
use crate::item::Item;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
    test_player,
};

const POTATO: u16 = 8010;
const MANGO: u16 = 5096;
const MEAT: u16 = 3577;

fn shipped(version: impl Into<MechanicsVersion>) -> Foods {
    load_in(&DataPaths::for_version(
        crate::test_pack::shipped(),
        version,
    ))
}

/// Use one `food` and return the seconds it fed, or `None` when it cannot be eaten.
fn eat(version: ProtocolVersion, food: u16) -> Option<u32> {
    let mut world = beat_driven_test_world();
    crate::test_pack::load_scripts(&mut world, &crate::test_pack::shipped(), version.into());
    let here = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, here, TEST_SYNTHETIC_GROUND_WP);
    let cid = insert_player(&mut world, test_player("Eater", here));
    world.map.register_creature_at(here, cid);
    let item = world.items.insert(Item::new_single(ItemTypeId(food)));
    let item = world
        .internal_add_item_to_tile(here, item, CylinderFlags::NO_LIMIT)
        .expect("on the floor");
    let used = world.player_use_item_core(ConnId(1), cid, item, true, here, None);
    let Some(CreatureKind::Player(player)) = world.creatures.get(cid) else {
        panic!("no player");
    };
    let fed = player.food_remaining;
    assert_eq!(
        used.is_ok(),
        !world.items.contains_key(item),
        "{food} is gone when eaten"
    );
    used.ok().map(|()| fed)
}

#[test]
fn a_potato_feeds_on_860_only() {
    assert_eq!(eat(ProtocolVersion::V860, POTATO), Some(120));
    assert_eq!(eat(ProtocolVersion::V860, MEAT), Some(180));
    assert_eq!(eat(ProtocolVersion::V800, MANGO), Some(48));
    assert_eq!(eat(ProtocolVersion::V772, MEAT), Some(180));
}

/// The 39 rows of `objects.srv`, and nothing of a later version.
#[test]
fn the_old_versions_keep_their_foods() {
    let old = shipped(ProtocolVersion::V772);
    assert_eq!((old.len(), old.values().sum::<u32>()), (39, 455));
    assert_eq!(shipped(MechanicsVersion::V740), old);
    let v800 = shipped(ProtocolVersion::V800);
    assert!(v800.contains_key(&MANGO) && !v800.contains_key(&POTATO));
    let v860 = shipped(ProtocolVersion::V860);
    const CARROTS: [u16; 2] = [3250, 3595];
    for (id, nutrition) in old {
        let expected = if CARROTS.contains(&id) { 5 } else { nutrition };
        assert_eq!(v860.get(&id), Some(&expected), "food {id}");
    }
}

#[test]
fn every_food_is_an_item_a_player_can_carry() {
    for version in [
        MechanicsVersion::V740,
        ProtocolVersion::V772.into(),
        ProtocolVersion::V800.into(),
        ProtocolVersion::V860.into(),
    ] {
        let items =
            ItemDatabase::load_version(&crate::test_pack::shipped(), version).expect("items");
        for (id, nutrition) in shipped(version) {
            let item = items.items.get(&ItemTypeId(id));
            assert!(item.is_some_and(|t| t.pickupable()), "{version}: food {id}");
            assert!((1..=100).contains(&nutrition), "{version}: food {id}");
        }
    }
}

/// The dishes of Jean Pierre and the quest foods have effects of their own, a candle on a cake
/// has to be blown out first, and nobody eats garlic bread.
#[test]
fn what_does_something_else_is_no_plain_food() {
    let foods = shipped(ProtocolVersion::V860);
    let special = (9079..=9088).chain([6279, 8194, 8199, 9537, 11584, 11586, 11587, 11588]);
    for id in special {
        assert!(!foods.contains_key(&id), "{id}");
    }
}

#[test]
fn a_version_lays_its_rows_over_the_ones_below() {
    let pack = EditedPack::new(&[
        ("defs/foods.lua", "return { [1] = 5, [2] = 6, [3] = 7 }"),
        ("versions/800/defs/foods.lua", "return { [2] = 8, [4] = 9 }"),
        (
            "versions/860/defs/foods.lua",
            "return { [1] = false, [4] = 1 }",
        ),
    ]);
    let of = |version: ProtocolVersion| load_in(&DataPaths::for_version(pack.root(), version));
    assert_eq!(
        of(ProtocolVersion::V772),
        Foods::from([(1, 5), (2, 6), (3, 7)])
    );
    assert_eq!(
        of(ProtocolVersion::V800),
        Foods::from([(1, 5), (2, 8), (3, 7), (4, 9)])
    );
    assert_eq!(
        of(ProtocolVersion::V860),
        Foods::from([(2, 8), (3, 7), (4, 1)])
    );
}

#[test]
fn a_file_with_a_mistake_is_named_and_left_out() {
    let pack = EditedPack::new(&[("versions/860/defs/foods.lua", "return { [8010] = \"ten\" }")]);
    let paths = DataPaths::for_version(pack.root(), ProtocolVersion::V860);
    let error = load_file(&pack.root().join("versions/860").join(FILE)).expect_err("a mistake");
    assert!(
        error.starts_with("[8010] = ten: write [item id] ="),
        "{error}"
    );
    assert_eq!(
        load_in(&paths).get(&MEAT),
        Some(&15),
        "the base still counts"
    );
}
