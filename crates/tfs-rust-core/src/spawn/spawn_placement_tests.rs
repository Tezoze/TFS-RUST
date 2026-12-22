use super::*;
use tfs_rust_common::ItemTypeId;

#[test]
fn classic772_first_slot_min_radius_one() {
    assert_eq!(classic772_signed_search_distance(50, 0), 1);
    assert_eq!(classic772_signed_search_distance(10, 0), 1);
    assert_eq!(classic772_signed_search_distance(1, 0), 1);
}

#[test]
fn classic772_later_slots_extended_negative() {
    assert_eq!(classic772_signed_search_distance(50, 1), -10);
    assert_eq!(classic772_signed_search_distance(3, 2), -3);
}

/// Surface viewer one floor up still `CanSeeFloor` the home (`crnonpl.cc:1445`).
#[test]
fn player_one_floor_up_suppresses_spawn() {
    use crate::test_world::support::{
        beat_driven_test_world, ensure_walkable_tile, insert_player, test_player,
    };

    let mut world = beat_driven_test_world();
    let home = Position::new(100, 100, 7);
    let viewer = Position::new(100, 100, 6);
    ensure_walkable_tile(&mut world.map, home, ItemTypeId(150));
    ensure_walkable_tile(&mut world.map, viewer, ItemTypeId(150));
    let cid = insert_player(&mut world, test_player("Above", viewer));
    // Placed players are in the sector index like in production (login places them).
    world.map.register_creature_role_at(viewer, cid, true);
    let shrunk = shrink_spawn_radius_near_players(&world, home, 10);
    assert!(
        shrunk < 0,
        "player on home XY one floor up shrinks radius below 0, got {shrunk}"
    );
}

/// Underground (`z=11`) cannot `CanSeeFloor` surface 7.
#[test]
fn player_underground_does_not_suppress_surface_home() {
    use crate::test_world::support::{
        beat_driven_test_world, ensure_walkable_tile, insert_player, test_player,
    };

    let mut world = beat_driven_test_world();
    let home = Position::new(100, 100, 7);
    let viewer = Position::new(100, 100, 11);
    ensure_walkable_tile(&mut world.map, home, ItemTypeId(150));
    ensure_walkable_tile(&mut world.map, viewer, ItemTypeId(150));
    insert_player(&mut world, test_player("Below", viewer));
    assert_eq!(shrink_spawn_radius_near_players(&world, home, 10), 10);
}

#[test]
fn search_spawn_field_minimize_picks_closest() {
    let center = Position::new(10, 10, 7);
    let mut walkable = std::collections::HashSet::new();
    walkable.insert((10, 10));
    walkable.insert((11, 10));
    walkable.insert((15, 15));

    let pos = search_spawn_field(
        &mut Vec::new(),
        2,
        center,
        |p| {
            let key = (p.x, p.y);
            let ok = walkable.contains(&key);
            SpawnTileProbe {
                login_possible: ok,
                login_clean: ok,
                expansion_ok: ok,
            }
        },
        || 0,
    );
    assert_eq!(pos, Some(Position::new(10, 10, 7)));
}

#[test]
fn search_spawn_field_extended_reaches_outer_ring() {
    let center = Position::new(10, 10, 7);
    let far = Position::new(13, 10, 7);

    let pos = search_spawn_field(
        &mut Vec::new(),
        -3,
        center,
        |p| {
            let ok = p == far;
            SpawnTileProbe {
                login_possible: ok,
                login_clean: ok,
                expansion_ok: true,
            }
        },
        || 0,
    );
    assert_eq!(pos, Some(far));
}

#[test]
fn search_spawn_field_reuses_phase_buffer_across_radii() {
    let center = Position::new(10, 10, 7);
    let far = Position::new(14, 10, 7);
    let wide = search_spawn_field(
        &mut Vec::new(),
        -4,
        center,
        |p| {
            let ok = p == far;
            SpawnTileProbe {
                login_possible: ok,
                login_clean: ok,
                expansion_ok: true,
            }
        },
        || 0,
    );
    assert_eq!(wide, Some(far));
    let near = search_spawn_field(
        &mut Vec::new(),
        1,
        center,
        |p| {
            let ok = p == center;
            SpawnTileProbe {
                login_possible: ok,
                login_clean: ok,
                expansion_ok: ok,
            }
        },
        || 0,
    );
    assert_eq!(near, Some(center));
}

#[test]
fn search_login_field_east_first_when_center_blocked() {
    let center = Position::new(10, 10, 7);
    let east = Position::new(11, 10, 7);
    let mut blocked = std::collections::HashSet::new();
    blocked.insert((10, 10));

    let pos = search_login_field(center, 1, |p| !blocked.contains(&(p.x, p.y)));
    assert_eq!(pos, Some(east));
}

/// Respawn used to pass `forced=true` so `login_possible = forced || …` accepted walls.
/// 772 `SearchSpawnField` rejects UNPASS+UNMOVE (`info.cc:962–965`).
#[test]
fn probe_rejects_immovable_unpass_wall() {
    use crate::item::Item;
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
    };
    use std::sync::Arc;
    use tfs_rust_content::otb::ItemType;

    const WALL: ItemTypeId = ItemTypeId(9001);
    let mut world = beat_driven_test_world();
    Arc::make_mut(&mut world.items_db).items.insert(
        WALL,
        ItemType {
            server_id: WALL.get(),
            block_solid_override: Some(true),
            moveable_override: Some(false),
            ..ItemType::default()
        },
    );

    let home = Position::new(100, 100, 7);
    let wall_pos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, home, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, wall_pos, TEST_SYNTHETIC_GROUND_WP);
    let wall_item = world.items.insert(Item::new_single(WALL));
    if let Some(tile) = world.map.get_tile_mut(wall_pos) {
        tile.body_mut().down_items_mut().push(wall_item);
    }

    let cid = insert_monster(&mut world, "Rat", home, 20);
    let wall_probe = world.probe_spawn_tile(cid, wall_pos, false, 0);
    assert!(
        !wall_probe.login_possible,
        "UNPASS+UNMOVE wall must not be a spawn login tile"
    );
    assert!(!wall_probe.expansion_ok);

    world.map.unregister_creature_at(home, cid);
    let open_probe = world.probe_spawn_tile(cid, home, false, 0);
    assert!(open_probe.login_possible);
    assert!(open_probe.expansion_ok);
    assert!(open_probe.login_clean);
}

/// `SearchSpawnField` takes any `AVOID` object (`info.cc:971-976`), not only magic fields: a trapdoor
/// is no clean square and the search does not go on past it, a chair is only not clean.
#[test]
fn probe_treats_a_trapdoor_and_a_chair_as_avoid() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
    };
    use std::sync::Arc;
    use tfs_rust_content::otb::ItemType;

    let mut world = beat_driven_test_world();
    let home = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, home, TEST_SYNTHETIC_GROUND_WP);
    let cid = insert_monster(&mut world, "Rat", home, 20);
    for (moveable, x) in [(false, 101), (true, 102)] {
        let id = ItemTypeId(9000 + x);
        Arc::make_mut(&mut world.items_db).items.insert(
            id,
            ItemType {
                server_id: id.get(),
                flags: 1 << 2, // FLAG_BLOCK_PATHFIND, `Avoid` in objects.srv
                moveable_override: Some(moveable),
                ..ItemType::default()
            },
        );
        let pos = Position::new(x, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let item = world.items.insert(crate::item::Item::new_single(id));
        let tile = world.map.get_tile_mut(pos).unwrap();
        tile.body_mut().down_items_mut().push(item);
        assert_eq!(
            world.probe_spawn_tile(cid, pos, false, 0),
            SpawnTileProbe {
                login_possible: true,
                login_clean: false,
                expansion_ok: moveable,
            }
        );
    }
}

/// Dirt walls / earth are Bank+Unpass+wp0 — OTB clears blockSolid for player cliffs, but
/// `SearchSpawnField` must still block expansion or spiders leak into adjacent sewers.
#[test]
fn probe_rejects_bank_zero_waypoint_dirt_wall_ground() {
    use crate::test_support::{TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, insert_monster};
    use crate::tile::{Tile, TileBody};
    use std::sync::Arc;
    use tfs_rust_common::enums::ZoneType;
    use tfs_rust_content::otb::ItemType;

    const DIRT_WALL: ItemTypeId = ItemTypeId(9100);
    let mut world = beat_driven_test_world();
    Arc::make_mut(&mut world.items_db).items.insert(
        DIRT_WALL,
        ItemType {
            server_id: DIRT_WALL.get(),
            group: ItemType::GROUP_GROUND,
            // Not solid, but without a terrain cost: spawn must still see Unpass.
            block_solid_override: Some(false),
            moveable_override: Some(false),
            speed: 0,
            ..ItemType::default()
        },
    );

    let open = Position::new(100, 100, 7);
    let wall = Position::new(101, 100, 7);
    crate::test_support::ensure_walkable_tile(&mut world.map, open, TEST_SYNTHETIC_GROUND_WP);
    world.map.insert_tile(
        wall,
        Tile::Normal(TileBody {
            ground: Some(DIRT_WALL),

            ground_item: None,
            stacks: None,
            flags: 0,
            zone: ZoneType::Normal,
        }),
    );

    let cid = insert_monster(&mut world, "Spider", open, 20);
    world.map.unregister_creature_at(open, cid);
    let probe = world.probe_spawn_tile(cid, wall, false, 0);
    assert!(
        !probe.login_possible && !probe.expansion_ok,
        "Bank+wp0 dirt wall must block spawn login and BFS expansion"
    );
    assert!(
        !world.items_db.is_unpassable(DIRT_WALL),
        "fixture models cleared blockSolid"
    );
    assert!(
        world.items_db.is_unpassable_for_field(DIRT_WALL),
        "field Unpass must include Bank+wp0"
    );
    assert!(
        !world.monster_move_possible_planning(cid, wall, false),
        "monsters must not plan steps onto Bank+wp0 dirt walls"
    );
    let wall_tile = world.map.get_tile(wall).expect("wall tile");
    assert_eq!(
        crate::walk::tile_query_add_creature(&world, wall_tile, cid, 0),
        Err(crate::return_value::ReturnValue::NotPossible),
        "monster queryAdd must reject cleared Bank+wp0 cliffs"
    );
}

#[test]
fn classic772_spawn_skips_wall_home_picks_neighbor() {
    use crate::item::Item;
    use crate::spawn::SpawnManager;
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
    };
    use std::sync::Arc;
    use tfs_rust_content::otb::ItemType;
    use tfs_rust_content::spawns::{SpawnEntry, SpawnZone};

    const WALL: ItemTypeId = ItemTypeId(9002);
    let mut world = beat_driven_test_world();
    Arc::make_mut(&mut world.items_db).items.insert(
        WALL,
        ItemType {
            server_id: WALL.get(),
            block_solid_override: Some(true),
            moveable_override: Some(false),
            ..ItemType::default()
        },
    );

    let home = Position::new(120, 120, 7);
    ensure_walkable_tile(&mut world.map, home, TEST_SYNTHETIC_GROUND_WP);
    for dx in -1..=1 {
        for dy in -1..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            ensure_walkable_tile(
                &mut world.map,
                Position::new(
                    (i32::from(home.x) + dx) as u16,
                    (i32::from(home.y) + dy) as u16,
                    home.z,
                ),
                TEST_SYNTHETIC_GROUND_WP,
            );
        }
    }
    let wall_item = world.items.insert(Item::new_single(WALL));
    if let Some(tile) = world.map.get_tile_mut(home) {
        tile.body_mut().down_items_mut().push(wall_item);
    }

    world.spawns = SpawnManager::from_zones(vec![SpawnZone {
        center: home,
        radius: 3,
        entries: vec![SpawnEntry::Monster {
            name: "Rat".into(),
            position: home,
            spawntime_ms: 5_000,
            direction: None,
        }],
    }]);

    let cid = insert_monster(&mut world, "Rat", home, 20);
    // `spawn_monster` places before map register — detach harness registration.
    world.map.unregister_creature_at(home, cid);

    assert!(world.place_spawn_creature(cid, 0, home, 3, true, true, false));
    let placed = world.creatures.get(cid).expect("rat").position();
    assert_ne!(placed, home, "must not stay on wall home");
    assert!(
        !world
            .map
            .get_tile(placed)
            .expect("tile")
            .body()
            .down_items()
            .iter()
            .any(|&id| world.items.get(id).is_some_and(|i| i.item_type == WALL))
    );
}

/// Occupied saved pos + occupied temple still `Create`s onto temple (`cract.cc:327-349`).
#[test]
fn login_temple_create_stacks_when_query_add_would_fail() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
        insert_player, test_player,
    };

    let mut world = beat_driven_test_world();
    let login = Position::new(130, 130, 7);
    let temple = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, temple, TEST_SYNTHETIC_GROUND_WP);
    insert_monster(&mut world, "TempleGuard", temple, 20);

    for dx in -1..=1 {
        for dy in -1..=1 {
            let pos = Position::new(
                (i32::from(login.x) + dx) as u16,
                (i32::from(login.y) + dy) as u16,
                login.z,
            );
            ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
            insert_monster(&mut world, &format!("Block{dx}{dy}"), pos, 20);
        }
    }

    let joiner = insert_player(&mut world, test_player("Joiner", login));
    let placed = world
        .place_player_on_login(joiner, login, 1)
        .expect("temple Create");
    assert_eq!(placed, temple);
    let stacked = world
        .map
        .get_tile(temple)
        .expect("temple tile")
        .body()
        .creatures()
        .to_vec();
    assert!(
        stacked.contains(&joiner),
        "joiner must stack on occupied temple"
    );
    assert!(stacked.len() >= 2);
}

#[test]
fn login_temple_create_fails_when_temple_tile_missing() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
        insert_player, test_player,
    };
    use tfs_rust_content::otbm::TownData;

    let mut world = beat_driven_test_world();
    let login = Position::new(130, 130, 7);
    for dx in -1..=1 {
        for dy in -1..=1 {
            let pos = Position::new(
                (i32::from(login.x) + dx) as u16,
                (i32::from(login.y) + dy) as u16,
                login.z,
            );
            ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
            insert_monster(&mut world, &format!("Block{dx}{dy}"), pos, 20);
        }
    }
    world.map.towns.insert(
        2,
        TownData {
            id: 2,
            name: "VoidTemple".into(),
            temple_position: Position::new(1, 1, 7),
        },
    );
    let joiner = insert_player(&mut world, test_player("Joiner", login));
    assert!(world.place_player_on_login(joiner, login, 2).is_none());
}
