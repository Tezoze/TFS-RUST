//! Key, level and quest doors keep their values in Remere's OTBM attributes 23–27.
//! OTAcademy Map Editor drops them on save, which once left every such door on
//! `forgotten.otbm` broken. Edit the maps in our fork of Remere's Map Editor Redux
//! (branch `feature/tfs-rust-maps`), with a client that reads `items.ron`.

use std::collections::BTreeMap;
use std::path::Path;

use tfs_rust_content::otbm::{OtbmItemNode, OtbmLoader, TileThing};

const ACTION_ID: u8 = 4;
const TEXT: u8 = 6;
const DESCRIPTION: u8 = 7;
const DESTINATION: u8 = 8;
const DEPOT_ID: u8 = 10;
const HOUSE_DOOR: u8 = 14;
const COUNT: u8 = 15;
const KEY_NUMBER: u8 = 23;
const KEYHOLE_NUMBER: u8 = 24;
const DOOR_QUEST: u8 = 25;
const DOOR_QUEST_VALUE: u8 = 26;
const DOOR_LEVEL: u8 = 27;

/// Count the door and key attributes of one item. `props` starts with the type id.
fn count(props: &[u8], counts: &mut BTreeMap<u8, u32>) {
    let mut at = 2;
    while let Some(&attr) = props.get(at) {
        at += match attr {
            KEY_NUMBER..=DOOR_LEVEL => {
                *counts.entry(attr).or_default() += 1;
                3
            }
            ACTION_ID | DEPOT_ID => 3,
            DESTINATION => 6,
            HOUSE_DOOR | COUNT => 2,
            TEXT | DESCRIPTION => {
                3 + usize::from(u16::from_le_bytes([props[at + 1], props[at + 2]]))
            }
            a => panic!("unknown attribute {a} in {props:?}"),
        };
    }
}

fn count_node(node: &OtbmItemNode, counts: &mut BTreeMap<u8, u32>) {
    count(&node.props, counts);
    for child in &node.children {
        count_node(child, counts);
    }
}

/// `least`: how many of each attribute the map had when this was written.
fn assert_door_values(map: &str, least: [(u8, &str, u32); 5]) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/world")
        .join(map);
    let mut counts = BTreeMap::new();
    OtbmLoader::open(&path)
        .expect("map")
        .visit_tiles(|_, _, _, things| {
            for thing in things {
                match thing {
                    TileThing::EmbeddedItemId(_) => {}
                    TileThing::ItemNodeProps(p) => count(p, &mut counts),
                    TileThing::ItemNodeWithContents(n) => count_node(n, &mut counts),
                }
            }
            Ok(())
        })
        .expect("tiles");
    let lost: Vec<String> = least
        .iter()
        .filter_map(|(attr, name, least)| {
            let n = counts.get(attr).copied().unwrap_or(0);
            (n < *least).then(|| format!("{name}: {n}, was {least}"))
        })
        .collect();
    assert!(
        lost.is_empty(),
        "{map} lost door values ({}). Was it saved in an editor other than Remere's?",
        lost.join("; ")
    );
}

#[test]
fn forgotten_map_keeps_its_door_values() {
    assert_door_values(
        "forgotten.otbm",
        [
            (KEY_NUMBER, "key numbers", 11),
            (KEYHOLE_NUMBER, "keyhole numbers", 113),
            (DOOR_QUEST, "door quests", 58),
            (DOOR_QUEST_VALUE, "door quest values", 55),
            (DOOR_LEVEL, "door levels", 47),
        ],
    );
}
