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
        },
        max_summons: 0,
        summons: Vec::new(),
        talk_texts: Vec::new(),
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

#[test]
fn interval_raid_skipped_when_duration_exceeds_reboot_window() {
    let def = area_def(7_200_000, Some(60), None);
    assert!(raid_duration_secs(&def) > 100);
    assert_eq!(raid_boot_start_round(&def, 1_000, 0, 100, |_, _| 0), None);
}

#[test]
fn raid_start_within_window() {
    let def = area_def(1_000, Some(1), None);
    let start = raid_boot_start_round(&def, 1_000, 10, 1_000, |_, _| 0).unwrap();
    assert_eq!(start, 10);
    let dated = area_def(1_000, None, Some(1_050));
    assert_eq!(
        raid_boot_start_round(&dated, 1_000, 10, 100, |_, _| 0),
        Some(60)
    );
    let too_late = area_def(1_000, None, Some(2_000));
    assert_eq!(
        raid_boot_start_round(&too_late, 1_000, 10, 100, |_, _| 0),
        None
    );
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
