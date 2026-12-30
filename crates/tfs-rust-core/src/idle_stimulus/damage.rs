//! Damage application: `TCombat` damage with its stimulus, periodic condition damage,
//! mana drain, mana shield, and the monster `DamageStimulus` (`crcombat.cc`, `crnonpl.cc:2304`).

use crate::combat::{CombatDamage, CombatParams};
use crate::condition::{ActiveCondition, ConditionData};
use crate::creature::{CreatureKind, MonsterState};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::login_out::creature_wire_id;
use slotmap::Key;
use tfs_rust_common::enums::{CombatType, ConditionType};

/// `GraphicalEffect(GetCreatureObject(), 2)` when a mana shield takes a whole hit (`crmain.c`).
const EFFECT_MANA_SHIELD_HIT: u8 = 2;

/// A damage value (negative) scaled to `percent`, its magnitude rounded up (TFS 8.60
/// `std::ceil(damage * (100 - elementMod) / 100)`). Heals and 0 pass unchanged.
pub(crate) fn scale_element_damage(value: i32, percent: u16) -> i32 {
    if value >= 0 || percent == 100 {
        return value;
    }
    let magnitude = (i64::from(-value) * i64::from(percent) + 99) / 100;
    -(magnitude.min(i64::from(i32::MAX)) as i32)
}

impl GameWorld {
    /// Apply combat damage and fire 772 `DamageStimulus` when a monster loses HP.
    ///
    /// C++ reference: `Game::combatChangeHealth` → `TMonster::DamageStimulus` — `crnonpl.cc:2278`,
    /// `TCreature::Damage` — `crmain.cc:486-760`.
    ///
    /// PC-2a M2/M3/M4: physical immunity, equipment damage reduction, and invisibility removal
    /// are handled here (the shared `Damage` path) before the HP delta is applied.
    /// PC-3 M3′/M5: non-physical immunities (`NoPoison`/`NoBurning`/`NoEnergy`/`NoLifeDrain`) and
    /// mana shield (`SKILL_MANASHIELD`) are handled here as well.
    /// M2 — Returns the real `Damage` scalar (C++ `Damage` return value,
    /// `crmain.cc:536-765`). This is the amount actually dealt to HP (after mana shield
    /// spill, **clamped to remaining hitpoints** — `crmain.cc:690-693`), or to mana (mana
    /// drain / full mana-shield absorb). Callers use this for `ActivateLearning`
    /// (`DamageDone > 0`) and damage text / health bar notify, instead of deriving
    /// `damage_done` from the HP delta (which is 0 when mana absorbs everything).
    /// Returns 0 for immune / invulnerable / poff paths.
    pub fn combat_execute_with_stimulus(
        &mut self,
        attacker: Option<CreatureId>,
        target: CreatureId,
        damage: &CombatDamage,
        params: &CombatParams,
    ) -> i32 {
        // L5 — Attacker block (mark / BlockLogout / RecordAttack) runs at the TOP of C++
        // `Damage` (`crmain.cc:490-530`), before the INVULNERABLE gate (`:534`), the
        // `Damage <= 0` poff (`:573`), the race-immunity gate (`:615`) and the periodic
        // arms (`:582-613`). So arming a DoT on a player, or hitting an immune monster /
        // invulnerable GM, still refreshes the attacker's infight lock, the victim's black
        // `SendMarkCreature`, and `RecordAttack`. Skip pure heals and condition applications.
        // 772 `IsDead` → return 0 (`crmain.cc:488`) before those arms.
        // A script of an earlier step may also have removed the target.
        if self.creatures.get(target).is_none_or(|k| k.base().is_dead) {
            return 0;
        }
        // The callers pass `GetCreature(origin)`: poison, fire or a field whose maker has left
        // the game has no attacker, so it wakes no monster (`DamageStimulus`).
        let attacker = attacker.filter(|&a| self.creatures.contains_key(a));
        // `protectionLevel`, for every hit: no damage, no skull and no logout block. A poison,
        // fire or energy tick puffs (TFS `ConditionDamage::doDamage`).
        if let Some(attacker_id) = attacker
            && crate::protection_level::hit_is_harmful(damage, params)
            && self.protection_level_blocks(attacker_id, target)
        {
            if params.origin == crate::combat::HitOrigin::Condition
                && let Some(pos) = self.creatures.get(target).map(|k| k.position())
            {
                self.broadcast_magic_effect(pos, 3u8); // CONST_ME_POFF
            }
            return 0;
        }
        let healing = damage.primary.1 > 0 || damage.secondary.1 > 0;
        // 7.72 `TCreature::Damage` returns at once for an NPC: no puff and no logout block.
        if !healing
            && self.codec.version() == tfs_rust_common::ProtocolVersion::V772
            && self.creatures.npc(target).is_some()
        {
            return 0;
        }
        if params.apply_condition.is_none() {
            self.note_party_activity(attacker, target, healing);
        }
        if let Some(attacker_id) = attacker
            && !healing
            && params.apply_condition.is_none()
        {
            self.damage_attacker_block(attacker_id, target);
        }

        // NPCs are not attackable by default — TFS `Npc::isAttackable` / `isImmune`
        // (`npc.h:302-310`, `Npc::reset` sets `attackable = false`).
        // `Game::combatChangeHealth` poffs and returns without HP change (`game.cpp:4176-4180`).
        // Covers melee, ranged, spells, AoE, and field DoT that share this path.
        let target_is_npc = self.creatures.npc(target).is_some();
        if target_is_npc {
            let damaging = damage.primary.1 < 0 || damage.secondary.1 < 0;
            if damaging || params.apply_condition.is_some() {
                if let Some(pos) = self.creatures.get(target).map(|k| k.position()) {
                    // C++ `CONST_ME_POFF` / `EFFECT_POFF` (wire byte 3).
                    self.broadcast_magic_effect(pos, 3u8);
                }
                return 0;
            }
        }

        // M1 — INVULNERABLE right check: C++ `Damage` checks `CheckRight(target, INVULNERABLE)`
        // and zeroes incoming damage for GMs with the invulnerability right (`crmain.cc:536-538`).
        // Maps to the TFS `PlayerFlag_CannotBeAttacked` group flag. Player targets only; monsters
        // use race-data immunities (handled below). Skipped for healing/positive deltas and
        // condition applications (C++ checks `Damage > 0` after the invulnerability gate, but the
        // gate itself runs unconditionally — a heal through `Damage(UNDEFINED)` would also be
        // zeroed. In practice `Damage` is only called with negative values for damage, so we gate
        // on `primary.1 < 0 || secondary.1 < 0` to avoid blocking heals/condition applies).
        if (damage.primary.1 < 0 || damage.secondary.1 < 0) && self.player_is_invulnerable(target) {
            if let Some(pos) = self.creatures.get(target).map(|k| k.position()) {
                // C++ `EFFECT_POFF` (wire byte 3) — `crmain.cc:578` (Damage <= 0 path).
                self.broadcast_magic_effect(pos, 3u8);
            }
            return 0;
        }

        // Periodic types handle immunity in their early-return arm (`crmain.cc:582-613`).
        let is_periodic = matches!(
            damage.primary.0,
            CombatType::PoisonPeriodic | CombatType::FirePeriodic | CombatType::EnergyPeriodic
        );
        // `Damage <= 0` plays `EFFECT_POFF` after the attacker mark and before the race
        // immunity check (`crmain.cc:577-579`), e.g. a physical spell the defense ate.
        if !healing
            && params.apply_condition.is_none()
            && damage.primary.0 != CombatType::Healing
            && damage.primary.1 == 0
            && damage.secondary.1 == 0
        {
            if let Some(pos) = self.creatures.get(target).map(|k| k.position()) {
                self.broadcast_magic_effect(pos, 3u8);
            }
            return 0;
        }
        // PvP half — 772 `TCreature::Damage` (`crmain.cc:497–501`): when both attacker and target
        // are players and damage is not periodic DoT, `Damage = (Damage + 1) / 2` before absorb.
        let mut reduced_damage = *damage;
        if let Some(attacker_id) = attacker {
            let both_players = matches!(
                (self.creatures.get(attacker_id), self.creatures.get(target),),
                (Some(CreatureKind::Player(_)), Some(CreatureKind::Player(_)))
            );
            // 8.5: a black skull takes full PvP damage (`Skull System` rev 297293).
            // 7.4: a magic field hurts in full (`fields_hit_players_in_full`).
            if both_players
                && !is_periodic
                && !params.full_player_damage
                && !self.player_has_black_skull(target)
            {
                for v in [
                    &mut reduced_damage.primary.1,
                    &mut reduced_damage.secondary.1,
                ] {
                    if *v < 0 {
                        // Signed form of positive `(d + 1) / 2`.
                        *v = -(((-*v) + 1) / 2);
                    }
                }
            }
        }

        // M2 — Equipment damage reduction: C++ `Damage` iterates equipped `PROTECTION`+`CLOTHES`
        // items and reduces incoming damage by `DAMAGEREDUCTION%` per item (`crmain.cc:540-574`).
        // WearOut decrements `RemainingUses` on each matching hit. Pack surface is
        // `absorb_percent` + item charges (`tvp-772` `Player::blockHit`).
        if reduced_damage.primary.1 < 0 || reduced_damage.secondary.1 < 0 {
            let (p, s) = self.apply_player_protection_absorb(
                target,
                reduced_damage.primary.0,
                reduced_damage.primary.1,
                reduced_damage.secondary.1,
            );
            reduced_damage.primary.1 = p;
            reduced_damage.secondary.1 = s;
            // `Damage <= 0` after the absorb loop plays `EFFECT_POFF` and returns
            // before armor (`crmain.cc:540-579`). Integer division can zero a 1-point hit.
            if reduced_damage.primary.1 >= 0 && reduced_damage.secondary.1 >= 0 {
                if let Some(pos) = self.creatures.get(target).map(|k| k.position()) {
                    self.broadcast_magic_effect(pos, 3u8);
                }
                return 0;
            }
        }

        // 772 `DAMAGE_*_PERIODIC` — after absorb, before mana shield / HP (`crmain.cc:582-613`).
        if is_periodic {
            return self.apply_periodic_damage_arm(
                attacker,
                target,
                &reduced_damage,
                params.full_player_damage,
            );
        }

        // H1 — Armor subtraction (PHYSICAL only): C++ `Damage` subtracts `GetArmorStrength()`
        // after absorb + periodic arms, before mana drain / mana shield / DamageStimulus
        // (`crmain.cc:624-630`). Moved from caller-side (`strike.rs` / `ranged.rs`) into the
        // shared path so physical spells / burst-arrow AoE also get armor. H2: the RNG draw
        // only fires when damage is still negative (i.e. post-absorb damage exists), matching
        // C++ which returns before `GetArmorStrength()` when `Damage <= 0` (`crmain.cc:577`).
        if reduced_damage.primary.0 == CombatType::Physical
            && let Some(armor) = params.armor
            && reduced_damage.primary.1 < 0
        {
            let profile = self.mechanics.profile;
            let armor_roll = crate::combat::math::armor_reduction(
                &profile,
                &self.mechanics.hooks,
                armor,
                &self.parity_rng,
            );
            reduced_damage.primary.1 += armor_roll;
            if reduced_damage.primary.1 >= 0 {
                if let Some(pos) = self.creatures.get(target).map(|k| k.position()) {
                    // C++ `EFFECT_BLOCK_HIT` (wire byte 4) — `crmain.cc:627`.
                    self.broadcast_magic_effect(pos, 4u8);
                }
                return 0;
            }
        }

        // M3 — Typed immunities (`NoHit`, `NoPoison`, `NoBurning`, `NoEnergy`, `NoLifeDrain`)
        // play `EFFECT_BLOCK_HIT` (4) and return 0, after the armor roll: the original binary's
        // `TCreature::Damage` (byte-exact rebuild `crmain.c:733-767`, the parity oracle) draws
        // `GetArmorStrength` before the race checks, so a `NoHit` race still costs one armor
        // draw (`monster_race_ghost` golden). fusion32's `crmain.cc:615-629` swaps the two;
        // follow the oracle. Monster-only; skipped when a condition is being applied.
        //
        // 8.1 (`monster_element_modifiers`): ice / holy / death immunities, and an element
        // the race takes 0% of, block the same way.
        let elements_on = self.mechanics.profile.monster_element_modifiers;
        if params.apply_condition.is_none() && !is_periodic {
            let immune = self.creatures.get(target).is_some_and(|k| match k {
                CreatureKind::Monster(m) => {
                    let combat = damage.primary.0;
                    let typed = match combat {
                        CombatType::Physical => m.immunity_physical,
                        CombatType::Earth => m.immunity_poison,
                        CombatType::Fire => m.immunity_fire,
                        CombatType::Energy => m.immunity_energy,
                        CombatType::LifeDrain => m.immunity_life_drain,
                        CombatType::Ice => elements_on && m.immunity_ice,
                        CombatType::Holy => elements_on && m.immunity_holy,
                        CombatType::Death => elements_on && m.immunity_death,
                        _ => false,
                    };
                    typed || (elements_on && m.elements.percent(combat) == 0)
                }
                CreatureKind::Player(_) | CreatureKind::Npc(_) => false,
            });
            if immune {
                if let Some(pos) = self.creatures.get(target).map(|k| k.position()) {
                    // C++ `EFFECT_BLOCK_HIT` (wire byte 4) — `crmain.cc:620`.
                    self.broadcast_magic_effect(pos, 4u8);
                }
                return 0;
            }
            // 8.1 element modifiers (TFS 8.60 `Monster::blockHit`): after armor and the
            // immunities, each part of the hit is scaled by the percent the race takes
            // of its element, rounded up.
            if elements_on
                && let Some(CreatureKind::Monster(m)) = self.creatures.get(target)
                && !m.elements.is_neutral()
            {
                let elements = m.elements;
                for (combat, value) in [
                    (reduced_damage.primary.0, &mut reduced_damage.primary.1),
                    (reduced_damage.secondary.0, &mut reduced_damage.secondary.1),
                ] {
                    *value = scale_element_damage(*value, elements.percent(combat));
                }
            }
        }

        // `DamageStimulus` and the non-player invisibility clear run before mana
        // drain and mana shield (`crmain.cc:632-641`). Armor and immunity already
        // returned above. The amount is the pre-shield hit, including a full absorb.
        let pre_shield_damage = (-(reduced_damage.primary.1 + reduced_damage.secondary.1)).max(0);
        if pre_shield_damage > 0 {
            if let Some(attacker_id) = attacker {
                self.monster_damage_stimulus(target, attacker_id, pre_shield_damage);
            }
            // `TPlayer::DamageStimulus` blocks logout even when `Attacker` is NULL
            // (`crplayer.cc:382-385`) — field damage under a full mana shield.
            self.player_attack_stimulus(target);
            if !self.creatures.player(target).is_some() {
                self.clear_nonplayer_invisibility(target);
            }
        }

        // 772 `DAMAGE_MANADRAIN` — before mana shield / HP (`crmain.cc:643-659`).
        if reduced_damage.primary.0 == CombatType::ManaDrain
            || params.primary_type == CombatType::ManaDrain
        {
            return self.apply_mana_drain_arm(attacker, target, &reduced_damage);
        }

        // M5 — Mana shield: C++ `Damage` checks `SKILL_MANASHIELD` timer/value and absorbs
        // damage to mana first, only spilling the remainder into HP (`crmain.cc:662-688`).
        // TFS uses `CONDITION_MANASHIELD` (set by the "magic shield" spell / item ability). When
        // the target has the condition, subtract incoming damage from mana; if mana covers it
        // fully, emit the mana-hit effect + "You lose X mana" text and return without touching
        // HP. Otherwise drain mana to 0 and let the remainder flow to HP. Skipped for
        // `UNDEFINED` damage (C++ excludes it) and for healing/positive deltas.
        //
        // M2 — Track the mana absorbed so we can return it as the real `Damage` scalar when
        // HP damage is 0 (full absorb). C++ `return Damage` from the mana-shield arm
        // (`crmain.cc:683`) returns the mana absorbed, which drives `ActivateLearning`.
        let mut mana_absorbed = 0i32;
        if reduced_damage.primary.1 < 0 {
            let absorbed = self.apply_mana_shield(attacker, target, -reduced_damage.primary.1);
            if absorbed > 0 {
                mana_absorbed = absorbed;
                reduced_damage.primary.1 += absorbed;
                // Clamp secondary as well? C++ only shields the primary `Damage` scalar, so we
                // leave `secondary` untouched (it is 0 for wand/distance strikes and most spells).
            }
        }

        // `onHealthChange` decides on what is left for the hit points, then `onPrepareDeath`
        // may refuse the hit that would kill.
        let mut attacker = attacker;
        let mut healed_by_script = None;
        if params.apply_condition.is_none() && params.dispel.is_none() {
            let before = reduced_damage;
            if let Some(changed) =
                self.script_health_change(attacker, target, &before, params.origin)
            {
                reduced_damage = changed;
                if !self.creature_lives(target) {
                    return mana_absorbed;
                }
                attacker = attacker.filter(|&a| self.creatures.contains_key(a));
                if !healing && reduced_damage.primary.1 + reduced_damage.secondary.1 > 0 {
                    healed_by_script = self.combat_notify_snapshot(target);
                }
            }
            let lethal = -reduced_damage
                .primary
                .1
                .saturating_add(reduced_damage.secondary.1);
            if !self.script_allows_death(target, attacker, lethal) {
                return mana_absorbed;
            }
            attacker = attacker.filter(|&a| self.creatures.contains_key(a));
        }

        let stimulus_damage = (-(reduced_damage.primary.1 + reduced_damage.secondary.1)).max(0);
        // 772 `if (Damage > HitPoints) Damage = HitPoints` — `crmain.cc:690-693`.
        // Stimulus already ran on the pre-shield amount. Hit effects use this
        // post-shield remainder so a full mana absorb does not draw blood.
        let hp_now = self
            .creatures
            .get(target)
            .map_or(0, |k| k.base().health.max(0));
        let hp_damage = stimulus_damage.min(hp_now);
        let applied = {
            // 772 `Responsible`: the attacker, or its master when it has one. A master that
            // no longer exists leaves `Responsible = NULL` (original binary
            // `TCreature::Damage`; fusion32 falls back to the attacker).
            let responsible = attacker.and_then(|aid| {
                match self.creatures.get(aid).and_then(|k| k.base().master) {
                    Some(master) => self.creatures.contains_key(master).then_some(master),
                    None => Some(aid),
                }
            });
            let credit = attacker.map(|_| crate::combat::CombatListCredit {
                round_nr: self.clock.round_nr,
                responsible,
            });
            crate::combat::execute_with_credit(
                &mut self.creatures,
                attacker,
                target,
                &reduced_damage,
                params,
                credit,
            )
        };
        if let Some(snapshot) = healed_by_script {
            self.notify_creature_healed(target, snapshot);
        }
        if applied {
            // C++ `magic.cc:1512` `CREATURE_SPEED_CHANGED` — announce when a speed-altering
            // condition (haste/paralyze) is applied via spell cast.
            if let Some(ref cond) = params.apply_condition
                && matches!(cond.ctype, ConditionType::Haste | ConditionType::Paralyze)
            {
                self.announce_creature_speed(target);
            }
            let hp_after = self.creatures.get(target).map_or(0, |k| k.base().health);

            // 7.72 `TCreature::Damage` sends, in order: player data and health bar
            // (`TSkillHitpoints::Set`), hit effect, damage text and pool, the victim's
            // loss message and player data, then after any death the health bar again
            // (`crmain.cc:690-876`). The hit effect and text use the clamped `Damage`;
            // the full-blood pool of a kill is added by the death path.
            if hp_damage > 0 {
                self.damage_announce_hitpoints(target);
                self.damage_hit_visuals(target, &reduced_damage, hp_damage);
                let color = self.damage_text_color_for(target, reduced_damage.primary.0);
                self.damage_victim_message(attacker, target, hp_damage, color);
            }
            if hp_after <= 0 && self.creatures.contains_key(target) {
                if hp_damage > 0 {
                    self.mark_dead_from_damage(target);
                } else {
                    self.mark_dead(target);
                }
            }
            if hp_damage > 0 {
                self.announce_creature_health(target);
            }
        }
        // M2 — Return the real `Damage` scalar (C++ `return Damage`, `crmain.cc:875`).
        // When HP damage was dealt, return `hp_damage` (post-mana-shield, clamped to remaining
        // hitpoints). When mana shield fully absorbed, return `mana_absorbed` so callers fire
        // `ActivateLearning` and show the mana-hit text.
        if applied { hp_damage } else { mana_absorbed }
    }

    /// 772 `DAMAGE_*_PERIODIC` arms — `crmain.cc:582-613`.
    ///
    /// Arms the matching DoT timer (no HP change), stores `*DamageOrigin`, and runs
    /// `DamageStimulus`. Poison is strength-gated (`Damage > TimerValue()`); fire/energy
    /// re-arm unconditionally. Cycle for fire/energy derives from damage (`/10`, `/20`);
    /// Count/MaxCount come from [`MechanicsProfile`] condition ticks.
    fn apply_periodic_damage_arm(
        &mut self,
        attacker: Option<CreatureId>,
        target: CreatureId,
        damage: &CombatDamage,
        full_player_damage: bool,
    ) -> i32 {
        let strength = (-damage.primary.1).max(0);
        if strength <= 0 {
            if let Some(pos) = self.creatures.get(target).map(|k| k.position()) {
                self.broadcast_magic_effect(pos, 3u8);
            }
            return 0;
        }

        let combat = damage.primary.0;
        let immune = self.creatures.get(target).is_some_and(|k| match k {
            CreatureKind::Monster(m) => match combat {
                CombatType::PoisonPeriodic => m.immunity_poison,
                CombatType::FirePeriodic => m.immunity_fire,
                CombatType::EnergyPeriodic => m.immunity_energy,
                _ => false,
            },
            CreatureKind::Npc(_) => true,
            CreatureKind::Player(_) => false,
        });
        if immune {
            return 0;
        }

        let (ctype, cond, set_origin) = match combat {
            CombatType::PoisonPeriodic => {
                let current = self
                    .creatures
                    .get(target)
                    .and_then(|k| {
                        k.base().active_conditions.iter().find_map(|c| {
                            if c.ctype == ConditionType::Poison {
                                match c.data {
                                    ConditionData::Damage { total_rank, .. } => Some(total_rank),
                                    _ => Some(0),
                                }
                            } else {
                                None
                            }
                        })
                    })
                    .unwrap_or(0);
                let rearm = strength > current;
                let cond = if rearm {
                    Some(
                        ActiveCondition::new(
                            0,
                            0,
                            ConditionType::Poison,
                            ConditionData::Damage {
                                total_rank: strength,
                                factor_percent: 50,
                            },
                            None,
                        )
                        .with_skill_timer(3, 3),
                    )
                } else {
                    None
                };
                (ConditionType::Poison, cond, rearm)
            }
            CombatType::FirePeriodic => {
                let interval = self.mechanics.profile.conditions.fire.ticks.max(1);
                let cycle = strength / 10;
                (
                    ConditionType::Fire,
                    Some(
                        ActiveCondition::new(
                            0,
                            0,
                            ConditionType::Fire,
                            ConditionData::Generic { ticks: 0 },
                            Some(cycle),
                        )
                        .with_skill_timer(interval, interval),
                    ),
                    true,
                )
            }
            CombatType::EnergyPeriodic => {
                let interval = self.mechanics.profile.conditions.energy.ticks.max(1);
                let cycle = strength / 20;
                (
                    ConditionType::Energy,
                    Some(
                        ActiveCondition::new(
                            0,
                            0,
                            ConditionType::Energy,
                            ConditionData::Generic { ticks: 0 },
                            Some(cycle),
                        )
                        .with_skill_timer(interval, interval),
                    ),
                    true,
                )
            }
            _ => return 0,
        };

        if set_origin && let Some(kind) = self.creatures.get_mut(target) {
            let base = kind.base_mut();
            match combat {
                CombatType::PoisonPeriodic => base.poison_damage_origin = attacker,
                CombatType::FirePeriodic => base.fire_damage_origin = attacker,
                CombatType::EnergyPeriodic => base.energy_damage_origin = attacker,
                _ => {}
            }
        }

        if let Some(mut cond) = cond {
            cond.full_player_damage = full_player_damage;
            if self.creatures.player(target).is_some() {
                self.send_player_icons_timer_cleared(target, ctype);
            }
            crate::combat::apply_condition(&mut self.creatures, target, cond);
            self.on_condition_started(target, ctype);
        }

        // 772 `TPlayer::DamageStimulus` (`crplayer.cc:382-385`, `crmain.cc:592/601/611`):
        // `BlockLogout(60, false)` even when `Attacker` is NULL. Field collision is
        // `Damage(field, creature, PERIODIC, …)` with a non-creature Obj1 (`moveuse.dat`).
        self.player_attack_stimulus(target);
        if let Some(attacker_id) = attacker {
            self.monster_damage_stimulus(target, attacker_id, strength);
            let target_is_player = self.creatures.player(target).is_some();
            let block_pz = self.attack_blocks_pz(attacker_id, target);
            self.player_block_logout_infight(attacker_id, block_pz);
            if target_is_player && let Some(resp) = self.player_responsible_for_attack(attacker_id)
            {
                self.player_record_attack(resp, target);
            }
        }
        // Periodic arms deal no HP damage — C++ returns 0 (no HP delta, just arms the timer).
        0
    }

    /// 772 `SendMarkCreature` — black square on the attacker (`crmain.cc:494`, `sending.cc:962`).
    fn send_mark_creature_on_attacker(&mut self, victim: CreatureId, attacker: CreatureId) {
        let Some(conn_id) = self.conn_for_creature(victim) else {
            return;
        };
        let Some(attacker_kind) = self.creatures.get(attacker) else {
            return;
        };
        let wire_id = creature_wire_id(attacker, attacker_kind);
        use tfs_rust_net::codec::wire::CreatureSquareWire;
        let msg = self.codec.encode_creature_square(&CreatureSquareWire {
            creature_id: wire_id,
            color: 0, // COLOR_BLACK / SQ_COLOR_BLACK
        });
        self.enqueue_encoded(conn_id, msg);
    }

    /// The attacker block at the top of 7.72 `TCreature::Damage` (`crmain.cc:491-532`):
    /// a player victim marks the attacker black, then the attacker and its master (the
    /// responsible creature) block logout, then a player responsible records the attack.
    /// The victim's own logout block comes later, from `DamageStimulus` (`crmain.cc:632`).
    pub(crate) fn damage_attacker_block(&mut self, attacker_id: CreatureId, target: CreatureId) {
        let target_is_player = self.creatures.player(target).is_some();
        if target_is_player {
            self.send_mark_creature_on_attacker(target, attacker_id);
        }
        // 8.5: no protection-zone block for self-defence or a party member (`pvp_rules.rs`).
        let block_pz = self.attack_blocks_pz(attacker_id, target);
        self.player_block_logout_infight(attacker_id, block_pz);
        let master = self
            .creatures
            .get(attacker_id)
            .and_then(|k| k.base().master)
            .filter(|m| self.creatures.contains_key(*m));
        if let Some(master) = master {
            self.player_block_logout_infight(master, block_pz);
        }
        if target_is_player && let Some(resp) = self.player_responsible_for_attack(attacker_id) {
            self.player_record_attack(resp, target);
        }
    }

    /// 772 `DAMAGE_MANADRAIN` — `crmain.cc:649-657`.
    fn apply_mana_drain_arm(
        &mut self,
        _attacker: Option<CreatureId>,
        target: CreatureId,
        damage: &CombatDamage,
    ) -> i32 {
        let mut drain = (-(damage.primary.1 + damage.secondary.1)).max(0);
        if drain <= 0 {
            return 0;
        }
        // The attacker block already ran at the top of `Damage` (`crmain.cc:491-532`).

        let Some(p) = self.creatures.player_mut(target) else {
            return 0;
        };
        let mana_points = p.mana.max(0);
        if drain > mana_points {
            drain = mana_points;
        }
        if drain <= 0 {
            return 0;
        }
        p.mana -= drain;
        let pos = p.base.position;
        // `SKILL_MANA->Change` sends player data at once (`TSkillMana::Set`, `crskill.cc:705`).
        self.send_player_stats(target);

        self.send_player_status_message(target, &format!("You lose {drain} mana."));
        self.broadcast_magic_effect(pos, 14u8); // EFFECT_MAGIC_RED
        use tfs_rust_net::codec::wire::AnimatedTextWire;
        let animated = self.codec.encode_animated_text(&AnimatedTextWire {
            pos,
            color: 5, // COLOR_BLUE
            text: drain.to_string(),
        });
        if !animated.as_bytes().is_empty() {
            self.broadcast_to_spectators(pos, animated.into_bytes());
        }
        // M2 — Return the real mana drained (C++ `return Damage`, `crmain.cc:659`).
        drain
    }

    /// M5 — Mana shield absorb. C++ `Damage` checks `SKILL_MANASHIELD` timer/value
    /// (`crmain.cc:662-688`); TFS uses `CONDITION_MANASHIELD`. Returns the amount of `incoming`
    /// damage absorbed from mana (caller adds it back to the HP delta so the remainder flows to
    /// HP). Emits the mana-hit graphical effect + status message when any damage is absorbed.
    /// Full absorb with an attacker uses the blocking-by-name string (`crmain.cc:672-680`).
    pub(crate) fn apply_mana_shield(
        &mut self,
        attacker: Option<CreatureId>,
        target: CreatureId,
        incoming: i32,
    ) -> i32 {
        if incoming <= 0 {
            return 0;
        }
        let has_shield = self.creatures.get(target).is_some_and(|k| match k {
            CreatureKind::Player(p) => p
                .base
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::ManaShield && c.skill_effect_active()),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => false,
        });
        if !has_shield {
            return 0;
        }
        // Borrow the player mutably to drain mana.
        let Some(p) = self.creatures.player_mut(target) else {
            return 0;
        };
        let mana_points = p.mana.max(0);
        let absorbed = incoming.min(mana_points);
        p.mana -= absorbed;
        let pos = p.base.position;

        // `crmain.c` `Damage`: a full absorb is `Mana->Change(-Damage)` (player data),
        // `GraphicalEffect(2)`, the blue number, "You lose N mana blocking an attack by
        // <Name>." (`Name` carries a monster's article) and `SendPlayerData`. A partial
        // absorb is `Mana->Set(0)` (player data) and the rest goes to hit points; the
        // `Set(0)` sends player data even when the mana was already 0.
        self.send_player_stats(target);
        if absorbed > 0 {
            let fully_absorbed = absorbed == incoming;
            if fully_absorbed {
                self.broadcast_magic_effect(pos, EFFECT_MANA_SHIELD_HIT);
                use tfs_rust_net::codec::wire::AnimatedTextWire;
                let animated = self.codec.encode_animated_text(&AnimatedTextWire {
                    pos,
                    color: 5, // COLOR_BLUE — `crmain.cc:671`.
                    text: absorbed.to_string(),
                });
                if !animated.as_bytes().is_empty() {
                    self.broadcast_to_spectators(pos, animated.into_bytes());
                }
                let msg = match attacker.and_then(|aid| self.creature_talk_name(aid)) {
                    Some(name) => {
                        format!("You lose {absorbed} mana blocking an attack by {name}.")
                    }
                    None => format!("You lose {absorbed} mana."),
                };
                self.send_player_status_message(target, &msg);
                self.send_player_stats(target);
            }
        }
        absorbed
    }

    /// Clear `ConditionType::Invisible` on a non-player and tell clients.
    ///
    /// 772 ends the timer, which announces the still empty outfit (`crskill.cc`
    /// `TSkillIllusion::SetTimer`), then restores `OrgOutfit` and sends that
    /// (`crmain.cc:636-641`).
    /// 8.0 / 10.98 add the creature back onto the tile (`800src/player.h`
    /// `sendCreatureChangeVisible`). Player targets are excluded by the caller.
    fn clear_nonplayer_invisibility(&mut self, cid: CreatureId) {
        let had_invisible = self.creatures.get(cid).is_some_and(|k| {
            k.base()
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::Invisible && c.skill_effect_active())
        });
        if !had_invisible {
            return;
        }
        if self.monster_invisibility_hides_from_tile(cid) {
            if let Some(kind) = self.creatures.get_mut(cid) {
                kind.base_mut()
                    .active_conditions
                    .retain(|c| c.ctype != ConditionType::Invisible);
            }
            self.announce_player_change_visible(cid, true);
            return;
        }
        // Snapshot the outfit + position + wire id before mutation (avoid holding borrows).
        let (pos, wire_id, outfit_wire) = match self.creatures.get(cid) {
            Some(kind) => {
                let pos = kind.position();
                let wire_id = crate::login_out::creature_wire_id(cid, kind);
                let outfit = kind.base().outfit.clone();
                let wire = tfs_rust_net::creature_encode::OutfitWire {
                    look_type: outfit.look_type.max(0) as u16,
                    look_head: outfit.look_head.clamp(0, 255) as u8,
                    look_body: outfit.look_body.clamp(0, 255) as u8,
                    look_legs: outfit.look_legs.clamp(0, 255) as u8,
                    look_feet: outfit.look_feet.clamp(0, 255) as u8,
                    look_addons: outfit.look_addons.clamp(0, 255) as u8,
                    look_mount: 0,
                    look_type_ex: 0,
                };
                (pos, wire_id, wire)
            }
            None => return,
        };
        if let Some(kind) = self.creatures.get_mut(cid) {
            kind.base_mut()
                .active_conditions
                .retain(|c| c.ctype != ConditionType::Invisible);
        }
        // `AnnounceChangedCreature(CREATURE_OUTFIT_CHANGED)`, for the empty and the real outfit.
        for outfit in [
            tfs_rust_net::creature_encode::OutfitWire::default(),
            outfit_wire,
        ] {
            let msg = self
                .codec
                .encode_creature_outfit(wire_id, &self.codec.known_look(outfit));
            self.broadcast_to_knowers(cid, pos, wire_id, msg.into_bytes());
        }
        // `NotifyAllCreatures(OBJECT_CHANGED)`: a sleeper wakes when it is seen again.
        self.notify_all_creatures_of_look(cid, pos);
    }

    /// C++ `TMonster::DamageStimulus` — `crnonpl.cc:2278`.
    pub(crate) fn monster_damage_stimulus(
        &mut self,
        victim_id: CreatureId,
        attacker_id: CreatureId,
        damage: i32,
    ) {
        if damage <= 0 || attacker_id == victim_id {
            return;
        }
        self.clear_sleep_until_damage(victim_id);
        let snapshot = {
            let Some(m) = self.creatures.monster(victim_id) else {
                return;
            };
            // `Target`, not `Combat.AttackDest`: a stale attack does not count (`crnonpl.c`).
            let has_target = m.base.follow_target.is_some();
            let old_state = m.state;
            let was_sleeping = old_state == MonsterState::Sleeping;
            let new_state = if was_sleeping {
                if has_target {
                    MonsterState::UnderAttack
                } else {
                    MonsterState::Panic
                }
            } else if !has_target {
                MonsterState::Panic
            } else if old_state == MonsterState::Idle {
                MonsterState::UnderAttack
            } else {
                old_state
            };
            (
                old_state,
                new_state,
                has_target,
                was_sleeping,
                m.base.name.clone(),
            )
        };
        let (old_state, new_state, has_target, was_sleeping, name) = snapshot;

        if let Some(m) = self.creatures.monster_mut(victim_id) {
            m.state = new_state;
            if new_state == MonsterState::Panic || new_state == MonsterState::UnderAttack {
                m.is_idle = false;
            }
            if !has_target {
                m.opponent_ids.retain(|&id| id != attacker_id);
                if !m.opponent_ids.contains(&attacker_id) {
                    m.opponent_ids.push(attacker_id);
                }
            }
        }

        tracing::trace!(
            target: "chase",
            event = "damage_stimulus",
            tick = self.chase_trace_tick(),
            id = victim_id.data().as_ffi(),
            name = name.as_str(),
            old_state = Self::monster_state_trace_str(old_state),
            new_state = Self::monster_state_trace_str(new_state),
            attacker_id = attacker_id.data().as_ffi(),
            damage,
            had_target = has_target,
        );

        // `ToDoYield` only when leaving SLEEPING (`crnonpl.cc:2308-2314`). An already-awake
        // hit changes STATE and does not delay the next melee.
        if was_sleeping {
            self.creature_todo_yield(victim_id);
        }
        // C++ `TMonster::DamageStimulus` — state + `ToDoYield` only (`crnonpl.cc:2304`);
        // target pick is idle `Strategy[]`, not synchronous `searchTarget`.
        // Phase 3: 1098 synchronous `searchTarget` deleted — both eras use idle `Strategy[]`.
    }
}

#[cfg(test)]
#[path = "damage_element_tests.rs"]
mod element_tests;
