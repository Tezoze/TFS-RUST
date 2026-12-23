//! Shape of the `formulas` and `rules` tables in `data/formulas/<version>.lua`.
//!
//! Two layouts load. The flat one keeps every key in `formulas` and is what `parse_profile`
//! reads. The shipped files are written in the other: the numbers grouped inside `formulas`
//! (`combat`, `armor`, `magic`, `speed`, `death`, `experience`) and the bank, shop and PvP
//! numbers in a separate `rules` table. [`normalize`] moves both onto the flat keys before parsing. The same
//! pass reports keys and values the loader does not know, so a typo is not silently ignored.

use mlua::{Lua, Table, Value};

#[derive(Clone, Copy)]
enum Kind {
    Num,
    Bool,
    /// One of these strings.
    Enum(&'static [&'static str]),
}

const SPELL_MODES: &[&str] = &["additive", "scale"];

/// Every key of the flat layout, as a dotted path.
const SCHEMA: &[(&str, Kind)] = &[
    // The version this file builds on. The loader has merged it by the time the keys are read.
    ("base", Kind::Num),
    ("defenseGateMs", Kind::Num),
    ("armor", Kind::Enum(&["randomized", "full"])),
    (
        "playerSpeed",
        Kind::Enum(&["classic", "772", "retail", "1098", "balanced"]),
    ),
    ("deathPenalty", Kind::Enum(&["flat", "curve"])),
    ("vocationDamageMultipliers", Kind::Bool),
    ("hasteOffsets.haste", Kind::Num),
    ("hasteOffsets.strongHaste", Kind::Num),
    ("fightModes.offensiveAtk", Kind::Num),
    ("fightModes.defensiveAtk", Kind::Num),
    ("fightModes.offensiveDef", Kind::Num),
    ("fightModes.defensiveDef", Kind::Num),
    ("spell.mode", Kind::Enum(SPELL_MODES)),
    ("spell.levelMult", Kind::Num),
    ("spell.magicMult", Kind::Num),
    ("spell.levelDiv", Kind::Num),
    ("spell.magicBase", Kind::Num),
    ("spell.levelAddDiv", Kind::Num),
    ("heal.mode", Kind::Enum(SPELL_MODES)),
    ("heal.levelMult", Kind::Num),
    ("heal.magicMult", Kind::Num),
    ("heal.levelDiv", Kind::Num),
    ("heal.magicBase", Kind::Num),
    ("heal.levelAddDiv", Kind::Num),
    ("berserk.mode", Kind::Enum(&["classic", "weapon"])),
    ("berserk.levelDiv", Kind::Num),
    ("berserk.minMult", Kind::Num),
    ("berserk.minBase", Kind::Num),
    ("berserk.maxMult", Kind::Num),
    ("berserk.maxBase", Kind::Num),
    ("damageTuning.skillMult", Kind::Num),
    ("damageTuning.skillBase", Kind::Num),
    ("damageTuning.randomMax", Kind::Num),
    ("attackTuning.skillMult", Kind::Num),
    ("attackTuning.skillBase", Kind::Num),
    ("attackTuning.divisor", Kind::Num),
    ("attackTuning.levelDiv", Kind::Num),
    ("attackTuning.distanceMinLevelDiv", Kind::Num),
    ("armorTuning.minArmorForRandom", Kind::Num),
    ("armorTuning.divisor", Kind::Num),
    ("deathResetLevel", Kind::Num),
    ("deathLossPercent.base", Kind::Num),
    ("deathLossPercent.promoted", Kind::Num),
    ("deathLossPercent.perBlessing", Kind::Num),
    ("stamina.hours", Kind::Num),
    ("stamina.regenSeconds", Kind::Num),
    ("stamina.offlineDelaySeconds", Kind::Num),
    ("stamina.regenOnline", Kind::Bool),
    ("stamina.noLootMinutes", Kind::Num),
    ("stamina.halfExpMinutes", Kind::Num),
    ("stamina.killMinutes", Kind::Num),
    ("stamina.happyHour.minutes", Kind::Num),
    ("stamina.happyHour.regenSeconds", Kind::Num),
    ("stamina.happyHour.expPercent", Kind::Num),
    ("sharedExperience.bonusPercent", Kind::Num),
    ("sharedExperience.bonusAboveExp", Kind::Num),
    ("bank.juniorLimit", Kind::Num),
    ("shop.backpack", Kind::Num),
    ("shop.backpackPrice", Kind::Num),
    ("pvp.lootProtectionMs", Kind::Num),
    ("pvp.moveAttackDelayMs", Kind::Num),
    ("pvp.blackSkullDays", Kind::Num),
    ("pvp.optionalPvpWalkThroughMs", Kind::Num),
    ("game.healingRunesPreferCaster", Kind::Bool),
    ("game.fieldsHurtPlayersInFull", Kind::Bool),
    ("game.onlyTopItemMoves", Kind::Bool),
    ("game.spellGroups", Kind::Bool),
    ("game.equipmentRequirements", Kind::Bool),
    ("game.lootMessage", Kind::Bool),
];

/// Flat tables that may be `false` instead, to switch the rule off.
const OFF_GROUPS: &[&str] = &["hasteOffsets"];

/// Flat top-level keys that the `rules` table may hold instead.
const RULES: &[&str] = &["bank", "shop", "pvp", "game"];

/// Grouped path -> flat path. A path naming a table moves the whole table.
const MOVES: &[(&str, &str)] = &[
    ("combat.weapon", "attackTuning"),
    ("combat.roll", "damageTuning"),
    ("combat.fightModes", "fightModes"),
    ("combat.vocationMultipliers", "vocationDamageMultipliers"),
    ("combat.defenseGateMs", "defenseGateMs"),
    ("armor.mode", "armor"),
    ("armor.minForRandom", "armorTuning.minArmorForRandom"),
    ("armor.divisor", "armorTuning.divisor"),
    ("magic.spell", "spell"),
    ("magic.heal", "heal"),
    ("magic.berserk", "berserk"),
    ("speed.player", "playerSpeed"),
    ("speed.hasteOffsets", "hasteOffsets"),
    ("death.model", "deathPenalty"),
    ("death.lossPercent", "deathLossPercent"),
    ("death.resetLevel", "deathResetLevel"),
    ("experience.shared", "sharedExperience"),
    ("experience.stamina", "stamina"),
];

/// Move `rules` and the grouped keys onto the flat keys `parse_profile` reads and return one
/// message per key or value the loader does not know. Messages name keys as the file wrote them.
pub(super) fn normalize(lua: &Lua, formulas: &Table) -> Vec<String> {
    let mut problems = Vec::new();
    // Flat path -> the name the file wrote it under.
    let mut renames: Vec<(String, String)> = Vec::new();

    match lua.globals().get::<Value>("rules") {
        Ok(Value::Table(rules)) => {
            for pair in rules.pairs::<Value, Value>() {
                let Ok((key, value)) = pair else { continue };
                let Some(key) = child_path("", &key, "rules", &mut problems) else {
                    continue;
                };
                if RULES.contains(&key.as_str()) {
                    let _ = formulas.raw_set(key.as_str(), value);
                    renames.push((key.clone(), format!("rules.{key}")));
                } else if SCHEMA.iter().any(|(known, _)| is_at_or_under(known, &key)) {
                    problems.push(format!("rules.{key} belongs in formulas"));
                } else {
                    let shown = format!("rules.{key}");
                    problems.push(unknown_key(&shown, &key, RULES.iter().copied()));
                }
            }
        }
        Ok(Value::Nil) | Err(_) => {}
        Ok(_) => problems.push("rules should be a table".to_string()),
    }

    let mut roots: Vec<&str> = MOVES.iter().map(|(new, _)| first_segment(new)).collect();
    roots.dedup();
    let group_tables: Vec<(&str, Table)> = roots
        .into_iter()
        .filter_map(|root| match formulas.get::<Value>(root) {
            Ok(Value::Table(t)) => Some((root, t)),
            _ => None,
        })
        .collect();
    for (root, table) in &group_tables {
        check_grouped(table, root, &mut problems);
    }

    let mut applied: Vec<(&str, &str, Value)> = Vec::new();
    for (new, flat) in MOVES {
        if let Some(value) = get_path(formulas, new) {
            applied.push((flat, new, value));
        }
    }
    for (root, _) in &group_tables {
        let _ = formulas.raw_set(*root, Value::Nil);
    }
    for (flat, _, value) in &applied {
        set_path(lua, formulas, flat, value.clone());
    }

    renames.extend(
        applied
            .iter()
            .map(|(flat, new, _)| ((*flat).to_string(), format!("formulas.{new}"))),
    );
    check_flat(formulas, "", &renames, &mut problems);
    problems
}

/// Report entries of a grouped table that no move covers.
fn check_grouped(table: &Table, prefix: &str, problems: &mut Vec<String>) {
    for pair in table.pairs::<Value, Value>() {
        let Ok((key, value)) = pair else { continue };
        let Some(path) = child_path(prefix, &key, "formulas", problems) else {
            continue;
        };
        if matches!(value, Value::Function(_)) {
            continue;
        }
        let moved = MOVES.iter().any(|(new, _)| is_at_or_under(&path, new));
        if moved {
            continue;
        }
        let is_group = MOVES.iter().any(|(new, _)| is_under(new, &path));
        match (is_group, &value) {
            (true, Value::Table(t)) => check_grouped(t, &path, problems),
            (true, _) => problems.push(format!("formulas.{path} should be a table")),
            (false, _) => {
                let siblings = MOVES.iter().map(|(new, _)| *new);
                problems.push(unknown_key(&format!("formulas.{path}"), &path, siblings));
            }
        }
    }
}

/// Report entries of the flat layout that are not in [`SCHEMA`] or hold the wrong kind of value.
fn check_flat(
    table: &Table,
    prefix: &str,
    renames: &[(String, String)],
    problems: &mut Vec<String>,
) {
    for pair in table.pairs::<Value, Value>() {
        let Ok((key, value)) = pair else { continue };
        let Some(path) = child_path(prefix, &key, "formulas", problems) else {
            continue;
        };
        if matches!(value, Value::Function(_)) {
            continue;
        }
        let shown = written_name(&path, renames);
        if let Some((_, kind)) = SCHEMA.iter().find(|(known, _)| *known == path) {
            if let Some(problem) = check_value(&shown, *kind, &value) {
                problems.push(problem);
            }
            continue;
        }
        let is_group = SCHEMA.iter().any(|(known, _)| is_under(known, &path));
        match (is_group, &value) {
            (true, Value::Table(t)) => check_flat(t, &path, renames, problems),
            (true, Value::Boolean(false)) if OFF_GROUPS.contains(&path.as_str()) => {}
            (true, _) => problems.push(format!("{shown} should be a table")),
            (false, _) => {
                let roots = MOVES.iter().map(|(new, _)| first_segment(new));
                let siblings = SCHEMA.iter().map(|(known, _)| *known).chain(roots);
                problems.push(unknown_key(&shown, &path, siblings));
            }
        }
    }
}

fn check_value(shown: &str, kind: Kind, value: &Value) -> Option<String> {
    let is_num = matches!(value, Value::Integer(_) | Value::Number(_));
    let text = match value {
        Value::String(s) => Some(s.to_string_lossy()),
        _ => None,
    };
    let expected = match kind {
        Kind::Num if is_num => return None,
        Kind::Num => "a number",
        Kind::Bool if matches!(value, Value::Boolean(_)) => return None,
        Kind::Bool => "true or false",
        Kind::Enum(options) => {
            let Some(text) = text else {
                return Some(format!("{shown} should be one of: {}", options.join(", ")));
            };
            if options.contains(&text.as_str()) {
                return None;
            }
            return Some(format!(
                "{shown} = \"{text}\" is not one of: {}",
                options.join(", ")
            ));
        }
    };
    Some(format!("{shown} should be {expected}"))
}

/// `shown` is the full name as the file wrote it; `path` is where it sits among `known` paths.
fn unknown_key<'a>(shown: &str, path: &str, known: impl Iterator<Item = &'a str>) -> String {
    let (parent, name) = match path.rsplit_once('.') {
        Some((parent, name)) => (Some(parent), name),
        None => (None, path),
    };
    let mut best: Option<(usize, &str)> = None;
    for candidate in known {
        let rest = match parent {
            Some(parent) if is_under(candidate, parent) => &candidate[parent.len() + 1..],
            Some(_) => continue,
            None => candidate,
        };
        let sibling = first_segment(rest);
        let distance = edit_distance(&name.to_lowercase(), &sibling.to_lowercase());
        if distance <= 2 && best.is_none_or(|(d, _)| distance < d) {
            best = Some((distance, sibling));
        }
    }
    match best {
        Some((_, sibling)) => {
            format!("{shown} is not a known key (did you mean {sibling}?)")
        }
        None => format!("{shown} is not a known key"),
    }
}

/// `prefix.key` for a string key. Any other key is reported and skipped.
fn child_path(prefix: &str, key: &Value, root: &str, problems: &mut Vec<String>) -> Option<String> {
    let Value::String(key) = key else {
        let place = if prefix.is_empty() {
            root.to_string()
        } else {
            format!("{root}.{prefix}")
        };
        problems.push(format!("{place} has an entry without a name"));
        return None;
    };
    let key = key.to_string_lossy();
    Some(if prefix.is_empty() {
        key
    } else {
        format!("{prefix}.{key}")
    })
}

/// The full name the file wrote a flat path under.
fn written_name(path: &str, renames: &[(String, String)]) -> String {
    renames
        .iter()
        .filter(|(flat, _)| is_at_or_under(path, flat))
        .max_by_key(|(flat, _)| flat.len())
        .map_or_else(
            || format!("formulas.{path}"),
            |(flat, written)| format!("{written}{}", &path[flat.len()..]),
        )
}

fn first_segment(path: &str) -> &str {
    path.split('.').next().unwrap_or(path)
}

/// `path` is strictly below `ancestor`.
fn is_under(path: &str, ancestor: &str) -> bool {
    path.len() > ancestor.len()
        && path.starts_with(ancestor)
        && path.as_bytes()[ancestor.len()] == b'.'
}

fn is_at_or_under(path: &str, ancestor: &str) -> bool {
    path == ancestor || is_under(path, ancestor)
}

fn get_path(root: &Table, path: &str) -> Option<Value> {
    let mut table = root.clone();
    let mut segments = path.split('.').peekable();
    while let Some(segment) = segments.next() {
        let value = table.get::<Value>(segment).ok()?;
        if segments.peek().is_none() {
            return (!matches!(value, Value::Nil)).then_some(value);
        }
        let Value::Table(next) = value else {
            return None;
        };
        table = next;
    }
    None
}

fn set_path(lua: &Lua, root: &Table, path: &str, value: Value) {
    let mut table = root.clone();
    let mut segments = path.split('.').peekable();
    while let Some(segment) = segments.next() {
        if segments.peek().is_none() {
            let _ = table.raw_set(segment, value);
            return;
        }
        let next = match table.get::<Value>(segment) {
            Ok(Value::Table(next)) => next,
            _ => {
                let Ok(next) = lua.create_table() else { return };
                let _ = table.raw_set(segment, next.clone());
                next
            }
        };
        table = next;
    }
}

/// Where a flat key is written in the grouped layout, with its `formulas.` or `rules.` root.
#[cfg(test)]
fn grouped_path(flat: &str) -> String {
    let moved = MOVES
        .iter()
        .filter(|(_, from)| is_at_or_under(flat, from))
        .max_by_key(|(_, from)| from.len());
    match moved {
        Some((new, from)) => format!("formulas.{new}{}", &flat[from.len()..]),
        None if RULES.contains(&first_segment(flat)) => format!("rules.{flat}"),
        None => format!("formulas.{flat}"),
    }
}

/// One table of the grouped layout, for [`emit_defs`].
#[cfg(test)]
#[derive(Default)]
struct DefsTable {
    fields: std::collections::BTreeMap<String, DefsField>,
}

#[cfg(test)]
enum DefsField {
    Value(Kind),
    Table(DefsTable),
}

/// LuaLS stubs for the `formulas` and `rules` globals (`lua-defs/formulas.d.lua`), built from
/// [`SCHEMA`], [`MOVES`] and [`RULES`] so they list exactly the keys the loader reads.
#[cfg(test)]
fn emit_defs() -> String {
    let mut root = DefsTable::default();
    for (flat, kind) in SCHEMA {
        let path = grouped_path(flat);
        let mut table = &mut root;
        let mut segments = path.split('.').peekable();
        while let Some(segment) = segments.next() {
            if segments.peek().is_none() {
                table
                    .fields
                    .insert(segment.to_string(), DefsField::Value(*kind));
                break;
            }
            let next = table
                .fields
                .entry(segment.to_string())
                .or_insert_with(|| DefsField::Table(DefsTable::default()));
            let DefsField::Table(next) = next else { break };
            table = next;
        }
    }

    let mut out = String::from(
        "---@meta\n\
         -- The `formulas` and `rules` globals set by `data/formulas/<mechanicsVersion>.lua`.\n\
         -- Generated from the loader's key list (`crates/tfs-rust-core/src/formulas/layout.rs`).\n\
         -- Do not edit. Regenerate with:\n\
         --   TFS_WRITE_FORMULAS_DEFS=1 cargo test -p tfs-rust-core formulas_defs\n",
    );
    for (name, field) in &root.fields {
        if let DefsField::Table(table) = field {
            emit_class(name, name, table, &mut out);
        }
    }
    out
}

/// Classes of the nested tables first, then the class of `table` itself. A root table
/// (`formulas`, `rules`) also declares its global.
#[cfg(test)]
fn emit_class(path: &str, name: &str, table: &DefsTable, out: &mut String) {
    use std::fmt::Write as _;

    for (child, field) in &table.fields {
        if let DefsField::Table(nested) = field {
            emit_class(&format!("{path}.{child}"), child, nested, out);
        }
    }
    let _ = writeln!(out, "\n---@class {}", class_name(path));
    for (child, field) in &table.fields {
        let child_path = format!("{path}.{child}");
        let ty = match field {
            DefsField::Value(Kind::Num) => "number".to_string(),
            DefsField::Value(Kind::Bool) => "boolean".to_string(),
            DefsField::Value(Kind::Enum(options)) => quoted(options),
            DefsField::Table(_) if OFF_GROUPS.iter().any(|g| grouped_path(g) == child_path) => {
                format!("{}|false", class_name(&child_path))
            }
            DefsField::Table(_) => class_name(&child_path),
        };
        let _ = writeln!(out, "---@field {child}? {ty}");
    }
    if path == name {
        let _ = writeln!(out, "{name} = {{}}");
    }
}

/// `formulas.combat.weapon` -> `TfsFormulasCombatWeapon`.
#[cfg(test)]
fn class_name(path: &str) -> String {
    let mut name = String::from("Tfs");
    for segment in path.split('.') {
        let mut chars = segment.chars();
        if let Some(first) = chars.next() {
            name.extend(first.to_uppercase());
            name.push_str(chars.as_str());
        }
    }
    name
}

#[cfg(test)]
fn quoted(options: &[&str]) -> String {
    options
        .iter()
        .map(|option| format!("\"{option}\""))
        .collect::<Vec<_>>()
        .join("|")
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (diagonal + usize::from(ca != *cb))
                .min(above + 1)
                .min(row[j] + 1);
            diagonal = above;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problems_of(chunk: &str) -> Vec<String> {
        let lua = Lua::new();
        lua.load(chunk).exec().unwrap();
        let formulas: Table = lua.globals().get("formulas").unwrap();
        normalize(&lua, &formulas)
    }

    #[test]
    fn rules_land_on_the_flat_keys() {
        let lua = Lua::new();
        lua.load(
            r"formulas = { pvp = { lootProtectionMs = 1 } }
              rules = { bank = { juniorLimit = 5 }, pvp = { blackSkullDays = 45 } }",
        )
        .exec()
        .unwrap();
        let formulas: Table = lua.globals().get("formulas").unwrap();
        assert_eq!(normalize(&lua, &formulas), Vec::<String>::new());
        let flat: bool = lua
            .load(
                r"local f = formulas
                  return f.bank.juniorLimit == 5 and f.pvp.blackSkullDays == 45
                    and f.pvp.lootProtectionMs == nil",
            )
            .eval()
            .unwrap();
        assert!(flat);
    }

    #[test]
    fn rules_problems_are_reported() {
        assert_eq!(
            problems_of(r"formulas = {} rules = { bnk = { juniorLimit = 5 } }"),
            ["rules.bnk is not a known key (did you mean bank?)"]
        );
        assert_eq!(
            problems_of(r"formulas = {} rules = { pvp = { blackSkulDays = 45 } }"),
            ["rules.pvp.blackSkulDays is not a known key (did you mean blackSkullDays?)"]
        );
        assert_eq!(
            problems_of(r#"formulas = {} rules = { spell = { mode = "scale" } }"#),
            ["rules.spell belongs in formulas"]
        );
        assert_eq!(
            problems_of(r#"formulas = {} rules = { bank = { juniorLimit = "many" } }"#),
            ["rules.bank.juniorLimit should be a number"]
        );
    }

    /// A knob that was removed is reported like any other unknown key.
    #[test]
    fn removed_knobs_are_reported() {
        assert_eq!(
            problems_of(
                r"formulas = { fishing = { diff = 80 }, magic = { exhaustGroups = true } }
                  rules = { lootMessage = true }"
            )
            .len(),
            3
        );
    }

    /// `lua-defs/formulas.d.lua` is [`emit_defs`]' output. Set `TFS_WRITE_FORMULAS_DEFS=1` to
    /// rewrite it after changing the key list.
    #[test]
    fn formulas_defs_file_is_current() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lua-defs/formulas.d.lua");
        let emitted = emit_defs();
        if std::env::var_os("TFS_WRITE_FORMULAS_DEFS").is_some() {
            std::fs::write(&path, &emitted).unwrap();
        }
        let committed = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n");
        assert!(
            committed == emitted,
            "lua-defs/formulas.d.lua is stale; run \
             `TFS_WRITE_FORMULAS_DEFS=1 cargo test -p tfs-rust-core formulas_defs`"
        );
    }

    /// Every table a shipped file writes is one the stubs declare.
    #[test]
    fn formulas_defs_cover_the_shipped_layout() {
        let defs = emit_defs();
        for class in [
            "TfsFormulasCombatWeapon",
            "TfsFormulasSpeedHasteOffsets|false",
            "TfsFormulasExperienceStaminaHappyHour",
            "TfsRulesBank",
            "TfsRulesPvp",
        ] {
            assert!(defs.contains(class), "{class}");
        }
        assert!(defs.contains("---@field model? \"flat\"|\"curve\""));
        assert!(!defs.contains("armorTuning") && !defs.contains("TfsFormulasPvp"));
    }

    #[test]
    fn shipped_files_have_no_unknown_keys_or_values() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/formulas");
        for version in ["772", "800", "860", "1098"] {
            let chunk = std::fs::read_to_string(dir.join(format!("{version}.lua"))).unwrap();
            assert_eq!(problems_of(&chunk), Vec::<String>::new(), "{version}.lua");
        }
    }

    #[test]
    fn grouped_keys_land_on_the_flat_keys() {
        let lua = Lua::new();
        lua.load(
            r#"formulas = {
                 armor = { mode = "full", minForRandom = 3 },
                 speed = { hasteOffsets = false },
                 death = { model = "curve" },
                 pvp = { blackSkullDays = 45 },
               }"#,
        )
        .exec()
        .unwrap();
        let formulas: Table = lua.globals().get("formulas").unwrap();
        assert_eq!(normalize(&lua, &formulas), Vec::<String>::new());
        let flat: bool = lua
            .load(
                r#"local f = formulas
                   return f.armor == "full" and f.armorTuning.minArmorForRandom == 3
                     and f.hasteOffsets == false and f.deathPenalty == "curve" and f.speed == nil
                     and f.pvp.blackSkullDays == 45"#,
            )
            .eval()
            .unwrap();
        assert!(flat);
    }

    #[test]
    fn unknown_keys_and_bad_values_are_reported() {
        assert_eq!(
            problems_of(r#"formulas = { armour = "full" }"#),
            ["formulas.armour is not a known key (did you mean armor?)"]
        );
        assert_eq!(
            problems_of(r#"formulas = { armor = { mode = "ful" } }"#),
            ["formulas.armor.mode = \"ful\" is not one of: randomized, full"]
        );
        assert_eq!(
            problems_of(r"formulas = { magic = { spel = { levelDiv = 5 } } }"),
            ["formulas.magic.spel is not a known key (did you mean spell?)"]
        );
        assert_eq!(
            problems_of(r"formulas = { experience = { stamina = { hour = 42 } } }"),
            ["formulas.experience.stamina.hour is not a known key (did you mean hours?)"]
        );
        assert_eq!(
            problems_of(r#"formulas = { defenseGateMs = "2000", stamina = 42 }"#).len(),
            2
        );
        assert_eq!(
            problems_of(r"formulas = { hasteOffsets = false }"),
            Vec::<String>::new()
        );
    }
}
