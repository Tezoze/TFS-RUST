//! Property 8: monster melee ceiling stays non-negative.

use proptest::prelude::*;
use tfs_rust_core::max_melee_damage_monster;

proptest! {
    #[test]
    fn monster_melee_non_negative(
        skill in 0i32..130,
        attack in 0i32..100,
    ) {
        let v = max_melee_damage_monster(skill, attack);
        prop_assert!(v >= 0);
    }
}
