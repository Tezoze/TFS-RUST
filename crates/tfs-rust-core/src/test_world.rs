//! Minimal `GameWorld` builder for unit tests (never touches the database).
#[cfg(test)]
pub mod support {
    pub use crate::test_support::*;

    use crate::creature::{MonsterAiConfig, MonsterSpell, SpellImpact, SpellShape};
    use tfs_rust_common::enums::CombatType;

    /// Ranged spell fixture for 772 dist-idle tests (`ThrowPossible` / `DistanceFighting`).
    pub fn dist_idle_ranged_spell() -> MonsterSpell {
        MonsterSpell {
            delay: 2000,
            range: 7,
            radius: 0,
            length: 0,
            spread: 0,
            min_cycle: 0,
            shape: SpellShape::Victim,
            impact: SpellImpact::Damage {
                element: CombatType::Physical,
                base: 10,
                variation: 10,
            },
            shoot_effect: None,
            area_effect: None,
        }
    }

    /// Hostile monster with in-band ranged spell — satisfies [`GameWorld::monster_throw_possible`].
    pub fn dist_idle_monster_config(target_distance: i32) -> MonsterAiConfig {
        let mut cfg = MonsterAiConfig {
            is_hostile: true,
            target_distance,
            ..MonsterAiConfig::default()
        };
        cfg.spells.push(dist_idle_ranged_spell());
        cfg
    }
}
