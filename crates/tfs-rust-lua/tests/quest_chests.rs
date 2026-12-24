//! `data/scripts/actions/map/quests.lua` against the shipped maps. A chest carries the action
//! id 1000 + its quest number; the script answers with the reward row of that number and marks
//! the quest done under it. A rewrite of the item ids once changed the row numbers as well, and
//! no chest worked.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use tfs_rust_content::otbm::{OtbmItemNode, OtbmLoader, TileThing};
use tfs_rust_lua::LuaRuntime;

const ACTION_ID: u8 = 4;
/// The Annihilator's four rewards go by position, not by the table.
const ANNIHILATOR: u16 = 1203;

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

/// Add the action id of `node` and of what lies in it. `props` starts with the type id.
fn add_action_ids(node: &OtbmItemNode, ids: &mut BTreeSet<u16>) {
    add_action_id(&node.props, ids);
    for child in &node.children {
        add_action_ids(child, ids);
    }
}

fn add_action_id(props: &[u8], ids: &mut BTreeSet<u16>) {
    let word = |at: usize| u16::from_le_bytes([props[at], props[at + 1]]);
    let mut at = 2;
    while let Some(&attr) = props.get(at) {
        if attr == ACTION_ID {
            ids.insert(word(at + 1));
        }
        at += match attr {
            ACTION_ID | 10 | 23..=28 => 3, // depot id, key and door values
            8 => 6,                        // teleport destination
            14 | 15 => 2,                  // house door, count
            6 | 7 => 3 + usize::from(word(at + 1)), // text, description
            a => panic!("unknown attribute {a} in {props:?}"),
        };
    }
}

/// The action ids 1000-2000 on a map: its quest chests.
fn chest_ids(map: &str) -> BTreeSet<u16> {
    let mut ids = BTreeSet::new();
    OtbmLoader::open(&data().join("world").join(map))
        .expect("map")
        .visit_tiles(|_, _, _, things| {
            for thing in things {
                match thing {
                    TileThing::EmbeddedItemId(_) => {}
                    TileThing::ItemNodeProps(p) => add_action_id(p, &mut ids),
                    TileThing::ItemNodeWithContents(n) => add_action_ids(n, &mut ids),
                }
            }
            Ok(())
        })
        .expect("tiles");
    let own = tfs_rust_common::data_paths::OWN_IDS;
    assert_eq!(ids.range(own).next(), None, "{map} uses an operator's id");
    ids.retain(|id| (1000..=2000).contains(id));
    ids
}

/// The real script with a stand-in for the native `onUseQuest`, which notes the quest it is
/// asked for.
fn quest_script() -> LuaRuntime {
    let mut lua = LuaRuntime::new().expect("lua");
    lua.exec_chunk(
        "stand-in",
        r"
        function onUseQuest(_, _, chest) answered = chest.storageValue return true end
        local make = Action
        function Action() quests = make() return quests end
        function answer(aid, x, y, z)
            answered = nil
            local item = { getActionId = function() return aid end }
            quests.onUse(nil, item, { x = x or 0, y = y or 0, z = z or 0 })
            return answered
        end
        ",
    )
    .expect("stand-in");
    let script = data().join("scripts/actions/map/quests.lua");
    lua.load_action_script(script.to_str().expect("path"))
        .expect("quests.lua");
    lua
}

#[test]
fn every_chest_on_the_shipped_maps_gives_its_own_quest() {
    let lua = quest_script();
    for map in ["forgotten.otbm", "map750.otbm"] {
        let ids = chest_ids(map);
        assert!(ids.len() >= 200, "{map} has only {} chests", ids.len());
        let list: Vec<String> = ids
            .iter()
            .filter(|&&id| id != ANNIHILATOR)
            .map(ToString::to_string)
            .collect();
        lua.exec_chunk(
            map,
            &format!(
                r#"
                local wrong = {{}}
                for _, aid in ipairs({{ {} }}) do
                    if answer(aid) ~= aid - 1000 then
                        wrong[#wrong + 1] = aid .. " gives " .. tostring(answered)
                    end
                end
                assert(#wrong == 0, #wrong .. " chests: " .. table.concat(wrong, ", "))
                "#,
                list.join(", ")
            ),
        )
        .unwrap_or_else(|e| panic!("{map}: {e}"));
    }
}

#[test]
fn the_annihilator_gives_its_reward_at_each_of_its_four_chests() {
    quest_script()
        .exec_chunk(
            "annihilator",
            "for x = 33227, 33233, 2 do assert(answer(1203, x, 31656, 13) == 203, x) end",
        )
        .expect("quest 203");
}
