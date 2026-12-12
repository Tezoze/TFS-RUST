//! `CQuitGame` (`receiving.c:1527-1540`): an accepted quit clears the queued actions.

use tfs_rust_common::enums::Direction;
use tfs_rust_common::game_packet::GamePacket;
use tfs_rust_common::{ConnId, Position};

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, insert_spectator_player, test_player,
};
use crate::test_world::support::ensure_walkable_tile;

fn start() -> Position {
    Position::new(100, 100, 7)
}

/// A player auto-walking two steps east.
fn auto_walking_player() -> (GameWorld, ConnId, CreatureId) {
    let mut world = beat_driven_test_world();
    for x in 100..=102 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    let conn = ConnId(1);
    let pid = insert_spectator_player(&mut world, conn, test_player("Walker", start()));
    world.player_auto_walk_path(
        conn,
        pid,
        vec![Direction::East, Direction::East],
        std::time::Instant::now(),
    );
    (world, conn, pid)
}

fn send_quit(world: &mut GameWorld, conn: ConnId) -> bool {
    let (tx, mut game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
    let mut pending = super::PendingQueue::new();
    let mut immediate_logout = None;
    super::handle_game_packet(
        world,
        conn,
        GamePacket::Logout,
        &mut game_rx,
        &tx,
        &mut pending,
        &mut immediate_logout,
    );
    immediate_logout.is_some()
}

#[test]
fn accepted_quit_stops_the_auto_walk() {
    let (mut world, conn, pid) = auto_walking_player();
    assert!(send_quit(&mut world, conn), "quit accepted");
    // The first step was due at server_ms 1; the cleared queue runs nothing.
    world.move_creatures(1000);
    let base = world.creatures.get(pid).expect("body waits").base();
    assert_eq!(base.position, start(), "no step after Quit");
    assert!(base.todo.queue.is_empty() && base.walk_queue.is_empty());
}

#[test]
fn refused_quit_keeps_the_auto_walk() {
    let (mut world, conn, pid) = auto_walking_player();
    world.clock.round_nr = 100;
    if let Some(p) = world.creatures.player_mut(pid) {
        p.earliest_logout_round = 160;
    }
    assert!(!send_quit(&mut world, conn), "combat lock refuses the quit");
    world.move_creatures(1);
    assert_eq!(
        world.creatures.get(pid).map(|k| k.position()),
        Some(Position::new(101, 100, 7)),
        "a refused quit returns before ToDoClear"
    );
}
