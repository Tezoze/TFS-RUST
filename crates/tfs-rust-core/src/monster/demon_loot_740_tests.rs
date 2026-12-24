//! docs/740.md: 7.4 demons drop 1 to 6 coconuts, about 40% of the time. Real items and
//! monster files, counted in the corpses.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::data_paths::DataPaths;
use tfs_rust_common::enums::BloodType;
use tfs_rust_common::{ItemTypeId, MechanicsVersion, Position};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::monster_lua::load_monster_paths;

use crate::test_support::{ensure_walkable_tile, minimal_world};

const COCONUT: ItemTypeId = ItemTypeId(3589);
const DEMONS: u16 = 5000;

/// Kills `DEMONS` demons and counts the corpses by their number of coconuts.
fn coconuts_per_corpse(version: MechanicsVersion) -> BTreeMap<u16, u32> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let items = ItemDatabase::load_version(&root, version).expect("items");
    let monsters =
        load_monster_paths(&DataPaths::for_version(&root, version), &items).expect("monsters");
    let mut world = minimal_world();
    world.mechanics = crate::formulas::Mechanics::for_version(version);
    world.items_db = Arc::new(items);
    world.monsters_db = Arc::new(monsters);
    world.seed_parity_rng(42);

    let mut corpses = BTreeMap::new();
    for n in 0..DEMONS {
        let pos = Position::new(100 + n % 100 * 2, 100 + n / 100 * 2, 7);
        ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
        let id = world
            .lua_script_create_monster("Demon", pos.x, pos.y, pos.z, false, true, 0)
            .expect("create")
            .expect("placed");
        let cid = world.resolve_creature_u64(id).expect("demon");
        let demon = world.creatures.monster(cid).expect("monster");
        let (corpse_type, inventory) = (demon.corpse_id, demon.inventory.clone());
        world.drop_monster_corpse(pos, corpse_type, BloodType::Fire, &inventory);
        let corpse = world
            .map
            .get_tile(pos)
            .expect("tile")
            .body()
            .down_items()
            .iter()
            .copied()
            .find(|&i| {
                world
                    .items
                    .get(i)
                    .is_some_and(|i| i.item_type == corpse_type)
            })
            .expect("corpse");
        world.hydrate_container_if_needed(corpse);
        // Most loot lies in a bag inside the corpse.
        let mut coconuts = 0;
        let mut open = vec![corpse];
        while let Some(id) = open.pop() {
            if let Some(container) = world.container_registry.get(id) {
                open.extend(&container.items);
            }
            let item = world.items.get(id).expect("item");
            if item.item_type == COCONUT {
                coconuts += item.count;
            }
        }
        *corpses.entry(coconuts).or_default() += 1;
    }
    corpses
}

#[test]
fn demons_drop_coconuts_only_in_740() {
    let old = coconuts_per_corpse(MechanicsVersion::V740);
    let with: u32 = old.iter().filter(|(n, _)| **n > 0).map(|(_, c)| c).sum();
    assert!((1900..=2100).contains(&with), "{with} of {DEMONS}: {old:?}");
    assert_eq!(
        old.keys().copied().collect::<Vec<_>>(),
        [0, 1, 2, 3, 4, 5, 6]
    );

    let base = coconuts_per_corpse(tfs_rust_common::ProtocolVersion::V772.into());
    assert_eq!(base, BTreeMap::from([(0, u32::from(DEMONS))]));
}
