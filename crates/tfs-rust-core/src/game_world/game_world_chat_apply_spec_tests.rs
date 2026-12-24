use super::*;
use crate::condition::ConditionData;
use crate::formulas::MechanicsProfile;
use tfs_rust_common::ProtocolVersion;
use tfs_rust_lua::ConditionApplySpec;

/// `onCastSpell` stand-in that reports every cast as successful.
struct SucceedingCast;

impl crate::event_dispatcher::EventDispatcher for SucceedingCast {
    fn dispatch_on_cast_spell(
        &self,
        _spell_words: &str,
        _creature: CreatureId,
        _need_direction: bool,
        _has_param: bool,
        _param: &str,
    ) -> bool {
        true
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

fn profile() -> MechanicsProfile {
    MechanicsProfile::for_version(ProtocolVersion::V772)
}

#[test]
fn maps_light_condition() {
    let spec = ConditionApplySpec {
        ctype: 256, // CONDITION_LIGHT
        light_level: 6,
        ticks: 500_000,
        ..Default::default()
    };
    let cond = active_condition_from_apply_spec(&spec, &profile());
    assert_eq!(cond.ctype, ConditionType::Light);
    assert_eq!(
        cond.data,
        ConditionData::Light {
            level: 6,
            // 772 skill-only light color (`info.cc:1238-1281`).
            color: 215
        }
    );
    assert_eq!(cond.timer_rounds_left, Some(6));
    assert_eq!(cond.skill_count, 83);
    assert_eq!(cond.skill_max_count, 83);
}

#[test]
fn maps_light_condition_preserves_explicit_color() {
    let spec = ConditionApplySpec {
        ctype: 256,
        light_level: 9,
        light_color: 180,
        ticks: 2_000_000,
        ..Default::default()
    };
    let cond = active_condition_from_apply_spec(&spec, &profile());
    assert_eq!(
        cond.data,
        ConditionData::Light {
            level: 9,
            color: 180
        }
    );
    assert_eq!(cond.timer_rounds_left, Some(9));
    assert_eq!(cond.skill_count, 2000 / 9);
}

#[test]
fn maps_haste_speed() {
    let spec = ConditionApplySpec {
        ctype: 16, // CONDITION_HASTE
        speed: 30,
        ticks: 33_000,
        ..Default::default()
    };
    let cond = active_condition_from_apply_spec(&spec, &profile());
    assert_eq!(cond.ctype, ConditionType::Haste);
    assert_eq!(cond.data, ConditionData::Speed { flat_delta: 30 });
    assert_eq!(cond.timer_rounds_left, Some(3));
    assert_eq!(cond.skill_count, 10);
    assert_eq!(cond.skill_max_count, 10);
}

#[test]
fn haste_paralyze_store_mdact_and_speed_40() {
    use crate::formulas::{PlayerSpeedModel, StepSpeedModel};
    use crate::test_support::{insert_player, test_player};
    use crate::walk::{WalkSpeedRole, wire_step_speed};
    use slotmap::Key;
    use tfs_rust_common::Position;

    let mut world = crate::test_support::minimal_world();
    world.mechanics = crate::formulas::Mechanics::for_version(ProtocolVersion::V772);
    world.mechanics.profile.step_speed = StepSpeedModel::LinearGo;
    world.mechanics.profile.player_speed_model = PlayerSpeedModel::Classic772;
    let pos = Position::new(100, 100, 7);
    let mut player = test_player("Haste", pos);
    player.base.base_speed = 70;
    let cid = insert_player(&mut world, player);

    let mut apply = |ctype: i32, speed: i32, seconds: i32| {
        world
            .creatures
            .get_mut(cid)
            .unwrap()
            .base_mut()
            .active_conditions
            .clear();
        world
            .lua_script_player_add_condition(
                cid.data().as_ffi(),
                ConditionApplySpec {
                    ctype,
                    speed,
                    ticks: seconds * 1000,
                    ..Default::default()
                },
            )
            .unwrap();
        let cond = &world.creatures.get(cid).unwrap().base().active_conditions[0];
        match cond.data {
            ConditionData::Speed { flat_delta } => (flat_delta, cond.timer_rounds_left),
            _ => panic!("expected a speed condition"),
        }
    };

    assert_eq!(apply(16, 30, 33), (21, Some(3)));
    assert_eq!(apply(16, 70, 22), (49, Some(2)));
    assert_eq!(apply(16, 200, 22), (200, Some(2)));
    assert_eq!(apply(32, -101, 11), (-90, Some(1)));
    drop(apply);
    let speed = wire_step_speed(
        WalkSpeedRole::Player,
        world.creatures.get(cid).unwrap().base(),
        &world.mechanics,
    );
    assert_eq!(speed, 40);
}

#[test]
fn maps_strong_haste_triple() {
    let spec = ConditionApplySpec {
        ctype: 16,
        speed: 60,
        ticks: 22_000,
        ..Default::default()
    };
    let cond = active_condition_from_apply_spec(&spec, &profile());
    assert_eq!(cond.timer_rounds_left, Some(2));
    assert_eq!(cond.skill_count, 10);
    assert_eq!(cond.data, ConditionData::Speed { flat_delta: 60 });
}

#[test]
fn maps_poison_cycle_damage() {
    let spec = ConditionApplySpec {
        ctype: 1, // CONDITION_POISON
        cycle: 40,
        count: 3,
        max_count: 3,
        ..Default::default()
    };
    let cond = active_condition_from_apply_spec(&spec, &profile());
    assert_eq!(cond.ctype, ConditionType::Poison);
    assert_eq!(
        cond.data,
        ConditionData::Damage {
            total_rank: 40,
            factor_percent: 50
        }
    );
}

#[test]
fn maps_dispel_flag_poison() {
    assert_eq!(condition_type_from_lua(1), ConditionType::Poison);
    assert_eq!(condition_type_from_lua(32), ConditionType::Paralyze);
}

/// E8: Lua `addCondition(CONDITION_DRUNK)` stacks Cycle 1–5, Count=120.
#[test]
fn e8_lua_add_condition_drunk_stacks_cycle() {
    use crate::condition::DRINK_DRUNK_INTERVAL;
    use crate::test_support::{
        beat_driven_test_world, ensure_walkable_tile, insert_player, test_player,
    };
    use slotmap::Key;
    use tfs_rust_common::Position;

    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, tfs_rust_common::ItemTypeId(150));
    let cid = insert_player(&mut world, test_player("Wine", pos));
    let id = cid.data().as_ffi();
    let spec = ConditionApplySpec {
        ctype: 2048, // CONDITION_DRUNK
        ticks: 60_000,
        ..Default::default()
    };

    world
        .lua_script_player_add_condition(id, spec.clone())
        .expect("beer 1");
    let (level, count) = match world.creatures.get(cid) {
        Some(kind) => {
            let b = kind.base();
            let c = b
                .active_conditions
                .iter()
                .find(|c| c.ctype == ConditionType::Drunk)
                .expect("drunk cond");
            (b.drunkenness, c.skill_count)
        }
        None => panic!("player"),
    };
    assert_eq!(level, 1);
    assert_eq!(count, DRINK_DRUNK_INTERVAL);

    world
        .lua_script_player_add_condition(id, spec)
        .expect("beer 2");
    let level = world.creatures.get(cid).map_or(0, |k| k.base().drunkenness);
    assert_eq!(level, 2);
}

#[test]
fn spell_exhaust_delay_uses_cooldown_or_world_default() {
    use crate::test_support::beat_driven_test_world;
    use tfs_rust_common::enums::WorldType;

    let mut world = beat_driven_test_world();
    world.settings.pvp.world_type = WorldType::Pvp;
    assert_eq!(world.spell_exhaust_delay_ms(1500), 1500);
    assert_eq!(
        world.spell_exhaust_delay_ms(0),
        2000,
        "open PvP CheckMana Delay default"
    );
    world.settings.pvp.world_type = WorldType::PvpEnforced;
    assert_eq!(world.spell_exhaust_delay_ms(0), 1000);
}

#[test]
fn player_say_spell_applies_earliest_spell_time() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        insert_spectator_player, test_player,
    };
    use tfs_rust_common::Position;
    use tfs_rust_content::spells::InstantSpellDef;

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 5_000;
    world.settings.pvp.world_type = WorldType::Pvp;
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let mut player = test_player("ExhaustHero", pos);
    player.level = 50;
    player.mana = 500;
    player.max_mana = 500;
    player.vocation_id = 4; // knight-ish — spell voc list empty so any voc ok
    let conn = ConnId(42);
    let cid = insert_spectator_player(&mut world, conn, player);

    let def = InstantSpellDef {
        name: "Test Exhaust".into(),
        words: "utevo, exhaust".into(),
        level: 1,
        mana: 10,
        cooldown: 0, // force world-type fallback (2000)
        is_aggressive: false,
        vocations: vec![],
        ..Default::default()
    };
    std::sync::Arc::make_mut(&mut world.spells)
        .instant_by_words
        .insert("utevo, exhaust".into(), def);

    let _ = world.flush_output_buffers();
    assert!(
        world.player_say_spell(cid, 1, "utevo exhaust"),
        "first cast must succeed"
    );
    let earliest = world
        .creatures
        .get(cid)
        .unwrap()
        .base()
        .earliest_spell_server_ms;
    assert_eq!(earliest, 7_000, "server_ms 5000 + open-PvP Delay 2000");

    // 772 `TSkillMana::Set` → `SendPlayerData` (`crskill.cc:704-713`) ≡ `0xA0`.
    let out = world.flush_output_buffers();
    let pkts = out.get(&conn).cloned().unwrap_or_default();
    assert!(
        pkts.iter().any(|p| p.first() == Some(&0xA0)),
        "cast must enqueue AddPlayerStats (0xA0); got {pkts:?}"
    );

    // Immediate second cast must fail exhausted.
    assert!(
        world.player_say_spell(cid, 1, "utevo exhaust"),
        "still consumes as spell text"
    );
    // Mana should not have been deducted twice if exhaust blocked — check mana.
    let mana = match world.creatures.get(cid).unwrap() {
        CreatureKind::Player(p) => p.mana,
        _ => panic!("player"),
    };
    assert_eq!(mana, 490, "second cast blocked before mana deduct");
}

#[test]
fn player_say_spell_group_cooldown_blocks_same_group() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
        test_player,
    };
    use tfs_rust_common::Position;
    use tfs_rust_content::spells::InstantSpellDef;

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1_000;
    world.settings.pvp.world_type = WorldType::PvpEnforced; // CheckMana fallback 1000
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let mut player = test_player("GroupCdHero", pos);
    player.level = 50;
    player.mana = 500;
    player.max_mana = 500;
    let cid = insert_player(&mut world, player);
    world.map.register_creature_at(pos, cid);

    // Very short global cooldown so group gate is what blocks the sibling spell.
    let a = InstantSpellDef {
        name: "Group A".into(),
        words: "ex,ori, groupa".into(),
        level: 1,
        mana: 1,
        cooldown: 1, // EarliestSpellTime +1 → ready almost immediately
        group: 2,
        group_cooldown: 5_000,
        vocations: vec![],
        ..Default::default()
    };
    let b = InstantSpellDef {
        name: "Group B".into(),
        words: "ex,ori, groupb".into(),
        level: 1,
        mana: 1,
        cooldown: 1,
        group: 2,
        group_cooldown: 5_000,
        vocations: vec![],
        ..Default::default()
    };
    {
        let reg = std::sync::Arc::make_mut(&mut world.spells);
        reg.instant_by_words.insert("ex,ori, groupa".into(), a);
        reg.instant_by_words.insert("ex,ori, groupb".into(), b);
    }

    assert!(world.player_say_spell(cid, 1, "exori groupa"));
    world.clock.server_ms = 1_100; // past EarliestSpellTime (+1) but inside group window
    assert!(world.player_say_spell(cid, 1, "exori groupb"));
    let mana = match world.creatures.get(cid).unwrap() {
        CreatureKind::Player(p) => p.mana,
        _ => panic!("player"),
    };
    assert_eq!(mana, 499, "group cooldown blocked second spell before mana");
}

#[test]
fn aggressive_spell_does_not_pz_lock_without_player_target() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
        test_player,
    };
    use tfs_rust_common::Position;
    use tfs_rust_content::spells::InstantSpellDef;

    // 772 `CastSpell` → `BlockLogout(60, false)` (`magic.cc:3636-3638`).
    let mut world = beat_driven_test_world();
    world.clock.round_nr = 100;
    world.settings.pvp.world_type = WorldType::Pvp;
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let mut player = test_player("NoPzLock", pos);
    player.level = 50;
    player.mana = 500;
    player.max_mana = 500;
    let cid = insert_player(&mut world, player);
    world.map.register_creature_at(pos, cid);
    // `BlockLogout(..., false)` skips logout extend when Connection is NULL
    // (`crmain.cc:444-448`); map a conn like a live client.
    world.register_conn_mapping(ConnId(1), cid);

    let def = InstantSpellDef {
        name: "Energy Strike".into(),
        words: "ex,ori, vis".into(),
        level: 1,
        mana: 20,
        is_aggressive: true,
        vocations: vec![],
        ..Default::default()
    };
    std::sync::Arc::make_mut(&mut world.spells)
        .instant_by_words
        .insert("ex,ori, vis".into(), def);
    // The spell itself succeeds (no player hit); a refused cast never blocks logout.
    world.events = std::rc::Rc::new(SucceedingCast);

    assert!(world.player_say_spell(cid, 1, "exori vis"));
    let CreatureKind::Player(p) = world.creatures.get(cid).unwrap() else {
        panic!("player");
    };
    assert!(
        p.earliest_logout_round > world.clock.round_nr,
        "aggressive cast still blocks logout / swords"
    );
    assert_eq!(
        p.earliest_protection_zone_round, 0,
        "monster-only / no-player-hit cast must not PZ-lock"
    );
}

#[test]
fn rune_exhaust_cst_false_only_multiuse() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
        test_player,
    };
    use tfs_rust_common::Position;
    use tfs_rust_content::spells::RuneSpellDef;

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 3_000;
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let cid = insert_player(&mut world, test_player("RuneCst", pos));
    let rune = RuneSpellDef {
        cooldown_spell_time: false,
        cooldown: 2000,
        ..Default::default()
    };
    world.player_apply_rune_exhaust(cid, &rune);
    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(base.earliest_multiuse_server_ms, 4_000);
    assert_eq!(
        base.earliest_spell_server_ms, 0,
        "CST false → no EarliestSpellTime"
    );
}

#[test]
fn rune_exhaust_cst_true_bumps_spell_clock() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
        test_player,
    };
    use tfs_rust_common::Position;
    use tfs_rust_content::spells::RuneSpellDef;

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 3_000;
    world.settings.pvp.world_type = WorldType::Pvp;
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let cid = insert_player(&mut world, test_player("RuneCstOn", pos));
    let rune = RuneSpellDef {
        cooldown_spell_time: true,
        cooldown: 0, // world fallback 2000
        ..Default::default()
    };
    world.player_apply_rune_exhaust(cid, &rune);
    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(base.earliest_multiuse_server_ms, 4_000);
    assert_eq!(base.earliest_spell_server_ms, 5_000);
}

#[test]
fn player_say_spell_premium_blocks_non_premium() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        insert_spectator_player, test_player,
    };
    use tfs_rust_common::Position;
    use tfs_rust_content::spells::InstantSpellDef;

    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let mut player = test_player("FreeHero", pos);
    player.level = 50;
    player.mana = 500;
    player.max_mana = 500;
    player.premium_ends_at = 0;
    let cid = insert_spectator_player(&mut world, ConnId(7), player);

    let def = InstantSpellDef {
        name: "Haste".into(),
        words: "ut,ani, hur".into(),
        level: 1,
        mana: 10,
        is_premium: true,
        is_aggressive: false,
        vocations: vec![],
        ..Default::default()
    };
    std::sync::Arc::make_mut(&mut world.spells)
        .instant_by_words
        .insert("ut,ani, hur".into(), def);

    assert!(world.player_say_spell(cid, 1, "utani hur"));
    let mana = match world.creatures.get(cid).unwrap() {
        CreatureKind::Player(p) => p.mana,
        _ => panic!("player"),
    };
    assert_eq!(mana, 500, "premium gate before mana deduct");
}

#[test]
fn player_say_spell_premium_allows_premium_account() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        insert_spectator_player, test_player,
    };
    use tfs_rust_common::Position;
    use tfs_rust_content::spells::InstantSpellDef;

    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let mut player = test_player("PremHero", pos);
    player.level = 50;
    player.mana = 500;
    player.max_mana = 500;
    player.premium_ends_at = u32::MAX;
    let cid = insert_spectator_player(&mut world, ConnId(8), player);

    let def = InstantSpellDef {
        name: "Haste".into(),
        words: "ut,ani, hur".into(),
        level: 1,
        mana: 10,
        is_premium: true,
        is_aggressive: false,
        vocations: vec![],
        ..Default::default()
    };
    std::sync::Arc::make_mut(&mut world.spells)
        .instant_by_words
        .insert("ut,ani, hur".into(), def);

    assert!(world.player_say_spell(cid, 1, "utani hur"));
    let mana = match world.creatures.get(cid).unwrap() {
        CreatureKind::Player(p) => p.mana,
        _ => panic!("player"),
    };
    assert_eq!(mana, 490, "premium player casts haste");
}

#[test]
fn player_say_spell_learn_spells_blocks_unknown() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        insert_spectator_player, test_player,
    };
    use tfs_rust_common::Position;
    use tfs_rust_content::spells::InstantSpellDef;

    let mut world = beat_driven_test_world();
    world
        .config
        .lua()
        .globals()
        .set("learnSpells", true)
        .expect("set learnSpells");
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let mut player = test_player("BookHero", pos);
    player.level = 50;
    player.mana = 500;
    player.max_mana = 500;
    let cid = insert_spectator_player(&mut world, ConnId(9), player);

    let def = InstantSpellDef {
        name: "Haste".into(),
        words: "ut,ani, hur".into(),
        level: 14,
        mana: 10,
        vocations: vec![],
        ..Default::default()
    };
    std::sync::Arc::make_mut(&mut world.spells)
        .instant_by_words
        .insert("ut,ani, hur".into(), def);

    assert!(world.player_say_spell(cid, 1, "utani hur"));
    let mana = match world.creatures.get(cid).unwrap() {
        CreatureKind::Player(p) => p.mana,
        _ => panic!("player"),
    };
    assert_eq!(mana, 500, "learnSpells blocks before mana deduct");
}

#[test]
fn player_say_spell_learn_spells_allows_taught_name() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        insert_spectator_player, test_player,
    };
    use tfs_rust_common::Position;
    use tfs_rust_content::spells::InstantSpellDef;

    let mut world = beat_driven_test_world();
    world
        .config
        .lua()
        .globals()
        .set("learnSpells", true)
        .expect("set learnSpells");
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let mut player = test_player("BookHero2", pos);
    player.level = 50;
    player.mana = 500;
    player.max_mana = 500;
    if let Some(b) = player.persist.as_mut() {
        b.spells.push("Haste".into());
    }
    let cid = insert_spectator_player(&mut world, ConnId(10), player);

    let def = InstantSpellDef {
        name: "Haste".into(),
        words: "ut,ani, hur".into(),
        level: 14,
        mana: 10,
        vocations: vec![],
        ..Default::default()
    };
    std::sync::Arc::make_mut(&mut world.spells)
        .instant_by_words
        .insert("ut,ani, hur".into(), def);

    assert!(world.player_say_spell(cid, 1, "utani hur"));
    let mana = match world.creatures.get(cid).unwrap() {
        CreatureKind::Player(p) => p.mana,
        _ => panic!("player"),
    };
    assert_eq!(mana, 490, "taught haste casts");
}

/// 7.4 spells ask for a magic level and no level (docs/740.md).
#[test]
fn player_say_spell_740_needs_only_the_magic_level() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        insert_spectator_player, test_player,
    };
    use tfs_rust_common::{DataPaths, MechanicsVersion, Position};

    let data = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let mut runtime = tfs_rust_lua::LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(&data, MechanicsVersion::V740))
        .expect("data paths");
    let mut world = beat_driven_test_world();
    world.spells = std::sync::Arc::new(runtime.load_spell_scripts(&data).expect("spells"));
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    world
        .config
        .lua()
        .globals()
        .set("learnSpells", true)
        .expect("set learnSpells");
    let mut player = test_player("Mage", pos);
    player.level = 1;
    player.mana = 500;
    player.max_mana = 500;
    player.skills.maglevel = 1;
    if let Some(b) = player.persist.as_mut() {
        b.spells.push("Antidote".into());
    }
    let cid = insert_spectator_player(&mut world, ConnId(11), player);
    let mana = |world: &crate::game_world::GameWorld| match world.creatures.get(cid).unwrap() {
        CreatureKind::Player(p) => p.mana,
        _ => panic!("player"),
    };

    // Light is at magic level 0, but must still be learned.
    assert!(world.player_say_spell(cid, 1, "utevo lux"));
    assert_eq!(mana(&world), 500, "Light is not learned");
    assert!(world.player_say_spell(cid, 1, "exana pox"));
    assert_eq!(mana(&world), 500, "Antidote needs magic level 2");
    if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(cid) {
        p.skills.maglevel = 2;
    }
    assert!(world.player_say_spell(cid, 1, "exana pox"));
    assert_eq!(mana(&world), 470, "Antidote at level 1, magic level 2");
}

#[test]
fn open_private_channel_sends_tell_window_without_owned_channel() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        insert_spectator_player, test_player,
    };
    use tfs_rust_common::Position;
    use tfs_rust_common::protocol_opcodes::server;

    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let cid = insert_spectator_player(&mut world, ConnId(1), test_player("Sender", pos));
    // 7.72 `CPrivateChannel` needs an existing character (`GetCharacterID`).
    let alice = insert_spectator_player(&mut world, ConnId(2), test_player("Alice", pos));
    world.player_by_name.insert("Alice".into(), alice);
    world.player_open_private_channel(ConnId(1), cid, "alice");
    let pkts = world.sessions.outgoing.get(&ConnId(1)).expect("outgoing");
    assert!(
        pkts.iter()
            .any(|p| p.first() == Some(&server::OPEN_PRIVATE_CHANNEL)),
        "VIP Message must send 0xAD even when no PrivateChatChannel exists: {pkts:?}"
    );
    assert!(world.chat.private_channels.is_empty());
}

#[test]
fn player_speak_to_delivers_private_message_case_insensitive() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        insert_spectator_player, test_player,
    };
    use tfs_rust_common::Position;

    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let alice = insert_spectator_player(&mut world, ConnId(1), test_player("Alice", pos));
    let bob = insert_spectator_player(&mut world, ConnId(2), test_player("Bob", pos));
    world.player_by_name.insert("Alice".into(), alice);
    world.player_by_name.insert("Bob".into(), bob);

    world.player_say(ConnId(1), alice, TALKTYPE_PRIVATE, 0, "bob", "hello");
    let bob_pkts = world
        .sessions
        .outgoing
        .get(&ConnId(2))
        .expect("bob outgoing");
    assert!(
        bob_pkts.iter().any(|p| p.first() == Some(&0xAA)),
        "receiver must get sendPrivateMessage 0xAA: {bob_pkts:?}"
    );
}

#[test]
fn trade_channel_two_minute_gate() {
    use crate::chat::ChatChannel;
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        insert_spectator_player, test_player,
    };
    use tfs_rust_common::Position;

    let mut world = beat_driven_test_world();
    world.clock.round_nr = 100;
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let cid = insert_spectator_player(&mut world, ConnId(1), test_player("Trader", pos));
    let mut trade = ChatChannel::new(CHANNEL_TRADE, "Trade".into());
    trade.public_channel = true;
    world.chat.add_normal_channel(trade);
    world.chat.add_user_to_channel(CHANNEL_TRADE, cid);

    world.player_talk_to_channel(cid, TALKTYPE_CHANNEL_Y, CHANNEL_TRADE, "selling");
    world.sessions.outgoing.clear();
    world.player_talk_to_channel(cid, TALKTYPE_CHANNEL_Y, CHANNEL_TRADE, "selling again");
    let pkts = world.sessions.outgoing.get(&ConnId(1)).expect("outgoing");
    let hay = pkts
        .iter()
        .flat_map(|p| p.iter().copied())
        .collect::<Vec<_>>();
    let needle = b"You may only place one offer in two minutes.";
    assert!(
        hay.windows(needle.len()).any(|w| w == needle),
        "second trade offer in the same round must cancel: {pkts:?}"
    );
}

#[test]
fn private_channel_create_without_premium_cancels() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        insert_spectator_player, test_player,
    };
    use tfs_rust_common::Position;

    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let cid = insert_spectator_player(&mut world, ConnId(1), test_player("Free", pos));
    world.player_create_private_channel(ConnId(1), cid);
    assert!(world.chat.private_channels.is_empty());
    let pkts = world.sessions.outgoing.get(&ConnId(1)).expect("outgoing");
    let hay = pkts
        .iter()
        .flat_map(|p| p.iter().copied())
        .collect::<Vec<_>>();
    let needle = b"You need a premium account.";
    assert!(
        hay.windows(needle.len()).any(|w| w == needle),
        "NOPREMIUMACCOUNT cancel: {pkts:?}"
    );
}

#[test]
fn say_range_excludes_viewer_outside_7x5() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        insert_spectator_player, test_player,
    };
    use tfs_rust_common::Position;

    let mut world = beat_driven_test_world();
    let speaker_pos = Position::new(100, 100, 7);
    let near_pos = Position::new(107, 105, 7);
    let far_pos = Position::new(108, 105, 7);
    ensure_walkable_tile(&mut world.map, speaker_pos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, near_pos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, far_pos, TEST_SYNTHETIC_GROUND_WP);
    let speaker =
        insert_spectator_player(&mut world, ConnId(1), test_player("Speaker", speaker_pos));
    let _near = insert_spectator_player(&mut world, ConnId(2), test_player("Near", near_pos));
    let _far = insert_spectator_player(&mut world, ConnId(3), test_player("Far", far_pos));

    world.player_say(ConnId(1), speaker, TALKTYPE_SAY, 0, "", "hello");
    assert!(
        world
            .sessions
            .outgoing
            .get(&ConnId(2))
            .is_some_and(|p| !p.is_empty()),
        "viewer at dx=7 dy=5 must hear SAY"
    );
    assert!(
        world
            .sessions
            .outgoing
            .get(&ConnId(3))
            .is_none_or(|p| p.is_empty()),
        "viewer at dx=8 must not hear SAY"
    );
}

#[test]
fn ctalk_runs_player_say_on_move_creatures_not_enqueue() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        insert_spectator_player, test_player,
    };
    use tfs_rust_common::Position;

    let mut world = beat_driven_test_world();
    let speaker_pos = Position::new(100, 100, 7);
    let near_pos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, speaker_pos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, near_pos, TEST_SYNTHETIC_GROUND_WP);
    let speaker =
        insert_spectator_player(&mut world, ConnId(1), test_player("Speaker", speaker_pos));
    let _near = insert_spectator_player(&mut world, ConnId(2), test_player("Near", near_pos));

    world.player_request_say(speaker, TALKTYPE_SAY, 0, "", "hello");
    assert!(
        world
            .sessions
            .outgoing
            .get(&ConnId(2))
            .is_none_or(|p| p.is_empty()),
        "CTalk must not SendTalk at enqueue"
    );

    world.move_creatures(50);
    assert!(
        world
            .sessions
            .outgoing
            .get(&ConnId(2))
            .is_some_and(|p| !p.is_empty()),
        "Execute TDTalk must SendTalk on MoveCreatures drain"
    );
}

/// 772 `CastSpell` (`magic.cc:3399-3407`): EXHAUSTED is thrown before PROTECTIONZONE.
#[test]
fn exhausted_aggressive_caster_in_pz_gets_exhausted() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        insert_spectator_player, test_player,
    };
    use tfs_rust_common::Position;
    use tfs_rust_common::enums::ZoneType;
    use tfs_rust_content::spells::InstantSpellDef;

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1_000;
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    if let Some(tile) = world.map.get_tile_mut(pos) {
        tile.body_mut().zone = ZoneType::Protection;
    }
    let mut player = test_player("TiredCaster", pos);
    player.level = 50;
    player.mana = 500;
    player.max_mana = 500;
    player.base.earliest_spell_server_ms = 5_000;
    let cid = insert_spectator_player(&mut world, ConnId(1), player);
    let def = InstantSpellDef {
        name: "Energy Strike".into(),
        words: "ex,ori, vis".into(),
        level: 1,
        mana: 20,
        is_aggressive: true,
        vocations: vec![],
        ..Default::default()
    };
    std::sync::Arc::make_mut(&mut world.spells)
        .instant_by_words
        .insert("ex,ori, vis".into(), def);

    world.sessions.outgoing.clear();
    assert!(world.player_say_spell(cid, 1, "exori vis"));
    let hay: Vec<u8> = world
        .sessions
        .outgoing
        .get(&ConnId(1))
        .expect("caster outgoing")
        .iter()
        .flat_map(|p| p.iter().copied())
        .collect();
    let has = |needle: &[u8]| hay.windows(needle.len()).any(|w| w == needle);
    assert!(has(b"You are exhausted."), "EXHAUSTED comes first");
    assert!(
        !has(b"protection zone"),
        "PROTECTIONZONE must not be reported"
    );
}
