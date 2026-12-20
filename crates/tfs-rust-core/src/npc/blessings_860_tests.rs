//! The 8.60 blessers (`data/versions/860/npc/scripts`, written by
//! `tools/npc-blessings-860/build_blessings_860.py`) charge the 8.41 price by level from
//! TibiaWiki "Blessings" rev 317823; 7.72 keeps its 10,000 gold.

use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::enums::{Direction, WorldType};
use tfs_rust_common::{DataPaths, ItemTypeId, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_lua::LuaRuntime;

use super::events::{DialogueEvent, DialogueTrace};
use crate::container::Container;
use crate::creature::{CreatureKind, Npc, NpcRuntimeState, Outfit};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::item::Item;
use crate::test_support::{
    ensure_walkable_tile, insert_player, minimal_creature_base, minimal_world, sim_hero_player,
};

const BAG: u16 = 2853;

fn world_for(version: ProtocolVersion) -> GameWorld {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let items = ItemDatabase::load_ron(&root.join(format!("items/{}/items.ron", version.raw())))
        .expect("items.ron");
    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(&root, version))
        .expect("data paths");
    let npcs = runtime
        .load_npc_definitions(&root, &items)
        .expect("npc definitions");
    let mut world = minimal_world();
    world.mechanics = crate::formulas::Mechanics::for_version(version);
    world.items_db = Arc::new(items);
    world.npcs_db = Arc::new(npcs);
    world.clock.round_nr = 200;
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

fn hero(world: &mut GameWorld, level: i32, gold: i32) -> CreatureId {
    let mut p = sim_hero_player("Hero", Position::new(101, 100, 7));
    p.level = level;
    let cid = insert_player(world, p);
    let bag = world.items.insert(Item::new_single(BAG));
    world.container_registry.register(Container::new(bag, 20));
    if let Some(p) = world.creatures.player_mut(cid) {
        p.equipment_slots[2] = Some(bag);
    }
    world.player_create_money(cid, gold).expect("gold");
    cid
}

fn says(world: &mut GameWorld, npc: CreatureId, player: CreatureId, text: &str) -> Vec<String> {
    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, player, text, &mut t);
    t.events
        .into_iter()
        .filter_map(|e| match e {
            DialogueEvent::Say { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

/// Ask Norf for the spiritual shielding and accept; returns his offer and the gold paid.
fn buy_shielding(version: ProtocolVersion, level: i32) -> (String, u64) {
    let mut world = world_for(version);
    let npc = place_npc(&mut world, "Norf", Position::new(100, 100, 7));
    let gold = 30_000;
    let p = hero(&mut world, level, gold);
    says(&mut world, npc, p, "hi");
    let offer = says(&mut world, npc, p, "spiritual").join(" ");
    says(&mut world, npc, p, "yes");
    let left = world.player_count_money(p);
    (offer, gold as u64 - left)
}

#[test]
fn blessings_860_cost_by_level() {
    // Blessings rev 317823: 2,000 up to level 30, 200 * (level - 20) to 119, then 20,000.
    for (level, price) in [
        (8, 2000),
        (30, 2000),
        (31, 2200),
        (50, 6000),
        (119, 19800),
        (120, 20000),
        (300, 20000),
    ] {
        let (offer, paid) = buy_shielding(ProtocolVersion::V860, level);
        assert_eq!(paid, price, "level {level}: {offer}");
        assert!(
            offer.contains(&format!("sacrifice {price} gold")),
            "{offer}"
        );
    }
}

#[test]
fn blessings_772_keep_ten_thousand_gold() {
    let (offer, paid) = buy_shielding(ProtocolVersion::V772, 150);
    assert_eq!(paid, 10_000);
    assert!(offer.contains("10.000 gold"), "{offer}");
}

#[test]
fn hardcore_pvp_860_sells_blessings() {
    // Hardcore PvP rev 286592: blessings are sold on Hardcore PvP from 8.53.
    for (version, sold) in [
        (ProtocolVersion::V860, true),
        (ProtocolVersion::V772, false),
    ] {
        let mut world = world_for(version);
        world.settings.pvp.world_type = WorldType::PvpEnforced;
        let npc = place_npc(&mut world, "Norf", Position::new(100, 100, 7));
        let p = hero(&mut world, 50, 0);
        says(&mut world, npc, p, "hi");
        let reply = says(&mut world, npc, p, "blessing").join(" ");
        assert_eq!(
            !reply.contains("no more blessings"),
            sold,
            "{}: {reply}",
            version.raw()
        );
    }
}
