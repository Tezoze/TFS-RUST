//! 772 `TSkill::Process` — `(Cycle, Count, MaxCount)` timer for spell conditions.
//!
//! C++ reference: `crskill.cc:176-193` `TSkill::Process`; `SetTimer` call sites
//! `magic.cc:2288,2308,2336,2349,3431,3501,3511,3516,4250`.

use tfs_rust_common::enums::ConditionType;
use tfs_rust_lua::ConditionApplySpec;

/// 772 `TSkill` Cycle / Count / MaxCount (`crskill.cc:176-193`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SkillTimer {
    pub cycle: i32,
    pub count: i32,
    pub max_count: i32,
}

/// One `ProcessSkills` step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerStep {
    Idle,
    Event,
    Expired,
}

impl SkillTimer {
    /// `TSkill::Process` (`crskill.cc:176-193`).
    ///
    /// `Cycle == 0` at entry → Expired (CheckState / remove). Last Event leaves
    /// `Cycle == 0` in the list for one more tick (L11).
    pub fn process(&mut self) -> TimerStep {
        if self.cycle == 0 {
            return TimerStep::Expired;
        }
        if self.count <= 0 {
            self.count = self.max_count;
            let range = if self.cycle < 0 { 1 } else { -1 };
            self.cycle += range;
            TimerStep::Event
        } else {
            self.count -= 1;
            TimerStep::Idle
        }
    }

    /// ProcessSkills ticks until `Expired` (inclusive of the expiry tick).
    ///
    /// `remaining = count + cycle * (max_count + 1) - max_count + 1` when MaxCount > 0.
    /// When MaxCount is 0 the timer is a simple Cycle countdown (Infight / legacy blobs).
    pub fn remaining_process_ticks(&self) -> i32 {
        if self.cycle <= 0 {
            return 0;
        }
        if self.max_count <= 0 {
            return self.cycle;
        }
        self.count + self.cycle * (self.max_count + 1) - self.max_count + 1
    }
}

/// Mana shield and invisibility (`magic.cc:2288,2308`).
const SHIELD_SECONDS: i32 = 200;
/// Haste (`magic.cc:3431`) and paralysis (`magic.cc:4250`).
const HASTE_SECONDS: i32 = 33;
const PARALYZE_SECONDS: i32 = 11;
/// `utevo lux` (`magic.cc:3511`).
const LIGHT_SECONDS: i32 = 500;
/// The Count of the go-strength timers.
const SPEED_COUNT: i32 = 10;

/// A go-strength timer of `seconds`: a timer of Cycle `c` and Count `n` lasts `c * (n + 1)`
/// rounds. 7.72 uses a Count of 10 (haste 3, strong haste 2, paralyze 1); what does not fit
/// runs as one long cycle.
pub fn speed_timer(seconds: i32) -> SkillTimer {
    let (cycle, count) = if seconds % (SPEED_COUNT + 1) == 0 {
        (seconds / (SPEED_COUNT + 1), SPEED_COUNT)
    } else {
        (1, seconds - 1)
    };
    SkillTimer {
        cycle,
        count,
        max_count: count,
    }
}

/// `SetTimer(SKILL_LIGHT, Radius, Duration/Radius, Duration/Radius)` (`magic.cc:2336`): the
/// light loses one square at a time.
pub fn light_timer(radius: u8, seconds: i32) -> SkillTimer {
    let cycle = i32::from(radius.max(1));
    let count = seconds / cycle;
    SkillTimer {
        cycle,
        count,
        max_count: count,
    }
}

/// True for conditions that use [`SkillTimer::process`] (not Infight / Outfit / YellTicks).
pub fn uses_skill_timer_process(ctype: ConditionType) -> bool {
    matches!(
        ctype,
        ConditionType::Fire
            | ConditionType::Energy
            | ConditionType::Haste
            | ConditionType::Paralyze
            | ConditionType::Light
            | ConditionType::Invisible
            | ConditionType::ManaShield
            | ConditionType::Drunk
    )
}

/// The timer of a haste, paralysis, light, invisibility or mana shield of a script, with the
/// time the script gives (`CONDITION_PARAM_TICKS`) or the 7.72 time. `None`: another condition.
pub fn arm_from_spec(ctype: ConditionType, spec: &ConditionApplySpec) -> Option<SkillTimer> {
    let seconds = |default: i32| {
        if spec.ticks > 0 {
            spec.ticks.saturating_add(999) / 1000
        } else {
            default
        }
    };
    match ctype {
        ConditionType::Haste => Some(speed_timer(seconds(HASTE_SECONDS))),
        ConditionType::Paralyze => Some(speed_timer(seconds(PARALYZE_SECONDS))),
        ConditionType::ManaShield | ConditionType::Invisible => {
            let count = seconds(SHIELD_SECONDS);
            Some(SkillTimer {
                cycle: 1,
                count,
                max_count: count,
            })
        }
        ConditionType::Light => {
            let radius = spec.light_level.clamp(0, 255) as u8;
            Some(light_timer(radius, seconds(LIGHT_SECONDS)))
        }
        _ => None,
    }
}

/// The timer of a condition loaded with a character. The save only has the rounds left
/// ([`SkillTimer::remaining_process_ticks`]); the timer made here ends after just as many.
/// `light` is the radius the light still had.
pub fn resume(ctype: ConditionType, remaining: i32, light: u8) -> SkillTimer {
    if remaining <= 0 {
        return SkillTimer::default();
    }
    // Rounds before the last cycle ends, and rounds of a whole cycle.
    let rounds = (remaining - 2).max(0);
    let period = match ctype {
        ConditionType::Haste | ConditionType::Paralyze => SPEED_COUNT + 1,
        ConditionType::Light => {
            let radius = i32::from(light.max(1));
            (rounds + radius) / radius
        }
        _ => rounds + 1,
    };
    SkillTimer {
        cycle: rounds / period + 1,
        count: rounds % period,
        max_count: period - 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_until_expired(mut t: SkillTimer) -> (i32, i32) {
        let mut last_event = 0;
        let mut expired = 0;
        for tick in 1..=10_000 {
            match t.process() {
                TimerStep::Event => last_event = tick,
                TimerStep::Expired => {
                    expired = tick;
                    break;
                }
                TimerStep::Idle => {}
            }
        }
        (last_event, expired)
    }

    #[test]
    fn haste_lasts_33_ticks() {
        let t = speed_timer(33);
        let (last_event, expired) = run_until_expired(t);
        assert_eq!(last_event, 33);
        assert_eq!(expired, 34);
    }

    #[test]
    fn strong_haste_lasts_22_ticks() {
        let t = speed_timer(22);
        let (last_event, expired) = run_until_expired(t);
        assert_eq!(last_event, 22);
        assert_eq!(expired, 23);
    }

    #[test]
    fn paralyze_rune_11_ticks() {
        let t = speed_timer(11);
        let (last_event, expired) = run_until_expired(t);
        assert_eq!(last_event, 11);
        assert_eq!(expired, 12);
    }

    #[test]
    fn manashield_expires_at_202() {
        let t = scripted(ConditionType::ManaShield, 0);
        let (last_event, expired) = run_until_expired(t);
        assert_eq!(last_event, 201);
        assert_eq!(expired, 202);
    }

    #[test]
    fn invisibility_last_event_at_201() {
        let t = scripted(ConditionType::Invisible, 0);
        let (last_event, expired) = run_until_expired(t);
        assert_eq!(last_event, 201);
        assert_eq!(expired, 202);
    }

    #[test]
    fn utevo_lux_shrinks_every_84_total_504() {
        let mut t = light_timer(6, 500);
        assert_eq!(t.cycle, 6);
        assert_eq!(t.count, 83);
        let mut shrinks = Vec::new();
        for tick in 1..=600 {
            match t.process() {
                TimerStep::Event => shrinks.push((tick, t.cycle)),
                TimerStep::Expired => {
                    assert_eq!(shrinks.last().copied(), Some((504, 0)));
                    assert_eq!(tick, 505);
                    return;
                }
                TimerStep::Idle => {}
            }
        }
        panic!("utevo lux did not expire; shrinks={shrinks:?}");
    }

    #[test]
    fn drunk_event_every_duration_plus_one() {
        let mut t = SkillTimer {
            cycle: 1,
            count: 120,
            max_count: 120,
        };
        let (last_event, expired) = run_until_expired(t);
        assert_eq!(last_event, 121);
        assert_eq!(expired, 122);
        t = SkillTimer {
            cycle: 1,
            count: 120,
            max_count: 120,
        };
        for _ in 0..120 {
            assert_eq!(t.process(), TimerStep::Idle);
        }
        assert_eq!(t.process(), TimerStep::Event);
        assert_eq!(t.cycle, 0);
    }

    #[test]
    fn remaining_process_ticks_fresh_haste_is_34() {
        let t = speed_timer(33);
        assert_eq!(t.remaining_process_ticks(), 34);
    }

    fn scripted(ctype: ConditionType, ticks: i32) -> SkillTimer {
        let spec = ConditionApplySpec {
            ticks,
            light_level: 8,
            ..Default::default()
        };
        arm_from_spec(ctype, &spec).expect("a timed condition")
    }

    #[test]
    fn a_speed_timer_lasts_its_seconds() {
        let timer = |cycle, count| SkillTimer {
            cycle,
            count,
            max_count: count,
        };
        assert_eq!(speed_timer(33), timer(3, 10), "haste");
        assert_eq!(speed_timer(22), timer(2, 10), "strong haste");
        assert_eq!(speed_timer(11), timer(1, 10), "paralyze");
        assert_eq!(speed_timer(5), timer(1, 4), "charge");
        for seconds in 1..200 {
            assert_eq!(run_until_expired(speed_timer(seconds)).0, seconds);
        }
    }

    #[test]
    fn a_script_sets_the_time() {
        for (ctype, seconds, rounds) in [
            (ConditionType::Haste, 60, 60),
            (ConditionType::Paralyze, 5, 5),
            (ConditionType::ManaShield, 20, 21),
            (ConditionType::Invisible, 600, 601),
            (ConditionType::Light, 1000, 1008),
        ] {
            let (last_event, _) = run_until_expired(scripted(ctype, seconds * 1000));
            assert_eq!(last_event, rounds, "{ctype:?}");
        }
    }

    #[test]
    fn a_loaded_timer_ends_when_the_saved_one_would() {
        for (ctype, saved) in [
            (ConditionType::Haste, speed_timer(33)),
            (ConditionType::Haste, speed_timer(60)),
            (ConditionType::Paralyze, speed_timer(11)),
            (
                ConditionType::ManaShield,
                scripted(ConditionType::ManaShield, 0),
            ),
            (
                ConditionType::Invisible,
                scripted(ConditionType::Invisible, 20_000),
            ),
            (ConditionType::Light, light_timer(6, 500)),
            (ConditionType::Light, light_timer(9, 2000)),
        ] {
            let mut saved = saved;
            while saved.cycle > 0 {
                let remaining = saved.remaining_process_ticks();
                let loaded = resume(ctype, remaining, saved.cycle as u8);
                assert_eq!(
                    run_until_expired(loaded).1,
                    remaining,
                    "{ctype:?} {saved:?}"
                );
                if ctype == ConditionType::Light {
                    assert_eq!(loaded.cycle, saved.cycle, "radius of {saved:?}");
                }
                saved.process();
            }
        }
    }
}
