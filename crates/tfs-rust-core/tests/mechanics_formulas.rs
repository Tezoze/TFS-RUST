//! B5 — validate the shipped `data/formulas/{772,800,1098}.lua` load into the expected era profiles.
//!
//! These exercise the real files a server deploys (not synthetic Lua), confirming the Tier-1 loader
//! overlay matches the built-in `MechanicsProfile::for_version` defaults end-to-end. If someone edits
//! a formulas file in a way that drifts from the era's 772 / TFS constants, this fails loudly.

use std::path::PathBuf;

use tfs_rust_common::ProtocolVersion;
use tfs_rust_core::formulas::{
    ArmorReduction, BerserkModel, BerserkTuning, DistanceKeep, MechanicsProfile, PathCostModel,
    PathSearchModel, PlayerSpeedModel, SpawnNearPlayer, SpellFormulaMode, StepSpeedModel,
    WeakestTargetMetric, load_mechanics,
};

/// Workspace `data/` dir (two levels up from this crate's manifest).
fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("data")
}

#[test]
fn shipped_1098_formulas_match_era_defaults() {
    let dir = data_dir();
    if !dir.join("formulas").join("1098.lua").is_file() {
        eprintln!("skipping: data/formulas/1098.lua not present");
        return;
    }
    let m = load_mechanics(&dir, ProtocolVersion::V1098);
    let p = &m.profile;
    let defaults = MechanicsProfile::for_version(ProtocolVersion::V1098);
    // Shipped 1098.lua gates later-era extras; path/spawn/target stay the 772 corpus.
    assert_eq!(p.beat_ms, 50);
    assert_eq!(p.armor, ArmorReduction::Randomized);
    assert_eq!(p.fight_modes, defaults.fight_modes);
    assert!(p.underground_sees_surface);
    assert_eq!(p.path_cost, PathCostModel::TerrainWeighted);
    assert_eq!(p.path_search, PathSearchModel::Reverse);
    assert_eq!(p.weakest_target_metric, WeakestTargetMetric::CurrentHp);
    assert_eq!(p.distance_keep, DistanceKeep::PerType);
    assert_eq!(p.attack_speed_ms, 0);
    assert_eq!(p.step_speed, StepSpeedModel::TfsLog);
    assert_eq!(p.step_beat_ms, 50);
}

#[test]
fn shipped_772_formulas_match_profile_defaults() {
    let dir = data_dir();
    if !dir.join("formulas").join("772.lua").is_file() {
        eprintln!("skipping: data/formulas/772.lua not present");
        return;
    }
    let m = load_mechanics(&dir, ProtocolVersion::V772);
    let p = &m.profile;
    let defaults = MechanicsProfile::for_version(ProtocolVersion::V772);
    // Shipped lua overlays `playerSpeed`; other Tier-1 keys mirror built-in 772 defaults.
    assert_eq!(p.beat_ms, defaults.beat_ms);
    assert_eq!(p.path_cost, defaults.path_cost);
    assert_eq!(p.path_search, defaults.path_search);
    assert_eq!(
        p.follow_repath_without_path,
        defaults.follow_repath_without_path
    );
    assert_eq!(p.beat_ms, 50);
    assert_eq!(p.attack_speed_ms, 0);
    assert_eq!(p.armor, ArmorReduction::Randomized);
    assert_eq!(p.path_cost, PathCostModel::TerrainWeighted);
    assert_eq!(p.path_search, PathSearchModel::Reverse);
    assert_eq!(p.weakest_target_metric, WeakestTargetMetric::CurrentHp);
    assert_eq!(p.distance_keep, DistanceKeep::PerType);
    assert_eq!(p.spawn_near_player, SpawnNearPlayer::RadiusShrink);
    assert_eq!(p.step_speed, StepSpeedModel::LinearGo);
    assert_eq!(p.step_beat_ms, 50);
    assert_eq!(p.conditions.fire.dmg, 10);
    assert_eq!(p.conditions.fire.ticks, 8);
    assert_eq!(p.conditions.energy.dmg, 25);
    assert_eq!(p.conditions.energy.ticks, 10);
    assert_eq!(p.fight_modes.offensive_atk, 1.20);
    assert_eq!(p.fight_modes.defensive_def, 1.80);
    // Tier-2 hooks are unset by default in the shipped file → native fast path.
    assert!(m.hooks.weapon_damage(10, 50, 1, 8).is_none());
}

/// `rules.game` of the shipped files says what each version did, and a changed line counts.
#[test]
fn the_game_rules_come_from_the_file() {
    use tfs_rust_common::MechanicsVersion;
    let rules = |p: &MechanicsProfile| {
        [
            p.healing_runes_prefer_caster,
            p.fields_hit_players_in_full,
            p.only_top_item_moves,
            p.spell_groups,
            p.equipment_requirements,
            p.loot_message,
        ]
    };
    for version in [
        MechanicsVersion::V740,
        ProtocolVersion::V772.into(),
        ProtocolVersion::V800.into(),
        ProtocolVersion::V860.into(),
        ProtocolVersion::V1098.into(),
    ] {
        let built_in = MechanicsProfile::for_version(version);
        let shipped = load_mechanics(&data_dir(), version).profile;
        assert_eq!(rules(&shipped), rules(&built_in), "{version}");
    }

    let dir = std::env::temp_dir().join(format!("tfs-game-rules-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("formulas")).expect("folder");
    let text = std::fs::read_to_string(data_dir().join("formulas/772.lua")).expect("772.lua");
    let text = text.replace("resetLevel = 5", "resetLevel = 0");
    let (before, game) = text.split_once("  game = {").expect("rules.game");
    let (game, after) = game.split_once("\n  }").expect("end of rules.game");
    let game = game
        .replace("= true", "= not_yet")
        .replace("= false", "= true")
        .replace("= not_yet", "= false");
    let edited = format!("{before}  game = {{{game}\n  }}{after}");
    std::fs::write(dir.join("formulas/772.lua"), edited).expect("file");
    let edited = load_mechanics(&dir, ProtocolVersion::V772).profile;
    let _ = std::fs::remove_dir_all(&dir);
    let built_in = MechanicsProfile::for_version(ProtocolVersion::V772);
    assert_eq!(rules(&edited), rules(&built_in).map(|on| !on));
    assert_eq!(
        (built_in.death_reset_level, edited.death_reset_level),
        (5, 0)
    );
}

#[test]
fn shipped_800_formulas_are_772_plus_the_7_8_to_8_0_rules() {
    let dir = data_dir();
    if !dir.join("formulas").join("800.lua").is_file() {
        eprintln!("skipping: data/formulas/800.lua not present");
        return;
    }
    let loaded_800 = load_mechanics(&dir, ProtocolVersion::V800);
    let loaded_772 = load_mechanics(&dir, ProtocolVersion::V772);
    assert_eq!(loaded_800.profile.stamina_max_minutes, 56 * 60);
    assert_eq!(loaded_800.profile.stamina_regen_seconds, 120);
    assert_eq!(loaded_800.profile.stamina_drain_seconds, 60);
    assert_eq!(loaded_772.profile.stamina_max_minutes, 0);
    let mut era_800 = loaded_800.profile;
    assert_eq!(era_800.spell_coeff.mode, SpellFormulaMode::Scale);
    assert_eq!(era_800.spell_coeff.magic_mult, 4);
    assert_eq!(era_800.spell_coeff.magic_base, 25);
    assert_eq!(era_800.spell_coeff.level_add_div, 5);
    assert_eq!(era_800.heal_coeff, loaded_772.profile.heal_coeff);
    assert_eq!(era_800.heal_coeff.magic_mult, 3);
    assert_eq!(era_800.heal_coeff.level_add_div, 0);
    let loaded_1098 = load_mechanics(&dir, ProtocolVersion::V1098);
    assert_eq!(
        loaded_1098.profile.heal_coeff.mode,
        SpellFormulaMode::Additive
    );
    assert_eq!(era_800.player_speed_model, PlayerSpeedModel::Classic772);
    era_800.stamina_max_minutes = 0;
    // 7.8 stamina rules (`Stamina` rev 48409).
    assert_eq!(era_800.stamina_rules.half_exp_minutes, 840);
    assert_eq!(era_800.stamina_rules.kill_minutes, 1);
    assert!(!era_800.stamina_rules.regen_online);
    era_800.stamina_rules = loaded_772.profile.stamina_rules;
    era_800.stamina_regen_seconds = loaded_772.profile.stamina_regen_seconds;
    // 7.8 loot protection and same-floor spawn blocking.
    assert_eq!(era_800.pvp_rules.loot_protection_ms, 10_000);
    assert!(era_800.pvp_rules.spawn_block_same_floor);
    era_800.pvp_rules = loaded_772.profile.pvp_rules;
    // 8.0 spell rules and skill potions.
    assert!(era_800.spell_rules_2007 && era_800.skill_conditions);
    era_800.spell_rules_2007 = loaded_772.profile.spell_rules_2007;
    era_800.skill_conditions = loaded_772.profile.skill_conditions;
    // Doors of 8.0 change their place in the stack when they open.
    assert!(era_800.changed_items_restack && !loaded_772.profile.changed_items_restack);
    era_800.changed_items_restack = loaded_772.profile.changed_items_restack;
    // 800.lua `berserk`: weapon berserk; 772 keeps the classic one.
    assert_eq!(era_800.berserk.model, BerserkModel::Weapon);
    assert_eq!(loaded_772.profile.berserk.model, BerserkModel::Classic);
    assert_eq!(loaded_1098.profile.berserk, BerserkTuning::WEAPON_800);
    era_800.berserk = loaded_772.profile.berserk;
    era_800.spell_coeff = loaded_772.profile.spell_coeff;
    era_800.player_speed_model = loaded_772.profile.player_speed_model;
    // 800.lua `attackTuning`: attack * (skill + 4) / 14 + level / 5, distance minimum level / 5.
    let atk = era_800.attack_tuning;
    assert_eq!(
        (
            atk.skill_mult,
            atk.skill_base,
            atk.divisor,
            atk.level_div,
            atk.distance_min_level_div
        ),
        (1, 4, 14, 5, 5)
    );
    let atk_772 = loaded_772.profile.attack_tuning;
    assert_eq!(
        (
            atk_772.skill_mult,
            atk_772.skill_base,
            atk_772.divisor,
            atk_772.level_div,
            atk_772.distance_min_level_div
        ),
        (5, 50, 100, 0, 0)
    );
    era_800.attack_tuning = atk_772;
    // 8.0 weapon rules (news 536), built in rather than in the formula file.
    era_800.weapon_under_level_percent = loaded_772.profile.weapon_under_level_percent;
    era_800.thrown_weapons_stay = loaded_772.profile.thrown_weapons_stay;
    era_800.one_shield_only = loaded_772.profile.one_shield_only;
    era_800.weapon_extra_defense = loaded_772.profile.weapon_extra_defense;
    assert_eq!(era_800, loaded_772.profile);
    assert!(loaded_800.hooks.weapon_damage(10, 50, 1, 8).is_none());
}

/// 7.4 starts as 7.72: same formulas except the rules listed here, and only the files listed here differ. Add a file when
/// its 7.4 copy is added on purpose. The item changes are tested in `items_ron.rs`.
#[test]
fn mechanics_740_differs_from_772_only_where_listed() {
    use tfs_rust_common::{DataPaths, MechanicsVersion};
    use tfs_rust_content::items::ItemDatabase;

    let dir = data_dir();
    let v772 = MechanicsVersion::from(ProtocolVersion::V772);
    let mut old = load_mechanics(&dir, MechanicsVersion::V740).profile;
    let base = load_mechanics(&dir, v772).profile;
    assert!(!old.healing_runes_prefer_caster && base.healing_runes_prefer_caster);
    old.healing_runes_prefer_caster = base.healing_runes_prefer_caster;
    assert!(old.walk_keeps_push && !base.walk_keeps_push);
    old.walk_keeps_push = base.walk_keeps_push;
    assert!(!old.only_top_item_moves && base.only_top_item_moves);
    old.only_top_item_moves = base.only_top_item_moves;
    assert!(old.rope_spots_can_be_blocked && !base.rope_spots_can_be_blocked);
    old.rope_spots_can_be_blocked = base.rope_spots_can_be_blocked;
    assert_eq!(
        (old.overspawn_range, base.overspawn_range),
        (Some(10), None)
    );
    old.overspawn_range = base.overspawn_range;
    assert!(old.climb_one_box_at_a_time && !base.climb_one_box_at_a_time);
    old.climb_one_box_at_a_time = base.climb_one_box_at_a_time;
    assert!(old.old_item_text && !base.old_item_text);
    old.old_item_text = base.old_item_text;
    assert!(old.fields_hit_players_in_full && !base.fields_hit_players_in_full);
    old.fields_hit_players_in_full = base.fields_hit_players_in_full;
    assert!(old.monsters_wake_on_own_floor_only && !base.monsters_wake_on_own_floor_only);
    old.monsters_wake_on_own_floor_only = base.monsters_wake_on_own_floor_only;
    assert!(old.spawns_fill_a_ring && !base.spawns_fill_a_ring);
    old.spawns_fill_a_ring = base.spawns_fill_a_ring;
    assert!(old.fields_always_animate && !base.fields_always_animate);
    old.fields_always_animate = base.fields_always_animate;
    assert!(old.white_item_light && !base.white_item_light);
    old.white_item_light = base.white_item_light;
    assert!(old.hide_last_editor && !base.hide_last_editor);
    old.hide_last_editor = base.hide_last_editor;
    assert_eq!(old, base);
    let files = |v| DataPaths::for_version(&dir, v);
    assert_eq!(files(MechanicsVersion::V740).overlays().len(), 1);
    assert!(files(v772).overlays().is_empty());
    let (mut changed, mut gone) = (Vec::new(), Vec::new());
    for folder in ["scripts", "monster", "npc", "defs"] {
        let old = files(MechanicsVersion::V740).files(folder, true);
        let base = files(v772).files(folder, true);
        let overlay = dir.join("versions/740");
        let names = |list: &[PathBuf]| -> Vec<PathBuf> {
            list.iter()
                .map(|f| f.strip_prefix(&overlay).or_else(|_| f.strip_prefix(&dir)))
                .map(|f| f.expect("file below data/").to_path_buf())
                .collect()
        };
        let old_names = names(&old);
        gone.extend(names(&base).into_iter().filter(|f| !old_names.contains(f)));
        changed.extend(names(
            &old.into_iter()
                .filter(|f| !base.contains(f))
                .collect::<Vec<_>>(),
        ));
    }
    // The spells are tested in `spells_740.rs` of the Lua crate.
    let (spells, changed): (Vec<_>, Vec<_>) = changed
        .into_iter()
        .partition(|f| f.starts_with("scripts/spells"));
    assert_eq!(spells.len(), 66);
    // The monsters are tested one by one in `monster_lua_tests.rs`: dwarf guard, demon,
    // wand and worm loot.
    let (monsters, mut others): (Vec<_>, Vec<_>) =
        changed.into_iter().partition(|f| f.starts_with("monster"));
    assert_eq!(monsters.len(), 40);
    others.sort();
    assert_eq!(
        others,
        [
            "defs/vocations.lua",
            "npc/catalogs/gen_t_runes_free_s.lua",
            "npc/catalogs/gen_t_runes_prem_s.lua",
            "npc/catalogs/gen_t_wands_free_s.lua",
            "npc/catalogs/gen_t_wands_prem_s.lua",
            "npc/lib/shops_740.lua",
            "npc/lib/spells_740.lua",
            "scripts/weapons/distance_weapons.lua",
        ]
        .map(PathBuf::from)
    );
    gone.sort();
    assert_eq!(
        gone,
        ["scripts/weapons/rods.lua", "scripts/weapons/wands.lua"].map(PathBuf::from)
    );
    let items = |v| {
        ItemDatabase::load_version(&dir, v)
            .expect("items")
            .items
            .len()
    };
    assert_eq!(items(MechanicsVersion::V740), items(v772));
}

/// 10.98: 42 hours, with the happy hours and the half experience its client tells of.
#[test]
fn shipped_1098_stamina_is_that_of_8_60() {
    let of = |version| load_mechanics(&data_dir(), version).profile;
    let (p, p860) = (of(ProtocolVersion::V1098), of(ProtocolVersion::V860));
    assert_eq!(p.stamina_max_minutes, 42 * 60);
    assert_eq!(p.stamina_rules, p860.stamina_rules);
    assert_eq!(p.stamina_regen_seconds, p860.stamina_regen_seconds);
    let built_in = MechanicsProfile::for_version(ProtocolVersion::V1098);
    assert_eq!(p.stamina_rules, built_in.stamina_rules);
    assert!(p.spell_groups);
}
