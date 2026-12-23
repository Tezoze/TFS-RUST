//! 7.4 spells (docs/740.md): a magic level instead of a level, 7.4 mana, no soul points, the
//! 7.4 rune charges, and teachers who ask for the magic level and the 7.4 price.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use tfs_rust_common::{DataPaths, MechanicsVersion, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::npcs::{
    DialogueAction, DialogueExpr, DialoguePredicate, DialogueRule, NpcDatabase, NpcDefinition,
    SessionVar,
};
use tfs_rust_content::spells::SpellRegistry;
use tfs_rust_lua::LuaRuntime;

type Row = (&'static str, u32, u32, Option<(u32, u32)>, i32);

/// (name, magic level, mana, rune (charges, magic level to use), price) from CipSoft's spell
/// pages of 15 December 2004. Berserk and Summon Creature have no fixed mana.
#[rustfmt::skip]
const SPELLS: &[Row] = &[
    ("Berserk", 5, 0, None, 2500),
    ("Energy Beam", 10, 100, None, 1000),
    ("Energy Strike", 3, 20, None, 800),
    ("Energy Wave", 20, 250, None, 2500),
    ("Fire Wave", 7, 80, None, 850),
    ("Flame Strike", 3, 20, None, 800),
    ("Force Strike", 2, 20, None, 600),
    ("Great Energy Beam", 14, 200, None, 1800),
    ("Poison Storm", 28, 600, None, 3400),
    ("Ultimate Explosion", 40, 800, None, 8000),
    ("Conjure Arrow", 2, 40, None, 450),
    ("Conjure Bolt", 6, 70, None, 750),
    ("Conjure Power Bolt", 14, 200, None, 2000),
    ("Enchant Staff", 22, 80, None, 2000),
    ("Explosive Arrow", 10, 120, None, 1000),
    ("Food", 0, 30, None, 150),
    ("Poisoned Arrow", 5, 70, None, 700),
    ("Heal Friend", 7, 70, None, 800),
    ("Intense Healing", 2, 40, None, 350),
    ("Light Healing", 1, 25, None, 170),
    ("Mass Healing", 19, 150, None, 2200),
    ("Ultimate Healing", 8, 80, None, 1000),
    ("Animate Dead", 7, 300, Some((2, 4)), 1200),
    ("Antidote Rune", 5, 50, Some((1, 0)), 600),
    ("Chameleon", 11, 150, Some((1, 4)), 1300),
    ("Convince Creature", 10, 100, Some((1, 5)), 1300),
    ("Desintegrate", 8, 100, Some((3, 4)), 900),
    ("Destroy Field", 6, 60, Some((3, 3)), 350),
    ("Energy Field", 5, 80, Some((3, 3)), 700),
    ("Energy Wall", 18, 250, Some((4, 9)), 2500),
    ("Energybomb", 18, 220, Some((2, 10)), 2300),
    ("Envenom", 7, 100, Some((3, 4)), 1000),
    ("Explosion", 12, 180, Some((3, 6)), 1800),
    ("Fire Field", 3, 60, Some((3, 1)), 500),
    ("Fire Wall", 13, 200, Some((4, 6)), 2000),
    ("Fireball", 5, 60, Some((3, 2)), 800),
    ("Firebomb", 9, 150, Some((2, 5)), 1500),
    ("Great Fireball", 9, 120, Some((2, 4)), 1200),
    ("Heavy Magic Missile", 3, 70, Some((5, 1)), 600),
    ("Intense Healing Rune", 4, 60, Some((1, 1)), 600),
    ("Light Magic Missile", 1, 40, Some((5, 0)), 200),
    ("Magic Wall", 14, 250, Some((4, 9)), 2100),
    ("Paralyze", 35, 900, Some((1, 18)), 1900),
    ("Poison Field", 2, 50, Some((3, 0)), 300),
    ("Poison Wall", 11, 160, Some((4, 5)), 1600),
    ("Poisonbomb", 8, 130, Some((2, 4)), 1000),
    ("Soulfire", 13, 150, Some((2, 7)), 1800),
    ("Sudden Death", 25, 220, Some((1, 15)), 3000),
    ("Ultimate Healing Rune", 11, 100, Some((1, 4)), 1500),
    ("Antidote", 2, 30, None, 150),
    ("Cancel Invisibility", 12, 200, None, 1600),
    ("Challenge", 4, 90, None, 2000),
    ("Creature Illusion", 10, 100, None, 1000),
    ("Find Person", 0, 20, None, 80),
    ("Great Light", 3, 60, None, 500),
    ("Haste", 4, 60, None, 600),
    ("Invisibility", 15, 210, None, 1000),
    ("Levitate", 3, 50, None, 500),
    ("Light", 0, 20, None, 100),
    ("Magic Rope", 1, 20, None, 200),
    ("Magic Shield", 4, 50, None, 450),
    ("Strong Haste", 8, 100, None, 1300),
    ("Summon Creature", 16, 0, None, 2000),
    ("Ultimate Light", 12, 140, None, 1600),
    ("Undead Legion", 15, 500, None, 2000),
    ("Wild Growth", 13, 220, None, 2000),
];

fn data_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn runtime(version: MechanicsVersion) -> LuaRuntime {
    let runtime = LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(data_root(), version))
        .expect("data paths");
    runtime
}

fn spells(version: impl Into<MechanicsVersion>) -> SpellRegistry {
    runtime(version.into())
        .load_spell_scripts(&data_root())
        .expect("spells")
}

fn npcs(version: impl Into<MechanicsVersion>) -> NpcDatabase {
    let version = version.into();
    let items = ItemDatabase::load_version(&data_root(), version).expect("items.ron");
    runtime(version)
        .load_npc_definitions(&data_root(), &items)
        .expect("NPCs")
}

#[test]
fn spells_740_match_the_cipsoft_pages() {
    let old = spells(MechanicsVersion::V740);
    let base = spells(ProtocolVersion::V772);
    let names =
        |r: &SpellRegistry| -> BTreeSet<String> { r.instant_by_name.keys().cloned().collect() };
    assert_eq!(names(&old), names(&base));
    for &(name, magic_level, mana, _, _) in SPELLS {
        let spell = &old.instant_by_name[name];
        assert_eq!(
            (spell.level, spell.magic_level, spell.mana, spell.soul),
            (0, magic_level, mana, 0),
            "{name}"
        );
        // Magic level 0 must not make a spell free to cast without learning it.
        assert!(magic_level > 0 || spell.need_learn, "{name}");
        let before = &base.instant_by_name[name];
        assert!(before.level > 0, "{name}");
        assert_eq!(
            (
                &spell.words,
                spell.is_premium,
                spell.mana_percent,
                spell.cooldown
            ),
            (
                &before.words,
                before.is_premium,
                before.mana_percent,
                before.cooldown
            ),
            "{name}"
        );
        if name != "Animate Dead" {
            assert_eq!(spell.vocations, before.vocations, "{name}");
        }
    }
    let animate = &old.instant_by_name["Animate Dead"].vocations;
    assert!(animate.iter().any(|v| v == "Druid"));
    assert_eq!(old.runes_by_id.len(), base.runes_by_id.len());
}

/// Rows a 7.4 copy may change. Everything else stays the 7.72 file, so a later fix to the base is
/// not lost in the copy.
fn is_cost_line(line: &str) -> bool {
    [
        "-- 7.4 ",
        "spell:mana(",
        "spell:level(",
        "spell:magicLevel(",
        "spell:needLearn(",
        "spell:soul(",
        "rune:charges(",
        "rune:runeMagicLevel(",
    ]
    .iter()
    .any(|p| line.starts_with(p))
        || line.contains("conjureItem(spell, 3147")
        // Conjure Arrow and Conjure Bolt make more in 7.4.
        || line.contains("conjureItem(spell, 0, 3447, ")
        || line.contains("conjureItem(spell, 0, 3446, ")
}

#[test]
fn spell_files_740_differ_only_in_costs() {
    let base = data_root().join("scripts/spells");
    let old = data_root().join("versions/740/scripts/spells");
    let rest = |path: &Path| -> Vec<String> {
        std::fs::read_to_string(path)
            .expect("spell file")
            .lines()
            .filter(|l| !is_cost_line(l) && !l.starts_with("spell:vocation("))
            // Souls came after 7.4.
            .map(|l| l.replace(", soul = 3 }", " }"))
            .collect()
    };
    let mut count = 0;
    for folder in ["attack", "conjuring", "healing", "runes", "support"] {
        for entry in std::fs::read_dir(base.join(folder)).expect("spell folder") {
            let file = entry.expect("entry").path();
            let copy = old.join(folder).join(file.file_name().expect("name"));
            assert_eq!(rest(&copy), rest(&file), "{}", copy.display());
            count += 1;

            let text = std::fs::read_to_string(&copy).expect("copy");
            let name = text
                .lines()
                .find_map(|l| l.strip_prefix("spell:name(\"")?.split('"').next())
                .expect("name");
            let row = SPELLS.iter().find(|r| r.0 == name).expect("row");
            if let Some((charges, use_level)) = row.3 {
                // The conjured rune holds as many charges as the rune spell declares.
                for want in [
                    format!(", {charges})"),
                    format!("rune:charges({charges})"),
                    format!("rune:runeMagicLevel({use_level})"),
                ] {
                    assert!(text.contains(&want), "{name}: {want}");
                }
                let conjure = text
                    .lines()
                    .find(|l| l.contains("conjureItem(spell, 3147"))
                    .expect("conjure");
                assert!(conjure.ends_with(&format!(", {charges})")), "{name}");
            }
        }
    }
    assert_eq!(count, SPELLS.len());
}

#[test]
fn conjured_ammunition_740() {
    for (file, id, old, base) in [
        ("conjure_arrow", 3447, 15, 10),
        ("conjure_bolt", 3446, 10, 5),
    ] {
        for (folder, amount) in [("versions/740/", old), ("", base)] {
            let path = format!("{folder}scripts/spells/conjuring/{file}.lua");
            let text = std::fs::read_to_string(data_root().join(&path)).expect("spell file");
            let want = format!("conjureItem(spell, 0, {id}, {amount}, ");
            assert!(text.contains(&want), "{path}");
        }
    }
}

fn rules(npc: &NpcDefinition) -> &[DialogueRule] {
    npc.dialogue.as_ref().map_or(&[], |d| &d.rules)
}

fn teachers(db: &NpcDatabase) -> Vec<&NpcDefinition> {
    db.iter()
        .map(std::convert::AsRef::as_ref)
        .filter(|n| {
            rules(n)
                .iter()
                .flat_map(|r| &r.actions)
                .any(|a| matches!(a, DialogueAction::TeachSpell { .. }))
        })
        .collect()
}

fn say(rule: &DialogueRule) -> &str {
    rule.actions
        .iter()
        .find_map(|a| match a {
            DialogueAction::Say { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .unwrap_or("")
}

fn words(rule: &DialogueRule) -> Vec<&str> {
    rule.predicates
        .iter()
        .filter_map(|p| match p {
            DialoguePredicate::Words { patterns, .. } => Some(patterns),
            _ => None,
        })
        .flatten()
        .map(String::as_str)
        .collect()
}

fn quoted(text: &str) -> Vec<&str> {
    text.split('\'').skip(1).step_by(2).collect()
}

/// Teachers write some names their own way.
fn row(taught: &str) -> &'static Row {
    let name = match taught {
        "Invisible" => "Invisibility",
        "Power Bolt" => "Conjure Power Bolt",
        other => other,
    };
    let key = |n: &str| n.replace(' ', "").to_lowercase();
    SPELLS
        .iter()
        .find(|r| key(r.0) == key(name))
        .unwrap_or_else(|| panic!("no spell {taught}"))
}

/// (magic) level -> the spells a teacher lists for it, per dialogue topic.
fn lists(npc: &NpcDefinition) -> BTreeMap<(String, u32), Vec<String>> {
    let mut out = BTreeMap::new();
    for rule in rules(npc) {
        let text = say(rule);
        let number = text
            .split_once("or level ")
            .or_else(|| text.split_once("or magic level "));
        let Some((_, rest)) = number else { continue };
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() || quoted(text).is_empty() {
            continue;
        }
        assert_eq!(words(rule), [format!("{digits}$")], "{}: {text}", npc.name);
        let topic = rule
            .predicates
            .iter()
            .filter(|p| !matches!(p, DialoguePredicate::Words { .. }))
            .filter_map(|p| match p {
                DialoguePredicate::Expression { rhs, .. } => Some(format!("{rhs:?}")),
                _ => None,
            })
            .collect::<String>();
        let names = quoted(text).into_iter().map(str::to_owned).collect();
        let previous = out.insert((topic, digits.parse().expect("level")), names);
        assert!(previous.is_none(), "{}: {text}", npc.name);
    }
    out
}

#[test]
fn teachers_740_ask_for_magic_levels() {
    let old = npcs(MechanicsVersion::V740);
    let base = npcs(ProtocolVersion::V772);
    let teachers = teachers(&old);
    assert_eq!(teachers.len(), 34);
    let mut listing = 0;
    for npc in teachers {
        let name = &npc.name;
        let before = base.get_by_name(name).expect("NPC in 7.72");

        // "For magic level 5 I have ...": the same spells, sorted by magic level.
        let (now, then) = (lists(npc), lists(before));
        for ((_, level), spells) in &now {
            for spell in spells {
                assert_eq!(row(spell).1, *level, "{name}: {spell}");
            }
        }
        let all = |l: &BTreeMap<(String, u32), Vec<String>>| {
            let mut v: Vec<(String, String)> = l
                .iter()
                .flat_map(|((t, _), s)| s.iter().map(move |s| (t.clone(), s.clone())))
                .collect();
            v.sort();
            v
        };
        assert_eq!(all(&now), all(&then), "{name}");
        listing += usize::from(!now.is_empty());

        for rule in rules(npc) {
            let text = say(rule);
            let plain = text.replace("magic level", "").to_lowercase();
            assert!(!plain.contains("level"), "{name}: {text}");
            for p in &rule.predicates {
                let p = format!("{p:?}");
                if p.contains("SpellLevel") {
                    assert!(p.contains("expr: MagicLevel"), "{name}: {p}");
                }
            }
        }
    }
    assert_eq!(listing, 23);
}

#[test]
fn teachers_740_charge_the_7_4_price() {
    let offers = |db: &NpcDatabase| -> BTreeMap<String, BTreeSet<i32>> {
        let mut out: BTreeMap<String, BTreeSet<i32>> = BTreeMap::new();
        for npc in teachers(db) {
            for rule in rules(npc) {
                let lit = |want: SessionVar| {
                    rule.actions.iter().find_map(|a| match a {
                        DialogueAction::SetSession {
                            var,
                            expr: DialogueExpr::Lit(v),
                            ..
                        } if *var == want => Some(*v),
                        _ => None,
                    })
                };
                let (Some(1..=102), Some(price)) = (lit(SessionVar::Type), lit(SessionVar::Price))
                else {
                    continue;
                };
                let spell = quoted(say(rule));
                assert_eq!(spell.len(), 1, "{}: {}", npc.name, say(rule));
                out.entry(row(spell[0]).0.to_owned())
                    .or_default()
                    .insert(price);
            }
        }
        out
    };
    let (old, base) = (
        offers(&npcs(MechanicsVersion::V740)),
        offers(&npcs(ProtocolVersion::V772)),
    );
    assert_eq!(old.len(), SPELLS.len(), "every spell has a teacher");
    for &(name, .., price) in SPELLS {
        assert_eq!(old[name], BTreeSet::from([price]), "{name}");
    }
    let changed: Vec<&str> = old
        .iter()
        .filter(|(name, price)| base[*name] != **price)
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(
        changed,
        [
            "Convince Creature",
            "Destroy Field",
            "Food",
            "Heavy Magic Missile",
            "Invisibility",
            "Light Magic Missile",
        ]
    );
}
