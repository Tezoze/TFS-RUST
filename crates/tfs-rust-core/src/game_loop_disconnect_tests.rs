//! `PlayerDisconnect.stop_fight` — socket drop vs `CL_CMD_LOGOUT`.
//! C++ reference: `connections.cc:37` `Logout(0, false)`; `crmain.cc:414` `StartLogout`.

use std::collections::{HashMap, VecDeque};

use crate::login::LoginIngest;

use tfs_rust_common::game_packet::GamePacket;
use tfs_rust_common::{ConnId, Position};

use crate::creature::CreatureKind;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, insert_monster, insert_player, test_player,
};
use crate::test_world::support::ensure_walkable_tile;

use super::{drain_output_shed, flush_pending_outgoing, handle_player_disconnect};

fn combat_locked_attacker() -> (
    crate::game_world::GameWorld,
    ConnId,
    crate::ids::CreatureId,
    crate::ids::CreatureId,
) {
    let mut world = beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    let mpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    let pid = insert_player(&mut world, test_player("Hero", ppos));
    let mon = insert_monster(&mut world, "Rat", mpos, 100);
    world.map.register_creature_at(ppos, pid);
    world.map.register_creature_at(mpos, mon);
    let conn = ConnId(1);
    world.register_conn_mapping(conn, pid);
    world.round_nr = 100;
    if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(pid) {
        p.base.attack_target = Some(mon);
        p.earliest_logout_round = 160;
    }
    (world, conn, pid, mon)
}

#[tokio::test(flavor = "current_thread")]
async fn socket_drop_keeps_attack_for_60_rounds() {
    let (mut world, conn, pid, mon) = combat_locked_attacker();
    let mut pending_login = LoginIngest::new();
    let mut sinks = HashMap::new();
    handle_player_disconnect(
        &mut world,
        &mut pending_login,
        conn,
        false,
        &mut sinks,
        &None,
    );
    let base = world
        .creatures
        .get(pid)
        .expect("combat-locked body stays")
        .base();
    assert_eq!(base.attack_target, Some(mon), "socket drop StopFight=false");
    assert_eq!(base.latest_attack_round, 160);
}

#[tokio::test(flavor = "current_thread")]
async fn logout_packet_clears_attack_now() {
    let (mut world, conn, pid, _mon) = combat_locked_attacker();
    let mut pending_login = LoginIngest::new();
    let mut sinks = HashMap::new();
    handle_player_disconnect(
        &mut world,
        &mut pending_login,
        conn,
        true,
        &mut sinks,
        &None,
    );
    let base = world
        .creatures
        .get(pid)
        .expect("combat-locked body stays")
        .base();
    assert!(
        base.attack_target.is_none(),
        "CL_CMD_LOGOUT StopFight=true clears dest now"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn logout_packet_enqueues_stop_fight_true() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let pid = insert_player(&mut world, test_player("Quit", pos));
    world.map.register_creature_at(pos, pid);
    let conn = ConnId(1);
    world.register_conn_mapping(conn, pid);

    let (tx, mut game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
    let mut pending = VecDeque::new();
    let mut immediate_logout = None;
    super::handle_game_packet(
        &mut world,
        conn,
        GamePacket::Logout,
        &mut game_rx,
        &tx,
        &mut pending,
        &mut immediate_logout,
    );
    assert!(
        world.logout_at_round.get(&conn).is_none(),
        "quit must not wait a round"
    );
    let logout = immediate_logout.expect("same-call logout");
    assert!(logout.stop_fight);
    let mut pending_login = LoginIngest::new();
    let mut sinks = HashMap::new();
    handle_player_disconnect(
        &mut world,
        &mut pending_login,
        conn,
        logout.stop_fight,
        &mut sinks,
        &None,
    );
    assert!(
        world.creatures.contains_key(pid),
        "the body waits for ProcessCreatures (`crmain.cc:1113-1125`)"
    );
    world.pending_outgoing.clear();
    world.process_creatures();
    assert!(
        !world.creatures.contains_key(pid),
        "ProcessCreatures deletes the logged-out body"
    );
    let _ = pending;
}

/// 8.0 quit closes in this call (`800src/protocolgame.cpp` `logout`), not next round.
#[tokio::test(flavor = "current_thread")]
async fn logout_packet_on_800_closes_in_the_same_call() {
    let mut world = beat_driven_test_world();
    world.codec = tfs_rust_net::Codec::from_version(tfs_rust_common::ProtocolVersion::V800)
        .expect("800 codec");
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let pid = insert_player(&mut world, test_player("Quit8", pos));
    world.map.register_creature_at(pos, pid);
    let conn = ConnId(2);
    world.register_conn_mapping(conn, pid);

    let (tx, mut game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
    let mut pending = VecDeque::new();
    let mut immediate_logout = None;
    super::handle_game_packet(
        &mut world,
        conn,
        GamePacket::Logout,
        &mut game_rx,
        &tx,
        &mut pending,
        &mut immediate_logout,
    );
    assert!(
        world.logout_at_round.get(&conn).is_none(),
        "8.0 must not wait a round"
    );
    assert!(immediate_logout.is_some());
    let mut pending_login = LoginIngest::new();
    let mut sinks = HashMap::new();
    let logout = immediate_logout.expect("same-call logout");
    handle_player_disconnect(
        &mut world,
        &mut pending_login,
        conn,
        logout.stop_fight,
        &mut sinks,
        &None,
    );
    assert!(
        world.creatures.contains_key(pid),
        "the body waits for ProcessCreatures on 8.0 too"
    );
    world.process_creatures();
    assert!(
        !world.creatures.contains_key(pid),
        "ProcessCreatures deletes the logged-out body"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn death_ok_during_linger_leaves_body_for_destructor() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let pid = insert_player(&mut world, test_player("Dying", pos));
    world.map.register_creature_at(pos, pid);
    let conn = ConnId(1);
    world.register_conn_mapping(conn, pid);
    world.mark_dead(pid);
    assert!(
        world.creatures.contains_key(pid),
        "body lingers until ProcessCreatures"
    );

    let mut pending_login = LoginIngest::new();
    let mut sinks = HashMap::new();
    handle_player_disconnect(
        &mut world,
        &mut pending_login,
        conn,
        true,
        &mut sinks,
        &None,
    );
    assert!(
        world.creatures.contains_key(pid),
        "death-screen OK / TCP drop must not remove_creature"
    );
    assert!(
        world.conn_to_creature.get(&conn).is_none(),
        "TCP mapping is gone"
    );
    assert!(!world.dead_connections.contains(&conn));

    world.process_creatures();
    assert!(
        !world.creatures.contains_key(pid),
        "ProcessCreatures destructor still runs after linger disconnect"
    );
    assert!(
        world
            .map
            .get_tile(pos)
            .is_some_and(|t| !t.body().down_items().is_empty()),
        "corpse/pool must land — destructor not skipped"
    );
}

/// Closed writer + no sink must not leave an immortal `pending_outgoing` batch
/// (`20260920T090253Z` ~71 orphans re-taken every beat).
#[test]
fn disconnect_without_sink_drops_pending_outgoing() {
    let mut world = beat_driven_test_world();
    let conn = ConnId(9);
    world
        .pending_outgoing
        .insert(conn, vec![vec![0x0A].into(), vec![0x64; 8].into()]);
    let mut pending_login = LoginIngest::new();
    let mut sinks = HashMap::new();
    handle_player_disconnect(
        &mut world,
        &mut pending_login,
        conn,
        false,
        &mut sinks,
        &None,
    );
    assert!(
        !world.pending_outgoing.contains_key(&conn),
        "closed conn must not keep an undeliverable pending_outgoing batch"
    );
}

/// `OutboundSendError::Closed` sheds then disconnects — the re-queued batch must
/// still be dropped when the sink is destroyed.
#[test]
fn outbound_closed_shed_drops_pending_outgoing() {
    use tfs_rust_net::OutboundTx;

    let mut world = beat_driven_test_world();
    let conn = ConnId(42);
    let (tx, rx) = OutboundTx::pair();
    drop(rx);
    let mut sinks = HashMap::new();
    sinks.insert(conn, tx);
    world
        .pending_outgoing
        .insert(conn, vec![vec![0x0A; 4].into()]);
    let mut shed = Vec::new();
    flush_pending_outgoing(&mut world, &mut sinks, &None, &mut shed);
    assert!(
        shed.contains(&conn),
        "Closed outbound must enqueue pending_output_shed"
    );

    let mut pending_login = LoginIngest::new();
    drain_output_shed(&mut world, &mut pending_login, &mut sinks, &None, &mut shed);
    assert!(
        !world.pending_outgoing.contains_key(&conn),
        "shed disconnect must drop pending_outgoing, not re-queue forever"
    );
}
