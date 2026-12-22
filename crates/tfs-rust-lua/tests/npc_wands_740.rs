//! 7.4 has no usable wands or rods (docs/740.md): no NPC sells, buys or gives one away
//! (`data/versions/740/npc`), and everything else the NPCs say and do is 7.72.

use std::path::PathBuf;

use tfs_rust_common::{DataPaths, MechanicsVersion, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::npcs::{DialogueAction, DialogueRule, NpcDatabase, NpcDefinition};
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

#[test]
fn no_npc_deals_in_wands_in_740() {
    let base = load(ProtocolVersion::V772);
    let old = load(MechanicsVersion::V740);
    let dealers = wand_dealers(&base);
    // 10 shops, 13 teachers with a free first wand or rod, Haroun and Yaman.
    assert_eq!(dealers.len(), 25, "{dealers:?}");
    assert_eq!(wand_dealers(&old), Vec::<String>::new());

    let mut shorter = Vec::new();
    for npc in base.iter() {
        let after = old.get_by_name(&npc.name).expect("NPC in 7.4");
        let (before, after) = (rules(npc), rules(after));
        if before.len() != after.len() {
            shorter.push(npc.name.clone());
        }
        // A rule that repeats the previous one must not lose it.
        let repeats = |r: &[DialogueRule]| {
            r.windows(2)
                .filter(|w| matches!(w[1].actions[..], [DialogueAction::RepeatPrevious { .. }]))
                .count()
        };
        assert_eq!(repeats(before), repeats(after), "{}", npc.name);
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
