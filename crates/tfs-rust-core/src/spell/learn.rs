//! SpellNr ↔ display name — `InitSpells` `Spell->Comment` (`magic.cc:4416+`).
//!
//! NPC `TeachSpell` / `SpellKnown` use SpellNr; TFS `player_spells` stores names.
//! Cast gate is `config.lua` `learnSpells`, not per-script `needLearn`.
//!
//! - Pack: `Player::hasLearnedInstantSpell` / `learnInstantSpell`.
//! - Corpus: `TPlayer::SpellKnown` / `LearnSpell` — `crplayer.cc:1130-1150`.

use tfs_rust_content::spells::{InstantSpellDef, SpellRegistry};

/// Corpus `CreateSpell` Comment, sorted by SpellNr.
const SPELL_NR_NAMES: &[(i32, &str)] = &[
    (1, "Light Healing"),
    (2, "Intense Healing"),
    (3, "Ultimate Healing"),
    (4, "Intense Healing Rune"),
    (5, "Ultimate Healing Rune"),
    (6, "Haste"),
    (7, "Light Magic Missile"),
    (8, "Heavy Magic Missile"),
    (9, "Summon Creature"),
    (10, "Light"),
    (11, "Great Light"),
    (12, "Convince Creature"),
    (13, "Energy Wave"),
    (14, "Chameleon"),
    (15, "Fireball"),
    (16, "Great Fireball"),
    (17, "Firebomb"),
    (18, "Explosion"),
    (19, "Fire Wave"),
    (20, "Find Person"),
    (21, "Sudden Death"),
    (22, "Energy Beam"),
    (23, "Great Energy Beam"),
    (24, "Ultimate Explosion"),
    (25, "Fire Field"),
    (26, "Poison Field"),
    (27, "Energy Field"),
    (28, "Fire Wall"),
    (29, "Antidote"),
    (30, "Destroy Field"),
    (31, "Antidote Rune"),
    (32, "Poison Wall"),
    (33, "Energy Wall"),
    (34, "Get Item"),
    (35, "Get Item"),
    (37, "Move"),
    (38, "Creature Illusion"),
    (39, "Strong Haste"),
    (40, "Get Experience"),
    (41, "Change Data"),
    (42, "Food"),
    (44, "Magic Shield"),
    (45, "Invisible"),
    (46, "Get Skill Experience"),
    (47, "Teleport to Friend"),
    (48, "Poisoned Arrow"),
    (49, "Explosive Arrow"),
    (50, "Soulfire"),
    (51, "Conjure Arrow"),
    (52, "Retrieve Friend"),
    (53, "Summon Wild Creature"),
    (54, "Paralyze"),
    (55, "Energybomb"),
    (56, "Poison Storm"),
    (57, "Banish Account"),
    (58, "Get Position"),
    (60, "Temple Teleport"),
    (61, "Delete Account"),
    (62, "Set Namerule"),
    (63, "Create Gold"),
    (64, "Change Profession or Sex"),
    (65, "Entry in Criminal Record"),
    (66, "Namelock"),
    (67, "Kick Player"),
    (68, "Delete Character"),
    (69, "Banish IP Address"),
    (70, "Banish Character"),
    (71, "Invite Guests"),
    (72, "Invite Subowners"),
    (73, "Kick Guest"),
    (74, "Edit Door"),
    (75, "Ultimate Light"),
    (76, "Magic Rope"),
    (77, "Envenom"),
    (78, "Desintegrate"),
    (79, "Conjure Bolt"),
    (80, "Berserk"),
    (81, "Levitate"),
    (82, "Mass Healing"),
    (83, "Animate Dead"),
    (84, "Heal Friend"),
    (85, "Undead Legion"),
    (86, "Magic Wall"),
    (87, "Force Strike"),
    (88, "Energy Strike"),
    (89, "Flame Strike"),
    (90, "Cancel Invisibility"),
    (91, "Poisonbomb"),
    (92, "Enchant Staff"),
    (93, "Challenge"),
    (94, "Wild Growth"),
    (95, "Power Bolt"),
    (96, "Get Quest Value"),
    (97, "Set Quest Value"),
    (98, "Desintegrate Spell"),
    (99, "Levitate Gamemaster"),
    (100, "Clear Quest Values"),
    (101, "Kill All Creatures"),
    (102, "Start Monsterraid"),
];

/// Pack `spell:name()` when it differs from `InitSpells` Comment.
const SPELL_NAME_ALIASES: &[(&str, &str)] = &[
    ("Invisible", "Invisibility"),
    ("Power Bolt", "Conjure Power Bolt"),
];

pub fn spell_name_for_nr(nr: i32) -> Option<&'static str> {
    SPELL_NR_NAMES
        .binary_search_by_key(&nr, |p| p.0)
        .ok()
        .map(|i| SPELL_NR_NAMES[i].1)
}

fn names_equiv(a: &str, b: &str) -> bool {
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    SPELL_NAME_ALIASES.iter().any(|(corpus, pack)| {
        (corpus.eq_ignore_ascii_case(a) && pack.eq_ignore_ascii_case(b))
            || (pack.eq_ignore_ascii_case(a) && corpus.eq_ignore_ascii_case(b))
    })
}

/// From here on count the spells that have no number of their own.
const FIRST_UNNUMBERED: i32 = 100_000;

/// The spells of later versions that have a number neither in their file nor in the 7.72 list,
/// in the order of their names.
fn unnumbered(registry: &SpellRegistry) -> Vec<&InstantSpellDef> {
    let spells = registry.instant_by_name.values();
    let mut spells: Vec<_> = spells.filter(|s| spell_nr(s).is_none()).collect();
    spells.sort_by(|a, b| a.name.cmp(&b.name));
    spells
}

/// The number of the spell called `name` (`TeachSpell(String)`). A spell without a number gets
/// one that only holds for this talk: players keep the names of their spells.
pub fn spell_nr_for_name(registry: &SpellRegistry, name: &str) -> Option<i32> {
    let Some(spell) = instant_named(registry, name) else {
        return listed_nr(name);
    };
    spell_nr(spell).or_else(|| {
        let spells = unnumbered(registry);
        let at = spells.iter().position(|s| s.name == spell.name)?;
        Some(FIRST_UNNUMBERED + i32::try_from(at).ok()?)
    })
}

pub(crate) fn instant_named<'a>(
    registry: &'a SpellRegistry,
    name: &str,
) -> Option<&'a InstantSpellDef> {
    let by_name = &registry.instant_by_name;
    by_name
        .get(name)
        .or_else(|| by_name.values().find(|s| s.name.eq_ignore_ascii_case(name)))
}

fn listed_nr(name: &str) -> Option<i32> {
    SPELL_NR_NAMES
        .iter()
        .find(|(_, n)| names_equiv(n, name))
        .map(|(nr, _)| *nr)
}

fn pack_alias_for_corpus(corpus: &str) -> Option<&'static str> {
    SPELL_NAME_ALIASES
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(corpus))
        .map(|(_, pack)| *pack)
}

/// The spell NPCs teach as `nr`: the one whose file says `spell:id(nr)`, else the one with the
/// 7.72 name of that number, else one from [`spell_nr_for_name`].
pub fn spell_for_nr(registry: &SpellRegistry, nr: i32) -> Option<&InstantSpellDef> {
    if let Some(spell) = registry.instant_by_id(nr) {
        return Some(spell);
    }
    if let Ok(at) = usize::try_from(nr.saturating_sub(FIRST_UNNUMBERED)) {
        return unnumbered(registry).get(at).copied();
    }
    let corpus = spell_name_for_nr(nr)?;
    let by_name = &registry.instant_by_name;
    by_name
        .get(corpus)
        .or_else(|| by_name.get(pack_alias_for_corpus(corpus)?))
}

/// The number of a spell: from its file, else from the 7.72 list.
fn spell_nr(spell: &InstantSpellDef) -> Option<i32> {
    if spell.id != 0 {
        return Some(i32::from(spell.id));
    }
    listed_nr(&spell.name)
}

/// Display / persist name: pack `spell:name()` when registered, else Comment.
pub fn teach_spell_persist_key_for_registry(nr: i32, registry: &SpellRegistry) -> String {
    spell_for_nr(registry, nr)
        .map(|spell| spell.name.as_str())
        .or_else(|| spell_name_for_nr(nr))
        .map_or_else(|| nr.to_string(), str::to_string)
}

#[cfg(test)]
pub fn teach_spell_persist_key(nr: i32) -> String {
    spell_name_for_nr(nr).map_or_else(|| nr.to_string(), str::to_string)
}

/// `CheckSpellbook` only wraps `CastSpell`/`RuneSpell` (ex/ut/ad).
/// House `al*` / GM `om*` and instants without a level skip SpellKnown. 7.4 spells ask for a
/// magic level instead, and the ones at magic level 0 set `needLearn`.
pub fn spoken_spell_requires_learn(spell: &InstantSpellDef) -> bool {
    if spell.level == 0 && spell.magic_level == 0 && !spell.need_learn {
        return false;
    }
    let glued: String = spell
        .words
        .chars()
        .filter(|c| *c != ',' && !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    !(glued.starts_with("al") || glued.starts_with("om"))
}

/// Did the character learn the spell called `name`?
pub fn persist_knows_spell_name(registry: &SpellRegistry, spells: &[String], name: &str) -> bool {
    match instant_named(registry, name) {
        Some(spell) => persist_knows_spell(spells, spell),
        None => knows(spells, name, listed_nr(name)),
    }
}

/// Characters keep the name they learned a spell by. A spell that got another name since then,
/// such as Antidote (now Cure Poison), is found by its number.
pub fn persist_knows_spell(spells: &[String], spell: &InstantSpellDef) -> bool {
    knows(spells, &spell.name, spell_nr(spell))
}

pub fn persist_knows_spell_nr(registry: &SpellRegistry, spells: &[String], nr: i32) -> bool {
    match spell_for_nr(registry, nr) {
        Some(spell) => persist_knows_spell(spells, spell),
        None => knows(spells, spell_name_for_nr(nr).unwrap_or_default(), Some(nr)),
    }
}

fn knows(spells: &[String], name: &str, nr: Option<i32>) -> bool {
    let key = nr.map(|n| n.to_string());
    let listed = nr.and_then(spell_name_for_nr);
    spells.iter().any(|learned| {
        names_equiv(learned, name)
            || key.as_ref().is_some_and(|k| learned == k)
            || listed.is_some_and(|n| names_equiv(learned, n))
    })
}

/// Learn the spell called `name`. `false` when the server has no spell file with that name.
pub fn learn_spell_by_name(registry: &SpellRegistry, spells: &mut Vec<String>, name: &str) -> bool {
    let Some(spell) = instant_named(registry, name) else {
        return false;
    };
    if !persist_knows_spell(spells, spell) {
        spells.push(spell.name.clone());
    }
    true
}

/// Forget the spell called `name`, by whatever name or number it was learned. `false` when it
/// was not known.
pub fn forget_spell_by_name(
    registry: &SpellRegistry,
    spells: &mut Vec<String>,
    name: &str,
) -> bool {
    let before = spells.len();
    spells
        .retain(|learned| !persist_knows_spell_name(registry, std::slice::from_ref(learned), name));
    spells.len() != before
}

fn required_level(spell: &InstantSpellDef) -> i32 {
    let level = if spell.level > 0 {
        spell.level
    } else {
        spell.magic_level
    };
    level as i32
}

/// The level a teacher asks for: the spell's level, or its magic level when it has none (7.4).
pub fn spell_level_for_nr(registry: &SpellRegistry, nr: i32) -> i32 {
    spell_for_nr(registry, nr).map_or(0, required_level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duria_types_map_to_comments() {
        assert_eq!(spell_name_for_nr(20), Some("Find Person"));
        assert_eq!(spell_name_for_nr(10), Some("Light"));
        assert_eq!(spell_name_for_nr(1), Some("Light Healing"));
        assert_eq!(spell_name_for_nr(29), Some("Antidote"));
        assert_eq!(spell_name_for_nr(11), Some("Great Light"));
        assert_eq!(spell_name_for_nr(80), Some("Berserk"));
    }

    #[test]
    fn house_words_skip_learn() {
        let house = InstantSpellDef {
            words: "aleta sio".into(),
            level: 0,
            ..Default::default()
        };
        assert!(!spoken_spell_requires_learn(&house));
        let haste = InstantSpellDef {
            words: "ut,ani, hur".into(),
            level: 14,
            name: "Haste".into(),
            ..Default::default()
        };
        assert!(spoken_spell_requires_learn(&haste));
    }

    /// 7.4 spells have a magic level instead of a level, down to magic level 0.
    #[test]
    fn magic_level_spells_are_learned() {
        let haste = InstantSpellDef {
            words: "ut,ani, hur".into(),
            magic_level: 4,
            name: "Haste".into(),
            ..Default::default()
        };
        assert!(spoken_spell_requires_learn(&haste));
        let mut light = InstantSpellDef {
            words: "ut,evo, lux".into(),
            name: "Light".into(),
            ..Default::default()
        };
        assert!(!spoken_spell_requires_learn(&light));
        light.need_learn = true;
        assert!(spoken_spell_requires_learn(&light));

        let mut registry = SpellRegistry::default();
        registry.instant_by_name.insert("Haste".into(), haste);
        assert_eq!(spell_level_for_nr(&registry, 6), 4);
    }

    #[test]
    fn persist_matches_name_or_nr() {
        let spell = InstantSpellDef {
            name: "Find Person".into(),
            ..Default::default()
        };
        assert!(persist_knows_spell(&["20".into()], &spell));
        assert!(persist_knows_spell(&["find person".into()], &spell));
        assert!(!persist_knows_spell(&["Light".into()], &spell));
        assert!(persist_knows_spell_nr(
            &SpellRegistry::default(),
            &["Find Person".into()],
            20
        ));
        assert_eq!(teach_spell_persist_key(20), "Find Person");
    }

    #[test]
    fn pack_aliases_match_corpus_comments() {
        let invis = InstantSpellDef {
            name: "Invisibility".into(),
            ..Default::default()
        };
        assert!(persist_knows_spell(&["Invisible".into()], &invis));
        assert!(persist_knows_spell(&["45".into()], &invis));
        assert!(persist_knows_spell_nr(
            &SpellRegistry::default(),
            &["Invisibility".into()],
            45
        ));
        assert!(persist_knows_spell_name(
            &SpellRegistry::default(),
            &["Invisible".into()],
            "Invisibility"
        ));

        let bolt = InstantSpellDef {
            name: "Conjure Power Bolt".into(),
            ..Default::default()
        };
        assert!(persist_knows_spell(&["Power Bolt".into()], &bolt));
        assert!(persist_knows_spell(&["95".into()], &bolt));

        let mut registry = SpellRegistry::default();
        registry.instant_by_name.insert(
            "Invisibility".into(),
            InstantSpellDef {
                name: "Invisibility".into(),
                level: 35,
                ..Default::default()
            },
        );
        assert_eq!(spell_level_for_nr(&registry, 45), 35);
        assert_eq!(
            teach_spell_persist_key_for_registry(45, &registry),
            "Invisibility"
        );
    }

    fn shipped_spells(version: tfs_rust_common::ProtocolVersion) -> SpellRegistry {
        let data = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let mut lua = tfs_rust_lua::LuaRuntime::new().expect("runtime");
        lua.set_data_paths(tfs_rust_common::DataPaths::for_version(&data, version))
            .expect("data paths");
        lua.load_spell_scripts(&data).expect("spells")
    }

    /// NPCs teach by the 7.72 number, also the spells 8.x renamed. Without this a player paid
    /// for "Antidote" on 8.60 and could not cast "Cure Poison".
    #[test]
    fn numbers_reach_the_spells_that_8x_renamed() {
        use tfs_rust_common::ProtocolVersion;
        let old = shipped_spells(ProtocolVersion::V772);
        for version in [ProtocolVersion::V800, ProtocolVersion::V860] {
            let registry = shipped_spells(version);
            for &(nr, name) in SPELL_NR_NAMES {
                // The game master spells are not in the pack, and 8.1 took three spells out.
                let gone = version == ProtocolVersion::V860
                    && ["Ultimate Explosion", "Poison Storm", "Envenom"].contains(&name);
                if spell_for_nr(&old, nr).is_none() || gone {
                    continue;
                }
                let spell = spell_for_nr(&registry, nr)
                    .unwrap_or_else(|| panic!("{version:?}: number {nr} ({name}) has no spell"));
                let key = teach_spell_persist_key_for_registry(nr, &registry);
                assert!(persist_knows_spell(&[key], spell), "{version:?}: {name}");
            }
        }
    }

    /// Without this an NPC took 4000 gold for "Heal Party" and taught spell 0.
    #[test]
    fn every_spell_can_be_taught_by_its_name() {
        use tfs_rust_common::ProtocolVersion;
        for version in [
            ProtocolVersion::V772,
            ProtocolVersion::V800,
            ProtocolVersion::V860,
        ] {
            let registry = shipped_spells(version);
            for spell in registry.instant_by_name.values() {
                let nr = spell_nr_for_name(&registry, &spell.name).expect("a number");
                let found = spell_for_nr(&registry, nr).expect("a spell");
                assert_eq!(found.name, spell.name, "{version:?}: {nr}");
                let key = teach_spell_persist_key_for_registry(nr, &registry);
                assert_eq!(key, spell.name);
                assert!(persist_knows_spell_nr(&registry, &[key], nr));
                assert!(!persist_knows_spell_nr(&registry, &[], nr));
            }
        }
    }

    #[test]
    fn a_renamed_spell_stays_learned() {
        let registry = shipped_spells(tfs_rust_common::ProtocolVersion::V860);
        let cure = &registry.instant_by_name["Cure Poison"];
        for learned in ["Antidote", "antidote", "29", "Cure Poison"] {
            let learned = [learned.to_string()];
            assert!(persist_knows_spell(&learned, cure), "{learned:?}");
            assert!(persist_knows_spell_nr(&registry, &learned, 29));
            assert!(persist_knows_spell_name(&registry, &learned, "Cure Poison"));
        }
        assert!(!persist_knows_spell(&["Light".into()], cure));
        assert_eq!(spell_level_for_nr(&registry, 29), 10);
        assert_eq!(spell_nr_for_name(&registry, "cure poison"), Some(29));
    }

    /// A spell of the server owner's: any free number in its file makes it teachable.
    #[test]
    fn a_new_spell_is_taught_by_the_number_in_its_file() {
        let mut registry = SpellRegistry::default();
        registry.instant_by_name.insert(
            "Ice Rain".into(),
            InstantSpellDef {
                id: 200,
                name: "Ice Rain".into(),
                level: 40,
                ..Default::default()
            },
        );
        let spell = &registry.instant_by_name["Ice Rain"];
        assert_eq!(
            teach_spell_persist_key_for_registry(200, &registry),
            "Ice Rain"
        );
        assert!(persist_knows_spell(&["Ice Rain".into()], spell));
        assert!(persist_knows_spell_nr(&registry, &["Ice Rain".into()], 200));
        assert!(!persist_knows_spell_nr(&registry, &["Light".into()], 200));
        assert_eq!(spell_level_for_nr(&registry, 200), 40);
        assert_eq!(spell_nr_for_name(&registry, "ice rain"), Some(200));
    }
}
