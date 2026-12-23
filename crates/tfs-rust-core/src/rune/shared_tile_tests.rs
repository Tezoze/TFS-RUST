//! Whom a rune or a spell reaches when several creatures stand on one tile, from the use packet
//! or the spoken words down to the hit points, with the data pack's own scripts.

use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::enums::ConditionType;
use tfs_rust_common::{ConnId, DataPaths, MechanicsVersion, Position, ProtocolVersion};

use crate::condition::{ActiveCondition, ConditionData};
use crate::creature::CreatureBase;
use crate::creature::todo::ActionObjectRef;
use crate::formulas::MechanicsProfile;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::item::Item;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
    insert_player, test_player,
};

const INTENSE_HEALING: u16 = 3152;
const ULTIMATE_HEALING: u16 = 3160;
const PARALYZE: u16 = 3165;
const SUDDEN_DEATH: u16 = 3155;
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
            tfs_rust_lua::compile_native_spell_combats_in(&paths, &Default::default()),
        );
    world.vocations = Arc::new(
        tfs_rust_content::vocations::VocationRegistry::load(&data.join("defs/vocations.lua"))
            .expect("vocations"),
    );
    let globals = world.config.lua().globals();
    globals.set("learnSpells", false).expect("learnSpells");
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
/// list.
fn use_rune(world: &mut GameWorld, caster: CreatureId, rune: u16, clicked: Option<CreatureId>) {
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
    let used = world.player_use_item_ex_core(ConnId(1), caster, item, target, from, None);
    assert_eq!(used, Ok(()));
}

/// Names of the creatures on the stack tile that `test` is true for, oldest first.
fn on_stack(world: &GameWorld, test: impl Fn(&CreatureBase) -> bool) -> Vec<String> {
    let tile = world.map.get_tile(STACK).expect("tile");
    let on_tile = tile.body().creatures().iter();
    on_tile
        .filter_map(|id| world.creatures.get(*id))
        .map(|kind| kind.base())
        .filter(|base| test(base))
        .map(|base| base.name.clone())
        .collect()
}

fn healed(
    world: &mut GameWorld,
    caster: CreatureId,
    rune: u16,
    clicked: Option<CreatureId>,
) -> Vec<String> {
    use_rune(world, caster, rune, clicked);
    on_stack(world, |base| base.health > 100)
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

fn all_versions() -> impl Iterator<Item = MechanicsVersion> {
    later_versions().into_iter().chain([V740])
}

/// `UseMagicItem` (`magic.cc:4069-4081`) walks the tile from the newest creature to the oldest
/// and takes each one that is not the caster, so it ends on the oldest, whichever was clicked.
#[test]
fn a_paralyze_rune_takes_the_oldest_other_creature() {
    for version in all_versions() {
        for click_top in [false, true] {
            let mut world = world(version);
            let caster = hurt(&mut world, "Caster", STACK);
            hurt(&mut world, "Oldest", STACK);
            hurt(&mut world, "Middle", STACK);
            let top = hurt(&mut world, "Top", STACK);
            let p = world.creatures.player_mut(caster).expect("caster");
            p.vocation_id = 2;
            p.max_mana = 2000;
            p.mana = 2000;
            p.economy.soul = 100;
            use_rune(&mut world, caster, PARALYZE, click_top.then_some(top));
            let names = on_stack(&world, |base| has(base, ConditionType::Paralyze));
            assert_eq!(names, ["Oldest"], "{version}");
        }
    }
}

/// `Combat` (`magic.cc:854`) keeps only the target's field: `CircleShapeSpell` with radius 0
/// hits every creature there but the caster.
#[test]
fn a_damage_rune_hits_everybody_on_the_tile_but_the_caster() {
    for version in all_versions() {
        let mut world = world(version);
        let caster = hurt(&mut world, "Caster", STACK);
        for name in ["Below", "Top"] {
            let cid = insert_monster(&mut world, name, STACK, 5000);
            let tile = world.map.get_tile(STACK).expect("tile");
            if !tile.body().creatures().contains(&cid) {
                world.map.register_creature_at(STACK, cid);
            }
        }
        use_rune(&mut world, caster, SUDDEN_DEATH, None);
        let names = on_stack(&world, |base| {
            base.health < base.max_health && base.name != "Caster"
        });
        assert_eq!(names, ["Below", "Top"], "{version}");
        let own = world.creatures.player(caster).expect("caster").base.health;
        assert_eq!(own, 100, "{version}");
    }
}

fn has(base: &CreatureBase, ctype: ConditionType) -> bool {
    base.active_conditions.iter().any(|c| c.ctype == ctype)
}

/// `Heal`, `Shielding`, `Enlight`, `Invisibility`, `NegatePoison` and `MagicGoStrength` get the
/// caster itself from `CastSpell` (`magic.cc:3411-3543`), not the caster's field.
#[test]
fn self_spells_reach_only_the_caster() {
    let gives = |ctype| move |base: &CreatureBase| has(base, ctype);
    type Test = Box<dyn Fn(&CreatureBase) -> bool>;
    let spells: [(&str, Test); 9] = [
        ("exura", Box::new(|base| base.health > 100)),
        ("exura gran", Box::new(|base| base.health > 100)),
        ("exura vita", Box::new(|base| base.health > 100)),
        (
            "exana pox",
            Box::new(|base| !has(base, ConditionType::Poison)),
        ),
        ("utamo vita", Box::new(gives(ConditionType::ManaShield))),
        ("utevo lux", Box::new(gives(ConditionType::Light))),
        ("utevo gran lux", Box::new(gives(ConditionType::Light))),
        ("utana vid", Box::new(gives(ConditionType::Invisible))),
        ("utani hur", Box::new(gives(ConditionType::Haste))),
    ];
    for version in all_versions() {
        let mut world = world(version);
        hurt(&mut world, "Below", STACK);
        let caster = hurt(&mut world, "Caster", STACK);
        hurt(&mut world, "Top", STACK);
        let everyone = world
            .map
            .get_tile(STACK)
            .expect("tile")
            .body()
            .creatures()
            .to_vec();
        for (words, reached) in &spells {
            world.clock.server_ms += 60_000;
            for &cid in &everyone {
                let p = world.creatures.player_mut(cid).expect("player");
                p.vocation_id = 1;
                p.premium_ends_at = u32::MAX;
                p.max_mana = 2000;
                p.mana = 2000;
                p.base.health = 100;
                p.base.active_conditions = vec![ActiveCondition {
                    id: 0,
                    sub_id: 0,
                    ctype: ConditionType::Poison,
                    data: ConditionData::Damage {
                        total_rank: 100,
                        factor_percent: 50,
                    },
                    timer_rounds_left: Some(100),
                    skill_count: 10,
                    skill_max_count: 10,
                    non_lethal: false,
                    full_player_damage: false,
                }];
            }
            assert!(
                world.player_say_spell(caster, 1, words),
                "{version} {words}"
            );
            assert_eq!(on_stack(&world, reached), ["Caster"], "{version} {words}");
        }
    }
}

/// `MassHeal` is the one that does heal the others.
#[test]
fn mass_healing_reaches_everybody() {
    for version in all_versions() {
        let mut world = world(version);
        let caster = hurt(&mut world, "Caster", STACK);
        hurt(&mut world, "Top", STACK);
        let p = world.creatures.player_mut(caster).expect("caster");
        p.vocation_id = 2;
        p.premium_ends_at = u32::MAX;
        p.max_mana = 2000;
        p.mana = 2000;
        assert!(world.player_say_spell(caster, 1, "exura gran mas res"));
        let names = on_stack(&world, |base| base.health > 100);
        assert_eq!(names, ["Caster", "Top"], "{version}");
    }
}
