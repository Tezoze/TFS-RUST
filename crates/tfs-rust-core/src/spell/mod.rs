//! Instant / rune spell gating (mana, soul, level, vocation, cooldowns).
//!
//! - Pack: `spells.cpp` `Spell::playerSpellCheck`, `playerInstantSpellCheck`.
//! - Corpus: `magic.cc` `CheckRuneLevel` / `CheckAccount` / `UseMagicItem` target walk.

pub(crate) mod buff_840;
pub(crate) mod challenge_772;
pub(crate) mod cooldowns_1098;
pub(crate) mod gm_teleport_772;
pub(crate) mod go_strength_772;
pub(crate) mod heal_friend_772;
pub(crate) mod learn;
pub(crate) mod mana;
pub(crate) mod reload;
pub(crate) mod support_772;

use std::collections::HashMap;

use crate::creature::Player;
use crate::ids::CreatureId;
use crate::matrix_area::MatrixArea;

#[derive(Debug, Clone)]
pub struct SpellDefinition {
    pub id: u16,
    pub level: u16,
    pub mana: u16,
    pub soul: u8,
    /// Game ticks before the same spell can be cast again.
    pub cooldown_ticks: u64,
    pub group_id: u8,
    /// Ticks before any spell in `group_id` can be cast again.
    pub group_cooldown_ticks: u64,
    /// Bit `1 << vocation_id` allowed (simplified vs TFS vocation mask).
    pub vocation_mask: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellFailReason {
    Level,
    Mana,
    Soul,
    Vocation,
    Cooldown,
    GroupCooldown,
    /// TFS `Player::canDoAction` — walking step `nextAction` lockout (`player.cpp` `onWalk`).
    NextAction,
}

/// Returns `Ok` if the player may cast this spell at `now_tick` (ignores path / line of sight).
pub fn can_cast_instant(
    player: &Player,
    spell: &SpellDefinition,
    now_tick: u64,
) -> Result<(), SpellFailReason> {
    // Phase 4: 1098 `nextAction` gate deleted — both eras use `EarliestSpellTime`.
    if !player.base.spell_ready_at(now_tick) {
        return Err(SpellFailReason::NextAction);
    }
    if (player.level as u16) < spell.level {
        return Err(SpellFailReason::Level);
    }
    if (player.mana as u16) < spell.mana {
        return Err(SpellFailReason::Mana);
    }
    if (player.economy.soul as u8) < spell.soul {
        return Err(SpellFailReason::Soul);
    }
    let bit = 1u32 << (player.vocation_id.max(0) as u32);
    if spell.vocation_mask & bit == 0 {
        return Err(SpellFailReason::Vocation);
    }
    if player
        .spell_cooldown_end
        .get(&spell.id)
        .is_some_and(|&t| now_tick < t)
    {
        return Err(SpellFailReason::Cooldown);
    }
    if player
        .spell_group_cooldown_end
        .get(&spell.group_id)
        .is_some_and(|&t| now_tick < t)
    {
        return Err(SpellFailReason::GroupCooldown);
    }
    Ok(())
}

/// Record cooldowns after a successful cast at `now_tick`.
pub fn register_cast_cooldowns(
    cooldowns: &mut HashMap<u16, u64>,
    group_cooldowns: &mut HashMap<u8, u64>,
    spell: &SpellDefinition,
    now_tick: u64,
) {
    cooldowns.insert(spell.id, now_tick.saturating_add(spell.cooldown_ticks));
    group_cooldowns.insert(
        spell.group_id,
        now_tick.saturating_add(spell.group_cooldown_ticks),
    );
}

/// Relative `(dx, dy)` offsets from the spell anchor for each set tile in `area` (for map application).
pub fn matrix_tile_offsets(area: &MatrixArea) -> Vec<(i32, i32)> {
    let mut v = Vec::new();
    for r in 0..area.rows {
        for c in 0..area.cols {
            if area.get(r, c) {
                let dx = c as i32 - area.center_x as i32;
                let dy = r as i32 - area.center_y as i32;
                v.push((dx, dy));
            }
        }
    }
    v
}

/// Profile-driven spell damage (B4.7) — delegates to [`crate::combat::math::spell_damage`].
///
/// `base` is the spell's pre-scaling damage; `clamp_max_100` / `clamp_min_100` come from the spell's
/// flag bits (772 `Flags & 4` / `& 8`, `magic.cc:786`). Returns the scaled damage for the active
/// era (`2*level + 3*magicLevel` % multiplier by default; Tier-2 `getSpellDamage` overrides).
#[allow(clippy::too_many_arguments)]
pub fn spell_damage_scaled(
    profile: &crate::formulas::MechanicsProfile,
    hooks: &crate::formulas::FormulaHooks,
    level: i32,
    magic_level: i32,
    base: i32,
    clamp_max_100: bool,
    clamp_min_100: bool,
) -> i32 {
    crate::combat::math::spell_damage(
        profile,
        hooks,
        level,
        magic_level,
        base,
        clamp_max_100,
        clamp_min_100,
    )
}

/// Spell-table `RuneLevel` used by `CheckRuneLevel` (`magic.cc:662-678`).
///
/// Lua `rune:runeMagicLevel(n)` writes both fields; prefer `rune_magic_level`.
pub fn required_rune_magic_level(rune_magic_level: u32, magic_level: u32) -> u32 {
    if rune_magic_level > 0 {
        rune_magic_level
    } else {
        magic_level
    }
}

/// `CheckRuneLevel` — skip when `IgnoreSpellCheck` / `ALL_SPELLS` (`magic.cc:665`).
pub fn rune_magic_level_ok(player_ml: i32, required: u32, ignore_spell_check: bool) -> bool {
    if ignore_spell_check {
        return true;
    }
    player_ml >= required as i32
}

/// `UseMagicItem` dest-creature walk (`magic.cc:4059-4081`) of an attack rune.
///
/// The walk takes every creature that is not the caster, from the newest (`PlaceObject` puts it in
/// front, `map.cc:2017`) to the oldest, so it ends on the oldest one, whichever was clicked.
/// `creatures` is oldest first (tile push order). The caster is the target only when alone.
pub fn attack_rune_tile_target(caster: CreatureId, creatures: &[CreatureId]) -> Option<CreatureId> {
    let mut others = creatures.iter().filter(|&&id| id != caster);
    others.next().or_else(|| creatures.first()).copied()
}

/// The same walk for a rune that is not aggressive: the caster if they stand on the tile and
/// the version prefers them (`MechanicsProfile::healing_runes_prefer_caster`), otherwise the
/// creature used on. A click on the map names none (`seed`); it finds the newest creature,
/// which `PlaceObject` puts in front of the others (`map.cc:2017`) and the client draws on top.
pub fn healing_rune_tile_target(
    caster: CreatureId,
    creatures: &[CreatureId],
    seed: Option<CreatureId>,
    prefer_caster: bool,
) -> Option<CreatureId> {
    if prefer_caster && creatures.contains(&caster) {
        return Some(caster);
    }
    seed.filter(|id| creatures.contains(id))
        .or_else(|| creatures.last().copied())
}

#[cfg(test)]
#[path = "spell_tests.rs"]
mod tests;
