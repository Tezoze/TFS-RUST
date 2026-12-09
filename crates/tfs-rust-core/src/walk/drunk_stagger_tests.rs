//! Drunk stagger draws from the glibc stream and maps `rand() % 4` to east, west, south,
//! north (original binary `TCreature::Go`; fusion32 maps it north, east, south, west).

use super::try_drunk_walk_direction;
use crate::sim_glibc_rand::GlibcRngState;
use crate::test_support::{minimal_world, test_player};
use tfs_rust_common::Position;
use tfs_rust_common::enums::Direction;

/// The direction the binary picks for a stream seeded with `seed` at drunk level `level`.
fn expected(seed: u32, level: u32) -> Option<Direction> {
    let rng = GlibcRngState::seed(seed);
    if rng.rand_mod(7 - level) != 0 {
        return None;
    }
    Some(match rng.rand_mod(4) {
        0 => Direction::East,
        1 => Direction::West,
        2 => Direction::South,
        _ => Direction::North,
    })
}

#[test]
fn drunk_stagger_follows_the_binary_direction_order() {
    let mut player = test_player("Drunk", Position::new(100, 100, 7));
    player.base.drunkenness = 6;
    let mut seen = std::collections::HashSet::new();
    for seed in 1..200u32 {
        let mut world = minimal_world();
        world.seed_parity_rng(seed);
        let got = try_drunk_walk_direction(&world, &player.base);
        assert_eq!(got, expected(seed, 6), "seed {seed}");
        seen.insert(format!("{got:?}"));
    }
    // Level 6 always staggers (`rand() % 1 == 0`), and every direction shows up.
    assert_eq!(seen.len(), 4, "{seen:?}");
}

#[test]
fn sober_player_never_staggers() {
    let player = test_player("Sober", Position::new(100, 100, 7));
    let mut world = minimal_world();
    world.seed_parity_rng(7);
    assert_eq!(try_drunk_walk_direction(&world, &player.base), None);
}
