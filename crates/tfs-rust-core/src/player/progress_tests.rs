use super::*;
use crate::config::ConfigManager;
use crate::test_support::{insert_player, minimal_world, test_player};
use tfs_rust_common::Position;

fn world_at(config: &str) -> (GameWorld, CreatureId) {
    let mut world = minimal_world();
    world.config = std::rc::Rc::new(ConfigManager::from_source(config, "test").expect("config"));
    let cid = insert_player(&mut world, test_player("Hero", Position::new(100, 100, 7)));
    (world, cid)
}

fn tries(world: &mut GameWorld, cid: CreatureId, times: usize) -> Vec<u64> {
    (0..times)
        .map(|_| world.natural_skill_tries(cid, SkillNr::Sword))
        .collect()
}

#[test]
fn a_rate_of_one_is_one_try() {
    let (mut world, cid) = world_at("");
    assert_eq!(tries(&mut world, cid, 3), [1, 1, 1]);
}

#[test]
fn a_fraction_is_carried_to_the_next_try() {
    let (mut world, cid) = world_at("rateSkill = 1.5");
    assert_eq!(tries(&mut world, cid, 4), [1, 2, 1, 2]);
    let (mut world, cid) = world_at("rateSkill = 0.1");
    assert_eq!(tries(&mut world, cid, 100).iter().sum::<u64>(), 10);
    let (mut world, cid) = world_at("rateSkill = 0");
    assert_eq!(tries(&mut world, cid, 3), [0, 0, 0]);
}

#[test]
fn each_skill_keeps_its_own_fraction() {
    let (mut world, cid) = world_at("rateSkill = 1.5\nrateMagic = 2.5");
    assert_eq!(tries(&mut world, cid, 1), [1]);
    assert_eq!(world.natural_skill_tries(cid, SkillNr::Shielding), 1);
    assert_eq!(world.natural_magic_tries(cid, 5), 12);
    assert_eq!(world.natural_magic_tries(cid, 5), 13);
    assert_eq!(tries(&mut world, cid, 1), [2]);
}
