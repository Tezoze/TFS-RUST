//! Native spell/rune cast for pure `combat:execute` scripts — skip `onCastSpell` Lua.
//!
//! Pack: TFS `InstantSpell::castSpell` → `Combat::doCombat` — `spells.cpp` / `combat.cpp`.
//! Boot specs from [`tfs_rust_lua::compile_native_spell_combats`].

use rustc_hash::FxHashMap;
use slotmap::Key;
use tfs_rust_common::{Position, ScriptContext};
use tfs_rust_lua::{
    CombatExecuteRequest, CompiledNativeSpellCombat, CompiledSpellDamage, oriented_area_offsets,
};

use crate::game_world::GameWorld;
use crate::ids::CreatureId;

/// Boot-built registry of native combat casts keyed by spell words or `rune:{id}`.
#[derive(Debug, Default, Clone)]
pub struct NativeSpellCombatRegistry {
    entries: FxHashMap<String, CompiledNativeSpellCombat>,
}

impl NativeSpellCombatRegistry {
    pub fn from_compiled(compiled: Vec<CompiledNativeSpellCombat>) -> Self {
        let mut entries = FxHashMap::default();
        for entry in compiled {
            entries.insert(entry.key.clone(), entry);
        }
        Self { entries }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_native(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    fn get(&self, key: &str) -> Option<&CompiledNativeSpellCombat> {
        self.entries.get(key)
    }
}

/// The names of all spells and runes, by what runs when one is cast.
#[derive(Debug, Default)]
pub struct SpellRuns {
    /// A `rule` line; no Lua runs.
    pub rule: Vec<String>,
    /// A simple `Combat` script that the server read at the start; no Lua runs.
    pub combat: Vec<String>,
    /// `onCastSpell` runs.
    pub lua: Vec<String>,
}

impl SpellRuns {
    pub fn of(
        spells: &tfs_rust_content::spells::SpellRegistry,
        combats: &NativeSpellCombatRegistry,
        files: &tfs_rust_lua::ScriptFiles,
    ) -> Self {
        let instants = spells
            .instant_by_words
            .iter()
            .map(|(words, s)| (words.clone(), s.name.clone(), &s.rule));
        let runes = spells.runes_by_id.iter().map(|(id, r)| {
            let name = if r.name.is_empty() { "rune" } else { &r.name };
            (format!("rune:{id}"), format!("{name} [{id}]"), &r.rule)
        });
        let mut out = Self::default();
        for (key, mut name, rule) in instants.chain(runes) {
            // Most runes have no name of their own.
            if name.starts_with("rune [")
                && let Some(file) = files.spell_file(&key).and_then(|f| f.file_stem())
            {
                name = name.replacen("rune", &file.to_string_lossy(), 1);
            }
            let list = if rule.as_ref().is_some_and(|rule| !rule.only_checks()) {
                &mut out.rule
            } else if combats.is_native(&key) {
                &mut out.combat
            } else {
                &mut out.lua
            };
            list.push(name);
        }
        for list in [&mut out.rule, &mut out.combat, &mut out.lua] {
            list.sort();
        }
        out
    }
}

/// `Some(ok)` when a native handler ran; `None` → fall back to Lua `onCastSpell`.
pub fn try_native_instant_cast(
    world: &mut GameWorld,
    words: &str,
    cid: CreatureId,
    need_direction: bool,
    has_param: bool,
    param: &str,
) -> Option<bool> {
    let key = words.to_ascii_lowercase();
    let compiled = world.native_spell_combats.get(&key)?.clone();
    let (center, directional) = resolve_instant_center(
        world,
        cid,
        need_direction || compiled.need_direction,
        has_param,
        param,
    )?;
    Some(execute_compiled(world, cid, &compiled, center, directional))
}

/// Native instant cast centred on `target` (8.1 targeted instants).
pub fn try_native_instant_cast_at(
    world: &mut GameWorld,
    words: &str,
    cid: CreatureId,
    target: CreatureId,
) -> Option<bool> {
    let key = words.to_ascii_lowercase();
    let compiled = world.native_spell_combats.get(&key)?.clone();
    let center = world.creatures.get(target)?.position();
    Some(execute_compiled(world, cid, &compiled, center, false))
}

/// Native rune `onCastSpell` — `rune:{item_id}` key.
pub fn try_native_rune_cast(
    world: &mut GameWorld,
    rune_id: tfs_rust_common::ItemTypeId,
    cid: CreatureId,
    target_creature: Option<CreatureId>,
    target_pos: Option<(u16, u16, u8)>,
) -> Option<bool> {
    let key = format!("rune:{rune_id}");
    let compiled = world.native_spell_combats.get(&key)?.clone();
    let center = resolve_rune_center(world, cid, target_creature, target_pos)?;
    Some(execute_compiled(world, cid, &compiled, center, false))
}

fn resolve_instant_center(
    world: &GameWorld,
    cid: CreatureId,
    need_direction: bool,
    has_param: bool,
    param: &str,
) -> Option<(Position, bool)> {
    let cid_u64 = cid.data().as_ffi();
    if has_param && !param.is_empty() {
        let target = world.get_player_by_name(param.trim())?;
        return world.get_player_position(target).map(|p| (p, false));
    }
    let caster_pos = world.get_player_position(cid_u64)?;
    if !need_direction {
        return Some((caster_pos, false));
    }
    let dir = world.get_player_direction(cid_u64)?;
    Some((offset_by_direction(caster_pos, dir), true))
}

fn resolve_rune_center(
    world: &GameWorld,
    cid: CreatureId,
    target_creature: Option<CreatureId>,
    target_pos: Option<(u16, u16, u8)>,
) -> Option<Position> {
    if let Some(tid) = target_creature {
        return world.creatures.get(tid).map(|k| k.position());
    }
    if let Some((x, y, z)) = target_pos {
        return Some(Position::new(x, y, z));
    }
    world.get_player_position(cid.data().as_ffi())
}

fn offset_by_direction(pos: Position, dir: u8) -> Position {
    let (dx, dy) = match dir {
        0 => (0i16, -1),
        1 => (1, 0),
        2 => (0, 1),
        3 => (-1, 0),
        4 => (-1, 1),
        5 => (1, 1),
        6 => (-1, -1),
        7 => (1, -1),
        _ => (0, 0),
    };
    Position::new(
        (pos.x as i16 + dx).max(0) as u16,
        (pos.y as i16 + dy).max(0) as u16,
        pos.z,
    )
}

fn execute_compiled(
    world: &mut GameWorld,
    cid: CreatureId,
    compiled: &CompiledNativeSpellCombat,
    center: Position,
    directional: bool,
) -> bool {
    let caster_pos = world.creatures.get(cid).map_or(center, |k| k.position());
    let dx = i32::from(center.x) - i32::from(caster_pos.x);
    let dy = i32::from(center.y) - i32::from(caster_pos.y);
    let mut area_offsets = match &compiled.area {
        Some(area) => oriented_area_offsets(area, dx, dy),
        None => vec![(0, 0)],
    };
    // 7.72 visits beam/wave tiles in `AngleShapeSpell` order and every other
    // area in `Circle` ring order; effects go out per tile in that order.
    let facing = directional.then_some((dx.signum(), dy.signum()));
    crate::combat::spell_tile_order::order_spell_offsets(&mut area_offsets, facing);
    let (damage_min, damage_max) = resolve_damage(world, cid, compiled);
    let request = CombatExecuteRequest {
        caster_id: cid.data().as_ffi(),
        center_x: center.x,
        center_y: center.y,
        center_z: center.z,
        caster_x: caster_pos.x,
        caster_y: caster_pos.y,
        caster_z: caster_pos.z,
        combat_type: compiled.combat_type,
        effect: compiled.effect,
        aggressive: compiled.aggressive,
        block_armor: compiled.block_armor,
        block_shield: compiled.block_shield,
        area_offsets,
        damage_min,
        damage_max,
        conditions: compiled.conditions.clone(),
        dispel_type: if compiled.dispel_type != 0 {
            Some(compiled.dispel_type)
        } else {
            None
        },
        create_item: compiled.create_item,
        no_damage: compiled.no_damage,
        distance_effect: compiled.distance_effect,
        target_caster_or_topmost: compiled.target_caster_or_topmost,
    };
    world.combat_execute_from_lua(&request).is_ok()
}

fn resolve_damage(
    world: &GameWorld,
    cid: CreatureId,
    compiled: &CompiledNativeSpellCombat,
) -> (i32, i32) {
    let cid_u64 = cid.data().as_ffi();
    match &compiled.damage {
        CompiledSpellDamage::None => (0, 0),
        CompiledSpellDamage::LevelMagic {
            base,
            variation,
            limit_min,
            limit_max,
            healing,
            additive,
        } => {
            let additive = additive.map(|coeffs| coeffs.to_f64());
            let coeff = if *healing {
                world.mechanics.profile.heal_coeff
            } else {
                world.mechanics.profile.spell_coeff
            };
            if coeff.mode != crate::formulas::SpellFormulaMode::Additive {
                // 772 `ComputeDamage` (`magic.cc:776-797`): one `random(-Variation,
                // Variation)` on the base, then the level/magic scale, once per cast;
                // every target takes that value. A uniform roll between the scaled
                // endpoints is a different distribution and draws once per target.
                let level = world.get_player_level(cid_u64).unwrap_or(0);
                let magic = world.get_player_magic_level(cid_u64).unwrap_or(0);
                let rolled = if *variation != 0 {
                    *base + world.parity_random(-*variation, *variation)
                } else {
                    *base
                };
                let scale = if *healing {
                    crate::combat::math::heal_damage
                } else {
                    crate::combat::math::spell_damage
                };
                let hit = scale(
                    &world.mechanics.profile,
                    &world.mechanics.hooks,
                    level,
                    magic,
                    rolled,
                    *limit_max,
                    *limit_min,
                );
                return if *healing { (hit, hit) } else { (-hit, -hit) };
            }
            let (lo, hi) = if *healing {
                world.compute_heal_spell_range(
                    cid_u64, *base, *variation, *limit_min, *limit_max, additive,
                )
            } else {
                world.compute_spell_range(
                    cid_u64, *base, *variation, *limit_min, *limit_max, additive,
                )
            };
            if *healing { (lo, hi) } else { (-lo, -hi) }
        }
        CompiledSpellDamage::Skill {
            base,
            variation,
            limit_min,
            limit_max,
        } => {
            // Post-8.0 weapon berserk: uniform roll over the weapon range (theory, no CipSoft source).
            if world.mechanics.profile.berserk.model == crate::formulas::BerserkModel::Weapon {
                let (lo, hi) = world.player_berserk_weapon_range(cid);
                let hit = world.parity_random(lo, hi);
                return (-hit, -hit);
            }
            // Berserk: roll variation, then scale, then `level / 25` (`magic.cc:3559`).
            // A uniform roll between the scaled endpoints is a different distribution.
            let level = world.get_player_level(cid_u64).unwrap_or(0);
            let magic = world.get_player_magic_level(cid_u64).unwrap_or(0);
            let rolled = if *variation != 0 {
                *base + world.parity_random(-*variation, *variation)
            } else {
                *base
            };
            let hit = crate::combat::corpus_spells::berserk_hit(
                &world.mechanics.profile,
                &world.mechanics.hooks,
                level,
                magic,
                rolled,
                *limit_max,
                *limit_min,
            );
            (-hit, -hit)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tfs_rust_lua::compile_native_spell_combats;

    #[test]
    fn registry_finds_energy_strike() {
        let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !data
            .join("scripts/spells/attack/energy_strike.lua")
            .exists()
        {
            return;
        }
        let reg = NativeSpellCombatRegistry::from_compiled(compile_native_spell_combats(&data));
        assert!(reg.is_native("ex,ori, vis"));
    }
}
