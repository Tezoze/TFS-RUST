//! Pushes sent before an earlier push or a step has landed, from the packets on.
//!
//! The double push is on <https://i.imgur.com/8rj311o.gif>: two clients drag the same player from
//! the same tile, the second one to a tile two squares away. Both pushes land.

use std::collections::VecDeque;

use tfs_rust_common::enums::Direction;
use tfs_rust_common::game_packet::ThrowPayload;
use tfs_rust_common::{ConnId, GamePacket, MechanicsVersion, Position, ProtocolVersion};

use crate::formulas::MechanicsProfile;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::receiving::handle_game_packet;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
    insert_spectator_player, test_player,
};

const BEAT_MS: u64 = 50;
const BLUE: ConnId = ConnId(1);
const YELLOW: ConnId = ConnId(2);
const START: Position = at(100, 100);
const SOUTH_EAST: Position = at(101, 101);
const TWO_EAST: Position = at(102, 100);

const fn at(x: u16, y: u16) -> Position {
    Position { x, y, z: 7 }
}

struct Scene {
    world: GameWorld,
    pushed: CreatureId,
    blue: CreatureId,
}

/// The GIF: the pushed player, yellow to the east and blue to the south.
fn scene(version: MechanicsVersion) -> Scene {
    let mut world = beat_driven_test_world();
    world.mechanics.profile = MechanicsProfile::for_version(version);
    for x in 97..=105 {
        for y in 97..=105 {
            ensure_walkable_tile(&mut world.map, at(x, y), TEST_SYNTHETIC_GROUND_WP);
        }
    }
    let pushed = insert_spectator_player(&mut world, ConnId(3), test_player("Green", START));
    let blue = insert_spectator_player(&mut world, BLUE, test_player("Blue", at(100, 101)));
    insert_spectator_player(&mut world, YELLOW, test_player("Yellow", at(101, 100)));
    Scene {
        world,
        pushed,
        blue,
    }
}

impl Scene {
    fn send(&mut self, conn: ConnId, packet: GamePacket) {
        let (tx, mut rx, _ctrl) = tfs_rust_net::open_game_command_channels();
        handle_game_packet(
            &mut self.world,
            conn,
            packet,
            &mut rx,
            &tx,
            &mut VecDeque::new(),
            &mut None,
        );
    }

    fn drag(&mut self, conn: ConnId, from: Position, to: Position) {
        self.send(
            conn,
            GamePacket::Throw(ThrowPayload {
                from_pos: from,
                sprite_id: 99,
                from_stack_pos: 1,
                to_pos: to,
                count: 1,
            }),
        );
    }

    /// Runs `ms` and returns when the pushed player changed tile, counted from the call.
    fn run(&mut self, ms: u64) -> Vec<(u64, Position)> {
        let mut moves = Vec::new();
        let mut last = self.pos(self.pushed);
        for beat in 1..=ms / BEAT_MS {
            self.world.advance_beat(BEAT_MS);
            let now = self.pos(self.pushed);
            if now != last {
                moves.push((beat * BEAT_MS, now));
                last = now;
            }
        }
        moves
    }

    fn pos(&self, cid: CreatureId) -> Position {
        self.world.creatures.get(cid).expect("creature").position()
    }
}

#[test]
fn a_second_client_pushes_on_from_where_the_first_push_landed() {
    for version in [MechanicsVersion::V740, ProtocolVersion::V772.into()] {
        let mut s = scene(version);
        s.drag(BLUE, START, SOUTH_EAST);
        assert_eq!(s.run(800), [], "{version:?}: nothing before 1000 ms");
        s.drag(YELLOW, START, TWO_EAST);
        // 1000 ms after each drag.
        assert_eq!(
            s.run(2000),
            [(200, SOUTH_EAST), (1000, TWO_EAST)],
            "{version:?}"
        );
    }
}

/// <https://i.imgur.com/5yfjXoa.gif>: a player drags themselves one tile south and steps west just
/// before the push is due. It fires on time, in the middle of that step.
#[test]
fn a_step_does_not_cancel_or_delay_the_push_in_740() {
    let mut s = scene(MechanicsVersion::V740);
    s.drag(BLUE, at(100, 101), at(100, 102));
    s.run(850);
    s.send(BLUE, GamePacket::Move(Direction::West));
    s.run(100);
    assert_eq!(s.pos(s.blue), at(99, 101), "the step is taken first");
    s.run(50);
    assert_eq!(s.pos(s.blue), at(100, 102), "1000 ms after the drag");
}

#[test]
fn a_step_or_a_path_after_the_drag_cancels_the_push_since_750() {
    for (version, moves) in [
        (MechanicsVersion::V740, vec![(800, SOUTH_EAST)]),
        (ProtocolVersion::V772.into(), vec![]),
        (ProtocolVersion::V860.into(), vec![]),
    ] {
        for packet in [
            GamePacket::Move(Direction::West),
            GamePacket::AutoWalk {
                path: vec![Direction::West],
            },
        ] {
            let mut s = scene(version);
            s.drag(BLUE, START, SOUTH_EAST);
            s.run(200);
            s.send(BLUE, packet);
            assert_eq!(s.run(2000), moves, "{version:?}");
            assert_eq!(s.pos(s.blue), at(99, 101), "{version:?}");
        }
    }
}

/// The kept push is not an action of the walk: a path goes on past it.
#[test]
fn a_path_goes_on_while_the_push_lands_in_740() {
    let mut s = scene(MechanicsVersion::V740);
    s.drag(BLUE, START, SOUTH_EAST);
    s.run(900);
    // Paths come in last step first.
    s.send(
        BLUE,
        GamePacket::AutoWalk {
            path: vec![Direction::South, Direction::South, Direction::West],
        },
    );
    assert_eq!(s.run(3000), [(100, SOUTH_EAST)]);
    assert_eq!(s.pos(s.blue), at(99, 103));
}

/// A dead or gone pusher pushes nobody.
#[test]
fn the_push_is_gone_with_its_pusher_in_740() {
    let mut s = scene(MechanicsVersion::V740);
    s.drag(BLUE, START, SOUTH_EAST);
    s.send(BLUE, GamePacket::Move(Direction::West));
    s.world.creatures.remove(s.blue);
    assert_eq!(s.run(3000), []);
}

/// The pusher must still stand next to the target when the push is due.
#[test]
fn walking_out_of_reach_loses_the_push_in_740() {
    let mut s = scene(MechanicsVersion::V740);
    s.drag(BLUE, START, SOUTH_EAST);
    s.send(BLUE, GamePacket::Move(Direction::South));
    assert_eq!(s.run(3000), []);
    assert_eq!(s.pos(s.blue), at(100, 102), "the step itself is kept");
}

/// One client has one push at a time: another drag or a stop replaces the one that is waiting.
#[test]
fn a_new_drag_or_a_stop_drops_the_waiting_push_in_740() {
    let mut s = scene(MechanicsVersion::V740);
    s.drag(BLUE, START, SOUTH_EAST);
    s.send(BLUE, GamePacket::Move(Direction::West));
    s.run(500);
    s.drag(BLUE, START, at(99, 100));
    assert_eq!(s.run(3000), [(1000, at(99, 100))]);

    let mut s = scene(MechanicsVersion::V740);
    s.drag(BLUE, START, SOUTH_EAST);
    s.send(BLUE, GamePacket::Move(Direction::West));
    s.run(500);
    s.send(BLUE, GamePacket::StopAutoWalk);
    assert_eq!(s.run(3000), []);
}
