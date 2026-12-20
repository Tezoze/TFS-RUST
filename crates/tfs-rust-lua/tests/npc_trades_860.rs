//! The 8.60 NPC trade windows (`data/versions/860/npc`, written by
//! `tools/npc-trades-860/build_npc_trades_860.py` from TibiaWiki as of 8.60) load through
//! the 8.60 overlay, and 7.72 keeps its talk trading untouched.

use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::{DataPaths, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::npcs::{
    DialogueAction, DialoguePredicate, NpcDatabase, NpcDefinition, NpcShopItem,
};
use tfs_rust_lua::LuaRuntime;

fn data_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn load(version: ProtocolVersion) -> NpcDatabase {
    let root = data_root();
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

fn npc<'a>(db: &'a NpcDatabase, name: &str) -> &'a Arc<NpcDefinition> {
    db.get_by_name(name)
        .unwrap_or_else(|| panic!("NPC {name} missing"))
}

fn line(def: &NpcDefinition, id: u16) -> &NpcShopItem {
    def.shop
        .as_ref()
        .unwrap_or_else(|| panic!("{} has no shop", def.name))
        .items
        .iter()
        .find(|l| l.item_id == id)
        .unwrap_or_else(|| panic!("{} does not trade {id}", def.name))
}

fn hears(def: &NpcDefinition, word: &str) -> bool {
    def.dialogue.as_ref().is_some_and(|d| {
        d.rules.iter().any(|r| {
            r.predicates.iter().any(|p| {
                matches!(p, DialoguePredicate::Words { patterns, .. } if patterns.iter().any(|w| w == word))
            })
        })
    })
}

fn opens_shop_on_trade(def: &NpcDefinition) -> bool {
    def.dialogue.as_ref().is_some_and(|d| {
        d.rules.iter().any(|r| {
            r.predicates.iter().any(|p| {
                matches!(p, DialoguePredicate::Words { patterns, .. } if patterns == &["trade"])
            }) && r
                .actions
                .iter()
                .any(|a| matches!(a, DialogueAction::OpenShop { .. }))
        })
    })
}

#[test]
fn npcs_860_trade_through_the_window_at_8_60_prices() {
    let db = load(ProtocolVersion::V860);

    // Xodet (Thais magic shop), TibiaWiki rev 317991: potions, per-rune prices, flask deposit.
    let xodet = npc(&db, "Xodet");
    assert!(opens_shop_on_trade(xodet));
    assert_eq!(line(xodet, 20268).buy_price, 50, "mana potion");
    assert_eq!(line(xodet, 20236).buy_price, 100, "strong health potion");
    assert_eq!(line(xodet, 7643).buy_price, 310, "ultimate health potion");
    let sd = line(xodet, 3155);
    assert_eq!(sd.buy_price, 108, "sudden death rune: 8.6 price per rune");
    assert_eq!(sd.name, "sudden death rune");
    assert_eq!(line(xodet, 3161).buy_price, 45, "avalanche rune (8.1)");
    assert_eq!(line(xodet, 3074).buy_price, 500, "wand of vortex");
    for flask in [20283, 20284, 20285] {
        assert_eq!(
            line(xodet, flask).sell_price,
            5,
            "empty potion flask {flask}"
        );
    }
    let vial = line(xodet, 2874);
    assert_eq!((vial.subtype, vial.buy_price, vial.sell_price), (0, 0, 5));
    // 8.1: potions replaced life and mana fluid; the talk offer is gone.
    assert!(!hears(xodet, "fluid"));

    // Al Dee (Rookgaard) buys a rope for 8 and sells it for 50.
    let al_dee = npc(&db, "Al Dee");
    let rope = line(al_dee, 3003);
    assert_eq!((rope.buy_price, rope.sell_price), (50, 8));

    // A drink keeps its liquid: Boozer's mug of beer.
    let boozer = npc(&db, "Boozer");
    let shop = boozer.shop.as_ref().expect("Boozer shop");
    assert!(
        shop.items
            .iter()
            .any(|l| l.item_id == 2880 && l.subtype == 3 && l.buy_price > 0),
        "mug of beer"
    );

    // A quest offer the window cannot sell stays a talk offer (postman parcel price).
    assert!(hears(npc(&db, "Olrik"), "parcel"));

    // Lines found through the item page: "Large Trunk kit" is the trunk kit (Large Trunk
    // rev 309499: "The name in shop is Trunk"), "Grey Small Book" the 7.72 small book,
    // "Cough Syrup" redirects to Flask of Cough Syrup (rev 136747).
    assert_eq!(line(npc(&db, "Borkas"), 2794).buy_price, 10);
    assert_eq!(line(npc(&db, "Gorn"), 2839).buy_price, 15);
    let padreia = npc(&db, "Padreia");
    assert_eq!(line(padreia, 4828).buy_price, 50);
    assert!(opens_shop_on_trade(padreia));
    // Whisper beer is sold only to those sent for it (Bottle of Whisper Beer rev 137807).
    let karl = npc(&db, "Karl");
    assert!(
        karl.shop
            .as_ref()
            .unwrap()
            .items
            .iter()
            .all(|l| l.item_id != 6106)
    );
}

#[test]
fn npcs_772_keep_their_talk_trading() {
    let db = load(ProtocolVersion::V772);
    let xodet = npc(&db, "Xodet");
    assert!(xodet.shop.is_none());
    assert!(!opens_shop_on_trade(xodet));
    assert!(hears(xodet, "fluid"), "7.72 Xodet sells mana fluid by talk");
    assert!(
        db.iter().all(|d| d.shop.is_none()),
        "7.72 has no shop windows"
    );
}
