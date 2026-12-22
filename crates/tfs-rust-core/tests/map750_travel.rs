//! On the 7.5 map every NPC that travels lands its passengers on a field they can stand on
//! (`map750-travel.ron`), and nobody is put out of a house into a wall.

use std::collections::HashSet;
use std::path::PathBuf;

use slotmap::SlotMap;
use tfs_rust_common::{DataPaths, Position, ProtocolVersion};
use tfs_rust_content::pipeline;
use tfs_rust_content::spawns::SpawnEntry;
use tfs_rust_core::map::Map;
use tfs_rust_lua::LuaRuntime;

type Xyz = (i32, i32, i32);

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

    let from_scripts: HashSet<Xyz> = scripts.all_destinations().iter().map(|d| d.1).collect();
    for (from, to) in content.travel.iter() {
        assert!(from_scripts.contains(&from), "no NPC travels to {from:?}");
        assert!(!stands(from), "{from:?} needs no other place");
        assert!(stands(to), "{to:?} is blocked");
    }

    let spawned: HashSet<String> = content
        .map
        .spawn_zones
        .iter()
        .flat_map(|z| &z.entries)
        .filter_map(|e| match e {
            SpawnEntry::Npc { name, .. } => Some(name.to_lowercase()),
            _ => None,
        })
        .collect();
    assert!(spawned.contains("captain bluebear"));
    let blocked: Vec<_> = npcs
        .all_destinations()
        .into_iter()
        .filter(|(npc, to)| spawned.contains(&npc.to_lowercase()) && !stands(*to))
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
