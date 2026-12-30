//! The 8.1 gem enchanting (`data/versions/860/scripts/actions/other/enchanting.lua`) and
//! swimming (`data/versions/860/scripts/movements/other/swimming.lua`) on a test world with
//! the 8.60 catalog: charging a gem at its shrine, enchanting a weapon and the rainbow shield,
//! the weapon turning back when its charges are spent, and the swimming water cleansing
//! conditions and showing the swimmer.

use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::{DataPaths, ItemTypeId, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_lua::{
    LuaRuntime, MoveEventsRegistry, load_action_scripts, load_data_lib, load_move_event_scripts,
    merge_move_event_defs,
};

use tfs_rust_common::enums::ConditionType;

use crate::condition::{ActiveCondition, ConditionData};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::lua::scope::register_lua_mutation_hooks;
use crate::test_support::{ensure_walkable_tile, insert_player, test_player};
use crate::test_world::support::minimal_world;

const SMALL_RUBY: ItemTypeId = ItemTypeId(3030);
const SMALL_SAPPHIRE: ItemTypeId = ItemTypeId(3029);
const ENCHANTED_RUBY: ItemTypeId = ItemTypeId(20676);
const ENCHANTED_EMERALD: ItemTypeId = ItemTypeId(20677);
const FIRE_SHRINE: ItemTypeId = ItemTypeId(20146);
const ICE_SHRINE: ItemTypeId = ItemTypeId(20150);
const SPIKE_SWORD: ItemTypeId = ItemTypeId(3271);
const FIERY_SPIKE_SWORD: ItemTypeId = ItemTypeId(20660);
const EARTH_SPIKE_SWORD: ItemTypeId = ItemTypeId(20779);
const RAINBOW_SHIELD: ItemTypeId = ItemTypeId(8077);
const FIERY_RAINBOW_SHIELD: ItemTypeId = ItemTypeId(8078);
const SWIM_WATER: ItemTypeId = ItemTypeId(20629);
const SWIM_WATER_2: ItemTypeId = ItemTypeId(20630);
const GRASS: ItemTypeId = ItemTypeId(102);
const LEFT_HAND: u8 = 6;

fn data_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn runtime(version: ProtocolVersion) -> LuaRuntime {
    let root = data_root();
    let runtime = LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(&root, version))
        .expect("data paths");
    runtime
}

/// A sorcerer of level 30 with a premium account, 300 mana and 100 soul points at
/// (100, 100, 7), on the 8.60 catalog with the 8.60 actions and move events loaded.
fn world_860() -> (GameWorld, CreatureId, Position) {
    register_lua_mutation_hooks();
    let root = data_root();
    let mut world = minimal_world();
    world.mechanics = crate::formulas::Mechanics::for_version(ProtocolVersion::V860);
    world.items_db = Arc::new(
        ItemDatabase::load_version(&root, tfs_rust_common::ProtocolVersion::V860).expect("items"),
    );

    let mut runtime = runtime(ProtocolVersion::V860);
    load_data_lib(&runtime, &root).expect("data lib");
    runtime.register_data_lib_native().expect("native lib");
    let actions = load_action_scripts(&mut runtime, &root).expect("actions");
    let moves = load_move_event_scripts(&mut runtime, &root).expect("move events");
    let mut registry = MoveEventsRegistry::default();
    merge_move_event_defs(&mut registry, &runtime, moves);
    let mut dispatcher = LuaEventDispatcher::new(runtime, registry);
    dispatcher.set_actions(crate::actions::ActionRegistry::from_defs(actions));
    world.events = std::rc::Rc::new(dispatcher);

    let pos = Position::new(100, 100, 7);
    for x in 98..=103 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), GRASS);
    }
    let mut player = test_player("Mage", pos);
    player.level = 30;
    player.vocation_id = 1; // sorcerer
    player.premium_ends_at = u32::MAX;
    player.mana = 300;
    player.max_mana = 300;
    player.economy.soul = 100;
    player.vocation_profile.soul_max = 100;
    let cid = insert_player(&mut world, player);
    world.map.register_creature_role_at(pos, cid, true);
    (world, cid, pos)
}

fn hold(world: &mut GameWorld, cid: CreatureId, id: ItemTypeId, count: u16) -> ItemId {
    let iid = world.items.insert(Item::new(id, count));
    world
        .internal_add_item_to_inventory_slot(cid, LEFT_HAND, iid)
        .expect("hand");
    iid
}

fn put(world: &mut GameWorld, pos: Position, id: ItemTypeId) -> ItemId {
    let iid = world.items.insert(Item::new(id, 1));
    world
        .internal_add_item_to_tile(pos, iid, crate::cylinder::CylinderFlags::NO_LIMIT)
        .expect("tile");
    iid
}

/// Use `item` from the left hand on the item `target` lying at `pos`.
fn use_on(world: &mut GameWorld, cid: CreatureId, item: ItemId, target: ItemId, pos: Position) {
    let from = Position::new(0xFFFF, u16::from(LEFT_HAND), 0);
    crate::lua::scope::fire_on_use_action(world, cid, item, from, Some(target), None, pos, false);
}

fn count_of(world: &GameWorld, id: ItemTypeId) -> u32 {
    world
        .items
        .values()
        .filter(|i| i.item_type == id)
        .map(|i| u32::from(i.count.max(1)))
        .sum()
}

#[test]
fn enchanting_and_swimming_are_8_60_only() {
    let items = |v| -> Vec<u16> {
        let root = data_root();
        let mut runtime = runtime(v);
        load_action_scripts(&mut runtime, &root)
            .expect("actions")
            .into_iter()
            .flat_map(|d| d.item_ids)
            .collect()
    };
    let moves = |v| -> Vec<u16> {
        let root = data_root();
        let mut runtime = runtime(v);
        load_move_event_scripts(&mut runtime, &root)
            .expect("move events")
            .into_iter()
            .flat_map(|d| d.item_ids)
            .collect()
    };
    let v860 = items(ProtocolVersion::V860);
    for id in [3029, 3030, 3032, 3033, 20675, 20676, 20677, 20678] {
        assert!(v860.contains(&id), "8.60 gem {id} has no action");
    }
    assert!(moves(ProtocolVersion::V860).contains(&SWIM_WATER.0));
    for v in [ProtocolVersion::V772, ProtocolVersion::V800] {
        assert!(!items(v).contains(&3030), "{v:?} has no enchanting");
        assert!(!moves(v).contains(&SWIM_WATER.0), "{v:?} has no swimming");
    }
}

/// "Enchanting" rev 275262: 300 mana and 2 soul points, the mana counts as spent.
#[test]
fn a_sorcerer_charges_a_ruby_at_the_fire_shrine() {
    let (mut world, cid, _) = world_860();
    let shrine_pos = Position::new(101, 100, 7);
    let shrine = put(&mut world, shrine_pos, FIRE_SHRINE);
    let rubies = hold(&mut world, cid, SMALL_RUBY, 3);
    let magic = |w: &GameWorld| {
        let s = &w.creatures.player(cid).unwrap().skills;
        (s.maglevel, s.manaspent)
    };
    let before = magic(&world);

    use_on(&mut world, cid, rubies, shrine, shrine_pos);
    let p = world.creatures.player(cid).unwrap();
    assert_eq!((p.mana, p.economy.soul), (0, 98));
    assert_ne!(magic(&world), before, "the mana counts as spent");
    assert_eq!(count_of(&world, SMALL_RUBY), 2);
    assert_eq!(count_of(&world, ENCHANTED_RUBY), 1);

    // No mana left: refused.
    use_on(&mut world, cid, rubies, shrine, shrine_pos);
    assert_eq!(count_of(&world, SMALL_RUBY), 2);
    assert_eq!(count_of(&world, ENCHANTED_RUBY), 1);
}

#[test]
fn the_gem_needs_its_shrine_vocation_level_and_soul() {
    let (mut world, cid, _) = world_860();
    let at = Position::new(101, 100, 7);
    let ice = put(&mut world, at, ICE_SHRINE);
    let fire = put(&mut world, Position::new(102, 100, 7), FIRE_SHRINE);

    // A ruby on the ice shrine does nothing.
    let ruby = hold(&mut world, cid, SMALL_RUBY, 1);
    use_on(&mut world, cid, ruby, ice, at);
    assert_eq!(count_of(&world, ENCHANTED_RUBY), 0);

    // Sapphires are for druids.
    let sapphire = world.items.insert(Item::new(SMALL_SAPPHIRE, 1));
    use_on(&mut world, cid, sapphire, ice, at);
    assert_eq!(count_of(&world, SMALL_SAPPHIRE), 1);
    assert_eq!(world.creatures.player(cid).unwrap().mana, 300);

    // Level 29, then no soul points.
    world.creatures.player_mut(cid).unwrap().level = 29;
    use_on(&mut world, cid, ruby, fire, Position::new(102, 100, 7));
    assert_eq!(count_of(&world, ENCHANTED_RUBY), 0);
    let p = world.creatures.player_mut(cid).unwrap();
    p.level = 30;
    p.economy.soul = 1;
    use_on(&mut world, cid, ruby, fire, Position::new(102, 100, 7));
    assert_eq!(count_of(&world, ENCHANTED_RUBY), 0);
    assert_eq!(world.creatures.player(cid).unwrap().mana, 300);

    // A free account cannot either.
    let p = world.creatures.player_mut(cid).unwrap();
    p.economy.soul = 2;
    p.premium_ends_at = 0;
    use_on(&mut world, cid, ruby, fire, Position::new(102, 100, 7));
    assert_eq!(count_of(&world, ENCHANTED_RUBY), 0);
}

/// Fiery Spike Sword rev 277425: 1000 charges; the weapon turns back into a spike sword
/// when they are spent (Holy Shrines rev 264379: the gem is gone, not the weapon).
#[test]
fn a_charged_gem_enchants_a_weapon_for_1000_hits() {
    let (mut world, cid, _) = world_860();
    let at = Position::new(101, 100, 7);
    let sword = put(&mut world, at, SPIKE_SWORD);
    let gem = hold(&mut world, cid, ENCHANTED_RUBY, 2);
    use_on(&mut world, cid, gem, sword, at);
    let item = world.items.get(sword).unwrap();
    assert_eq!((item.item_type, item.count), (FIERY_SPIKE_SWORD, 1000));
    assert_eq!(count_of(&world, ENCHANTED_RUBY), 1);

    // Only one element at a time: an enchanted weapon takes no other gem.
    let emerald = world.items.insert(Item::new(ENCHANTED_EMERALD, 1));
    use_on(&mut world, cid, emerald, sword, at);
    assert_eq!(world.items.get(sword).unwrap().item_type, FIERY_SPIKE_SWORD);
    assert_eq!(count_of(&world, ENCHANTED_EMERALD), 1);
    assert_eq!(count_of(&world, EARTH_SPIKE_SWORD), 0);
}

#[test]
fn a_spent_enchanted_weapon_turns_back_into_the_plain_one() {
    let (mut world, cid, _) = world_860();
    let sword = hold(&mut world, cid, FIERY_SPIKE_SWORD, 2);
    world.player_strike_weapon_wearout(cid);
    assert_eq!(world.items.get(sword).unwrap().count, 1);
    world.player_strike_weapon_wearout(cid);
    let item = world.items.get(sword).expect("the weapon stays");
    assert_eq!(item.item_type, SPIKE_SWORD);
}

/// "Rainbow Shield" rev 308696: each enchant lasts 15 minutes.
#[test]
fn a_charged_ruby_makes_the_fiery_rainbow_shield() {
    let (mut world, cid, _) = world_860();
    let at = Position::new(101, 100, 7);
    let shield = put(&mut world, at, RAINBOW_SHIELD);
    let gem = hold(&mut world, cid, ENCHANTED_RUBY, 1);
    use_on(&mut world, cid, gem, shield, at);
    assert_eq!(
        world.items.get(shield).unwrap().item_type,
        FIERY_RAINBOW_SHIELD
    );
    assert_eq!(count_of(&world, ENCHANTED_RUBY), 0);
    assert_eq!(world.items_db.items[&FIERY_RAINBOW_SHIELD].decay_time, 900);
    assert_ne!(
        world.items.get(shield).unwrap().decaying(),
        crate::item::attributes::DecayState::False,
        "the 15 minutes run"
    );
}

fn water_world() -> (GameWorld, CreatureId, Position, Position, Position) {
    let (mut world, cid, pos) = world_860();
    let water = Position::new(101, 100, 7);
    let water_2 = Position::new(102, 100, 7);
    for (p, ground) in [(water, SWIM_WATER), (water_2, SWIM_WATER_2)] {
        let gid = world.items.insert(Item::new_single(ground.0));
        ensure_walkable_tile(&mut world.map, p, ground);
        if let Some(tile) = world.map.get_tile_mut(p) {
            tile.set_ground(gid, ground);
        }
    }
    (world, cid, pos, water, water_2)
}

fn walk(world: &mut GameWorld, cid: CreatureId, from: Position, to: Position) {
    world.move_creature_on_map(cid, from, to);
    world.flush_pending_creature_step_events();
}

fn has(world: &GameWorld, cid: CreatureId, ctype: ConditionType) -> bool {
    world
        .creatures
        .get(cid)
        .unwrap()
        .base()
        .active_conditions
        .iter()
        .any(|c| c.ctype == ctype)
}

fn outfit_look(world: &GameWorld, cid: CreatureId) -> Option<i32> {
    world
        .creatures
        .get(cid)
        .unwrap()
        .base()
        .active_conditions
        .iter()
        .find_map(|c| match c.data {
            ConditionData::Outfit { look_type, .. } if c.ctype == ConditionType::Outfit => {
                Some(look_type)
            }
            _ => None,
        })
}

/// "Swimming" rev 318404: the water puts out fire and cleanses poison and the other
/// negative conditions; the swimmer shows as outfit 267 until leaving the water.
#[test]
fn swimming_cleanses_and_shows_the_swimmer() {
    let (mut world, cid, land, water, water_2) = water_world();
    {
        let base = world.creatures.get_mut(cid).unwrap().base_mut();
        let dot = || ConditionData::Damage {
            total_rank: 10,
            factor_percent: 0,
        };
        base.active_conditions.push(ActiveCondition::new(
            0,
            0,
            ConditionType::Poison,
            dot(),
            Some(5),
        ));
        base.active_conditions.push(ActiveCondition::new(
            0,
            0,
            ConditionType::Fire,
            dot(),
            Some(5),
        ));
        base.active_conditions.push(ActiveCondition::new(
            0,
            0,
            ConditionType::Haste,
            ConditionData::Speed { flat_delta: 40 },
            None,
        ));
        base.active_conditions.push(ActiveCondition::new(
            0,
            0,
            ConditionType::Outfit,
            ConditionData::Outfit {
                look_type: 35,
                look_type_ex: 0,
                colors: None,
            },
            None,
        ));
    }

    walk(&mut world, cid, land, water);
    assert_eq!(world.creatures.get(cid).unwrap().position(), water);
    assert!(!has(&world, cid, ConditionType::Poison));
    assert!(!has(&world, cid, ConditionType::Fire));
    assert!(has(&world, cid, ConditionType::Haste), "haste is no harm");
    assert_eq!(
        outfit_look(&world, cid),
        Some(267),
        "the demon illusion is gone"
    );

    walk(&mut world, cid, water, water_2);
    assert_eq!(outfit_look(&world, cid), Some(267), "still swimming");

    let shore = Position::new(103, 100, 7);
    walk(&mut world, cid, water_2, shore);
    assert_eq!(outfit_look(&world, cid), None, "out of the water");
}

#[test]
fn a_skulled_player_cannot_swim() {
    let (mut world, cid, land, water, _) = water_world();
    world.creatures.player_mut(cid).unwrap().aggressor = true; // white skull
    walk(&mut world, cid, land, water);
    assert_eq!(world.creatures.get(cid).unwrap().position(), land);
    assert_eq!(outfit_look(&world, cid), None);
}
