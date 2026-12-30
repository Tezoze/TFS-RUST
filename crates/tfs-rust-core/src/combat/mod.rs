//! Combat dispatch: health / mana / conditions / dispel.
// C++ reference: `combat.cpp` `Combat::doTargetCombat`, `Game::combatChangeHealth`.

pub mod aoe;
pub mod circles;
pub mod corpus_spells;
pub mod math;
pub mod pvp;
pub mod rng;
pub mod spell_tile_order;

use crate::condition::{ActiveCondition, add_condition_merge};
use crate::creature::CreatureKind;
use crate::ids::CreatureId;
use tfs_rust_common::enums::CombatType;

pub use circles::{DISC_RINGS, MAX_DISC_RADIUS, disc_offsets, disc_tile_count};
pub use math::{
    DotElement, FightMode, armor_reduction, attack_speed_ms, classic_probe_sample,
    classic_probe_sample_raw, condition_tick, defense_gate_ms, defense_value,
    distribute_experience, experience_for_level, formula_skill_damage_bounds,
    melee_damage_after_defense_and_armor, player_attack_sample, player_weapon_damage,
    probe_damage_ceiling, probe_hit, probe_value, pvp_kill_experience_amount, req_skill_tries,
    spell_damage, spell_damage_range, spell_formula_multiplier, weapon_damage,
};
pub use pvp::{
    CombatDenyReason, PlayerPvpSnapshot, can_player_attack_player, is_in_pvp_zone, is_protected,
};
pub use rng::{
    normal_random, normal_random_glibc, triangular_random, triangular_random_glibc, uniform_random,
    uniform_random_glibc,
};

/// Primary + secondary damage packet (TFS `CombatDamage` simplified).
#[derive(Debug, Clone, Copy)]
pub struct CombatDamage {
    pub primary: (CombatType, i32),
    pub secondary: (CombatType, i32),
}

/// Where a hit comes from: the `origin` of `onHealthChange` (TFS `CombatOrigin`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum HitOrigin {
    /// Poison, fire and energy ticks, and fields.
    Condition = 1,
    /// Spells, runes and everything else.
    Spell = 2,
    Melee = 3,
    /// Bows, thrown weapons, wands and rods.
    Ranged = 4,
}

/// Parameters for [`execute`].
#[derive(Debug, Clone)]
pub struct CombatParams {
    pub primary_type: CombatType,
    /// If set, removes matching conditions instead of dealing damage.
    pub dispel: Option<tfs_rust_common::enums::ConditionType>,
    /// If set, merges a new condition onto the target (no HP change in this branch).
    pub apply_condition: Option<ActiveCondition>,
    /// H1 — Target armor value for Physical damage subtraction in the shared path.
    /// When `Some`, `combat_execute_with_stimulus` draws `armor_reduction` and subtracts
    /// it after PvP-half/absorb, before mana shield (`crmain.cc:624-630`).
    /// Callers that pre-rolled armor (legacy) leave this `None`.
    pub armor: Option<i32>,
    /// No halving between players, for this hit and for the ticks it leaves
    /// (`MechanicsProfile::fields_hit_players_in_full`).
    pub full_player_damage: bool,
    pub origin: HitOrigin,
}

impl Default for CombatParams {
    fn default() -> Self {
        Self {
            primary_type: CombatType::Physical,
            dispel: None,
            apply_condition: None,
            armor: None,
            full_player_damage: false,
            origin: HitOrigin::Spell,
        }
    }
}

/// Optional combat-list credit context for [`execute`] / [`apply_health_delta`].
///
/// 772 records clamped HP loss after absorb (`crmain.cc:690-703`) and splits summon
/// damage half to attacker + responsible master.
#[derive(Debug, Clone, Copy)]
pub struct CombatListCredit {
    pub round_nr: u32,
    /// Master (or self) responsible for the attack — when ≠ attacker, each gets `dmg/2`.
    /// `None`: the attacker's master no longer exists (`Responsible == NULL`), so only the
    /// attacker's half is recorded.
    pub responsible: Option<CreatureId>,
}

/// Apply combat result to `target`: health/mana/conditions/dispel.
/// Returns `true` if any change was applied.  
// C++ reference: `Game::combatChangeHealth`, `Combat::Combat::doTargetCombat`.
pub fn execute(
    creatures: &mut crate::creature::store::CreatureStore,
    attacker: Option<CreatureId>,
    target: CreatureId,
    damage: &CombatDamage,
    params: &CombatParams,
) -> bool {
    execute_with_credit(creatures, attacker, target, damage, params, None)
}

/// Like [`execute`], but records combat-list credit with round/summon split when `credit` is set.
pub fn execute_with_credit(
    creatures: &mut crate::creature::store::CreatureStore,
    attacker: Option<CreatureId>,
    target: CreatureId,
    damage: &CombatDamage,
    params: &CombatParams,
    credit: Option<CombatListCredit>,
) -> bool {
    if let Some(dt) = params.dispel {
        return dispel_conditions(creatures, target, dt);
    }

    let mut applied_condition = false;
    if let Some(ref cond) = params.apply_condition {
        // When Lua / melee poison proc applies a DoT condition with a known attacker,
        // store `*DamageOrigin` so Event ticks credit the killer (`crmain.cc:587-609`).
        if let Some(aid) = attacker {
            set_dot_damage_origin(creatures, target, aid, cond.ctype);
        }
        apply_condition(creatures, target, cond.clone());
        applied_condition = true;
    }

    if params.primary_type == CombatType::ManaDrain || damage.primary.0 == CombatType::ManaDrain {
        return apply_mana_change(creatures, target, damage.primary.1 + damage.secondary.1)
            || applied_condition;
    }

    let total = damage.primary.1 + damage.secondary.1;
    apply_health_delta(creatures, attacker, target, total, damage.primary.0, credit)
        || applied_condition
}

fn apply_mana_change(
    creatures: &mut crate::creature::store::CreatureStore,
    target: CreatureId,
    delta: i32,
) -> bool {
    let Some(kind) = creatures.get_mut(target) else {
        return false;
    };
    match kind {
        CreatureKind::Player(p) => {
            p.mana = (p.mana + delta).clamp(0, p.max_mana);
            true
        }
        CreatureKind::Monster(_) | CreatureKind::Npc(_) => false,
    }
}

fn apply_health_delta(
    creatures: &mut crate::creature::store::CreatureStore,
    attacker: Option<CreatureId>,
    target: CreatureId,
    delta: i32,
    combat_type: CombatType,
    credit: Option<CombatListCredit>,
) -> bool {
    // Belt-and-suspenders: NPCs never take HP loss (TFS `Npc::isAttackable` false).
    // Primary gate is `combat_execute_with_stimulus`; this covers direct `combat::execute` callers.
    if delta < 0 && matches!(creatures.get(target), Some(CreatureKind::Npc(_))) {
        return false;
    }
    let Some(kind) = creatures.get_mut(target) else {
        return false;
    };
    let old_hp = kind.base().health;
    // crmain.cc:690-693,791 clamp Damage to HitPoints first, so `Damage == HitPoints`
    // holds for every lethal blow, overkill included; it gates the amulet-of-loss scan.
    let exact_lethal = delta < 0 && old_hp > 0 && old_hp + delta <= 0;
    let new_hp = (old_hp + delta).clamp(0, kind.base().max_health);
    {
        let base = kind.base_mut();
        if new_hp < old_hp {
            // Stamp even when attacker is None (env / DoT origin gone) — `RecordDeath` remarks.
            base.last_damage_type = combat_type;
            let lost = (old_hp - new_hp) as u64;
            // `Damage(Attacker, …)`: the murderer is whoever dealt this very hit, or nobody
            // when it is the poison of a creature that is gone.
            base.last_hit_by = attacker;
            if let Some(aid) = attacker {
                if let Some(c) = credit {
                    // 772 summon split (`crmain.cc:698-703`). The original binary adds the
                    // responsible master's half first, then the attacker's (fusion32 adds the
                    // attacker first), and skips the master's half when the master is gone.
                    match c.responsible {
                        Some(r) if r == aid => base.damage_map.add(aid, lost, c.round_nr),
                        Some(r) => {
                            base.damage_map.add(r, lost / 2, c.round_nr);
                            base.damage_map.add(aid, lost / 2, c.round_nr);
                        }
                        None => base.damage_map.add(aid, lost / 2, c.round_nr),
                    }
                } else {
                    // Callers without round context still record damage (timestamp 0).
                    base.damage_map.add(aid, lost, 0);
                }
            }
        }
        base.health = new_hp;
    }
    if exact_lethal && let CreatureKind::Player(p) = kind {
        p.exact_lethal_blow = true;
    }
    old_hp != new_hp
}

fn dispel_conditions(
    creatures: &mut crate::creature::store::CreatureStore,
    target: CreatureId,
    dtype: tfs_rust_common::enums::ConditionType,
) -> bool {
    let Some(kind) = creatures.get_mut(target) else {
        return false;
    };
    let base = kind.base_mut();
    let before = base.active_conditions.len();
    crate::condition::del_timers(&mut base.active_conditions, |c| c.ctype == dtype);
    before != base.active_conditions.len()
}

/// Store poison/fire/energy DoT credit origin on the target (`crmain.cc:587-609`).
pub fn set_dot_damage_origin(
    creatures: &mut crate::creature::store::CreatureStore,
    target: CreatureId,
    origin: CreatureId,
    ctype: tfs_rust_common::enums::ConditionType,
) {
    if let Some(kind) = creatures.get_mut(target) {
        match ctype {
            tfs_rust_common::enums::ConditionType::Poison => {
                kind.base_mut().poison_damage_origin = Some(origin);
            }
            tfs_rust_common::enums::ConditionType::Fire => {
                kind.base_mut().fire_damage_origin = Some(origin);
            }
            tfs_rust_common::enums::ConditionType::Energy => {
                kind.base_mut().energy_damage_origin = Some(origin);
            }
            _ => {}
        }
    }
}

/// Add or merge a condition on the target creature.
pub fn apply_condition(
    creatures: &mut crate::creature::store::CreatureStore,
    target: CreatureId,
    cond: ActiveCondition,
) {
    // TFS `Npc::isImmune(ConditionType_t)` when `!attackable` (`npc.h:305-307`).
    if matches!(creatures.get(target), Some(CreatureKind::Npc(_))) {
        return;
    }
    let Some(kind) = creatures.get_mut(target) else {
        return;
    };
    add_condition_merge(&mut kind.base_mut().active_conditions, cond);
}

/// TFS `Game::combatGetTypeInfo` non-physical hit-effect mapping.
///
/// Returns the raw client wire effect byte for a typed damage hit. Physical hits
/// are handled separately by `physical_hit_effect` keyed on the victim's blood
/// family (`creature/monster_inventory.rs`).
///
/// C++ reference:
/// - 1098 `Game::combatGetTypeInfo` — `src/game.cpp:3999-4065`.
/// - 772 `TCreature::Damage` typed branch — `tibia-game-master/src/crmain.cc:744-754`.
pub fn combat_type_hit_effect(combat_type: CombatType) -> Option<u8> {
    match combat_type {
        CombatType::Energy => Some(12), // CONST_ME_ENERGYHIT / EFFECT_ENERGY_HIT
        CombatType::Earth => Some(9),   // CONST_ME_GREEN_RINGS / EFFECT_POISON
        CombatType::Fire => Some(16),   // CONST_ME_HITBYFIRE / EFFECT_FIRE
        CombatType::LifeDrain => Some(14), // CONST_ME_MAGIC_RED / EFFECT_MAGIC_RED
        CombatType::ManaDrain => Some(14), // EFFECT_MAGIC_RED — `crmain.cc:655`
        // 8.1 elements; last-resort source TFS 8.60 `combatGetTypeInfo`.
        CombatType::Ice => Some(44),   // CONST_ME_ICEATTACK
        CombatType::Holy => Some(40),  // CONST_ME_HOLYDAMAGE
        CombatType::Death => Some(39), // CONST_ME_SMALLCLOUDS
        CombatType::Drown => Some(2),  // CONST_ME_LOSEENERGY
        _ => None,
    }
}

#[cfg(test)]
mod summon_split_tests {
    use super::*;
    use tfs_rust_common::ItemTypeId;

    use crate::test_world::support::{
        beat_driven_test_world, ensure_walkable_tile, insert_player, test_player,
    };
    use tfs_rust_common::Position;

    /// B8 — summon damage splits half to attacker + master (`crmain.cc:698-703`).
    #[test]
    fn summon_damage_splits_between_attacker_and_master() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        let master_pos = Position::new(101, 100, 7);
        let summon_pos = Position::new(102, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, ItemTypeId(150));
        ensure_walkable_tile(&mut world.map, master_pos, ItemTypeId(150));
        ensure_walkable_tile(&mut world.map, summon_pos, ItemTypeId(150));

        let mut victim = test_player("Victim", pos);
        victim.base.health = 100;
        victim.base.max_health = 100;
        let victim_id = insert_player(&mut world, victim);
        let master_id = insert_player(&mut world, test_player("Master", master_pos));
        let summon_id = insert_player(&mut world, test_player("Summon", summon_pos));
        if let Some(s) = world.creatures.player_mut(summon_id) {
            s.base.master = Some(master_id);
        }

        let credit = CombatListCredit {
            round_nr: 10,
            responsible: Some(master_id),
        };
        let _ = execute_with_credit(
            &mut world.creatures,
            Some(summon_id),
            victim_id,
            &CombatDamage {
                primary: (CombatType::Physical, -21),
                secondary: (CombatType::Physical, 0),
            },
            &CombatParams::default(),
            Some(credit),
        );
        let map = &world.creatures.get(victim_id).unwrap().base().damage_map;
        // 21 → half 10 each (integer division).
        assert_eq!(map.damage_by(summon_id), 10);
        assert_eq!(map.damage_by(master_id), 10);
    }
}
