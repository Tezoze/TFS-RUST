//! Offline one-way importer: legacy `.npc`/`.ndb` (+ optional XML) → Lua definitions.
//!
//! Not a runtime loader. AST types stay private; public API lowers into
//! [`crate::npcs::PendingNpcDefinition`] and emits deterministic Lua.
//!
//! Domain: TFS `data/npc/scripts/` authoring.
//! 772 outcomes: `reference/cipsoft-772/runtime/npc` full files (`Name`/`Behaviour`),
//! `crnonpl.cc` condition/action tables.

mod ast;
mod decode;
mod emit;
mod error;
mod include;
mod lex;
mod lower;
mod parse;
mod races;
mod xml_meta;

pub use emit::{
    catalog_filename, catalog_table_key, collect_catalogs, definition_filename, emit_catalog_lua,
    emit_npc_lua,
};
pub use error::{ImportError, ImportResult};
pub use lower::lower_npc;
pub use parse::{parse_ndb_rules, parse_npc_file, parse_npc_source};
pub use races::{load_race_names, resolve_summon_races};
pub use xml_meta::{XmlNpcMeta, apply_xml_meta, load_xml_npc_dir, parse_npc_xml};

use std::path::{Path, PathBuf};

use crate::items::ItemDatabase;
use crate::npcs::PendingNpcDefinition;

/// Import all full `.npc` files under `root` (skips `.ndb`; those are includes only).
///
/// When `items` is `Some`, CipSoft TypeID item literals are remapped to OTB server ids.
pub fn import_legacy_root(
    root: &Path,
    items: Option<&ItemDatabase>,
) -> ImportResult<Vec<PendingNpcDefinition>> {
    let root = root
        .canonicalize()
        .map_err(|e| ImportError::io(root, e.to_string()))?;
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&root)
        .map_err(|e| ImportError::io(&root, e.to_string()))?
        .filter_map(std::result::Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("npc"))
        .collect();
    paths.sort();

    let mut out = Vec::with_capacity(paths.len());
    let mut errors = Vec::new();
    for path in paths {
        match parse_npc_file(&root, &path).and_then(|f| lower_npc(f, items)) {
            Ok(pending) => out.push(pending),
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }
    if !errors.is_empty() {
        return Err(ImportError::msg(format!(
            "import failed for {} file(s):\n{}",
            errors.len(),
            errors.join("\n")
        )));
    }
    // `Summon(n)` takes a race number (`crnonpl.cc:1175`); the data pack names monsters.
    if let Some(mon_dir) = root.parent().map(|p| p.join("mon"))
        && mon_dir.is_dir()
    {
        let races = load_race_names(&mon_dir)?;
        resolve_summon_races(&mut out, &races)?;
    }
    out.sort_by_key(|a| a.name.to_ascii_lowercase());
    Ok(out)
}

/// Split mode: `data/npc/*.xml` with `behavior=` → load behavior from `behavior_dir`.
///
/// Pass `items = None` when behavior files already use OTB server ids (TVP archive).
pub fn import_split_xml(
    xml_dir: &Path,
    behavior_dir: &Path,
    items: Option<&ItemDatabase>,
) -> ImportResult<Vec<PendingNpcDefinition>> {
    let behavior_root = behavior_dir
        .canonicalize()
        .map_err(|e| ImportError::io(behavior_dir, e.to_string()))?;
    let metas = load_xml_npc_dir(xml_dir)?;
    let mut out = Vec::new();
    let mut errors = Vec::new();

    for meta in metas {
        if meta.script.is_some() && meta.behavior.is_none() {
            // Compatibility script NPCs — skip in importer (NPC-7 migrates them).
            continue;
        }
        let Some(beh) = meta.behavior.as_ref() else {
            errors.push(format!(
                "{}: xml has neither behavior= nor script=",
                meta.name
            ));
            continue;
        };
        let path = behavior_root.join(beh);
        // Behavior-only files wrap rules in Behavior = { }; synthesize a full file
        // by prepending Name metadata from XML.
        match import_behavior_with_xml_meta(&behavior_root, &path, &meta, items) {
            Ok(p) => out.push(p),
            Err(e) => errors.push(format!("{} ({}): {e}", meta.name, path.display())),
        }
    }

    if !errors.is_empty() {
        return Err(ImportError::msg(format!(
            "split import failed for {} NPC(s):\n{}",
            errors.len(),
            errors.join("\n")
        )));
    }
    out.sort_by_key(|a| a.name.to_ascii_lowercase());
    Ok(out)
}

fn import_behavior_with_xml_meta(
    root: &Path,
    behavior_path: &Path,
    meta: &XmlNpcMeta,
    items: Option<&ItemDatabase>,
) -> ImportResult<PendingNpcDefinition> {
    let raw = include::read_npc_file(behavior_path)?;
    // If file is behavior-only, wrap with Name + Behaviour for the full-file parser.
    let needs_wrap = !raw.to_ascii_lowercase().contains("name");
    let synthetic = if needs_wrap {
        let body = raw.trim();
        let body = body
            .strip_prefix("Behavior")
            .or_else(|| body.strip_prefix("Behaviour"))
            .or_else(|| body.strip_prefix("behavior"))
            .or_else(|| body.strip_prefix("behaviour"))
            .unwrap_or(body);
        let body = body.trim_start_matches(|c: char| c == '=' || c.is_whitespace());
        format!(
            "Name = \"{}\"\nBehaviour = {}\n",
            meta.name.replace('"', "\\\""),
            body
        )
    } else {
        raw
    };

    // Write-free parse: tokenize synthetic source via a temp approach — parse from string.
    let file = parse_npc_source(root, behavior_path, &synthetic)?;
    let mut pending = lower_npc(file, items)?;
    apply_xml_meta(&mut pending, meta);
    pending.name.clone_from(&meta.name);
    Ok(pending)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::ItemDatabase;
    use std::path::PathBuf;

    fn ref_npc_root() -> Option<PathBuf> {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../reference/cipsoft-772/runtime/npc");
        p.exists().then_some(p)
    }

    fn goldens_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/npc_import_goldens")
    }

    fn emit_named(root: &Path, stem: &str, items: Option<&ItemDatabase>) -> String {
        let path = root.join(format!("{stem}.npc"));
        let file = parse_npc_file(root, &path).unwrap_or_else(|e| panic!("parse {stem}: {e}"));
        let pending = lower_npc(file, items).unwrap_or_else(|e| panic!("lower {stem}: {e}"));
        emit_npc_lua(&pending)
    }

    fn assert_golden(name: &str, actual: &str) {
        let path = goldens_dir().join(format!("{name}.lua"));
        if std::env::var("UPDATE_NPC_GOLDENS").as_deref() == Ok("1") {
            std::fs::create_dir_all(goldens_dir()).expect("goldens dir");
            std::fs::write(&path, actual).expect("write golden");
            return;
        }
        let expected = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!(
                "missing golden {} ({e}); run with UPDATE_NPC_GOLDENS=1",
                path.display()
            )
        });
        assert_eq!(
            expected, actual,
            "golden mismatch for {name}; UPDATE_NPC_GOLDENS=1 to refresh"
        );
    }

    fn repo_items() -> Option<ItemDatabase> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let ron =
            ItemDatabase::ron_path(&root.join("data"), tfs_rust_common::ProtocolVersion::V772);
        if !ron.exists() {
            return None;
        }
        Some(ItemDatabase::load_ron(&ron).expect("load items"))
    }

    #[test]
    fn parses_albert() {
        let Some(root) = ref_npc_root() else {
            return;
        };
        let path = root.join("albert.npc");
        let file = parse_npc_file(&root, &path).expect("parse albert");
        assert_eq!(file.name.as_deref(), Some("Albert"));
        assert!(!file.rules.is_empty());
        let pending = lower_npc(file, None).expect("lower");
        let lua = emit_npc_lua(&pending);
        assert!(lua.contains("NpcType(\"Albert\")"));
        assert!(lua.contains("queued_single_focus"));
    }

    #[test]
    fn golden_albert_quentin_suzy_bank() {
        let Some(root) = ref_npc_root() else {
            eprintln!("skip: reference npc dir missing");
            return;
        };
        let items = repo_items();
        let items_ref = items.as_ref();
        assert_golden("albert", &emit_named(&root, "albert", items_ref));
        assert_golden("quentin", &emit_named(&root, "quentin", items_ref));
        let suzy = emit_named(&root, "suzy", items_ref);
        assert!(
            suzy.contains("NpcCatalogs[\"gen-bank\"]"),
            "suzy should splice the bank catalog"
        );
        assert!(
            !suzy.contains("-- from gen-bank"),
            "suzy should not paste bank rules"
        );
        assert_golden("suzy", &suzy);
    }

    #[test]
    fn catalog_modules_cover_referenced_ndb_files() {
        let Some(root) = ref_npc_root() else {
            eprintln!("skip: reference npc dir missing");
            return;
        };
        let items = repo_items();
        let pending = import_legacy_root(&root, items.as_ref()).expect("import");
        let catalogs = collect_catalogs(&pending).expect("catalogs");
        assert_eq!(catalogs.len(), 22, "referenced .ndb catalogs");
        let bank = catalogs.get("gen-bank").expect("gen-bank");
        assert!(!bank.is_empty());
        let lua = emit_catalog_lua("gen-bank.ndb", bank);
        assert!(lua.starts_with(
            "-- Generated by import-npcs from gen-bank.ndb. Do not edit by hand.\nreturn {"
        ));
        assert!(lua.contains("line = "));
        assert_eq!(catalog_filename("gen-bank.ndb"), "gen_bank.lua");
        assert_eq!(
            catalog_table_key("gen-t-runes-prem-s.ndb"),
            "gen-t-runes-prem-s"
        );
    }

    #[test]
    fn parse_all_reference_corpus() {
        let Some(root) = ref_npc_root() else {
            eprintln!("skip: reference npc dir missing");
            return;
        };
        let items = repo_items();
        let pending = import_legacy_root(&root, items.as_ref()).expect("import all reference npcs");
        assert_eq!(pending.len(), 337, "expected 337 npc files");
        assert!(pending.iter().any(|p| p.name == "Albert"));
        assert!(pending.iter().any(|p| p.name == "Quentin"));
        assert!(pending.iter().any(|p| p.name == "Lokur"));
    }

    #[test]
    fn lowers_string_bless_town_promote() {
        let src = r#"
Name = "Pack"
Behaviour = {
"spell" -> String="Find Person", Topic=1
"hi" -> Bless(1), Town(2), Promote
}
"#;
        let root = std::env::temp_dir();
        let pending = parse_npc_source(&root, &root.join("pack.npc"), src)
            .and_then(|f| lower_npc(f, None))
            .expect("pack actions should lower");
        let dialogue = pending.dialogue.expect("dialogue");
        assert!(
            dialogue.rules.iter().any(|r| r
                .actions
                .iter()
                .any(|a| matches!(a, crate::npcs::DialogueAction::SetString { text, .. } if text == "find person"))),
            "String assignment"
        );
        assert!(
            dialogue.rules.iter().any(|r| r
                .actions
                .iter()
                .any(|a| matches!(a, crate::npcs::DialogueAction::Bless { .. }))),
            "Bless"
        );
        assert!(
            dialogue.rules.iter().any(|r| r
                .actions
                .iter()
                .any(|a| matches!(a, crate::npcs::DialogueAction::Town { .. }))),
            "Town"
        );
        assert!(
            dialogue.rules.iter().any(|r| r
                .actions
                .iter()
                .any(|a| matches!(a, crate::npcs::DialogueAction::Promote { .. }))),
            "Promote"
        );
    }

    #[test]
    fn parses_topic_after_assign() {
        let src = r#"
Name = "X"
Behaviour = {
"netlios" -> "questions?", Topic=1

Topic=1,"yes" -> Price=500, "hi", Topic=2
}
"#;
        let root = std::env::temp_dir();
        let file = parse_npc_source(&root, &root.join("x.npc"), src).expect("parse");
        assert_eq!(file.rules.len(), 2, "{:?}", file.rules);
    }
}
