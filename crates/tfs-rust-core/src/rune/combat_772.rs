//! 7.72 damage runes: `Combat` and `MassCombat` (`magic.cc:809-888`) as the
//! `UseMagicItem` arms call them (`magic.cc:4157-4300`), with `ComputeDamage`
//! (`magic.cc:776`) and `TDamageImpact` (`magic.cc:136`).

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::enums::CombatType;
use tfs_rust_common::{Position, WorldType};

use crate::combat::{CombatDamage, CombatParams, disc_offsets};
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::return_value::ReturnValue;

/// One damage rune's arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CombatRune {
    /// `ComputeDamage(Actor, SpellNr, Damage, Variation)`.
    pub base: i32,
    pub variation: i32,
    /// `SpellList[SpellNr].Flags & 8`: the multiplier is at least 100.
    pub min_multiplier: bool,
    /// `None` is `Combat` (a creature must be on the field); `Some(r)` is `MassCombat`.
    pub radius: Option<usize>,
    /// `EFFECT_*` (wire value).
    pub effect: u8,
    /// `ANIMATION_*` (wire value).
    pub animation: u8,
    pub damage_type: CombatType,
}

const ANIMATION_FIRE: u8 = 4;
const ANIMATION_ENERGY: u8 = 5;
const ANIMATION_DEATH: u8 = 11;
const EFFECT_EXPLOSION: u8 = 5;
const EFFECT_FIRE_BLAST: u8 = 6;
const EFFECT_FIRE_BURST: u8 = 7;
const EFFECT_FIRE: u8 = 16;
const EFFECT_POISON_HIT: u8 = 17;
const EFFECT_DEATH: u8 = 18;

/// The damage runes' arms (`magic.cc:4157-4300`): spells 7, 8, 15, 16, 18, 21, 50, 77.
pub(crate) fn combat_rune(rune_id: ItemTypeId) -> Option<CombatRune> {
    let single = |base, variation, min_multiplier, effect, animation, damage_type| CombatRune {
        base,
        variation,
        min_multiplier,
        radius: None,
        effect,
        animation,
        damage_type,
    };
    let mass = |base, variation, min_multiplier, effect, radius, damage_type| CombatRune {
        base,
        variation,
        min_multiplier,
        radius: Some(radius),
        effect,
        animation: ANIMATION_FIRE,
        damage_type,
    };
    Some(match rune_id {
        // Light magic missile (7, Flags 9).
        ItemTypeId(3174) => single(
            15,
            5,
            true,
            EFFECT_FIRE_BLAST,
            ANIMATION_FIRE,
            CombatType::Energy,
        ),
        // Heavy magic missile (8, Flags 9).
        ItemTypeId(3198) => single(
            30,
            10,
            true,
            EFFECT_FIRE_BLAST,
            ANIMATION_FIRE,
            CombatType::Energy,
        ),
        // Sudden death (21, Flags 1).
        ItemTypeId(3155) => single(
            150,
            20,
            false,
            EFFECT_DEATH,
            ANIMATION_DEATH,
            CombatType::Physical,
        ),
        // Soulfire (50, Flags 3).
        ItemTypeId(3195) => single(
            120,
            20,
            false,
            EFFECT_FIRE,
            ANIMATION_FIRE,
            CombatType::FirePeriodic,
        ),
        // Envenom (77, Flags 3).
        ItemTypeId(3179) => single(
            70,
            20,
            false,
            EFFECT_POISON_HIT,
            ANIMATION_ENERGY,
            CombatType::PoisonPeriodic,
        ),
        // Fireball (15, Flags 9).
        ItemTypeId(3189) => mass(20, 5, true, EFFECT_FIRE_BURST, 3, CombatType::Fire),
        // Great fireball (16, Flags 9).
        ItemTypeId(3191) => mass(50, 15, true, EFFECT_FIRE_BURST, 4, CombatType::Fire),
        // Explosion (18, Flags 1).
        ItemTypeId(3200) => mass(60, 40, false, EFFECT_EXPLOSION, 1, CombatType::Physical),
        _ => return None,
    })
}

impl GameWorld {
    /// 7.72 `ComputeDamage` (`magic.cc:776`): one roll, then `* (2 * level + 3 *
    /// magic level) / 100`, the multiplier raised to 100 for `Flags & 8` spells. The scale
    /// is the era's `formulas.spell` (`spell_coeff`): 7.72 is exactly that, 8.0 scales by
    /// magic level and adds `level / 5` (`data/formulas/800.lua`), as its spells do.
    pub(crate) fn rune_compute_damage(&mut self, cid: CreatureId, rune: CombatRune) -> i32 {
        let mut damage = rune.base;
        if rune.variation != 0 {
            damage += self.parity_random(-rune.variation, rune.variation);
        }
        if let Some(p) = self.creatures.player(cid) {
            damage = crate::combat::math::spell_damage(
                &self.mechanics.profile,
                &self.mechanics.hooks,
                p.level,
                p.skills.maglevel,
                damage,
                false,
                rune.min_multiplier,
            );
        }
        damage
    }

    /// `TCreature::IsPeaceful` (`crmain.cc:900`, `crnonpl.cc:2295`): players, and
    /// monsters whose master is a player.
    pub(crate) fn is_peaceful_772(&self, cid: CreatureId) -> bool {
        match self.creatures.get(cid) {
            Some(CreatureKind::Player(_)) => true,
            Some(CreatureKind::Monster(m)) => m
                .base
                .master
                .is_some_and(|mid| self.creatures.player(mid).is_some()),
            _ => false,
        }
    }

    /// `WorldType == NON_PVP && Actor->IsPeaceful() && Victim->IsPeaceful()` (magic.c, every
    /// harmful `TImpact::handleCreature`): the hit has no effect at all.
    pub(crate) fn peace_of_non_pvp_world(&self, actor: CreatureId, victim: CreatureId) -> bool {
        self.settings.pvp.world_type == WorldType::NoPvp
            && self.is_peaceful_772(actor)
            && self.is_peaceful_772(victim)
    }

    /// A damage rune's arm. `Err` is the result thrown inside it.
    pub(crate) fn cast_combat_rune_772(
        &mut self,
        cid: CreatureId,
        rune: CombatRune,
        dest: Position,
        target: Option<CreatureId>,
    ) -> Result<(), ReturnValue> {
        // `UseMagicItem` rolls before `Combat` / `MassCombat` run.
        let damage = self.rune_compute_damage(cid, rune);
        let Some(actor) = self.creatures.get(cid).map(|k| k.position()) else {
            return Err(ReturnValue::NotPossible);
        };
        // The target creature's field, else the clicked field.
        let dest = target
            .and_then(|t| self.creatures.get(t).map(|k| k.position()))
            .unwrap_or(dest);
        if dest.x == 0xFFFF {
            return Err(ReturnValue::NotPossible);
        }
        if rune.radius.is_none() {
            // `Combat`: no creature on the field is `NOCREATURE` (`magic.cc:868-872`).
            let has_creature = self
                .map
                .get_tile(dest)
                .is_some_and(|t| !t.body().creatures().is_empty());
            if !has_creature {
                return Err(ReturnValue::CanOnlyUseThisRuneOnCreatures);
            }
        }
        if !self.check_affected_players(cid, dest) {
            return Err(ReturnValue::TurnSecureModeToAttackUnmarkedPlayers);
        }
        if !self.map.throw_possible(actor, dest, 0) {
            return Err(ReturnValue::CannotThrow);
        }
        let delay = match self.settings.pvp.world_type {
            WorldType::PvpEnforced => 1000,
            WorldType::NoPvp | WorldType::Pvp => 2000,
        };
        self.rune_check_mana(cid, delay);
        self.rune_circle_shape(cid, actor, dest, rune, damage);
        Ok(())
    }

    /// `CircleShapeSpell` with range `INT_MAX` (`magic.cc:512`) and `ExecuteCircleSpell`
    /// (`magic.cc:459`) for a `TDamageImpact`.
    pub(crate) fn rune_circle_shape(
        &mut self,
        cid: CreatureId,
        actor: Position,
        dest: Position,
        rune: CombatRune,
        damage: i32,
    ) {
        if actor.z != dest.z || !self.map.throw_possible(actor, dest, 0) {
            return;
        }
        let distance = (i32::from(actor.x) - i32::from(dest.x))
            .abs()
            .max((i32::from(actor.y) - i32::from(dest.y)).abs());
        if distance > 0 {
            self.broadcast_distance_shoot(actor, dest, rune.animation);
        }
        for (dx, dy) in disc_offsets(rune.radius.unwrap_or(0)) {
            let (Ok(x), Ok(y)) = (
                u16::try_from(i32::from(dest.x) + dx),
                u16::try_from(i32::from(dest.y) + dy),
            ) else {
                continue;
            };
            let field = Position::new(x, y, dest.z);
            if self.tile_in_protection_zone(field) || !self.map.throw_possible(dest, field, 0) {
                continue;
            }
            let victims: Vec<CreatureId> = self
                .map
                .get_tile(field)
                .map_or_default(|t| t.body().creatures().to_vec());
            for victim in victims {
                self.rune_damage_impact(cid, victim, field, rune.damage_type, damage);
            }
            self.broadcast_magic_effect(field, rune.effect);
        }
    }

    /// `TDamageImpact::handleCreature` (`magic.cc:136`) without defense: never the
    /// actor, never two peaceful creatures in a non-PvP world. Physical damage meets
    /// the victim's armor in `TCreature::Damage` (`crmain.cc:624`).
    fn rune_damage_impact(
        &mut self,
        cid: CreatureId,
        victim: CreatureId,
        field: Position,
        damage_type: CombatType,
        damage: i32,
    ) {
        if victim == cid || !self.creatures.contains_key(victim) {
            return;
        }
        if self.peace_of_non_pvp_world(cid, victim) {
            return;
        }
        let armor = if damage_type == CombatType::Physical {
            self.mitigate_physical_spell_damage(victim, field, damage, false, true)
                .1
        } else {
            None
        };
        self.combat_execute_with_stimulus(
            Some(cid),
            victim,
            &CombatDamage {
                primary: (damage_type, -damage),
                secondary: (CombatType::Undefined, 0),
            },
            &CombatParams {
                primary_type: damage_type,
                armor,
                ..CombatParams::default()
            },
        );
    }
}
