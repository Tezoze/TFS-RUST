//! Weapon damage helpers (monster melee ceiling, wand roll).
//!
//! Player melee and distance damage live in `combat::math::player_weapon_damage`.

/// Monsters — `ceil(skill × attack × 0.05 + attack × 0.5)`.
#[inline]
pub fn max_melee_damage_monster(attack_skill: i32, attack_value: i32) -> i32 {
    let v = attack_value.max(0);
    ((f64::from(attack_skill) * (f64::from(v) * 0.05)) + (f64::from(v) * 0.5)).ceil() as i32
}

/// Wand: uniform between min and max (negative values in TFS).
pub fn roll_wand_damage<R: rand::Rng + ?Sized>(
    rng: &mut R,
    min_change: i32,
    max_change: i32,
) -> i32 {
    -crate::combat::rng::normal_random(rng, min_change, max_change)
}
