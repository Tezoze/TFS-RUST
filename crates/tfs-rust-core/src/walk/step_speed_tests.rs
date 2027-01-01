use std::time::{Duration, Instant};

use super::walk_timing::{
    WalkSpeedRole, calculated_step_speed_tfs, get_event_step_ticks, get_step_duration,
    get_step_duration_ms_with_direction, walk_timing_speed, wire_step_speed,
};
use crate::Monster;
use crate::creature::CreatureKind;
use crate::formulas::{Mechanics, linear_go_effective_speed};
use crate::test_world::support::test_player;
use tfs_rust_common::enums::Direction;
use tfs_rust_common::{Position, ProtocolVersion};

/// Anchors from `src/creature.cpp` `Creature::getStepDuration` (`floor((A*log((step/2)+B)+C)+0.5)`).
#[test]
fn calculated_step_speed_matches_tfs_creature_cpp() {
    assert_eq!(calculated_step_speed_tfs(10), 1);
    assert_eq!(calculated_step_speed_tfs(220), 278);
    assert_eq!(calculated_step_speed_tfs(400), 464);
    assert_eq!(calculated_step_speed_tfs(1500), 1137);
}

/// 772 wire sends `GetSpeed()` = `2*GoStrength+80` for ALL creatures (`sending.cc:265`).
#[test]
fn wire_step_speed_772_player_is_effective_get_speed() {
    let p = test_player("Walker", Position::new(100, 100, 7));
    let mut base = p.base;
    base.speed = 220;
    base.base_speed = 220;
    let mech = Mechanics::for_version(ProtocolVersion::V772);
    // Decompile `sending.cc:265`: SendWord(GetSpeed()) = 2*220+80 = 520.
    assert_eq!(wire_step_speed(WalkSpeedRole::Player, &base, &mech), 520);
    assert_eq!(walk_timing_speed(WalkSpeedRole::Player, &base, &mech), 520);
}

/// 772 player GoStrength scales with level (decompile `TSkillAdd::Advance`,
/// `crskill.cc:667` with `AddLevel=1` from `human.mon:27`): `base + (level-1)`.
/// Wire sends `GetSpeed()` = `2*go+80` (`sending.cc:265`).
#[test]
fn wire_step_speed_772_player_scales_with_level() {
    let mech = Mechanics::for_version(ProtocolVersion::V772);
    // Use base_speed=220 to match the pre-PC-0 hardcoded constant; the
    // shipped vocations.lua has base_speed=70, but the level-scaling shape
    // is what this test verifies.
    let profile = crate::creature::vocation::VocationProfile {
        base_speed: 220,
        ..crate::creature::vocation::VocationProfile::none_vocation()
    };
    // Decompile shape: GoStrength = 220 + (level-1); wire = 2*go+80.
    for (level, expected_go) in [(1, 220), (2, 221), (8, 227), (50, 269)] {
        let go = crate::creature::vocation::base_walk_speed(
            crate::formulas::StepSpeedModel::LinearGo,
            &profile,
            level,
            false,
        );
        assert_eq!(go, expected_go, "level {level}");
        let mut base = test_player("Walker", Position::new(100, 100, 7)).base;
        base.speed = go;
        base.base_speed = go;
        let expected_wire = (2 * go + 80) as u16;
        assert_eq!(
            wire_step_speed(WalkSpeedRole::Player, &base, &mech),
            expected_wire,
            "level {level}"
        );
    }
}

/// GM `PlayerFlag_SetMaxSpeed` pins base speed to 1500. With
/// `playerSpeed = "classic"`, wire sends `2*1500+80 = 3080`.
#[test]
fn wire_step_speed_772_set_max_speed() {
    let p = test_player("Walker", Position::new(100, 100, 7));
    let mut base = p.base;
    base.speed = 1500;
    base.base_speed = 1500;
    let mut mech = Mechanics::for_version(ProtocolVersion::V772);
    mech.profile.player_speed_model = crate::formulas::PlayerSpeedModel::Classic772;
    assert_eq!(wire_step_speed(WalkSpeedRole::Player, &base, &mech), 3080);
}

/// 1098 GM `PlayerFlag_SetMaxSpeed` wire holds the clamped GoStrength (codec halves it).
#[test]
fn wire_step_speed_1098_set_max_speed() {
    let p = test_player("Walker", Position::new(100, 100, 7));
    let mut base = p.base;
    base.speed = 1500;
    base.base_speed = 1500;
    let mech = Mechanics::for_version(ProtocolVersion::V1098);
    assert_eq!(wire_step_speed(WalkSpeedRole::Player, &base, &mech), 1500);
}

/// 772 monster wire matches TVP `getStepSpeed()` — wolf GoStrength 42 → 164 on wire.
#[test]
fn wire_step_speed_772_monster_is_effective_get_speed() {
    let mut base = test_player("Wolf", Position::new(100, 100, 7)).base;
    base.speed = 42;
    base.base_speed = 42;
    let mech = Mechanics::for_version(ProtocolVersion::V772);
    let kind = CreatureKind::Monster(Monster::new(base.clone(), Position::new(0, 0, 7)));
    assert_eq!(
        wire_step_speed(WalkSpeedRole::MonsterOrNpc, &base, &mech),
        164
    );
    assert_eq!(get_step_duration(&kind, &base, 150, &mech), 950);
}

/// Monster `NotifyGo` is `2×Go+80` on every client version (`crmain.cc:484`).
/// Player 1098 duration stays on the TFS log arm.
#[test]
fn monster_step_duration_matches_across_versions() {
    let mut base = test_player("Wolf", Position::new(100, 100, 7)).base;
    base.speed = 42;
    base.base_speed = 42;
    base.health = 20;
    let monster = CreatureKind::Monster(Monster::new(base.clone(), Position::new(0, 0, 7)));
    let mech772 = Mechanics::for_version(ProtocolVersion::V772);
    let mech1098 = Mechanics::for_version(ProtocolVersion::V1098);
    let ms772 = get_step_duration(&monster, &base, 150, &mech772);
    let ms1098 = get_step_duration(&monster, &base, 150, &mech1098);
    assert_eq!(ms772, 950);
    assert_eq!(ms1098, ms772);
    let diag772 =
        get_step_duration_ms_with_direction(&monster, &base, Direction::NorthEast, 150, &mech772);
    let diag1098 =
        get_step_duration_ms_with_direction(&monster, &base, Direction::NorthEast, 150, &mech1098);
    assert_eq!(diag772, 2750);
    assert_eq!(diag1098, diag772);
    let player = CreatureKind::Player(test_player("Walker", Position::new(100, 100, 7)));
    let player_ms = get_step_duration(&player, &base, 150, &mech1098);
    assert_ne!(
        player_ms, ms1098,
        "1098 player step duration stays on the profile log arm"
    );
}

/// 1098 wire payload is halved in codec; neutral struct holds full GoStrength before `/2`.
#[test]
fn wire_step_speed_1098_player_is_clamped_go() {
    let p = test_player("Walker", Position::new(100, 100, 7));
    let mut base = p.base;
    base.speed = 220;
    base.base_speed = 220;
    let mech = Mechanics::for_version(ProtocolVersion::V1098);
    assert_eq!(wire_step_speed(WalkSpeedRole::Player, &base, &mech), 220);
}

/// The 10.98 client works a step out with its logarithmic law: it has to take as long there as
/// on the server, whose creatures walk at `2×Go+80`.
#[test]
fn wire_step_speed_1098_creature_steps_as_long_as_on_the_server() {
    let mech = Mechanics::for_version(ProtocolVersion::V1098);
    let mut base = test_player("Dragon", Position::new(100, 100, 7)).base;
    for go in [-20, 1, 27, 45, 100, 300] {
        base.base_speed = go;
        let sent = wire_step_speed(WalkSpeedRole::MonsterOrNpc, &base, &mech);
        let in_client = super::walk_timing::calculated_step_speed_tfs(i32::from(sent)) as i32;
        let here = 2 * go + 80;
        assert!((here..here + 4).contains(&in_client), "{go}: {in_client}");
    }
}

/// Overdue `addEventWalk(true)` (walk_delay <= 0) returns `1` ms to trigger step immediately.
#[test]
fn event_step_ticks_overdue_only_delay_returns_one_ms() {
    let p = test_player("Walker", Position::new(100, 100, 7));
    let mut base = p.base.clone();
    base.speed = 220;
    base.base_speed = 220;
    base.last_step_ground_speed = 150;
    base.last_step_cost = 1;
    let mech = Mechanics::for_version(ProtocolVersion::V1098);
    let kind = CreatureKind::Player(p);
    let step_ms = get_step_duration(&kind, &base, 150, &mech);
    base.last_step = Some(Instant::now() - Duration::from_millis((step_ms + 10) as u64));
    let ticks = get_event_step_ticks(&kind, &base, true, 150, None, Instant::now(), &mech, None);
    assert_eq!(ticks, 1);
}

#[test]
fn event_step_ticks_fresh_only_delay_returns_one_ms() {
    let p = test_player("Walker", Position::new(100, 100, 7));
    let mut base = p.base.clone();
    base.speed = 220;
    base.base_speed = 220;
    base.last_step = None;
    let mech = Mechanics::for_version(ProtocolVersion::V772);
    let kind = CreatureKind::Player(p);
    let ticks = get_event_step_ticks(&kind, &base, true, 150, None, Instant::now(), &mech, None);
    assert_eq!(ticks, 1);
}

/// 772 wolf GoStrength 42 → `GetSpeed` 164; `NotifyGo` quantizes to `Beat` (50 ms).
#[test]
fn linear_go_step_duration_matches_notify_go() {
    let p = test_player("Wolf", Position::new(100, 100, 7));
    let mut base = p.base;
    base.speed = 42;
    base.base_speed = 42;
    let mech = Mechanics::for_version(ProtocolVersion::V772);
    assert_eq!(linear_go_effective_speed(42), 164);
    let kind = CreatureKind::Monster(Monster::new(base.clone(), Position::new(0, 0, 7)));
    assert_eq!(get_step_duration(&kind, &base, 150, &mech), 950);
    assert_eq!(get_step_duration(&kind, &base, 150, &mech) % 50, 0);
}

/// Same-floor diagonal waits `Waypoints * 3` before the beat ceil (`cract.cc:1586–1595`).
/// Wolf Go 42, ground 150: cardinal `(150*1000)/164 = 914` → 950; diagonal
/// `(450*1000)/164 = 2743` → 2750.
#[test]
fn linear_go_diagonal_step_duration_is_three_waypoints() {
    use tfs_rust_common::enums::Direction;
    let p = test_player("Wolf", Position::new(100, 100, 7));
    let mut base = p.base;
    base.speed = 42;
    base.base_speed = 42;
    let mech = Mechanics::for_version(ProtocolVersion::V772);
    let kind = CreatureKind::Monster(Monster::new(base.clone(), Position::new(0, 0, 7)));
    let cardinal = get_step_duration_ms_with_direction(&kind, &base, Direction::East, 150, &mech);
    let diagonal =
        get_step_duration_ms_with_direction(&kind, &base, Direction::NorthEast, 150, &mech);
    assert_eq!(cardinal, 950);
    assert_eq!(diagonal, 2750);
}

/// 1098 — TFS log curve; durations quantize to 50 ms beat.
#[test]
fn tfs_log_step_duration_quantizes_to_beat() {
    let p = test_player("Stepper", Position::new(100, 100, 7));
    let mech = Mechanics::for_version(ProtocolVersion::V1098);
    let kind = CreatureKind::Player(p.clone());

    for &speed in &[120i32, 200, 220, 350, 500] {
        let mut base = p.base.clone();
        base.speed = speed;
        base.base_speed = speed;
        let d = get_step_duration(&kind, &base, 150, &mech);
        assert_eq!(
            d % 50,
            0,
            "1098 duration must be a multiple of 50 (speed {speed})"
        );
    }
}

/// B1.3 — a registered Tier-2 `getStepDuration` overrides the native curve entirely.
#[test]
fn tier2_step_duration_hook_overrides_native() {
    use crate::formulas::{FormulaHooks, MechanicsProfile};
    let lua = mlua::Lua::new();
    lua.load("function getStepDuration(speed, ground, diagonal) return 1234 end")
        .exec()
        .unwrap();
    let mech = Mechanics {
        profile: MechanicsProfile::for_version(ProtocolVersion::V1098),
        hooks: FormulaHooks::from_lua_for_test(lua),
    };
    let p = test_player("Hooked", Position::new(100, 100, 7));
    let kind = CreatureKind::Player(p.clone());
    assert_eq!(get_step_duration(&kind, &p.base, 150, &mech), 1234);
}

/// Completed-step wait: same-floor diagonal is ×3, floor change stays ×1.
/// Player Go 220 → speed 520. Cardinal `(150*1000)/520 = 288` → 300.
/// Diagonal `(450*1000)/520 = 865` → 900. Cost 2 must not double the stair cooldown.
#[test]
fn linear_go_completed_step_diagonal_is_three_waypoints() {
    use super::walk_timing::get_walk_delay_logical;
    let p = test_player("Walker", Position::new(100, 100, 7));
    let mut base = p.base.clone();
    base.speed = 220;
    base.base_speed = 220;
    base.last_step_ground_speed = 150;
    base.last_step_server_ms = Some(0);
    let mech = Mechanics::for_version(ProtocolVersion::V772);
    let kind = CreatureKind::Player(p);

    let mut base_cardinal = base.clone();
    base_cardinal.last_step_cost = 1;
    let delay_cardinal = get_walk_delay_logical(&kind, &base_cardinal, 0, &mech);

    let mut base_diagonal = base.clone();
    base_diagonal.last_step_cost = 3;
    let delay_diagonal = get_walk_delay_logical(&kind, &base_diagonal, 0, &mech);

    let mut base_zchange = base;
    base_zchange.last_step_cost = 2;
    let delay_zchange = get_walk_delay_logical(&kind, &base_zchange, 0, &mech);

    assert_eq!(delay_cardinal, 300, "cardinal completed step = 300 ms");
    assert_eq!(delay_diagonal, 900, "same-floor diagonal = 900 ms");
    assert_eq!(delay_zchange, 300, "floor change stays one waypoint");

    // A diagonal stair changes both axes and Z. `DiagonalMove` is false.
    use super::walk_timing::notify_go_waypoint_cost;
    assert_eq!(
        notify_go_waypoint_cost(Position::new(100, 100, 7), Position::new(101, 101, 7)),
        3
    );
    assert_eq!(
        notify_go_waypoint_cost(Position::new(100, 100, 7), Position::new(101, 101, 6)),
        1
    );
}

/// 1098 log arm scales waypoints before the ceil. Speed 220, ground 150:
/// cardinal 539 → 550; diagonal 1618 → 1650. Floor change stays 550.
#[test]
fn tfs_log_player_diagonal_is_three_waypoints() {
    use super::walk_timing::get_walk_delay_logical;
    let p = test_player("Walker", Position::new(100, 100, 7));
    let mut base = p.base.clone();
    base.speed = 220;
    base.base_speed = 220;
    base.last_step_ground_speed = 150;
    base.last_step_server_ms = Some(0);
    let mech = Mechanics::for_version(ProtocolVersion::V1098);
    let kind = CreatureKind::Player(p);

    let cardinal = get_step_duration_ms_with_direction(&kind, &base, Direction::East, 150, &mech);
    let diagonal =
        get_step_duration_ms_with_direction(&kind, &base, Direction::NorthEast, 150, &mech);
    assert_eq!(cardinal, 550);
    assert_eq!(diagonal, 1650);

    let mut base_cardinal = base.clone();
    base_cardinal.last_step_cost = 1;
    let delay_cardinal = get_walk_delay_logical(&kind, &base_cardinal, 0, &mech);
    let mut base_diagonal = base.clone();
    base_diagonal.last_step_cost = 3;
    let delay_diagonal = get_walk_delay_logical(&kind, &base_diagonal, 0, &mech);
    let mut base_zchange = base;
    base_zchange.last_step_cost = 2;
    let delay_zchange = get_walk_delay_logical(&kind, &base_zchange, 0, &mech);
    assert_eq!(delay_cardinal, 550);
    assert_eq!(delay_diagonal, 1650);
    assert_eq!(delay_zchange, 550);
}

/// Phase 3 reachability guard (`docs/772_FLOOR_CHANGE_DESYNC.md` §16.3):
/// 1098 uses `areInRange<1,1,0>` (dz==0) — z-changes are teleports.
/// 772 uses `NotifyGo`'s adjacent condition (dz ≤ 1) — adjacent z-changes use
/// `SendFloors`/`SendRow` via `send_move_creature_player`, NOT the teleport path.
/// The both-axes+z diagonal case IS reachable for 772 (e.g. diagonal stair-step
/// with dx=1, dy=1, dz=1) — it routes through `send_move_creature_player`'s
/// z-change branch, which has a row-ordering divergence from 772 `NotifyGo`
/// (§16.3). This is accepted because the row content is correct; only the
/// sequence differs, and the 772 client applies rows to viewport edges
/// sequentially so the sequence matters but the desync is minor and
/// self-correcting (same mechanism as same-z double-shift, §1).
#[test]
fn era_aware_teleport_detection_routes_z_changes_correctly() {
    use super::{are_in_range_1_1_0, are_in_range_1_1_1, is_adjacent_move};
    use tfs_rust_common::Position;
    use tfs_rust_common::ProtocolVersion;
    use tfs_rust_net::codec::Codec;

    // 1098: dz==0 required — z-changes are teleports.
    assert!(are_in_range_1_1_0(
        Position::new(100, 100, 7),
        Position::new(101, 101, 7),
    ));
    assert!(!are_in_range_1_1_0(
        Position::new(100, 100, 7),
        Position::new(101, 101, 8),
    ));
    assert!(!are_in_range_1_1_0(
        Position::new(100, 100, 7),
        Position::new(100, 100, 8),
    ));

    // 772: dz ≤ 1 allowed — adjacent z-changes use SendFloors/SendRow.
    assert!(are_in_range_1_1_1(
        Position::new(100, 100, 7),
        Position::new(101, 101, 8),
    ));
    assert!(are_in_range_1_1_1(
        Position::new(100, 100, 7),
        Position::new(100, 100, 8),
    ));
    // 772: dz > 1 is still a teleport.
    assert!(!are_in_range_1_1_1(
        Position::new(100, 100, 7),
        Position::new(100, 100, 9),
    ));

    // Era- and client-aware dispatch:
    //   1098 → dz==0 (z-changes are teleports)
    //   772 real client → dz ≤ 1 (adjacent z-changes use SendFloors/SendRow)
    //   772 OTClient → dz==0 (TVP contract — z-changes are teleports)
    let codec_1098 = Codec::from_version(ProtocolVersion::V1098).unwrap();
    let codec_772 = Codec::from_version(ProtocolVersion::V772).unwrap();
    let z_change = (Position::new(100, 100, 7), Position::new(100, 100, 8));
    assert!(
        !is_adjacent_move(&codec_1098, false, z_change.0, z_change.1),
        "1098: z-change is teleport"
    );
    assert!(
        is_adjacent_move(&codec_772, false, z_change.0, z_change.1),
        "772 real client: adjacent z-change is NOT teleport"
    );
    assert!(
        !is_adjacent_move(&codec_772, true, z_change.0, z_change.1),
        "772 OTClient: z-change is teleport (TVP contract)"
    );
}
