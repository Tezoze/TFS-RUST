use super::*;
use crate::config::PvpConfig;
use crate::creature::{CreatureKind, MonsterState};
use crate::ids::CreatureId;
use tfs_rust_common::PlayerGuid;
use tfs_rust_common::WorldType;

/// Helper: build a minimal `GameWorld` with the given `WorldType` for PVP-gate tests.
fn make_pvp_world(world_type: WorldType) -> GameWorld {
    let mut world = crate::test_support::minimal_world();
    world.settings.pvp = PvpConfig {
        world_type,
        ..PvpConfig::defaults()
    };
    world
}

fn insert_player(world: &mut GameWorld, name: &str) -> CreatureId {
    let pos = tfs_rust_common::Position::new(0, 0, 7);
    let mut player = crate::test_support::test_player(name, pos);
    player.guid = PlayerGuid::new(name.len() as u32); // unique guid per player
    world.creatures.insert(CreatureKind::Player(player))
}

#[test]
fn secure_mode_blocks_in_pvp_world() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    let t = insert_player(&mut world, "bob");
    if let Some(p) = world.creatures.player_mut(a) {
        p.secure_mode = true;
    }
    assert!(world.player_secure_mode_blocks_attack(a, t));
}

#[test]
fn secure_mode_does_not_block_in_no_pvp_world() {
    let mut world = make_pvp_world(WorldType::NoPvp);
    let a = insert_player(&mut world, "alice");
    let t = insert_player(&mut world, "bob");
    if let Some(p) = world.creatures.player_mut(a) {
        p.secure_mode = true;
    }
    // WorldType != Pvp → secure mode gate does not fire.
    assert!(!world.player_secure_mode_blocks_attack(a, t));
}

#[test]
fn secure_mode_off_does_not_block() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    let t = insert_player(&mut world, "bob");
    // secure_mode defaults to false.
    assert!(!world.player_secure_mode_blocks_attack(a, t));
}

#[test]
fn secure_mode_does_not_block_monster_target() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    let m = world
        .creatures
        .insert(CreatureKind::Monster(crate::creature::Monster::new(
            crate::test_support::minimal_creature_base(),
            tfs_rust_common::Position::new(1, 1, 7),
        )));
    if let Some(p) = world.creatures.player_mut(a) {
        p.secure_mode = true;
    }
    assert!(!world.player_secure_mode_blocks_attack(a, m));
}

#[test]
fn block_logout_extends_earliest_logout_round() {
    let mut world = make_pvp_world(WorldType::Pvp);
    world.clock.round_nr = 100;
    let a = insert_player(&mut world, "alice");
    world.register_conn_mapping(tfs_rust_common::ConnId(1), a);
    world.player_block_logout(a, 60, false);
    if let Some(p) = world.creatures.player(a) {
        assert_eq!(p.earliest_logout_round, 160);
        assert_eq!(p.earliest_protection_zone_round, 0);
    }
}

#[test]
fn block_logout_with_pz_block_extends_protection_zone_round() {
    let mut world = make_pvp_world(WorldType::Pvp);
    world.clock.round_nr = 100;
    let a = insert_player(&mut world, "alice");
    world.player_block_logout(a, 60, true);
    if let Some(p) = world.creatures.player(a) {
        assert_eq!(p.earliest_logout_round, 160);
        assert_eq!(p.earliest_protection_zone_round, 160);
    }
}

#[test]
fn block_logout_skipped_for_not_gain_in_fight() {
    use std::collections::HashMap;
    use tfs_rust_content::groups::{Group, GroupDatabase};

    let mut world = make_pvp_world(WorldType::Pvp);
    world.clock.round_nr = 100;
    let mut flag_map = HashMap::new();
    flag_map.insert("notgaininfight".to_string(), true);
    world.groups = std::sync::Arc::new(GroupDatabase {
        groups: HashMap::from([(
            6u16,
            Group {
                id: 6,
                name: "god".to_string(),
                access: true,
                max_depot_items: 0,
                max_vip_entries: 0,
                flags: flag_map,
            },
        )]),
    });
    let a = insert_player(&mut world, "gm");
    if let Some(p) = world.creatures.player_mut(a) {
        p.group_id = 6;
    }
    world.player_block_logout(a, 60, true);
    if let Some(p) = world.creatures.player(a) {
        assert_eq!(p.earliest_logout_round, 0);
        assert_eq!(p.earliest_protection_zone_round, 0);
    }
}

#[test]
fn block_logout_pz_block_cleared_in_no_pvp_world() {
    let mut world = make_pvp_world(WorldType::NoPvp);
    world.clock.round_nr = 100;
    let a = insert_player(&mut world, "alice");
    world.register_conn_mapping(tfs_rust_common::ConnId(1), a);
    // block_pz=true but WorldType == NoPvp → PZ block cleared.
    world.player_block_logout(a, 60, true);
    if let Some(p) = world.creatures.player(a) {
        assert_eq!(p.earliest_logout_round, 160);
        assert_eq!(p.earliest_protection_zone_round, 0);
    }
}

#[test]
fn block_logout_skips_logout_round_when_disconnected() {
    // `Connection == NULL` failsafe (`crmain.cc:444-448`) — do not extend
    // EarliestLogoutRound for a dead-connection body (unless PZ-block branch).
    let mut world = make_pvp_world(WorldType::Pvp);
    world.clock.round_nr = 100;
    let a = insert_player(&mut world, "alice");
    // No conn mapping → Connection == NULL.
    if let Some(p) = world.creatures.player_mut(a) {
        p.earliest_logout_round = 130;
    }
    world.player_block_logout(a, 60, false);
    if let Some(p) = world.creatures.player(a) {
        assert_eq!(
            p.earliest_logout_round, 130,
            "disconnected failsafe must not extend EarliestLogoutRound"
        );
    }
}

#[test]
fn block_logout_takes_max_of_existing_and_new() {
    let mut world = make_pvp_world(WorldType::Pvp);
    world.clock.round_nr = 100;
    let a = insert_player(&mut world, "alice");
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, a);
    if let Some(p) = world.creatures.player_mut(a) {
        p.earliest_logout_round = 200;
    }
    world.player_block_logout(a, 60, false);
    if let Some(p) = world.creatures.player(a) {
        // max(200, 100+60=160) = 200.
        assert_eq!(p.earliest_logout_round, 200);
    }
}

#[test]
fn block_logout_infight_uses_pz_locked_from_config() {
    let mut world = make_pvp_world(WorldType::Pvp);
    world.clock.round_nr = 100;
    world.settings.pvp.pz_locked_ms = 30_000; // 30s → 30 rounds
    let a = insert_player(&mut world, "alice");
    world.register_conn_mapping(tfs_rust_common::ConnId(1), a);
    world.player_block_logout_infight(a, false);
    if let Some(p) = world.creatures.player(a) {
        assert_eq!(p.earliest_logout_round, 130);
        assert!(
            p.base
                .active_conditions
                .iter()
                .any(|c| c.ctype == tfs_rust_common::enums::ConditionType::Infight),
            "Infight condition applied for TFS domain / swords icon"
        );
    }
}

#[test]
fn logout_denied_while_earliest_logout_round_pending() {
    let mut world = make_pvp_world(WorldType::Pvp);
    world.clock.round_nr = 100;
    let a = insert_player(&mut world, "alice");
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, a);
    // Ensure a tile exists so the zone check path runs.
    let pos = tfs_rust_common::Position::new(0, 0, 7);
    crate::test_support::ensure_walkable_tile(
        &mut world.map,
        pos,
        crate::test_support::TEST_SYNTHETIC_GROUND_WP,
    );
    world.player_block_logout(a, 60, false);
    assert!(
        !world.player_logout_allowed(conn, a, false),
        "772 LogoutPossible must deny while EarliestLogoutRound > RoundNr"
    );
    // Icons packet must be queued for the client (`0xA2` + swords bit).
    let queued = world
        .sessions
        .outgoing
        .get(&conn)
        .map_or(&[][..], |v| v.as_slice());
    assert!(
        queued
            .iter()
            .any(|pkt| pkt.len() >= 2 && pkt[0] == 0xA2 && (pkt[1] & 0x80) != 0),
        "expected 0xA2 icons update with ICON_SWORDS (0x80), got {queued:?}"
    );
    world.clock.round_nr = 160;
    if let Some(p) = world.creatures.player_mut(a) {
        p.earliest_logout_round = 0;
        p.base
            .active_conditions
            .retain(|c| c.ctype != tfs_rust_common::enums::ConditionType::Infight);
    }
    assert!(world.player_logout_allowed(conn, a, false));
}

#[test]
fn monster_damage_locks_player_victim_logout_and_icons() {
    let mut world = make_pvp_world(WorldType::Pvp);
    world.clock.round_nr = 100;
    let player = insert_player(&mut world, "alice");
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, player);
    let monster = world
        .creatures
        .insert(CreatureKind::Monster(crate::creature::Monster::new(
            crate::test_support::minimal_creature_base(),
            tfs_rust_common::Position::new(1, 1, 7),
        )));
    let applied = world.combat_execute_with_stimulus(
        Some(monster),
        player,
        &crate::combat::CombatDamage {
            primary: (tfs_rust_common::enums::CombatType::Physical, -10),
            secondary: (tfs_rust_common::enums::CombatType::Physical, 0),
        },
        &crate::combat::CombatParams::default(),
    );
    assert!(applied > 0);
    if let Some(p) = world.creatures.player(player) {
        assert!(
            p.earliest_logout_round > 100,
            "772 Attack Target->BlockLogout must lock the player victim"
        );
        assert!(
            p.base
                .active_conditions
                .iter()
                .any(|c| c.ctype == tfs_rust_common::enums::ConditionType::Infight),
            "Infight must apply for swords icon"
        );
    }
    let queued = world
        .sessions
        .outgoing
        .get(&conn)
        .map_or(&[][..], |v| v.as_slice());
    assert!(
        queued
            .iter()
            .any(|pkt| pkt.len() >= 2 && pkt[0] == 0xA2 && (pkt[1] & 0x80) != 0),
        "expected 0xA2 ICON_SWORDS when player is hit, got {queued:?}"
    );
}

#[test]
fn monster_idle_set_attack_dest_locks_player_before_hit() {
    // 772 idle walk: fist>0 → ATTACKING → SetAttackDest → AttackStimulus
    // (`crnonpl.cc:2778-2784`, `crcombat.cc:433`) — not on Target assign / selectTarget.
    let mut world = make_pvp_world(WorldType::Pvp);
    world.clock.round_nr = 100;
    let player_pos = tfs_rust_common::Position::new(100, 100, 7);
    let monster_pos = tfs_rust_common::Position::new(102, 100, 7);
    crate::test_support::ensure_walkable_tile(
        &mut world.map,
        player_pos,
        crate::test_support::TEST_SYNTHETIC_GROUND_WP,
    );
    crate::test_support::ensure_walkable_tile(
        &mut world.map,
        monster_pos,
        crate::test_support::TEST_SYNTHETIC_GROUND_WP,
    );
    let mut player = crate::test_support::test_player("alice", player_pos);
    player.guid = PlayerGuid::new(1);
    let player = world.creatures.insert(CreatureKind::Player(player));
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, player);
    world.map.register_creature_at(player_pos, player);

    let monster = crate::test_support::insert_monster(&mut world, "Rat", monster_pos, 100);
    world.map.register_creature_at(monster_pos, monster);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.melee_skill = 10;
        m.is_hostile = true;
        m.base.follow_target = Some(player);
        m.base.attack_target = None;
        m.state = MonsterState::Sleeping;
    }

    world.monster_idle_maybe_enter_attacking(monster);

    assert_eq!(
        world
            .creatures
            .get(monster)
            .and_then(|k| k.base().attack_target),
        Some(player),
        "SetAttackDest must copy Target → AttackDest"
    );
    if let Some(p) = world.creatures.player(player) {
        assert!(
            p.earliest_logout_round > 100,
            "AttackStimulus must lock player on idle SetAttackDest"
        );
        assert!(
            p.base
                .active_conditions
                .iter()
                .any(|c| c.ctype == tfs_rust_common::enums::ConditionType::Infight),
            "Infight must apply for swords icon on SetAttackDest"
        );
    }
    let queued = world
        .sessions
        .outgoing
        .get(&conn)
        .map_or(&[][..], |v| v.as_slice());
    assert!(
        queued
            .iter()
            .any(|pkt| pkt.len() >= 2 && pkt[0] == 0xA2 && (pkt[1] & 0x80) != 0),
        "expected 0xA2 ICON_SWORDS when monster SetAttackDest, got {queued:?}"
    );

    // Same dest again → early-out, no error / still locked.
    let logout_round = world
        .creatures
        .get(player)
        .and_then(|k| match k {
            CreatureKind::Player(p) => Some(p.earliest_logout_round),
            _ => None,
        })
        .unwrap_or(0);
    world.monster_idle_maybe_enter_attacking(monster);
    if let Some(p) = world.creatures.player(player) {
        assert_eq!(p.earliest_logout_round, logout_round);
    }
}

#[test]
fn set_fight_modes_writes_attack_mode_with_delay_on_change() {
    let mut world = make_pvp_world(WorldType::Pvp);
    world.clock.server_ms = 5000;
    let a = insert_player(&mut world, "alice");
    // Default attack_mode is Balanced (wire byte 2). Change to Offensive (1).
    world.player_set_fight_modes(a, 1, 0, 0);
    if let Some(p) = world.creatures.player(a) {
        assert_eq!(p.attack_mode, FightMode::Offensive);
        // DelayAttack(2000) on change — `crcombat.cc:334`.
        assert_eq!(p.base.earliest_attack_ms, 7000);
    }
}

#[test]
fn set_fight_modes_no_delay_when_attack_mode_unchanged() {
    let mut world = make_pvp_world(WorldType::Pvp);
    world.clock.server_ms = 5000;
    let a = insert_player(&mut world, "alice");
    // Default is Balanced (2). Setting Balanced again → no DelayAttack.
    world.player_set_fight_modes(a, 2, 0, 0);
    if let Some(p) = world.creatures.player(a) {
        assert_eq!(p.attack_mode, FightMode::Balanced);
        assert_eq!(p.base.earliest_attack_ms, 0);
    }
}

#[test]
fn set_fight_modes_invalid_attack_mode_changes_nothing() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    let before = |w: &GameWorld| match w.creatures.get(a) {
        Some(CreatureKind::Player(p)) => (p.base.chase_mode, p.secure_mode, p.attack_mode),
        _ => unreachable!(),
    };
    let old = before(&world);
    world.player_set_fight_modes(a, 0, 1, u8::from(!old.1));
    assert_eq!(before(&world), old);
}

#[test]
fn set_fight_modes_writes_secure_mode() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    world.player_set_fight_modes(a, 2, 0, 1);
    if let Some(p) = world.creatures.player(a) {
        assert!(p.secure_mode);
    }
    // Toggle back off.
    world.player_set_fight_modes(a, 2, 0, 0);
    if let Some(p) = world.creatures.player(a) {
        assert!(!p.secure_mode);
    }
}

#[test]
fn set_fight_modes_does_not_override_chase_when_following() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    // Simulate active follow → chase_mode forced to Close.
    if let Some(p) = world.creatures.player_mut(a) {
        p.base.follow_target = Some(a); // dummy target
        p.base.chase_mode = ChaseMode::Close;
    }
    // Player sends chase_mode = NONE (0); should not override Close while following.
    world.player_set_fight_modes(a, 2, 0, 0);
    if let Some(p) = world.creatures.player(a) {
        assert_eq!(p.base.chase_mode, ChaseMode::Close);
    }
}

#[test]
fn invulnerable_check_false_for_empty_groups() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    // Empty GroupDatabase → no flags → not invulnerable.
    assert!(!world.player_is_invulnerable(a));
}

#[test]
fn attack_blocked_by_right_false_for_empty_groups() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    assert!(!world.player_attack_blocked_by_right(a));
}

/// NoLogout is flag-only — `zone` stays Normal; logout must still deny
/// (`crmain.cc` `IsNoLogoutField`; OTBM sets `TILESTATE_NOLOGOUT` only).
#[test]
fn logout_denied_on_nologout_flag_with_normal_zone() {
    use crate::game_world::lifecycle::LogoutPossible;
    use crate::tile::{Tile, TileBody, flags as tilestate};
    use tfs_rust_common::enums::ZoneType;

    let mut world = make_pvp_world(WorldType::Pvp);
    let pos = tfs_rust_common::Position::new(0, 0, 7);
    world.map.insert_tile(
        pos,
        Tile::Normal(TileBody {
            ground: Some(crate::test_support::TEST_SYNTHETIC_GROUND_WP),

            ground_item: None,
            stacks: None,
            flags: tilestate::NOLOGOUT,
            zone: ZoneType::Normal,
        }),
    );
    let a = insert_player(&mut world, "alice");
    assert_eq!(
        world.player_logout_possible(a),
        LogoutPossible::NoLogoutField
    );
}

/// Ghost mode grants no exemption from the no-logout field (`crmain.cc:417-431` has no
/// rights check; `receiving.cc:81-113` `CQuitGame`).
#[test]
fn ghost_player_denied_logout_on_nologout_field() {
    use crate::tile::{Tile, TileBody, flags as tilestate};
    use tfs_rust_common::enums::ZoneType;

    let mut world = make_pvp_world(WorldType::Pvp);
    let pos = tfs_rust_common::Position::new(0, 0, 7);
    world.map.insert_tile(
        pos,
        Tile::Normal(TileBody {
            ground: Some(crate::test_support::TEST_SYNTHETIC_GROUND_WP),
            ground_item: None,
            stacks: None,
            flags: tilestate::NOLOGOUT,
            zone: ZoneType::Normal,
        }),
    );
    let a = insert_player(&mut world, "gm");
    if let Some(p) = world.creatures.player_mut(a) {
        p.ghost_mode = true;
    }
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, a);
    assert!(!world.player_logout_allowed(conn, a, false));
    let needle = b"You may not logout here!";
    let queued = world
        .sessions
        .outgoing
        .get(&conn)
        .map_or(&[][..], |v| v.as_slice());
    assert!(
        queued
            .iter()
            .any(|pkt| pkt.windows(needle.len()).any(|w| w == needle)),
        "expected no-logout cancel, got {queued:?}"
    );
}
