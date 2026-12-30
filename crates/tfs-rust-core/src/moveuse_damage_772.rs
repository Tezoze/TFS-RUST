//! 7.72 moveuse `Damage(Attacker, Victim, DamageType, Damage)` (`moveuse.cc` ExecuteAction
//! DAMAGE → `TCreature::Damage`, `crmain.cc:486-760`) for Lua scripts: `Game.damage`.

use tfs_rust_common::enums::{CombatType, ConditionType};

use crate::combat::{CombatDamage, CombatParams};
use crate::condition::ConditionData;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;

/// Not a 7.72 bit: or-ed onto `DAMAGE_POISON_PERIODIC` by the 8.60 slime (7.9: drinking
/// slime "will stop before the character dies"), the poison it arms ends instead of killing.
pub(crate) const DAMAGE_NONLETHAL: i32 = 0x10000;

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
        let non_lethal = damage_type & DAMAGE_NONLETHAL != 0;
        let Some(kind) = combat_type_772(damage_type & !DAMAGE_NONLETHAL) else {
            return false;
        };
        if self.creatures.get(victim).is_none() {
            return false;
        }
        let poison_before = self.poison_condition_id(victim);
        let _ = self.combat_execute_with_stimulus(
            attacker,
            victim,
            &CombatDamage {
                primary: (kind, -damage),
                secondary: (CombatType::Undefined, 0),
            },
            // Physical damage goes through the victim's armor whatever it came from
            // (`TCreature::Damage`, `crmain.c:746-751`).
            &CombatParams {
                armor: (kind == CombatType::Physical)
                    .then(|| self.melee_defense_snapshot_for(victim).armor),
                ..CombatParams::default()
            },
        );
        // Only a poison this call armed (a stronger one already running stays as it is).
        if non_lethal && kind == CombatType::PoisonPeriodic {
            let armed = self.poison_condition_id(victim);
            if armed.is_some()
                && armed != poison_before
                && let Some(c) = self.creatures.get_mut(victim)
                && let Some(cond) = c
                    .base_mut()
                    .active_conditions
                    .iter_mut()
                    .find(|c| c.ctype == ConditionType::Poison)
            {
                cond.non_lethal = true;
            }
        }
        true
    }

    /// Identity of the victim's poison condition: (id, pool), to tell a re-arm apart.
    fn poison_condition_id(&self, victim: CreatureId) -> Option<(u32, i32)> {
        self.creatures
            .get(victim)?
            .base()
            .active_conditions
            .iter()
            .find_map(|c| {
                (c.ctype == ConditionType::Poison).then(|| {
                    let pool = match c.data {
                        ConditionData::Damage { total_rank, .. } => total_rank,
                        _ => 0,
                    };
                    (c.id, pool)
                })
            })
    }
}
