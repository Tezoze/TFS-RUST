//! Creature changes scripts ask for: health, speed, target and loot.
//!
//! Every one returns `Ok(false)` for a creature that is gone, dead or of the wrong kind.

use tfs_rust_lua::ScriptResult;

use super::script_player_state::SCRIPT_STAT_MAX;
use crate::creature::CreatureKind;
use crate::game_world::{GameWorld, monster_can_see};
use crate::ids::CreatureId;
use crate::monster::ai::MAP_MAX_VIEWPORT;

/// How far `changeSpeed` may move a creature's speed in total.
const SCRIPT_SPEED_CHANGE_MAX: i32 = 10_000;

impl GameWorld {
    /// The creature behind a script id, if it is still alive.
    pub(super) fn script_living_creature(&self, creature_u64: u64) -> Option<CreatureId> {
        let cid = self.resolve_creature_u64(creature_u64)?;
        (!self.creatures.get(cid)?.base().is_dead).then_some(cid)
    }

    /// `creature:setHealth(health)`. A player is kept at 1 or more, because a script cannot
    /// kill one by a number; `Game.damage` does that. Monsters and NPCs die at 0, as with
    /// `addHealth`.
    pub(crate) fn script_creature_set_health(
        &mut self,
        creature_u64: u64,
        health: i32,
    ) -> ScriptResult<bool> {
        let Some(cid) = self.script_living_creature(creature_u64) else {
            return Ok(false);
        };
        if health <= 0
            && self.creatures.player(cid).is_none()
            && !self.script_allows_death(cid, None, i32::MAX)
        {
            return Ok(false);
        }
        let Some(kind) = self.creatures.get_mut(cid) else {
            return Ok(false);
        };
        let (min, max) = match kind {
            CreatureKind::Player(p) => (1, p.effective_max_health()),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => (0, kind.base().max_health),
        };
        let health = health.clamp(min, max.max(1));
        kind.base_mut().health = health;
        if health == 0 {
            self.mark_dead(cid);
            self.finalize_creature_death(cid);
        } else {
            self.damage_announce_hitpoints(cid);
        }
        Ok(true)
    }

    /// `creature:setMaxHealth(maxHealth)`: the maximum without equipment.
    pub(crate) fn script_creature_set_max_health(
        &mut self,
        creature_u64: u64,
        max_health: i32,
    ) -> ScriptResult<bool> {
        let Some(cid) = self.script_living_creature(creature_u64) else {
            return Ok(false);
        };
        let Some(kind) = self.creatures.get_mut(cid) else {
            return Ok(false);
        };
        kind.base_mut().max_health = max_health.clamp(1, SCRIPT_STAT_MAX);
        let max = match kind {
            CreatureKind::Player(p) => p.effective_max_health(),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => kind.base().max_health,
        };
        let base = kind.base_mut();
        base.health = base.health.min(max.max(1));
        self.damage_announce_hitpoints(cid);
        Ok(true)
    }

    /// `creature:changeSpeed(delta)`. Equipment uses the same field, so this adds to it and
    /// never sets it. `false` when the total would pass [`SCRIPT_SPEED_CHANGE_MAX`].
    pub(crate) fn script_creature_change_speed(
        &mut self,
        creature_u64: u64,
        delta: i32,
    ) -> ScriptResult<bool> {
        let Some(cid) = self.script_living_creature(creature_u64) else {
            return Ok(false);
        };
        let Some(old) = self.creatures.get(cid).map(|k| k.base().var_speed) else {
            return Ok(false);
        };
        // Refused, not cut short: a script that takes its change back must end where it began.
        let limit = -SCRIPT_SPEED_CHANGE_MAX..=SCRIPT_SPEED_CHANGE_MAX;
        if !limit.contains(&old.saturating_add(delta)) {
            return Ok(false);
        }
        self.change_creature_speed(cid, delta);
        Ok(true)
    }

    /// `creature:setTarget(creature or nil)`.
    ///
    /// A monster turns to the new target like after Challenge (`TMonster::SetTarget`); later it
    /// may choose another one by itself. A summon keeps its master's orders. A player can only
    /// be made to stop attacking and following.
    pub(crate) fn script_creature_set_target(
        &mut self,
        creature_u64: u64,
        target: Option<u64>,
    ) -> ScriptResult<bool> {
        let Some(cid) = self.script_living_creature(creature_u64) else {
            return Ok(false);
        };
        match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) if !m.base.is_summon() => {}
            Some(CreatureKind::Player(_)) if target.is_none() => {
                self.combat_stop_attack(cid, 0);
                return Ok(true);
            }
            _ => return Ok(false),
        }
        let Some(target) = target else {
            self.combat_stop_attack(cid, 0);
            return Ok(self.monster_set_follow_creature(cid, None));
        };
        let Some(target) = self.script_living_creature(target) else {
            return Ok(false);
        };
        if target == cid || matches!(self.creatures.get(target), Some(CreatureKind::Npc(_))) {
            return Ok(false);
        }
        // The monster refuses a target it cannot see.
        let in_view = matches!(
            (self.creatures.get(cid), self.creatures.get(target)),
            (Some(m), Some(t)) if monster_can_see(
                m.position(),
                t.position(),
                i32::from(MAP_MAX_VIEWPORT),
                i32::from(MAP_MAX_VIEWPORT),
            )
        );
        if !in_view || !self.monster_is_target(cid, target) {
            return Ok(false);
        }
        // A sleeping monster would keep the target without acting on it.
        self.monster_set_idle(cid, false);
        self.monster_set_target_772(cid, target);
        Ok(self
            .creatures
            .get(cid)
            .is_some_and(|k| k.base().follow_target == Some(target)))
    }

    /// `creature:setDropLoot(bool)`. Monsters only: nothing reads the flag for a player.
    pub(crate) fn script_creature_set_drop_loot(
        &mut self,
        creature_u64: u64,
        drop_loot: bool,
    ) -> ScriptResult<bool> {
        let Some(m) = self
            .script_living_creature(creature_u64)
            .and_then(|cid| self.creatures.monster_mut(cid))
        else {
            return Ok(false);
        };
        m.base.drop_loot = drop_loot;
        Ok(true)
    }
}
