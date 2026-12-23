//! The field names of a monster file (`data/monster/**/*.lua`), to report the others.

use mlua::Table;

use crate::known_fields::{FieldCheck, field_names};
use crate::monster_lua::{
    ChangeTargetDef, DefensesDef, ElementsDef, FlagsDef, ImmunitiesDef, LootDef, LoseTargetDef,
    MonsterDef, OutfitDef, SPELL_XML_NUM, TargetStrategyDef, VoiceDef, known_spell_xml_keys,
};

/// Fields of an attack or defense spell beside those of [`SPELL_XML_NUM`]. The last three are
/// the `strength` spell's.
const SPELL_FIELDS: &[&str] = &["effect", "shoot", "skills", "percent", "variation"];

const SUMMON_FIELDS: &[&str] = &[
    "name", "delay", "max", "force", "chance", "radius", "effect",
];

/// Every field of the file that the server does not know.
pub(crate) fn check(root: &Table) -> FieldCheck {
    // The two tables have a word each for the same damage.
    let mut check = FieldCheck::with_other_names(&[
        ("immunities.earth", "poison"),
        ("elements.poison", "earth"),
    ]);
    let mut known = field_names::<MonsterDef>().to_vec();
    known.extend(["schema", "summons"]);
    check.record(root, "", &known);

    let mut child = |name, known| check.child(root, "", name, known);
    child("outfit", field_names::<OutfitDef>());
    child("change_target", field_names::<ChangeTargetDef>());
    child("target_strategy", field_names::<TargetStrategyDef>());
    child("lose_target", field_names::<LoseTargetDef>());
    child("flags", field_names::<FlagsDef>());
    child("defenses", field_names::<DefensesDef>());
    child("immunities", field_names::<ImmunitiesDef>());
    child("elements", field_names::<ElementsDef>());

    let mut spell: Vec<&str> = SPELL_XML_NUM.iter().map(|(_, lua)| *lua).collect();
    spell.extend(SPELL_FIELDS);
    // The old names without `_` work as well.
    spell.extend(known_spell_xml_keys());
    check.rows(root, "", "attacks", &spell, &[]);
    if let Ok(defenses) = root.get::<Table>("defenses") {
        check.rows(&defenses, "defenses", "spells", &spell, &[]);
    }
    check.rows(root, "", "summons", SUMMON_FIELDS, &["max"]);
    check.rows(root, "", "voices", field_names::<VoiceDef>(), &[]);
    check.rows(root, "", "events", &[], &[]);
    loot(&mut check, root, "", "loot");
    check
}

/// A container in the loot has loot of its own in `child`.
fn loot(check: &mut FieldCheck, parent: &Table, place: &str, name: &str) {
    for (place, row) in check.rows(parent, place, name, field_names::<LootDef>(), &[]) {
        loot(check, &row, &place, "child");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problems(source: &str) -> Vec<String> {
        let lua = mlua::Lua::new();
        let table: Table = lua.load(source).eval().expect("table");
        check(&table).problems()
    }

    #[test]
    fn a_typo_is_found_in_every_part_of_the_file() {
        for (part, shown, meant) in [
            ("experiense = 5", "experiense", "experience"),
            (
                "outfit = { look_tipe = 5 }",
                "outfit.look_tipe",
                "look_type",
            ),
            (
                "change_target = { chanse = 5 }",
                "change_target.chanse",
                "chance",
            ),
            (
                "target_strategy = { neerest = 5 }",
                "target_strategy.neerest",
                "nearest",
            ),
            (
                "lose_target = { chanse = 5 }",
                "lose_target.chanse",
                "chance",
            ),
            ("flags = { hostil = true }", "flags.hostil", "hostile"),
            (
                "attacks = { { name = 'fire' }, { rnage = 1 } }",
                "attacks[2].rnage",
                "range",
            ),
            ("defenses = { armour = 5 }", "defenses.armour", "armor"),
            (
                "defenses = { spells = { { chance2 = 5, targte = true } } }",
                "defenses.spells[1].targte",
                "target",
            ),
            (
                "immunities = { lifedrain = true }",
                "immunities.lifedrain",
                "life_drain",
            ),
            (
                "immunities = { earth = true }",
                "immunities.earth",
                "poison",
            ),
            ("elements = { ise = 5 }", "elements.ise", "ice"),
            ("elements = { poison = 5 }", "elements.poison", "earth"),
            ("summons = { maxx = 2 }", "summons.maxx", "max"),
            ("voices = { { txt = 'a' } }", "voices[1].txt", "text"),
            (
                "summons = { max = 1, { name = 'a', forse = 1 } }",
                "summons[1].forse",
                "force",
            ),
            (
                "loot = { { id = 1, countmax = 2 } }",
                "loot[1].countmax",
                "count_max",
            ),
            (
                "loot = { { id = 1, child = { { chanc = 2 } } } }",
                "loot[1].child[1].chanc",
                "chance",
            ),
        ] {
            let found = problems(&format!("{{ schema = 1, name = 'A', {part} }}"));
            let hint = format!("(did you mean {meant}?)");
            assert!(
                found
                    .iter()
                    .any(|p| p.starts_with(&format!("{shown} is not")) && p.ends_with(&hint)),
                "{part}: {found:?}"
            );
        }
        // A named field between the rows of a list.
        for list in ["attacks", "voices", "loot", "summons", "events"] {
            let found = problems(&format!("{{ {list} = {{ chance = 5 }} }}"));
            assert_eq!(found.len(), 1, "{found:?}");
            assert!(found[0].starts_with(&format!("{list}.chance is not")));
        }
    }

    #[test]
    fn both_spellings_of_a_spell_field_are_fine() {
        let found = problems(
            "{ attacks = { { name = 'a', min_cycle = 1, mincycle = 1, drunkenness = 1 } } }",
        );
        assert_eq!(found, [] as [&str; 0]);
    }
}
