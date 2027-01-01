//! 7.72 monster skill progress: the fist skill a monster learns by hitting
//! (`TSkillProbe`, crskill.cc:383-501) with the race values `TSkillBase::SetSkills`
//! loads (crskill.cc:1162-1184: `LastLevel = 0`, `NextLevel = Delta = NextLevel`).

use crate::creature::monster::Monster;

/// `TSkillProbe::GetExpForLevel` (crskill.cc:469-501).
fn fist_exp_for_level(m: &Monster, level: i32) -> i64 {
    if level < 0 || level < m.fist_min || m.fist_delta <= 0 {
        return 0;
    }
    let factor = m.fist_factor_percent;
    if factor < 1050 {
        return i64::from(level - m.fist_min) * m.fist_delta;
    }
    let base = f64::from(factor) / 1000.0;
    let power = tfs_rust_common::powi(base, level - m.fist_min);
    let result = m.fist_delta as f64 * ((power - 1.0) / (base - 1.0));
    // The C++ casts the double to `int`.
    i64::from(result as i32)
}

/// `TSkillProbe::Increase` (crskill.cc:383-419): add experience, then raise the
/// skill while it reaches `NextLevel`. `Max` does not cap it.
pub(crate) fn fist_increase(m: &mut Monster, amount: i64) {
    if amount < 0 || m.fist_delta <= 0 {
        return;
    }
    m.fist_exp += amount;
    while m.fist_exp >= m.fist_next_level {
        m.melee_skill += 1;
        let next = fist_exp_for_level(m, m.melee_skill + 1);
        if next < 0 {
            m.fist_next_level = m.fist_exp;
            m.fist_exp -= 1000;
            break;
        }
        m.fist_next_level = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::monster::MonsterAiConfig;
    use tfs_rust_common::Position;

    fn rat() -> Monster {
        let cfg = MonsterAiConfig {
            melee_skill: 15,
            melee_next_level: 100,
            melee_factor_percent: 1200,
            ..MonsterAiConfig::default()
        };
        Monster::with_config(
            crate::test_support::minimal_creature_base(),
            Position::new(100, 100, 7),
            cfg,
        )
    }

    #[test]
    fn fist_rises_at_next_level_then_follows_the_factor() {
        let mut m = rat();
        fist_increase(&mut m, 99);
        assert_eq!((m.melee_skill, m.fist_exp), (15, 99));
        fist_increase(&mut m, 1);
        // Level 16 at 100; level 17 needs 100 * (1.2^2 - 1) / 0.2 = 220.
        assert_eq!((m.melee_skill, m.fist_next_level), (16, 220));
        fist_increase(&mut m, 120);
        assert_eq!((m.melee_skill, m.fist_next_level), (17, 364));
    }

    #[test]
    fn factor_below_1050_is_linear() {
        let mut m = rat();
        m.fist_factor_percent = 1000;
        fist_increase(&mut m, 250);
        assert_eq!((m.melee_skill, m.fist_next_level), (17, 300));
    }
}
