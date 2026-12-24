//! PC-2 — `CloseAttack` melee strike body (extracted from `player/combat/mod.rs`).
//!
//! C++ reference (mechanics, `tibia-game-master/src/`):
//! - `TCombat::CloseAttack` — `crcombat.cc:647-664`.
//! - `TCombat::GetAttackDamage` — `crcombat.cc:220-235` (fight-mode + `ProbeValue`).
//! - `TCombat::GetDefendDamage` — `crcombat.cc:236-274` (gate + `ProbeValue`).
//! - `TCombat::GetArmorStrength` — `crcombat.cc:286-307` (applied inside `Damage(PHYSICAL)`).
//! - `TCombat::ActivateLearning` — `crcombat.cc:526` (`LearningPoints = 30` on `DamageDone > 0`).
//! - `TCombat::DelayAttack` — `crcombat.cc:523` (`200` before, `attackspeed` after).
//! - `TSkillProbe::ProbeValue` — `crskill.cc:535` (`Increase(1)` + `LearningPoints--` while > 0).
//!
//! Reuses `combat::math::weapon_damage`, `roll_target_defense`, and
//! `combat_execute_with_stimulus` — no parallel player combat math module
//! (`tfs-code-hygiene.md`). Era knobs flow through `MechanicsProfile`/`FormulaHooks`;
//! per-vocation `formula.melee_damage` from the cached `VocationProfile` snapshot.

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::enums::CombatType;

use crate::combat::math::player_weapon_damage;
use crate::combat::{CombatDamage, CombatParams};
use crate::creature::{CreatureKind, roll_target_defense};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::refused::LogRefused;

impl GameWorld {
    /// 772 `TCombat::CloseAttack` — `crcombat.cc:647-664`. Melee strike at `GetDistance()==1`.
    ///
    /// Flow: `DelayAttack(200)` → `GetAttackDamage` (fight-mode-scaled probe × vocation
    /// `formula.melee_damage`) → `target.GetDefendDamage` (gate + probe) → `Damage(PHYSICAL)`
    /// (armor inside the shared path) → `if DamageDone>0: ActivateLearning()` → weapon wearout
    /// → `DelayAttack(attackspeed)` → re-arm `TDAttack` → `if target dead: StopAttack`.
    ///
    /// `ProbeValue` side-effects: the attacker's `LearningPoints` decrements after the attack
    /// probe while > 0 (`crskill.cc:549`). The `Increase(1)` skill-exp accumulation (per-skill
    /// tries counters + `req_skill_tries` leveling) is PC-5 scope (§0.5 — `PlayerSkills` has no
    /// `_tries` fields yet); PC-2 wires the `LearningPoints` window + `ActivateLearning` that
    /// gates it. The target-side defense probe `LearningPoints`/shield-skill `Increase` is
    /// likewise PC-5 (no tries counters + `roll_target_defense` has no `learning` flag yet).
    pub(crate) fn player_close_attack_strike(&mut self, cid: CreatureId, target_id: CreatureId) {
        let server_ms = self.clock.server_ms;
        let profile = self.mechanics.profile;

        // `GetAttackValue` (PC-1) + attacker mode/level — skill read **after** ProbeValue Increase.
        let (atk_value, atk_skill_nr) = self.player_get_attack_value(cid);
        let (level, mode, melee_mult, attack_speed_ms, learning_active) =
            match self.creatures.get(cid) {
                Some(CreatureKind::Player(p)) => (
                    p.level,
                    p.attack_mode,
                    // N1 — vocation `formula.melee_damage` applies only when the profile turns it on.
                    if self.mechanics.profile.vocation_damage_multipliers {
                        f64::from(p.vocation_profile.formula.melee_damage)
                    } else {
                        1.0
                    },
                    // M3 — Use `combat::math::attack_speed_ms` so `MechanicsProfile` /
                    // Tier-2 `getAttackSpeed` hook is respected (`crcombat.cc:641`).
                    crate::combat::math::attack_speed_ms(
                        &profile,
                        &self.mechanics.hooks,
                        p.vocation_profile.attack_speed_ms as i32,
                    ) as u64,
                    p.base.learning_points > 0,
                ),
                _ => return,
            };

        // Target defense/armor snapshot — world-aware so a player target contributes
        // shield/weapon defend + shielding skill + armor (`melee_defense_snapshot_for`).
        let mut defense_snap = self.melee_defense_snapshot_for(target_id);

        // `DelayAttack(200)` before the strike (`crcombat.cc:608`).
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().delay_attack_ms(server_ms, 200);
        }

        // `ProbeValue(..., Increase)` — Increase(1) **before** Get() (`crskill.cc:535-544`).
        let skill_tries = if learning_active {
            self.natural_skill_tries(cid, atk_skill_nr)
        } else {
            0
        };
        if !self.fight_goes_on(cid, target_id) {
            return;
        }
        let mut skill_trained = false;
        let mut levels_gained = 0u32;
        let attack_roll = {
            let hooks = &self.mechanics.hooks;
            if learning_active
                && let Some(p) = self.creatures.player_mut(cid)
                && p.base.learning_points > 0
            {
                levels_gained = p.skill_increase(atk_skill_nr, skill_tries, &profile, hooks);
                p.base.learning_points -= 1;
                skill_trained = skill_tries > 0;
            }
            let skill = match self.creatures.get(cid) {
                Some(CreatureKind::Player(p)) => p.skill_level_profile(atk_skill_nr, &profile),
                _ => return,
            };
            // `GetAttackDamage` — fight-mode-scaled probe roll (`crcombat.cc:220`).
            let attack_roll = player_weapon_damage(
                &profile,
                hooks,
                skill,
                atk_value,
                mode,
                level,
                false,
                &self.parity_rng,
            );
            (f64::from(attack_roll) * melee_mult).floor() as i32
        };

        // Defender shield ProbeValue Increase before defense Get() (`crcombat.cc:259-263`).
        let defense_gate_passed = self
            .creatures
            .get(target_id)
            .is_some_and(|k| server_ms >= k.base().earliest_defend_ms);
        if defense_gate_passed && defense_snap.has_shield {
            self.player_shield_skill_learning(target_id, true);
            defense_snap = self.melee_defense_snapshot_for(target_id);
        }

        // `target.GetDefendDamage` — gate + probe (`crcombat.cc:236`).
        let hooks = &self.mechanics.hooks;
        let defense_roll = match self.creatures.get_mut(target_id) {
            Some(kind) => roll_target_defense(
                kind.base_mut(),
                server_ms,
                &profile,
                hooks,
                defense_snap,
                &self.parity_rng,
            ),
            None => return,
        };

        // H1 — Armor is now applied in the shared path (`combat_execute_with_stimulus`) after
        // PvP-half/absorb, matching C++ `crmain.cc:624-630`. Pass the raw armor value via
        // `CombatParams`; the caller no longer pre-rolls.
        // TFS `addSkillAdvance` → `sendSkills()` + advance text — after `hooks` is last used.
        if skill_trained {
            self.notify_skill_tries_gained(cid, atk_skill_nr, levels_gained);
        }
        // M11 — Shield wearout: decrement the defender's shield `REMAININGUSES` when the defense
        // gate passed and the defender has a chargeable shield equipped (`crcombat.cc:265-281`).
        // Player-only (monsters don't have shields). Called after `hooks` is last used to avoid
        // borrow conflict with `&mut self`.
        if defense_gate_passed {
            self.player_shield_wearout(target_id);
        }
        let dmg = (attack_roll - defense_roll).max(0);

        let hp_before = self.creatures.get(target_id).map_or(0, |k| k.base().health);
        let damage_scalar = self.combat_execute_with_stimulus(
            Some(cid),
            target_id,
            &CombatDamage {
                primary: (CombatType::Physical, -dmg),
                secondary: (CombatType::Physical, 0),
            },
            &CombatParams {
                origin: crate::combat::HitOrigin::Melee,
                armor: Some(defense_snap.armor),
                ..CombatParams::default()
            },
        );
        // M2 — `combat_execute_with_stimulus` returns the real `Damage` scalar (C++ `return
        // Damage`), including mana-shield absorb and the remaining-HP clamp (`crmain.cc:690-693`).
        // Use it for `ActivateLearning` and damage text instead of the HP delta (which is 0 when
        // mana absorbs everything).
        let mut damage_done = damage_scalar;
        // 8.1 elemental weapon (TFS 8.60 `WeaponMelee`): a second hit of the weapon's element,
        // rolled with the same melee formula on the element attack value. Shield and armor do
        // not block it; absorbs and immunities do. It lands even when the physical part was
        // blocked.
        if let Some((element, element_attack)) = self.player_weapon_element(cid)
            && !self.creature_is_dead(target_id)
            && let Some(CreatureKind::Player(p)) = self.creatures.get(cid)
        {
            let skill = p.skill_level_profile(atk_skill_nr, &profile);
            let roll = player_weapon_damage(
                &profile,
                &self.mechanics.hooks,
                skill,
                element_attack,
                mode,
                level,
                false,
                &self.parity_rng,
            );
            let element_damage = (f64::from(roll) * melee_mult).floor() as i32;
            if element_damage > 0 {
                damage_done += self.combat_execute_with_stimulus(
                    Some(cid),
                    target_id,
                    &CombatDamage {
                        primary: (element, -element_damage),
                        secondary: (element, 0),
                    },
                    &CombatParams::default(),
                );
            }
        }
        // `combat_execute_with_stimulus` calls `mark_dead` when HP ≤ 0; the body stays
        // until ProcessCreatures. `IsDead` still fires `StopAttack` (`crcombat.cc:656`).
        let target_alive = !self.creature_is_dead(target_id);
        let _hp_after = if target_alive {
            self.creatures
                .get(target_id)
                .map_or(hp_before, |k| k.base().health)
        } else {
            0
        };
        // A blocked hit gets its poff inside `combat_execute_with_stimulus`, after the
        // attacker mark (`crmain.cc:494`, `577-579`).

        // `if (DamageDone > 0) ActivateLearning()` (`crcombat.cc:655`).
        if damage_done > 0
            && let Some(k) = self.creatures.get_mut(cid)
        {
            k.base_mut().activate_learning();
        }

        // Weapon wearout (`REMAININGUSES`) — `crcombat.cc:662`. Decrement the equipped weapon's
        // remaining uses when `ItemType.charges > 0`. Full wearout (init `count = charges` at
        // equip + remove-on-zero) is a follow-up; the decrement hook is wired here.
        self.player_strike_weapon_wearout(cid);

        // `DelayAttack(attackspeed)` after the strike (`crcombat.cc:640`, vocation `attackspeed`).
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().delay_attack_ms(server_ms, attack_speed_ms);
        }

        // `if target dead: StopAttack` (`crcombat.cc:656` + `:513-522`).
        if !target_alive {
            if let Some(conn) = self.conn_for_creature(cid) {
                self.player_stop_attack(conn, cid);
            } else if let Some(k) = self.creatures.get_mut(cid) {
                let base = k.base_mut();
                base.attack_target = None;
                base.follow_target = None;
            }
        }
    }

    /// Weapon wearout for the player strike — `crcombat.cc:662` `RemainingUses--`.
    ///
    /// Decrements the equipped weapon's `count` when `ItemType.charges > 0` (chargeable
    /// weapons model remaining uses via `count`). No-op for standard weapons (`charges == 0`).
    /// When `count` would reach 0, remove and destroy the item (772 `WearOutTarget` transform
    /// is unavailable in the TFS data pack — Delete is the domain-shaped outcome).
    pub(crate) fn player_strike_weapon_wearout(&mut self, cid: CreatureId) {
        let Some(weapon_iid) = self.player_get_weapon(cid, true) else {
            return;
        };
        self.player_chargeable_item_wearout(cid, weapon_iid);
    }

    /// M11 — Shield wearout for the defender — `crcombat.cc:265-281` `RemainingUses--`.
    ///
    /// Decrements the defender's shield `count` when `ItemType.charges > 0`. When `count`
    /// would reach 0, remove and destroy (no WearOutTarget in TFS content). Player-only.
    pub(crate) fn player_shield_wearout(&mut self, cid: CreatureId) {
        let Some(shield_iid) = self.player_get_shield(cid) else {
            return;
        };
        self.player_chargeable_item_wearout(cid, shield_iid);
    }

    /// Shared chargeable wearout — decrement `count`, or destroy when the last charge is spent.
    /// A charged type with a `decay_to` (only the 8.60 enchanted weapons) turns back into
    /// that type instead: the spent gem is gone, the weapon stays (TibiaWiki "Holy Shrines"
    /// rev 264379).
    fn player_chargeable_item_wearout(&mut self, cid: CreatureId, iid: ItemId) {
        let (has_charges, worn_to) = {
            let Some(item) = self.items.get(iid) else {
                return;
            };
            let Some(it) = self.items_db.items.get(&item.item_type) else {
                return;
            };
            (
                it.charges > 0,
                u16::try_from(it.decay_to)
                    .ok()
                    .filter(|&t| t != 0)
                    .map(ItemTypeId),
            )
        };
        if !has_charges {
            return;
        }
        let slot = self.equipment_slot_for_item(cid, iid);
        let destroy = if let Some(item) = self.items.get_mut(iid) {
            if item.count > 1 {
                item.count -= 1;
                false
            } else {
                true
            }
        } else {
            return;
        };
        let Some(slot) = slot else {
            return;
        };
        if destroy && let Some(to) = worn_to {
            self.transform_item(iid, to, -1).log_refused();
            self.player_check_combat_values(cid);
        } else if destroy {
            self.internal_remove_item_from_inventory_slot(cid, slot, iid)
                .log_refused();
            self.items.remove(iid);
            self.broadcast_player_inventory_slot(cid, slot, None);
            // M1 — 772 `CheckCombatValues()` on wearout-destroy → `DelayAttack(2000)`
            // (`crcombat.cc:276-278` shield, `:689-691` weapon). Refreshes `last_combat_weapons`
            // so a later swap is detected, and applies the 2s post-break attack delay.
            self.player_check_combat_values(cid);
        } else {
            self.broadcast_player_inventory_slot(cid, slot, Some(iid));
        }
    }

    /// M12 — Shielding skill `Increase(1)` when defending with a shield and learning is active.
    ///
    /// C++ `GetDefendDamage` (`crcombat.cc:259-263`): `Increase = (Shield != NONE &&
    /// LearningPoints > 0)` → `ProbeValue(..., Increase)` → `LearningPoints--`.
    /// Call **before** reading defend skill for the probe so Increase precedes Get (audit B5).
    pub(crate) fn player_shield_skill_learning(&mut self, cid: CreatureId, has_shield: bool) {
        if !has_shield {
            return;
        }
        let learning = self
            .creatures
            .player(cid)
            .is_some_and(|p| p.base.learning_points > 0);
        if !learning {
            return;
        }
        let profile = self.mechanics.profile;
        let skill_tries = self.natural_skill_tries(cid, crate::player::combat::SkillNr::Shielding);
        let hooks = &self.mechanics.hooks;
        let mut skill_trained = false;
        let mut levels_gained = 0u32;
        if let Some(p) = self.creatures.player_mut(cid)
            && p.base.learning_points > 0
        {
            levels_gained = p.skill_increase(
                crate::player::combat::SkillNr::Shielding,
                skill_tries,
                &profile,
                hooks,
            );
            p.base.learning_points -= 1;
            skill_trained = skill_tries > 0;
        }
        if skill_trained {
            self.notify_skill_tries_gained(
                cid,
                crate::player::combat::SkillNr::Shielding,
                levels_gained,
            );
        }
    }
}

#[cfg(test)]
#[path = "strike_tests.rs"]
mod tests;
