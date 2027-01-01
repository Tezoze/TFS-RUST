use super::*;
use crate::config::PvpConfig;
use crate::creature::CreatureKind;
use tfs_rust_common::PlayerGuid;
use tfs_rust_common::WorldType;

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
    player.guid = PlayerGuid::new(
        (name.as_bytes().iter().map(|&b| u32::from(b)).sum::<u32>())
            .wrapping_add(name.len() as u32),
    );
    world.creatures.insert(CreatureKind::Player(player))
}

#[test]
fn unjustified_attack_sets_aggressor_and_attacked_list() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    let b = insert_player(&mut world, "bob");
    world.player_record_attack(a, b);
    let Some(pa) = world.creatures.player(a) else {
        panic!("missing alice");
    };
    assert!(pa.aggressor);
    assert!(pa.attacked_players.contains(&b));
    assert_eq!(
        world.player_get_killing_mark(a, b),
        SkullType::White,
        "aggressor shows white to victim (white > yellow)"
    );
    assert_eq!(world.player_get_killing_mark(a, a), SkullType::White);
}

#[test]
fn secure_mode_allows_retaliation_after_record() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    let b = insert_player(&mut world, "bob");
    // Alice attacks Bob → Alice is aggressor / listed attacker for Bob.
    world.player_record_attack(a, b);
    if let Some(p) = world.creatures.player_mut(b) {
        p.secure_mode = true;
    }
    // Bob may retaliate (Alice is aggressor → justified).
    assert!(!world.player_secure_mode_blocks_attack(b, a));
    // Alice attacking unmarked Charlie is blocked under secure.
    let c = insert_player(&mut world, "carol");
    if let Some(p) = world.creatures.player_mut(a) {
        p.secure_mode = true;
    }
    assert!(world.player_secure_mode_blocks_attack(a, c));
}

#[test]
fn red_playerkiller_always_justified_and_red_mark() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    let b = insert_player(&mut world, "bob");
    if let Some(p) = world.creatures.player_mut(b) {
        p.playerkiller_end = i64::MAX;
    }
    assert!(world.player_is_attack_justified(a, b));
    assert_eq!(world.player_get_killing_mark(b, a), SkullType::Red);
    if let Some(p) = world.creatures.player_mut(a) {
        p.secure_mode = true;
    }
    assert!(!world.player_secure_mode_blocks_attack(a, b));
}

#[test]
fn party_mates_justified_and_green() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    let b = insert_player(&mut world, "bob");
    if let Some(p) = world.creatures.player_mut(a) {
        p.social.party_id = Some(7);
    }
    if let Some(p) = world.creatures.player_mut(b) {
        p.social.party_id = Some(7);
    }
    assert!(world.player_is_attack_justified(a, b));
    assert_eq!(world.player_get_killing_mark(b, a), SkullType::Green);
    // RecordAttack should not add yellow for party mates.
    world.player_record_attack(a, b);
    let Some(pa) = world.creatures.player(a) else {
        panic!("missing");
    };
    assert!(!pa.aggressor);
    assert!(pa.attacked_players.is_empty());
}

#[test]
fn clear_marks_copies_former_and_clears_display() {
    let mut world = make_pvp_world(WorldType::Pvp);
    world.clock.round_nr = 100;
    let a = insert_player(&mut world, "alice");
    let b = insert_player(&mut world, "bob");
    world.player_record_attack(a, b);
    world.clear_playerkilling_marks(a);
    let Some(pa) = world.creatures.player(a) else {
        panic!("missing");
    };
    assert!(!pa.aggressor);
    assert!(pa.former_aggressor);
    assert!(pa.attacked_players.is_empty());
    assert!(pa.former_attacked_players.contains(&b));
    assert_eq!(pa.former_logout_round, 100);
    // Display gone (CheckFormer=false).
    assert_eq!(world.player_get_killing_mark(a, b), SkullType::None);
    // Still justified within +5 rounds via former.
    world.clock.round_nr = 104;
    assert!(world.player_is_attack_justified(b, a));
    world.clock.round_nr = 106;
    assert!(!world.player_is_attack_justified(b, a));
}

#[test]
fn clear_marks_removes_self_from_others_attacked_lists() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    let b = insert_player(&mut world, "bob");
    // Bob lists Alice (Bob is aggressor vs Alice).
    world.player_record_attack(b, a);
    assert!(
        world
            .creatures
            .get(b)
            .and_then(|k| match k {
                CreatureKind::Player(p) => Some(p.attacked_players.contains(&a)),
                _ => None,
            })
            .unwrap_or(false)
    );
    // Clearing Alice's marks also ClearAttacker(Alice) on every player → drop from Bob.
    world.clear_playerkilling_marks(a);
    let Some(pb) = world.creatures.player(b) else {
        panic!("missing");
    };
    assert!(
        !pb.attacked_players.contains(&a),
        "ClearAttacker should drop alice from bob's list"
    );
}

#[test]
fn record_attack_noop_outside_open_pvp() {
    let mut world = make_pvp_world(WorldType::PvpEnforced);
    let a = insert_player(&mut world, "alice");
    let b = insert_player(&mut world, "bob");
    world.player_record_attack(a, b);
    let Some(pa) = world.creatures.player(a) else {
        panic!("missing");
    };
    assert!(!pa.aggressor);
    assert!(pa.attacked_players.is_empty());
    assert_eq!(world.player_get_killing_mark(a, b), SkullType::None);
}

#[test]
fn unjust_murder_sets_red_after_three_day_kills() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    let b = insert_player(&mut world, "bob");
    let now = 1_700_000_000i64;
    if let Some(p) = world.creatures.player_mut(a) {
        // Two prior murders within day window; third via RecordMurder path.
        p.murder_timestamps[18] = now - 100;
        p.murder_timestamps[19] = now - 50;
    }
    // Bypass wall-clock: call check after manual push matching RecordMurder body.
    if let Some(p) = world.creatures.player_mut(a) {
        p.push_murder_timestamp(now);
        let v = p.check_playerkilling(
            now,
            world.settings.pvp.unjust_day_secs,
            world.settings.pvp.unjust_week_secs,
            world.settings.pvp.unjust_month_secs,
            world.settings.pvp.kills_day_red,
            world.settings.pvp.kills_week_red,
            world.settings.pvp.kills_month_red,
            world.settings.pvp.kills_day_ban,
            world.settings.pvp.kills_week_ban,
            world.settings.pvp.kills_month_ban,
        );
        assert_eq!(v, PlayerkillingVerdict::RedSkull);
        p.playerkiller_end = now + i64::from(world.settings.pvp.red_skull_duration_secs);
    }
    assert_eq!(world.player_get_killing_mark(a, b), SkullType::Red);
}

#[test]
fn six_day_murders_is_banishment_verdict() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    let now = 1_700_000_000i64;
    if let Some(p) = world.creatures.player_mut(a) {
        for i in 0..6 {
            p.murder_timestamps[14 + i] = now - (i as i64);
        }
        let v = p.check_playerkilling(
            now,
            world.settings.pvp.unjust_day_secs,
            world.settings.pvp.unjust_week_secs,
            world.settings.pvp.unjust_month_secs,
            world.settings.pvp.kills_day_red,
            world.settings.pvp.kills_week_red,
            world.settings.pvp.kills_month_red,
            world.settings.pvp.kills_day_ban,
            world.settings.pvp.kills_week_ban,
            world.settings.pvp.kills_month_ban,
        );
        assert_eq!(v, PlayerkillingVerdict::Banishment);
    }
}

#[test]
fn justified_murder_is_noop() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let a = insert_player(&mut world, "alice");
    let b = insert_player(&mut world, "bob");
    world.player_record_attack(a, b); // a aggressor
    assert!(!world.player_record_murder(b, a)); // b killing a is justified
    let Some(pb) = world.creatures.player(b) else {
        panic!("missing");
    };
    assert!(pb.murder_timestamps.iter().all(|&t| t == 0));
    assert_eq!(pb.playerkiller_end, 0);
}

#[test]
fn former_party_justifies_within_five_rounds() {
    let mut world = make_pvp_world(WorldType::Pvp);
    world.clock.round_nr = 100;
    let a = insert_player(&mut world, "alice");
    let b = insert_player(&mut world, "bob");
    world.player_join_party(a, 9);
    world.player_join_party(b, 9);
    world.player_leave_party(a);
    world.clock.round_nr = 104;
    assert!(world.player_is_attack_justified(b, a));
    // Green uses CheckFormer=false → no green after leave.
    assert_eq!(world.player_get_killing_mark(a, b), SkullType::None);
    world.clock.round_nr = 106;
    assert!(!world.player_is_attack_justified(b, a));
}

#[test]
fn check_affected_players_blocks_secure_unmarked() {
    let mut world = make_pvp_world(WorldType::Pvp);
    let pos = tfs_rust_common::Position::new(0, 0, 7);
    let a = insert_player(&mut world, "alice");
    let b = insert_player(&mut world, "bob");
    if let Some(k) = world.creatures.get_mut(a) {
        k.base_mut().position = pos;
    }
    if let Some(k) = world.creatures.get_mut(b) {
        k.base_mut().position = pos;
    }
    crate::test_support::ensure_walkable_tile(
        &mut world.map,
        pos,
        tfs_rust_common::ItemTypeId(100),
    );
    if let Some(tile) = world.map.get_tile_mut(pos) {
        *tile.body_mut().creatures_mut() = vec![a, b];
    }
    if let Some(p) = world.creatures.player_mut(a) {
        p.secure_mode = true;
    }
    assert!(!world.check_affected_players(a, pos));
    world.player_record_attack(b, a);
    assert!(world.check_affected_players(a, pos));
}

#[test]
fn encode_decode_murder_timestamps_roundtrip() {
    let now = 1_700_000_000i64;
    let mut ts = [0i64; 20];
    ts[18] = now - 10;
    ts[19] = now - 5;
    let csv = encode_murder_timestamps(&ts, now);
    assert_eq!(csv, format!("{},{}", now - 10, now - 5));
    let back = decode_murder_timestamps(&csv);
    assert_eq!(back[18], now - 10);
    assert_eq!(back[19], now - 5);
}

#[test]
fn white_skull_block_logout_uses_config_rounds() {
    let mut world = make_pvp_world(WorldType::Pvp);
    world.clock.round_nr = 50;
    let a = insert_player(&mut world, "alice");
    world.player_block_logout_white_skull(a, true);
    let Some(p) = world.creatures.player(a) else {
        panic!("missing");
    };
    assert_eq!(
        p.earliest_logout_round,
        50 + world.settings.pvp.white_skull_rounds()
    );
}

/// Player victim last-hit by a player killer; `assist` (player) out-damages the killer, and a
/// monster optionally out-damages both. Returns `(world, victim, assist)`.
fn death_marks_world(top_is_monster: bool) -> (GameWorld, CreatureId, CreatureId) {
    let mut world = make_pvp_world(WorldType::Pvp);
    world.mechanics.profile.pvp_rules = crate::formulas::PvpRules::CLASSIC;
    world.clock.round_nr = 100;
    let victim = insert_player(&mut world, "victim");
    let killer = insert_player(&mut world, "killer");
    let assist = insert_player(&mut world, "assist");
    let top = if top_is_monster {
        crate::test_support::insert_monster(
            &mut world,
            "rat",
            tfs_rust_common::Position::new(1, 0, 7),
            100,
        )
    } else {
        assist
    };
    let Some(kind) = world.creatures.get_mut(victim) else {
        panic!("missing victim");
    };
    let base = kind.base_mut();
    base.damage_map.add(killer, 10, 100);
    base.damage_map.add(assist, 20, 100);
    if top != assist {
        base.damage_map.add(top, 50, 100);
    }
    base.last_hit_by = Some(killer);
    (world, victim, assist)
}

fn has_murder_record(world: &GameWorld, id: CreatureId) -> bool {
    world
        .creatures
        .player(id)
        .is_some_and(|p| p.murder_timestamps.iter().any(|&t| t != 0))
}

#[test]
fn monster_top_damager_blocks_second_murder_record() {
    let (mut world, victim, assist) = death_marks_world(true);
    world.player_on_pvp_death_marks(victim);
    assert!(!has_murder_record(&world, assist));
}

#[test]
fn player_top_damager_gets_second_murder_record() {
    let (mut world, victim, assist) = death_marks_world(false);
    world.player_on_pvp_death_marks(victim);
    assert!(has_murder_record(&world, assist));
}

#[test]
fn unjustified_points_count_down_to_the_red_skull() {
    let mut p = crate::test_support::test_player("Killer", tfs_rust_common::Position::new(1, 1, 7));
    let now = 100 * 86_400;
    p.push_murder_timestamp(now - 2 * 86_400);
    p.push_murder_timestamp(now - 60);
    let spans = [(86_400, 3), (7 * 86_400, 5), (30 * 86_400, 10)];
    let points = p.unjustified_points(now, spans);
    assert_eq!(points.spans, [(33, 2), (40, 3), (20, 8)]);
    assert_eq!(points.skull_days, 0);
    p.playerkiller_end = now + 86_401;
    assert_eq!(p.unjustified_points(now, spans).skull_days, 2);
}
