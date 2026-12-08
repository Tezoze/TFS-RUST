//! 7.72 `UseMagicItem` details (`magic.cc:4067`) that the data pack's rune scripts
//! cannot see.

/// Damage variation of the single-target damage runes, whose `UseMagicItem` arm rolls
/// `ComputeDamage` (one `random(-Variation, Variation)`, `magic.cc:776`) before
/// `Combat` finds there is no creature and throws `NOCREATURE` (`magic.cc:872`).
/// Light and heavy magic missile, sudden death, soulfire and envenom.
pub(crate) fn rune_damage_variation(rune_id: u16) -> Option<i32> {
    match rune_id {
        3174 => Some(5),
        3198 => Some(10),
        3155 | 3195 | 3179 => Some(20),
        _ => None,
    }
}
