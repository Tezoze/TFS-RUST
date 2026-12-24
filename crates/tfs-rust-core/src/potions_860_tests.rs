//! The 8.60 potion action (`data/versions/860/scripts/actions/other/potions.lua`) run
//! through the use dispatcher on a world: heal range, the empty flask, the vocation and
//! level restriction, and that 7.72 has no potions. 8.0 has only the skill potions
//! (`data/versions/800/scripts/actions/other/potions.lua`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::{DataPaths, ItemTypeId, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::otb::ItemType;
use tfs_rust_lua::{LuaRuntime, MoveEventsRegistry, load_action_scripts, load_data_lib};

use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::lua::scope::register_lua_mutation_hooks;
use crate::test_support::{insert_player, pickup_item_type, test_player};
use crate::test_world::support::{ensure_walkable_tile, minimal_world};

const HEALTH_POTION: ItemTypeId = ItemTypeId(20266);
const ULTIMATE_HEALTH_POTION: ItemTypeId = ItemTypeId(7643);
const GREAT_SPIRIT_POTION: ItemTypeId = ItemTypeId(7642);
const BERSERK_POTION: ItemTypeId = ItemTypeId(7439);
const MASTERMIND_POTION: ItemTypeId = ItemTypeId(7440);
const BULLSEYE_POTION: ItemTypeId = ItemTypeId(7443);
const SMALL_FLASK: ItemTypeId = ItemTypeId(20285);
const LARGE_FLASK: ItemTypeId = ItemTypeId(20284);
const LEFT_HAND: u8 = 6;

fn data_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn action_defs(version: ProtocolVersion) -> Vec<tfs_rust_lua::ActionDef> {
    let root = data_root();
    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(&root, version))
        .expect("data paths");
    load_action_scripts(&mut runtime, &root).expect("actions")
}

fn stackable(id: ItemTypeId) -> ItemType {
    let mut it = pickup_item_type(id);
    it.flags |= 1 << 7; // OTB FLAG_STACKABLE
    it
}

fn potion_world() -> (GameWorld, CreatureId, Position) {
    potion_world_for(ProtocolVersion::V860)
}

fn potion_world_for(version: ProtocolVersion) -> (GameWorld, CreatureId, Position) {
    register_lua_mutation_hooks();
    let mut world = minimal_world();
    world.mechanics = crate::formulas::Mechanics::for_version(version);
    let mut items = HashMap::new();
    for id in [
        HEALTH_POTION,
        ULTIMATE_HEALTH_POTION,
        GREAT_SPIRIT_POTION,
        SMALL_FLASK,
        LARGE_FLASK,
        BERSERK_POTION,
        MASTERMIND_POTION,
        BULLSEYE_POTION,
    ] {
        items.insert(id, stackable(id));
    }
    world.items_db = Arc::new(ItemDatabase {
        items,
        client_to_server: HashMap::new(),
    });

    let root = data_root();
    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(&root, version))
        .expect("data paths");
    load_data_lib(&runtime, &root).expect("data lib");
    runtime.register_data_lib_native().expect("native lib");
    let defs = load_action_scripts(&mut runtime, &root).expect("actions");
    let mut dispatcher = LuaEventDispatcher::new(runtime, MoveEventsRegistry::default());
    dispatcher.set_actions(crate::actions::ActionRegistry::from_defs(defs));
    world.events = std::rc::Rc::new(dispatcher);

    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(102));
    let mut player = test_player("Drinker", pos);
    player.level = 100;
    player.vocation_id = 8; // elite knight
    player.base.health = 100;
    player.base.max_health = 2000;
    player.mana = 0;
    player.max_mana = 2000;
    let cid = insert_player(&mut world, player);
    (world, cid, pos)
}

fn hold(world: &mut GameWorld, cid: CreatureId, id: ItemTypeId, count: u16) -> ItemId {
    let iid = world.items.insert(Item::new(id, count));
    world
        .internal_add_item_to_inventory_slot(cid, LEFT_HAND, iid)
        .expect("hand");
    iid
}

/// Use `item` from the left hand on the player standing at `pos`.
fn drink(world: &mut GameWorld, cid: CreatureId, item: ItemId, target: CreatureId, pos: Position) {
    let from = Position::new(0xFFFF, u16::from(LEFT_HAND), 0);
    assert!(crate::lua::scope::fire_on_use_action(
        world,
        cid,
        item,
        from,
        None,
        Some(target),
        pos,
        false,
    ));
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
fn potions_register_for_860_only() {
    let ids = |v| -> Vec<u16> {
        action_defs(v)
            .into_iter()
            .flat_map(|d| d.item_ids)
            .collect()
    };
    let v860 = ids(ProtocolVersion::V860);
    for id in [
        7876, 20266, 20268, 20236, 20237, 20239, 20238, 7642, 7643, 7644, 7439, 7440, 7443,
    ] {
        assert!(v860.contains(&id), "8.60 potion {id} has no action");
    }
    let v772 = ids(ProtocolVersion::V772);
    assert!(!v772.contains(&20266) && !v772.contains(&7643));
    assert!(!v772.contains(&7439));
    // 8.0: the skill potions only; health and mana potions are 8.1.
    let v800 = ids(ProtocolVersion::V800);
    for id in [7439, 7440, 7443] {
        assert!(v800.contains(&id), "8.0 skill potion {id} has no action");
    }
    assert!(!v800.contains(&20266) && !v800.contains(&7643) && !v800.contains(&7876));
}

/// 8.0 skill potions as the 2007 pages give them: Berserk +5 melee with fist, -10
/// shielding, 10 minutes ("Berserk Potion" rev 122775); Bullseye +5 distance for 30 minutes
/// ("Bullseye Potion" rev 127946); Mastermind for sorcerers and druids (rev 113724).
#[test]
fn skill_potions_on_800_use_the_2007_values() {
    use crate::player::combat::SkillNr;
    let (mut world, cid, pos) = potion_world_for(ProtocolVersion::V800);
    let level = |w: &GameWorld, s| w.creatures.player(cid).unwrap().skill_level(s);

    let potion = hold(&mut world, cid, BERSERK_POTION, 1);
    drink(&mut world, cid, potion, cid, pos);
    assert_eq!(level(&world, SkillNr::Sword), 15);
    assert_eq!(level(&world, SkillNr::Club), 15);
    assert_eq!(level(&world, SkillNr::Fist), 15, "fist too in 2007");
    assert_eq!(level(&world, SkillNr::Shielding), 0);
    assert_eq!(count_of(&world, BERSERK_POTION), 0);

    world.clock.server_ms += 2000;
    let mind = hold(&mut world, cid, MASTERMIND_POTION, 1);
    drink(&mut world, cid, mind, cid, pos);
    assert_eq!(
        count_of(&world, MASTERMIND_POTION),
        1,
        "knights may not drink it"
    );

    world.clock.server_ms += 2000;
    let eye = hold(&mut world, cid, BULLSEYE_POTION, 1);
    drink(&mut world, cid, eye, cid, pos);
    assert_eq!(level(&world, SkillNr::Distance), 15);
    assert_eq!(
        level(&world, SkillNr::Sword),
        10,
        "one slot: Bullseye replaces Berserk"
    );
    for _ in 0..(30 * 60 - 1) {
        world.process_skills();
    }
    assert_eq!(level(&world, SkillNr::Distance), 15);
    world.process_skills();
    assert_eq!(
        level(&world, SkillNr::Distance),
        10,
        "gone after 30 minutes"
    );
}

#[test]
fn health_potion_heals_and_leaves_a_small_flask() {
    let (mut world, cid, pos) = potion_world();
    let potion = hold(&mut world, cid, HEALTH_POTION, 2);
    drink(&mut world, cid, potion, cid, pos);
    let health = world.creatures.player(cid).unwrap().base.health;
    assert!(
        (225..=275).contains(&health),
        "100 + 125..175, got {health}"
    );
    assert_eq!(count_of(&world, HEALTH_POTION), 1);
    assert_eq!(count_of(&world, SMALL_FLASK), 1);
    // The flask goes into the free right hand, as 7.72 `CreateAtCreature` places a new
    // object, not onto the floor.
    let flask = world
        .items
        .values()
        .find(|i| i.item_type == SMALL_FLASK)
        .expect("flask");
    assert!(
        matches!(
            flask.parent,
            Some(crate::cylinder::Cylinder::Inventory { player_id, .. }) if player_id == cid
        ),
        "flask carried, got {:?}",
        flask.parent
    );
}

#[test]
fn great_spirit_potion_is_refused_to_a_knight() {
    let (mut world, cid, pos) = potion_world();
    let potion = hold(&mut world, cid, GREAT_SPIRIT_POTION, 1);
    drink(&mut world, cid, potion, cid, pos);
    let p = world.creatures.player(cid).unwrap();
    assert_eq!((p.base.health, p.mana), (100, 0));
    assert_eq!(count_of(&world, GREAT_SPIRIT_POTION), 1);
    assert_eq!(count_of(&world, LARGE_FLASK), 0);
}

#[test]
fn ultimate_health_potion_needs_level_130() {
    let (mut world, cid, pos) = potion_world();
    let potion = hold(&mut world, cid, ULTIMATE_HEALTH_POTION, 1);
    drink(&mut world, cid, potion, cid, pos);
    assert_eq!(world.creatures.player(cid).unwrap().base.health, 100);

    if let Some(p) = world.creatures.player_mut(cid) {
        p.level = 130;
    }
    drink(&mut world, cid, potion, cid, pos);
    let health = world.creatures.player(cid).unwrap().base.health;
    assert!(
        (750..=950).contains(&health),
        "100 + 650..850, got {health}"
    );
    assert_eq!(count_of(&world, ULTIMATE_HEALTH_POTION), 0);
    assert_eq!(count_of(&world, LARGE_FLASK), 1);
}

/// 8.0 skill potions: 10 minutes of skill changes ("Berserk Potion" rev 293639, "Bullseye
/// Potion" rev 293637, "Mastermind Potion" rev 293638), one slot, no flask.
#[test]
fn skill_potions_buff_for_ten_minutes() {
    use crate::player::combat::SkillNr;
    let (mut world, cid, pos) = potion_world();
    let level = |w: &GameWorld, s| w.creatures.player(cid).unwrap().skill_level(s);

    let potion = hold(&mut world, cid, BERSERK_POTION, 2);
    drink(&mut world, cid, potion, cid, pos);
    assert_eq!(level(&world, SkillNr::Sword), 15);
    assert_eq!(level(&world, SkillNr::Axe), 15);
    assert_eq!(level(&world, SkillNr::Fist), 10, "not fist");
    assert_eq!(level(&world, SkillNr::Shielding), 0);
    assert_eq!(count_of(&world, BERSERK_POTION), 1);
    assert_eq!(count_of(&world, SMALL_FLASK), 0, "no flask");

    // Mastermind is for sorcerers and druids.
    world.clock.server_ms += 2000;
    let mind = hold(&mut world, cid, MASTERMIND_POTION, 1);
    drink(&mut world, cid, mind, cid, pos);
    assert_eq!(count_of(&world, MASTERMIND_POTION), 1);
    assert_eq!(world.creatures.player(cid).unwrap().buff_magic(), 0);

    // Bullseye replaces Berserk.
    world.clock.server_ms += 2000;
    let eye = hold(&mut world, cid, BULLSEYE_POTION, 1);
    drink(&mut world, cid, eye, cid, pos);
    assert_eq!(level(&world, SkillNr::Distance), 15);
    assert_eq!(level(&world, SkillNr::Sword), 10);

    for _ in 0..599 {
        world.process_skills();
    }
    assert_eq!(level(&world, SkillNr::Distance), 15);
    world.process_skills();
    assert_eq!(
        level(&world, SkillNr::Distance),
        10,
        "gone after 10 minutes"
    );
}
