//! Script-side player progress and admin changes: experience, whole skill
//! levels, account type and private messages. These back the GM talkactions
//! (`/addskill`, `/addtutor`, `/b`) and `data/lib/core/player.lua`.
//!
//! Experience goes through the same `Player::add_experience` /
//! `remove_experience` as a kill (772 `TSkillLevel::Increase` / `Decrease`,
//! `crskill.cc:249-330`) and sends what `run_handle_creature_death` sends:
//! speed and combat values, the level message, then the player's stats.

use tfs_rust_net::PrivateMessageWire;

use crate::combat::math::req_skill_tries;
use crate::creature::Player;
use crate::formulas::{FormulaHooks, MechanicsProfile};
use crate::game_world::GameWorld;
use crate::player::combat::SkillNr;
use tfs_rust_lua::ScriptResult;

/// TFS `SKILL_MAGLEVEL` (`enums.h:294`).
const SKILL_MAGLEVEL: i32 = 7;
use crate::player::progress::SKILL_LEVEL;

impl GameWorld {
    /// `player:getExperience()`.
    pub(crate) fn script_player_experience(&self, creature_u64: u64) -> Option<u64> {
        let cid = self.resolve_creature_u64(creature_u64)?;
        self.creatures.player(cid).map(|p| p.experience)
    }

    /// `player:getSkillLevel(skill)` — the stored level, no equipment bonus.
    pub(crate) fn script_player_base_skill(&self, creature_u64: u64, skill: i32) -> Option<i32> {
        let skill = SkillNr::from_tfs_skill_id(skill)?;
        let cid = self.resolve_creature_u64(creature_u64)?;
        self.creatures.player(cid).map(|p| skill.level(&p.skills))
    }

    /// `player:addExperience` / `player:removeExperience`. `Ok(false)` when
    /// the creature is not a player.
    pub(crate) fn script_player_change_experience(
        &mut self,
        creature_u64: u64,
        amount: u64,
        remove: bool,
        send_text: bool,
    ) -> ScriptResult<bool> {
        let Some(cid) = self.resolve_creature_u64(creature_u64) else {
            return Ok(false);
        };
        let model = self.mechanics.profile.step_speed;
        if self.creatures.player(cid).is_none() {
            return Ok(false);
        }
        let amount = if remove {
            self.script_lose_experience(cid, amount)
        } else {
            self.script_gain_experience(cid, None, amount, amount)
        };
        let Some(p) = self.creatures.player_mut(cid) else {
            return Ok(false);
        };
        let old_level = p.level;
        let leveled = if remove {
            p.remove_experience(amount, model)
        } else {
            p.add_experience(amount, model)
        };
        let new_level = p.level;
        let pos = p.base.position;
        if leveled {
            self.announce_creature_speed(cid);
            self.player_check_combat_values(cid);
        }
        self.script_on_advance(cid, SKILL_LEVEL, old_level as u32, new_level as u32);
        if new_level > old_level {
            self.send_player_advance_message(
                cid,
                &format!("You advanced from Level {old_level} to Level {new_level}."),
            );
        } else if new_level < old_level {
            self.send_player_advance_message(
                cid,
                &format!("You were downgraded from Level {old_level} to Level {new_level}."),
            );
        }
        self.send_player_stats(cid);
        if send_text && !remove && amount > 0 {
            self.broadcast_experience_popup(cid, pos, amount);
        }
        Ok(true)
    }

    /// `player:addSkillLevel(skill, levels)` / `player:addMagicLevel(levels)`.
    ///
    /// Raising adds exactly the tries each next level needs, so the advance
    /// goes through `skill_increase` / `magic_increase` and the usual advance
    /// message. Lowering drops whole levels (never under the skill's minimum)
    /// and empties the progress bar. Fist..fishing (0-6) and magic (7) only.
    pub(crate) fn script_player_add_skill_levels(
        &mut self,
        creature_u64: u64,
        skill: i32,
        levels: i32,
    ) -> ScriptResult<bool> {
        let Some(cid) = self.resolve_creature_u64(creature_u64) else {
            return Ok(false);
        };
        let profile = self.mechanics.profile;
        let magic = skill == SKILL_MAGLEVEL;
        let skill_nr = SkillNr::from_tfs_skill_id(skill);
        if !magic && skill_nr.is_none() {
            return Ok(false);
        }
        let gained = {
            let hooks = &self.mechanics.hooks;
            let Some(p) = self.creatures.player_mut(cid) else {
                return Ok(false);
            };
            match skill_nr {
                Some(s) if levels >= 0 => {
                    let mut gained = 0;
                    for _ in 0..levels {
                        let need = tries_to_next_level(p, Some(s), &profile, hooks);
                        gained += p.skill_increase(s, need, &profile, hooks);
                    }
                    gained
                }
                Some(s) => {
                    let min = profile.skill_tries.min_level[s.try_index()];
                    let level = (s.level(&p.skills) + levels).max(min);
                    s.set_level(&mut p.skills, level);
                    s.set_tries(&mut p.skills, 0);
                    0
                }
                None if levels >= 0 => {
                    let mut gained = 0;
                    for _ in 0..levels {
                        let need = tries_to_next_level(p, None, &profile, hooks);
                        gained += p.magic_increase(need, &profile, hooks);
                    }
                    gained
                }
                None => {
                    let min = profile.skill_tries.magic_min_level;
                    p.skills.maglevel = (p.skills.maglevel + levels).max(min);
                    p.skills.manaspent = 0;
                    0
                }
            }
        };
        match skill_nr {
            Some(s) if levels >= 0 => self.notify_skill_tries_gained(cid, s, gained),
            Some(_) => self.send_player_skills(cid),
            None => {
                let new_maglevel = self.creatures.player(cid).map_or(0, |p| p.skills.maglevel);
                self.notify_magic_tries_gained(cid, gained, new_maglevel);
            }
        }
        self.player_check_combat_values(cid);
        Ok(true)
    }

    /// `player:setAccountType(type)` — in memory now, `accounts.type` through
    /// the ordered DB writer.
    pub(crate) fn script_player_set_account_type(
        &mut self,
        creature_u64: u64,
        account_type: u8,
    ) -> ScriptResult<bool> {
        let Some(cid) = self.resolve_creature_u64(creature_u64) else {
            return Ok(false);
        };
        let Some(p) = self.creatures.player_mut(cid) else {
            return Ok(false);
        };
        p.account_type = account_type;
        let account_id = p.account_id;
        let db = self.db.clone();
        crate::persistence::db_writer::submit(async move {
            if let Err(e) =
                tfs_rust_db::update_account_type(&db, account_id as i32, account_type).await
            {
                tracing::warn!(account_id, account_type, error = %e, "failed to persist accounts.type");
            }
        });
        Ok(true)
    }

    /// `player:sendPrivateMessage(speaker, text, type)` — TFS
    /// `Player::sendPrivateMessage` → `ProtocolGame::sendPrivateMessage`. A
    /// script message is not a player statement, so it takes no statement id.
    pub(crate) fn script_player_send_private_message(
        &mut self,
        creature_u64: u64,
        speaker_u64: Option<u64>,
        text: String,
        talk_type: u8,
    ) -> ScriptResult<bool> {
        let Some(cid) = self.resolve_creature_u64(creature_u64) else {
            return Ok(false);
        };
        if self.creatures.player(cid).is_none() {
            return Ok(false);
        }
        let speaker = speaker_u64
            .and_then(|s| self.resolve_creature_u64(s))
            .and_then(|s| self.creatures.player(s))
            .map(|s| (s.base.name.clone(), s.level));
        let Some(conn) = self.conn_for_creature(cid) else {
            return Ok(true);
        };
        let wire = PrivateMessageWire {
            speaker_name: speaker.as_ref().map(|(name, _)| name.clone()),
            level: speaker.map_or(0, |(_, level)| level as u16),
            speak_type: talk_type,
            text,
        };
        let msg = self.codec.encode_private_message(0, &wire);
        self.enqueue_outgoing(conn, msg.into_bytes());
        Ok(true)
    }
}

/// Tries still missing for the next level of `skill` (`None` = magic level),
/// on the same curve `skill_increase` / `magic_increase` walk.
fn tries_to_next_level(
    p: &Player,
    skill: Option<SkillNr>,
    profile: &MechanicsProfile,
    hooks: &FormulaHooks,
) -> u64 {
    match skill {
        Some(s) => {
            let idx = s.try_index();
            let need = req_skill_tries(
                hooks,
                idx as i32,
                s.level(&p.skills) + 1,
                profile.skill_tries.skill_base[idx],
                f64::from(p.vocation_profile.skill_multipliers[idx]),
                profile.skill_tries.min_level[idx],
            );
            need.saturating_sub(s.tries(&p.skills))
        }
        None => {
            let need = req_skill_tries(
                hooks,
                -1,
                p.skills.maglevel + 1,
                profile.skill_tries.magic_skill_base,
                f64::from(p.vocation_profile.mana_multiplier),
                profile.skill_tries.magic_min_level,
            );
            need.saturating_sub(p.skills.manaspent)
        }
    }
}
