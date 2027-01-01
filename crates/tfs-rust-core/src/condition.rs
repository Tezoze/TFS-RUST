//! Active conditions and merge rules (TFS `Condition::addCondition` / `updateCondition` simplified).
//!
//! C++ reference: `condition.h`, `condition.cpp`.
//! 772 drunk stack: `moveuse.cc:1776-1782` beer/wine `SetTimer`; `crskill.cc:176-193` Process.

use tfs_rust_common::enums::ConditionType;

/// Payload for an active condition instance (mirrors major TFS condition subclasses).
#[derive(Debug, Clone, PartialEq)]
pub enum ConditionData {
    Damage {
        /// Total “strength” for merge comparison (higher replaces when same type+subId).
        /// For poison this is the damage *pool* that drains by the per-Event damage.
        /// For fire/energy this is the per-Event damage (fixed).
        total_rank: i32,
        /// 772 `TSkillPoison::FactorPercent` — per-mille drain rate (default 50 = 5% per Event).
        /// Clamped 10..1000 (`crskill.cc:1004-1010`). `0` = use default 50 (unused for fire/energy).
        /// C++ reference: `crskill.cc:977` `Range = (Cycle * FactorPercent) / 1000`.
        factor_percent: i32,
    },
    Speed {
        /// Flat speed delta (positive = haste, negative = paralyze).
        flat_delta: i32,
    },
    Outfit {
        /// Illusion lookType (creature look). `0` when using look_type_ex only.
        look_type: i32,
        /// Item illusion lookTypeEx (TFS `outfit.lookTypeEx` / XML `item=`).
        look_type_ex: u16,
        /// Head, body, legs and feet of the new look; `None` keeps the creature's own.
        colors: Option<[u8; 4]>,
    },
    Light {
        level: u8,
        color: u8,
    },
    Regeneration {
        health_gain: i32,
        /// Interval between HP ticks (ms). `0` → no HP regen from this condition.
        health_ticks_ms: u32,
        mana_gain: i32,
        /// Interval between mana ticks (ms). `0` → no mana regen from this condition.
        mana_ticks_ms: u32,
        health_elapsed_ms: u32,
        mana_elapsed_ms: u32,
    },
    Soul {
        per_tick: i32,
    },
    Attributes {
        melee: i16,
        shielding: i16,
        distance: i16,
        magic: i16,
    },
    SpellCooldown {
        spell_id: u16,
    },
    SpellGroupCooldown {
        group: u8,
    },
    Generic {
        /// Merge key for idempotence tests; larger `ticks` wins on refresh.
        ticks: i32,
    },
    /// 8.4 buff spells and 8.0 skill potions ([`SpellBuff`]).
    SpellBuff(Box<SpellBuff>),
}

/// Buff shows the "strengthened" icon (8.4 party and stance buffs).
pub const BUFF_STRENGTHENED: u8 = 1;
/// No weapon swings and no attack spells or runes (Protector, Swift Foot).
pub const BUFF_NO_ATTACK: u8 = 2;
/// No spells or runes at all (Protector).
pub const BUFF_NO_SPELLS: u8 = 4;
/// No healing, support or supply spells or runes (Sharpshooter).
pub const BUFF_NO_SUPPORT_SPELLS: u8 = 8;

/// Timed skill, magic level, speed and regeneration changes from an 8.4 buff spell or an
/// 8.0 skill potion. The timer is the condition's: `Cycle` seconds, an `Event` every
/// round, the effect gone at `Cycle == 0`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SpellBuff {
    /// Flat change per combat skill, indexed like `Player::mdact_skills`.
    pub skills: [i32; 7],
    /// Flat magic level change.
    pub magic: i32,
    /// Flat speed change (go units, like `ConditionData::Speed`).
    pub speed: i32,
    /// `BUFF_*` bits.
    pub flags: u8,
    /// Hit points healed every `regen_interval` rounds while the player is fed.
    pub regen_hp: i32,
    pub regen_interval: i32,
    /// Rounds left until the next regeneration tick.
    pub regen_countdown: i32,
    /// Server time the restrictions in `flags` end.
    pub ends_ms: u64,
}

impl SpellBuff {
    /// A buff lasting `seconds` (one `ProcessSkills` round each) from `now_ms`.
    pub fn condition(self, sub_id: u32, seconds: i32, now_ms: u64) -> ActiveCondition {
        let seconds = seconds.max(1);
        let buff = Self {
            ends_ms: now_ms.saturating_add(seconds as u64 * 1000),
            ..self
        };
        ActiveCondition::new(
            0,
            sub_id,
            ConditionType::Attributes,
            ConditionData::SpellBuff(Box::new(buff)),
            Some(seconds),
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActiveCondition {
    pub id: u32,
    pub sub_id: u32,
    pub ctype: ConditionType,
    pub data: ConditionData,
    /// 772 `TSkill::Cycle` — DoT Events remaining (`crskill.cc:179-196`).
    pub timer_rounds_left: Option<i32>,
    /// 772 `TSkill::Count` — `ProcessSkills` countdown to next Event (`crskill.cc:186-193`).
    /// `0` with [`Self::skill_max_count`] `0` means “not initialized” (filled on first tick).
    pub skill_count: i32,
    /// 772 `TSkill::MaxCount` — Event interval in ProcessSkills rounds (fire=8, energy=10, poison=3).
    pub skill_max_count: i32,
    /// 7.9 slime poison (`Game.damage` with `DAMAGE_NONLETHAL`): the poison ends instead of
    /// dealing the hit that would kill.
    pub non_lethal: bool,
    /// The ticks are not halved between players (`CombatParams::full_player_damage`). Not saved: a
    /// loaded condition has no attacker, so nothing halves it.
    pub full_player_damage: bool,
}

impl ActiveCondition {
    /// New condition with optional timer rounds (defaults applied on first tick when `None`).
    pub fn new(
        id: u32,
        sub_id: u32,
        ctype: ConditionType,
        data: ConditionData,
        timer_rounds_left: Option<i32>,
    ) -> Self {
        Self {
            id,
            sub_id,
            ctype,
            data,
            timer_rounds_left,
            skill_count: 0,
            skill_max_count: 0,
            non_lethal: false,
            full_player_damage: false,
        }
    }

    /// 772 `SetTimer(skill, Cycle, Count, MaxCount, …)` — `crmain.cc:589-610`.
    pub fn with_skill_timer(mut self, count: i32, max_count: i32) -> Self {
        self.skill_count = count.max(0);
        self.skill_max_count = max_count.max(0);
        self
    }

    /// View the 772 `(Cycle, Count, MaxCount)` fields as a [`crate::skill_timer::SkillTimer`].
    pub fn skill_timer(&self) -> crate::skill_timer::SkillTimer {
        crate::skill_timer::SkillTimer {
            cycle: self.timer_rounds_left.unwrap_or(0),
            count: self.skill_count,
            max_count: self.skill_max_count,
        }
    }

    /// Write back after [`crate::skill_timer::SkillTimer::process`].
    pub fn set_skill_timer(&mut self, t: crate::skill_timer::SkillTimer) {
        self.timer_rounds_left = Some(t.cycle);
        self.skill_count = t.count;
        self.skill_max_count = t.max_count;
    }

    /// 772 `TSkill::TimerValue() > 0` — `Some(0)` is the post-last-Event tick before removal.
    /// `None` (no Cycle) stays active.
    pub fn skill_effect_active(&self) -> bool {
        self.timer_rounds_left != Some(0)
    }
}

/// 772 `TSkillBase::SetTimer` list order (`crskill.cc:1206-1247`): `DelTimer` swap-and-pops
/// the skill's old entry out of `TimerList`, then the new timer is appended at the end.
pub fn set_timer_swap_pop(list: &mut Vec<ActiveCondition>, incoming: ActiveCondition) {
    if let Some(i) = list
        .iter()
        .position(|c| c.ctype == incoming.ctype && c.sub_id == incoming.sub_id)
    {
        take_timer(list, i);
    }
    list.push(incoming);
}

/// Insert or merge with an existing condition of the same `(ctype, sub_id)`.
// C++ reference: `ConditionDamage::addCondition`, `ConditionGeneric::addCondition`.
pub fn add_condition_merge(list: &mut Vec<ActiveCondition>, incoming: ActiveCondition) {
    let pos = list
        .iter()
        .position(|c| c.ctype == incoming.ctype && c.sub_id == incoming.sub_id);
    if let Some(i) = pos {
        if keeps_running(&list[i], &incoming) {
            // The caller never gets to `SetTimer`: the running timer keeps its place too.
            return;
        }
        if in_772_timer_list(incoming.ctype) {
            // 7.72 `TSkillBase::SetTimer` is `DelTimer` (the last timer takes the freed
            // slot) then an append (`crskill.c`), so a re-armed timer moves to the end of
            // the list and `ProcessSkills` runs it after the others.
            let mut merged = take_timer(list, i);
            merge_into(&mut merged, &incoming);
            list.push(merged);
        } else {
            merge_into(&mut list[i], &incoming);
        }
    } else {
        if is_illusion_timer(&incoming) {
            // One illusion timer (skill 16) for invisibility and a changed look alike.
            del_timers(list, is_illusion_timer);
        }
        list.push(incoming);
    }
}

/// Runs as the illusion skill's timer, unlike the invisibility of a stealth ring, which
/// lasts as long as the ring is worn.
fn is_illusion_timer(c: &ActiveCondition) -> bool {
    matches!(c.ctype, ConditionType::Outfit | ConditionType::Invisible)
        && c.timer_rounds_left.is_some()
}

/// A running condition that the new one does not touch: a poison at least as strong
/// (`Damage > TimerValue()`), a brighter light, a look that still has time left
/// (`CreatureIllusion`).
fn keeps_running(running: &ActiveCondition, incoming: &ActiveCondition) -> bool {
    use ConditionData::{Damage, Outfit};
    match (&running.data, &incoming.data) {
        (Damage { total_rank: a, .. }, Damage { total_rank: b, .. }) => {
            running.ctype == ConditionType::Poison && b <= a
        }
        (Outfit { .. }, Outfit { .. }) => {
            running.ctype == ConditionType::Outfit
                && running.timer_rounds_left.is_some_and(|n| n > 0)
        }
        _ => running.is_brighter_than(incoming),
    }
}

/// Takes the condition at `i` out. For a skill timer the last one takes the freed slot
/// (`TSkillBase::DelTimer`); logout block and the like are not in that list, so they do not
/// change the order of the timers.
pub(crate) fn take_timer(list: &mut Vec<ActiveCondition>, i: usize) -> ActiveCondition {
    if in_772_timer_list(list[i].ctype)
        && let Some(last) = list.iter().rposition(|c| in_772_timer_list(c.ctype))
    {
        list.swap(i, last);
        return list.remove(last);
    }
    list.remove(i)
}

/// `TSkillBase::DelTimer` for every condition that `gone` names.
pub(crate) fn del_timers(list: &mut Vec<ActiveCondition>, gone: impl Fn(&ActiveCondition) -> bool) {
    while let Some(i) = list.iter().position(&gone) {
        take_timer(list, i);
    }
}

/// Conditions that mirror a 7.72 skill timer (`TSkillBase::TimerList`, `crskill.c`).
/// Logout block, mutes, exhaustion and the like are rounds counters outside that list.
fn in_772_timer_list(ctype: ConditionType) -> bool {
    matches!(
        ctype,
        ConditionType::Poison
            | ConditionType::Fire
            | ConditionType::Energy
            | ConditionType::Haste
            | ConditionType::Paralyze
            | ConditionType::Outfit
            | ConditionType::Invisible
            | ConditionType::Light
            | ConditionType::ManaShield
            | ConditionType::Drunk
            | ConditionType::Attributes
    )
}

impl ActiveCondition {
    /// `Enlight` (`magic.c`): a light weaker than what is left of the running one does nothing.
    pub(crate) fn is_brighter_than(&self, incoming: &Self) -> bool {
        matches!(
            (&self.data, &incoming.data),
            (ConditionData::Light { level: running, .. }, ConditionData::Light { level: new, .. })
                if new < running
        )
    }
}

fn merge_into(existing: &mut ActiveCondition, incoming: &ActiveCondition) {
    use ConditionData::*;

    match (&mut existing.data, &incoming.data) {
        (
            Damage {
                total_rank: a,
                factor_percent: fa,
            },
            Damage {
                total_rank: b,
                factor_percent: fb,
            },
        ) => {
            if *b > *a {
                *a = *b;
                *fa = *fb;
                existing.id = incoming.id;
            }
        }
        (Speed { flat_delta: a }, Speed { flat_delta: b }) => {
            // Stronger haste wins for positive; stronger slow for negative (more negative).
            let incoming_stronger = if *a >= 0 && *b >= 0 {
                *b > *a
            } else if *a <= 0 && *b <= 0 {
                *b < *a
            } else {
                b.abs() > a.abs()
            };
            if incoming_stronger || *a == *b {
                *a = *b;
                existing.id = incoming.id;
            }
        }
        (Generic { ticks: a }, Generic { ticks: b }) => {
            if *b >= *a {
                *a = *b;
                existing.id = incoming.id;
            }
        }
        _ => {
            // Fallback: replace payload if incoming id matches “newer” convention (higher id).
            if incoming.id >= existing.id {
                existing.data = incoming.data.clone();
                existing.id = incoming.id;
                if incoming.timer_rounds_left.is_some() {
                    existing.timer_rounds_left = incoming.timer_rounds_left;
                }
            }
        }
    }

    if incoming.timer_rounds_left.is_some() {
        existing.timer_rounds_left = incoming.timer_rounds_left;
    }
    // Refresh 772 Count/MaxCount when re-applying fire/energy DoT (unconditional re-arm).
    if incoming.skill_max_count > 0 {
        existing.skill_count = incoming.skill_count;
        existing.skill_max_count = incoming.skill_max_count;
        existing.full_player_damage = incoming.full_player_damage;
    }
}

/// 772 beer/wine cap — `moveuse.cc:1780` `DrunkLevel < 5`.
pub const DRINK_DRUNK_MAX_LEVEL: u32 = 5;
/// 772 beer/wine `SetTimer` Count/MaxCount — `moveuse.cc:1781`.
pub const DRINK_DRUNK_INTERVAL: i32 = 120;

/// 772 beer/wine `SetTimer(SKILL_DRUNKEN, DrunkLevel+1, 120, 120, -1)` (`moveuse.cc:1776-1782`).
///
/// Lua `addCondition(CONDITION_DRUNK)` uses this stack. Ignores `CONDITION_PARAM_DRUNKENNESS`
/// / ticks. Spell-drunk stays Power-gated in `idle_stimulus` (`magic.cc:283-285`).
/// Returns whether Cycle increased.
pub fn apply_drink_drunk_stack(list: &mut Vec<ActiveCondition>, drunkenness: &mut u32) -> bool {
    if *drunkenness >= DRINK_DRUNK_MAX_LEVEL {
        return false;
    }
    *drunkenness += 1;
    let cycle = *drunkenness as i32;
    if let Some(i) = list.iter().position(|c| c.ctype == ConditionType::Drunk) {
        let mut cond = take_timer(list, i);
        cond.skill_count = DRINK_DRUNK_INTERVAL;
        cond.skill_max_count = DRINK_DRUNK_INTERVAL;
        cond.timer_rounds_left = Some(cycle);
        list.push(cond);
    } else {
        list.push(
            ActiveCondition::new(
                0,
                0,
                ConditionType::Drunk,
                ConditionData::Generic { ticks: 0 },
                Some(cycle),
            )
            .with_skill_timer(DRINK_DRUNK_INTERVAL, DRINK_DRUNK_INTERVAL),
        );
    }
    true
}

/// One `ProcessSkills` round for `SKILL_DRUNKEN` (`crskill.cc:176-193`).
///
/// Check `Count <= 0` before decrement (period `MaxCount+1`). Cycle (`drunkenness`)
/// steps on Event. Returns `true` when Cycle is already 0 at entry (Expired).
pub fn tick_drunk_skill(drunkenness: &mut u32, cond: &mut ActiveCondition) -> bool {
    let mut timer = cond.skill_timer();
    match timer.process() {
        crate::skill_timer::TimerStep::Expired => {
            *drunkenness = 0;
            cond.set_skill_timer(timer);
            true
        }
        crate::skill_timer::TimerStep::Event => {
            cond.set_skill_timer(timer);
            *drunkenness = timer.cycle.max(0) as u32;
            false
        }
        crate::skill_timer::TimerStep::Idle => {
            cond.set_skill_timer(timer);
            false
        }
    }
}

/// Per-tick DoT damage for an elemental field condition (B4.6), profile-driven.
///
/// Maps a fire/energy [`ConditionType`] to its `(Event damage, MaxCount interval)` from the
/// active [`MechanicsProfile`] (or a Tier-2 `getConditionTick` override). Returns `None` for
/// condition types without a profiled DoT spec (poison decays differently; haste/paralyze are
/// speed, not DoT).
///
/// C++ reference: 772 `TSkillBurning::Event` / `TSkill::Process` MaxCount
/// (`tibia-game-master/src/crskill.cc:179-196,1064,1090`); TFS `ConditionDamage` domain.
pub fn dot_tick_for_condition(
    profile: &crate::formulas::MechanicsProfile,
    hooks: &crate::formulas::FormulaHooks,
    ctype: ConditionType,
    round: i32,
) -> Option<(i32, i32)> {
    use crate::combat::math::{DotElement, condition_tick};
    match ctype {
        ConditionType::Fire => Some(condition_tick(profile, hooks, DotElement::Fire, round)),
        ConditionType::Energy => Some(condition_tick(profile, hooks, DotElement::Energy, round)),
        _ => None,
    }
}

/// Applying the same merge twice is equivalent to applying it once (for supported variants).
/// Rounds between two events of an 8.1 condition (TibiaWiki "Freezing" rev 217330: "loses 8
/// hit points every 4 turns").
const ELEMENTAL_INTERVAL: i32 = 4;
/// Hit points per freezing event (same page).
const FREEZING_DAMAGE: i32 = 8;
/// Growth of a curse per event, per mille. The wiki as of 8.60 ("Cursed" rev 218853): it
/// "starts at a low number like 1 and each turn it will increase a fixed %", with the percent
/// depending on the monster; 20% is TFS's.
const CURSE_GROWTH: i32 = 1200;

/// A monster's freezing or curse that takes `total` hit points in all.
pub fn elemental_from_total(ctype: ConditionType, total: i32) -> ActiveCondition {
    let total = total.max(1);
    let (rank, factor, events) = if ctype == ConditionType::Cursed {
        let g = f64::from(CURSE_GROWTH) / 1000.0;
        let events = (1.0 + f64::from(total) * (g - 1.0)).ln() / g.ln();
        (total, CURSE_GROWTH, events.ceil() as i32)
    } else {
        let events = total.saturating_add(FREEZING_DAMAGE - 1) / FREEZING_DAMAGE;
        (FREEZING_DAMAGE, 0, events)
    };
    ActiveCondition {
        id: 0,
        sub_id: 0,
        ctype,
        data: ConditionData::Damage {
            total_rank: rank,
            factor_percent: factor,
        },
        timer_rounds_left: Some(events.max(1)),
        skill_count: ELEMENTAL_INTERVAL,
        skill_max_count: ELEMENTAL_INTERVAL,
        non_lethal: false,
        full_player_damage: false,
    }
}

/// The damage of one event of an 8.1 condition with `events_left` events to come, this one
/// included. Without a growth `total_rank` is the damage of every event; with one it is the
/// damage still to come, dealt in growing steps.
pub fn elemental_event(data: &mut ConditionData, events_left: i32) -> i32 {
    let ConditionData::Damage {
        total_rank,
        factor_percent,
    } = data
    else {
        return 0;
    };
    if *factor_percent <= 1000 {
        return *total_rank;
    }
    let dmg = if events_left <= 1 {
        *total_rank
    } else {
        let g = f64::from(*factor_percent) / 1000.0;
        let first =
            f64::from(*total_rank) * (g - 1.0) / (tfs_rust_common::powi(g, events_left) - 1.0);
        (first.round() as i32).max(1).min(*total_rank)
    };
    *total_rank -= dmg;
    dmg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outfit_recast_does_not_refresh_running_timer() {
        let mut v = vec![ActiveCondition::new(
            1,
            0,
            ConditionType::Outfit,
            ConditionData::Outfit {
                look_type: 10,
                look_type_ex: 0,
                colors: None,
            },
            Some(5),
        )];
        add_condition_merge(
            &mut v,
            ActiveCondition::new(
                2,
                0,
                ConditionType::Outfit,
                ConditionData::Outfit {
                    look_type: 99,
                    look_type_ex: 0,
                    colors: None,
                },
                Some(20),
            ),
        );
        assert_eq!(v[0].timer_rounds_left, Some(5));
        assert!(matches!(
            v[0].data,
            ConditionData::Outfit { look_type: 10, .. }
        ));
    }

    #[test]
    fn generic_merge_idempotent() {
        let mut v = vec![ActiveCondition {
            id: 1,
            sub_id: 0,
            ctype: ConditionType::Pz,
            data: ConditionData::Generic { ticks: 100 },
            timer_rounds_left: None,
            skill_count: 0,
            skill_max_count: 0,
            non_lethal: false,
            full_player_damage: false,
        }];
        let again = ActiveCondition {
            id: 2,
            sub_id: 0,
            ctype: ConditionType::Pz,
            data: ConditionData::Generic { ticks: 100 },
            timer_rounds_left: None,
            skill_count: 0,
            skill_max_count: 0,
            non_lethal: false,
            full_player_damage: false,
        };
        add_condition_merge(&mut v, again.clone());
        let one = v.clone();
        add_condition_merge(&mut v, again);
        assert_eq!(one, v);
    }

    #[test]
    fn dot_tick_uses_profile_and_skips_non_dot() {
        use tfs_rust_common::ProtocolVersion;
        let m = crate::formulas::Mechanics::for_version(ProtocolVersion::V772);
        // Fire 10/8, energy 25/10 from the profile.
        assert_eq!(
            dot_tick_for_condition(&m.profile, &m.hooks, ConditionType::Fire, 0),
            Some((10, 8))
        );
        assert_eq!(
            dot_tick_for_condition(&m.profile, &m.hooks, ConditionType::Energy, 0),
            Some((25, 10))
        );
        // Non-DoT conditions have no profiled tick.
        assert_eq!(
            dot_tick_for_condition(&m.profile, &m.hooks, ConditionType::Haste, 0),
            None
        );
        assert_eq!(
            dot_tick_for_condition(&m.profile, &m.hooks, ConditionType::Pz, 0),
            None
        );
    }

    #[test]
    fn drink_drunk_stack_levels_count_and_cap() {
        let mut list = Vec::new();
        let mut level = 0u32;
        assert!(apply_drink_drunk_stack(&mut list, &mut level));
        assert_eq!(level, 1);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].skill_count, DRINK_DRUNK_INTERVAL);
        assert_eq!(list[0].skill_max_count, DRINK_DRUNK_INTERVAL);

        assert!(apply_drink_drunk_stack(&mut list, &mut level));
        assert_eq!(level, 2);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].skill_count, DRINK_DRUNK_INTERVAL);

        for _ in 2..DRINK_DRUNK_MAX_LEVEL {
            assert!(apply_drink_drunk_stack(&mut list, &mut level));
        }
        assert_eq!(level, DRINK_DRUNK_MAX_LEVEL);
        list[0].skill_count = 40;
        assert!(!apply_drink_drunk_stack(&mut list, &mut level));
        assert_eq!(level, DRINK_DRUNK_MAX_LEVEL);
        assert_eq!(list[0].skill_count, 40, "cap 5 does not refresh Count");
    }

    #[test]
    fn tick_drunk_skill_steps_cycle_after_interval() {
        let mut list = Vec::new();
        let mut level = 0u32;
        apply_drink_drunk_stack(&mut list, &mut level);
        apply_drink_drunk_stack(&mut list, &mut level);
        assert_eq!(level, 2);

        for _ in 0..DRINK_DRUNK_INTERVAL {
            assert!(!tick_drunk_skill(&mut level, &mut list[0]));
        }
        assert_eq!(level, 2);
        assert_eq!(list[0].skill_count, 0);

        assert!(!tick_drunk_skill(&mut level, &mut list[0]));
        assert_eq!(level, 1, "Event at MaxCount+1 (121) ticks");
        assert_eq!(list[0].skill_count, DRINK_DRUNK_INTERVAL);
    }

    /// Slime is `Damage(NULL, 200, DAMAGE_POISON_PERIODIC)` (`moveuse.cc:1789`).
    /// Re-arm only when the new damage is strictly stronger (`crmain.cc:587`).
    #[test]
    fn slime_poison_replaces_only_weaker() {
        let slime = ActiveCondition::new(
            2,
            0,
            ConditionType::Poison,
            ConditionData::Damage {
                total_rank: 200,
                factor_percent: 50,
            },
            Some(200),
        )
        .with_skill_timer(3, 3);

        let mut strong = vec![
            ActiveCondition::new(
                1,
                0,
                ConditionType::Poison,
                ConditionData::Damage {
                    total_rank: 250,
                    factor_percent: 50,
                },
                Some(250),
            )
            .with_skill_timer(3, 3),
        ];
        add_condition_merge(&mut strong, slime.clone());
        assert!(matches!(
            strong[0].data,
            ConditionData::Damage {
                total_rank: 250,
                ..
            }
        ));
        assert_eq!(strong[0].id, 1);
        assert_eq!(strong[0].timer_rounds_left, Some(250));

        let mut equal = vec![
            ActiveCondition::new(
                1,
                0,
                ConditionType::Poison,
                ConditionData::Damage {
                    total_rank: 200,
                    factor_percent: 50,
                },
                Some(200),
            )
            .with_skill_timer(3, 3),
        ];
        add_condition_merge(&mut equal, slime.clone());
        assert_eq!(equal[0].id, 1);

        let mut weak = vec![
            ActiveCondition::new(
                1,
                0,
                ConditionType::Poison,
                ConditionData::Damage {
                    total_rank: 100,
                    factor_percent: 50,
                },
                Some(100),
            )
            .with_skill_timer(3, 3),
        ];
        add_condition_merge(&mut weak, slime);
        assert!(matches!(
            weak[0].data,
            ConditionData::Damage {
                total_rank: 200,
                ..
            }
        ));
        assert_eq!(weak[0].skill_count, 3);
        assert_eq!(weak[0].skill_max_count, 3);
        assert_eq!(weak[0].timer_rounds_left, Some(200));
    }

    #[test]
    fn a_curse_starts_low_grows_and_deals_its_total() {
        for total in [1, 7, 30, 260, 954] {
            let mut cond = elemental_from_total(ConditionType::Cursed, total);
            let events = cond.timer_rounds_left.unwrap();
            let hits: Vec<i32> = (1..=events)
                .rev()
                .map(|left| elemental_event(&mut cond.data, left))
                .collect();
            assert_eq!(hits.iter().sum::<i32>(), total);
            assert!(hits[0] <= 1, "{hits:?}");
            assert!(hits.windows(2).all(|w| w[0] <= w[1]), "{hits:?}");
        }
        let mut ice = elemental_from_total(ConditionType::Freezing, 160);
        assert_eq!(ice.timer_rounds_left, Some(20));
        assert_eq!(elemental_event(&mut ice.data, 20), 8);
        assert_eq!(elemental_event(&mut ice.data, 1), 8);
    }
}
