//! Data-pack monsters (`data/monster/*.lua`) against the 7.72 race files (`runtime/mon/*.mon`,
//! `crmain.cc` `LoadRace`).
//!
//! Every field the server reads is put back into its `.mon` form, the way the runtime
//! uses it (`combat_from_monster_type`, `loot_772`, `MonsterAiConfig`), and compared with
//! the race file. Spells are compared as whole `Shape (…) -> Impact (…) : Delay` rows in the
//! CASTING order (`crnonpl.cc` `TMonster::IdleStimulus`).
//!
//! The race files are not in the repository. The test reads `TFS_MON_DIR`, else
//! `reference/cipsoft-772/runtime/mon` (or `reference/classic-772/…`), and passes without
//! checking anything when neither exists.

use std::collections::HashMap;
use std::path::PathBuf;

use tfs_rust_common::enums::{CombatType, ConditionType};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::monster_lua::load_monster_dir;
use tfs_rust_content::monsters::{MonsterDatabase, MonsterType};
use tfs_rust_content::race_mon::{RaceMon, RaceSpell, load_race_dir};

use crate::creature::{
    MonsterFieldType, MonsterSpell, SpellImpact, SpellShape, combat_from_monster_type,
    drunk_power_from_xml, duration_ms_to_rounds,
};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn mon_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("TFS_MON_DIR") {
        let dir = PathBuf::from(dir);
        return dir.is_dir().then_some(dir);
    }
    ["cipsoft-772", "classic-772"]
        .iter()
        .map(|tree| repo_root().join("reference").join(tree).join("runtime/mon"))
        .find(|dir| dir.is_dir())
}

/// Data-pack file stem → race file stem, where dropping `_` is not enough.
fn race_stem(lua_stem: &str) -> String {
    match lua_stem {
        // `butterfly` is the yellow butterfly race under its plain name.
        "butterfly" | "yellow_butterfly" => "butterflyyellow".into(),
        "blue_butterfly" => "butterflyblue".into(),
        "purple_butterfly" => "butterflypurple".into(),
        "red_butterfly" => "butterflyred".into(),
        "ashmunrah" | "dipthrah" | "mahrdis" | "morguthis" | "omruc" | "rahemos" | "thalas"
        | "vashresamun" => format!("pharaoh{lua_stem}"),
        "general_murius" => "murius".into(),
        other => other.trim_start_matches("the_").replace('_', ""),
    }
}

fn file_stem(path: &str) -> String {
    std::path::Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

struct Races {
    by_stem: HashMap<String, RaceMon>,
}

fn load_races(dir: &std::path::Path) -> Races {
    let mut by_stem = HashMap::new();
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .expect("read mon dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("mon"))
        .collect();
    paths.sort();
    let races = load_race_dir(dir).expect("parse race files");
    for (path, race) in paths.iter().zip(races) {
        by_stem.insert(file_stem(&path.display().to_string()), race);
    }
    Races { by_stem }
}

fn blood_name(blood: &str) -> &'static str {
    match blood {
        "blood" => "blood",
        "slime" => "venom",
        "bones" => "undead",
        "fire" => "fire",
        "energy" => "energy",
        _ => "?",
    }
}

fn damage_code(element: CombatType) -> i32 {
    match element {
        CombatType::Physical => 0x001,
        CombatType::Earth => 0x002,
        CombatType::Fire => 0x004,
        CombatType::Energy => 0x008,
        CombatType::LifeDrain => 0x100,
        CombatType::ManaDrain => 0x200,
        _ => -1,
    }
}

fn join(params: &[i32]) -> String {
    params
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn rounds(ms: i32) -> i32 {
    duration_ms_to_rounds(ms).unwrap_or(0)
}

/// A race file spell as the runtime would see it.
fn race_spell_row(spell: &RaceSpell) -> String {
    let mut impact = spell.impact_params.clone();
    // `TDrunkenImpact` caps Power at 6 (`magic.cc`).
    if spell.impact == "drunken" {
        impact[0] = impact[0].min(6);
    }
    format!(
        "{} ({}) -> {} ({}) : {}",
        spell.shape,
        join(&spell.shape_params),
        spell.impact,
        join(&impact),
        spell.delay
    )
}

/// A runtime spell written back as a race file row.
fn runtime_spell_row(
    spell: &MonsterSpell,
    db: &MonsterDatabase,
    race_number: &dyn Fn(&str) -> i32,
    notes: &mut Vec<String>,
) -> String {
    let effect = i32::from(spell.area_effect.unwrap_or(0));
    let shoot = i32::from(spell.shoot_effect.unwrap_or(0));
    let shape = match spell.shape {
        SpellShape::Actor => format!("actor ({effect})"),
        SpellShape::Victim => format!("victim ({}, {shoot}, {effect})", spell.range),
        SpellShape::Origin => format!("origin ({}, {effect})", spell.radius),
        SpellShape::Destination => format!(
            "destination ({}, {shoot}, {}, {effect})",
            spell.range, spell.radius
        ),
        SpellShape::Angle => format!("angle ({}, {}, {effect})", spell.spread * 10, spell.length),
    };
    let impact = match &spell.impact {
        SpellImpact::Damage {
            element,
            base,
            variation,
        } => format!("damage ({}, {base}, {variation})", damage_code(*element)),
        SpellImpact::Condition {
            condition,
            cycle,
            min_cycle,
        } => {
            let code = match condition {
                ConditionType::Poison => 0x20,
                ConditionType::Fire => 0x40,
                ConditionType::Energy => 0x80,
                _ => -1,
            };
            format!("damage ({code}, {cycle}, {min_cycle})")
        }
        SpellImpact::Field { field_type } => {
            let code = match field_type {
                MonsterFieldType::Fire => 1,
                MonsterFieldType::Poison => 2,
                MonsterFieldType::Energy => 3,
            };
            format!("field ({code})")
        }
        SpellImpact::Healing { base, variation } => format!("healing ({base}, {variation})"),
        SpellImpact::Speed {
            percent,
            variation,
            duration,
        } => format!("speed ({percent}, {variation}, {})", rounds(*duration)),
        SpellImpact::Drunk {
            drunkness,
            duration,
        } => format!(
            "drunken ({}, 0, {})",
            drunk_power_from_xml(*drunkness),
            rounds(*duration)
        ),
        SpellImpact::Strength {
            skills,
            percent,
            variation,
            duration,
        } => format!(
            "strength ({skills}, {percent}, {variation}, {})",
            rounds(*duration)
        ),
        SpellImpact::Outfit {
            monster,
            item,
            duration,
        } => {
            let look = monster
                .as_deref()
                .and_then(|name| db.get_by_name(name))
                .map(|t| &t.outfit);
            if let Some(o) = look
                && (o.look_head, o.look_body, o.look_legs, o.look_feet) != (0, 0, 0, 0)
            {
                notes.push(format!(
                    "outfit spell copies colors of {:?}; 7.72 keeps only the look type",
                    monster
                ));
            }
            let id = look.map_or(0, |o| o.look_type);
            let object = if id == 0 {
                i32::from(item.unwrap_or(0))
            } else {
                0
            };
            format!("outfit ({id}, {object}, {})", duration / 1000)
        }
        SpellImpact::Invisible { duration } => format!("outfit (0, 0, {})", duration / 1000),
        SpellImpact::Summon { race, max, force } => {
            if *force {
                notes.push(format!("summon {race} has force"));
            }
            format!("summon ({}, {max})", race_number(race))
        }
    };
    format!("{shape} -> {impact} : {}", spell.delay)
}

fn check_fields(
    mtype: &MonsterType,
    race: &RaceMon,
    db: &MonsterDatabase,
    race_number: &dyn Fn(&str) -> i32,
    out: &mut Vec<String>,
) {
    fn diff(out: &mut Vec<String>, field: &str, lua: String, mon: String) {
        if lua != mon {
            out.push(format!("{field}: lua {lua} / mon {mon}"));
        }
    }
    let article_name = if race.article.is_empty() {
        race.name.clone()
    } else {
        format!("{} {}", race.article, race.name)
    };
    diff(
        out,
        "description",
        mtype.name_description.clone(),
        article_name,
    );
    diff(
        out,
        "name",
        mtype.name.to_lowercase(),
        race.name.to_lowercase(),
    );
    diff(
        out,
        "race",
        mtype.race.clone(),
        blood_name(&race.blood).into(),
    );
    diff(
        out,
        "experience",
        mtype.experience.to_string(),
        race.experience.to_string(),
    );
    diff(
        out,
        "mana_cost",
        mtype.mana_cost.to_string(),
        race.summon_cost.to_string(),
    );
    let skill = |name: &str| {
        race.skill(name)
            .cloned()
            .unwrap_or_else(|| tfs_rust_content::race_mon::RaceSkill {
                name: name.into(),
                actual: 0,
                minimum: 0,
                maximum: 0,
                next_level: 0,
                factor_percent: 0,
                add_level: 0,
            })
    };
    let hp = skill("hitpoints");
    diff(
        out,
        "health",
        mtype.health_now.to_string(),
        hp.actual.to_string(),
    );
    diff(
        out,
        "max_health",
        mtype.health_max.to_string(),
        hp.maximum.to_string(),
    );
    diff(
        out,
        "speed",
        mtype.speed.to_string(),
        skill("gostrength").actual.to_string(),
    );
    diff(
        out,
        "carry_strength",
        format!("{:?}", mtype.carry_strength),
        format!("{:?}", race.skill("carrystrength").map(|s| s.actual as u32)),
    );
    // `human` is the player race: its other skills (level, magic level, weapons, soul points)
    // are the player defaults (`crplayer.cc`), not monster stats.
    for s in race.skills.iter().filter(|_| race.name != "human") {
        if !matches!(
            s.name.as_str(),
            "hitpoints" | "gostrength" | "carrystrength" | "fistfighting"
        ) {
            out.push(format!("skill {} not carried by the data pack", s.name));
        }
    }

    // Outfit and corpse.
    let o = &mtype.outfit;
    diff(
        out,
        "outfit",
        format!(
            "({}, {}-{}-{}-{}, ex {})",
            o.look_type, o.look_head, o.look_body, o.look_legs, o.look_feet, o.look_type_ex
        ),
        format!(
            "({}, {}-{}-{}-{}, ex {})",
            race.outfit.id,
            race.outfit.colors[0],
            race.outfit.colors[1],
            race.outfit.colors[2],
            race.outfit.colors[3],
            race.outfit.object_type
        ),
    );
    diff(
        out,
        "corpse",
        o.corpse_id.to_string(),
        race.male_corpse.to_string(),
    );
    // Monsters are always male (`TCreature` ctor sets `Sex = 1`, crmain.cc), so only the male
    // corpse matters (`~TCreature`); the female one is for players of the `human` race.

    // AI.
    let f = &mtype.flags;
    diff(
        out,
        "run_health",
        f.run_away_health.to_string(),
        race.flee_threshold.to_string(),
    );
    diff(
        out,
        "lose_target",
        f.lose_target_percent.to_string(),
        race.lose_target.to_string(),
    );
    diff(
        out,
        "strategy",
        format!(
            "{:?}",
            [
                f.strategy_nearest,
                f.strategy_health,
                f.strategy_damage,
                f.strategy_random
            ]
        ),
        format!("{:?}", race.strategy.map(|v| v as u8)),
    );
    let flag = |b: bool| b.to_string();
    diff(
        out,
        "can_push_items",
        flag(f.can_push_items),
        flag(race.has_flag("kickboxes")),
    );
    diff(
        out,
        "can_push_creatures",
        flag(f.can_push_creatures),
        flag(race.has_flag("kickcreatures")),
    );
    diff(
        out,
        "pushable",
        flag(f.pushable),
        flag(!race.has_flag("unpushable")),
    );
    diff(
        out,
        "target_distance",
        f.target_distance.to_string(),
        if race.has_flag("distancefighting") {
            "4"
        } else {
            "1"
        }
        .into(),
    );
    diff(
        out,
        "summonable",
        flag(f.summonable),
        flag(!race.has_flag("nosummon")),
    );
    diff(
        out,
        "convinceable",
        flag(f.convinceable),
        flag(!race.has_flag("noconvince")),
    );
    diff(
        out,
        "illusionable",
        flag(f.illusionable),
        flag(!race.has_flag("noillusion")),
    );

    // Combat values.
    let combat = combat_from_monster_type(mtype);
    let fist = skill("fistfighting");
    diff(
        out,
        "melee skill",
        combat.melee_skill.to_string(),
        fist.actual.to_string(),
    );
    diff(
        out,
        "melee attack",
        combat.melee_attack.to_string(),
        race.attack.to_string(),
    );
    diff(
        out,
        "skill_next_level",
        combat.melee_next_level.to_string(),
        fist.next_level.to_string(),
    );
    diff(
        out,
        "skill_factor",
        combat.melee_factor_percent.to_string(),
        fist.factor_percent.to_string(),
    );
    diff(
        out,
        "poison",
        combat.poison_cycles.to_string(),
        race.poison.to_string(),
    );
    diff(
        out,
        "defense",
        combat.defense.to_string(),
        race.defend.to_string(),
    );
    diff(
        out,
        "armor",
        combat.armor.to_string(),
        race.armor.to_string(),
    );
    let imm = [
        ("fire", combat.immunity_fire, "noburning"),
        ("poison", combat.immunity_poison, "nopoison"),
        ("energy", combat.immunity_energy, "noenergy"),
        ("physical", combat.immunity_physical, "nohit"),
        ("life_drain", combat.immunity_life_drain, "nolifedrain"),
        ("paralyze", combat.immunity_paralyze, "noparalyze"),
        ("invisible", combat.see_invisible, "seeinvisible"),
    ];
    for (name, lua, mon_flag) in imm {
        diff(
            out,
            &format!("immunity {name}"),
            flag(lua),
            flag(race.has_flag(mon_flag)),
        );
    }

    // Spawn inventory: the data pack lists it last-first (`loot_772`).
    let lua_loot: Vec<String> = mtype
        .loot
        .iter()
        .rev()
        .map(|b| {
            let mut s = format!("({}, {}, {})", b.id, b.countmax.max(1), b.chance);
            if b.sub_type != 0 || b.action_id != 0 || !b.text.is_empty() || !b.child_loot.is_empty()
            {
                s.push_str(" +attrs");
            }
            s
        })
        .collect();
    let mon_loot: Vec<String> = race
        .inventory
        .iter()
        .map(|i| format!("({}, {}, {})", i.type_id, i.maximum, i.probability * 100))
        .collect();
    if lua_loot != mon_loot {
        out.push(format!(
            "inventory:\n      lua {}\n      mon {}",
            lua_loot.join(" "),
            mon_loot.join(" ")
        ));
    }

    // Talk.
    let lua_talk: Vec<String> = mtype.talk_texts.iter().map(|t| norm_talk(t)).collect();
    let mon_talk: Vec<String> = race.talk.iter().map(|t| norm_talk(t)).collect();
    if lua_talk != mon_talk {
        out.push(format!(
            "talk:\n      lua {lua_talk:?}\n      mon {mon_talk:?}"
        ));
    }

    // Spells, in CASTING order.
    let mut notes = Vec::new();
    let lua_spells: Vec<String> = combat
        .spells
        .iter()
        .map(|s| runtime_spell_row(s, db, race_number, &mut notes))
        .collect();
    let mon_spells: Vec<String> = race.spells.iter().map(race_spell_row).collect();
    let non_melee = mtype
        .attack_spells
        .iter()
        .filter(|n| {
            !n.attributes
                .get("name")
                .is_some_and(|v| v.eq_ignore_ascii_case("melee"))
        })
        .count()
        + mtype.defenses.spells.len()
        + mtype.summons.len();
    if non_melee != combat.spells.len() {
        out.push(format!(
            "{} data-pack spells, {} understood by the runtime",
            non_melee,
            combat.spells.len()
        ));
    }
    if lua_spells != mon_spells {
        out.push(format!(
            "spells:\n      lua {}\n      mon {}",
            lua_spells.join("\n          "),
            mon_spells.join("\n          ")
        ));
    }
    out.extend(notes);
}

/// The original binary yells any line that starts with `#` and drops its first three
/// characters (`TMonster::IdleStimulus`; minotaur mage's `#W` line is yelled too). The data
/// pack writes `#y `.
fn norm_talk(t: &str) -> String {
    match t.strip_prefix('#') {
        Some(_) => format!("#Y {}", t.get(3..).unwrap_or("")),
        None => t.to_string(),
    }
}

#[test]
fn data_pack_monsters_match_772_race_files() {
    let Some(dir) = mon_dir() else {
        eprintln!("no 7.72 race files (set TFS_MON_DIR); skipping");
        return;
    };
    let races = load_races(&dir);
    let items = ItemDatabase::load_ron(&repo_root().join("data/items/772/items.ron"))
        .expect("load items.ron");
    let db = load_monster_dir(&repo_root().join("data/monster"), &items).expect("load monsters");

    // Spawn name → race number, for summons.
    let mut race_of_name: HashMap<String, i32> = HashMap::new();
    for (key, mtype) in &db.monsters {
        if let Some(r) = races.by_stem.get(&race_stem(&file_stem(&mtype.filename))) {
            race_of_name.insert(key.clone(), r.race_number);
        }
    }
    let race_number = |name: &str| {
        race_of_name
            .get(&name.to_lowercase())
            .copied()
            .unwrap_or(-1)
    };

    let mut report = Vec::new();
    let mut keys: Vec<_> = db.monsters.keys().collect();
    keys.sort();
    let mut seen = std::collections::HashSet::new();
    for key in keys {
        let mtype = &db.monsters[key];
        let stem = race_stem(&file_stem(&mtype.filename));
        let Some(race) = races.by_stem.get(&stem) else {
            report.push(format!("{key}: no race file {stem}.mon"));
            continue;
        };
        seen.insert(stem);
        let mut out = Vec::new();
        check_fields(mtype, race, &db, &race_number, &mut out);
        for line in out {
            report.push(format!("{key}: {line}"));
        }
    }
    let mut missing: Vec<_> = races
        .by_stem
        .keys()
        .filter(|s| !seen.contains(*s))
        .collect();
    missing.sort();
    for stem in missing {
        report.push(format!("{stem}.mon: no data-pack monster"));
    }
    assert!(
        report.is_empty(),
        "{} differences:\n{}",
        report.len(),
        report.join("\n")
    );
}
