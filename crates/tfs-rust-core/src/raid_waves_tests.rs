use super::*;
use crate::creature::CreatureKind;
use crate::test_support::{TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, lay_arena_tiles};
use std::collections::HashMap;
use std::sync::Arc;
use tfs_rust_content::monsters::{
    MonsterDatabase, MonsterDefenses, MonsterOutfit, MonsterType, MonsterTypeFlags,
};
use tfs_rust_content::raids::{RaidDefinition, RaidMonsterAmount, RaidWave};

fn stub_rat() -> MonsterType {
    MonsterType {
        name: "Rat".into(),
        filename: "rat.xml".into(),
        name_description: "a rat".into(),
        race: "blood".into(),
        experience: 5,
        carry_strength: None,
        speed: 200,
        health_now: 20,
        health_max: 20,
        outfit: MonsterOutfit::default(),
        flags: MonsterTypeFlags::default(),
        mana_cost: 0,
        loot: Vec::new(),
        attack_spells: Vec::new(),
        defenses: MonsterDefenses {
            armor: Some(1),
            defense: Some(3),
            spells: Vec::new(),
            immunity_poison: false,
            immunity_fire: false,
            immunity_energy: false,
            immunity_life_drain: false,
            see_invisible: false,
            immunity_physical: false,
            immunity_paralyze: false,
            immunity_outfit: false,
            ..MonsterDefenses::default()
        },
        max_summons: 0,
        summons: Vec::new(),
        talk_texts: Vec::new(),
        events: Vec::new(),
    }
}

#[test]
fn raid_wave_spawns_when_round_nr_due() {
    let mut world = beat_driven_test_world();
    let mut monsters = HashMap::new();
    monsters.insert("rat".into(), stub_rat());
    world.monsters_db = Arc::new(MonsterDatabase { monsters });
    let center = Position::new(100, 100, 7);
    lay_arena_tiles(
        &mut world.map,
        center.x,
        center.y,
        2,
        center.z,
        TEST_SYNTHETIC_GROUND_WP,
    );
    world.clock.round_nr = 5;
    world.raids.push_wave(AttackWave {
        execution_round: 5,
        message: None,
        message_class: MESSAGE_EVENT_ADVANCE,
        center,
        spread: 0,
        monster_name: Some("Rat".to_string()),
        min_count: 1,
        max_count: 1,
        lifetime_rounds: 0,
        radius: i32::MAX,
        script: None,
    });
    world.process_monster_raids();
    let monsters = world
        .creatures
        .iter()
        .filter(|(_, k)| matches!(k, CreatureKind::Monster(_)))
        .count();
    assert!(
        monsters >= 1,
        "expected a raid monster after due wave, got {monsters}"
    );
    let radius = world.creatures.iter().find_map(|(_, k)| match k {
        CreatureKind::Monster(m) => Some(m.radius),
        _ => None,
    });
    assert_eq!(
        radius,
        Some(i32::MAX),
        "default wave radius stays unbounded"
    );
}

#[test]
fn raid_spawn_copies_wave_radius() {
    let mut world = beat_driven_test_world();
    let mut monsters = HashMap::new();
    monsters.insert("rat".into(), stub_rat());
    world.monsters_db = Arc::new(MonsterDatabase { monsters });
    let center = Position::new(100, 100, 7);
    lay_arena_tiles(
        &mut world.map,
        center.x,
        center.y,
        2,
        center.z,
        TEST_SYNTHETIC_GROUND_WP,
    );
    world.clock.round_nr = 5;
    world.raids.push_wave(AttackWave {
        execution_round: 5,
        message: None,
        message_class: MESSAGE_EVENT_ADVANCE,
        center,
        spread: 0,
        monster_name: Some("Rat".to_string()),
        min_count: 1,
        max_count: 1,
        lifetime_rounds: 0,
        radius: 3,
        script: None,
    });
    world.process_monster_raids();
    let radius = world.creatures.iter().find_map(|(_, k)| match k {
        CreatureKind::Monster(m) => Some(m.radius),
        _ => None,
    });
    assert_eq!(
        radius,
        Some(3),
        "raid spawn copies Wave->Radius onto the creature"
    );
}

#[test]
fn start_raid_unknown_name_is_no_such_raid() {
    let mut world = beat_driven_test_world();
    assert_eq!(
        world.schedule_raid_now("does-not-exist"),
        Err(ReturnValue::NoSuchRaidExists)
    );
}

#[test]
fn start_raid_while_executing_is_already_executing() {
    let mut world = beat_driven_test_world();
    world.raids.catalog.by_name.insert(
        "testraid".to_string(),
        RaidDefinition {
            name: "testraid".to_string(),
            interval_secs: None,
            date_unix: None,
            log: false,
            big: false,
            filename: "testraid.xml".to_string(),
            waves: vec![RaidWave::AreaSpawn {
                delay_ms: 0,
                lifetime_ms: 0,
                radius: 0,
                center: Position::new(100, 100, 7),
                monsters: vec![RaidMonsterAmount {
                    name: "Rat".to_string(),
                    min_amount: 1,
                    max_amount: 1,
                }],
            }],
        },
    );
    world.raids.executing = Some("other".to_string());
    assert_eq!(
        world.schedule_raid_now("testraid"),
        Err(ReturnValue::AnotherRaidIsAlreadyExecuting)
    );
}

fn area_def(lifetime_ms: u32, interval: Option<u32>, date: Option<i64>) -> RaidDefinition {
    RaidDefinition {
        name: "testraid".to_string(),
        interval_secs: interval,
        date_unix: date,
        log: false,
        big: false,
        filename: "testraid.xml".to_string(),
        waves: vec![RaidWave::AreaSpawn {
            delay_ms: 0,
            lifetime_ms,
            radius: 0,
            center: Position::new(100, 100, 7),
            monsters: vec![RaidMonsterAmount {
                name: "Rat".to_string(),
                min_amount: 1,
                max_amount: 1,
            }],
        }],
    }
}

/// Single-raid boot plan → start round, if queued.
fn boot_start(def: &RaidDefinition, round_nr: u32, seconds_to_reboot: u32) -> Option<u32> {
    let planned = plan_boot_raids(&[def], 1_000, round_nr, seconds_to_reboot, |_, _| 0);
    planned.first().map(|&(_, start)| start)
}

#[test]
fn interval_raid_skipped_when_duration_exceeds_reboot_window() {
    let def = area_def(7_200_000, Some(60), None);
    assert!(raid_duration_secs(&def) > 100);
    assert_eq!(boot_start(&def, 0, 100), None);
}

#[test]
fn raid_start_within_window() {
    let def = area_def(1_000, Some(1), None);
    assert_eq!(boot_start(&def, 10, 1_000), Some(10));
    let dated = area_def(1_000, None, Some(1_050));
    assert_eq!(boot_start(&dated, 10, 100), Some(60));
    let too_late = area_def(1_000, None, Some(2_000));
    assert_eq!(boot_start(&too_late, 10, 100), None);
}

fn named_def(name: &str, big: bool, interval: Option<u32>, date: Option<i64>) -> RaidDefinition {
    RaidDefinition {
        name: name.to_string(),
        big,
        ..area_def(1_000, interval, date)
    }
}

/// Replays `draws` in order and logs each `(lo, hi)` request.
struct ScriptedRandom {
    draws: std::cell::RefCell<std::collections::VecDeque<i32>>,
    calls: std::cell::RefCell<Vec<(i32, i32)>>,
}

impl ScriptedRandom {
    fn new(draws: &[i32]) -> Self {
        Self {
            draws: std::cell::RefCell::new(draws.iter().copied().collect()),
            calls: std::cell::RefCell::new(Vec::new()),
        }
    }

    fn next(&self, lo: i32, hi: i32) -> i32 {
        self.calls.borrow_mut().push((lo, hi));
        self.draws.borrow_mut().pop_front().unwrap_or(lo)
    }
}

#[test]
fn boot_queues_only_the_highest_tie_breaker_big_raid() {
    let big_a = named_def("biga", true, Some(10), None);
    let small = named_def("small", false, Some(10), None);
    let big_b = named_def("bigb", true, Some(10), None);
    // biga: roll 0, tie 40; small: roll 0, start 7; bigb: roll 0, tie 70; winner start 5.
    let rng = ScriptedRandom::new(&[0, 40, 0, 7, 0, 70, 5]);
    let planned = plan_boot_raids(&[&big_a, &small, &big_b], 0, 100, 5_000, |lo, hi| {
        rng.next(lo, hi)
    });
    let names: Vec<(&str, u32)> = planned.iter().map(|(d, s)| (d.name.as_str(), *s)).collect();
    assert_eq!(names, [("small", 107), ("bigb", 105)]);
    let window = (5_000 - raid_duration_secs(&big_a)) as i32;
    assert_eq!(
        *rng.calls.borrow(),
        [
            (0, 9),
            (0, 99),
            (0, 9),
            (0, window),
            (0, 9),
            (0, 99),
            (0, window)
        ]
    );
}

#[test]
fn boot_big_raid_tie_keeps_first_scanned() {
    let big_a = named_def("biga", true, Some(10), None);
    let big_b = named_def("bigb", true, Some(10), None);
    let rng = ScriptedRandom::new(&[0, 50, 0, 50, 3]);
    let planned = plan_boot_raids(&[&big_a, &big_b], 0, 100, 5_000, |lo, hi| rng.next(lo, hi));
    let names: Vec<&str> = planned.iter().map(|(d, _)| d.name.as_str()).collect();
    assert_eq!(names, ["biga"]);
}

#[test]
fn dated_big_raid_blocks_interval_big_raids() {
    let early = named_def("early", true, Some(10), None);
    let dated = named_def("dated", true, None, Some(50));
    let late = named_def("late", true, Some(10), None);
    let small = named_def("small", false, Some(10), None);
    // early: roll 0, tie 99; dated: no draws; late: roll 0, tie 99; small: roll 0, start 4.
    let rng = ScriptedRandom::new(&[0, 99, 0, 99, 0, 4]);
    let planned = plan_boot_raids(&[&early, &dated, &late, &small], 0, 100, 5_000, |lo, hi| {
        rng.next(lo, hi)
    });
    let names: Vec<(&str, u32)> = planned.iter().map(|(d, s)| (d.name.as_str(), *s)).collect();
    assert_eq!(names, [("dated", 150), ("small", 104)]);
    assert_eq!(rng.calls.borrow().len(), 6);
}

#[test]
fn raid_monster_not_placed_in_pz() {
    use tfs_rust_common::enums::ZoneType;

    let mut world = beat_driven_test_world();
    let mut monsters = HashMap::new();
    monsters.insert("rat".into(), stub_rat());
    world.monsters_db = Arc::new(MonsterDatabase { monsters });
    let center = Position::new(100, 100, 7);
    lay_arena_tiles(
        &mut world.map,
        center.x,
        center.y,
        2,
        center.z,
        TEST_SYNTHETIC_GROUND_WP,
    );
    for dx in -2i32..=2 {
        for dy in -2i32..=2 {
            let pos = Position::new(
                (i32::from(center.x) + dx) as u16,
                (i32::from(center.y) + dy) as u16,
                center.z,
            );
            if let Some(tile) = world.map.get_tile_mut(pos) {
                tile.body_mut().zone = ZoneType::Protection;
            }
        }
    }
    world.clock.round_nr = 1;
    world.raids.push_wave(AttackWave {
        execution_round: 1,
        message: None,
        message_class: MESSAGE_EVENT_ADVANCE,
        center,
        spread: 0,
        monster_name: Some("Rat".to_string()),
        min_count: 1,
        max_count: 1,
        lifetime_rounds: 0,
        radius: i32::MAX,
        script: None,
    });
    world.process_monster_raids();
    let monsters = world
        .creatures
        .iter()
        .filter(|(_, k)| matches!(k, CreatureKind::Monster(_)))
        .count();
    assert_eq!(monsters, 0, "PZ raid spawn must be skipped");
}

#[test]
fn raid_count_capped_64() {
    let mut world = beat_driven_test_world();
    world.mechanics.profile.raid_wave_max_count = 64;
    let mut monsters = HashMap::new();
    monsters.insert("rat".into(), stub_rat());
    world.monsters_db = Arc::new(MonsterDatabase { monsters });
    let center = Position::new(200, 200, 7);
    lay_arena_tiles(
        &mut world.map,
        center.x,
        center.y,
        12,
        center.z,
        TEST_SYNTHETIC_GROUND_WP,
    );
    world.clock.round_nr = 1;
    world.raids.push_wave(AttackWave {
        execution_round: 1,
        message: None,
        message_class: MESSAGE_EVENT_ADVANCE,
        center,
        spread: 8,
        monster_name: Some("Rat".to_string()),
        min_count: 100,
        max_count: 100,
        lifetime_rounds: 0,
        radius: i32::MAX,
        script: None,
    });
    world.process_monster_raids();
    let monsters = world
        .creatures
        .iter()
        .filter(|(_, k)| matches!(k, CreatureKind::Monster(_)))
        .count();
    assert!(monsters <= 64, "wave count must cap at 64, got {monsters}");
    assert!(monsters >= 1, "expected some raid monsters, got {monsters}");
}

/// `<script>`: `onRaid()` runs when its time has come, once, and leaves nothing behind for the next raid.
#[test]
fn a_raid_runs_its_script() {
    crate::lua::scope::register_lua_mutation_hooks();
    let runtime = tfs_rust_lua::LuaRuntime::new().expect("Lua");
    runtime.register_data_lib_native().expect("the Game table");
    let mut world = beat_driven_test_world();
    world.events = std::rc::Rc::new(crate::lua::event_dispatcher::LuaEventDispatcher::new(
        runtime,
        tfs_rust_lua::MoveEventsRegistry::default(),
    ));
    let text = "function onRaid() Game.setStorageValue(7, (Game.getStorageValue(7) or 0) + 1) end";
    let mut def = named_def("siege", false, None, None);
    def.waves = vec![RaidWave::Script {
        delay_ms: 5000,
        file: "gate.lua".into(),
        text: text.into(),
    }];
    let calls = |world: &GameWorld| world.get_global_storage(7);
    world.raids.catalog.by_name.insert("siege".into(), def);
    world.schedule_raid_now("siege").expect("raid");
    let start = world.clock.round_nr;
    for (second, wanted) in [(4, None), (5, Some(1)), (6, Some(1))] {
        world.clock.round_nr = start + second;
        world.process_monster_raids();
        assert_eq!(calls(&world), wanted, "second {second}");
    }
    let nothing_left = "if onRaid then Game.setStorageValue(7, 99) end";
    crate::lua::scope::run_lua_chunk(&mut world, "after", nothing_left).expect("Lua");
    assert_eq!(calls(&world), Some(1));
}
