//! PC-3 — `DistanceAttack` and `WandAttack` ranged strike bodies.
//!
//! C++ reference (mechanics, `tibia-game-master/src/`):
//! - `TCombat::Attack` range dispatch — `crcombat.cc:608-639` (`Range >= 2 && Range <= 3`).
//! - `TCombat::DistanceAttack` — `crcombat.cc:739-860` (ammo/throw, hit probe, special effects).
//! - `TCombat::WandAttack` — `crcombat.cc:697-737` (mana check, damage roll, missile).
//! - `TSkillProbe::Probe` — `crskill.cc:549` (distance hit probe; Rust `combat::math::probe_hit`).
//! - `TCreature::Damage` — `crmain.cc:486-760` (typed immunities, mana shield, armor — shared
//!   path via `combat_execute_with_stimulus`).
//!
//! Reuses `combat::math::{probe_hit, weapon_damage, armor_reduction}`, `roll_target_defense`,
//! and `combat_execute_with_stimulus` — no parallel player combat math module
//! (`tfs-code-hygiene.md`). Era knobs flow through `MechanicsProfile`/`FormulaHooks`;
//! per-vocation `formula.dist_damage` from the cached `VocationProfile` snapshot.
//!
//! Wand/rod **data** comes from `world.weapons` (`wands.lua` / `rods.lua`). Scripted ammo
//! (burst, poison arrow) uses Lua `onUseWeapon` → `Combat:execute` / conditions — same TFS
//! domain shape as `data/scripts/weapons/*.lua`.
//! Distance item stats still come from `items.xml` (`attack`, `shoot_range`, `shoot_effect`).

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::CombatType;

use crate::combat::math::{player_weapon_damage, probe_hit};
use crate::combat::{CombatDamage, CombatParams};
use crate::creature::{CreatureKind, roll_target_defense};
use crate::cylinder::CylinderFlags;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::inventory::InventorySlot;
use crate::lua::scope::fire_on_use_weapon;
use crate::monster::ai::chebyshev;
use crate::player_combat::CombatResult;
use crate::refused::LogRefused;
use tfs_rust_content::spell_rule::DamageRule;

/// Fallback specials for distance ammo **without** `onUseWeapon`.
///
/// 772 `AMMOSPECIALEFFECT` / `THROWSPECIALEFFECT` (`crcombat.cc:770-784,833-842`):
/// 1 = poison, 2 = burst. Scripted ammo (`burst_arrow.lua` / `poison_arrow.lua`) still
/// owns the live pack via `onUseWeapon` — this path is for unscripted content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AmmoSpecialEffect {
    None,
    Poison,
    Burst,
}

impl AmmoSpecialEffect {
    /// Resolve from typed ItemType attrs (preferred) or legacy `poisondamagecycles`.
    fn from_item_type(it: &tfs_rust_content::otb::ItemType) -> (Self, i32) {
        let special = it.ammo_special_effect.max(it.throw_special_effect);
        let strength = if it.ammo_special_effect > 0 {
            it.ammo_effect_strength
        } else if it.throw_special_effect > 0 {
            it.throw_effect_strength
        } else {
            0
        };
        match special {
            1 => {
                let s = if strength > 0 {
                    strength
                } else {
                    it.xml_attributes
                        .get("poisondamagecycles")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0)
                };
                (Self::Poison, s)
            }
            2 => (Self::Burst, strength),
            _ => {
                // Legacy unscripted poison via poisondamagecycles alone.
                let poison_cycles = it
                    .xml_attributes
                    .get("poisondamagecycles")
                    .and_then(|v| v.parse::<i32>().ok())
                    .unwrap_or(0);
                if poison_cycles > 0 {
                    (Self::Poison, poison_cycles)
                } else {
                    (Self::None, 0)
                }
            }
        }
    }
}

impl GameWorld {
    /// 772 `TCombat::Attack` range-2/3 dispatch — `crcombat.cc:608-639`.
    ///
    /// Called from `player_execute_attack` when the equipped weapon's `GetDistance()` is 2 or 3
    /// (bow `shoot_range`, wand `WANDRANGE`, throw `THROWRANGE`). Routes to `DistanceAttack`
    /// (missile/throw) or `WandAttack` based on the equipped hand-slot item classification
    /// (`crcombat.cc:632-638`).
    ///
    /// The caller has already verified the target is alive and within the 8-tile sight window
    /// (`crcombat.cc:624-627`). Range-vs-distance and `ThrowPossible` (line-of-sight) checks
    /// happen inside the strike bodies, matching C++ order (`crcombat.cc:706,762,787`).
    pub(crate) fn player_ranged_attack_strike(
        &mut self,
        cid: CreatureId,
        target_id: CreatureId,
    ) -> RangedAttackResult {
        // Classify the equipped weapon to pick the strike arm. Read-only borrows first.
        let arm = self.classify_player_ranged_arm(cid);
        match arm {
            RangedArm::Distance => self.player_distance_attack(cid, target_id),
            RangedArm::Wand => self.player_wand_attack(cid, target_id),
            RangedArm::None => {
                // No ranged weapon equipped — re-arm without striking. C++ throws `ERROR`
                // (`crcombat.cc:637`) which the `Execute` catch turns into `ToDoYield`.
                let server_ms = self.clock.server_ms;
                if let Some(k) = self.creatures.get_mut(cid) {
                    k.base_mut().delay_attack_ms(server_ms, 200);
                }
                RangedAttackResult::Rearm
            }
        }
    }

    /// Classify the player's equipped weapon into a ranged arm — `crcombat.cc:632-638`.
    /// Returns `Distance` for bow+ammo or throwing weapons, `Wand` for wands/rods that pass
    /// Lua `WandDef` level/vocation gates, `None` otherwise.
    ///
    /// 772 `GetWeapon` skips `RESTRICTLEVEL` / `RESTRICTPROFESSION` items (`crcombat.cc:62-76`).
    /// Era content applies those flags to **wands/rods** (Lua `weapon:level` / `:vocation`), not
    /// ordinary melee weapons — do not gate swords/clubs here.
    ///
    /// The original binary's `TCombat::RangeAttack` tests `Wand` before `Missile` and `Throw`
    /// (fusion32 `crcombat.cc:634` tests missile/throw first): a wand in one hand and a spear
    /// in the other fires the wand. A wand that fails its level/vocation gate is not the
    /// `Wand` at all (`GetWeapon` skips it), so the throwing weapon is used.
    fn classify_player_ranged_arm(&self, cid: CreatureId) -> RangedArm {
        let w = self.player_get_combat_weapons(cid);
        if let Some(wand_iid) = w.wand
            && let Some(item) = self.items.get(wand_iid)
            && self.player_meets_wand_requirements(cid, item.item_type)
        {
            return RangedArm::Wand;
        }
        if w.missile.is_some() || w.throw_.is_some() {
            return RangedArm::Distance;
        }
        RangedArm::None
    }

    /// Lua `WandDef` level + vocation gates — `wands.lua` / `rods.lua` via `WeaponRegistry`.
    ///
    /// Empty `vocations` map ⇒ no vocation filter. Keys are allowed names (TFS
    /// `weapon:vocation(name[, showInDescription])` — the bool is description-only; both
    /// `"Sorcerer"` and `"Master Sorcerer"` entries allow those vocations).
    pub(crate) fn player_meets_wand_requirements(
        &self,
        cid: CreatureId,
        wand_type_id: ItemTypeId,
    ) -> bool {
        let Some(def) = self.weapons.get_wand(wand_type_id.get()) else {
            // No Lua wand def — still treat as wand for classify; `player_wand_attack` re-arms.
            return true;
        };
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        if def.level > 0 && (p.level as u32) < def.level {
            return false;
        }
        if def.vocations.is_empty() {
            return true;
        }
        let Some(voc) = self.vocations.get(p.vocation_id) else {
            return false;
        };
        def.vocations.contains_key(&voc.name)
    }

    /// 772 `TCombat::WandAttack` — `crcombat.cc:697-737`.
    ///
    /// Flow: range check (`WANDRANGE`) → `ThrowPossible` (LoS) → mana check (`WANDMANACONSUMPTION`,
    /// `NOTENOUGHMANA` → `OUTOFAMMO` per C++ `:722-728`) → damage roll
    /// (`AttackStrength + random(-AttackVariation, AttackVariation)`, `crcombat.cc:731`) →
    /// `Damage(Master, Damage, DamageType)` → `ActivateLearning` on `DamageDone > 0` →
    /// missile animation (`WANDMISSILE`) → `DelayAttack(2000)`.
    ///
    /// Wand data (`AttackStrength`/`AttackVariation`/`DamageType`/`ManaConsumption`/
    /// `WANDMISSILE`) comes from `WandDef` (loaded from `wands.lua`/`rods.lua` in PC-2b). The
    /// `WandDef.damage_min`/`damage_max` map to 772 `WANDATTACKSTRENGTH`/`WANDATTACKVARIATION`:
    /// `AttackStrength = (min + max) / 2`, `AttackVariation = (max - min) / 2` — matching the
    /// `random(-V, V)` spread to the `[min, max]` range. The damage type is `WandDef.element`.
    /// `WANDRANGE` is the wand item's `shoot_range` (`items.xml` `range`).
    /// `WANDMISSILE` is read from the wand item's `shoot_effect` (`items.xml` `shoottype`).
    fn player_wand_attack(&mut self, cid: CreatureId, target_id: CreatureId) -> RangedAttackResult {
        let server_ms = self.clock.server_ms;

        // Read the wand item id + WandDef snapshot before any mutation.
        // `TCombat::Wand`, not the first hand's weapon: with a wand and a spear the wand
        // fires (`RangeAttack` tests `Wand` first).
        let (wand_iid, wand_item_type) = match self.player_get_combat_weapons(cid).wand {
            Some(iid) => {
                let Some(item) = self.items.get(iid) else {
                    return RangedAttackResult::Rearm;
                };
                (iid, item.item_type)
            }
            None => return RangedAttackResult::Rearm,
        };
        let Some(wand_def) = self.weapons.get_wand(wand_item_type.get()).cloned() else {
            // No wand definition registered for this item — re-arm without striking.
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().delay_attack_ms(server_ms, 200);
            }
            return RangedAttackResult::Rearm;
        };
        // Lua level/vocation — same gates as `classify_player_ranged_arm` (772 GetWeapon skip).
        if !self.player_meets_wand_requirements(cid, wand_item_type) {
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().delay_attack_ms(server_ms, 200);
            }
            return RangedAttackResult::Rearm;
        }

        // Positions for range/LoS checks — read before mutation.
        let (master_pos, target_pos) =
            match (self.creatures.get(cid), self.creatures.get(target_id)) {
                (Some(a), Some(b)) => (a.base().position, b.base().position),
                _ => return RangedAttackResult::Rearm,
            };
        let cheb = chebyshev(master_pos, target_pos);

        // Per-type `WANDRANGE` — `items.xml` `range` on `ItemType.shoot_range`
        // (`crcombat.cc:706` throws `TARGETOUTOFRANGE` if `Distance > WANDRANGE`).
        let wand_range = self.player_weapon_max_range(cid);
        if cheb > wand_range {
            // `TARGETOUTOFRANGE` — `sending.cc:348` `default: break` (no message).
            // `DelayAttack(200)` then the Execute catch (`cract.cc:870-887`).
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().delay_attack_ms(server_ms, 200);
            }
            return RangedAttackResult::SilentYield;
        }

        // `ThrowPossible` LoS check — `crcombat.cc:710-713` throws `TARGETHIDDEN`.
        if !self.map.throw_possible(master_pos, target_pos, 0) {
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().delay_attack_ms(server_ms, 200);
            }
            return RangedAttackResult::SilentYield;
        }

        // Mana check — `CheckMana(Master, ManaConsumption, 0, 0)` (`crcombat.cc:722`).
        // 772 `CheckMana` (`magic.cc`) drains mana and grants magic-level tries via
        // `Skills[SKILL_MAGIC_LEVEL]->Increase(ManaPoints)` when mana is spent — wand
        // `magic_increase` below matches that outcome (audit N2 verified).
        // `NOTENOUGHMANA` → `throw OUTOFAMMO` (`:725`) → `sending.cc` sends "Not enough mana."
        // PC-3: drain mana if sufficient, else re-arm + send the OUTOFAMMO message.
        let mana_cost = wand_def.mana_cost as i32;
        // M5 — 772 `CheckMana` (`magic.cc:753-768`) skips both the sufficiency check and the
        // deduction under `UNLIMITED_MANA` (`CheckRight(UNLIMITED_MANA)`), but still grants
        // magic tries. TFS equivalent: `PlayerFlag_HasInfiniteMana`.
        let infinite_mana = crate::player_flags::has_player_flag(
            self.player_group_flags(cid),
            crate::player::flags::PLAYER_FLAG_HAS_INFINITE_MANA,
        );
        let has_mana = infinite_mana
            || self
                .creatures
                .get(cid)
                .is_some_and(|k| matches!(k, CreatureKind::Player(p) if p.mana >= mana_cost));
        if !has_mana {
            if let Some(conn) = self.conn_for_creature(cid) {
                self.send_combat_result(conn, CombatResult::OutOfAmmo);
            }
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().delay_attack_ms(server_ms, 200);
            }
            // A thrown `OUTOFAMMO` reaches the `Execute` catch: `ToDoYield` (`cract.cc:830`).
            return RangedAttackResult::SilentYield;
        }
        // `CheckMana(Master, ManaConsumption, 0, 0)`: mana `Change` and soul `Change(0)` each
        // send player data, then the magic-level tries and the spell clock (`magic.cc:731`).
        if infinite_mana {
            self.spell_spend_mana(cid, 0, 0);
        } else {
            self.spell_spend_mana(cid, mana_cost.max(0) as u32, 0);
        }
        self.player_apply_spell_exhaust_ms(cid, 0);

        // Damage roll — `AttackStrength + random(-AttackVariation, AttackVariation)`
        // (`crcombat.cc:731`). Map `[min, max]` → `Strength = (min+max)/2`, `Variation = (max-min)/2`.
        let strength = ((wand_def.damage_min + wand_def.damage_max) / 2) as i32;
        let variation = ((wand_def.damage_max - wand_def.damage_min) / 2) as i32;
        let damage = if variation > 0 {
            strength + self.parity_rng.random(-variation, variation)
        } else {
            strength
        };
        let damage = damage.max(0);

        // Missile animation — `WANDMISSILE` (`crcombat.cc:716`). Read from the wand item's
        // `shoot_effect` (`items.xml` `shoottype`).
        let shoot_type = self
            .items
            .get(wand_iid)
            .and_then(|i| self.items_db.items.get(&i.item_type))
            .and_then(|it| it.shoot_effect)
            .unwrap_or(0);

        // `Damage(Master, Damage, DamageType)` — `crcombat.cc:732`. The shared path handles
        // typed immunities (M3′), mana shield (M5), and death.
        let damage_type = wand_def.element;
        let hp_before = self.creatures.get(target_id).map_or(0, |k| k.base().health);
        let damage_scalar = self.combat_execute_with_stimulus(
            Some(cid),
            target_id,
            &CombatDamage {
                primary: (damage_type, -damage),
                secondary: (damage_type, 0),
            },
            &CombatParams {
                origin: crate::combat::HitOrigin::Ranged,
                ..CombatParams::default()
            },
        );
        // M2 — Use the real `Damage` scalar (includes mana-shield absorb).
        let damage_done = damage_scalar;
        let target_alive = !self.creature_is_dead(target_id);
        let _hp_after = if target_alive {
            self.creatures
                .get(target_id)
                .map_or(hp_before, |k| k.base().health)
        } else {
            0
        };

        // Missile animation — broadcast after the damage lands (C++ `::Missile` at `:736`).
        if shoot_type != 0 {
            self.broadcast_distance_shoot(master_pos, target_pos, shoot_type);
        }

        // `ActivateLearning` on `DamageDone > 0` (`crcombat.cc:733`).
        if damage_done > 0
            && let Some(k) = self.creatures.get_mut(cid)
        {
            k.base_mut().activate_learning();
        }

        // `DelayAttack(attackspeed)` — `crcombat.cc:641`. M3 — Use
        // `combat::math::attack_speed_ms` so `MechanicsProfile` / Tier-2 hook is respected.
        // Wands default to the fixed 2s cadence (no vocation `attackspeed` for wands in 772),
        // but a registered hook / profile override now takes effect.
        let wand_speed = crate::combat::math::attack_speed_ms(
            &self.mechanics.profile,
            &self.mechanics.hooks,
            2000,
        ) as u64;
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().delay_attack_ms(server_ms, wand_speed);
        }

        // `if target dead: StopAttack` (`crcombat.cc:643-645`).
        if !target_alive {
            if let Some(conn) = self.conn_for_creature(cid) {
                self.player_stop_attack(conn, cid);
            } else if let Some(k) = self.creatures.get_mut(cid) {
                let base = k.base_mut();
                base.attack_target = None;
                base.follow_target = None;
            }
        }
        RangedAttackResult::Rearm
    }

    /// 772 `TCombat::DistanceAttack` — `crcombat.cc:739-860`.
    ///
    /// Flow: ammo resolution (`GetAmmo`, `OUTOFAMMO`) → range check (`BOWRANGE`/`THROWRANGE`) →
    /// `ThrowPossible` (LoS) → hit probe (`SKILL_DISTANCE->Probe(Difficulty*15, HitChance, LP>0)`,
    /// `crcombat.cc:793-794`) → on hit: `GetAttackDamage` (fight-mode-scaled probe × vocation
    /// `formula.dist_damage`), `Damage(PHYSICAL)`, `ActivateLearning` → special effects
    /// (poison arrow, burst arrow) → missile animation → ammo consumption (`Fragility` roll) →
    /// `DelayAttack(2000)`.
    ///
    /// Bow+ammo: `HitChance = 90`, `Fragility = 100` (always consumed), `DamageType = PHYSICAL`,
    /// `AnimType = AMMOMISSILE` (`crcombat.cc:766-771`). Throwing: `HitChance = 75`,
    /// `Fragility = THROWFRAGILITY` from Lua `weapon:breakChance` when `action("move")`
    /// (`crcombat.cc:779-784`, PC-3a).
    fn player_distance_attack(
        &mut self,
        cid: CreatureId,
        target_id: CreatureId,
    ) -> RangedAttackResult {
        let server_ms = self.clock.server_ms;
        let profile = self.mechanics.profile;

        // H5 — Drive the distance strike off `player_resolve_combat_weapons` (C++ `GetWeapon`
        // + `GetAmmo`), which fills `missile` (bow) and `throw_` independently and respects
        // restrict gates. `DistanceAttack` checks `Missile != NONE` first — bow wins over
        // throw (`crcombat.cc:754`). The old `resolve_distance_weapon` scanned `[Left, Right]`
        // and returned the first `WEAPON_DISTANCE`, so a spear in Left + bow in Right fired
        // the spear; it also bypassed `RESTRICTLEVEL` / `RESTRICTPROFESSION` gates.
        let weapons = self.player_resolve_combat_weapons(cid);
        // C++ `DistanceAttack`: `if (Missile != NONE)` first, then `Throw` (`crcombat.cc:754`).
        let (weapon_iid, ammo_iid, is_bow, active_slot) = if weapons.missile.is_some() {
            (
                weapons.missile,
                weapons.ammo,
                true,
                InventorySlot::Ammo as u8,
            )
        } else if weapons.throw_.is_some() {
            // Throwing weapon — find which hand slot it lives in for the slot update.
            let slot = [InventorySlot::Left as u8, InventorySlot::Right as u8]
                .into_iter()
                .find(|&s| self.get_player_inventory_item(cid, s) == weapons.throw_)
                .unwrap_or(InventorySlot::Left as u8);
            (weapons.throw_, None, false, slot)
        } else {
            (None, None, false, 0)
        };
        // `HitChance` — bow=90, throw=75 (`crcombat.cc:766,779`).
        let (active_iid, hit_chance) = match (weapon_iid, ammo_iid, is_bow) {
            (Some(_), Some(a), true) => (a, 90),
            (Some(w), None, false) => (w, 75),
            _ => {
                // No ammo for a bow — `OUTOFAMMO` (`crcombat.cc:756-758`).
                if let Some(conn) = self.conn_for_creature(cid) {
                    self.send_combat_result(conn, CombatResult::OutOfAmmo);
                }
                if let Some(k) = self.creatures.get_mut(cid) {
                    k.base_mut().delay_attack_ms(server_ms, 200);
                }
                // Thrown `OUTOFAMMO` → `Execute` catch → `ToDoYield` (`cract.cc:830`).
                return RangedAttackResult::SilentYield;
            }
        };

        // Read the active item (ammo for bows, weapon for throwing) for attack/shoot/effect.
        let (attack_value, shoot_type, special_effect, effect_strength, active_type_id) = {
            let Some(item) = self.items.get(active_iid) else {
                return RangedAttackResult::Rearm;
            };
            let Some(it) = self.items_db.items.get(&item.item_type) else {
                return RangedAttackResult::Rearm;
            };
            let shoot_type = it.shoot_effect.unwrap_or(0);
            let (special, effect_strength) = AmmoSpecialEffect::from_item_type(it);
            (
                it.attack,
                shoot_type,
                special,
                effect_strength,
                it.server_id,
            )
        };
        // 8.0: a bow, ammunition or throwing weapon above the player's level hits weaker.
        let attack_value =
            self.player_under_level_attack(cid, &[weapon_iid, ammo_iid], attack_value);
        // TFS scripted distance: `onUseWeapon` replaces native damage/specials
        // (`weapons.cpp:365-369`). Burst arrow lives here via `burst_arrow.lua`.
        let scripted = self
            .weapons
            .get_distance(active_type_id)
            .is_some_and(|d| d.has_on_use)
            || self.events.has_weapon_on_use(ItemTypeId(active_type_id));

        // Positions for range/LoS — read before mutation.
        let (master_pos, target_pos) =
            match (self.creatures.get(cid), self.creatures.get(target_id)) {
                (Some(a), Some(b)) => (a.base().position, b.base().position),
                _ => return RangedAttackResult::Rearm,
            };
        let dist_x = (i32::from(master_pos.x) - i32::from(target_pos.x)).abs();
        let dist_y = (i32::from(master_pos.y) - i32::from(target_pos.y)).abs();
        let cheb = dist_x.max(dist_y);

        // Range check — `BOWRANGE` / `THROWRANGE` via `player_weapon_max_range`
        // (`crcombat.cc:762,775`). Categorical distance was already gated at Attack().
        let range = self.player_weapon_max_range(cid);
        if cheb > range {
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().delay_attack_ms(server_ms, 200);
            }
            return RangedAttackResult::SilentYield;
        }

        // `ThrowPossible` LoS — `crcombat.cc:787-790` throws `TARGETHIDDEN`.
        if !self.map.throw_possible(master_pos, target_pos, 0) {
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().delay_attack_ms(server_ms, 200);
            }
            return RangedAttackResult::SilentYield;
        }

        // Attacker skill/level/mode/vocation block — read before mutation.
        let (level, mode, dist_mult, attack_speed_ms, learning_active) =
            match self.creatures.get(cid) {
                Some(CreatureKind::Player(p)) => (
                    p.level,
                    p.attack_mode,
                    // N1 — vocation `formula.dist_damage` applies only when the profile turns it on.
                    if self.mechanics.profile.vocation_damage_multipliers {
                        f64::from(p.vocation_profile.formula.dist_damage)
                    } else {
                        1.0
                    },
                    p.vocation_profile.attack_speed_ms,
                    p.base.learning_points > 0,
                ),
                _ => return RangedAttackResult::Rearm,
            };

        // `Difficulty = (Distance >= 2) ? Distance : 5` (`crcombat.cc:792`).
        let difficulty = if cheb >= 2 { cheb } else { 5 };

        // `Probe(Difficulty * 15, HitChance, LearningPoints > 0)` (`crcombat.cc:793-797`):
        // `TSkillProbe::Probe` runs `Increase(1)` before `rand()` (`crskill.cc:546-549`), so
        // a try that levels the skill rolls with the new `Act`. `LearningPoints -= 1` follows.
        // On hit, `GetAttackDamage` → `ProbeValue(..., Increase)` is a **second** try
        // (`crcombat.cc:803`, `crskill.cc:535-538`) — even when Lua `onUseWeapon` owns damage.
        let skill_tries = if learning_active {
            self.natural_skill_tries(cid, crate::player::combat::SkillNr::Distance)
        } else {
            0
        };
        if !self.fight_goes_on(cid, target_id) {
            return RangedAttackResult::Rearm;
        }
        let mut skill_trained = false;
        let mut levels_gained = 0u32;
        if learning_active
            && let Some(p) = self.creatures.player_mut(cid)
            && p.base.learning_points > 0
        {
            levels_gained = p.skill_increase(
                crate::player::combat::SkillNr::Distance,
                skill_tries,
                &profile,
                &self.mechanics.hooks,
            );
            p.base.learning_points -= 1;
            skill_trained = skill_tries > 0;
        }
        // Probe gate uses raw `Act`, not `Get()` (`crskill.cc:560`, audit B4/B6).
        let Some(skill_act) = self
            .creatures
            .player(cid)
            .map(|p| p.skill_act(crate::player::combat::SkillNr::Distance))
        else {
            return RangedAttackResult::Rearm;
        };
        let hit = probe_hit(skill_act, difficulty * 15, hit_chance, &self.parity_rng);

        // Target armor snapshot for Physical armor inside `Damage` (`crmain.cc:624`).
        // Defense side effects only when the **attacker** wears a shield (`crcombat.cc:809-811`).
        let defense_snap = self.melee_defense_snapshot_for(target_id);
        let attacker_has_shield = self.player_get_shield(cid).is_some();

        let drop_pos; // Missile impact tile (target tile on hit, random adjacent on miss).
        if hit {
            drop_pos = target_pos;

            // `GetAttackDamage` skill side-effect — second Increase while LP still > 0.
            let learning = self
                .creatures
                .player(cid)
                .is_some_and(|p| p.base.learning_points > 0);
            let skill_tries = if learning {
                self.natural_skill_tries(cid, crate::player::combat::SkillNr::Distance)
            } else {
                0
            };
            if !self.fight_goes_on(cid, target_id) {
                return RangedAttackResult::Rearm;
            }
            if let Some(p) = self.creatures.player_mut(cid)
                && p.base.learning_points > 0
            {
                levels_gained = levels_gained.saturating_add(p.skill_increase(
                    crate::player::combat::SkillNr::Distance,
                    skill_tries,
                    &profile,
                    &self.mechanics.hooks,
                ));
                p.base.learning_points -= 1;
                skill_trained = skill_trained || skill_tries > 0;
            }

            // Skill notify after hooks last used on hit (native arm uses hooks below).
            if !scripted {
                // Native physical arrow/throw — skipped when `onUseWeapon` owns damage
                // (TFS `Weapon::internalUseWeapon` scripted branch).
                // Magnitude only — skill Increase already applied above (GetAttackDamage SE).
                // ProbeValue uses `Get()` after Increase (`crskill.cc:535-544`).
                let skill_for_damage = match self.creatures.get(cid) {
                    Some(CreatureKind::Player(p)) => {
                        p.skill_level_profile(crate::player::combat::SkillNr::Distance, &profile)
                    }
                    _ => return RangedAttackResult::Rearm,
                };
                let attack_roll = player_weapon_damage(
                    &profile,
                    &self.mechanics.hooks,
                    skill_for_damage,
                    attack_value,
                    mode,
                    level,
                    true,
                    &self.parity_rng,
                );
                let attack_roll = (f64::from(attack_roll) * dist_mult).floor() as i32;

                // H1/H3 — Armor moves into the shared path (`combat_execute_with_stimulus`),
                // after PvP-half/absorb. Defense roll stays here (before the shared call),
                // fixing the C++ order: `GetAttackDamage → GetDefendDamage → Damage(armor)`.
                let armor_value = defense_snap.armor;
                let dmg = attack_roll.max(0);

                if attacker_has_shield {
                    let defense_gate_passed = self
                        .creatures
                        .get(target_id)
                        .is_some_and(|k| server_ms >= k.base().earliest_defend_ms);
                    let mut defense_snap = defense_snap;
                    if defense_gate_passed && defense_snap.has_shield {
                        self.player_shield_skill_learning(target_id, true);
                        defense_snap = self.melee_defense_snapshot_for(target_id);
                    }
                    let hooks = &self.mechanics.hooks;
                    let _ = match self.creatures.get_mut(target_id) {
                        Some(kind) => roll_target_defense(
                            kind.base_mut(),
                            server_ms,
                            &profile,
                            hooks,
                            defense_snap,
                            &self.parity_rng,
                        ),
                        None => return RangedAttackResult::Rearm,
                    };
                    if defense_gate_passed {
                        self.player_shield_wearout(target_id);
                    }
                }

                if skill_trained {
                    self.notify_skill_tries_gained(
                        cid,
                        crate::player::combat::SkillNr::Distance,
                        levels_gained,
                    );
                }

                // A 0 hit is `Damage <= 0` → `EFFECT_POFF` inside the shared path only
                // (`crcombat.cc:812`, `crmain.cc:577-580`).
                let hp_before = self.creatures.get(target_id).map_or(0, |k| k.base().health);
                let damage_scalar = self.combat_execute_with_stimulus(
                    Some(cid),
                    target_id,
                    &CombatDamage {
                        primary: (CombatType::Physical, -dmg),
                        secondary: (CombatType::Physical, 0),
                    },
                    &CombatParams {
                        origin: crate::combat::HitOrigin::Ranged,
                        armor: Some(armor_value),
                        ..CombatParams::default()
                    },
                );
                // M2 — Use the real `Damage` scalar (includes mana-shield absorb and remaining-HP
                // clamp) for `ActivateLearning` and damage text instead of the HP delta.
                let damage_done = damage_scalar;
                let target_alive = !self.creature_is_dead(target_id);
                let _hp_after = if target_alive {
                    self.creatures
                        .get(target_id)
                        .map_or(hp_before, |k| k.base().health)
                } else {
                    0
                };

                if damage_done > 0
                    && let Some(k) = self.creatures.get_mut(cid)
                {
                    k.base_mut().activate_learning();
                }
            } else if skill_trained {
                self.notify_skill_tries_gained(
                    cid,
                    crate::player::combat::SkillNr::Distance,
                    levels_gained,
                );
            }
        } else {
            // Miss — drop the projectile on a random adjacent tile (`crcombat.cc:817-828`).
            let mut dx = 0i32;
            let mut dy = 0i32;
            if dist_x > 1 || dist_y > 1 {
                dx = self.parity_rng.random(-1, 1);
                dy = self.parity_rng.random(-1, 1);
            }
            let mut drop = Position::new(
                (i32::from(target_pos.x) + dx).max(0) as u16,
                (i32::from(target_pos.y) + dy).max(0) as u16,
                target_pos.z,
            );
            // 772 `!BANK || UNLAY || !ThrowPossible` → revert (`crcombat.cc:822-827`).
            if !self.ammo_drop_tile_ok(master_pos, drop) {
                drop = target_pos;
            }
            drop_pos = drop;
            // Miss path: hooks unused after skill_increase — still refresh client %.
            if skill_trained {
                self.notify_skill_tries_gained(
                    cid,
                    crate::player::combat::SkillNr::Distance,
                    levels_gained,
                );
            }
        }

        // Missile animation — `::Missile(Master, DropCon, AnimType)` (`crcombat.cc:831`).
        if shoot_type != 0 {
            self.broadcast_distance_shoot(master_pos, drop_pos, shoot_type);
        }

        // Native specials when unscripted — poison on hit, burst on hit *and* miss
        // (`crcombat.cc:833-842`). Scripted ammo uses `onUseWeapon` below instead.
        if !scripted {
            match special_effect {
                AmmoSpecialEffect::Poison if hit && effect_strength > 0 => {
                    let _ = self.combat_execute_with_stimulus(
                        Some(cid),
                        target_id,
                        &CombatDamage {
                            primary: (CombatType::PoisonPeriodic, -effect_strength),
                            secondary: (CombatType::Undefined, 0),
                        },
                        &CombatParams::default(),
                    );
                }
                AmmoSpecialEffect::Burst if effect_strength > 0 => {
                    self.native_burst_arrow_impact(cid, drop_pos, effect_strength);
                }
                AmmoSpecialEffect::None | AmmoSpecialEffect::Poison | AmmoSpecialEffect::Burst => {}
            }
        }

        // Scripted ammo (burst arrow, etc.) — TFS `Weapon::executeUseWeapon` after missile
        // (`weapons.cpp:485`). Hit → VARIANT_NUMBER; miss → VARIANT_POSITION at drop.
        if scripted {
            if hit {
                let _ = fire_on_use_weapon(
                    self,
                    ItemTypeId(active_type_id),
                    cid,
                    Some(target_id),
                    None,
                    true,
                );
            } else {
                let _ = fire_on_use_weapon(
                    self,
                    ItemTypeId(active_type_id),
                    cid,
                    None,
                    Some((drop_pos.x, drop_pos.y, drop_pos.z)),
                    false,
                );
            }
        }

        // Ammo consumption — `random(0, 99) < Fragility` → `Delete`, else `Move` to drop
        // (`crcombat.cc:844-849`). Bow/`removecount` → Fragility 100; throw+`move` → breakChance.
        let fragility = self.distance_ammo_fragility(active_iid, is_bow);
        self.consume_or_drop_ammo(cid, active_slot, active_iid, drop_pos, fragility);

        // `EFFECT_POFF` on miss (`crcombat.cc:858`).
        if !hit {
            self.broadcast_magic_effect(drop_pos, 3u8);
        }

        // `DelayAttack(attackspeed)` — `crcombat.cc:641`. M3 — Use
        // `combat::math::attack_speed_ms` so `MechanicsProfile` / Tier-2 hook is respected.
        let dist_speed = crate::combat::math::attack_speed_ms(
            &self.mechanics.profile,
            &self.mechanics.hooks,
            attack_speed_ms as i32,
        ) as u64;
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().delay_attack_ms(server_ms, dist_speed);
        }

        // `if target dead: StopAttack` (`crcombat.cc:643-645`).
        if self.creature_is_dead(target_id) {
            if let Some(conn) = self.conn_for_creature(cid) {
                self.player_stop_attack(conn, cid);
            } else if let Some(k) = self.creatures.get_mut(cid) {
                let base = k.base_mut();
                base.attack_target = None;
                base.follow_target = None;
            }
        }
        RangedAttackResult::Rearm
    }

    /// 772 burst-arrow `SpecialEffect == 2`: `ComputeDamage(Master, 0, S, S)` then a
    /// `TDamageImpact(PHYSICAL, AllowDefense=false)` through `CircleShapeSpell` radius 2,
    /// `ANIMATION_NONE`, `EFFECT_FIRE_BURST` (`crcombat.cc:837-842`, `magic.cc:459-534`),
    /// fired on hit and miss. The circle skips PZ and hidden tiles; armor and the
    /// `Damage <= 0` poff come from `Damage` (`crmain.cc:577-629`).
    fn native_burst_arrow_impact(
        &mut self,
        attacker: CreatureId,
        center: Position,
        effect_strength: i32,
    ) {
        let burst = DamageRule {
            base: effect_strength,
            variation: effect_strength,
            // `SpellNr` 0: no multiplier clamp (`magic.cc:784-792`).
            min_multiplier: false,
            radius: Some(2),
            effect: 7,    // EFFECT_FIRE_BURST
            animation: 0, // ANIMATION_NONE
            damage_type: CombatType::Physical,
        };
        let damage = self.rune_compute_damage(attacker, burst);
        let Some(actor) = self.creatures.get(attacker).map(|k| k.position()) else {
            return;
        };
        self.rune_circle_shape(attacker, actor, center, burst, damage);
    }

    /// 772 ammo miss drop-tile gate — `!BANK || UNLAY || !ThrowPossible` (`crcombat.cc:822-824`).
    fn ammo_drop_tile_ok(&self, master_pos: Position, drop: Position) -> bool {
        let Some(tile) = self.map.get_tile(drop) else {
            return false;
        };
        let body = tile.body();
        // BANK — ground present.
        if body.ground.is_none() {
            return false;
        }
        // UNLAY on ground or any stacked item.
        if let Some(gid) = body.ground
            && self.items_db.items.get(&gid).is_some_and(|t| t.is_unlay())
        {
            return false;
        }
        for &iid in body.top_items().iter().chain(body.down_items().iter()) {
            if let Some(i) = self.items.get(iid)
                && self
                    .items_db
                    .items
                    .get(&i.item_type)
                    .is_some_and(|t| t.is_unlay())
            {
                return false;
            }
        }
        self.map.throw_possible(master_pos, drop, 0)
    }

    /// Resolve Fragility for the consumed ammo/throw item.
    ///
    /// Bow path always uses 100 (`crcombat.cc:766`). Throw/`WEAPON_AMMO` with Lua
    /// `action("move")` uses `break_chance`; `removecount`/`removecharge` → 100.
    fn distance_ammo_fragility(&self, active_iid: ItemId, is_bow: bool) -> u8 {
        if is_bow {
            return 100;
        }
        let Some(item) = self.items.get(active_iid) else {
            return 100;
        };
        let Some(def) = self.weapons.get_distance(item.item_type.get()) else {
            return 100;
        };
        use tfs_rust_content::weapons::WeaponConsumeAction;
        match def.consume_action {
            WeaponConsumeAction::Move => def.break_chance.min(100),
            WeaponConsumeAction::RemoveCount | WeaponConsumeAction::RemoveCharge => 100,
        }
    }

    /// `random(0, 99) < Fragility` → Delete 1, else Move 1 to `drop_pos` (`crcombat.cc:844-849`).
    fn consume_or_drop_ammo(
        &mut self,
        cid: CreatureId,
        slot: u8,
        iid: ItemId,
        drop_pos: Position,
        fragility: u8,
    ) {
        let roll = self.parity_rng.rand_mod(100) as u8;
        // A script of the shot may have taken the ammunition out of the hand.
        if self.get_player_inventory_item(cid, slot) != Some(iid) {
            return;
        }
        if roll < fragility {
            self.decrement_inventory_item(cid, slot, iid);
            return;
        }
        // 8.0: a thrown weapon that does not break stays in the hand (news 536,
        // TibiaWiki "Spear": "spears no longer fall to the ground").
        if self.mechanics.profile.thrown_weapons_stay {
            return;
        }
        // Move 1 charge to the drop tile.
        let Some(item_type) = self.items.get(iid).map(|i| i.item_type) else {
            return;
        };
        let remove_entire = if let Some(item) = self.items.get_mut(iid) {
            if item.count > 1 {
                item.count -= 1;
                false
            } else {
                true
            }
        } else {
            return;
        };
        // 772 `Move(Ammo -> DropCon)` (`crcombat.cc:847`), then the player data with the
        // lighter load (`NotifyCreature` after the move), not the stale weight first.
        // Moving the whole object clears the slot first. Moving one of a stack creates the
        // split-off object on the map first, then changes the stack's amount, unless it
        // merges into the top object there: `Merge` changes the source first (`operate.cc`
        // `Move` / `Merge`).
        let dropped = self.items.insert(crate::item::Item::new_single(item_type));
        let merges = self.tile_merge_target(dropped, drop_pos, 1).is_some();
        if remove_entire || merges {
            if remove_entire {
                self.internal_remove_item_from_inventory_slot(cid, slot, iid)
                    .log_refused();
                self.items.remove(iid);
                self.send_player_inventory_slot(cid, slot, None);
            } else {
                self.send_player_inventory_slot(cid, slot, Some(iid));
            }
            self.place_detached_item_or_destroy(drop_pos, dropped, CylinderFlags::NO_LIMIT);
        } else {
            self.place_detached_item_or_destroy(drop_pos, dropped, CylinderFlags::NO_LIMIT);
            self.send_player_inventory_slot(cid, slot, Some(iid));
        }
        self.recompute_player_inventory_weight(cid);
        // `NotifyChangeInventory`: the hand is empty from here on, so what comes into it later
        // is no change of weapon.
        self.player_check_combat_values(cid);
        self.send_player_stats(cid);
    }

    /// Decrement an inventory item's `count` by 1, removing it when `count` reaches 0, and push
    /// the updated slot to the client so the ammo/throwing count refreshes immediately. Used by
    /// the distance strike for ammo/throwing consumption (`crcombat.cc:846`). Without the
    /// `broadcast_player_inventory_slot` call the server-side count drops but the client keeps
    /// showing the stale count until a relog or full inventory resend.
    fn decrement_inventory_item(&mut self, cid: CreatureId, slot: u8, iid: ItemId) {
        let remove = if let Some(item) = self.items.get_mut(iid) {
            if item.count > 1 {
                item.count -= 1;
                false
            } else {
                true
            }
        } else {
            false
        };
        if remove {
            self.internal_remove_item_from_inventory_slot(cid, slot, iid)
                .log_refused();
            self.items.remove(iid);
        }
        // The player data carries the lighter load (`Delete`/`Change` then `NotifyCreature`).
        self.recompute_player_inventory_weight(cid);
        self.player_check_combat_values(cid);
        if remove {
            self.broadcast_player_inventory_slot(cid, slot, None);
        } else {
            self.broadcast_player_inventory_slot(cid, slot, Some(iid));
        }
    }
}

/// How `player_execute_attack` finishes a ranged strike (`cract.cc:870-887`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RangedAttackResult {
    /// Hit, miss, mana, or missing weapon — caller re-enqueues `TDAttack`.
    Rearm,
    /// `TARGETOUTOFRANGE` / `TARGETHIDDEN` after `DelayAttack(200)`.
    /// Caller clears the queue and `ToDoYield`s. No cancel text. Attack dest stays.
    SilentYield,
}

/// Ranged arm classification — `crcombat.cc:632-638`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RangedArm {
    Distance,
    Wand,
    None,
}

#[cfg(test)]
#[path = "ranged_tests.rs"]
mod tests;
