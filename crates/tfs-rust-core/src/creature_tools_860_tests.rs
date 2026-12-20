//! 7.8-7.9 creature tools and liquids run through the use dispatcher on 8.0 and 8.60:
//! skinning and dusting (`data/versions/800/scripts/actions/tools/skinning.lua`, 7.8) and the
//! 7.9 slime that cannot kill (`data/versions/800/scripts/actions/other/fluids.lua`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::enums::ConditionType;
use tfs_rust_common::{DataPaths, ItemTypeId, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_lua::{LuaRuntime, MoveEventsRegistry, load_action_scripts, load_data_lib};

use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::lua::scope::register_lua_mutation_hooks;
use crate::test_support::{bag_item_type, insert_player, pickup_item_type, test_player};
use crate::test_world::support::{ensure_walkable_tile, minimal_world};

const OBSIDIAN_KNIFE: ItemTypeId = ItemTypeId(5908);
const BLESSED_WOODEN_STAKE: ItemTypeId = ItemTypeId(5942);
const DEAD_DRAGON: ItemTypeId = ItemTypeId(4025);
const DEAD_DRAGON_ROTTED: ItemTypeId = ItemTypeId(4026);
const GREEN_DRAGON_LEATHER: ItemTypeId = ItemTypeId(5877);
const VIAL: ItemTypeId = ItemTypeId(2874);
const FLUID_SLIME: u16 = 6; // `const.h:100`
const LEFT_HAND: u8 = 6;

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

fn world_860(items: HashMap<ItemTypeId, tfs_rust_content::otb::ItemType>) -> GameWorld {
    world_for(ProtocolVersion::V860, items)
}

fn world_for(
    version: ProtocolVersion,
    items: HashMap<ItemTypeId, tfs_rust_content::otb::ItemType>,
) -> GameWorld {
    register_lua_mutation_hooks();
    let mut world = minimal_world();
    world.mechanics = crate::formulas::Mechanics::for_version(version);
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
    world
}

fn add_player(world: &mut GameWorld, pos: Position) -> CreatureId {
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(102));
    let mut player = test_player("Hunter", pos);
    player.base.health = 100;
    player.base.max_health = 100;
    insert_player(world, player)
}

fn hold(world: &mut GameWorld, cid: CreatureId, id: ItemTypeId, count: u16) -> ItemId {
    let iid = world.items.insert(Item::new(id, count));
    world
        .internal_add_item_to_inventory_slot(cid, LEFT_HAND, iid)
        .expect("hand");
    iid
}

fn use_with(
    world: &mut GameWorld,
    cid: CreatureId,
    item: ItemId,
    target_item: Option<ItemId>,
    target_creature: Option<CreatureId>,
    to: Position,
) -> bool {
    let from = Position::new(0xFFFF, u16::from(LEFT_HAND), 0);
    crate::lua::scope::fire_on_use_action(
        world,
        cid,
        item,
        from,
        target_item,
        target_creature,
        to,
        false,
    )
}

#[test]
fn skinning_registers_from_800() {
    for version in [ProtocolVersion::V800, ProtocolVersion::V860] {
        let ids = action_ids(version);
        assert!(ids.contains(&OBSIDIAN_KNIFE.get()) && ids.contains(&BLESSED_WOODEN_STAKE.get()));
    }
    let v772 = action_ids(ProtocolVersion::V772);
    assert!(!v772.contains(&OBSIDIAN_KNIFE.get()) && !v772.contains(&BLESSED_WOODEN_STAKE.get()));
}

/// "Skinning" rev 265644: the knife on a fresh body gives the product now and then, in the
/// knife's container, and the body rots one level either way.
#[test]
fn obsidian_knife_skins_a_dead_dragon() {
    let mut items = HashMap::new();
    items.insert(OBSIDIAN_KNIFE, pickup_item_type(OBSIDIAN_KNIFE));
    items.insert(GREEN_DRAGON_LEATHER, pickup_item_type(GREEN_DRAGON_LEATHER));
    for id in [DEAD_DRAGON, DEAD_DRAGON_ROTTED] {
        let mut c = bag_item_type(id);
        c.flags &= !(1 << 5); // not pickupable
        items.insert(id, c);
    }
    let mut world = world_860(items);
    let pos = Position::new(100, 100, 7);
    let cid = add_player(&mut world, pos);
    let knife = hold(&mut world, cid, OBSIDIAN_KNIFE, 1);
    let body_pos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, body_pos, ItemTypeId(102));

    // 5% a body (TFS 8.60's chance; the wiki gives none): 300 bodies all but surely yield one.
    let tries = 300;
    for _ in 0..tries {
        let body = world.items.insert(Item::new(DEAD_DRAGON, 1));
        world
            .internal_add_item_to_tile(body_pos, body, crate::cylinder::CylinderFlags::NO_LIMIT)
            .expect("body on tile");
        assert!(use_with(&mut world, cid, knife, Some(body), None, body_pos));
        assert_eq!(
            world.items.get(body).map(|i| i.item_type),
            Some(DEAD_DRAGON_ROTTED),
            "the body rots one level"
        );
        // A rotted body cannot be skinned again.
        assert!(!use_with(
            &mut world,
            cid,
            knife,
            Some(body),
            None,
            body_pos
        ));
    }
    let leathers = world
        .items
        .values()
        .filter(|i| i.item_type == GREEN_DRAGON_LEATHER)
        .count();
    assert!((1..tries).contains(&leathers), "{leathers} leathers");
}

/// "Skinning" rev 121730 (2007) and rev 265644 (2009): a body can be skinned from 10 seconds
/// after death, not before.
#[test]
fn a_body_cannot_be_skinned_in_its_first_10_seconds() {
    for version in [ProtocolVersion::V800, ProtocolVersion::V860] {
        let mut items = HashMap::new();
        items.insert(OBSIDIAN_KNIFE, pickup_item_type(OBSIDIAN_KNIFE));
        items.insert(GREEN_DRAGON_LEATHER, pickup_item_type(GREEN_DRAGON_LEATHER));
        let mut fresh = bag_item_type(DEAD_DRAGON);
        fresh.flags &= !(1 << 5);
        fresh.decay_time = 300;
        fresh.decay_to = i32::from(DEAD_DRAGON_ROTTED.get());
        items.insert(DEAD_DRAGON, fresh);
        let mut rotted = bag_item_type(DEAD_DRAGON_ROTTED);
        rotted.flags &= !(1 << 5);
        items.insert(DEAD_DRAGON_ROTTED, rotted);
        let mut world = world_for(version, items);
        let pos = Position::new(100, 100, 7);
        let cid = add_player(&mut world, pos);
        let knife = hold(&mut world, cid, OBSIDIAN_KNIFE, 1);
        let body_pos = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, body_pos, ItemTypeId(102));
        let body = world.items.insert(Item::new(DEAD_DRAGON, 1));
        world
            .internal_add_item_to_tile(body_pos, body, crate::cylinder::CylinderFlags::NO_LIMIT)
            .expect("body on tile");
        world.start_decay(body);

        let advance = |w: &mut GameWorld, secs: u32| {
            w.clock.round_nr += secs;
            w.clock.server_ms += u64::from(secs) * 1000;
        };
        advance(&mut world, 9);
        assert!(
            !use_with(&mut world, cid, knife, Some(body), None, body_pos),
            "{version:?}: 9 s after death"
        );
        assert_eq!(
            world.items.get(body).map(|i| i.item_type),
            Some(DEAD_DRAGON)
        );
        advance(&mut world, 2);
        assert!(
            use_with(&mut world, cid, knife, Some(body), None, body_pos),
            "{version:?}: 11 s after death"
        );
        assert_eq!(
            world.items.get(body).map(|i| i.item_type),
            Some(DEAD_DRAGON_ROTTED)
        );
    }
}

/// "Obsidian Knife" rev 128387 / 321494, "Ice Mammoth" rev 129041 / 319667: four cuts in a
/// row on an ice cube carve an ice mammoth; a failed cut breaks the cube.
#[test]
fn obsidian_knife_carves_ice_cubes() {
    const ICE_STAGES: [u16; 5] = [7441, 7442, 7444, 7445, 7446];
    for version in [ProtocolVersion::V800, ProtocolVersion::V860] {
        let mut items = HashMap::new();
        items.insert(OBSIDIAN_KNIFE, pickup_item_type(OBSIDIAN_KNIFE));
        for id in ICE_STAGES {
            items.insert(ItemTypeId(id), pickup_item_type(ItemTypeId(id)));
        }
        let mut world = world_for(version, items);
        let pos = Position::new(100, 100, 7);
        let cid = add_player(&mut world, pos);
        let knife = hold(&mut world, cid, OBSIDIAN_KNIFE, 1);
        let cube_pos = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, cube_pos, ItemTypeId(102));

        // 30% for the first cut: 200 cubes all but surely give both outcomes.
        let (mut shaped, mut broken) = (0, 0);
        for _ in 0..200 {
            let cube = world.items.insert(Item::new(ItemTypeId(7441), 1));
            world
                .internal_add_item_to_tile(cube_pos, cube, crate::cylinder::CylinderFlags::NO_LIMIT)
                .expect("cube on tile");
            assert!(use_with(&mut world, cid, knife, Some(cube), None, cube_pos));
            match world.items.get(cube).map(|i| i.item_type.get()) {
                Some(7442) => {
                    shaped += 1;
                    let _ = world.internal_remove_item_from_tile(cube_pos, cube, 1);
                }
                None => broken += 1,
                other => panic!("{version:?}: cube became {other:?}"),
            }
        }
        assert!(
            shaped > 0 && broken > 0,
            "{version:?}: {shaped} shaped, {broken} broken"
        );

        // Each later stage moves one step on, or breaks; the mammoth is the end.
        for (i, stage) in ICE_STAGES[1..4].iter().enumerate() {
            let next = ICE_STAGES[i + 2];
            let mut seen_next = false;
            for _ in 0..400 {
                let cube = world.items.insert(Item::new(ItemTypeId(*stage), 1));
                world
                    .internal_add_item_to_tile(
                        cube_pos,
                        cube,
                        crate::cylinder::CylinderFlags::NO_LIMIT,
                    )
                    .expect("cube on tile");
                assert!(use_with(&mut world, cid, knife, Some(cube), None, cube_pos));
                match world.items.get(cube).map(|i| i.item_type.get()) {
                    Some(id) if id == next => {
                        seen_next = true;
                        let _ = world.internal_remove_item_from_tile(cube_pos, cube, 1);
                    }
                    None => {}
                    other => panic!("{version:?}: {stage} became {other:?}"),
                }
            }
            assert!(seen_next, "{version:?}: {stage} never became {next}");
        }
        let mammoth = world.items.insert(Item::new(ItemTypeId(7446), 1));
        world
            .internal_add_item_to_tile(cube_pos, mammoth, crate::cylinder::CylinderFlags::NO_LIMIT)
            .expect("mammoth on tile");
        assert!(!use_with(
            &mut world,
            cid,
            knife,
            Some(mammoth),
            None,
            cube_pos
        ));
    }
}

/// 7.9 (TibiaWiki "Updates/7.9"): drinking slime poisons like a poison field and stops
/// before the character dies.
#[test]
fn slime_poison_cannot_kill_on_860() {
    slime_poison_cannot_kill(ProtocolVersion::V860);
}

/// The 7.9 slime on 8.0 ("Updates/7.9" rev 128289, "Slime (Liquid)" rev 113953, both 2007).
#[test]
fn slime_poison_cannot_kill_on_800() {
    slime_poison_cannot_kill(ProtocolVersion::V800);
}

fn slime_poison_cannot_kill(version: ProtocolVersion) {
    let mut items = HashMap::new();
    let mut vial = pickup_item_type(VIAL);
    vial.group = tfs_rust_content::otb::ItemType::GROUP_FLUID;
    items.insert(VIAL, vial);
    let mut world = world_for(version, items);
    let pos = Position::new(100, 100, 7);
    let cid = add_player(&mut world, pos);
    if let Some(p) = world.creatures.player_mut(cid) {
        p.base.health = 20;
    }
    let vial = hold(&mut world, cid, VIAL, FLUID_SLIME);
    if let Some(it) = world.items.get_mut(vial) {
        it.set_fluid_type(FLUID_SLIME);
    }
    assert!(use_with(&mut world, cid, vial, None, Some(cid), pos));
    let poison = |w: &GameWorld| {
        w.creatures
            .player(cid)
            .unwrap()
            .base
            .active_conditions
            .iter()
            .find(|c| c.ctype == ConditionType::Poison)
            .cloned()
    };
    let armed = poison(&world).expect("slime poisons");
    assert!(armed.non_lethal);
    assert!(matches!(
        armed.data,
        crate::condition::ConditionData::Damage {
            total_rank: 100,
            ..
        }
    ));
    for _ in 0..2000 {
        world.process_skills();
        if poison(&world).is_none() {
            break;
        }
    }
    let p = world.creatures.player(cid).unwrap();
    assert!(
        p.base.health >= 1 && !p.base.is_dead,
        "health {}",
        p.base.health
    );
    assert!(poison(&world).is_none(), "the poison ended");
}
