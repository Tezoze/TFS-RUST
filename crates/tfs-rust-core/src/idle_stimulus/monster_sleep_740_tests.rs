//! 7.4: monsters sleep unless a player is on their own floor (docs/740.md).

use tfs_rust_common::Position;

use crate::creature::MonsterState;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
    insert_player, test_player,
};

/// A monster on `monster_z` and a player two squares away on `player_z`.
fn world_with(rule: bool, monster_z: u8, player_z: u8) -> (GameWorld, CreatureId, CreatureId) {
    let mut world = beat_driven_test_world();
    world.mechanics.profile.monsters_wake_on_own_floor_only = rule;
    let mpos = Position::new(100, 100, monster_z);
    let ppos = Position::new(102, 100, player_z);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    world.map.register_creature_at(mpos, monster);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    (world, monster, player)
}

fn asleep(world: &GameWorld, monster: CreatureId) -> bool {
    world.creatures.monster(monster).unwrap().state == MonsterState::Sleeping
}

/// Whether an awake monster falls asleep at its next `IdleStimulus`.
fn falls_asleep(rule: bool, monster_z: u8, player_z: u8) -> bool {
    let (mut world, monster, _) = world_with(rule, monster_z, player_z);
    let m = world.creatures.monster_mut(monster).unwrap();
    m.is_idle = false;
    m.state = MonsterState::Idle;
    m.base.next_wakeup = None;
    world.monster_idle_stimulus(monster);
    asleep(&world, monster)
}

/// Whether a sleeping monster wakes when the player takes a step.
fn wakes(rule: bool, monster_z: u8, player_z: u8) -> bool {
    wakes_when_player_comes_from(rule, monster_z, player_z, player_z, 1)
}

/// The same for a player who comes from `dx` squares east on floor `from_z`.
fn wakes_when_player_comes_from(
    rule: bool,
    monster_z: u8,
    player_z: u8,
    from_z: u8,
    dx: u16,
) -> bool {
    let (mut world, monster, player) = sleeping_world(rule, monster_z, player_z);
    let to = world.creatures.get(player).unwrap().position();
    let from = Position::new(to.x + dx, to.y, from_z);
    world.monster_on_creature_move(monster, player, from, to);
    !asleep(&world, monster)
}

fn sleeping_world(rule: bool, monster_z: u8, player_z: u8) -> (GameWorld, CreatureId, CreatureId) {
    let (mut world, monster, player) = world_with(rule, monster_z, player_z);
    let m = world.creatures.monster_mut(monster).unwrap();
    m.is_idle = true;
    m.state = MonsterState::Sleeping;
    (world, monster, player)
}

/// Upstairs, downstairs and two floors apart underground.
const OTHER_FLOORS: [(u8, u8); 4] = [(7, 6), (6, 7), (9, 8), (9, 11)];

#[test]
fn a_7_4_monster_sleeps_while_the_player_is_on_another_floor() {
    for (monster_z, player_z) in OTHER_FLOORS {
        assert!(
            falls_asleep(true, monster_z, player_z),
            "{monster_z} {player_z}"
        );
        assert!(!wakes(true, monster_z, player_z), "{monster_z} {player_z}");
    }
    for z in [7, 9] {
        assert!(!falls_asleep(true, z, z));
        assert!(wakes(true, z, z));
    }
}

#[test]
fn a_7_72_monster_is_awake_while_the_player_is_on_another_floor() {
    for (monster_z, player_z) in OTHER_FLOORS {
        assert!(
            !falls_asleep(false, monster_z, player_z),
            "{monster_z} {player_z}"
        );
        assert!(wakes(false, monster_z, player_z), "{monster_z} {player_z}");
    }
}

/// Coming into view or logging in upstairs does not wake it either; coming down the stairs does.
#[test]
fn a_7_4_monster_notices_a_player_only_on_its_floor() {
    assert!(!wakes_when_player_comes_from(true, 7, 6, 6, 30));
    assert!(wakes_when_player_comes_from(true, 7, 7, 6, 1));
    for (rule, player_z, awake) in [(true, 6, false), (true, 7, true), (false, 6, true)] {
        let (mut world, monster, player) = sleeping_world(rule, 7, player_z);
        let pos = world.creatures.get(player).unwrap().position();
        world.monster_notify_creature_enter_viewport(player, pos);
        assert_eq!(!asleep(&world, monster), awake, "{rule} {player_z}");
    }
}
