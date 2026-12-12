use std::collections::HashMap;

use tfs_rust_common::{ConnId, Position};
use tfs_rust_content::groups::Group;

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
    insert_spectator_player, test_player,
};

const GM_GROUP: u16 = 6;

/// A gamemaster with the rights `CTalk` needs for modes 13/15, plus two players far away.
fn world_with_gm() -> (GameWorld, CreatureId) {
    let mut world = beat_driven_test_world();
    let groups = std::sync::Arc::make_mut(&mut world.groups);
    groups.groups.insert(
        GM_GROUP,
        Group {
            id: GM_GROUP,
            name: "gamemaster".into(),
            access: true,
            max_depot_items: 0,
            max_vip_entries: 0,
            flags: HashMap::from([
                ("canbroadcast".to_string(), true),
                ("cantalkredprivate".to_string(), true),
            ]),
        },
    );
    let gm_pos = Position::new(100, 100, 7);
    let far = Position::new(200, 200, 7);
    ensure_walkable_tile(&mut world.map, gm_pos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, far, TEST_SYNTHETIC_GROUND_WP);
    let mut gm = test_player("Gm", gm_pos);
    gm.group_id = GM_GROUP;
    let gm = insert_spectator_player(&mut world, ConnId(1), gm);
    insert_spectator_player(&mut world, ConnId(2), test_player("Alice", far));
    insert_spectator_player(&mut world, ConnId(3), test_player("Bob", far));
    world.sessions.outgoing.clear();
    (world, gm)
}

/// `true` when `conn` got a 772 text message (`0xB4`) of `mode` carrying `text`.
fn got_message(world: &GameWorld, conn: ConnId, mode: u8, text: &str) -> bool {
    world.sessions.outgoing.get(&conn).is_some_and(|pkts| {
        pkts.iter().any(|p| {
            p.len() >= 4
                && p[0] == 0xB4
                && p[1] == mode
                && p[4..].windows(text.len()).any(|w| w == text.as_bytes())
        })
    })
}

/// `operate.cc:2416-2425`: every live connection gets `TALK_ADMIN_MESSAGE`.
#[test]
fn anonymous_broadcast_reaches_every_player_as_admin_message() {
    let (mut world, gm) = world_with_gm();
    world.player_say(ConnId(1), gm, 13, 0, "", "server save soon");
    for conn in [ConnId(1), ConnId(2), ConnId(3)] {
        assert!(
            got_message(&world, conn, 18, "server save soon"),
            "{conn:?} must get the admin message"
        );
    }
}

/// `operate.cc:2287-2337`: admin message to the receiver, "Message sent to" to the sender.
#[test]
fn anonymous_message_reaches_receiver_and_confirms_to_sender() {
    let (mut world, gm) = world_with_gm();
    world.player_say(ConnId(1), gm, 15, 0, "alice", "behave");
    assert!(got_message(&world, ConnId(2), 18, "behave"));
    assert!(!got_message(&world, ConnId(3), 18, "behave"));
    assert!(got_message(&world, ConnId(1), 23, "Message sent to Alice."));
}

/// `IdentifyPlayer` failure throws PLAYERNOTONLINE; nothing is delivered.
#[test]
fn anonymous_message_to_offline_player_reports_not_online() {
    let (mut world, gm) = world_with_gm();
    world.player_say(ConnId(1), gm, 15, 0, "Nobody", "hello");
    assert!(got_message(
        &world,
        ConnId(1),
        23,
        "A player with this name is not online."
    ));
    assert!(!got_message(&world, ConnId(2), 18, "hello"));
}
