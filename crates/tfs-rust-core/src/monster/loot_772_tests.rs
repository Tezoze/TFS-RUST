use crate::game_world::GameWorld;
use crate::test_support::minimal_world;

/// How many of the 1000 draws drop an entry.
fn hits(world: &GameWorld, probability: i32, rate: f64) -> usize {
    (0..1000)
        .filter(|&draw| world.loot_entry_drops(draw, probability, rate))
        .count()
}

/// Rate 1 is the rule of the original, `random(0, 999) > Probability` skips, and it takes no
/// draw of its own.
#[test]
fn rate_one_is_the_original_rule() {
    let mut world = minimal_world();
    world.seed_parity_rng(7);
    let next = world.parity_random(0, 999);
    world.seed_parity_rng(7);
    for probability in [0, 1, 500, 999, 1000] {
        for draw in 0..1000 {
            assert_eq!(
                world.loot_entry_drops(draw, probability, 1.0),
                draw <= probability
            );
        }
    }
    assert_eq!(world.parity_random(0, 999), next);
}

#[test]
fn a_rate_multiplies_the_chance() {
    let world = minimal_world();
    assert_eq!(hits(&world, 99, 2.0), 200);
    assert_eq!(hits(&world, 99, 0.5), 50);
    assert_eq!(hits(&world, 600, 2.0), 1000);
    assert_eq!(hits(&world, 999, 0.0), 0);
}

/// One in 1000 at rate 1.5: the second value drops half of the time.
#[test]
fn a_rare_entry_gets_the_whole_rate() {
    let world = minimal_world();
    let dropped = (0..4000)
        .filter(|_| world.loot_entry_drops(1, 0, 1.5))
        .count();
    assert!((1800..2200).contains(&dropped), "{dropped}");
    assert!(world.loot_entry_drops(0, 0, 1.5));
    assert!(!world.loot_entry_drops(2, 0, 1.5));
}
