use super::*;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
    minimal_world, test_player,
};

fn world_with_floor(center: Position) -> GameWorld {
    let mut world = beat_driven_test_world();
    for dy in -1..=1i32 {
        for dx in -1..=1i32 {
            let pos = Position::new(
                (i32::from(center.x) + dx) as u16,
                (i32::from(center.y) + dy) as u16,
                center.z,
            );
            ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        }
    }
    world
}

#[test]
fn login_spiral_skips_an_occupied_field_east_first() {
    let center = Position::new(50, 50, 7);
    let mut world = world_with_floor(center);
    let first = insert_player(&mut world, test_player("first", center));
    world.map.register_creature_at(center, first);
    // `SearchFreeField` starts at the centre, then goes east (`info.cc:806-812`).
    assert_eq!(
        world.search_login_field_772(center, 1, true),
        Some(Position::new(51, 50, 7))
    );
}

#[test]
fn login_on_a_free_field_stays_put() {
    let center = Position::new(50, 50, 7);
    let world = world_with_floor(center);
    assert_eq!(world.search_login_field_772(center, 1, true), Some(center));
}

#[test]
fn login_falls_back_to_the_temple_when_no_field_is_free() {
    let world = minimal_world();
    let login = Position::new(50, 50, 7);
    let temple = Position::new(10, 10, 7);
    assert_eq!(
        world.set_on_map_field_772(login, Some(temple), true),
        Some(temple)
    );
}
