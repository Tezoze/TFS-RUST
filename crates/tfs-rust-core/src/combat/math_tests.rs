use super::*;
use crate::formulas::Mechanics;
use crate::sim_glibc_rand::GlibcRngState;
use tfs_rust_common::ProtocolVersion;

fn p772() -> Mechanics {
    Mechanics::for_version(ProtocolVersion::V772)
}
fn p1098() -> Mechanics {
    Mechanics::for_version(ProtocolVersion::V1098)
}

#[test]
fn attack_speed_uses_vocation_when_profile_is_zero() {
    let m772 = p772();
    let m1098 = p1098();
    // 772: attack_speed_ms == 0 ⇒ vocation/weapon value passes through.
    assert_eq!(attack_speed_ms(&m772.profile, &m772.hooks, 1500), 1500);
    // 1098: attack_speed_ms == 0 ⇒ vocation/weapon value passes through.
    assert_eq!(attack_speed_ms(&m1098.profile, &m1098.hooks, 1500), 1500);
}

#[test]
fn fight_mode_modifiers_match_772_integer_shape() {
    let m = p772();
    // Offensive +20% atk: 100 -> 120 (772 `+ (v*2)/10`).
    assert_eq!(
        apply_attack_mode(&m.profile.fight_modes, FightMode::Offensive, 100),
        120
    );
    // Defensive -40% atk: 100 -> 60.
    assert_eq!(
        apply_attack_mode(&m.profile.fight_modes, FightMode::Defensive, 100),
        60
    );
    // Offensive -40% def: 100 -> 60.
    assert_eq!(
        apply_defense_mode(&m.profile.fight_modes, FightMode::Offensive, 100),
        60
    );
    // Defensive +80% def: 100 -> 180.
    assert_eq!(
        apply_defense_mode(&m.profile.fight_modes, FightMode::Defensive, 100),
        180
    );
    // Balanced is neutral.
    assert_eq!(
        apply_attack_mode(&m.profile.fight_modes, FightMode::Balanced, 100),
        100
    );
    // Truncation parity vs `Max ± (Max*k)/10` for small weapon values (not f64 floor).
    for v in 1..=20 {
        assert_eq!(
            apply_attack_mode(&m.profile.fight_modes, FightMode::Defensive, v),
            v - (v * 4) / 10,
            "defensive atk tenths for {v}"
        );
        assert_eq!(
            apply_attack_mode(&m.profile.fight_modes, FightMode::Offensive, v),
            v + (v * 2) / 10,
            "offensive atk tenths for {v}"
        );
        assert_eq!(
            apply_defense_mode(&m.profile.fight_modes, FightMode::Offensive, v),
            v - (v * 4) / 10,
            "offensive def tenths for {v}"
        );
        assert_eq!(
            apply_defense_mode(&m.profile.fight_modes, FightMode::Defensive, v),
            v + (v * 8) / 10,
            "defensive def tenths for {v}"
        );
    }
}

#[test]
fn probe_value_matches_classic_formula_bounds() {
    // ProbeValue is bounded by Max/100: max factor 99 -> (99 * Max)/10000.
    // skill=10, attack=50 -> Max = 50*(10*5+50) = 50*100 = 5000.
    // Max possible roll: (99 * 5000)/10000 = 49. Min: 0.
    let parity = GlibcRngState::seed(42);
    let mut max_seen = 0;
    for _ in 0..10_000 {
        let v = probe_value(10, 50, p772().profile.damage_probe, &parity);
        assert!((0..=49).contains(&v), "probe value {v} out of [0,49]");
        max_seen = max_seen.max(v);
    }
    assert!(
        max_seen >= 40,
        "expected high rolls to approach the cap, saw {max_seen}"
    );
}

#[test]
fn melee_damage_subtracts_defense_then_armor() {
    // crcombat.cc CloseAttack: Damage = max(0, Attack-Defense), then armor in TCreature::Damage.
    assert_eq!(melee_damage_after_defense_and_armor(100, 30, 20), 50);
    assert_eq!(melee_damage_after_defense_and_armor(40, 50, 10), 0); // defense exceeds attack
    assert_eq!(melee_damage_after_defense_and_armor(100, 0, 200), 0); // armor exceeds remainder
}

#[test]
fn armor_full_vs_randomized_bounds() {
    let mut m1098 = p1098();
    // The optional TFS "full" armor model (`armor = "full"`); 1098 defaults to the 772 roll.
    m1098.profile.armor = crate::formulas::ArmorReduction::Full;
    let m772 = p772();
    let parity = GlibcRngState::seed(7);
    // 1098 full: armor returned verbatim.
    assert_eq!(
        armor_reduction(&m1098.profile, &m1098.hooks, 30, &parity),
        30
    );
    // 772 randomized: in [A/2, A-1] for A>=2 → [15, 29] for A=30.
    for _ in 0..1000 {
        let r = armor_reduction(&m772.profile, &m772.hooks, 30, &parity);
        assert!(
            (15..=29).contains(&r),
            "randomized armor {r} out of [15,29]"
        );
    }
    // A=1 returns 1 in both.
    assert_eq!(armor_reduction(&m772.profile, &m772.hooks, 1, &parity), 1);
}

#[test]
fn tier2_get_armor_reduction_overrides_native() {
    use crate::formulas::FormulaHooks;
    let lua = mlua::Lua::new();
    lua.load("function getArmorReduction(armor) return 42 end")
        .exec()
        .unwrap();
    let hooks = FormulaHooks::from_lua_for_test(lua);
    let parity = GlibcRngState::seed(1);
    assert_eq!(armor_reduction(&p772().profile, &hooks, 30, &parity), 42);
}

#[test]
fn spell_damage_multiplier_and_clamps() {
    let m = p772();
    // 2*level + 3*magicLevel: level=50, ml=30 -> 100+90 = 190%. base 100 -> 190.
    assert_eq!(
        spell_damage(&m.profile, &m.hooks, 50, 30, 100, false, false),
        190
    );
    // clamp_max_100 (flag & 4): capped to 100%.
    assert_eq!(
        spell_damage(&m.profile, &m.hooks, 50, 30, 100, true, false),
        100
    );
    // clamp_min_100 (flag & 8): low multiplier floored to 100%. level=1, ml=1 -> 5% -> 100%.
    assert_eq!(
        spell_damage(&m.profile, &m.hooks, 1, 1, 100, false, true),
        100
    );
}

/// Real 8.0 footage: a level 204 master sorcerer casting energy wave (base 150, variation 50)
/// on hydras. Every listed number was read off the screen at that magic level.
#[test]
fn spell_damage_800_matches_measured_energy_wave_hits() {
    let m = p800();
    let hit = |ml: i32, base: i32| spell_damage(&m.profile, &m.hooks, 204, ml, base, false, false);
    // Magic level 84: 40 + base * 361 / 100.
    assert_eq!(hit(84, 100), 401);
    assert_eq!(hit(84, 200), 762);
    let possible_84: Vec<i32> = (100..=200).map(|b| hit(84, b)).collect();
    for seen in [
        401, 408, 419, 437, 440, 498, 538, 563, 588, 639, 664, 693, 711, 718, 747,
    ] {
        assert!(
            possible_84.contains(&seen),
            "{seen} was seen at magic level 84"
        );
    }
    // Magic level 83: 40 + base * 357 / 100.
    assert_eq!(hit(83, 100), 397);
    let possible_83: Vec<i32> = (100..=200).map(|b| hit(83, b)).collect();
    for seen in [
        397, 454, 468, 496, 518, 536, 568, 596, 636, 686, 693, 718, 729, 739,
    ] {
        assert!(
            possible_83.contains(&seen),
            "{seen} was seen at magic level 83"
        );
    }
    // 772 is unchanged: 150 * (2*204 + 3*84) / 100.
    let old = p772();
    assert_eq!(
        spell_damage(&old.profile, &old.hooks, 204, 84, 150, false, false),
        990
    );
}

/// 8.0 heals keep the 772 `ComputeDamage` scale while 8.0 attack spells use the new one.
#[test]
fn heal_damage_800_keeps_the_772_formula() {
    let m = p800();
    let old = p772();
    // Ultimate healing rune base 250 at level 204, magic level 84: 250 * (408 + 252) / 100.
    assert_eq!(
        heal_damage(&m.profile, &m.hooks, 204, 84, 250, false, true),
        1650
    );
    assert_eq!(
        heal_damage(&m.profile, &m.hooks, 204, 84, 250, false, true),
        heal_damage(&old.profile, &old.hooks, 204, 84, 250, false, true)
    );
    // The same base as an attack uses the 8.0 scale: 40 + 250 * 361 / 100.
    assert_eq!(
        spell_damage(&m.profile, &m.hooks, 204, 84, 250, false, true),
        942
    );
    // 10.98 heals use the additive form.
    assert_eq!(
        p1098().profile.heal_coeff.mode,
        crate::formulas::SpellFormulaMode::Additive
    );
}

#[test]
fn additive_spell_range_is_level_over_five_plus_magic() {
    // level 50 → 10. ml 30, strike coeffs 1.403/8 and 2.203/13.
    let (lo, hi) = additive_spell_range(5, 50, 30, 1.403, 8.0, 2.203, 13.0);
    assert_eq!(lo, 60);
    assert_eq!(hi, 89);
    // Not a multiple of 5: floor, not level * 0.2 rounded.
    let (lo, hi) = additive_spell_range(5, 12, 0, 0.0, 0.0, 0.0, 0.0);
    assert_eq!((lo, hi), (2, 2));
}

#[test]
fn spell_damage_range_matches_compute_damage() {
    let m = p772();
    // level=20, magic=10 → mult=70; damage=45, variation=10 → (24, 38)
    let (lo, hi) = spell_damage_range(&m.profile, &m.hooks, 20, 10, 45, 10, false, false);
    assert_eq!((lo, hi), (24, 38));
}

#[test]
fn ultimate_healing_rune_knight_153_ml7() {
    let m = p772();
    // decompile `ComputeDamage`: mult = 153*2 + 7*3 = 327; base 250, var 0 → 817.
    let (lo, hi) = spell_damage_range(&m.profile, &m.hooks, 153, 7, 250, 0, false, true);
    assert_eq!((lo, hi), (817, 817));
}

#[test]
fn level_exp_curves_per_era() {
    let m1098 = p1098();
    let m772 = p772();
    // TFS getExpForLevel = (((L-6)*L+17)*L-12)/6 * 100: lvl 1 = 0, lvl 2 = 100, lvl 8 = 4200.
    assert_eq!(experience_for_level(&m1098.profile, &m1098.hooks, 1), 0);
    assert_eq!(experience_for_level(&m1098.profile, &m1098.hooks, 2), 100);
    assert_eq!(experience_for_level(&m1098.profile, &m1098.hooks, 8), 4200);
    // 772 uses the same polynomial with Delta=100 → identical anchors.
    assert_eq!(experience_for_level(&m772.profile, &m772.hooks, 1), 0);
    assert_eq!(experience_for_level(&m772.profile, &m772.hooks, 8), 4200);
}

#[test]
fn experience_distribution_is_proportional() {
    // 1000 exp split across damage 30/70 → 300/700.
    assert_eq!(distribute_experience(1000, &[30, 70], None), vec![300, 700]);
    // No damage → no exp.
    assert_eq!(distribute_experience(1000, &[0, 0], None), vec![0, 0]);
    // Single sharer takes all (integer floor).
    assert_eq!(distribute_experience(999, &[5], None), vec![999]);
}

/// M8 — `combat_damage` denominator includes evicted/dead attacker damage, so payout
/// can be < 100% of Exp. With shares 30+70=100 but denominator 200, each share is
/// halved: 1000 * 30/200 = 150, 1000 * 70/200 = 350.
#[test]
fn experience_distribution_uses_combat_damage_denominator() {
    assert_eq!(
        distribute_experience(1000, &[30, 70], Some(200)),
        vec![150, 350]
    );
    // Denominator of 0 falls back to sum of shares.
    assert_eq!(
        distribute_experience(1000, &[30, 70], Some(0)),
        vec![300, 700]
    );
}

#[test]
fn pvp_kill_experience_max_level_11_10() {
    let m = p772();
    // Victim L100 → MaxLevel 110. Attacker L100 → ((110-100)*1000)/100 = 100.
    assert_eq!(pvp_kill_experience_amount(&m.profile, 100, 100, 1000), 100);
    // Attacker at/above MaxLevel → 0.
    assert_eq!(pvp_kill_experience_amount(&m.profile, 100, 110, 1000), 0);
    assert_eq!(pvp_kill_experience_amount(&m.profile, 100, 120, 1000), 0);
    // Odd half: L10 MaxLevel 11; atk L8 → ((11-8)*100)/10 = 30.
    assert_eq!(pvp_kill_experience_amount(&m.profile, 10, 8, 100), 30);
    assert_eq!(pvp_kill_experience_amount(&m.profile, 10, 8, 0), 0);
}

#[test]
fn req_skill_tries_geometric_curve() {
    let m = p1098();
    // TFS sword: skillBase 50, multiplier 1.1, MINIMUM_SKILL_LEVEL 10.
    // level 11 → exp 0 → 50 tries; level 12 → exp 1 → 55; level 13 → 60 (floor of 60.5).
    assert_eq!(req_skill_tries(&m.hooks, 2, 11, 50, 1.1, 10), 50);
    assert_eq!(req_skill_tries(&m.hooks, 2, 12, 50, 1.1, 10), 55);
    assert_eq!(req_skill_tries(&m.hooks, 2, 13, 50, 1.1, 10), 60);
}

#[test]
fn req_skill_tries_772_human_mon_deltas() {
    let m = p772();
    let st = m.profile.skill_tries;
    // Sword Delta=50, Base=2.0 (none vocation) — L11→50, L12→100, L13→200.
    assert_eq!(
        req_skill_tries(&m.hooks, 2, 11, st.skill_base[2], 2.0, st.min_level[2]),
        50
    );
    assert_eq!(
        req_skill_tries(&m.hooks, 2, 12, st.skill_base[2], 2.0, st.min_level[2]),
        100
    );
    assert_eq!(
        req_skill_tries(&m.hooks, 2, 13, st.skill_base[2], 2.0, st.min_level[2]),
        200
    );
    // Dist Delta=30, Base=2.0 — L11→30, L12→60.
    assert_eq!(
        req_skill_tries(&m.hooks, 4, 11, st.skill_base[4], 2.0, st.min_level[4]),
        30
    );
    assert_eq!(
        req_skill_tries(&m.hooks, 4, 12, st.skill_base[4], 2.0, st.min_level[4]),
        60
    );
    // Shielding Delta=100, Base=1.5 — L11→100, L12→150.
    assert_eq!(
        req_skill_tries(&m.hooks, 5, 11, st.skill_base[5], 1.5, st.min_level[5]),
        100
    );
    assert_eq!(
        req_skill_tries(&m.hooks, 5, 12, st.skill_base[5], 1.5, st.min_level[5]),
        150
    );
    // Fishing Delta=20, Base=1.1 — L11→20, L12→22.
    assert_eq!(
        req_skill_tries(&m.hooks, 6, 11, st.skill_base[6], 1.1, st.min_level[6]),
        20
    );
    assert_eq!(
        req_skill_tries(&m.hooks, 6, 12, st.skill_base[6], 1.1, st.min_level[6]),
        22
    );
    // Magic skill_base=1600, min=0, mult=3.0 — L1→1600, L2→4800.
    assert_eq!(
        req_skill_tries(
            &m.hooks,
            -1,
            1,
            st.magic_skill_base,
            3.0,
            st.magic_min_level
        ),
        1600
    );
    assert_eq!(
        req_skill_tries(
            &m.hooks,
            -1,
            2,
            st.magic_skill_base,
            3.0,
            st.magic_min_level
        ),
        4800
    );
}

#[test]
fn experience_for_level_poly_matches_total() {
    assert_eq!(experience_for_level_poly(1, 100), 0);
    assert_eq!(
        experience_for_level_poly(2, 100) as u64,
        crate::creature::vocation::total_experience_for_level(2)
    );
    assert_eq!(
        experience_for_level_poly(8, 100) as u64,
        crate::creature::vocation::total_experience_for_level(8)
    );
}

#[test]
fn experience_for_level_poly_overflow_guard() {
    // 772 `Level > 500 → -1` (`crskill.cc:342-346`).
    assert_eq!(experience_for_level_poly(501, 100), -1);
    assert!(experience_for_level_poly(500, 100) > 0);
}

#[test]
fn req_skill_tries_linear_when_multiplier_below_1050() {
    let m = Mechanics::for_version(tfs_rust_common::ProtocolVersion::V772);
    // FactorPercent < 1050: each level costs Delta, not the running total.
    assert_eq!(req_skill_tries(&m.hooks, 2, 15, 50, 1.0, 10), 50);
    assert_eq!(req_skill_tries(&m.hooks, 2, 15, 50, 1.049, 10), 50);
    assert_eq!(req_skill_tries(&m.hooks, 2, 10, 50, 1.0, 10), 0);
}

#[test]
fn tier2_req_skill_tries_overrides_native() {
    use crate::formulas::FormulaHooks;
    let lua = mlua::Lua::new();
    lua.load("function getReqSkillTries(skill, level) return 4242 end")
        .exec()
        .unwrap();
    let hooks = FormulaHooks::from_lua_for_test(lua);
    assert_eq!(req_skill_tries(&hooks, 2, 50, 50, 1.1, 10), 4242);
}

#[test]
fn condition_ticks_from_profile() {
    let m772 = p772();
    assert_eq!(
        condition_tick(&m772.profile, &m772.hooks, DotElement::Fire, 0),
        (10, 8)
    );
    assert_eq!(
        condition_tick(&m772.profile, &m772.hooks, DotElement::Energy, 0),
        (25, 10)
    );
}

#[test]
fn startup_damage_tuning_changes_probe_shape() {
    let mut profile = p772().profile;
    profile.damage_probe.skill_mult = 1;
    profile.damage_probe.skill_base = 1;
    profile.damage_probe.random_max = 10;
    let hooks = FormulaHooks::default();
    let parity = GlibcRngState::seed(1);
    let v = weapon_damage(&profile, &hooks, 10, 50, FightMode::Offensive, 8, &parity);
    assert!(v >= 0);
}

/// ClassicProbe FORMULA_SKILL: one ProbeValue sample → `(v, v)`, not ceiling range.
#[test]
fn formula_skill_classic_probe_rolls_once() {
    let m = p772();
    let parity = GlibcRngState::seed(42);
    let (lo, hi) = formula_skill_damage_bounds(
        &m.profile,
        &m.hooks,
        80,
        40,
        FightMode::Balanced,
        50,
        1.0,
        0.0,
        &parity,
    );
    assert_eq!(lo, hi, "772 FORMULA_SKILL must not re-roll over a range");
    let ceiling = probe_damage_ceiling(80, 40, FightMode::Balanced, &m.profile);
    assert!(
        (0..=ceiling).contains(&lo),
        "probe sample {lo} must be in 0..={ceiling}"
    );
}

/// 1098 shares the 800 player attack tuning; the TFS weapon formula is gone.
#[test]
fn player_attack_tuning_1098_matches_800() {
    assert_eq!(p1098().profile.attack_tuning, p800().profile.attack_tuning);
    let hooks = FormulaHooks::default();
    let roll = |m: &Mechanics| {
        let parity = GlibcRngState::seed(11);
        player_weapon_damage(
            &m.profile,
            &hooks,
            80,
            40,
            FightMode::Offensive,
            100,
            true,
            &parity,
        )
    };
    assert_eq!(roll(&p1098()), roll(&p800()));
}

fn p800() -> Mechanics {
    Mechanics::for_version(ProtocolVersion::V800)
}

/// 772 player attack roll is `ProbeValue` for every die: `R * attack * (skill*5 + 50) / 10000`
/// (`crskill.c` `TSkillProbe::ProbeValue`), with no level term and no distance minimum.
#[test]
fn player_attack_sample_772_is_probe_value() {
    let m = p772();
    for (skill, attack, level) in [(10, 5, 1), (50, 36, 100), (87, 43, 250), (120, 60, 8)] {
        for r in 0..=99 {
            let want = classic_probe_sample_raw(skill, attack, m.profile.damage_probe, r);
            for distance in [false, true] {
                assert_eq!(
                    player_attack_sample(
                        m.profile.attack_tuning,
                        skill,
                        attack,
                        level,
                        distance,
                        r
                    ),
                    want,
                    "skill {skill} attack {attack} level {level} roll {r}"
                );
            }
        }
    }
}

/// 800 player attack roll: `attack * (skill + 4) / 14 + level / 5` (owner-approved theory).
#[test]
fn player_attack_sample_800_adds_skill_slope_and_level() {
    let t = p800().profile.attack_tuning;
    // Skill 50, attack 30 on full attack (36), level 100: max = 36 * 54 / 14 + 20 = 158.86.
    assert_eq!(player_attack_sample(t, 50, 36, 100, false, 0), 0);
    assert_eq!(player_attack_sample(t, 50, 36, 100, false, 50), 79);
    assert_eq!(player_attack_sample(t, 50, 36, 100, false, 99), 157);
    // Distance rolls up from level / 5 = 20.
    assert_eq!(player_attack_sample(t, 50, 36, 100, true, 0), 20);
    assert_eq!(player_attack_sample(t, 50, 36, 100, true, 99), 157);
    // Level alone moves the result.
    assert_eq!(player_attack_sample(t, 50, 36, 0, false, 99), 137);
}

/// The same dice give the 772 and 800 players different damage, and monsters are unaffected.
#[test]
fn player_weapon_damage_800_differs_from_772_and_spares_monsters() {
    let hooks = FormulaHooks::default();
    let (m772, m800) = (p772(), p800());
    let roll = |m: &Mechanics, player: bool| {
        let parity = GlibcRngState::seed(7);
        if player {
            player_weapon_damage(
                &m.profile,
                &hooks,
                80,
                40,
                FightMode::Balanced,
                100,
                false,
                &parity,
            )
        } else {
            weapon_damage(&m.profile, &hooks, 80, 40, FightMode::Balanced, 0, &parity)
        }
    };
    assert_eq!(roll(&m772, true), roll(&m772, false));
    assert_eq!(roll(&m800, false), roll(&m772, false));
    let r = GlibcRngState::seed(7).probe_random_factor(99);
    assert_eq!(
        roll(&m800, true),
        player_attack_sample(m800.profile.attack_tuning, 80, 40, 100, false, r)
    );
    assert_eq!(
        roll(&m800, true),
        i32::try_from((i64::from(r) * (40 * 84 + 20 * 14)) / 1400).unwrap()
    );
}
