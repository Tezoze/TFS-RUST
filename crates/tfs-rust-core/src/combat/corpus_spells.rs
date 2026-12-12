//! Corpus spell outcomes the data pack does not express on its own.
//!
//! - Healing spells clear paralyze — `THealingImpact::handleCreature` `magic.cc:202-205`,
//!   spell `Heal` `magic.cc:2112-2117`. Life fluid calls that `Heal` (`magic.cc:4333`).
//! - Berserk — `magic.cc:3557-3561`: one `ComputeDamage(80, 20)`, then `level * scaled / 25`.
//!   Mana is `level * 4`.
//! - Fluids — `DrinkPotion` `magic.cc:4327-4334`: mana `100 + random(-50, 50)` via
//!   `RefreshMana`, life `50 + random(-25, 25)` via `Heal`. Both `CheckMana(..., 1000)`
//!   and `EFFECT_MAGIC_BLUE`.
//! - Food (`CreateFood`, `magic.cc`): `rand() % 2 + 1` foods, each `rand() % 7` from a
//!   fixed list, created at the caster.
//! - Spells whose `CastSpell` case rolls `ComputeDamage` before its handler's
//!   `CheckMana` (`magic.cc:3411-3600`) draw that roll even when the mana check fails.

use crate::formulas::{BerserkModel, BerserkTuning, FormulaHooks, MechanicsProfile};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use tfs_rust_common::enums::ConditionType;

use super::spell_damage;
use tfs_rust_lua::{ScriptError, ScriptResult};

impl GameWorld {
    /// Drop paralyze after a healing spell lands on a living creature.
    ///
    /// `health_before` is `SKILL_HITPOINTS` before the change (`magic.cc:2107`).
    /// `addHealth` must not call this. Life fluid does: `DrinkPotion` calls `Heal`.
    pub(crate) fn clear_paralyze_after_heal_spell(
        &mut self,
        target: CreatureId,
        health_before: i32,
    ) {
        if health_before <= 0 {
            return;
        }
        let removed = self.creatures.get_mut(target).is_some_and(|kind| {
            let before = kind.base().active_conditions.len();
            kind.base_mut()
                .active_conditions
                .retain(|c| c.ctype != ConditionType::Paralyze);
            before != kind.base().active_conditions.len()
        });
        if removed {
            self.on_condition_ended(target, ConditionType::Paralyze);
        }
    }

    /// `DrinkPotion` (`magic.cc:4327-4334`). One glibc roll, then `Heal` or `RefreshMana`.
    ///
    /// Both call `CheckMana` with a 1000 ms delay (`magic.cc:2099`, `:2246`) and play
    /// `EFFECT_MAGIC_BLUE` (13). `Heal` also clears paralyze when hit points were above 0.
    pub(crate) fn drink_potion(&mut self, creature_u64: u64, life: bool) -> ScriptResult<()> {
        let amount = if life {
            50 + self.parity_random(-25, 25)
        } else {
            100 + self.parity_random(-50, 50)
        };
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        // `Heal` / `RefreshMana` run `CheckMana(cr, 0, 0, 1000)`: zero mana and soul still
        // go through `Change`, one stats packet each, and the delay is a hardcoded 1000.
        let _ = self.rune_check_mana_cost(cid, 0, 0, 1000);
        let (health_before, pos) = match self.creatures.get(cid) {
            Some(kind) => (kind.base().health, kind.position()),
            None => return Err(ScriptError::CreatureNotFound),
        };
        if life {
            if health_before > 0 {
                self.clear_paralyze_after_heal_spell(cid, health_before);
            }
            self.lua_script_player_add_health(creature_u64, amount)?;
            if health_before > 0 {
                self.broadcast_magic_effect(pos, 13);
            }
        } else {
            self.lua_script_player_add_mana(creature_u64, amount)?;
            self.broadcast_magic_effect(pos, 13);
        }
        Ok(())
    }
}

/// `CreateFood` kinds in roll order: `GetNewObjectType` of its seven Group/Number pairs
/// (bread, meat, cheese, ham, apple, grapes, roll).
const CONJURED_FOOD: [u16; 7] = [3600, 3577, 3607, 3582, 3585, 3592, 3601];

impl GameWorld {
    /// `CreateFood` (`magic.cc`) after its `CheckMana`: `rand() % 2 + 1` foods, each kind
    /// `rand() % 7`, created at the caster (`CreateAtCreature`: inventory, else the floor).
    pub(crate) fn conjure_food(&mut self, creature_u64: u64) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        let count = self.parity_random(0, 1) + 1;
        for _ in 0..count {
            let kind = usize::try_from(self.parity_random(0, 6)).unwrap_or(0);
            self.create_at_creature(cid, tfs_rust_common::ItemTypeId(CONJURED_FOOD[kind]), 1);
        }
        Ok(())
    }
}

impl GameWorld {
    /// Post-8.0 weapon berserk range for a player: the skill and attack of the weapon a melee
    /// hit would use (`player_get_attack_value`), through [`berserk_weapon_range`].
    pub(crate) fn player_berserk_weapon_range(&self, cid: CreatureId) -> (i32, i32) {
        let (attack, skill_nr) = self.player_get_attack_value(cid);
        let (level, skill) = match self.creatures.get(cid) {
            Some(crate::creature::CreatureKind::Player(p)) => (
                p.level,
                p.skill_level_profile(skill_nr, &self.mechanics.profile),
            ),
            _ => return (0, 0),
        };
        berserk_weapon_range(&self.mechanics.profile.berserk, level, skill, attack)
    }
}

/// Berserk damage after the variation roll (`magic.cc:3559`).
///
/// `rolled` is `80 + random(-20, 20)`. The multiplier is `ComputeDamage` with the
/// spell's `& 4` cap (`clamp_max_100`). Then `(level * scaled) / 25`.
pub(crate) fn berserk_hit(
    profile: &MechanicsProfile,
    hooks: &FormulaHooks,
    level: i32,
    magic_level: i32,
    rolled: i32,
    clamp_max_100: bool,
    clamp_min_100: bool,
) -> i32 {
    let scaled = spell_damage(
        profile,
        hooks,
        level,
        magic_level,
        rolled,
        clamp_max_100,
        clamp_min_100,
    );
    (level * scaled) / 25
}

/// Post-8.0 weapon berserk range before the roll ([`BerserkModel::Weapon`]):
/// `level / level_div + skill * attack * mult + base` for each end. `max` is never below `min`.
pub(crate) fn berserk_weapon_range(
    tuning: &BerserkTuning,
    level: i32,
    skill: i32,
    attack: i32,
) -> (i32, i32) {
    let level_term = if tuning.level_div > 0 {
        level.max(0) / tuning.level_div
    } else {
        0
    };
    let product = f64::from(skill.max(0)) * f64::from(attack.max(0));
    let end = |mult: f64, base: i32| {
        let v = f64::from(level_term) + (product * mult).floor() + f64::from(base);
        v.clamp(0.0, f64::from(i32::MAX)) as i32
    };
    let min = end(tuning.min_mult, tuning.min_base);
    let max = end(tuning.max_mult, tuning.max_base).max(min);
    (min, max)
}

/// Spoken mana. 7.72 berserk is `level * 4` (`magic.cc:3560`), not `manaPercent`;
/// the post-8.0 weapon berserk costs the flat `formulas.berserk.mana`.
pub(crate) fn spoken_mana_cost(
    berserk: &BerserkTuning,
    words: &str,
    level: i32,
    max_mana: i32,
    flat: u32,
    percent: u32,
) -> u32 {
    if words.eq_ignore_ascii_case("ex,ori") {
        return match berserk.model {
            BerserkModel::Classic => u32::try_from(level.max(0))
                .unwrap_or(u32::MAX)
                .saturating_mul(4),
            BerserkModel::Weapon => berserk.mana,
        };
    }
    if percent > 0 {
        let max = u32::try_from(max_mana.max(0)).unwrap_or(0);
        max.saturating_mul(percent) / 100
    } else {
        flat
    }
}

/// `ComputeDamage` variation a spoken spell rolls before `CheckMana`, by its words
/// (`CastSpell` cases 1-3, 13, 19, 22-24, 56, 80, 82, 84, 87-89 in `magic.cc`).
/// `None` for spells that roll nothing before the mana check.
pub(crate) fn roll_before_mana_check(words: &str) -> Option<i32> {
    const ROLLS: &[(&str, i32)] = &[
        ("exura", 10),
        ("exuragran", 20),
        ("exuravita", 50),
        ("exevomorthur", 50),
        ("exevoflamhur", 10),
        ("exevovislux", 20),
        ("exevogranvislux", 80),
        ("exevogranmasvis", 50),
        ("exevogranmaspox", 50),
        ("exori", 20),
        ("exuragranmasres", 40),
        ("exurasio", 40),
        ("exorimort", 10),
        ("exorivis", 10),
        ("exoriflam", 10),
    ];
    let key: String = words
        .chars()
        .filter(|c| !matches!(c, ',' | ' '))
        .map(|c| c.to_ascii_lowercase())
        .collect();
    ROLLS.iter().find(|(w, _)| *w == key).map(|(_, v)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::condition::{ActiveCondition, ConditionData};
    use crate::test_support::{
        ensure_walkable_tile_if_absent, insert_player, minimal_world, sim_hero_player,
    };
    use slotmap::Key;
    use tfs_rust_common::Position;
    use tfs_rust_common::enums::ConditionType;
    use tfs_rust_lua::CombatExecuteRequest;

    fn paralyze() -> ActiveCondition {
        ActiveCondition::new(
            1,
            0,
            ConditionType::Paralyze,
            ConditionData::Speed { flat_delta: -100 },
            Some(10),
        )
    }

    fn place_player(world: &mut GameWorld, name: &str) -> (crate::ids::CreatureId, u64) {
        let pos = Position::new(100, 100, 7);
        let mut player = sim_hero_player(name, pos);
        player.base.health = 80;
        player.base.max_health = 400;
        player.mana = 0;
        player.max_mana = 200;
        player.base.active_conditions.push(paralyze());
        let cid = insert_player(world, player);
        ensure_walkable_tile_if_absent(&mut world.map, pos);
        world.map.register_creature_at(pos, cid);
        (cid, cid.data().as_ffi())
    }

    #[test]
    fn heal_spell_clears_paralyze_without_dispel() {
        let mut world = minimal_world();
        let (cid, ffi) = place_player(&mut world, "Healer");
        let pos = Position::new(100, 100, 7);
        let req = CombatExecuteRequest {
            caster_id: ffi,
            center_x: pos.x,
            center_y: pos.y,
            center_z: pos.z,
            caster_x: pos.x,
            caster_y: pos.y,
            caster_z: pos.z,
            combat_type: 128,
            effect: 0,
            aggressive: false,
            block_armor: false,
            block_shield: false,
            area_offsets: vec![(0, 0)],
            damage_min: 30,
            damage_max: 30,
            conditions: vec![],
            dispel_type: None,
            create_item: 0,
            no_damage: false,
            distance_effect: 0,
            target_caster_or_topmost: false,
        };
        world.combat_execute_from_lua(&req).expect("heal");
        let kind = world.creatures.get(cid).unwrap();
        assert_eq!(kind.base().health, 110);
        assert!(
            !kind
                .base()
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::Paralyze),
            "a healing spell clears paralyze without COMBAT_PARAM_DISPEL"
        );
    }

    #[test]
    fn life_fluid_clears_paralyze_and_sets_spell_exhaust() {
        let mut world = minimal_world();
        world.seed_parity_rng(3);
        let expected = 50 + {
            let probe = minimal_world();
            let mut probe = probe;
            probe.seed_parity_rng(3);
            probe.parity_random(-25, 25)
        };
        let (cid, ffi) = place_player(&mut world, "Drinker");
        let now = world.now_ms();
        world.drink_potion(ffi, true).expect("life");
        let kind = world.creatures.get(cid).unwrap();
        assert_eq!(kind.base().health, 80 + expected);
        assert!(
            !kind
                .base()
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::Paralyze),
            "life fluid goes through Heal and clears paralyze"
        );
        assert_eq!(
            kind.base().earliest_spell_server_ms,
            now.saturating_add(1000),
            "CheckMana delay is 1000 ms"
        );
    }

    #[test]
    fn mana_fluid_uses_glibc_roll() {
        let mut world = minimal_world();
        world.seed_parity_rng(9);
        let mut probe = minimal_world();
        probe.seed_parity_rng(9);
        let expected = 100 + probe.parity_random(-50, 50);
        let (cid, ffi) = place_player(&mut world, "Mage");
        let now = world.now_ms();
        world.drink_potion(ffi, false).expect("mana");
        let (mana, earliest) = match world.creatures.get(cid).unwrap() {
            crate::creature::CreatureKind::Player(p) => (p.mana, p.base.earliest_spell_server_ms),
            _ => panic!("player"),
        };
        assert_eq!(mana, expected);
        assert!((50..=150).contains(&mana));
        assert_eq!(earliest, now.saturating_add(1000));
    }

    #[test]
    fn berserk_scales_the_roll_then_divides_by_level() {
        let world = minimal_world();
        let profile = &world.mechanics.profile;
        let hooks = &world.mechanics.hooks;
        // level 20, ml 5, roll 60: mult 55, scaled 33, hit 20*33/25 = 26.
        assert_eq!(berserk_hit(profile, hooks, 20, 5, 60, true, false), 26);
        // Cap at 100: level 50, ml 10, roll 80 → 50*80/25 = 160.
        assert_eq!(berserk_hit(profile, hooks, 50, 10, 80, true, false), 160);
    }

    #[test]
    fn weapon_berserk_scales_with_skill_and_attack() {
        let t = BerserkTuning::WEAPON_800;
        // Level 100, sword 80, attack 40: product 3200. min 20 + 96 + 7, max 20 + 160 + 11.
        assert_eq!(berserk_weapon_range(&t, 100, 80, 40), (123, 191));
        // Fists at level 35 with skill 10 and attack 7: product 70.
        assert_eq!(berserk_weapon_range(&t, 35, 10, 7), (7 + 2 + 7, 7 + 3 + 11));
        // A level term of 0 is off.
        let no_level = BerserkTuning { level_div: 0, ..t };
        assert_eq!(berserk_weapon_range(&no_level, 100, 80, 40), (103, 171));
    }

    #[test]
    fn weapon_berserk_costs_flat_mana() {
        let t = BerserkTuning::WEAPON_800;
        assert_eq!(spoken_mana_cost(&t, "ex,ori", 35, 500, 0, 80), 115);
        assert_eq!(spoken_mana_cost(&t, "ex,ori", 200, 500, 0, 80), 115);
        assert_eq!(spoken_mana_cost(&t, "ex,ura", 35, 500, 20, 0), 20);
    }

    #[test]
    fn rolls_before_mana_check_by_words() {
        assert_eq!(roll_before_mana_check("ex,ura, gran"), Some(20));
        assert_eq!(roll_before_mana_check("ex,ori"), Some(20));
        assert_eq!(roll_before_mana_check("ut,ani, hur"), None);
    }

    #[test]
    fn berserk_mana_is_four_times_level() {
        assert_eq!(
            spoken_mana_cost(&BerserkTuning::CLASSIC_772, "ex,ori", 35, 500, 0, 80),
            140
        );
        assert_eq!(
            spoken_mana_cost(&BerserkTuning::CLASSIC_772, "ex,ura", 35, 500, 0, 0),
            0
        );
        assert_eq!(
            spoken_mana_cost(
                &BerserkTuning::CLASSIC_772,
                "ex,evo, vis, lux",
                20,
                400,
                0,
                0
            ),
            0
        );
        assert_eq!(
            spoken_mana_cost(&BerserkTuning::CLASSIC_772, "ex,ura", 8, 100, 20, 0),
            20
        );
    }

    #[test]
    fn poison_storm_uses_the_full_disc() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/scripts/spells/attack/poison_storm.lua");
        let src = std::fs::read_to_string(&path).expect("poison_storm.lua");
        assert!(
            src.contains("AREA_CIRCLE6X6"),
            "radius 8 is the 101-tile disc"
        );
        assert!(
            !src.contains("AREA_CIRCLE5X5"),
            "radius 6 is ultimate explosion, not poison storm"
        );
        assert!(
            src.contains("combat:execute"),
            "the disc must show EFFECT_POISON"
        );
        assert!(
            src.contains("target:getId() ~= casterId"),
            "the caster is not poisoned"
        );
        assert_eq!(super::super::disc_tile_count(7), 101);
    }
}
