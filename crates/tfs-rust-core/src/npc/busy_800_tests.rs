//! 7.8 busy captains and 7.9 busy healers on the 8.0 server
//! (`data/versions/800/npc/lib/busy_800.lua`): "Please bring me to <city>" travels at once
//! while the captain talks to someone else (premium only), and healers heal while busy.
//! The 7.72 server keeps the old busy answer.

use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::enums::Direction;
use tfs_rust_common::{DataPaths, ItemTypeId, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_lua::LuaRuntime;

use super::events::DialogueTrace;
use crate::container::Container;
use crate::creature::{CreatureKind, Npc, NpcRuntimeState, Outfit};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::item::Item;
use crate::test_support::{
    ensure_walkable_tile, insert_player, minimal_creature_base, minimal_world, sim_hero_player,
};

const BAG: u16 = 2853;
const CARLIN: Position = Position {
    x: 32387,
    y: 31821,
    z: 6,
};

fn world_for(version: ProtocolVersion) -> GameWorld {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let items = ItemDatabase::load_version(&root, version).expect("items.ron");
    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(&root, version))
        .expect("data paths");
    let npcs = runtime
        .load_npc_definitions(&root, &items)
        .expect("npc definitions");
    let mut world = minimal_world();
    world.codec = tfs_rust_net::Codec::from_version(version).expect("codec");
    world.mechanics = crate::formulas::Mechanics::for_version(version);
    world.items_db = Arc::new(items);
    world.npcs_db = Arc::new(npcs);
    world.clock.round_nr = 200;
    ensure_walkable_tile(&mut world.map, CARLIN, ItemTypeId(100));
    world
}

fn place_npc(world: &mut GameWorld, name: &str, pos: Position) -> CreatureId {
    for dx in -2..=2 {
        for dy in -2..=2 {
            let p = Position::new(
                (i32::from(pos.x) + dx) as u16,
                (i32::from(pos.y) + dy) as u16,
                7,
            );
            ensure_walkable_tile(&mut world.map, p, ItemTypeId(100));
        }
    }
    let def = world.npcs_db.get_by_name(name).cloned().expect("npc");
    let policy = def.dialogue.as_ref().expect("dialogue").policy;
    let mut base = minimal_creature_base();
    base.name = def.name.clone();
    base.position = pos;
    base.direction = Direction::South;
    base.health = 100;
    base.max_health = 100;
    base.outfit = Outfit::default();
    let cid = world.creatures.insert(CreatureKind::Npc(Npc {
        base,
        definition: def.id,
        speech_bubble: def.speech_bubble,
        wire_id: 0,
        runtime: NpcRuntimeState::at_home(pos, def.movement.radius, policy),
    }));
    world.map.register_creature_at(pos, cid);
    cid
}

fn player(world: &mut GameWorld, name: &str, x: u16, premium: bool, gold: i32) -> CreatureId {
    let mut p = sim_hero_player(name, Position::new(x, 100, 7));
    p.base.name = name.into();
    if premium {
        p.premium_ends_at = u32::MAX;
    }
    let cid = insert_player(world, p);
    world
        .map
        .register_creature_at(Position::new(x, 100, 7), cid);
    let bag = world.items.insert(Item::new_single(BAG));
    world.container_registry.register(Container::new(bag, 20));
    if let Some(p) = world.creatures.player_mut(cid) {
        p.equipment_slots[2] = Some(bag);
    }
    if gold > 0 {
        world.player_create_money(cid, gold).expect("gold");
    }
    cid
}

fn say(world: &mut GameWorld, npc: CreatureId, player: CreatureId, text: &str) {
    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, player, text, &mut t);
}

fn focus(world: &GameWorld, npc: CreatureId) -> Option<CreatureId> {
    world.creatures.npc(npc).and_then(|n| n.runtime.focus)
}

fn position(world: &GameWorld, cid: CreatureId) -> Position {
    world.creatures.get(cid).expect("creature").base().position
}

/// Captain Bluebear is talking to Hero; Other asks to be brought to Carlin (110 gold).
fn busy_passage(version: ProtocolVersion, premium: bool) -> (GameWorld, CreatureId, CreatureId) {
    let mut world = world_for(version);
    let npc = place_npc(&mut world, "Captain Bluebear", Position::new(100, 100, 7));
    let hero = player(&mut world, "Hero", 101, true, 0);
    let other = player(&mut world, "Other", 102, premium, 500);
    say(&mut world, npc, hero, "hi");
    assert_eq!(focus(&world, npc), Some(hero));
    say(&mut world, npc, other, "Please bring me to Carlin");
    assert_eq!(
        focus(&world, npc),
        Some(hero),
        "the captain goes on with Hero"
    );
    (world, npc, other)
}

#[test]
fn busy_captain_brings_a_premium_player_on_800() {
    let (world, _, other) = busy_passage(ProtocolVersion::V800, true);
    assert_eq!(position(&world, other), CARLIN);
    assert_eq!(world.player_count_money(other), 390);
}

#[test]
fn busy_captain_only_serves_premium_players() {
    let (world, _, other) = busy_passage(ProtocolVersion::V800, false);
    assert_eq!(position(&world, other), Position::new(102, 100, 7));
    assert_eq!(world.player_count_money(other), 500);
}

#[test]
fn busy_captain_keeps_players_waiting_on_772() {
    let (world, _, other) = busy_passage(ProtocolVersion::V772, true);
    assert_eq!(position(&world, other), Position::new(102, 100, 7));
    assert_eq!(world.player_count_money(other), 500);
}

/// Hero talks to the healer; Other, badly hurt, asks for healing.
fn busy_heal(version: ProtocolVersion, healer: &str) -> i32 {
    let mut world = world_for(version);
    let npc = place_npc(&mut world, healer, Position::new(100, 100, 7));
    let hero = player(&mut world, "Hero", 101, false, 0);
    let other = player(&mut world, "Other", 102, false, 0);
    if let Some(p) = world.creatures.player_mut(other) {
        p.base.max_health = 185;
        p.base.health = 20;
    }
    say(&mut world, npc, hero, "hi");
    assert_eq!(focus(&world, npc), Some(hero), "{healer}");
    say(&mut world, npc, other, "heal");
    assert_eq!(focus(&world, npc), Some(hero), "{healer}");
    world.creatures.get(other).expect("other").base().health
}

/// Cipfried has 7.72 BUSY heal rules behind his BUSY Nop; Maealil has none.
#[test]
fn healers_heal_while_busy_on_800() {
    for healer in ["Cipfried", "Maealil"] {
        // Cipfried heals to 65 hit points, Maealil to 40.
        assert!(
            busy_heal(ProtocolVersion::V800, healer) >= 40,
            "{healer} heals while busy"
        );
        assert_eq!(
            busy_heal(ProtocolVersion::V772, healer),
            20,
            "{healer} on 7.72"
        );
    }
}

/// The fastest NPC of 7.72 has 40 and most have 10. 100, the usual number of TFS, is almost three times too fast.
#[test]
fn no_npc_walks_faster_than_those_of_7_72() {
    for version in [
        ProtocolVersion::V772,
        ProtocolVersion::V800,
        ProtocolVersion::V860,
    ] {
        let world = world_for(version);
        assert!(world.npcs_db.len() > 300, "{version:?}");
        let fast: Vec<_> = world
            .npcs_db
            .iter()
            .filter(|npc| npc.movement.speed > 40)
            .map(|npc| (&npc.name, npc.movement.speed))
            .collect();
        assert!(fast.is_empty(), "{version:?}: {fast:?}");
    }
}
