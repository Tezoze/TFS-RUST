//! `protectionLevel` of `config.lua`: players below that level can neither harm other
//! players nor be harmed by them, whoever attacks (TFS 1.4 `Combat::isProtected`, called by
//! `Combat::canTargetCreature`, `Combat::canDoCombat` and `MagicField::onStepInField`).
//!
//! [`GameWorld::protection_level_blocks`] is the one rule. The attack, spell and rune code
//! asks it early, to refuse with a message and spend nothing; `combat_execute_with_stimulus`
//! asks it again for every hit, so a script or a poison tick cannot get around it.

use tfs_rust_common::enums::ConditionType;

use crate::combat::{CombatDamage, CombatParams};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::player_flags::PLAYER_FLAG_IGNORE_PROTECTION_ZONE;

/// The conditions one creature puts on another to harm it.
pub(crate) fn condition_is_harmful(ctype: ConditionType) -> bool {
    matches!(
        ctype,
        ConditionType::Poison
            | ConditionType::Fire
            | ConditionType::Energy
            | ConditionType::Bleeding
            | ConditionType::Paralyze
            | ConditionType::Drunk
            | ConditionType::Freezing
            | ConditionType::Dazzled
            | ConditionType::Cursed
    )
}

/// True when this packet harms its target: not a heal, a dispel or a friendly condition. A
/// hit of 0 counts, because it still marks the attacker.
pub(crate) fn hit_is_harmful(damage: &CombatDamage, params: &CombatParams) -> bool {
    use tfs_rust_common::enums::CombatType;
    if let Some(cond) = &params.apply_condition {
        return condition_is_harmful(cond.ctype);
    }
    params.dispel.is_none()
        && damage.primary.0 != CombatType::Healing
        && damage.primary.1 <= 0
        && damage.secondary.1 <= 0
}

impl GameWorld {
    /// True when `attacker` (a player, or a player's summon) may not harm the player
    /// `target`, because one of the two players is below `protectionLevel`.
    ///
    /// Monsters are not players, a player still hurts himself, and a gamemaster with the
    /// `ignoreprotectionzone` flag attacks anyone, as with the other PvP refusals.
    pub(crate) fn protection_level_blocks(&self, attacker: CreatureId, target: CreatureId) -> bool {
        let protection_level = self.settings.pvp.protection_level;
        // No player is below level 1.
        if protection_level <= 1 {
            return false;
        }
        let Some(victim) = self.creatures.player(target) else {
            return false;
        };
        let Some(responsible) = self.player_responsible_for_attack(attacker) else {
            return false;
        };
        let Some(player) = self.creatures.player(responsible) else {
            return false;
        };
        let level = |l: i32| u32::try_from(l).unwrap_or(0);
        responsible != target
            && crate::combat::pvp::level_is_protected(
                protection_level,
                level(player.level),
                level(victim.level),
            )
            && !self.player_has_flag(responsible, PLAYER_FLAG_IGNORE_PROTECTION_ZONE)
    }

    /// True when a harmful spell, rune or area of `actor` passes `victim` by: the peace of a
    /// non-PvP world, or `protectionLevel`.
    pub(crate) fn harm_passes_by(&self, actor: CreatureId, victim: CreatureId) -> bool {
        self.peace_of_non_pvp_world(actor, victim) || self.protection_level_blocks(actor, victim)
    }

    /// True when the magic field `field` was laid by a player (or his summon) who may not
    /// harm `target`. The age of the field does not matter (TFS `harmfulField = false`).
    pub(crate) fn field_blocked_by_protection_level(
        &self,
        target: CreatureId,
        field: Option<ItemId>,
    ) -> bool {
        self.settings.pvp.protection_level > 1
            && field
                .and_then(|f| self.field_owner(f))
                .is_some_and(|owner| self.protection_level_blocks(owner, target))
    }
}

#[cfg(test)]
#[path = "protection_level_tests.rs"]
mod tests;
