//! Every creature look, magic effect and missile in the data of 8.0 and 8.60 exists in that version's client. One it
//! does not have stops the client, so the server leaves it out as well (`Codec::client_limits`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use tfs_rust_common::{ConnId, DataPaths, ItemTypeId, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::monsters::MonsterDatabase;
use tfs_rust_net::codec::ClientLimits;

use crate::creature::{MonsterSpell, Outfit};
use crate::game_world::GameWorld;
use crate::test_support::{insert_spectator_player, minimal_world, test_player};

const CONN: ConnId = ConnId(7);
const HERE: Position = Position {
    x: 100,
    y: 100,
    z: 7,
};
const VERSIONS: [ProtocolVersion; 2] = [ProtocolVersion::V800, ProtocolVersion::V860];

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn limits(version: ProtocolVersion) -> ClientLimits {
    let codec = tfs_rust_net::Codec::from_version(version).expect("codec");
    codec.client_limits().expect("limits")
}

#[test]
fn the_client_has_every_look_effect_and_missile_of_the_monsters_and_items() {
    for version in VERSIONS {
        let client = limits(version);
        let items = ItemDatabase::load_version(&data(), version).expect("items");
        let paths = DataPaths::for_version(data(), version);
        let monsters = MonsterDatabase::load_paths(&paths, &items).expect("monsters");
        let (mut seen, mut wrong) = (0, Vec::new());
        for (name, m) in &monsters.monsters {
            if m.outfit.look_type > i32::from(client.looks) {
                wrong.push(format!("{name}: look {}", m.outfit.look_type));
            }
            for node in m.attack_spells.iter().chain(&m.defenses.spells) {
                let Some(spell) = MonsterSpell::try_from_node(node) else {
                    continue;
                };
                seen += 1;
                if spell.area_effect.is_some_and(|id| id > client.effects)
                    || spell.shoot_effect.is_some_and(|id| id > client.missiles)
                {
                    wrong.push(format!("{name}: {:?}", node.attribute_children));
                }
            }
        }
        for item in items.items.values() {
            if item.shoot_effect.is_some_and(|id| id > client.missiles) {
                wrong.push(format!("{}: missile {:?}", item.name, item.shoot_effect));
            }
        }
        assert!(seen > 300, "{seen} monster spells");
        assert!(wrong.is_empty(), "{version:?}\n{}", wrong.join("\n"));
    }
}

/// The files a version uses, by their path below its folder: the newest layer wins.
fn files(version: ProtocolVersion) -> BTreeMap<PathBuf, PathBuf> {
    fn add(root: &Path, dir: &Path, files: &mut BTreeMap<PathBuf, PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let below = path.strip_prefix(root).expect("below").to_path_buf();
            if path.is_dir() {
                let skipped = ["versions", "world", "items", "logs", "npc/examples"];
                if !skipped.iter().any(|dir| below == Path::new(dir)) {
                    add(root, &path, files);
                }
            } else if path.extension().is_some_and(|e| e == "lua" || e == "xml") {
                files.insert(below, path);
            }
        }
    }
    let mut found = BTreeMap::new();
    let mut layers = vec![data(), data().join("versions/800")];
    if version == ProtocolVersion::V860 {
        layers.push(data().join("versions/860"));
    }
    for layer in layers {
        add(&layer, &layer, &mut found);
    }
    found
}

/// Plain numbers in scripts, NPCs and the outfit list, and the named effects.
#[test]
fn the_client_has_every_look_and_effect_of_the_scripts() {
    let enums = include_str!("../../tfs-rust-lua/src/combat_enums.rs");
    let named = |name: &str| {
        let (_, rest) = enums
            .split_once(&format!("\"{name}\", "))
            .unwrap_or_default();
        let number = rest.split("i32").next().and_then(|n| n.parse().ok());
        number.unwrap_or(u16::MAX)
    };
    for version in VERSIONS {
        let client = limits(version);
        let (mut seen, mut wrong) = (0, Vec::new());
        for (below, path) in files(version) {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            for (n, line) in text.lines().enumerate() {
                let code = line.split("--").next().unwrap_or_default();
                let mut check = |value: u16, last: u16| {
                    seen += 1;
                    if value > last {
                        wrong.push(format!("{}:{}: {}", below.display(), n + 1, line.trim()));
                    }
                };
                let lower = code.to_ascii_lowercase().replace([' ', '"'], "");
                for (key, last) in [
                    ("looktype=", client.looks),
                    ("look_type=", client.looks),
                    ("effect=", client.effects.into()),
                    ("effectme=", client.effects.into()),
                    ("effectopp=", client.effects.into()),
                ] {
                    for rest in lower.split(key).skip(1) {
                        let end = rest.find(|c: char| !c.is_ascii_digit());
                        if let Ok(value) = rest[..end.unwrap_or(rest.len())].parse() {
                            check(value, last);
                        }
                    }
                }
                // A line that asks for the client's version may name what an older one lacks.
                if code.contains("CLIENT_VERSION") {
                    continue;
                }
                for word in code.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                    if word.starts_with("CONST_ME_") {
                        check(named(word), client.effects.into());
                    } else if word.starts_with("CONST_ANI_") {
                        check(named(word), client.missiles.into());
                    }
                }
            }
        }
        assert!(seen > 1000, "{seen} looks and effects");
        assert!(wrong.is_empty(), "{version:?}\n{}", wrong.join("\n"));
    }
}

fn world(version: ProtocolVersion) -> GameWorld {
    let mut world = minimal_world();
    world.codec = tfs_rust_net::Codec::from_version(version).expect("codec");
    insert_spectator_player(&mut world, CONN, test_player("Watcher", HERE));
    world.sessions.outgoing.clear();
    world
}

fn sent(world: &mut GameWorld) -> Vec<Vec<u8>> {
    let packets = world.sessions.outgoing.remove(&CONN).unwrap_or_default();
    packets.iter().map(|packet| packet.to_vec()).collect()
}

/// The emerald sword came after 8.00, and item 1 is the water in a vial.
#[test]
fn an_item_the_client_does_not_have_is_not_created() {
    const EMERALD_SWORD: ItemTypeId = ItemTypeId(8102);
    const WATER: ItemTypeId = ItemTypeId(1);
    const COIN: ItemTypeId = ItemTypeId(3031);
    for (version, sword) in [
        (ProtocolVersion::V772, false),
        (ProtocolVersion::V800, false),
        (ProtocolVersion::V860, true),
    ] {
        let mut world = world(version);
        let items = ItemDatabase::load_version(&data(), version).expect("items");
        world.items_db = std::sync::Arc::new(items);
        let mut created = |item| {
            let place = Some((HERE.x, HERE.y, HERE.z));
            let item = world.lua_script_game_create_item(item, 1, place);
            item.expect("script").is_some()
        };
        assert!(created(COIN), "{version:?}");
        assert_eq!(created(EMERALD_SWORD), sword, "{version:?}");
        assert_eq!(created(WATER), version == ProtocolVersion::V772);
        let player = world.creatures.iter().next().expect("player").0;
        let given = world.create_at_creature(player, EMERALD_SWORD, 1);
        assert_eq!(given.is_some(), version != ProtocolVersion::V800);
    }
}

/// What a script or a gamemaster asks for anyway does not reach the client.
#[test]
fn what_the_client_does_not_have_is_not_sent() {
    for version in VERSIONS {
        let client = limits(version);
        let mut world = world(version);
        for (effect, packets) in [(0, 0), (client.effects, 1), (client.effects + 1, 0)] {
            world.broadcast_magic_effect(HERE, effect);
            assert_eq!(sent(&mut world).len(), packets, "{version:?} {effect}");
        }
        for (missile, packets) in [(client.missiles, 1), (client.missiles + 1, 0)] {
            world.broadcast_distance_shoot(HERE, HERE, missile);
            assert_eq!(sent(&mut world).len(), packets, "{version:?} {missile}");
        }
        let player = world.creatures.iter().next().expect("player").0;
        for (look, seen) in [(client.looks, client.looks), (client.looks + 1, 128)] {
            let outfit = Outfit {
                look_type: look.into(),
                ..Outfit::default()
            };
            world.internal_creature_change_outfit(player, &outfit);
            let packets = sent(&mut world);
            let packet = packets.iter().find(|p| p[0] == 0x8E).expect("outfit");
            assert_eq!(packet[5..7], seen.to_le_bytes(), "{version:?} {look}");
        }
    }
}
