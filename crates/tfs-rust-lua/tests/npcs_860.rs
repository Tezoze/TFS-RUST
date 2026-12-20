//! 8.60 NPC overlays outside the bank: the marriage at Lynda and the divorce at Brewster
//! (`data/versions/860/npc/lib/marriage.lua`), the Oracle's level 8-9 rule and the Island of
//! Destiny (`destiny.lua`), and Henricus' Blessing of the Inquisition.

use std::path::PathBuf;

use tfs_rust_common::{DataPaths, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::npcs::{
    DialogueAction, DialogueExpr, DialoguePredicate, NpcDatabase, NpcDefinition,
};
use tfs_rust_lua::LuaRuntime;

fn load(version: ProtocolVersion) -> NpcDatabase {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let items = ItemDatabase::load_ron(&root.join(format!("items/{}/items.ron", version.raw())))
        .expect("items.ron");
    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(&root, version))
        .expect("data paths");
    runtime
        .load_npc_definitions(&root, &items)
        .unwrap_or_else(|e| panic!("NPCs for {}: {e}", version.raw()))
}

fn custom_actions(def: &NpcDefinition) -> Vec<String> {
    def.dialogue
        .iter()
        .flat_map(|d| &d.rules)
        .flat_map(|r| &r.actions)
        .filter_map(|a| match a {
            DialogueAction::Custom { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect()
}

fn says(def: &NpcDefinition, needle: &str) -> bool {
    def.dialogue
        .iter()
        .flat_map(|d| &d.rules)
        .flat_map(|r| &r.actions)
        .any(|a| matches!(a, DialogueAction::Say { text, .. } if text.contains(needle)))
}

#[test]
fn lynda_marries_and_brewster_divorces_on_860() {
    let db = load(ProtocolVersion::V860);
    let lynda = db.get_by_name("Lynda").expect("Lynda");
    let actions = custom_actions(lynda);
    for want in [
        "marriage_start",
        "marriage_vow",
        "marriage_heart",
        "marriage_wed",
    ] {
        assert!(actions.iter().any(|a| a == want), "Lynda lacks {want}");
    }
    let brewster = db.get_by_name("Brewster").expect("Brewster");
    let actions = custom_actions(brewster);
    assert!(actions.iter().any(|a| a == "divorce_start"));
    assert!(actions.iter().any(|a| a == "divorce"));
    assert!(says(brewster, "'donate' 5000 gold coins"));

    let db = load(ProtocolVersion::V772);
    for name in ["Lynda", "Brewster"] {
        let def = db.get_by_name(name).expect(name);
        assert!(custom_actions(def).is_empty(), "7.72 {name} is unchanged");
    }
}

#[test]
fn oracle_860_lets_only_levels_8_and_9_leave() {
    let db = load(ProtocolVersion::V860);
    let oracle = db.get_by_name("The Oracle").expect("Oracle");
    let rules = &oracle.dialogue.as_ref().expect("dialogue").rules;
    let capped = rules
        .iter()
        .filter(|r| {
            r.actions.iter().any(|a| {
                matches!(a, DialogueAction::Say { text, .. } if text.contains("FACE YOUR DESTINY?"))
            })
        })
        .all(|r| {
            r.predicates.iter().any(|p| {
                matches!(
                    p,
                    DialoguePredicate::Expression {
                        expr: DialogueExpr::Level,
                        rhs: DialogueExpr::Lit(9),
                        ..
                    }
                )
            })
        });
    assert!(capped, "every greeting asks level 9 or lower");
    assert!(
        custom_actions(oracle)
            .iter()
            .any(|a| a == "oracle_to_destiny")
    );
    assert!(says(oracle, "ISLAND OF DESTINY"));

    let db = load(ProtocolVersion::V772);
    let oracle = db.get_by_name("The Oracle").expect("Oracle");
    assert!(!says(oracle, "ISLAND OF DESTINY"), "7.72 has no island");
}

#[test]
fn henricus_sells_the_blessing_of_the_inquisition_on_860() {
    let db = load(ProtocolVersion::V860);
    let henricus = db.get_by_name("Henricus").expect("Henricus");
    assert!(says(henricus, "blessing of the inquisition"));
    let blessings: Vec<u32> = henricus
        .dialogue
        .iter()
        .flat_map(|d| &d.rules)
        .flat_map(|r| &r.actions)
        .filter_map(|a| match a {
            DialogueAction::SetQuestValue { storage_id, .. } => Some(*storage_id),
            _ => None,
        })
        .collect();
    assert_eq!(blessings, vec![101, 102, 103, 104, 105]);
    assert!(
        load(ProtocolVersion::V772)
            .get_by_name("Henricus")
            .is_none()
    );
}
