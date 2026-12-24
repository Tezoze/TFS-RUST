use tfs_rust_common::Position;

use crate::login_out::creature_wire_id;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, ensure_walkable_tile, insert_monster, insert_npc, insert_player,
    test_player,
};

use super::*;
use tfs_rust_common::PlayerGuid;

#[test]
fn set_attack_dest_retarget_preserves_attack_exhaust() {
    // 772 clears `LatestAttackTime`, not `EarliestAttackTime` (`crcombat.cc:438`).
    let mut world = crate::test_support::beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    let m1 = Position::new(101, 100, 7);
    let m2 = Position::new(100, 101, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, m1, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, m2, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    let a = insert_monster(&mut world, "Rat", m1, 100);
    let b = insert_monster(&mut world, "Rat", m2, 100);
    world.map.register_creature_at(ppos, player);
    world.map.register_creature_at(m1, a);
    world.map.register_creature_at(m2, b);

    world.clock.server_ms = 5_000;
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().earliest_attack_ms = 7_000; // mid-exhaust after a prior strike
    }

    let wire_b = creature_wire_id(b, world.creatures.get(b).unwrap());
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, player);
    let result = world.player_set_attack_dest(conn, player, wire_b, false);
    assert_eq!(result, CombatResult::NoError);
    let earliest = world
        .creatures
        .get(player)
        .unwrap()
        .base()
        .earliest_attack_ms;
    assert_eq!(
        earliest, 7_000,
        "retarget must not clear EarliestAttackTime / attack-speed exhaust"
    );
    let delay = world.todo_attack_delay_ms(player);
    assert_eq!(
        delay, 2_000,
        "ToDoStart must wait remaining exhaust before next strike"
    );
}

#[test]
fn delayed_stop_attack_schedules_latest_attack_round() {
    // `StopAttack(60)` → `LatestAttackTime = RoundNr + 60` (`crcombat.cc:520`).
    let mut world = crate::test_support::beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    let mpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    let mon = insert_monster(&mut world, "Rat", mpos, 100);
    world.map.register_creature_at(ppos, player);
    world.map.register_creature_at(mpos, mon);
    world.clock.round_nr = 100;
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().attack_target = Some(mon);
    }

    world.creature_start_logout_stop_fight(player, false);
    let base = world.creatures.get(player).unwrap().base();
    assert_eq!(
        base.attack_target,
        Some(mon),
        "delayed stop must keep AttackDest"
    );
    assert_eq!(base.latest_attack_round, 160);
}

#[test]
fn attack_expires_delayed_stop_when_round_passes() {
    // `LatestAttackTime != 0 && LatestAttackTime < RoundNr` → `StopAttack(0)` (`crcombat.cc:551`).
    let mut world = crate::test_support::beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    let mpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    let mon = insert_monster(&mut world, "Rat", mpos, 100);
    world.map.register_creature_at(ppos, player);
    world.map.register_creature_at(mpos, mon);
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, player);

    world.clock.round_nr = 50;
    if let Some(k) = world.creatures.get_mut(player) {
        let b = k.base_mut();
        b.attack_target = Some(mon);
        b.latest_attack_round = 40; // already expired
    }

    assert!(world.combat_expire_delayed_stop_attack(player));
    let base = world.creatures.get(player).unwrap().base();
    assert!(base.attack_target.is_none());
    // C++ StopAttack(0) does not clear LatestAttackTime; leave as-is.
}

#[test]
fn delayed_stop_not_expired_at_exact_deadline_round() {
    // Condition is `LatestAttackTime < RoundNr`, not `<=` (`crcombat.cc:551`).
    let mut world = crate::test_support::beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    world.clock.round_nr = 40;
    if let Some(k) = world.creatures.get_mut(player) {
        let b = k.base_mut();
        b.attack_target = Some(player); // any Some
        b.latest_attack_round = 40;
    }
    assert!(!world.combat_expire_delayed_stop_attack(player));
    assert!(
        world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .attack_target
            .is_some()
    );
}

#[test]
fn set_attack_dest_clears_latest_attack_round() {
    let mut world = crate::test_support::beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    let mpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    let mon = insert_monster(&mut world, "Rat", mpos, 100);
    world.map.register_creature_at(ppos, player);
    world.map.register_creature_at(mpos, mon);
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, player);

    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().latest_attack_round = 999;
    }
    let wire = creature_wire_id(mon, world.creatures.get(mon).unwrap());
    assert_eq!(
        world.player_set_attack_dest(conn, player, wire, false),
        CombatResult::NoError
    );
    assert_eq!(
        world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .latest_attack_round,
        0,
        "SetAttackDest !Follow must clear LatestAttackTime"
    );
}

#[test]
fn delayed_stop_skipped_while_following() {
    let mut world = crate::test_support::beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    world.clock.round_nr = 100;
    if let Some(k) = world.creatures.get_mut(player) {
        let b = k.base_mut();
        b.attack_target = Some(player);
        b.follow_target = Some(player);
        b.latest_attack_round = 1;
    }
    assert!(
        !world.combat_expire_delayed_stop_attack(player),
        "Attack() returns early when Following — no expire"
    );
    assert!(
        world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .attack_target
            .is_some()
    );
}

#[test]
fn following_adjacent_does_not_strike() {
    // `Attack()` early-returns when Following (`crcombat.cc:532-534`) — chase only.
    let mut world = crate::test_support::beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    let mpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    let mon = insert_monster(&mut world, "Rat", mpos, 100);
    world.map.register_creature_at(ppos, player);
    world.map.register_creature_at(mpos, mon);
    if let Some(k) = world.creatures.get_mut(player) {
        let b = k.base_mut();
        b.attack_target = Some(mon);
        b.follow_target = Some(mon);
        b.chase_mode = ChaseMode::Close;
    }
    let hp_before = world.creatures.get(mon).unwrap().base().health;
    let _ = world.player_execute_attack(player);
    let hp_after = world.creatures.get(mon).unwrap().base().health;
    assert_eq!(hp_before, hp_after, "Following must not deal weapon damage");
}

/// A queued `TDAttack` under exhaust waits for `EarliestAttackTime` before `Attack()` runs
/// (`cract.cc:804-829` `CalculateDelay`); the chase is queued by `ToDoAttack`, not here.
#[test]
fn close_chase_attack_waits_out_exhaust() {
    let mut world = crate::test_support::beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    let step = Position::new(101, 100, 7);
    let mpos = Position::new(102, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, step, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    let mon = insert_monster(&mut world, "Rat", mpos, 100);
    world.map.register_creature_at(ppos, player);
    world.map.register_creature_at(mpos, mon);
    world.clock.server_ms = 1_000;
    if let Some(k) = world.creatures.get_mut(player) {
        let base = k.base_mut();
        base.attack_target = Some(mon);
        base.chase_mode = ChaseMode::Close;
        base.earliest_attack_ms = 10_000;
        base.earliest_walk_server_ms = 0;
        base.todo.queue.push_back(CreatureAction::Attack);
        base.next_wakeup = Some(world.clock.server_ms);
    }
    let hp_before = world.creatures.get(mon).unwrap().base().health;

    world.process_creature_todo(player);

    let base = world.creatures.get(player).unwrap().base();
    assert_eq!(base.position, ppos, "the attack entry does not chase");
    assert_eq!(world.creatures.get(mon).unwrap().base().health, hp_before);
    assert_eq!(base.earliest_attack_ms, 10_000);
    assert!(base.todo.has_attack());
    assert_eq!(base.next_wakeup, Some(10_000));
}

#[test]
fn vocation_without_allow_pvp_cannot_attack_player() {
    // `PROFESSION_NONE` / `!allowPvp` → ATTACKNOTALLOWED (`crcombat.cc:396-401`).
    let mut world = crate::test_support::beat_driven_test_world();
    let apos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, apos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, bpos, TEST_SYNTHETIC_GROUND_WP);
    let a = insert_player(&mut world, test_player("Rookie", apos));
    let mut bob = test_player("Bob", bpos);
    bob.guid = PlayerGuid::new(2);
    let b = insert_player(&mut world, bob);
    world.map.register_creature_at(apos, a);
    world.map.register_creature_at(bpos, b);
    assert!(matches!(
        world.creatures.get(a),
        Some(CreatureKind::Player(p)) if !p.vocation_profile.allow_pvp
    ));
    assert_eq!(
        world.validate_player_attack_target(a, b, false),
        CombatResult::AttackNotAllowed
    );
    // Follow skips the !Follow vocation gate.
    assert_eq!(
        world.validate_player_attack_target(a, b, true),
        CombatResult::NoError
    );
}

#[test]
fn nopvp_peaceful_blocks_player_vs_player() {
    // NON_PVP + both peaceful → ATTACKNOTALLOWED (`crcombat.cc:409-414`).
    let mut world = crate::test_support::beat_driven_test_world();
    world.settings.pvp.world_type = tfs_rust_common::WorldType::NoPvp;
    let apos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, apos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, bpos, TEST_SYNTHETIC_GROUND_WP);
    let mut alice = test_player("Alice", apos);
    alice.vocation_profile.allow_pvp = true;
    alice.guid = PlayerGuid::new(1);
    let mut bob = test_player("Bob", bpos);
    bob.vocation_profile.allow_pvp = true;
    bob.guid = PlayerGuid::new(2);
    let a = insert_player(&mut world, alice);
    let b = insert_player(&mut world, bob);
    world.map.register_creature_at(apos, a);
    world.map.register_creature_at(bpos, b);
    assert_eq!(
        world.validate_player_attack_target(a, b, false),
        CombatResult::AttackNotAllowed
    );
    // Wild monsters are not peaceful — still attackable in NoPvp.
    let mpos = Position::new(100, 101, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    let mon = insert_monster(&mut world, "Rat", mpos, 100);
    world.map.register_creature_at(mpos, mon);
    assert_eq!(
        world.validate_player_attack_target(a, mon, false),
        CombatResult::NoError
    );
}

#[test]
fn vocation_with_allow_pvp_can_attack_player() {
    let mut world = crate::test_support::beat_driven_test_world();
    let apos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, apos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, bpos, TEST_SYNTHETIC_GROUND_WP);
    let mut alice = test_player("Alice", apos);
    alice.vocation_profile.allow_pvp = true;
    alice.guid = PlayerGuid::new(1);
    let mut bob = test_player("Bob", bpos);
    bob.vocation_profile.allow_pvp = true;
    bob.guid = PlayerGuid::new(2);
    let a = insert_player(&mut world, alice);
    let b = insert_player(&mut world, bob);
    world.map.register_creature_at(apos, a);
    world.map.register_creature_at(bpos, b);
    assert_eq!(
        world.validate_player_attack_target(a, b, false),
        CombatResult::NoError
    );
}

#[test]
fn gm_cannot_attack_player_flag_blocks_pvp() {
    // Access groups: `IgnoreProtectionZone` bypasses vocation/PZ, but
    // `CannotAttackPlayer` still denies PvP (TFS `Combat::canDoCombat`).
    let mut world = crate::test_support::beat_driven_test_world();
    let mut flags = std::collections::HashMap::new();
    flags.insert("cannotattackplayer".into(), true);
    flags.insert("ignoreprotectionzone".into(), true);
    let mut groups = std::collections::HashMap::new();
    groups.insert(
        4u16,
        tfs_rust_content::groups::Group {
            id: 4,
            name: "gamemaster".into(),
            access: true,
            max_depot_items: 0,
            max_vip_entries: 0,
            flags,
        },
    );
    world.groups = std::sync::Arc::new(tfs_rust_content::groups::GroupDatabase { groups });
    let apos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, apos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, bpos, TEST_SYNTHETIC_GROUND_WP);
    let mut gm = test_player("GM", apos);
    gm.group_id = 4;
    gm.guid = PlayerGuid::new(1);
    let mut bob = test_player("Bob", bpos);
    bob.vocation_profile.allow_pvp = true;
    bob.guid = PlayerGuid::new(2);
    let a = insert_player(&mut world, gm);
    let b = insert_player(&mut world, bob);
    world.map.register_creature_at(apos, a);
    world.map.register_creature_at(bpos, b);
    assert_eq!(
        world.validate_player_attack_target(a, b, false),
        CombatResult::AttackNotAllowed
    );
    // Monsters remain attackable (`cannotattackmonster` unset).
    let mpos = Position::new(100, 101, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    let mon = insert_monster(&mut world, "Rat", mpos, 100);
    world.map.register_creature_at(mpos, mon);
    assert_eq!(
        world.validate_player_attack_target(a, mon, false),
        CombatResult::NoError
    );
}

#[test]
fn attack_not_allowed_sends_clear_target_even_without_prior_dest() {
    // 772 `StopAttack(0)` always `SendClearTarget` (`crcombat.cc:513-518`). The client paints
    // the red square on click; dest is never armed on NPC `ATTACKNOTALLOWED`.
    let mut world = crate::test_support::beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    let npos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, npos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    let npc = insert_npc(&mut world, "Tom", npos, 100);
    world.map.register_creature_at(ppos, player);
    world.map.register_creature_at(npos, npc);
    let wire = creature_wire_id(npc, world.creatures.get(npc).unwrap());
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, player);
    world.sessions.outgoing.clear();

    let result = world.player_set_attack_dest(conn, player, wire, false);
    assert_eq!(result, CombatResult::AttackNotAllowed);
    assert!(
        world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .attack_target
            .is_none()
    );

    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must enqueue clear-target + SendResult");
    assert!(
        pkts.iter().any(|b| b.as_ref() == [0xA3]),
        "ATTACKNOTALLOWED must send lone 0xA3 so the client drops the red square, got {pkts:?}"
    );
}

/// Close-chase, head `Attack`, pending Go, target at distance 2, strike more than
/// 200 ms away → snapback and `Wait(200)` then `Attack` (`crmain.cc:920-965`).
#[test]
fn close_chase_move_rearms_when_target_steps_out() {
    let mut world = crate::test_support::beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    let mpos = Position::new(102, 100, 7);
    let mold = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, mold, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    let mon = insert_monster(&mut world, "Rat", mpos, 100);
    world.map.register_creature_at(ppos, player);
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, player);
    world.clock.server_ms = 1_000;
    if let Some(k) = world.creatures.get_mut(player) {
        let base = k.base_mut();
        base.attack_target = Some(mon);
        base.chase_mode = ChaseMode::Close;
        base.earliest_attack_ms = 2_000;
        base.todo.queue.push_back(CreatureAction::Attack);
        base.todo.queue.push_back(CreatureAction::Go);
    }
    world.sessions.outgoing.clear();

    world.player_dispatch_combat_move_stimulus(mon, mold, mpos);

    let base = world.creatures.get(player).unwrap().base();
    assert_eq!(base.attack_target, Some(mon));
    // `ToDoWait(200)`, then `ToDoAttack` appends the chase `Go` and `TDAttack`.
    assert_eq!(base.todo.queue.len(), 3);
    assert!(matches!(
        base.todo.queue[0],
        CreatureAction::Wait { deadline_ms: 1_200 }
    ));
    assert!(matches!(base.todo.queue[1], CreatureAction::Go));
    assert!(matches!(base.todo.queue[2], CreatureAction::Attack));
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("pending Go must snapback");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
        "close-chase rearm must send 0xB5, got {pkts:?}"
    );
}

/// Strike inside 200 ms: the move stimulus leaves the attack todo alone.
#[test]
fn close_chase_move_skips_rearm_when_strike_is_soon() {
    let mut world = crate::test_support::beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    let mpos = Position::new(102, 100, 7);
    let mold = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    let mon = insert_monster(&mut world, "Rat", mpos, 100);
    world.map.register_creature_at(ppos, player);
    world.clock.server_ms = 1_000;
    if let Some(k) = world.creatures.get_mut(player) {
        let base = k.base_mut();
        base.attack_target = Some(mon);
        base.chase_mode = ChaseMode::Close;
        base.earliest_attack_ms = 1_100;
        base.todo.queue.push_back(CreatureAction::Attack);
        base.todo.queue.push_back(CreatureAction::Go);
    }

    world.player_dispatch_combat_move_stimulus(mon, mold, mpos);

    let base = world.creatures.get(player).unwrap().base();
    assert_eq!(base.todo.queue.len(), 2);
    assert!(matches!(base.todo.queue[0], CreatureAction::Attack));
    assert!(matches!(base.todo.queue[1], CreatureAction::Go));
}

/// Stand-mode melee out of reach throws `TARGETOUTOFRANGE`: no text, dest stays,
/// pending Go snapback, queue is `Wait(0)` (`cract.cc:611-614`, `:870-887`).
#[test]
fn stand_mode_out_of_range_yields_without_text() {
    let mut world = crate::test_support::beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    let mpos = Position::new(102, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    let mon = insert_monster(&mut world, "Rat", mpos, 100);
    world.map.register_creature_at(ppos, player);
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, player);
    world.clock.server_ms = 1_000;
    if let Some(k) = world.creatures.get_mut(player) {
        let base = k.base_mut();
        base.attack_target = Some(mon);
        base.chase_mode = ChaseMode::None;
        base.todo.queue.push_back(CreatureAction::Go);
    }
    world.sessions.outgoing.clear();

    let _ = world.player_execute_attack(player);

    let base = world.creatures.get(player).unwrap().base();
    assert_eq!(base.attack_target, Some(mon));
    assert!(!base.todo.has_attack());
    assert!(matches!(
        base.todo.queue.front(),
        Some(CreatureAction::Wait { deadline_ms: 1_000 })
    ));
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("pending Go must snapback");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
        "out of range must snapback a pending Go, got {pkts:?}"
    );
    assert!(
        pkts.iter().all(|b| b.first() != Some(&0xB4)),
        "TARGETOUTOFRANGE must not send a cancel string, got {pkts:?}"
    );
}

/// A player next to a rat with a queued `TDAttack` that is due now, after a stop packet.
fn stopped_attacker(following: bool, earliest_attack_ms: u64) -> (GameWorld, CreatureId, ConnId) {
    let mut world = crate::test_support::beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    let mpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    let mon = insert_monster(&mut world, "Rat", mpos, 100);
    world.map.register_creature_at(ppos, player);
    world.map.register_creature_at(mpos, mon);
    let conn = ConnId(1);
    world.register_conn_mapping(conn, player);
    world.clock.server_ms = 5_000;
    if let Some(k) = world.creatures.get_mut(player) {
        let base = k.base_mut();
        base.attack_target = Some(mon);
        base.follow_target = following.then_some(mon);
        base.earliest_attack_ms = earliest_attack_ms;
        base.todo.queue.push_back(CreatureAction::Attack);
        base.todo.locked = true;
        base.next_wakeup = Some(5_000);
    }
    world.player_stop_auto_walk(player);
    world.sessions.outgoing.clear();
    (world, player, conn)
}

fn assert_stopped(world: &GameWorld, player: CreatureId, conn: ConnId) {
    let base = world.creatures.get(player).unwrap().base();
    assert!(base.todo.queue.is_empty(), "Stop drops the list");
    assert!(!base.todo.locked && !base.todo.todo_stop);
    assert_eq!(base.next_wakeup, None, "nothing queues the next attack");
    assert!(
        base.attack_target.is_some(),
        "Stop leaves `AttackDest` alone"
    );
    let snapbacks = world.sessions.outgoing.get(&conn).map_or(0, |packets| {
        packets.iter().filter(|b| b.first() == Some(&0xB5)).count()
    });
    assert_eq!(snapbacks, 1, "one SendSnapback");
}

/// `Attack` returns while Following; `Execute` then sees `Stop`: `ToDoClear` and
/// `SendSnapback` instead of the next `IdleStimulus` (`cract.c` `TCreature::Execute`).
#[test]
fn stop_ends_a_follow_next_to_the_target() {
    let (mut world, player, conn) = stopped_attacker(true, 0);
    world.process_creature_todo(player);
    assert_stopped(&world, player, conn);
}

/// The strike that was due still runs (`DelayAttack(2000)`), then `Stop` ends the list.
#[test]
fn stop_ends_the_attack_after_the_strike_that_was_due() {
    let (mut world, player, conn) = stopped_attacker(false, 0);
    world.process_creature_todo(player);
    assert_stopped(&world, player, conn);
    let base = world.creatures.get(player).unwrap().base();
    assert_eq!(base.earliest_attack_ms, 7_000, "the strike ran");
}

/// `Execute` with `Delay > 0` and `Stop`: the list goes at once, without a strike.
#[test]
fn stop_ends_an_attack_that_is_not_due_yet() {
    let (mut world, player, conn) = stopped_attacker(false, 6_000);
    world.process_creature_todo(player);
    assert_stopped(&world, player, conn);
    let base = world.creatures.get(player).unwrap().base();
    assert_eq!(base.earliest_attack_ms, 6_000, "no strike");
}
