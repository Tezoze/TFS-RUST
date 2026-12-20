//! The 7.9 bankers keep a bank account on 8.0 and 8.60
//! (`data/versions/800/npc/catalogs/bank_800.lua`, shared actions from
//! `data/npc/lib/bank.lua`); jewellers and 7.72 only change coins.

use std::path::PathBuf;

use tfs_rust_common::{DataPaths, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::npcs::{DialogueAction, NpcDatabase, NpcDefinition};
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

/// The bankers of TibiaWiki "Banker NPCs" rev 278434 that the 7.72 data has.
const BANKERS: [&str; 7] = [
    "Ebenizer", "Eva", "Ferks", "Muzir", "Rokyn", "Suzy", "Tesha",
];

/// The other bankers of "Banker NPCs" rev 278434, added by the 8.60 overlay.
const BANKERS_860: [&str; 8] = [
    "Finarfin", "Jefrey", "Jessica", "Murim", "Naji", "Paulie", "Raffael", "Znozel",
];

fn assert_bankers_keep_accounts<'a>(db: &NpcDatabase, names: impl IntoIterator<Item = &'a str>) {
    for name in names {
        let def = db
            .get_by_name(name)
            .unwrap_or_else(|| panic!("{name} missing"));
        let actions = custom_actions(def);
        for want in [
            "bank_balance",
            "bank_deposit_yes",
            "bank_withdraw_yes",
            "bank_transfer_yes",
        ] {
            assert!(actions.iter().any(|a| a == want), "{name} lacks {want}");
        }
    }
}

/// The bank came with 7.9 (TibiaWiki "Bank" rev 121729, 2007-09-05).
#[test]
fn bankers_800_deposit_withdraw_and_transfer() {
    assert_bankers_keep_accounts(&load(ProtocolVersion::V800), BANKERS);
}

#[test]
fn bankers_860_deposit_withdraw_and_transfer() {
    let db = load(ProtocolVersion::V860);
    assert_bankers_keep_accounts(&db, BANKERS.into_iter().chain(BANKERS_860));
    // Jewellers in 2010 (Tezila rev 318099, Briasol rev 317961) only change coins.
    for name in ["Tezila", "Briasol"] {
        let def = db.get_by_name(name).expect("jeweller");
        assert!(custom_actions(def).is_empty(), "{name} keeps no accounts");
    }
}

#[test]
fn bankers_772_only_change_coins() {
    let db = load(ProtocolVersion::V772);
    for name in BANKERS {
        let def = db.get_by_name(name).expect("banker");
        assert!(
            custom_actions(def).is_empty(),
            "7.72 {name} has no bank account"
        );
    }
    for name in BANKERS_860 {
        assert!(db.get_by_name(name).is_none(), "7.72 has no {name}");
    }
}

/// Jessica, Murim and Raffael also open a trade window with their 2010 goods.
#[test]
fn new_bankers_860_trade() {
    let db = load(ProtocolVersion::V860);
    for (name, item) in [("Jessica", 3004u16), ("Murim", 3507), ("Raffael", 20266)] {
        let def = db.get_by_name(name).expect(name);
        let shop = def
            .shop
            .as_ref()
            .unwrap_or_else(|| panic!("{name} has a shop"));
        assert!(
            shop.items.iter().any(|i| i.item_id == item),
            "{name} trades {item}"
        );
    }
}
