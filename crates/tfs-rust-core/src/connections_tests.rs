use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;

use crate::creature::CreatureKind;
use crate::test_world::support::{
    beat_driven_test_world, ensure_walkable_tile, insert_player, test_player,
};
use tfs_rust_common::PlayerGuid;

#[test]
fn idle_kick_at_960_rounds() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(150));
    let player = insert_player(&mut world, test_player("Idle", pos));
    world.register_conn_mapping(tfs_rust_common::ConnId(1), player);

    // `last_command_round` stays recent so only the idle-kick path is exercised.
    if let Some(p) = world.creatures.player_mut(player) {
        p.last_action_round = 0;
        p.last_command_round = 960;
    }
    world.clock.round_nr = 960;
    let conn = tfs_rust_common::ConnId(1);
    let kick = world.process_connections();
    assert!(
        kick.is_empty(),
        "Logout(0) does not Disconnect in the same Process"
    );
    assert_eq!(world.sessions.logout_at_round.get(&conn), Some(&960));
    assert!(
        world
            .creatures
            .get(player)
            .is_some_and(|k| k.base().logging_out),
        "StartLogout runs before the next MoveCreatures"
    );
    let kick = world.process_connections();
    assert_eq!(kick, vec![(conn, false)], "next Process closes TCP");
}

/// 772 `CheckRight(NO_LOGOUT_BLOCK)` skips idle warn+kick; 90-round timeout stays.
#[test]
fn gm_not_idle_kicked() {
    use std::collections::HashMap;
    use tfs_rust_content::groups::{Group, GroupDatabase};

    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(150));
    world.groups = std::sync::Arc::new(GroupDatabase {
        groups: HashMap::from([(
            6u16,
            Group {
                id: 6,
                name: "god".to_string(),
                access: true,
                max_depot_items: 0,
                max_vip_entries: 0,
                flags: HashMap::from([("notgaininfight".to_string(), true)]),
            },
        )]),
    });
    let mut player_body = test_player("GmIdle", pos);
    player_body.group_id = 6;
    let player = insert_player(&mut world, player_body);
    assert!(
        world.player_has_flag(player, crate::player_flags::PLAYER_FLAG_NOT_GAIN_IN_FIGHT),
        "god group must carry NO_LOGOUT_BLOCK"
    );
    world.register_conn_mapping(tfs_rust_common::ConnId(1), player);
    if let Some(p) = world.creatures.player_mut(player) {
        p.last_action_round = 0;
        p.last_command_round = 960;
    }
    world.clock.round_nr = 960;
    let kick = world.process_connections();
    assert!(kick.is_empty(), "NO_LOGOUT_BLOCK skips idle kick");

    if let Some(p) = world.creatures.player_mut(player) {
        p.last_command_round = 0;
    }
    world.clock.round_nr = 90;
    let conn = tfs_rust_common::ConnId(1);
    let kick = world.process_connections();
    assert!(
        kick.is_empty(),
        "timeout Logout(0) waits for the next Process"
    );
    assert_eq!(world.sessions.logout_at_round.get(&conn), Some(&90));
    let kick = world.process_connections();
    assert_eq!(kick, vec![(conn, false)]);
    assert!(
        world
            .creatures
            .get(player)
            .is_some_and(|k| k.base().logging_out),
        "90-round timeout stays unconditional"
    );
}

/// Custom `kickIdlePlayerAfterMinutes = 10` → warn at 600, kick at 660.
#[test]
fn idle_kick_uses_config_minutes() {
    let mut world = beat_driven_test_world();
    world.settings.connection.kick_idle_after_minutes = 10;
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(150));
    let player = insert_player(&mut world, test_player("Idle", pos));
    world.register_conn_mapping(tfs_rust_common::ConnId(1), player);

    // Keep `last_command_round` recent so the 90-round connection timeout
    // doesn't fire before the idle kick — we're testing idle timing only.
    if let Some(p) = world.creatures.player_mut(player) {
        p.last_action_round = 0;
        p.last_command_round = 0;
    }
    // 600 rounds = 10 min → warning, not kick yet (command still recent).
    world.clock.round_nr = 600;
    // Refresh command round so connection-timeout (>=90) doesn't fire.
    if let Some(p) = world.creatures.player_mut(player) {
        p.last_command_round = 600;
    }
    let kick = world.process_connections();
    assert!(kick.is_empty(), "warn at 600 must not kick");

    // 660 rounds = 11 min → kick (command still recent).
    world.clock.round_nr = 660;
    if let Some(p) = world.creatures.player_mut(player) {
        p.last_command_round = 660;
    }
    let kick = world.process_connections();
    assert!(
        kick.is_empty(),
        "kick at 660 schedules Logout, does not close TCP"
    );
    assert!(
        world
            .sessions
            .logout_at_round
            .contains_key(&tfs_rust_common::ConnId(1)),
        "kick at 660 (10+1 min)"
    );
}

/// Fresh login must not inherit `last_command_round = 0` vs a live `RoundNr`.
/// C++ new connection stamps `TimeStampCommand` at attach (`connections.cc:53`).
#[test]
fn login_mapping_does_not_trip_command_timeout() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(150));
    let player = insert_player(&mut world, test_player("FreshLogin", pos));
    let conn = tfs_rust_common::ConnId(1);
    world.clock.round_nr = 200;
    world.register_conn_mapping(conn, player);
    let kick = world.process_connections();
    assert!(
        kick.is_empty(),
        "login attach must stamp LastCommand to RoundNr so timeout (90) does not fire"
    );
    if let Some(p) = world.creatures.player(player) {
        assert_eq!(p.last_command_round, 200);
        assert_eq!(p.last_action_round, 200);
    }
}

/// C++ `LastCommand == 30` → `SendPing` (`connections.cc:24`).
#[test]
fn round_based_ping_at_30_rounds() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(150));
    let player = insert_player(&mut world, test_player("Pinged", pos));
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, player);

    if let Some(p) = world.creatures.player_mut(player) {
        p.last_command_round = 0;
        p.last_action_round = 0;
    }
    world.clock.round_nr = 30;
    let kick = world.process_connections();
    assert!(kick.is_empty(), "ping round must not kick");
    let outgoing = world.sessions.outgoing.get(&conn);
    assert_eq!(
        outgoing.and_then(|q| q.first()).map(|b| b.as_ref()),
        Some(&[0x1E][..]),
        "official 772 keepalive is 0x1E (Control.cpp rejects 0x1D)"
    );
}

/// TVP `sendPing`: OTClient family gets `0x1D` (`protocolgame.cpp:1519`).
#[test]
fn round_based_ping_otclient_uses_0x1d() {
    use tfs_rust_common::CLIENTOS_OTCLIENT_LINUX;

    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(150));
    let player = insert_player(&mut world, test_player("OtcPinged", pos));
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, player);

    if let Some(p) = world.creatures.player_mut(player) {
        p.last_command_round = 0;
        p.last_action_round = 0;
        p.operating_system = CLIENTOS_OTCLIENT_LINUX;
    }
    world.clock.round_nr = 30;
    let kick = world.process_connections();
    assert!(kick.is_empty(), "ping round must not kick");
    let outgoing = world.sessions.outgoing.get(&conn);
    assert_eq!(
        outgoing.and_then(|q| q.first()).map(|b| b.as_ref()),
        Some(&[0x1D][..]),
        "OTClient keepalive is 0x1D"
    );
}

/// C++ `LastCommand >= 90` → logout (`connections.cc:37`).
#[test]
fn connection_timeout_kick_at_90_rounds() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(150));
    let player = insert_player(&mut world, test_player("Timeout", pos));
    world.register_conn_mapping(tfs_rust_common::ConnId(1), player);

    if let Some(p) = world.creatures.player_mut(player) {
        p.last_command_round = 0;
        p.last_action_round = 0;
    }
    world.clock.round_nr = 90;
    let conn = tfs_rust_common::ConnId(1);
    let kick = world.process_connections();
    assert!(
        kick.is_empty(),
        "LastCommand >= 90 schedules Logout(0, false)"
    );
    assert_eq!(world.sessions.logout_at_round.get(&conn), Some(&90));
    assert!(
        world
            .creatures
            .get(player)
            .is_some_and(|k| k.base().attack_target.is_none() && k.base().logging_out)
    );
    let kick = world.process_connections();
    assert_eq!(kick, vec![(conn, false)], "next Process closes TCP");
}

/// `packet_counts_as_action` mirrors `TConnection::ResetTimer` (`connections.cc:53-63`):
/// the five 772 exempt opcodes do **not** refresh `TimeStampAction`; everything else (including
/// `Turn`, which was previously mis-exempted) does. `PingBack` (0x1D) is no 772 opcode: clients
/// send it by themselves to measure the ping, so it does not count either.
#[test]
fn packet_counts_as_action_matches_772_reset_timer() {
    use tfs_rust_common::GamePacket;
    use tfs_rust_common::enums::Direction;
    use tfs_rust_common::game_packet::SayPayload;

    use super::packet_counts_as_action;

    // Exempt — must NOT count as action (matches C++ exemption list).
    let exempt = [
        GamePacket::Ping,
        GamePacket::PingBack,
        GamePacket::StopAutoWalk,
        GamePacket::CancelAttackAndFollow,
        GamePacket::UpdateTile {
            pos: tfs_rust_common::Position::new(0, 0, 7),
        },
        GamePacket::UpdateContainer { cid: 0 },
    ];
    for p in exempt {
        assert!(
            !packet_counts_as_action(&p),
            "exempt packet {p:?} must not count as action"
        );
    }

    // Counts as action — previously mis-exempted or never exempt.
    let actionable = [
        GamePacket::Turn(Direction::North),
        GamePacket::Turn(Direction::East),
        GamePacket::Move(Direction::South),
        GamePacket::Attack {
            creature_id: 1,
            sequence: 0,
        },
        GamePacket::Say(SayPayload {
            speak_class: 0,
            channel_id: 0,
            receiver: String::new(),
            text: "hi".into(),
        }),
    ];
    for p in actionable {
        assert!(
            packet_counts_as_action(&p),
            "action packet {p:?} must count as action"
        );
    }
}

/// Dead-connection `StopFight=false` keeps the body on the map until combat lock ends.
#[test]
fn dead_connection_map_presence_until_logout_possible() {
    use crate::game_world::lifecycle::LogoutPossible;
    use crate::test_support::insert_monster;

    let mut world = beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    let mpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(150));
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(150));
    let player = insert_player(&mut world, test_player("Ghost", ppos));
    let mon = insert_monster(&mut world, "Rat", mpos, 100);
    world.map.register_creature_at(ppos, player);
    world.map.register_creature_at(mpos, mon);
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, player);

    world.clock.round_nr = 100;
    if let Some(p) = world.creatures.player_mut(player) {
        p.base.attack_target = Some(mon);
        p.earliest_logout_round = 160; // combat lock
    }

    // Simulate Connection::Logout(0, false): clear conn then StartLogout(false, false).
    world.unregister_conn_mapping(conn);
    world.creature_begin_logout(player, false, false);

    let Some(CreatureKind::Player(p)) = world.creatures.get(player) else {
        panic!("body must remain on map")
    };
    assert!(p.base.logging_out);
    assert_eq!(
        p.base.attack_target,
        Some(mon),
        "StopFight=false keeps AttackDest"
    );
    assert_eq!(
        p.base.latest_attack_round, 160,
        "StopAttack(60) from RoundNr 100"
    );
    assert_eq!(world.player_logout_possible(player), LogoutPossible::Combat);

    world.process_creatures();
    assert!(
        world.creatures.get(player).is_some(),
        "still combat-locked — ProcessCreatures must not remove"
    );

    world.clock.round_nr = 160;
    // PK-mark clear + logout finalize on same ProcessCreatures pass.
    world.process_creatures();
    assert!(
        world.creatures.get(player).is_none(),
        "LogoutPossible after combat lock → remove body"
    );
}

/// Idle kick uses StopFight=true (`connections.cc:35-36`).
#[test]
fn idle_kick_uses_stop_fight_true() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(150));
    let player = insert_player(&mut world, test_player("Idle", pos));
    world.register_conn_mapping(tfs_rust_common::ConnId(1), player);
    if let Some(p) = world.creatures.player_mut(player) {
        p.last_command_round = 0;
        p.last_action_round = 0;
    }
    // Default kickIdleAfterMinutes=15 → kick at 16*60=960.
    if let Some(p) = world.creatures.player_mut(player) {
        p.base.attack_target = Some(player);
    }
    world.clock.round_nr = 960;
    let kick = world.process_connections();
    assert!(kick.is_empty(), "StopFight applies before TCP close");
    assert!(
        world
            .creatures
            .get(player)
            .is_some_and(|k| k.base().logging_out && k.base().attack_target.is_none()),
        "idle kick → StopFight=true before MoveCreatures"
    );
}

/// Relog TakeOver while deferred logout body is combat-locked (`connections.cc:231-252`).
#[test]
fn relog_takeover_while_combat_locked_logging_out() {
    use crate::test_support::insert_monster;

    let mut world = beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    let mpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(150));
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(150));
    let mut pl = test_player("TakeOver", ppos);
    pl.guid = PlayerGuid::new(42);
    let player = insert_player(&mut world, pl);
    let mon = insert_monster(&mut world, "Rat", mpos, 100);
    world.map.register_creature_at(ppos, player);
    world.map.register_creature_at(mpos, mon);
    world.player_by_guid.insert(PlayerGuid::new(42), player);
    world.player_by_name.insert("TakeOver".into(), player);

    world.clock.round_nr = 100;
    if let Some(p) = world.creatures.player_mut(player) {
        p.base.attack_target = Some(mon);
        p.earliest_logout_round = 160;
    }
    world.creature_begin_logout(player, false, false);
    assert!(matches!(
        world.creatures.get(player),
        Some(CreatureKind::Player(p)) if p.base.logging_out
    ));

    let (cid, old_conn) = world
        .player_try_takeover_for_login(PlayerGuid::new(42), "TakeOver", 0, 0)
        .expect("takeover must succeed while combat-locked")
        .expect("existing body");
    assert_eq!(cid, player);
    assert!(old_conn.is_none(), "no prior TCP on deferred body");

    let Some(CreatureKind::Player(p)) = world.creatures.get(player) else {
        panic!("same body must remain")
    };
    assert!(!p.base.logging_out);
    assert!(!p.base.logout_allowed);
    assert!(p.base.attack_target.is_none(), "TakeOver StopAttack(0)");
    assert_eq!(
        world.player_by_guid.get(&PlayerGuid::new(42)),
        Some(&player)
    );
    assert_eq!(world.creatures.len(), 2, "no duplicate player spawn");
}

/// TakeOver rejects when LoggingOut and LogoutPossible (`connections.cc:238-241`).
#[test]
fn relog_rejected_when_logout_finalize_ready() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(150));
    let mut pl = test_player("Finishing", pos);
    pl.guid = PlayerGuid::new(7);
    let player = insert_player(&mut world, pl);
    world.map.register_creature_at(pos, player);
    world.player_by_guid.insert(PlayerGuid::new(7), player);
    world.player_by_name.insert("Finishing".into(), player);

    world.clock.round_nr = 200;
    if let Some(p) = world.creatures.player_mut(player) {
        p.earliest_logout_round = 0;
        p.base.logging_out = true;
    }
    let err = world
        .player_try_takeover_for_login(PlayerGuid::new(7), "Finishing", 0, 0)
        .expect_err("must reject finalize-ready logout");
    assert!(err.to_string().contains("logging out"), "err={err}");
    assert!(world.creatures.get(player).is_some());
}

/// TakeOver while still connected clears old mapping (`connections.cc:244-252`).
#[test]
fn takeover_detaches_old_connection() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(150));
    let mut pl = test_player("KickOld", pos);
    pl.guid = PlayerGuid::new(9);
    let player = insert_player(&mut world, pl);
    world.map.register_creature_at(pos, player);
    world.player_by_guid.insert(PlayerGuid::new(9), player);
    let old = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(old, player);

    let (cid, old_conn) = world
        .player_try_takeover_for_login(PlayerGuid::new(9), "KickOld", 1, 2)
        .unwrap()
        .unwrap();
    assert_eq!(cid, player);
    assert_eq!(old_conn, Some(old));
    assert!(!world.sessions.conn_to_creature.contains_key(&old));
    assert!(!world.sessions.creature_to_conn.contains_key(&player));
    if let Some(p) = world.creatures.player(player) {
        assert_eq!(p.operating_system, 1);
        assert_eq!(p.otclient_v8, 2);
        assert!(!p.base.logging_out);
    }
}

#[test]
fn login_connection_stays_while_closed() {
    let mut world = beat_driven_test_world();
    let conn = tfs_rust_common::ConnId(9);
    world.sessions.login_pending.insert(conn);
    world.game_state = crate::game_state::GameState::Closed;
    let kick = world.process_connections();
    assert!(
        kick.is_empty(),
        "GAME_CLOSING is still GameRunning — pending login stays"
    );
    assert!(world.sessions.login_pending.contains(&conn));
}

#[test]
fn login_connection_disconnects_on_shutdown() {
    let mut world = beat_driven_test_world();
    let conn = tfs_rust_common::ConnId(9);
    world.sessions.login_pending.insert(conn);
    world.game_state = crate::game_state::GameState::Shutdown;
    let kick = world.process_connections();
    assert_eq!(kick.len(), 1);
    assert_eq!(kick[0].0, conn);
    assert!(!kick[0].1, "login disconnect is not StopFight idle kick");
    assert!(world.sessions.login_pending.is_empty());
}

#[test]
fn dead_linger_skips_live_idle_kick() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(150));
    let player = insert_player(&mut world, test_player("DyingIdle", pos));
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, player);
    world.clock.round_nr = 100;
    if let Some(p) = world.creatures.player_mut(player) {
        p.last_command_round = 0;
        p.last_action_round = 0;
    }
    world.mark_dead(player);
    world.clock.round_nr = 960;
    let kick = world.process_connections();
    assert!(
        kick.is_empty(),
        "CONNECTION_DEAD linger must not take the living idle-kick arm"
    );
    assert_eq!(
        world.sessions.logout_at_round.get(&conn),
        Some(&960),
        "90-round dead-conn timeout still applies (LastCommand from Die stamp)"
    );
}

fn insert_dead_conn(world: &mut crate::game_world::GameWorld, conn: tfs_rust_common::ConnId) {
    world.sessions.dead.insert(conn);
    world.sessions.dead_state.insert(
        conn,
        super::DeadConnState {
            last_command_round: 0,
            is_otclient: false,
        },
    );
}

#[test]
fn dead_conn_ping_at_30_and_60() {
    let mut world = beat_driven_test_world();
    let conn = tfs_rust_common::ConnId(7);
    insert_dead_conn(&mut world, conn);

    world.clock.round_nr = 30;
    let kick = world.process_connections();
    assert!(kick.is_empty());
    assert_eq!(
        world
            .sessions
            .outgoing
            .get(&conn)
            .and_then(|q| q.first())
            .map(|b| b.as_ref()),
        Some(&[0x1E][..]),
        "dead conn ping at 30"
    );

    world.sessions.outgoing.clear();
    world.clock.round_nr = 60;
    let kick = world.process_connections();
    assert!(kick.is_empty());
    assert_eq!(
        world
            .sessions
            .outgoing
            .get(&conn)
            .and_then(|q| q.first())
            .map(|b| b.as_ref()),
        Some(&[0x1E][..]),
        "dead conn ping at 60"
    );
}

#[test]
fn dead_conn_kick_at_90_without_stop_fight() {
    let mut world = beat_driven_test_world();
    let conn = tfs_rust_common::ConnId(7);
    insert_dead_conn(&mut world, conn);
    world.clock.round_nr = 90;
    let kick = world.process_connections();
    assert!(kick.is_empty());
    assert_eq!(world.sessions.logout_at_round.get(&conn), Some(&90));
    let kick = world.process_connections();
    assert_eq!(kick, vec![(conn, false)]);
}

#[test]
fn dead_conn_ping_resets_stamp() {
    let mut world = beat_driven_test_world();
    let conn = tfs_rust_common::ConnId(7);
    insert_dead_conn(&mut world, conn);
    world.clock.round_nr = 40;
    if let Some(state) = world.sessions.dead_state.get_mut(&conn) {
        state.last_command_round = 40;
    }
    world.clock.round_nr = 90;
    let kick = world.process_connections();
    assert!(
        kick.is_empty(),
        "stamp reset at 40 ⇒ last_command=50 < 90, no kick"
    );
}

#[test]
fn ambiente_reaches_dead_conn() {
    let mut world = beat_driven_test_world();
    let conn = tfs_rust_common::ConnId(7);
    insert_dead_conn(&mut world, conn);
    world.last_ambiente_brightness = -1;
    world.tick_ambient_light();
    assert!(
        world
            .sessions
            .outgoing
            .get(&conn)
            .is_some_and(|p| !p.is_empty()),
        "SendAmbiente must include CONNECTION_DEAD"
    );
}

#[test]
fn shutdown_kicks_dead_conns() {
    let mut world = beat_driven_test_world();
    let conn = tfs_rust_common::ConnId(7);
    insert_dead_conn(&mut world, conn);
    world.game_state = crate::game_state::GameState::Shutdown;
    let kick = world.process_connections();
    assert_eq!(kick, vec![(conn, false)]);
}

#[test]
fn closed_does_not_kick_dead_conns() {
    let mut world = beat_driven_test_world();
    let conn = tfs_rust_common::ConnId(7);
    insert_dead_conn(&mut world, conn);
    world.game_state = crate::game_state::GameState::Closed;
    world.clock.round_nr = 10;
    let kick = world.process_connections();
    assert!(
        kick.is_empty(),
        "CONNECTION_DEAD stays InGame while Closed; kick only on Shutdown"
    );
    assert!(world.sessions.dead_state.contains_key(&conn));
}
