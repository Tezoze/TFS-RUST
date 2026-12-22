//! 7.4 has no usable wands or rods (docs/740.md): no NPC sells, buys or gives one away, and
//! magic shops sell blank runes only. Worms are new in 7.5, so no NPC sells them (`data/versions/740/npc`).

use std::path::PathBuf;

use tfs_rust_common::{DataPaths, MechanicsVersion, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::npcs::{
    DialogueAction, DialogueExpr, DialogueRule, NpcDatabase, NpcDefinition, SessionVar,
};
use tfs_rust_lua::LuaRuntime;

const WANDS: [u16; 10] = [3065, 3066, 3067, 3069, 3070, 3071, 3072, 3073, 3074, 3075];

fn load(version: impl Into<MechanicsVersion>) -> NpcDatabase {
    let version = version.into();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let items = ItemDatabase::load_version(&root, version).expect("items.ron");
    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(&root, version))
        .expect("data paths");
    runtime.load_npc_definitions(&root, &items).expect("NPCs")
}

fn rules(npc: &NpcDefinition) -> &[DialogueRule] {
    npc.dialogue.as_ref().map_or(&[], |d| &d.rules)
}

/// The rule names one of the ten items, by id or in its talk.
fn deals_in_wands(rule: &DialogueRule) -> bool {
    rule.actions.iter().any(|a| match a {
        DialogueAction::SetSession { .. } => {
            let text = format!("{a:?}");
            WANDS.iter().any(|id| text.contains(&format!("({id})")))
        }
        DialogueAction::Say { text, .. } => {
            let text = text.to_lowercase();
            [
                "wands, r",
                "wand of",
                "wands of",
                "snakebite",
                "first magical",
                "rods, ",
            ]
            .iter()
            .any(|w| text.contains(w))
                && !text.contains("fishing rod")
        }
        _ => false,
    })
}

fn wand_dealers(db: &NpcDatabase) -> Vec<String> {
    let mut names: Vec<String> = db
        .iter()
        .filter(|n| rules(n).iter().any(deals_in_wands))
        .map(|n| n.name.clone())
        .collect();
    names.sort();
    names
}

const BLANK_RUNE: u16 = 3147;
const WORM: u16 = 3492;

/// The item ids an NPC's rules put up for trade.
fn trades(npc: &NpcDefinition) -> Vec<u16> {
    let mut ids: Vec<u16> = rules(npc)
        .iter()
        .flat_map(|r| &r.actions)
        .filter_map(|a| match a {
            DialogueAction::SetSession {
                var: SessionVar::Type,
                expr: DialogueExpr::Lit(id),
                ..
            } => u16::try_from(*id).ok(),
            _ => None,
        })
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// Great fireball in every free shop, magic wall in the premium one.
fn sells_charged_runes(db: &NpcDatabase, name: &str) -> bool {
    let ids = trades(db.get_by_name(name).expect("NPC"));
    ids.contains(&3191) || ids.contains(&3180)
}

/// "You can now buy runes from NPCs" came in 7.5. Everything else on offer stays.
#[test]
fn magic_shops_sell_blank_runes_only_in_740() {
    let base = load(ProtocolVersion::V772);
    let old = load(MechanicsVersion::V740);
    let mut shops: Vec<&str> = base
        .iter()
        .map(|n| n.name.as_str())
        .filter(|n| sells_charged_runes(&base, n))
        .collect();
    shops.sort_unstable();
    assert_eq!(
        shops,
        [
            "Alexander",
            "Asima",
            "Fenech",
            "Frans",
            "Rachel",
            "Shiriel",
            "Sigurd",
            "Tandros",
            "Topsy",
            "Xodet"
        ]
    );
    // 3148..=3203 are the charged runes; 3147 is the blank one.
    let charged = |id: &u16| (BLANK_RUNE + 1..=3203).contains(id);
    for npc in base.iter() {
        let before = trades(npc);
        let after = trades(old.get_by_name(&npc.name).expect("NPC in 7.4"));
        let kept: Vec<u16> = before
            .iter()
            .copied()
            .filter(|id| !WANDS.contains(id) && *id != WORM)
            .filter(|id| !(charged(id) && shops.contains(&npc.name.as_str())))
            .collect();
        assert_eq!(after, kept, "{}", npc.name);
    }
    for name in shops {
        let shop = old.get_by_name(name).expect("shop");
        assert!(trades(shop).contains(&BLANK_RUNE), "{name}");
        let talk = format!("{:?}", rules(shop)).to_lowercase();
        assert!(!talk.contains("spell run"), "{name}");
        assert!(!talk.contains("spell ruu"), "{name}");
    }
    // Lily of Rookgaard keeps her antidote rune.
    assert!(trades(old.get_by_name("Lily").expect("Lily")).contains(&3153));
}

#[test]
fn no_npc_deals_in_wands_in_740() {
    let base = load(ProtocolVersion::V772);
    let old = load(MechanicsVersion::V740);
    let dealers = wand_dealers(&base);
    // 10 shops, 13 teachers with a free first wand or rod, Haroun and Yaman.
    assert_eq!(dealers.len(), 25, "{dealers:?}");
    assert_eq!(wand_dealers(&old), Vec::<String>::new());

    let mut shorter = Vec::new();
    // Worm sellers lose their worm rules: `no_npc_sells_worms_in_740`.
    for npc in base.iter().filter(|n| !trades(n).contains(&WORM)) {
        let after = old.get_by_name(&npc.name).expect("NPC in 7.4");
        let (before, after) = (rules(npc), rules(after));
        // Spell teachers list other levels (`spells_740.rs`), so their rule count differs anyway.
        let teaches = before
            .iter()
            .flat_map(|r| &r.actions)
            .any(|a| matches!(a, DialogueAction::TeachSpell { .. }));
        if before.len() != after.len() && (!teaches || dealers.contains(&npc.name)) {
            shorter.push(npc.name.clone());
        }
        // A rule that repeats the previous one must not lose it.
        let repeats = |r: &[DialogueRule]| {
            r.windows(2)
                .filter(|w| matches!(w[1].actions[..], [DialogueAction::RepeatPrevious { .. }]))
                .count()
        };
        // The rune catalogs have repeating rules of their own.
        if !sells_charged_runes(&base, &npc.name) {
            assert_eq!(repeats(before), repeats(after), "{}", npc.name);
        }
        for pair in before.windows(2) {
            let id_rule = pair[0]
                .actions
                .iter()
                .any(|a| matches!(a, DialogueAction::SetSession { .. }));
            if deals_in_wands(&pair[0]) && id_rule {
                assert!(
                    !matches!(pair[1].actions[..], [DialogueAction::RepeatPrevious { .. }]),
                    "{} line {}",
                    npc.name,
                    pair[1].span.line
                );
            }
        }
    }
    shorter.sort();
    assert_eq!(shorter, dealers);

    // Wyda's wooden spellwand is older than 7.6.
    let wyda = |db: &NpcDatabase| rules(db.get_by_name("Wyda").expect("Wyda")).to_vec();
    assert_eq!(wyda(&old), wyda(&base));
}

/// Worms came in 7.5. Each seller loses the offer, the two ways to buy and the rules that repeat
/// them, and no longer lists worms; everything else it says stays.
#[test]
fn no_npc_sells_worms_in_740() {
    let base = load(ProtocolVersion::V772);
    let old = load(MechanicsVersion::V740);
    let sellers: Vec<_> = base.iter().filter(|n| trades(n).contains(&WORM)).collect();
    assert_eq!(sellers.len(), 17);
    let lines = |npc: &NpcDefinition| -> Vec<String> {
        rules(npc)
            .iter()
            .flat_map(|r| &r.actions)
            .filter_map(|a| match a {
                DialogueAction::Say { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    };
    let mut listing = Vec::new();
    for npc in sellers {
        let name = &npc.name;
        let after = old.get_by_name(name).expect("NPC in 7.4");
        assert!(!deals_in_wands_any(npc), "{name} is in one test only");
        assert_eq!(rules(npc).len(), rules(after).len() + 4, "{name}");
        // Every rule that stays is the 7.72 one, apart from the list of goods.
        let kept: Vec<_> = rules(after).iter().map(|r| r.span.line).collect();
        for rule in rules(npc).iter().filter(|r| !kept.contains(&r.span.line)) {
            let text = format!("{rule:?}").to_lowercase();
            assert!(
                text.contains("worm") || text.contains("repeatprevious"),
                "{name}: {text}"
            );
        }
        let (before, after) = (lines(npc), lines(after));
        assert_eq!(before.len(), after.len() + 2, "{name}");
        assert!(!after.iter().any(|l| l.contains("worm")), "{name}");
        listing.extend(after.into_iter().filter(|l| !before.contains(l)));
    }
    listing.sort();
    listing.dedup();
    assert_eq!(listing, LISTS_740);
}

fn deals_in_wands_any(npc: &NpcDefinition) -> bool {
    rules(npc).iter().any(deals_in_wands)
}

/// The lists of goods without the worms.
const LISTS_740: [&str; 12] = [
    "I offer fishing rods, shovels, picks, scythes, bags, ropes, backpacks, plates, jugs, mugs, cups, bottles, buckets, scrolls, documents, parchments, footballs, watches, books, torches, machetes, presents and ammunition.",
    "I sell shovels, picks, scythes, bags, ropes, backpacks, plates, cups, scrolls, documents, parchments, lightsources and watches. Of course, I sell fishing rods, too.",
    "I sell shovels, picks, scythes, bags, ropes, backpacks, plates, cups, scrolls, documents, parchments, watches and fishing rods. Of course, I sell lightsources, too.",
    "I sell shovels, picks, scythes, bags, ropes, backpacks, plates, cups, scrolls, parchments, documents, watches, various sources of light and fishing rods.",
    "I sell shovels, picks, scythes, fishing rods, bags, ropes, backpacks, plates, cups, scrolls, documents, parchments, footballs, and watches. I also sell means of illumination.",
    "I sell shovels, picks, scythes, machetes, ropes, pitchforks, rakes, hoes, brooms, fishing rods and brandnew crowbars from Kazordoon.",
    "I sell torches, bags, scrolls, shovels, picks, backpacks, sickles, scythes, ropes and fishing rods. Just tell me what you want to buy.",
    "I sell torches, fishing rods, ropes, water hoses, backpacks, apples, and maps.",
    "I sell torches, scrolls, documents, parchments, ropes, fishing rods, arrows, bolts, and a nice helmet.",
    "Let me see ... we have shovels, picks, scythes, bags, ropes, backpacks, scrolls, documents, parchments, watches, fishing rods and some lightsources.",
    "Let me see ... we have shovels, picks, scythes, bags, ropes, backpacks, scrolls, watches, some lightsources, fishing rods and other stuff.",
    "We sell torches, bags, scrolls, shovels, picks, backpacks, sickles, scythes, ropes and fishing rods. Just tell me what you want to buy.",
];
