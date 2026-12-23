//! What a player gains by playing: skill tries, magic tries and experience, after the rates of
//! `config.lua` and the scripts of `onGainSkillTries`, `onGainExperience` and
//! `onLoseExperience`.
//!
//! C++ reference: `Player::addSkillAdvance`, `addManaSpent`, `addExperience`,
//! `removeExperience` (`player.cpp`).

use tfs_rust_common::script_event::{CallbackKind, EventArg};

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player::combat::SkillNr;
use crate::script_events::{creature_arg, opt_creature_arg};

/// TFS `SKILL_MAGLEVEL`: its tries are mana.
pub(crate) const SKILL_MAGLEVEL: usize = 7;
/// TFS `SKILL_LEVEL`.
pub(crate) const SKILL_LEVEL: i32 = 8;

/// Script numbers are doubles: exact up to 2^53.
fn number_arg(amount: u64) -> EventArg {
    EventArg::Number(amount as f64)
}

impl GameWorld {
    /// The tries one natural `Increase(1)` of `skill` is worth: `rateSkill`, then the scripts.
    /// A script may have removed anyone: check who is needed after it.
    pub(crate) fn natural_skill_tries(&mut self, cid: CreatureId, skill: SkillNr) -> u64 {
        let rate = self.config.rate_skill().unwrap_or(1.0);
        let slot = skill.try_index();
        let tries = self.rated_tries(cid, slot, 1, rate);
        self.script_skill_tries(cid, slot, tries)
    }

    /// The magic tries for `mana` spent: `rateMagic`, then the scripts.
    pub(crate) fn natural_magic_tries(&mut self, cid: CreatureId, mana: u64) -> u64 {
        let rate = self.config.rate_magic().unwrap_or(1.0);
        let tries = self.rated_tries(cid, SKILL_MAGLEVEL, mana, rate);
        self.script_skill_tries(cid, SKILL_MAGLEVEL, tries)
    }

    /// `base * rate` in whole tries. What is left over counts the next time, so a rate of 1.5
    /// gives 1, 2, 1, 2.
    fn rated_tries(&mut self, cid: CreatureId, slot: usize, base: u64, rate: f64) -> u64 {
        if rate == 1.0 {
            return base;
        }
        let Some(p) = self.creatures.player_mut(cid) else {
            return 0;
        };
        let carry = &mut p.skill_rate_carry[slot];
        let total = base as f64 * rate + *carry;
        // Ten times 0.1 is a little less than 1.
        let whole = (total + 1e-9).floor();
        *carry = (total - whole).max(0.0);
        whole as u64
    }

    /// `onGainSkillTries(player, skill, tries)`.
    pub(crate) fn script_skill_tries(&mut self, cid: CreatureId, skill: usize, tries: u64) -> u64 {
        if tries == 0 || !self.has_callback(CallbackKind::GainSkillTries) {
            return tries;
        }
        let args = [
            creature_arg(cid),
            EventArg::int(skill as u32),
            number_arg(tries),
        ];
        self.run_callback(CallbackKind::GainSkillTries, &args)
            .amount_or(tries)
    }

    /// `false` when a script of `onGainSkillTries` ended the fight of these two.
    pub(crate) fn fight_goes_on(&self, attacker: CreatureId, target: CreatureId) -> bool {
        !self.has_callback(CallbackKind::GainSkillTries)
            || (self.creature_lives(attacker) && self.creature_lives(target))
    }

    /// `onAdvance` for each of the `gained` levels up to `level` (TFS calls it per level).
    pub(crate) fn script_skill_advances(
        &mut self,
        cid: CreatureId,
        skill: usize,
        gained: u32,
        level: i32,
    ) {
        let level = level.max(0).unsigned_abs();
        for new in level.saturating_sub(gained) + 1..=level {
            self.script_on_advance(cid, skill as i32, new - 1, new);
        }
    }

    /// `onGainExperience(player, source, exp, rawExp)`: `raw` is before rates and stamina.
    pub(crate) fn script_gain_experience(
        &mut self,
        cid: CreatureId,
        source: Option<CreatureId>,
        amount: u64,
        raw: u64,
    ) -> u64 {
        if amount == 0 || !self.has_callback(CallbackKind::GainExperience) {
            return amount;
        }
        let args = [
            creature_arg(cid),
            opt_creature_arg(source),
            number_arg(amount),
            number_arg(raw),
        ];
        self.run_callback(CallbackKind::GainExperience, &args)
            .amount_or(amount)
    }

    /// `onLoseExperience(player, exp)`: never more than the player has.
    pub(crate) fn script_lose_experience(&mut self, cid: CreatureId, amount: u64) -> u64 {
        if amount == 0 || !self.has_callback(CallbackKind::LoseExperience) {
            return amount;
        }
        let args = [creature_arg(cid), number_arg(amount)];
        let reply = self.run_callback(CallbackKind::LoseExperience, &args);
        let owned = self.creatures.player(cid).map_or(0, |p| p.experience);
        reply.amount_or(amount).min(owned)
    }
}

#[cfg(test)]
#[path = "progress_tests.rs"]
mod tests;
