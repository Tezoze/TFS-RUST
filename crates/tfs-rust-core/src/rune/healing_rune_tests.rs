//! Who a healing rune heals when several creatures stand on one tile, from the use packet's
//! target down to the hit points, with the data pack's own scripts.

use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::{ConnId, DataPaths, MechanicsVersion, Position, ProtocolVersion};

use crate::creature::todo::ActionObjectRef;
use crate::formulas::MechanicsProfile;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::item::Item;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
    test_player,
};

const INTENSE_HEALING: u16 = 3152;
const ULTIMATE_HEALING: u16 = 3160;
const STACK: Position = Position {
    x: 101,
    y: 100,
    z: 7,
};

fn world(version: MechanicsVersion) -> GameWorld {
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let paths = DataPaths::for_version(&data, version);
    let mut runtime = tfs_rust_lua::LuaRuntime::new().expect("runtime");
    runtime.set_data_paths(paths.clone()).expect("data paths");
    let mut world = beat_driven_test_world();
    world.mechanics.profile = MechanicsProfile::for_version(version);
    world.spells = Arc::new(runtime.load_spell_scripts(&data).expect("spells"));
    world.native_spell_combats =
        crate::native_spell_combat::NativeSpellCombatRegistry::from_compiled(
            tfs_rust_lua::compile_native_spell_combats_in(&paths),
        );
    ensure_walkable_tile(&mut world.map, STACK, TEST_SYNTHETIC_GROUND_WP);
    let beside = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, beside, TEST_SYNTHETIC_GROUND_WP);
    world
}

fn hurt(world: &mut GameWorld, name: &str, pos: Position) -> CreatureId {
    let mut player = test_player(name, pos);
    player.level = 100;
    player.skills.maglevel = 50;
    player.base.health = 100;
    player.base.max_health = 5000;
    let cid = insert_player(world, player);
    world.map.register_creature_at(pos, cid);
    cid
}

/// Uses `rune` on the stack tile, as a click on the map (`clicked: None`) or through the battle
/// list, and returns the names of the healed.
fn healed(
    world: &mut GameWorld,
    caster: CreatureId,
    rune: u16,
    clicked: Option<CreatureId>,
) -> Vec<String> {
    let item = world.items.insert(Item::new_single(rune));
    if let Some(p) = world.creatures.player_mut(caster) {
        p.equipment_slots[9] = Some(item);
    }
    let target = ActionObjectRef {
        pos: STACK,
        stack_pos: 1,
        sprite_id: 99,
        creature_id: clicked,
    };
    let from = Position::new(0xFFFF, 10, 0);
    let used = world.player_use_item_ex_core(ConnId(1), caster, item, target, from);
    assert_eq!(used, Ok(()));
    world
        .map
        .get_tile(STACK)
        .expect("tile")
        .body()
        .creatures()
        .iter()
        .filter_map(|id| world.creatures.player(*id))
        .filter(|p| p.base.health > 100)
        .map(|p| p.base.name.clone())
        .collect()
}

const V740: MechanicsVersion = MechanicsVersion::V740;

fn later_versions() -> [MechanicsVersion; 4] {
    [
        ProtocolVersion::V772.into(),
        ProtocolVersion::V800.into(),
        ProtocolVersion::V860.into(),
        ProtocolVersion::V1098.into(),
    ]
}

/// The "UH trap": in 7.4 a rune used on your own tile heals whoever stepped on it last.
#[test]
fn healing_runes_740_heal_the_creature_on_top() {
    for rune in [INTENSE_HEALING, ULTIMATE_HEALING] {
        let mut world = world(V740);
        let caster = hurt(&mut world, "Caster", STACK);
        hurt(&mut world, "Middle", STACK);
        hurt(&mut world, "Top", STACK);
        assert_eq!(healed(&mut world, caster, rune, None), ["Top"], "{rune}");
    }
    // The last one in is on top, so then you do heal yourself.
    let mut world = world(V740);
    hurt(&mut world, "Below", STACK);
    let caster = hurt(&mut world, "Caster", STACK);
    assert_eq!(
        healed(&mut world, caster, ULTIMATE_HEALING, None),
        ["Caster"]
    );
}

/// `UseMagicItem` (`magic.cc:4059-4081`): from 7.5 the caster comes first on their own tile.
#[test]
fn healing_runes_prefer_the_caster_from_7_5() {
    for version in later_versions() {
        for rune in [INTENSE_HEALING, ULTIMATE_HEALING] {
            let mut world = world(version);
            let caster = hurt(&mut world, "Caster", STACK);
            hurt(&mut world, "Top", STACK);
            let names = healed(&mut world, caster, rune, None);
            assert_eq!(names, ["Caster"], "{version} {rune}");
        }
    }
}

/// `Heal(dest, ...)` heals one creature. A map click finds the newest creature, as
/// `PlaceObject` puts it in front of the others; the battle list names one.
#[test]
fn healing_runes_heal_one_of_several_others() {
    for version in later_versions().into_iter().chain([V740]) {
        let mut on_map = world(version);
        let caster = hurt(&mut on_map, "Caster", Position::new(100, 100, 7));
        hurt(&mut on_map, "Below", STACK);
        hurt(&mut on_map, "Top", STACK);
        let names = healed(&mut on_map, caster, ULTIMATE_HEALING, None);
        assert_eq!(names, ["Top"], "{version}");

        let mut by_name = world(version);
        let caster = hurt(&mut by_name, "Caster", Position::new(100, 100, 7));
        let below = hurt(&mut by_name, "Below", STACK);
        hurt(&mut by_name, "Top", STACK);
        let names = healed(&mut by_name, caster, ULTIMATE_HEALING, Some(below));
        assert_eq!(names, ["Below"], "{version}");
    }
}
