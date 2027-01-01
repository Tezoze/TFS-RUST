//! Player stats packets and group flag / capacity helpers.
//!
//! - `Player::sendStats` — `player.cpp`.
//! - `Player::sendSkills` — `player.cpp` / `ProtocolGame::AddPlayerSkills`.
//! - Group access flags — `groups.cpp`.

use tfs_rust_net::codec::{PlayerSkillsWire, PlayerStatsWire};

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::player::combat::SkillNr;

impl GameWorld {
    /// C++ `Player::sendStats` (`player.cpp` ~882) — builds a full `0xA0` stats packet and enqueues
    /// it for the player's connection. Must be called after any health/mana/soul/experience/capacity
    /// change (mirrors every `sendStats()` call site in TFS C++).
    pub fn send_player_stats(&mut self, cid: CreatureId) {
        let Some(conn_id) = self.conn_for_creature(cid) else {
            return;
        };
        let Some(p) = self.creatures.player(cid) else {
            return;
        };
        let flags = crate::player_flags::flags_for_group(&self.groups, p.group_id);
        let cannot = crate::player_flags::has_player_flag(
            flags,
            crate::player_flags::PLAYER_FLAG_CANNOT_PICKUP_ITEM,
        );
        let infinite = crate::player_flags::has_player_flag(
            flags,
            crate::player_flags::PLAYER_FLAG_HAS_INFINITE_CAPACITY,
        );
        let hl = p.base.health.max(0).min(i32::from(u16::MAX)) as u16;
        let max_h = p.effective_max_health().min(i32::from(u16::MAX)) as u16;
        let level = p.level.max(0).min(i32::from(u16::MAX)) as u16;
        let total_cap = p.get_capacity_u32_with_flags(cannot, infinite);
        let free_cap = p.get_free_capacity_u32_with_flags(cannot, infinite);

        // C++ `Player::getPercentLevel` (`player.cpp` ~1914).
        let level_percent = {
            let curr = crate::creature::vocation::total_experience_for_level(u32::from(level));
            let next = crate::creature::vocation::total_experience_for_level(u32::from(level) + 1);
            if next > curr && p.experience >= curr {
                crate::creature::Player::percent_level(p.experience - curr, next - curr)
            } else {
                0u8
            }
        };

        let magic_level_percent = p.magic_percent(&self.mechanics.profile, &self.mechanics.hooks);
        let magic_level = (p.magic_level() + p.buff_magic()).clamp(0, 255) as u8;
        let base_magic = p.skills.maglevel.clamp(0, 255) as u8;

        let stats = PlayerStatsWire {
            health: hl,
            max_health: max_h,
            free_capacity: free_cap,
            total_capacity: total_cap,
            experience: p.experience,
            level,
            level_percent,
            mana: p.mana.max(0).min(i32::from(u16::MAX)) as u16,
            // `SendWord((uint16)Skills[SKILL_MANA]->Max)` (`sending.cc:1201`, `:1219`): the raw
            // max is truncated, so a level loss below 0 max mana shows as 0xfff6 etc. More than
            // the client can show, which 7.72 cannot reach, stays at the highest number.
            max_mana: (p.max_mana
                + p.var_stats[tfs_rust_content::item_abilities::STAT_MAXMANAPOINTS])
                .min(i32::from(u16::MAX)) as u16,
            magic_level,
            base_magic_level: base_magic,
            magic_level_percent,
            soul: p.effective_soul().clamp(0, 255) as u8,
            stamina_minutes: p.stamina_minutes,
            base_speed_half: (p.base.base_speed.max(0) as u32 / 2).min(0xFFFF) as u16,
            regeneration_ticks_sec: 0,
            offline_training_time: (p.offline_training_ms / 60 / 1000).min(65535) as u16,
        };

        self.enqueue_encoded(conn_id, self.codec.encode_player_stats(&stats));
    }

    /// C++ `Player::sendSkills` — `0xA1` with live levels + percent bars.
    ///
    /// Call after any `skill_increase` / `skill_decrease` (and at login).
    pub fn send_player_skills(&mut self, cid: CreatureId) {
        let Some(conn_id) = self.conn_for_creature(cid) else {
            return;
        };
        let Some(p) = self.creatures.player(cid) else {
            return;
        };
        let profile = &self.mechanics.profile;
        let hooks = &self.mechanics.hooks;
        let mut levels = [0u16; 7];
        let mut bases = [0u16; 7];
        let mut percents = [0u8; 7];
        for skill in SkillNr::COMBAT_ALL {
            let idx = skill.try_index();
            levels[idx] = p.skill_level(skill).clamp(0, i32::from(u16::MAX)) as u16;
            bases[idx] = skill.level(&p.skills).clamp(0, i32::from(u16::MAX)) as u16;
            percents[idx] = p.skill_percent(skill, profile, hooks);
        }
        if let Some(p) = self.creatures.player_mut(cid) {
            p.client_skills = Some((levels, percents));
        }
        let wire = PlayerSkillsWire {
            levels,
            bases,
            percents,
            additional_levels: [0u16; 6],
            additional_bases: [0u16; 6],
        };
        self.enqueue_encoded(conn_id, self.codec.encode_player_skills(&wire));
    }

    /// Whether `skill`'s level or percent differs from what the client last got.
    fn skill_progress_changed(&self, cid: CreatureId, skill: SkillNr) -> bool {
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        let Some((levels, percents)) = p.client_skills else {
            return true;
        };
        let idx = skill.try_index();
        let profile = &self.mechanics.profile;
        let hooks = &self.mechanics.hooks;
        let level = p.skill_level(skill).clamp(0, i32::from(u16::MAX)) as u16;
        levels[idx] != level || percents[idx] != p.skill_percent(skill, profile, hooks)
    }

    /// 772/1098 `MESSAGE_EVENT_ADVANCE` (0x13 / 19) — white console + game-window text.
    ///
    /// C++ `Player::sendTextMessage(MESSAGE_EVENT_ADVANCE, …)` — skill/magic/level advances.
    pub fn send_player_advance_message(&mut self, cid: CreatureId, text: &str) {
        let Some(conn_id) = self.conn_for_creature(cid) else {
            return;
        };
        use tfs_rust_net::outgoing_extra::send_text_message_simple;
        const MESSAGE_EVENT_ADVANCE: u8 = 0x13; // `const.h` / `gameserver/src/const.h`
        self.enqueue_outgoing(
            conn_id,
            send_text_message_simple(MESSAGE_EVENT_ADVANCE, text).into_bytes(),
        );
    }

    /// 772 `Creature::onGainExperience` — floating exp number (`TEXTCOLOR_WHITE_EXP` = 215).
    ///
    /// C++ `g_game.addAnimatedText(pos, TEXTCOLOR_WHITE_EXP, std::to_string(gainExp))`
    /// (`creature.cpp:771`). 10.98 has it in `0xB4`: 26 own, 29 others'.
    pub fn broadcast_experience_popup(
        &mut self,
        cid: CreatureId,
        pos: tfs_rust_common::Position,
        amount: u64,
    ) {
        if amount == 0 {
            return;
        }
        use tfs_rust_net::codec::wire::AnimatedTextWire;
        const TEXTCOLOR_WHITE_EXP: u8 = 215; // `gameserver/src/const.h`
        if let tfs_rust_net::Codec::V1098(codec) = self.codec {
            const EXPERIENCE: u8 = 26;
            const EXPERIENCE_OTHERS: u8 = 29;
            let Some(name) = self.creature_talk_name(cid) else {
                return;
            };
            let value = u32::try_from(amount).unwrap_or(u32::MAX);
            let points = if amount == 1 { "point" } else { "points" };
            for conn in self.spectator_conns(pos) {
                let own = self.sessions.conn_to_creature.get(&conn) == Some(&cid);
                let (class, who) = if own {
                    (EXPERIENCE, "You")
                } else {
                    (EXPERIENCE_OTHERS, name.as_str())
                };
                let text = format!("{who} gained {amount} experience {points}.");
                let packet =
                    codec.encode_number_message(class, pos, value, TEXTCOLOR_WHITE_EXP, &text);
                self.enqueue_outgoing(conn, packet.into_bytes());
            }
            return;
        }
        let animated = self.codec.encode_animated_text(&AnimatedTextWire {
            pos,
            color: TEXTCOLOR_WHITE_EXP,
            text: amount.to_string(),
        });
        if !animated.as_bytes().is_empty() {
            self.broadcast_to_spectators(pos, animated.into_bytes());
        }
    }

    /// Notify client after combat-skill tries were added (skills packet + optional advance lines).
    pub fn notify_skill_tries_gained(
        &mut self,
        cid: CreatureId,
        skill: SkillNr,
        levels_gained: u32,
    ) {
        // 7.72 `TSkillProbe::Increase` sends skills only when the skill advanced or its
        // progress percent changed (`crskill.cc:410-423`).
        if levels_gained > 0 || self.skill_progress_changed(cid, skill) {
            self.send_player_skills(cid);
        }
        if levels_gained > 0 {
            // 772 `TSkillProbe::Jump`: one message however many levels (`crskill.cc:599-630`).
            self.send_player_advance_message(
                cid,
                &format!("You advanced in {}.", skill.display_name()),
            );
            let level = self
                .creatures
                .player(cid)
                .map_or(0, |p| skill.level(&p.skills));
            self.script_skill_advances(cid, skill.try_index(), levels_gained, level);
        }
    }

    /// Notify client after mana-spent / magic tries (stats packet + optional advance lines).
    pub fn notify_magic_tries_gained(
        &mut self,
        cid: CreatureId,
        levels_gained: u32,
        new_maglevel: i32,
    ) {
        self.send_player_stats(cid);
        if levels_gained == 0 {
            return;
        }
        // 772 `TSkillProbe::Jump`: one message with the new level (`crskill.cc:599-604`).
        self.send_player_advance_message(
            cid,
            &format!("You advanced to magic level {new_maglevel}."),
        );
        self.script_skill_advances(
            cid,
            crate::player::progress::SKILL_MAGLEVEL,
            levels_gained,
            new_maglevel,
        );
    }

    pub fn player_is_access_player(&self, cid: CreatureId) -> bool {
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        self.groups
            .groups
            .get(&p.group_id)
            .is_some_and(|g| g.access)
    }

    /// Resolved `PlayerFlag` bits for `players.group_id`.
    pub fn player_group_flags(&self, cid: CreatureId) -> u64 {
        let Some(p) = self.creatures.player(cid) else {
            return 0;
        };
        crate::player_flags::flags_for_group(&self.groups, p.group_id)
    }

    pub fn player_has_flag(&self, cid: CreatureId, flag: u64) -> bool {
        crate::player_flags::has_player_flag(self.player_group_flags(cid), flag)
    }

    /// C++ `Player::isPremium` — `player.cpp`.
    ///
    /// True when `freePremium` is set, the group has `isalwayspremium`, or
    /// `accounts.premium_ends_at` is still in the future.
    pub fn player_is_premium(&self, cid: CreatureId) -> bool {
        if self.config.get_bool("freePremium").unwrap_or(false) {
            return true;
        }
        if self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_IS_ALWAYS_PREMIUM) {
            return true;
        }
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as u32);
        p.premium_ends_at > now
    }

    /// C++ `Player::setPremiumTime` + `IOLoginData::updatePremiumTime`.
    ///
    /// Updates the in-memory field and persists `accounts.premium_ends_at`.
    pub fn player_set_premium_ends_at(&mut self, cid: CreatureId, ends_at: u32) -> bool {
        let account_id = match self.creatures.get_mut(cid) {
            Some(CreatureKind::Player(p)) => {
                p.premium_ends_at = ends_at;
                p.account_id
            }
            _ => return false,
        };
        let db = self.db.clone();
        crate::persistence::db_writer::submit(async move {
            if let Err(e) =
                tfs_rust_db::update_premium_ends_at(&db, account_id as i32, ends_at).await
            {
                tracing::warn!(
                    account_id,
                    ends_at,
                    error = %e,
                    "failed to persist accounts.premium_ends_at"
                );
            }
        });
        true
    }

    /// Lua mutation seam for [`Self::player_set_premium_ends_at`].
    pub fn player_set_premium_ends_at_u64(&mut self, creature_id: u64, ends_at: u32) -> bool {
        let Some(cid) = self.resolve_creature_u64(creature_id) else {
            return false;
        };
        self.player_set_premium_ends_at(cid, ends_at)
    }

    pub fn player_capacity_u32(&self, cid: CreatureId) -> Option<u32> {
        let p = self.creatures.player(cid)?;
        let cannot = self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_CANNOT_PICKUP_ITEM);
        let infinite =
            self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_HAS_INFINITE_CAPACITY);
        Some(p.get_capacity_u32_with_flags(cannot, infinite))
    }

    pub fn player_free_capacity_u32(&self, cid: CreatureId) -> Option<u32> {
        let p = self.creatures.player(cid)?;
        let cannot = self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_CANNOT_PICKUP_ITEM);
        let infinite =
            self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_HAS_INFINITE_CAPACITY);
        Some(p.get_free_capacity_u32_with_flags(cannot, infinite))
    }

    /// Ensure all worn containers are registered before inventory scans.
    pub(crate) fn hydrate_player_equipment_containers(&mut self, cid: CreatureId) {
        let roots: Vec<ItemId> = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.equipment_slots.iter().flatten().copied().collect(),
            _ => return,
        };
        let mut registry = std::mem::take(&mut self.container_registry);
        for root in roots {
            if self
                .items
                .get(root)
                .is_some_and(|i| self.items_db.is_container(i.item_type))
            {
                self.ensure_container_registered_simple(&mut registry, root, cid);
            }
        }
        self.container_registry = registry;
    }
}
