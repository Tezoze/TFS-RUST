//! 7.72 moveuse `Damage(Attacker, Victim, DamageType, Damage)` (`moveuse.cc` ExecuteAction
//! DAMAGE → `TCreature::Damage`, `crmain.cc:486-760`) for Lua scripts: `Game.damage`.

use tfs_rust_common::enums::CombatType;

use crate::combat::{CombatDamage, CombatParams};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;

/// 7.72 `DamageType` bits (`enums.hh`) as the Rust combat type; `None` for an unknown type.
pub(crate) fn combat_type_772(damage_type: i32) -> Option<CombatType> {
    Some(match damage_type {
        0x0001 => CombatType::Physical,
        0x0002 => CombatType::Earth,
        0x0004 => CombatType::Fire,
        0x0008 => CombatType::Energy,
        0x0020 => CombatType::PoisonPeriodic,
        0x0040 => CombatType::FirePeriodic,
        0x0080 => CombatType::EnergyPeriodic,
        0x0100 => CombatType::LifeDrain,
        0x0200 => CombatType::ManaDrain,
        _ => return None,
    })
}

impl GameWorld {
    /// `Victim->Damage(Attacker, Damage, DamageType)`: the same path as fields and traps,
    /// so periodic types arm the poison/burning/energy timer with `Damage` as its strength.
    /// Returns false when the type is unknown or the victim is gone.
    pub(crate) fn moveuse_damage_772(
        &mut self,
        attacker: Option<CreatureId>,
        victim: CreatureId,
        damage_type: i32,
        damage: i32,
    ) -> bool {
        let Some(kind) = combat_type_772(damage_type) else {
            return false;
        };
        if self.creatures.get(victim).is_none() {
            return false;
        }
        let params = CombatParams {
            skip_pvp_half: true,
            ..CombatParams::default()
        };
        let _ = self.combat_execute_with_stimulus(
            attacker,
            victim,
            &CombatDamage {
                primary: (kind, -damage),
                secondary: (CombatType::Undefined, 0),
            },
            &params,
        );
        true
    }
}
