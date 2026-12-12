//! Era-tunable combat / skill / condition / spell formulas (Track B, Phase B4).
//!
//! Pure functions over [`MechanicsProfile`] (Tier-1 constants) + [`FormulaHooks`] (Tier-2 Lua
//! overrides). The combat *execution* loop is still a skeleton (`combat/mod.rs`, design §12.7/§12.9);
//! this module is the math it will call once wired, and is fully unit-testable today.
//!
//! **C++ reference — behavior/outcomes (772, clean-room R12):**
//! - Weapon damage `((rand%100+rand%100)/2) * Max * / 10000`, `Max = attack*(skill*5+50)` —
//!   `tibia-game-master/src/crskill.cc:535` `TSkillProbe::ProbeValue`, `crcombat.cc:219` `GetAttackDamage`.
//! - Fight modes: offensive `+20%` atk / `−40%` def; defensive `−40%` atk / `+80%` def —
//!   `crcombat.cc:222–227` (`GetAttackDamage`), `:250–256` (`GetDefendDamage`).
//! - Melee `Damage = max(0, Attack − Defense)`; randomized armor `(A/2)+rand%(A/2)` when `A>=2` —
//!   `crcombat.cc:649–653`, `:302–304` `GetArmorStrength`.
//! - Attack/defense cadence: 2000 ms each — `crcombat.cc:145,640` `DelayAttack(2000)`, `:241` defense gate.
//! - Level exp `(((L-6)*L+17)*L-12)/6 * Delta` — `crskill.cc:352` `TSkillLevel::GetExpForLevel`.
//! - Skill tries geometric `Delta * (b^(act-min) ... )`, `b = FactorPercent/1000` — `crskill.cc:483–499`.
//! - Spell damage `(2*level + 3*magicLevel)` % multiplier, flag clamps — `magic.cc:784` `ComputeDamage`.
//! - Exp distribution 20-slot proportional; PvP MaxLevel scale `(L*11)/10` — `crcombat.cc:891–934`.
//! - Condition ticks fire 10/8, energy 25/10 — `crskill.cc:1064,1090`.
//!
//! **C++ reference — structure (TFS 1.4.2 / 10.98):** repo-root `src/weapons.cpp`,
//! `creature.cpp:500–533` (`blockHit`), `vocation.cpp`, `condition.cpp:1330`, `spells.cpp`,
//! `player.cpp` (`getExpForLevel`).

use crate::formulas::{
    ArmorReduction, AttackTuning, ConditionTicks, DamageFormula, DamageProbeTuning, FightModes,
    FormulaHooks, LevelExpModel, MechanicsProfile,
};
use crate::sim_glibc_rand::GlibcRngState;

/// Player fight stance (`ATTACK_MODE_*` in CipSoft, `fightMode_t` in TFS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FightMode {
    Offensive,
    #[default]
    Balanced,
    Defensive,
}

impl FightMode {
    /// Wire byte from `0xA7` `FIGHT_MODES` (`raw_fight_mode`): 1 = offensive, 2 = balanced, 3 = defensive.
    /// Opcode is `0xA7` client→server (`receiving.cc` `FIGHT_MODES`); `0xA0` is the *server→client*
    /// `AddPlayerStats` opcode (see `tasks/player-combat-plan.md` §0.2).
    pub fn from_wire(raw: u8) -> Self {
        match raw {
            1 => Self::Offensive,
            3 => Self::Defensive,
            _ => Self::Balanced,
        }
    }

    /// Integer code passed to Tier-2 hooks (mirrors 772 `ATTACK_MODE_*`: 1/2/3).
    pub(crate) fn code(self) -> i32 {
        match self {
            Self::Offensive => 1,
            Self::Balanced => 2,
            Self::Defensive => 3,
        }
    }
}

// ---------------------------------------------------------------------------
// B4.1 — attack / defense cadence
// ---------------------------------------------------------------------------

/// Milliseconds between attacks.
///
/// `attack_speed_ms == 0` ⇒ use the vocation/weapon `vocation_attack_speed_ms` (`vocations.xml`
/// / TFS `getAttackSpeed`) for both eras.
/// A registered Tier-2 `getAttackSpeed(attacker_speed)` overrides both.
pub fn attack_speed_ms(
    profile: &MechanicsProfile,
    hooks: &FormulaHooks,
    vocation_attack_speed_ms: i32,
) -> i32 {
    if let Some(ms) = hooks.attack_speed(vocation_attack_speed_ms) {
        return ms.max(0);
    }
    if profile.attack_speed_ms == 0 {
        vocation_attack_speed_ms.max(0)
    } else {
        profile.attack_speed_ms as i32
    }
}

/// Defense re-roll gate in ms (`crcombat.cc:241` `EarliestDefendTime = LastDefendTime + 2000`).
pub fn defense_gate_ms(profile: &MechanicsProfile) -> i32 {
    profile.defense_gate_ms as i32
}

// ---------------------------------------------------------------------------
// B4.4 — fight-mode modifiers
// ---------------------------------------------------------------------------

/// Apply fight-mode scaling with 772 integer tenths (`crcombat.cc:222–227,250–256`).
///
/// `Max ± (Max * k) / 10` where `k = round((factor - 1) * 10)`. Matches decompile truncation
/// for classic ±20%/±40%/±80% ratios (e.g. defensive atk 7 → 5, not `floor(7*0.6)=4`).
/// Era-tunable `FightModes` floats still select `k` (1098 `defensive_atk=0.80` → −2/10).
fn apply_mode_integer_tenths(max_value: i32, factor: f64) -> i32 {
    let tenths = ((factor - 1.0) * 10.0).round() as i32;
    max_value.saturating_add(max_value.saturating_mul(tenths) / 10)
}

/// Apply the fight-mode attack multiplier to a max attack value.
fn apply_attack_mode(modes: &FightModes, mode: FightMode, max_value: i32) -> i32 {
    let f = match mode {
        FightMode::Offensive => modes.offensive_atk,
        FightMode::Defensive => modes.defensive_atk,
        FightMode::Balanced => 1.0,
    };
    apply_mode_integer_tenths(max_value, f)
}

/// Apply the fight-mode defense multiplier to a max defense value.
fn apply_defense_mode(modes: &FightModes, mode: FightMode, max_value: i32) -> i32 {
    let f = match mode {
        FightMode::Offensive => modes.offensive_def,
        FightMode::Defensive => modes.defensive_def,
        FightMode::Balanced => 1.0,
    };
    apply_mode_integer_tenths(max_value, f)
}

// ---------------------------------------------------------------------------
// B4.2 — weapon (attack) damage
// ---------------------------------------------------------------------------

/// Probe damage roll loaded from startup tuning (`formulas.damageTuning`).
///
/// Random factor source: per-world [`GlibcRngState`] (`tuning.random_max`, default 99 → `% 100`).
pub fn probe_value(
    skill: i32,
    attack: i32,
    tuning: DamageProbeTuning,
    parity: &GlibcRngState,
) -> i32 {
    let random_factor = parity.probe_random_factor(tuning.random_max);
    let max_value = attack.max(0)
        * (skill
            .max(0)
            .saturating_mul(tuning.skill_mult.max(0))
            .saturating_add(tuning.skill_base.max(0)));
    (random_factor * max_value) / 10000
}

/// Deterministic ceiling of [`probe_value`] when `RandomFactor == damageTuning.randomMax`.
///
/// Useful for diagnostics / Modern-adjacent max queries. **772 `COMBAT_FORMULA_SKILL`
/// does not use this** — it rolls one [`classic_probe_sample`] like `GetAttackDamage`.
pub fn probe_damage_ceiling(
    skill: i32,
    attack: i32,
    mode: FightMode,
    profile: &MechanicsProfile,
) -> i32 {
    let modified_attack = apply_attack_mode(&profile.fight_modes, mode, attack);
    classic_probe_sample_raw(
        skill,
        modified_attack,
        profile.damage_probe,
        profile.damage_probe.random_max.max(0),
    )
}

/// One `ProbeValue` sample with a pre-rolled `random_factor` (`crskill.cc:535-546`).
///
/// `attack` should already include fight-mode scaling ([`apply_attack_mode`] via
/// [`classic_probe_sample`]).
pub fn classic_probe_sample_raw(
    skill: i32,
    attack: i32,
    tuning: DamageProbeTuning,
    random_factor: i32,
) -> i32 {
    let max_value = attack.max(0)
        * (skill
            .max(0)
            .saturating_mul(tuning.skill_mult.max(0))
            .saturating_add(tuning.skill_base.max(0)));
    (random_factor.max(0) * max_value) / 10000
}

/// Fight-mode-scaled player attack sample — 772 `GetAttackDamage` without skill Increase.
pub fn classic_probe_sample(
    profile: &MechanicsProfile,
    skill: i32,
    attack: i32,
    mode: FightMode,
    level: i32,
    random_factor: i32,
) -> i32 {
    let modified_attack = apply_attack_mode(&profile.fight_modes, mode, attack);
    player_attack_sample(
        profile.attack_tuning,
        skill,
        modified_attack,
        level,
        false,
        random_factor,
    )
}

/// TFS `COMBAT_FORMULA_SKILL` weapon-max term — era-gated.
///
/// - **772 / ClassicProbe** — [`probe_damage_ceiling`] (diagnostic max only).
/// - **1098 / Modern** — TFS `Weapons::getMaxWeaponDamage` (`0.085×skill×attack×d + level/5`).
pub fn formula_skill_weapon_max(
    profile: &MechanicsProfile,
    skill: i32,
    attack: i32,
    mode: FightMode,
    level: u32,
    attack_factor: f64,
) -> i32 {
    match profile.damage_formula {
        DamageFormula::ClassicProbe => probe_damage_ceiling(skill, attack, mode, profile),
        DamageFormula::Modern => {
            let factor = if attack_factor > 0.0 {
                attack_factor
            } else {
                1.0
            };
            crate::weapon::max_weapon_damage_melee(level, skill, attack, factor)
        }
    }
}

/// `setFormula(COMBAT_FORMULA_SKILL, …)` → `(lo, hi)` magnitudes for AoE.
///
/// - **772 / ClassicProbe** — one [`weapon_damage`] / ProbeValue sample (decompile
///   `GetAttackDamage`), then `× maxa + maxb`. Returns `(v, v)` so AoE does not
///   re-roll uniformly over a ceiling range.
/// - **1098 / Modern** — TFS `normal_random(minb, fma(weaponMax, maxa, maxb))` bounds.
pub fn formula_skill_damage_bounds(
    profile: &MechanicsProfile,
    hooks: &FormulaHooks,
    skill: i32,
    attack: i32,
    mode: FightMode,
    level: u32,
    attack_factor: f64,
    min_b: f64,
    max_a: f64,
    max_b: f64,
    parity: &GlibcRngState,
) -> (i32, i32) {
    match profile.damage_formula {
        DamageFormula::ClassicProbe => {
            let rolled = weapon_damage(profile, hooks, skill, attack, mode, level as i32, parity);
            let v = (f64::from(rolled) * max_a + max_b).round() as i32;
            (v, v)
        }
        DamageFormula::Modern => {
            let weapon_max =
                formula_skill_weapon_max(profile, skill, attack, mode, level, attack_factor);
            let lo = min_b as i32;
            let hi = (f64::from(weapon_max) * max_a + max_b).round() as i32;
            (lo, hi.max(lo))
        }
    }
}

/// Rolled weapon damage for the active era (B4.2).
///
/// - Tier-2 `getWeaponDamage` hook wins when registered (`772.lua` / `1098.lua`).
/// - [`DamageFormula::ClassicProbe`] (772) — fight-mode-scaled `attack`, then probe roll.
/// - [`DamageFormula::Modern`] (1098) — TFS `getMaxWeaponDamage` then triangular melee roll
///   (15%‥max), matching `WeaponMelee::getWeaponDamage`.
///
/// Always uses per-world glibc via `parity`.
pub fn weapon_damage(
    profile: &MechanicsProfile,
    hooks: &FormulaHooks,
    skill: i32,
    attack: i32,
    mode: FightMode,
    level: i32,
    parity: &GlibcRngState,
) -> i32 {
    if let Some(v) = hooks.weapon_damage(skill, attack, mode.code(), level) {
        return v.max(0);
    }
    match profile.damage_formula {
        DamageFormula::ClassicProbe => {
            let modified_attack = apply_attack_mode(&profile.fight_modes, mode, attack);
            probe_value(skill, modified_attack, profile.damage_probe, parity).max(0)
        }
        DamageFormula::Modern => {
            // TFS `Player::getAttackFactor` — offensive 1.0 / balanced 0.75 / defense 0.5.
            let attack_factor = match mode {
                FightMode::Offensive => 1.0,
                FightMode::Balanced => 0.75,
                FightMode::Defensive => 0.5,
            };
            let max_value = crate::weapon::max_weapon_damage_melee(
                level.max(0) as u32,
                skill,
                attack,
                attack_factor,
            );
            let max_value = f64::from(max_value).floor() as i32;
            let min_value = (f64::from(max_value) * 0.15_f64).floor() as i32;
            // Magnitude only — callers treat this as a positive roll like ClassicProbe.
            crate::combat::rng::triangular_random_glibc(parity, min_value, max_value).max(0)
        }
    }
}

/// One player attack sample with a pre-rolled `random_factor` (0..=99, the `ProbeValue` dice).
///
/// `attack` is already fight-mode scaled. With the 772 tuning (`5 / 50 / 100`, no level terms)
/// this is exactly `ProbeValue`: `random_factor * attack * (skill * 5 + 50) / 10000`
/// (`crskill.c` `TSkillProbe::ProbeValue`). Other tunings add `level / level_div` to the maximum
/// and, for distance attacks, roll up from `level / distance_min_level_div`.
pub fn player_attack_sample(
    tuning: AttackTuning,
    skill: i32,
    attack: i32,
    level: i32,
    distance: bool,
    random_factor: i32,
) -> i32 {
    let divisor = i64::from(tuning.divisor.max(1));
    let level = i64::from(level.max(0));
    let skill_term = i64::from(skill.max(0)) * i64::from(tuning.skill_mult.max(0))
        + i64::from(tuning.skill_base.max(0));
    let level_term = if tuning.level_div > 0 {
        level / i64::from(tuning.level_div)
    } else {
        0
    };
    // Maximum and minimum in units of 1 / divisor, so the classic case keeps full precision.
    let max = i64::from(attack.max(0)) * skill_term + level_term * divisor;
    let min = if distance && tuning.distance_min_level_div > 0 {
        level / i64::from(tuning.distance_min_level_div) * divisor
    } else {
        0
    };
    let span = (max - min).max(0);
    let rolled = (min * 100 + i64::from(random_factor.max(0)) * span) / (divisor * 100);
    i32::try_from(rolled).unwrap_or(i32::MAX)
}

/// Rolled player weapon damage: `GetAttackDamage` (`crcombat.c`) with the profile's
/// [`AttackTuning`]. Monsters keep [`weapon_damage`].
///
/// - Tier-2 `getWeaponDamage` hook wins when registered.
/// - [`DamageFormula::ClassicProbe`] rolls [`player_attack_sample`] with the `ProbeValue` dice.
/// - [`DamageFormula::Modern`] is unchanged ([`weapon_damage`]).
pub fn player_weapon_damage(
    profile: &MechanicsProfile,
    hooks: &FormulaHooks,
    skill: i32,
    attack: i32,
    mode: FightMode,
    level: i32,
    distance: bool,
    parity: &GlibcRngState,
) -> i32 {
    if profile.damage_formula != DamageFormula::ClassicProbe {
        return weapon_damage(profile, hooks, skill, attack, mode, level, parity);
    }
    if let Some(v) = hooks.weapon_damage(skill, attack, mode.code(), level) {
        return v.max(0);
    }
    let modified_attack = apply_attack_mode(&profile.fight_modes, mode, attack);
    let random_factor = parity.probe_random_factor(profile.damage_probe.random_max);
    player_attack_sample(
        profile.attack_tuning,
        skill,
        modified_attack,
        level,
        distance,
        random_factor,
    )
    .max(0)
}

/// Rolled defense value (`crcombat.cc:236` `GetDefendDamage`): fight-mode-scaled defense through
/// `ProbeValue`. Tier-2 `getDefense(skill, defense, mode)` overrides.
pub fn defense_value(
    profile: &MechanicsProfile,
    hooks: &FormulaHooks,
    skill: i32,
    defense: i32,
    mode: FightMode,
    parity: &GlibcRngState,
) -> i32 {
    if let Some(v) = hooks.defense(skill, defense, mode.code()) {
        return v.max(0);
    }
    let modified_defense = apply_defense_mode(&profile.fight_modes, mode, defense);
    probe_value(skill, modified_defense, profile.damage_probe, parity).max(0)
}

// ---------------------------------------------------------------------------
// B4.3 — armor reduction
// ---------------------------------------------------------------------------

/// Effective armor mitigation (B4.3).
///
/// - Tier-2 `getArmorReduction(armor)` wins when registered (`772.lua` / `1098.lua`).
/// - [`ArmorReduction::Full`] (1098) — subtract the full armor value (`creature.cpp` ~532).
/// - [`ArmorReduction::Randomized`] (772) — `(A/2)+rand%(A/2)` when `A >= minArmorForRandom`.
///
/// Always uses per-world glibc via `parity`.
pub fn armor_reduction(
    profile: &MechanicsProfile,
    hooks: &FormulaHooks,
    armor: i32,
    parity: &GlibcRngState,
) -> i32 {
    if let Some(v) = hooks.armor_reduction(armor) {
        return v.max(0);
    }
    match profile.armor {
        ArmorReduction::Full => armor.max(0),
        ArmorReduction::Randomized => {
            let min_armor = profile.armor_random.min_armor_for_random.max(0);
            let div = profile.armor_random.divisor.max(1);
            if armor >= min_armor {
                let half = (armor / div).max(1);
                half + parity.armor_rand_extra(half)
            } else {
                armor.max(0)
            }
        }
    }
}

/// Final melee damage to HP: `max(0, attack − defense)`, then armor (`crcombat.cc:649` `CloseAttack`).
/// Returns a non-negative magnitude (caller negates for an HP delta).
pub fn melee_damage_after_defense_and_armor(attack: i32, defense: i32, armor: i32) -> i32 {
    let after_defense = (attack - defense).max(0);
    (after_defense - armor.max(0)).max(0)
}

// ---------------------------------------------------------------------------
// B4.8 — distance hit probe (PC-3)
// ---------------------------------------------------------------------------

/// One `rand() % modulus` draw on the per-world glibc stream.
fn probe_rand_mod(parity: &GlibcRngState, modulus: u32) -> i32 {
    parity.rand_mod(modulus) as i32
}

/// 772 `TSkillProbe::Probe` — `crskill.cc:549` hit-probe for distance attacks.
///
/// Second `rand()%100` is drawn **only** when the skill gate (`Act >= rand()%Diff`)
/// passes — unconditional second draws desync the glibc stream (audit B4).
/// Always uses per-world glibc via `parity`.
pub fn probe_hit(skill: i32, diff: i32, prob: i32, parity: &GlibcRngState) -> bool {
    if diff == 0 {
        return true;
    }
    // Skill gate: `this->Act >= (rand() % Diff)` — fail → no chance roll (`crskill.cc:560-565`).
    let diff_roll = probe_rand_mod(parity, diff.max(1) as u32);
    if skill < diff_roll {
        return false;
    }
    // `(rand() % 100) <= Prob` — Prob=100 always hits; Prob=0 hits only on 0 (1%).
    probe_rand_mod(parity, 100) <= prob
}

// ---------------------------------------------------------------------------
// B4.7 — spell damage
// ---------------------------------------------------------------------------

/// 772 `ComputeDamage` (`magic.cc:784`): `damage * (level_mult*level + magic_mult*magicLevel) / 100`.
/// `clamp_min_100` / `clamp_max_100` mirror the spell flag bits (`& 4` caps at 100%, `& 8` floors at 100%).
/// Tier-2 `getSpellDamage(level, magicLevel, base)` overrides.
pub fn spell_damage(
    profile: &MechanicsProfile,
    hooks: &FormulaHooks,
    level: i32,
    magic_level: i32,
    base: i32,
    clamp_max_100: bool,
    clamp_min_100: bool,
) -> i32 {
    if let Some(v) = hooks.spell_damage(level, magic_level, base) {
        return v;
    }
    let mult = spell_formula_multiplier(profile, level, magic_level, clamp_max_100, clamp_min_100);
    (base * mult) / 100
}

/// Level/magic multiplier after optional 100% clamps (`magic.cc:784-792`).
///
/// Tuned by `formulas.spell.levelMult` / `magicMult` (`772.lua` / `1098.lua`).
pub fn spell_formula_multiplier(
    profile: &MechanicsProfile,
    level: i32,
    magic_level: i32,
    clamp_max_100: bool,
    clamp_min_100: bool,
) -> i32 {
    let mut mult =
        profile.spell_coeff.level_mult * level + profile.spell_coeff.magic_mult * magic_level;
    if clamp_max_100 && mult > 100 {
        mult = 100;
    }
    if clamp_min_100 && mult < 100 {
        mult = 100;
    }
    mult
}

/// `Player:computeDamage` / `computeHealing` range — decompile variation as bounds, then scale.
///
/// Returns **positive** magnitudes `(lo, hi)` for `damage±variation` after the spell formula.
/// Lua damage scripts negate; healing keeps the sign.
pub fn spell_damage_range(
    profile: &MechanicsProfile,
    hooks: &FormulaHooks,
    level: i32,
    magic_level: i32,
    damage: i32,
    variation: i32,
    clamp_max_100: bool,
    clamp_min_100: bool,
) -> (i32, i32) {
    let lo = spell_damage(
        profile,
        hooks,
        level,
        magic_level,
        damage - variation,
        clamp_max_100,
        clamp_min_100,
    );
    let hi = spell_damage(
        profile,
        hooks,
        level,
        magic_level,
        damage + variation,
        clamp_max_100,
        clamp_min_100,
    );
    (lo.min(hi), lo.max(hi))
}

/// Post-8.0 spell range: `floor(level / levelDiv) + magicLevel * c + y`.
///
/// The 100% cap from `ComputeDamage` does not apply. `c` and `y` are per spell.
/// Level is integer-divided first, then the sum is floored to the dealt amount.
pub fn additive_spell_range(
    level_div: i32,
    level: i32,
    magic_level: i32,
    magic_min: f64,
    base_min: f64,
    magic_max: f64,
    base_max: f64,
) -> (i32, i32) {
    let level_term = level.div_euclid(level_div.max(1));
    let min = f64::from(level_term) + f64::from(magic_level) * magic_min + base_min;
    let max = f64::from(level_term) + f64::from(magic_level) * magic_max + base_max;
    let lo = min.floor() as i32;
    let hi = max.floor() as i32;
    (lo.min(hi), lo.max(hi))
}

// ---------------------------------------------------------------------------
// B4.5 — experience & skills
// ---------------------------------------------------------------------------

/// Cumulative experience required to *be* `level` (B4.5).
///
/// Both eras use the same polynomial `(((L-6)*L+17)*L-12)/6 * level_exp_delta`:
/// - [`LevelExpModel::Tfs`] (1098) — TFS `Player::getExpForLevel` with `delta = 100` (`player.h:171`).
/// - [`LevelExpModel::DeltaPoly`] (772) — 772 `TSkillLevel::GetExpForLevel` (`crskill.cc:352`).
///
/// Tier-2 `getExperienceForLevel(level)` overrides.
pub fn experience_for_level(profile: &MechanicsProfile, hooks: &FormulaHooks, level: i64) -> i64 {
    if let Some(v) = hooks.experience_for_level(level as i32) {
        return v;
    }
    match profile.level_exp {
        // TFS 1.4.2 `Player::getExpForLevel` (`player.h:171`) is the *same* polynomial as CipSoft
        // (`crskill.cc:352`) with `Delta = 100`: `(((L-6)*L+17)*L-12)/6 * delta`. The eras differ
        // only in the `Delta` default (both 100 for the level curve; 772 varies it per skill).
        LevelExpModel::Tfs | LevelExpModel::DeltaPoly => {
            experience_for_level_poly(level, profile.level_exp_delta)
        }
    }
}

/// Pure level-exp polynomial `(((L-6)*L+17)*L-12)/6 * delta` (`crskill.cc:352`).
///
/// Shared by [`experience_for_level`] and [`crate::creature::vocation::total_experience_for_level`].
/// 772 `Level > 500` overflow guard returns `-1` (`crskill.cc:342-346`).
#[inline]
pub fn experience_for_level_poly(level: i64, delta: i64) -> i64 {
    if level <= 1 {
        return 0;
    }
    if level > 500 {
        return -1;
    }
    let l = level;
    (((l - 6) * l + 17) * l - 12) / 6 * delta
}

/// Triangular 20-slot proportional split of `total_exp` across `damage_shares` (B4.5).
///
/// 772 distributes experience proportionally to damage dealt across the (up to 20-entry)
/// `CombatList` (`crcombat.cc:891–905`). Returns each sharer's exp in input order; integer
/// floor per share (remainder is dropped, matching integer C++ division).
///
/// M8 — `combat_damage_denominator` is the monotonic `TCombat::CombatDamage` accumulator
/// (`crcombat.cc:863`), which includes damage from attackers evicted from the 20-slot ring
/// and from attackers that died before the victim. C++ divides by this, not by the sum of
/// surviving ring entries, so it can legitimately pay out less than 100% of `Exp`.
/// When `None`, falls back to `damage_shares.iter().sum()` (legacy behavior).
pub fn distribute_experience(
    total_exp: u64,
    damage_shares: &[u64],
    combat_damage_denominator: Option<u64>,
) -> Vec<u64> {
    let total_damage: u64 = combat_damage_denominator
        .filter(|&d| d > 0)
        .unwrap_or_else(|| damage_shares.iter().sum());
    if total_damage == 0 || total_exp == 0 {
        return vec![0; damage_shares.len()];
    }
    damage_shares
        .iter()
        .map(|&dmg| (u128::from(total_exp) * u128::from(dmg) / u128::from(total_damage)) as u64)
        .collect()
}

/// 772 PvP kill share scale after proportional damage split (`crcombat.cc:927–934`).
///
/// `MaxLevel = (victim_level * num) / den` (profile `pvpExpCap`, default `11/10`).
/// Returns 0 when `attacker_level >= MaxLevel`; else
/// `((MaxLevel - attacker_level) * amount) / victim_level`.
pub fn pvp_kill_experience_amount(
    profile: &MechanicsProfile,
    victim_level: i32,
    attacker_level: i32,
    amount: u64,
) -> u64 {
    if amount == 0 || victim_level <= 0 || profile.pvp_exp_cap_den == 0 {
        return 0;
    }
    let max_level = (i64::from(victim_level) * i64::from(profile.pvp_exp_cap_num))
        / i64::from(profile.pvp_exp_cap_den);
    if i64::from(attacker_level) >= max_level {
        return 0;
    }
    (((max_level - i64::from(attacker_level)) as u128 * u128::from(amount)) / victim_level as u128)
        as u64
}

/// Tries for one skill level. Callers subtract this and increment the level.
///
/// Geometric curve: the one-level step of `floor(Delta * (FP^(Level-Min) - 1) / (FP - 1))`
/// with `FP = FactorPercent / 1000.0` (`crskill.c` `TSkillProbe::GetExpForLevel`).
/// `multiplier < 1.05` is `FactorPercent < 1050`. That branch's cumulative total is
/// `(Level - Min) * Delta` (`crskill.cc:487`), so each level costs `skill_base`.
/// Tier-2 `getReqSkillTries(skill, level)` overrides the whole curve.
pub fn req_skill_tries(
    hooks: &FormulaHooks,
    skill: i32,
    level: i32,
    skill_base: u64,
    multiplier: f64,
    min_level: i32,
) -> u64 {
    if let Some(v) = hooks.req_skill_tries(skill, level) {
        return v.max(0) as u64;
    }
    // Per-level cost of `(Level - Min) * Delta` when FactorPercent < 1050 (`crskill.cc:487`).
    if multiplier < 1.05 {
        return if level > min_level { skill_base } else { 0 };
    }
    if level <= min_level {
        return 0;
    }
    // One level is the step between two floored cumulative totals, so the per-level
    // costs add up to exactly 7.72's `GetExpForLevel` and the progress percent
    // `(Exp - Last) * 100 / (Next - Last)` (`crskill.c` `TSkill::GetProgress`) matches.
    let factor_percent = (multiplier * 1000.0).round();
    let total = |l: i32| -> u64 {
        let fp = factor_percent / 1000.0;
        ((fp.powi(l - min_level) - 1.0) / (fp - 1.0) * skill_base as f64).floor() as u64
    };
    total(level).saturating_sub(total(level - 1))
}

// ---------------------------------------------------------------------------
// B4.6 — condition ticks
// ---------------------------------------------------------------------------

/// Fire/energy DoT element selector for [`condition_tick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DotElement {
    Fire,
    Energy,
}

impl DotElement {
    fn code(self) -> i32 {
        match self {
            Self::Fire => 0,
            Self::Energy => 1,
        }
    }
}

/// DoT Event `(damage, MaxCount interval)` for `element` at combat `round` (B4.6).
///
/// Native default reads `profile.conditions` (fire dmg=10 MaxCount=8, energy 25/10 —
/// `crskill.cc:1064,1090` / `crmain.cc:600,610`). `ticks` is the ProcessSkills gap between
/// Events, not Cycle length.
/// Tier-2 `getConditionTick(type, round)` overrides and may vary by round.
pub fn condition_tick(
    profile: &MechanicsProfile,
    hooks: &FormulaHooks,
    element: DotElement,
    round: i32,
) -> (i32, i32) {
    if let Some(t) = hooks.condition_tick(element.code(), round) {
        return t;
    }
    let ConditionTicks { fire, energy, .. } = profile.conditions;
    match element {
        DotElement::Fire => (fire.dmg, fire.ticks),
        DotElement::Energy => (energy.dmg, energy.ticks),
    }
}

#[cfg(test)]
#[path = "math_tests.rs"]
mod tests;
