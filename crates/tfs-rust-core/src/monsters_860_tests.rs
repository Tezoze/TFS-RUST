//! The 8.x monsters of `data/versions/860/monster` (7.8 to 8.60): every file is understood in
//! full, and every monster lives and fights in an 8.60 world.

use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::{DataPaths, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::monsters::{MonsterDatabase, MonsterSpellNode, MonsterType};

use crate::creature::MonsterSpell;
use crate::test_support::{beat_driven_test_world, insert_player, lay_arena_tiles, test_player};

/// Outfits, effects and missiles in the 8.60 client's `Tibia.dat`
/// (docs/860/CLIENT_860_SEND.md).
const OUTFITS: i32 = 367;
const EFFECTS: u8 = 70;
const MISSILES: u8 = 42;

fn data() -> (Arc<ItemDatabase>, Arc<MonsterDatabase>) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let items = ItemDatabase::load_version(&root, ProtocolVersion::V860).expect("items");
    let paths = DataPaths::for_version(&root, ProtocolVersion::V860);
    let monsters = MonsterDatabase::load_paths(&paths, &items).expect("monsters");
    (Arc::new(items), Arc::new(monsters))
}

fn is_new(m: &MonsterType) -> bool {
    std::fs::read_to_string(&m.filename)
        .expect("monster file")
        .starts_with("-- 8.60 creature")
}

fn check_spell(name: &str, node: &MonsterSpellNode, db: &MonsterDatabase) {
    let kind = &node.attributes["name"];
    if kind == "melee" {
        return;
    }
    let spell = MonsterSpell::try_from_node(node)
        .unwrap_or_else(|| panic!("{name}: the server has no monster spell {kind}"));
    assert!(spell.delay > 0, "{name}: {kind} is never cast");
    for (key, value) in &node.attribute_children {
        let (id, last) = match key.as_str() {
            "areaeffect" => (spell.area_effect, EFFECTS),
            _ => (spell.shoot_effect, MISSILES),
        };
        assert!(
            id.is_some_and(|id| (1..=last).contains(&id)),
            "{name}: {key} {value}"
        );
    }
    if let Some(other) = node.attributes.get("monster") {
        assert!(
            db.get_by_name(other).is_some(),
            "{name}: turns into {other}"
        );
    }
}

#[test]
fn every_new_monster_file_is_understood() {
    let (items, db) = data();
    let new: Vec<_> = db.monsters.iter().filter(|(_, m)| is_new(m)).collect();
    assert!(new.len() > 200, "{}", new.len());
    for (name, m) in new {
        assert!(m.health_max > 0 && m.health_now == m.health_max, "{name}");
        assert!((0..=OUTFITS).contains(&m.outfit.look_type), "{name}");
        if m.outfit.corpse_id != 0 {
            assert!(
                items.items.contains_key(&m.outfit.corpse_id.into()),
                "{name}: corpse"
            );
        }
        for node in m.attack_spells.iter().chain(&m.defenses.spells) {
            check_spell(name, node, &db);
        }
        for s in &m.summons {
            assert!(
                db.get_by_name(&s.name).is_some(),
                "{name}: summons {}",
                s.name
            );
        }
    }
}

/// A minute next to a player each: nothing panics, and those that are hostile and can hurt do.
#[test]
fn every_new_monster_fights_a_player() {
    let (items, db) = data();
    let mut harmless = Vec::new();
    for (name, m) in db.monsters.iter().filter(|(_, m)| is_new(m)) {
        let mut world = beat_driven_test_world();
        world.mechanics = crate::formulas::Mechanics::for_version(ProtocolVersion::V860);
        world.items_db = Arc::clone(&items);
        world.monsters_db = Arc::clone(&db);
        let at = Position::new(100, 100, 7);
        lay_arena_tiles(&mut world.map, at.x, at.y, 9, at.z, 102.into());
        let mut hero = test_player("Hero", at);
        hero.base.health = 10_000_000;
        hero.base.max_health = 10_000_000;
        let hero = insert_player(&mut world, hero);
        world.map.register_creature_at(at, hero);
        world
            .lua_script_create_monster(name, at.x + 2, at.y, at.z, false, true, 0)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
            .unwrap_or_else(|| panic!("{name} does not spawn"));
        for _ in 0..1200 {
            world.advance_beat(50);
        }
        let lost = 10_000_000 - world.creatures.get(hero).expect("hero").base().health;
        if m.flags.is_hostile && lost == 0 {
            harmless.push(name.as_str());
        }
    }
    harmless.sort_unstable();
    // No attack that does damage (map objects and pets), or one that only runs away.
    assert_eq!(
        harmless,
        [
            "deaththrower",
            "green frog",
            "pillar",
            "seagull",
            "servant golem",
            "silver rabbit",
            "wisp"
        ]
    );
}
