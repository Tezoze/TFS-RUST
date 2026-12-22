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

/// Puts an `AVOID` object that is no field (a chair, or a trapdoor when not `moveable`) on `pos`.
fn put_avoid_item(world: &mut GameWorld, pos: Position, moveable: bool) {
    use tfs_rust_common::ItemTypeId;
    use tfs_rust_content::otb::ItemType;

    let id = ItemTypeId(9000 + u16::from(moveable));
    std::sync::Arc::make_mut(&mut world.items_db).items.insert(
        id,
        ItemType {
            server_id: id.get(),
            flags: 1 << 2, // FLAG_BLOCK_PATHFIND, `Avoid` in objects.srv
            moveable_override: Some(moveable),
            ..ItemType::default()
        },
    );
    let item = world.items.insert(crate::item::Item::new_single(id));
    let tile = world.map.get_tile_mut(pos).unwrap();
    tile.body_mut().down_items_mut().push(item);
}

fn around(center: Position) -> impl Iterator<Item = Position> {
    (-1..=1).flat_map(move |dx: i16| {
        (-1..=1).map(move |dy: i16| {
            Position::new(
                center.x.wrapping_add_signed(dx),
                center.y.wrapping_add_signed(dy),
                center.z,
            )
        })
    })
}

/// `SearchFreeField` (`info.cc:775-778`) refuses every `AVOID` object, not only fields.
#[test]
fn a_chair_or_trapdoor_is_no_free_field() {
    let center = Position::new(50, 50, 7);
    let east = Some(Position::new(51, 50, 7));
    for moveable in [true, false] {
        let mut world = world_with_floor(center);
        put_avoid_item(&mut world, center, moveable);
        assert_eq!(world.search_free_field(center, 1), east);
        assert_eq!(world.search_login_field_772(center, 1, true), east);
    }
}

/// `LoginPossible` (`info.cc:848-854`) when nothing is free: a player may appear on either, a
/// monster on a chair but not on a trapdoor.
#[test]
fn only_a_player_appears_on_a_trapdoor() {
    let center = Position::new(50, 50, 7);
    for (moveable, player, found) in [
        (true, true, Some(center)),
        (true, false, Some(center)),
        (false, true, Some(center)),
        (false, false, None),
    ] {
        let mut world = world_with_floor(center);
        for pos in around(center) {
            put_avoid_item(&mut world, pos, moveable);
        }
        assert_eq!(
            world.search_login_field_772(center, 1, player),
            found,
            "moveable {moveable}, player {player}"
        );
    }
}

/// `SearchSummonField` (`info.cc:1134`): `!CoordinateFlag(AVOID)`.
#[test]
fn a_summon_does_not_appear_on_a_chair_or_trapdoor() {
    let center = Position::new(50, 50, 7);
    let free = Position::new(49, 51, 7);
    for moveable in [true, false] {
        let mut world = world_with_floor(center);
        for pos in around(center).filter(|&p| p != free) {
            put_avoid_item(&mut world, pos, moveable);
        }
        for _ in 0..20 {
            assert_eq!(world.search_summon_field(center, 1), Some(free));
        }
    }
}
