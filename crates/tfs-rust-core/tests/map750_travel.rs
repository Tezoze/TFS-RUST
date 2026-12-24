//! On the 7.5 map every NPC that travels lands its passengers on a field they can stand on
//! (`map750-travel.ron`), and nobody is put out of a house into a wall.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use slotmap::SlotMap;
use tfs_rust_common::{DataPaths, Position, ProtocolVersion};
use tfs_rust_content::pipeline;
use tfs_rust_content::spawns::SpawnEntry;
use tfs_rust_core::map::Map;
use tfs_rust_lua::LuaRuntime;

type Xyz = (i32, i32, i32);

const GHOST_SHIP: Xyz = (33319, 32170, 6);
const CAPTAINS: [&str; 10] = [
    "captain bluebear",
    "captain greyhound",
    "captain seagull",
    "captain seahorse",
    "captain fearless",
    "captain sinbeard",
    "captain jack",
    "petros",
    "charles",
    "pemaret",
];

#[tokio::test]
async fn travellers_and_house_guests_can_stand_on_the_75_map() {
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let version = ProtocolVersion::V772.into();
    let content = pipeline::load_all(&data, Some("world/map750.otbm"), version)
        .await
        .expect("content");
    let mut lua = LuaRuntime::new().expect("lua");
    lua.set_data_paths(DataPaths::for_version(&data, version))
        .expect("paths");
    let scripts = lua
        .load_npc_definitions(&data, &content.items)
        .expect("npcs");
    lua.set_npc_travel(content.travel.clone());
    let npcs = lua
        .load_npc_definitions(&data, &content.items)
        .expect("npcs");

    let mut items = SlotMap::with_key();
    let map = Map::from_otbm(content.otbm, &content.items, &mut items).expect("map");
    let stands = |(x, y, z): Xyz| map.is_walkable(Position::new(x as u16, y as u16, z as u8));

    // On a deck with a gangway, more fields of the same floor are in reach than a cabin has.
    let connected = |start: Xyz| {
        let (mut seen, mut next) = (HashSet::from([start]), vec![start]);
        while let Some((x, y, z)) = next.pop() {
            for (dx, dy) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (dx, dy))) {
                let to = (x + dx, y + dy, z);
                if stands(to) && seen.insert(to) {
                    next.push(to);
                }
            }
            if seen.len() >= 50 {
                return true;
            }
        }
        false
    };

    let from_scripts: HashSet<Xyz> = scripts.all_destinations().iter().map(|d| d.1).collect();
    for (from, to) in content.travel.iter() {
        assert!(from_scripts.contains(&from), "no NPC travels to {from:?}");
        assert_ne!(from, to);
        assert!(stands(to), "{to:?} is blocked");
        // Not in a ship's cabin or hold. The ghost ship is out at sea.
        assert!(to == GHOST_SHIP || connected(to), "{to:?} is shut in");
    }

    let homes: HashMap<String, Xyz> = content
        .map
        .spawn_zones
        .iter()
        .flat_map(|z| &z.entries)
        .filter_map(|e| match e {
            SpawnEntry::Npc { name, position, .. } => {
                let home = (position.x.into(), position.y.into(), position.z.into());
                Some((name.to_lowercase(), home))
            }
            _ => None,
        })
        .collect();
    for captain in CAPTAINS {
        let home = homes[captain];
        assert!(connected(home), "{captain} is shut in at {home:?}");
    }
    let blocked: Vec<_> = npcs
        .all_destinations()
        .into_iter()
        .filter(|(npc, to)| homes.contains_key(&npc.to_lowercase()) && !stands(*to))
        .collect();
    assert!(blocked.is_empty(), "blocked destinations: {blocked:?}");

    let tibianic = content.houses.iter().find(|h| h.id == 122).expect("house");
    assert!(map.is_walkable(tibianic.entry), "{:?}", tibianic.entry);
    let inside = map
        .house_tiles
        .iter()
        .any(|t| t.0 == 122 && t.1 == tibianic.entry);
    assert!(!inside, "the entry is inside the house");
}
