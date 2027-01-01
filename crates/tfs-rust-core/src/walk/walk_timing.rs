//! Walk speed and step timing — TFS `Creature::getStepDuration`, `getWalkDelay`, `getEventStepTicks`.
//!
//! - `Creature::getStepSpeed` / `getStepDuration` / `getWalkDelay` / `getEventStepTicks` — `creature.cpp` (~1485–1547).
//! - `Player::getStepSpeed` clamp — `player.h` `PLAYER_MIN_SPEED` / `PLAYER_MAX_SPEED`.
//! - 772 `NotifyGo` — `cract.cc:1472`, `:1584–1595` (same-floor diagonal `Waypoints *= 3`).

use std::time::Instant;

use tfs_rust_common::enums::Direction;

use crate::condition::ConditionData;
use crate::creature::CreatureKind;

const SPEED_A: f64 = 857.36; // creature.h
const SPEED_B: f64 = 261.29;
const SPEED_C: f64 = -4795.01;

/// TFS `Player::getStepSpeed` clamp (`player.h` `PLAYER_MIN_SPEED` / `PLAYER_MAX_SPEED`).
const PLAYER_MIN_SPEED: i32 = 10;
const PLAYER_MAX_SPEED: i32 = 1500;

/// TFS `Creature::getSpeed` — vocation GoStrength (`base_speed`) + equip `var_speed`
/// + active haste/paralyze conditions (`creature.h`).
///
/// Prefer `base_speed` over `speed` so haste baked into `speed` by an older
/// `recompute_speed_from_conditions` does not double-count with the condition loop.
fn creature_effective_speed_for_step(base: &crate::creature::CreatureBase) -> i32 {
    let go = if base.base_speed != 0 {
        base.base_speed
    } else {
        base.speed
    };
    let mut s = go + base.var_speed;
    for c in &base.active_conditions {
        if !c.skill_effect_active() {
            continue;
        }
        match &c.data {
            ConditionData::Speed { flat_delta } => s += flat_delta,
            // 8.4 Sharpshooter slows the paladin.
            ConditionData::SpellBuff(b) => s += b.speed,
            _ => {}
        }
    }
    s
}

/// Player vs non-player for walk speed (mirrors `step_speed_for_walk` without a full `CreatureKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WalkSpeedRole {
    Player,
    MonsterOrNpc,
}

/// Public alias for hot-path callers outside this module (debug logging).
pub(crate) fn go_strength_for_walk_pub(
    role: WalkSpeedRole,
    base: &crate::creature::CreatureBase,
    mech: &crate::formulas::Mechanics,
) -> i32 {
    go_strength_for_walk(role, base, mech)
}

fn go_strength_for_walk(
    role: WalkSpeedRole,
    base: &crate::creature::CreatureBase,
    mech: &crate::formulas::Mechanics,
) -> i32 {
    let raw = creature_effective_speed_for_step(base);
    match role {
        WalkSpeedRole::Player => match mech.profile.step_speed {
            // TFS `Player::getStepSpeed` clamps linear speed (`src/player.h`).
            crate::formulas::StepSpeedModel::TfsLog => {
                raw.clamp(PLAYER_MIN_SPEED, PLAYER_MAX_SPEED)
            }
            // 772 `GetSpeed` = `2*Get()+80` even when paralyze MDAct drives Go negative
            // (`magic.cc:2282`, Act−20 → speed 40). Clamping here made that 80.
            crate::formulas::StepSpeedModel::LinearGo => raw,
        },
        WalkSpeedRole::MonsterOrNpc => raw,
    }
}

/// TFS `getStepSpeed` — `Player::getStepSpeed` clamp vs base `Creature::getStepSpeed` (`creature.h`, `player.h`).
fn step_speed_for_walk(
    kind: &CreatureKind,
    base: &crate::creature::CreatureBase,
    mech: &crate::formulas::Mechanics,
) -> i32 {
    let role = match kind {
        CreatureKind::Player(_) => WalkSpeedRole::Player,
        CreatureKind::Monster(_) | CreatureKind::Npc(_) => WalkSpeedRole::MonsterOrNpc,
    };
    go_strength_for_walk(role, base, mech)
}

/// Speed for walk timers and protocol `step_speed` (GoStrength vs 772 `GetSpeed`).
pub(crate) fn walk_timing_speed(
    role: WalkSpeedRole,
    base: &crate::creature::CreatureBase,
    mech: &crate::formulas::Mechanics,
) -> i32 {
    let go = go_strength_for_walk(role, base, mech);
    match mech.profile.step_speed {
        crate::formulas::StepSpeedModel::LinearGo => linear_go_speed_from_profile(go, mech),
        crate::formulas::StepSpeedModel::TfsLog => go,
    }
}

fn tfs_retail_log_speed(go: i32) -> i32 {
    if f64::from(go) <= -SPEED_B {
        return 1;
    }
    let half = f64::from(go / 2);
    let raw = SPEED_A * (half + SPEED_B).ln() + SPEED_C;
    (raw + 0.5).floor() as i32
}

/// GoStrength where the balanced curve leaves the classic line: level 251, speed 720.
const BALANCED_ANCHOR_GO: i32 = 320;
/// How fast the curve flattens above the anchor. The gain per GoStrength point starts at 1,
/// so the curve leaves the classic line without a kink, and is 1/2 this far above the anchor.
const BALANCED_SOFTNESS: f64 = 120.0;

/// GoStrength the balanced speed model walks at. Classic up to the anchor, paralyze included;
/// above it the excess grows as `softness * ln(1 + excess / softness)`.
fn balanced_softened_go(go: i32) -> i32 {
    if go <= BALANCED_ANCHOR_GO {
        return go;
    }
    let excess = f64::from(go - BALANCED_ANCHOR_GO);
    let softened = BALANCED_SOFTNESS * (1.0 + excess / BALANCED_SOFTNESS).ln();
    BALANCED_ANCHOR_GO + softened.floor() as i32
}

fn linear_go_speed_from_profile(go: i32, mech: &crate::formulas::Mechanics) -> i32 {
    use crate::formulas::PlayerSpeedModel;
    match mech.profile.player_speed_model {
        PlayerSpeedModel::EraDefault | PlayerSpeedModel::Classic772 => {
            crate::formulas::linear_go_effective_speed(go)
        }
        PlayerSpeedModel::Retail1098 => tfs_retail_log_speed(go).max(1),
        PlayerSpeedModel::BalancedLog => {
            crate::formulas::linear_go_effective_speed(balanced_softened_go(go))
        }
    }
}

pub(crate) fn walk_timing_speed_kind(
    kind: &CreatureKind,
    base: &crate::creature::CreatureBase,
    mech: &crate::formulas::Mechanics,
) -> i32 {
    let role = match kind {
        CreatureKind::Player(_) => WalkSpeedRole::Player,
        CreatureKind::Monster(_) | CreatureKind::Npc(_) => WalkSpeedRole::MonsterOrNpc,
    };
    walk_timing_speed(role, base, mech)
}

/// Protocol `AddCreature` speed byte(s).
///
/// - **1098** — players: their speed; codec halves on wire (`getStepSpeed()/2`,
///   `protocolgame.cpp`). Monsters and NPCs walk at `2*GoStrength+80` here too, so they get the
///   number whose step in the client's logarithmic law takes as long.
/// - **772** — `GetSpeed()` = `2*GoStrength+80` for ALL creatures (`sending.cc:265` AddCreature,
///   `sending.cc:1041` SendCreatureSpeed). No player-vs-monster distinction in the decompile.
///   e.g. player GoStrength 369 → wire **818**; wolf GoStrength 42 → wire **164**.
///
/// Server walk timers also use [`walk_timing_speed`] (same effective speed on 772).
pub(crate) fn wire_step_speed(
    role: WalkSpeedRole,
    base: &crate::creature::CreatureBase,
    mech: &crate::formulas::Mechanics,
) -> u16 {
    let wire = match mech.profile.step_speed {
        crate::formulas::StepSpeedModel::LinearGo => walk_timing_speed(role, base, mech),
        crate::formulas::StepSpeedModel::TfsLog => {
            let go = go_strength_for_walk(role, base, mech);
            match role {
                WalkSpeedRole::Player => go,
                WalkSpeedRole::MonsterOrNpc => {
                    log_law_speed(crate::formulas::linear_go_effective_speed(go))
                }
            }
        }
    };
    wire.max(0).min(i32::from(u16::MAX)) as u16
}

/// The speed whose [`calculated_step_speed_tfs`] is at least `step_speed`.
fn log_law_speed(step_speed: i32) -> i32 {
    let half = ((f64::from(step_speed) - SPEED_C) / SPEED_A).exp() - SPEED_B;
    2 * (half.ceil() as i32)
}

/// TFS `Creature::getStepDuration()` — `creature.cpp` (uses `floor((A*log(...) + C) + 0.5)` and integer `stepSpeed/2`).
pub(crate) fn calculated_step_speed_tfs(step_speed: i32) -> u32 {
    if f64::from(step_speed) <= -SPEED_B {
        return 1;
    }
    // C++ uses integer division: `(stepSpeed / 2) + speedB` inside `log`.
    let half = f64::from(step_speed / 2);
    let raw = SPEED_A * (half + SPEED_B).ln() + SPEED_C;
    let cs = (raw + 0.5).floor() as i32;
    cs.max(1) as u32
}

fn walk_quantizer_ms(mech: &crate::formulas::Mechanics) -> i64 {
    match mech.profile.step_speed {
        // 772 `NotifyGo` — `ceil(Delay/Beat)*Beat` (`cract.cc:1532-1534`).
        crate::formulas::StepSpeedModel::LinearGo => i64::from(mech.profile.beat_ms.max(1)),
        // 1098 / TVP wire animation grid.
        crate::formulas::StepSpeedModel::TfsLog => i64::from(mech.profile.step_beat_ms.max(1)),
    }
}

#[inline]
fn ceil_to_walk_quantizer(raw_ms: i64, quantizer_ms: i64) -> i64 {
    ((raw_ms + quantizer_ms - 1) / quantizer_ms) * quantizer_ms
}

/// Same-floor diagonal waypoint multiplier (`cract.cc:1472`, `:1586–1587`).
///
/// `NotifyGo` sets `DiagonalMove` when both axes change and Z does not, then
/// `Waypoints *= 3` before `(Waypoints * 1000) / GetSpeed()`. A floor change is
/// not diagonal. The client frame end is a separate timer and does not shorten
/// `EarliestWalkTime`.
fn waypoint_step_cost_for_direction(dir: Direction) -> u32 {
    match dir {
        Direction::NorthEast
        | Direction::NorthWest
        | Direction::SouthEast
        | Direction::SouthWest => 3,
        Direction::North | Direction::East | Direction::South | Direction::West => 1,
    }
}

/// `last_step_cost` 3 is a same-floor diagonal. Cost 2 is a floor change and stays ×1
/// so a stair does not double the cooldown.
fn completed_waypoint_cost(last_step_cost: u32) -> u32 {
    if last_step_cost == 3 { 3 } else { 1 }
}

/// Next queued step without popping — `walk_queue` is LIFO at the back (`creature.cpp` `listWalkDir`).
pub(crate) fn peek_next_walk_direction(base: &crate::creature::CreatureBase) -> Option<Direction> {
    base.walk_queue.back().copied()
}

fn uses_corpus_step_clock(kind: &CreatureKind) -> bool {
    matches!(kind, CreatureKind::Monster(_) | CreatureKind::Npc(_))
}

/// Monster/NPC `NotifyGo` on every client version — `(Waypoints * 1000) / (2×Go+80)`,
/// ceil to `Beat` (`crmain.cc:484`, `cract.cc:1586-1595`). Ignores `player_speed_model`
/// and `step_speed`. Players stay on the profile arm. A body killed this round takes its
/// time too: `GetSpeed` never asks for the hit points.
fn corpus_monster_step_ms(
    kind: &CreatureKind,
    base: &crate::creature::CreatureBase,
    ground_speed: u32,
    waypoint_cost: u32,
    mech: &crate::formulas::Mechanics,
) -> i64 {
    let go = step_speed_for_walk(kind, base, mech);
    let gs = if ground_speed == 0 { 150 } else { ground_speed };
    let waypoints = gs.saturating_mul(waypoint_cost.max(1));
    if let Some(ms) = mech.hooks.step_duration(go, gs as i32, waypoint_cost > 1) {
        return ms.max(1);
    }
    let eff = crate::formulas::linear_go_effective_speed(go);
    let delay = (i64::from(waypoints) * 1000) / i64::from(eff.max(1));
    ceil_to_walk_quantizer(delay, i64::from(mech.profile.beat_ms.max(1)))
}

/// 772 `NotifyGo` — `(Waypoints * 1000) / GetSpeed()`, ceil to `Beat` (`cract.cc:1592–1595`).
/// `waypoint_cost` is 3 for a same-floor diagonal (`Waypoints *= 3`).
fn linear_go_step_duration_ms(
    kind: &CreatureKind,
    base: &crate::creature::CreatureBase,
    ground_speed: u32,
    waypoint_cost: u32,
    mech: &crate::formulas::Mechanics,
) -> i64 {
    let go = step_speed_for_walk(kind, base, mech);
    let gs = if ground_speed == 0 { 150 } else { ground_speed };
    let waypoints = gs.saturating_mul(waypoint_cost.max(1));
    if let Some(ms) = mech.hooks.step_duration(go, gs as i32, waypoint_cost > 1) {
        return ms.max(1);
    }
    let eff = linear_go_speed_from_profile(go, mech);
    let delay = (i64::from(waypoints) * 1000) / i64::from(eff.max(1));
    ceil_to_walk_quantizer(delay, walk_quantizer_ms(mech))
}

/// 1098 log-speed step. Waypoints are scaled before the formula, same order as
/// `NotifyGo` (`Waypoints *= 3`, then the duration, then the beat ceil).
fn tfs_log_step_duration_ms(
    kind: &CreatureKind,
    base: &crate::creature::CreatureBase,
    ground_speed: u32,
    waypoint_cost: u32,
    mech: &crate::formulas::Mechanics,
) -> i64 {
    if base.health <= 0 {
        return 0;
    }
    let go = step_speed_for_walk(kind, base, mech);
    let gs = if ground_speed == 0 { 150 } else { ground_speed };
    let waypoints = gs.saturating_mul(waypoint_cost.max(1));
    if let Some(ms) = mech.hooks.step_duration(go, gs as i32, waypoint_cost > 1) {
        return ms.max(1);
    }
    let calculated_step_speed = calculated_step_speed_tfs(go);
    let duration = (1000.0 * f64::from(waypoints) / f64::from(calculated_step_speed)).floor();
    let beat_f = walk_quantizer_ms(mech) as f64;
    ((duration / beat_f).ceil() * beat_f) as i64
}

pub(crate) fn get_step_duration(
    kind: &CreatureKind,
    base: &crate::creature::CreatureBase,
    ground_speed: u32,
    mech: &crate::formulas::Mechanics,
) -> i64 {
    if base.health <= 0 {
        return 0;
    }
    if uses_corpus_step_clock(kind) {
        return corpus_monster_step_ms(kind, base, ground_speed, 1, mech);
    }
    let go = step_speed_for_walk(kind, base, mech);
    let gs = if ground_speed == 0 { 150 } else { ground_speed };

    // Tier-2 override (`getStepDuration(speed, ground)`) — one tile, already ceiled.
    // Directional waits go through `get_step_duration_ms_with_waypoint_cost`.
    if let Some(ms) = mech.hooks.step_duration(go, gs as i32, false) {
        return ms.max(1);
    }

    match mech.profile.step_speed {
        crate::formulas::StepSpeedModel::LinearGo => {
            linear_go_step_duration_ms(kind, base, ground_speed, 1, mech)
        }
        crate::formulas::StepSpeedModel::TfsLog => {
            tfs_log_step_duration_ms(kind, base, ground_speed, 1, mech)
        }
    }
}

/// Duration of the step that just completed.
///
/// Cost 3 is a same-floor diagonal. Cost 2 is a floor change and stays ×1 — multiplying
/// `last_step_cost` itself doubled the post-stair cooldown.
fn completed_step_duration_ms(
    kind: &CreatureKind,
    base: &crate::creature::CreatureBase,
    ground_speed: u32,
    mech: &crate::formulas::Mechanics,
) -> i64 {
    let cost = completed_waypoint_cost(base.last_step_cost);
    if uses_corpus_step_clock(kind) {
        return corpus_monster_step_ms(kind, base, ground_speed, cost, mech);
    }
    match mech.profile.step_speed {
        crate::formulas::StepSpeedModel::LinearGo => {
            linear_go_step_duration_ms(kind, base, ground_speed, cost, mech)
        }
        crate::formulas::StepSpeedModel::TfsLog => {
            tfs_log_step_duration_ms(kind, base, ground_speed, cost, mech)
        }
    }
}

/// Duration until the next queued step may fire. A diagonal direction waits ×3.
/// No queued direction is one waypoint (`get_step_duration`).
fn upcoming_step_duration_ms(
    kind: &CreatureKind,
    base: &crate::creature::CreatureBase,
    ground_speed: u32,
    next_direction: Option<Direction>,
    mech: &crate::formulas::Mechanics,
) -> i64 {
    match next_direction {
        Some(dir) => get_step_duration_ms_with_direction(kind, base, dir, ground_speed, mech),
        None => get_step_duration(kind, base, ground_speed, mech),
    }
}

/// `NotifyGo` delay for an already-known waypoint multiplier.
///
/// Pass 3 only for a same-floor diagonal (`cract.cc:1472`). A floor change is 1
/// even when the queued direction is diagonal, because `DiagonalMove` requires
/// `DestZ == OrigZ`.
pub(crate) fn get_step_duration_ms_with_waypoint_cost(
    kind: &CreatureKind,
    base: &crate::creature::CreatureBase,
    waypoint_cost: u32,
    ground_speed: u32,
    mech: &crate::formulas::Mechanics,
) -> i64 {
    if uses_corpus_step_clock(kind) {
        return corpus_monster_step_ms(kind, base, ground_speed, waypoint_cost, mech);
    }
    match mech.profile.step_speed {
        crate::formulas::StepSpeedModel::LinearGo => {
            linear_go_step_duration_ms(kind, base, ground_speed, waypoint_cost, mech)
        }
        crate::formulas::StepSpeedModel::TfsLog => {
            tfs_log_step_duration_ms(kind, base, ground_speed, waypoint_cost, mech)
        }
    }
}

/// Step duration from a facing. Same-floor callers can use the direction.
/// Floor changes must use [`get_step_duration_ms_with_waypoint_cost`] with cost 1.
pub(crate) fn get_step_duration_ms_with_direction(
    kind: &CreatureKind,
    base: &crate::creature::CreatureBase,
    direction: Direction,
    ground_speed: u32,
    mech: &crate::formulas::Mechanics,
) -> i64 {
    get_step_duration_ms_with_waypoint_cost(
        kind,
        base,
        waypoint_step_cost_for_direction(direction),
        ground_speed,
        mech,
    )
}

/// `NotifyGo` multiplier from the move that just landed (`cract.cc:1472`).
pub(crate) fn notify_go_waypoint_cost(
    old_pos: tfs_rust_common::Position,
    new_pos: tfs_rust_common::Position,
) -> u32 {
    completed_waypoint_cost(last_step_cost_for_move(old_pos, new_pos))
}

/// TFS `Creature::onCreatureMove` — `lastStepCost` (`creature.cpp` ~489–499).
pub(crate) fn last_step_cost_for_move(
    old_pos: tfs_rust_common::Position,
    new_pos: tfs_rust_common::Position,
) -> u32 {
    if old_pos.z != new_pos.z {
        2
    } else if (i32::from(old_pos.x) - i32::from(new_pos.x)).abs() >= 1
        && (i32::from(old_pos.y) - i32::from(new_pos.y)).abs() >= 1
    {
        3
    } else {
        1
    }
}

pub(crate) fn get_walk_delay(
    kind: &CreatureKind,
    base: &crate::creature::CreatureBase,
    now: Instant,
    mech: &crate::formulas::Mechanics,
) -> i64 {
    let Some(last) = base.last_step else {
        return 0;
    };
    let elapsed = now.saturating_duration_since(last);
    let gs = base.last_step_ground_speed;
    let gs = if gs == 0 { 150 } else { gs };
    let step_duration = completed_step_duration_ms(kind, base, gs, mech);
    let delay = step_duration - elapsed.as_millis() as i64;
    delay.max(0)
}

/// 772 walk delay using logical `ServerMilliseconds` (`cract.cc` / `MoveCreatures`).
pub(crate) fn get_walk_delay_logical(
    kind: &CreatureKind,
    base: &crate::creature::CreatureBase,
    server_ms: u64,
    mech: &crate::formulas::Mechanics,
) -> i64 {
    let Some(last) = base.last_step_server_ms else {
        return 0;
    };
    let elapsed = server_ms.saturating_sub(last) as i64;
    let gs = base.last_step_ground_speed;
    let gs = if gs == 0 { 150 } else { gs };
    let step_duration = completed_step_duration_ms(kind, base, gs, mech);
    let delay = step_duration - elapsed;
    delay.max(0)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn get_event_step_ticks(
    kind: &CreatureKind,
    base: &crate::creature::CreatureBase,
    only_delay: bool,
    ground_speed_next: u32,
    next_direction: Option<Direction>,
    now: Instant,
    mech: &crate::formulas::Mechanics,
    server_ms: Option<u64>,
) -> i64 {
    let walk_delay = match server_ms {
        Some(sm) => get_walk_delay_logical(kind, base, sm, mech),
        None => get_walk_delay(kind, base, now, mech),
    };
    if walk_delay > 0 {
        return walk_delay;
    }
    let step_duration =
        upcoming_step_duration_ms(kind, base, ground_speed_next, next_direction, mech);
    // TFS `getEventStepTicks(onlyDelay)` returns `1` when `getWalkDelay() <= 0` (`creature.cpp` ~1536–1546).
    if only_delay && step_duration > 0 {
        1
    } else {
        step_duration
    }
}

#[cfg(test)]
mod balanced_speed_tests {
    use super::{BALANCED_ANCHOR_GO, balanced_softened_go};
    use crate::formulas::linear_go_effective_speed;

    fn balanced_speed(go: i32) -> i32 {
        linear_go_effective_speed(balanced_softened_go(go))
    }

    #[test]
    fn classic_up_to_the_anchor() {
        for go in -200..=BALANCED_ANCHOR_GO {
            assert_eq!(balanced_speed(go), linear_go_effective_speed(go), "go {go}");
        }
        assert_eq!(balanced_speed(BALANCED_ANCHOR_GO), 720);
    }

    /// 7.72 paralyze drives GoStrength below zero (`magic.cc:2282`: -20 is speed 40).
    #[test]
    fn paralyze_keeps_its_classic_speed() {
        assert_eq!(balanced_speed(-20), 40);
        assert_eq!(balanced_speed(0), 80);
        assert_eq!(balanced_speed(-40), 1);
    }

    #[test]
    fn leaves_the_classic_line_without_a_kink() {
        // Just above the anchor a GoStrength point is still worth about one point.
        assert_eq!(
            balanced_softened_go(BALANCED_ANCHOR_GO + 1),
            BALANCED_ANCHOR_GO
        );
        assert_eq!(
            balanced_softened_go(BALANCED_ANCHOR_GO + 10),
            BALANCED_ANCHOR_GO + 9
        );
        assert_eq!(
            balanced_softened_go(BALANCED_ANCHOR_GO + 20),
            BALANCED_ANCHOR_GO + 18
        );
    }

    #[test]
    fn never_decreases_and_never_beats_classic() {
        let mut last = balanced_softened_go(BALANCED_ANCHOR_GO);
        for go in BALANCED_ANCHOR_GO + 1..=5000 {
            let now = balanced_softened_go(go);
            assert!(now >= last && now <= go, "go {go}: {last} -> {now}");
            last = now;
        }
    }

    /// The speeds that change a step on 150 ground (50 ms beat): 750, 1000 and 1500.
    #[test]
    fn step_tiers_by_level() {
        let at_level = |level: i32| balanced_speed(69 + level);
        assert_eq!(at_level(300), 802);
        assert!(at_level(266) < 750 && at_level(267) >= 750);
        assert!(at_level(516) < 1000 && at_level(517) >= 1000);
        assert!(at_level(3225) < 1500 && at_level(3226) >= 1500);
    }
}
