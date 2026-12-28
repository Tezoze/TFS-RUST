//! Quest chests from the click to the reward, with the shipped script
//! (`data/scripts/actions/map/quests.lua`) and the shipped items. That every chest on the maps
//! has a row is checked in `crates/tfs-rust-lua/tests/quest_chests.rs`.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::{DataPaths, ItemTypeId, Position, ProtocolVersion, remere_attr};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_lua::{LuaRuntime, MoveEventsRegistry, load_action_scripts, load_data_lib};

use crate::cylinder::{Cylinder, CylinderFlags};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::item::attributes::CustomAttrValue;
use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::lua::scope::{fire_on_use_action, register_lua_mutation_hooks};
use crate::test_support::{insert_player, test_player};
use crate::test_world::support::{ensure_walkable_tile, minimal_world};

const CHEST: ItemTypeId = ItemTypeId(2472);
const COPPER_KEY: ItemTypeId = ItemTypeId(2970);
const BAG: ItemTypeId = ItemTypeId(2853);
const COOKIE: ItemTypeId = ItemTypeId(3598);

fn quest_world() -> GameWorld {
    register_lua_mutation_hooks();
    let version = ProtocolVersion::V772;
    let mut world = minimal_world();
    world.mechanics = crate::formulas::Mechanics::for_version(version);
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    world.items_db = Arc::new(ItemDatabase::load_version(&data, version).expect("items"));

    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(&data, version))
        .expect("data paths");
    load_data_lib(&runtime, &data).expect("data lib");
    runtime.register_data_lib_native().expect("native lib");
    let defs = load_action_scripts(&mut runtime, &data).expect("actions");
    let mut dispatcher = LuaEventDispatcher::new(runtime, MoveEventsRegistry::default());
    dispatcher.set_actions(crate::actions::ActionRegistry::from_defs(defs));
    world.events = std::rc::Rc::new(dispatcher);
    world
}

fn quester(world: &mut GameWorld, name: &str) -> CreatureId {
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(102));
    let mut player = test_player(name, pos);
    player.capacity = 1_000_000;
    insert_player(world, player)
}

/// Use a chest with this action id. `false`: no script took it.
fn open(world: &mut GameWorld, player: CreatureId, action_id: u16) -> bool {
    open_at(world, player, action_id, Position::new(101, 100, 7))
}

fn open_at(world: &mut GameWorld, player: CreatureId, action_id: u16, pos: Position) -> bool {
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(102));
    let mut chest = Item::new_single(CHEST);
    chest.set_action_id(action_id);
    let chest = world.items.insert(chest);
    let chest = world
        .internal_add_item_to_tile(pos, chest, CylinderFlags::NO_LIMIT)
        .expect("chest");
    fire_on_use_action(world, player, chest, pos, None, None, pos, false)
}

fn count_of(world: &GameWorld, id: ItemTypeId) -> u32 {
    let of_type = world.items.values().filter(|i| i.item_type == id);
    of_type.map(|i| u32::from(i.count.max(1))).sum()
}

#[test]
fn a_chest_gives_its_reward_once() {
    let mut world = quest_world();
    let player = quester(&mut world, "Quester");
    // Quest 14: key 3800.
    assert!(open(&mut world, player, 1014));
    let key = world.items.values().find(|i| i.item_type == COPPER_KEY);
    let attributes = key.expect("key").attributes.as_ref().expect("key number");
    assert_eq!(
        attributes.get_custom_attribute(remere_attr::KEYNUMBER),
        Some(&CustomAttrValue::Integer(3800))
    );
    assert_eq!(world.player_get_storage(player, 14), 1);

    assert!(open(&mut world, player, 1014));
    assert_eq!(count_of(&world, COPPER_KEY), 1, "the chest is empty now");
}

/// `UseChest` only asks whether the quest value is 0. NPCs set 0 when a player lost the thing.
#[test]
fn a_chest_gives_again_when_its_quest_value_is_0() {
    let mut world = quest_world();
    let player = quester(&mut world, "Quester");
    assert!(open(&mut world, player, 1014));
    world.player_set_storage(player, 14, 0).expect("set");
    assert!(open(&mut world, player, 1014));
    assert_eq!(count_of(&world, COPPER_KEY), 2);
    assert_eq!(world.player_get_storage(player, 14), 1);
}

#[test]
fn a_bag_from_a_chest_holds_its_things() {
    let mut world = quest_world();
    let player = quester(&mut world, "Quester");
    // Quest 15: a bag with 20 and 7 cookies and a copper key.
    assert!(open(&mut world, player, 1015));
    assert_eq!(count_of(&world, BAG), 1);
    assert_eq!(count_of(&world, COOKIE), 27);
    assert_eq!(count_of(&world, COPPER_KEY), 1);
    assert_eq!(world.player_get_storage(player, 15), 1);
}

/// An item as `quest_rewards_772.txt` writes it.
fn describe(world: &GameWorld, id: ItemId) -> String {
    let item = &world.items[id];
    let kind = &world.items_db.items[&item.item_type];
    let mut out = item.item_type.to_string();
    if kind.is_fluid_container() {
        if item.get_sub_type(kind) > 0 {
            write!(out, " liquid={}", item.get_sub_type(kind)).unwrap();
        }
    } else if kind.stackable() && item.count > 1 {
        write!(out, " amount={}", item.count).unwrap();
    }
    let attributes = item.attributes.as_deref();
    let key = attributes.and_then(|a| a.get_custom_attribute(remere_attr::KEYNUMBER));
    if let Some(CustomAttrValue::Integer(number)) = key {
        write!(out, " key={number}").unwrap();
    }
    if item.charges() > 0 {
        write!(out, " charges={}", item.charges()).unwrap();
    }
    if !item.text().is_empty() {
        let text = item.text().replace('"', "\\\"").replace('\n', "\\n");
        write!(out, " text=\"{text}\"").unwrap();
    }
    if let Some(bag) = world.container_registry.get(id)
        && !bag.items.is_empty()
    {
        let inside: Vec<_> = bag.items.iter().map(|&i| describe(world, i)).collect();
        write!(out, " [{}]", inside.join(", ")).unwrap();
    }
    out
}

/// Every reward as the player gets it, against the chests of the original 7.72 map.
#[test]
fn every_reward_is_the_one_of_the_original_map() {
    let mut world = quest_world();
    let mut wrong = Vec::new();
    let rows = include_str!("quest_rewards_772.txt")
        .lines()
        .filter(|l| !l.starts_with('#'));
    let mut checked = 0;
    for row in rows {
        let (quest, reward) = row.split_once(": ").expect("row");
        let (quest, pos) = match quest.split_once(" @") {
            None => (quest, Position::new(101, 100, 7)),
            Some((quest, at)) => {
                let n: Vec<u16> = at.split(',').map(|n| n.parse().unwrap()).collect();
                (quest, Position::new(n[0], n[1], n[2] as u8))
            }
        };
        let quest: u16 = quest.parse().expect("quest number");
        let player = quester(&mut world, &format!("Quester {checked}"));
        let old: HashSet<ItemId> = world.items.keys().collect();
        assert!(open_at(&mut world, player, 1000 + quest, pos), "{quest}");
        // The top of what is new: not the chest, and nothing inside another new item.
        let new: Vec<ItemId> = world.items.keys().filter(|i| !old.contains(i)).collect();
        let got: Vec<String> = new
            .iter()
            .filter(|&&i| world.items[i].item_type != CHEST)
            .filter(|&&i| {
                !matches!(world.items[i].parent, Some(Cylinder::Container { item_id, .. }) if new.contains(&item_id))
            })
            .map(|&i| describe(&world, i))
            .collect();
        if got != [reward] {
            wrong.push(format!(
                "quest {quest}: {got:?}, the original gives {reward}"
            ));
        }
        assert_eq!(world.player_get_storage(player, quest.into()), 1, "{quest}");
        checked += 1;
    }
    assert_eq!(checked, 226);
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
