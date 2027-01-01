//! `spell_cooldowns.ron`: how long each spell and rune of 10.98 keeps itself and its groups from
//! being cast again. Only the overlay of 10.98 has the file.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde::Deserialize;
use tfs_rust_common::error::{Result, TfsRustError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellCooldown {
    /// The spell's number in the client. 0: it has none, and only the groups wait.
    pub id: u8,
    /// How long the spell itself waits, in milliseconds.
    pub own_ms: u32,
    /// The groups that wait (1 attack, 2 healing, 3 support, 4 special), and how long.
    pub groups: Vec<(u8, u32)>,
}

#[derive(Debug, Clone, Default)]
pub struct SpellCooldowns {
    by_words: HashMap<String, SpellCooldown>,
    by_rune: HashMap<u16, SpellCooldown>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    spells: Vec<Spell>,
    runes: Vec<Rune>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spell {
    id: u8,
    name: String,
    words: Vec<String>,
    cooldown: u32,
    groups: BTreeMap<u8, u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rune {
    id: u8,
    name: String,
    item: u16,
    cooldown: u32,
    groups: BTreeMap<u8, u32>,
}

/// Spell scripts write "ex,evo, vis, hur" for what the player says as "exevo vis hur".
fn key(words: &str) -> String {
    let mut key = words.to_ascii_lowercase();
    key.retain(|c| c != ',' && !c.is_whitespace());
    key
}

impl SpellCooldowns {
    pub fn load(path: &Path) -> Result<Self> {
        let fail = |message: String| TfsRustError::Content {
            file: path.to_string_lossy().into_owned(),
            message,
        };
        let text = std::fs::read_to_string(path).map_err(|e| fail(e.to_string()))?;
        Self::parse(&text).map_err(fail)
    }

    fn parse(text: &str) -> std::result::Result<Self, String> {
        let file: File = ron::from_str(text).map_err(|e| e.to_string())?;
        let cooldown = |name: &str, id, own_ms, groups: BTreeMap<u8, u32>| {
            if groups.keys().any(|g| !(1..=4).contains(g)) {
                return Err(format!("{name}: groups are 1 to 4"));
            }
            Ok(SpellCooldown {
                id,
                own_ms,
                groups: groups.into_iter().collect(),
            })
        };
        let mut all = Self::default();
        for s in file.spells {
            let entry = cooldown(&s.name, s.id, s.cooldown, s.groups)?;
            for words in &s.words {
                if all.by_words.insert(key(words), entry.clone()).is_some() {
                    return Err(format!("\"{words}\" is listed twice"));
                }
            }
        }
        for r in file.runes {
            let entry = cooldown(&r.name, r.id, r.cooldown, r.groups)?;
            if all.by_rune.insert(r.item, entry).is_some() {
                return Err(format!("rune {} is listed twice", r.item));
            }
        }
        Ok(all)
    }

    /// The cooldown of the spell with these words, as the player or the script writes them.
    pub fn of_words(&self, words: &str) -> Option<&SpellCooldown> {
        self.by_words.get(&key(words))
    }

    pub fn of_rune(&self, item: u16) -> Option<&SpellCooldown> {
        self.by_rune.get(&item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list_of_10_98() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/versions/1098/spell_cooldowns.ron");
        let all = SpellCooldowns::load(&path).expect("spell_cooldowns.ron");
        let wave = all.of_words("ex,evo, mort, hur").expect("Energy Wave");
        assert_eq!((wave.id, wave.own_ms), (13, 8000));
        assert_eq!(wave.groups, [(1, 2000)]);
        assert_eq!(all.of_words("exevo vis hur"), Some(wave));
        assert_eq!(all.of_rune(3155).map(|r| r.id), Some(21));
        // Two groups: attack and special.
        let strong = all
            .of_words("exori gran flam")
            .expect("Strong Flame Strike");
        assert_eq!(strong.groups, [(1, 2000), (4, 8000)]);
    }

    #[test]
    fn refuses_a_wrong_list() {
        let spell = |words: &str, group: u8| {
            format!(
                "(id: 1, name: \"A\", words: [\"{words}\"], cooldown: 1, groups: {{{group}: 1}})"
            )
        };
        let file = |spells: &str| format!("(spells: [{spells}], runes: [])");
        assert!(SpellCooldowns::parse(&file(&spell("exura", 2))).is_ok());
        assert!(SpellCooldowns::parse(&file(&spell("exura", 5))).is_err());
        let twice = format!("{}, {}", spell("exura", 2), spell("ex,ura", 2));
        assert!(SpellCooldowns::parse(&file(&twice)).is_err());
    }
}
