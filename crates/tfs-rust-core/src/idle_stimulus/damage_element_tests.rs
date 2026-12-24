//! 8.1 element modifiers and ice / holy / death immunities on monsters.

use super::scale_element_damage;
use crate::combat::{CombatDamage, CombatParams};
use crate::creature::MonsterAiConfig;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::test_support::{insert_monster_with_config, minimal_world};
use tfs_rust_common::Position;
use tfs_rust_common::enums::CombatType;
use tfs_rust_content::monsters::ElementModifiers;

fn world(elements_on: bool) -> GameWorld {
    let mut world = minimal_world();
    world.mechanics.profile.monster_element_modifiers = elements_on;
    world
}

fn hit(world: &mut GameWorld, target: CreatureId, combat: CombatType, amount: i32) -> i32 {
    let before = world.creatures.get(target).map_or(0, |k| k.base().health);
    let dealt = world.combat_execute_with_stimulus(
        None,
        target,
        &CombatDamage {
            primary: (combat, -amount),
            secondary: (combat, 0),
        },
        &CombatParams::default(),
    );
    let hp = world.creatures.get(target).map_or(0, |k| k.base().health);
    assert_eq!(before - hp, dealt, "returned damage is the hp lost");
    dealt
}

fn monster(world: &mut GameWorld, cfg: MonsterAiConfig) -> CreatureId {
    insert_monster_with_config(world, "Element", Position::new(100, 100, 7), 100, cfg)
}

fn ice_monster(ice: u16) -> MonsterAiConfig {
    MonsterAiConfig {
        elements: ElementModifiers {
            ice,
            ..ElementModifiers::default()
        },
        ..MonsterAiConfig::default()
    }
}

#[test]
fn scale_rounds_the_magnitude_up_and_leaves_heals() {
    assert_eq!(scale_element_damage(-50, 110), -55);
    assert_eq!(scale_element_damage(-50, 80), -40);
    assert_eq!(scale_element_damage(-7, 80), -6); // 5.6 -> 6
    assert_eq!(scale_element_damage(-7, 100), -7);
    assert_eq!(scale_element_damage(-7, 0), 0);
    assert_eq!(scale_element_damage(30, 50), 30);
    assert_eq!(scale_element_damage(0, 150), 0);
}

#[test]
fn ice_weakness_adds_damage() {
    let mut w = world(true);
    let m = monster(&mut w, ice_monster(110));
    assert_eq!(hit(&mut w, m, CombatType::Ice, 50), 55);
}

#[test]
fn ice_resistance_reduces_damage_and_other_elements_stay() {
    let mut w = world(true);
    let m = monster(&mut w, ice_monster(80));
    assert_eq!(hit(&mut w, m, CombatType::Ice, 50), 40);
    assert_eq!(hit(&mut w, m, CombatType::Fire, 30), 30);
}

#[test]
fn ice_immunity_blocks_the_hit() {
    let mut w = world(true);
    let flag = MonsterAiConfig {
        immunity_ice: true,
        ..MonsterAiConfig::default()
    };
    let m = monster(&mut w, flag);
    assert_eq!(hit(&mut w, m, CombatType::Ice, 50), 0);
    assert_eq!(hit(&mut w, m, CombatType::Holy, 10), 10);

    // 0% is an immunity as well.
    let zero = monster(&mut w, ice_monster(0));
    assert_eq!(hit(&mut w, zero, CombatType::Ice, 50), 0);
}

#[test]
fn holy_and_death_immunities() {
    let mut w = world(true);
    let cfg = MonsterAiConfig {
        immunity_holy: true,
        immunity_death: true,
        ..MonsterAiConfig::default()
    };
    let m = monster(&mut w, cfg);
    assert_eq!(hit(&mut w, m, CombatType::Holy, 20), 0);
    assert_eq!(hit(&mut w, m, CombatType::Death, 20), 0);
    assert_eq!(hit(&mut w, m, CombatType::Ice, 20), 20);
}

#[test]
fn before_8_1_the_modifiers_do_not_apply() {
    let mut w = world(false);
    let m = monster(&mut w, ice_monster(110));
    assert_eq!(hit(&mut w, m, CombatType::Ice, 50), 50);
    let cfg = MonsterAiConfig {
        immunity_ice: true,
        ..MonsterAiConfig::default()
    };
    let m = monster(&mut w, cfg);
    assert_eq!(hit(&mut w, m, CombatType::Ice, 20), 20);
}

#[test]
fn a_7_72_monster_takes_the_same_damage_on_8_60() {
    // No `elements`, no 8.1 immunities: the profile gate changes nothing.
    for on in [false, true] {
        let mut w = world(on);
        let m = monster(&mut w, MonsterAiConfig::default());
        assert_eq!(hit(&mut w, m, CombatType::Ice, 20), 20);
        assert_eq!(hit(&mut w, m, CombatType::Earth, 20), 20);
        assert_eq!(hit(&mut w, m, CombatType::Death, 20), 20);
    }
}

#[test]
fn profiles_gate_the_modifiers_on_8_1() {
    use crate::formulas::MechanicsProfile;
    use tfs_rust_common::ProtocolVersion;
    assert!(!MechanicsProfile::for_version(ProtocolVersion::V772).monster_element_modifiers);
    assert!(!MechanicsProfile::for_version(ProtocolVersion::V800).monster_element_modifiers);
    assert!(MechanicsProfile::for_version(ProtocolVersion::V860).monster_element_modifiers);
}

/// 8.1 (`Updates/8.10` rev 282785): "Poison became a part of the new Earth element". The
/// poison a field, rune or creature arms still ticks (`Poisoned` rev 230939, `Poison Field`
/// rev 307074), and each tick is earth damage, so an earth-resistant creature takes less
/// from it on 8.60. Before 8.1 the tick is the 7.72 poison hit.
#[test]
fn poison_ticks_are_earth_damage_from_8_1() {
    let lost = |elements_on: bool| {
        let mut w = world(elements_on);
        let cfg = MonsterAiConfig {
            elements: ElementModifiers {
                earth: 50,
                ..ElementModifiers::default()
            },
            ..MonsterAiConfig::default()
        };
        let m =
            insert_monster_with_config(&mut w, "Element", Position::new(100, 100, 7), 1000, cfg);
        // A poison field's 100-point pool (items.ron 2121 `field.cycles`).
        w.combat_execute_with_stimulus(
            None,
            m,
            &CombatDamage {
                primary: (CombatType::PoisonPeriodic, -100),
                secondary: (CombatType::Physical, 0),
            },
            &CombatParams::default(),
        );
        for _ in 0..1000 {
            w.process_skills();
        }
        1000 - w.creatures.get(m).map_or(0, |k| k.base().health)
    };
    let (before, after) = (lost(false), lost(true));
    assert!(before >= 90, "the 7.72 poison ran: {before}");
    assert!(after < before && after * 2 >= before, "{after} of {before}");
}
