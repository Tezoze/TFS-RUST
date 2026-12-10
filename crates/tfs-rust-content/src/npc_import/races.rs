//! `Summon(n)` race numbers → monster names.
//!
//! 772 `.npc` scripts summon by race number: `Summon(74)` runs
//! `CreateMonster(Param, …)` (`crnonpl.cc:1175`, `:3190`), where `Param` indexes
//! `RaceData`. The data pack looks monsters up by name, so the importer reads each
//! `RaceNumber` / `Name` pair from the sibling `mon/*.mon` directory and writes the name.

use std::collections::HashMap;
use std::path::Path;

use crate::npcs::{DialogueAction, PendingNpcDefinition};

use super::error::{ImportError, ImportResult};

/// `RaceNumber` → `Name` from every `*.mon` file in `mon_dir`.
pub fn load_race_names(mon_dir: &Path) -> ImportResult<HashMap<i32, String>> {
    let mut out = HashMap::new();
    let entries =
        std::fs::read_dir(mon_dir).map_err(|e| ImportError::io(mon_dir, e.to_string()))?;
    for entry in entries.filter_map(std::result::Result::ok) {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("mon") {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(|e| ImportError::io(&path, e.to_string()))?;
        let text: String = bytes.iter().map(|&b| b as char).collect();
        if let Some((race, name)) = parse_race_header(&text) {
            out.insert(race, name);
        }
    }
    Ok(out)
}

fn parse_race_header(text: &str) -> Option<(i32, String)> {
    let mut race = None;
    let mut name = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "RaceNumber" => race = value.parse::<i32>().ok(),
            "Name" => name = Some(value.trim_matches('"').to_string()),
            _ => {}
        }
        if race.is_some() && name.is_some() {
            break;
        }
    }
    Some((race?, name?))
}

/// Rewrite numeric `Summon` arguments to the race's name. Unknown numbers are an error,
/// as `CreateMonster` refuses them (`crnonpl.cc:3191-3199`).
pub fn resolve_summon_races(
    defs: &mut [PendingNpcDefinition],
    races: &HashMap<i32, String>,
) -> ImportResult<()> {
    for def in defs {
        let Some(program) = def.dialogue.as_mut() else {
            continue;
        };
        for rule in &mut program.rules {
            for action in &mut rule.actions {
                if let DialogueAction::Summon { monster, .. } = action
                    && let Ok(race) = monster.trim().parse::<i32>()
                {
                    let name = races.get(&race).ok_or_else(|| {
                        ImportError::msg(format!(
                            "{}: Summon({race}) names no race in mon/",
                            def.name
                        ))
                    })?;
                    monster.clone_from(name);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_race_number_and_name() {
        let text = "# MonsterRace File\n\nRaceNumber    = 74\nName          = \"rabbit\"\nArticle = \"a\"\n";
        assert_eq!(parse_race_header(text), Some((74, "rabbit".to_string())));
    }
}
