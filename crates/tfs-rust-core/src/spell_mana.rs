//! The spending half of 7.72 `CheckMana` (`magic.cc:731-774`).
//!
//! `Mana->Change` and `Soul->Change` each send player data (`TSkillMana::Set`,
//! `TSkillSoulpoints::Set`); the magic level's `Increase` sends it again only when
//! the level or its percent moved.

use crate::config::ConfigManager;
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player::flags::{PLAYER_FLAG_HAS_INFINITE_MANA, PLAYER_FLAG_HAS_INFINITE_SOUL};

impl GameWorld {
    /// Take `mana` and `soul` from player `cid` and train magic level on the mana,
    /// sending what 7.72 sends. The caller has checked that the player can pay.
    pub(crate) fn spell_spend_mana(&mut self, cid: CreatureId, mana: u32, soul: u32) {
        let infinite_mana = self.player_has_flag(cid, PLAYER_FLAG_HAS_INFINITE_MANA);
        let infinite_soul = self.player_has_flag(cid, PLAYER_FLAG_HAS_INFINITE_SOUL);
        if !infinite_mana {
            if let Some(CreatureKind::Player(p)) = self.creatures.get_mut(cid) {
                p.mana -= mana as i32;
            }
            self.send_player_stats(cid);
        }
        if !infinite_soul {
            if let Some(CreatureKind::Player(p)) = self.creatures.get_mut(cid) {
                p.economy.soul -= soul as i32;
            }
            self.send_player_stats(cid);
        }
        let mana_for_tries = if infinite_mana { 0 } else { mana };
        if mana_for_tries == 0 {
            return;
        }
        let magic_tries = ConfigManager::scale_tries(
            u64::from(mana_for_tries),
            self.config.rate_magic().unwrap_or(1.0),
        );
        let profile = self.mechanics.profile;
        let (levels_gained, percent_moved, new_maglevel) = {
            let hooks = &self.mechanics.hooks;
            match self.creatures.get_mut(cid) {
                Some(CreatureKind::Player(p)) => {
                    let before = p.magic_percent(&profile, hooks);
                    let gained = p.magic_increase(magic_tries, &profile, hooks);
                    let moved = p.magic_percent(&profile, hooks) != before;
                    (gained, moved, p.skills.maglevel)
                }
                _ => (0, false, 0),
            }
        };
        if levels_gained > 0 || percent_moved {
            self.notify_magic_tries_gained(cid, levels_gained, new_maglevel);
        }
    }

    /// Whether player `cid` can pay `mana` and `soul` (`CheckMana` throws
    /// `NOTENOUGHMANA` / `NOTENOUGHSOULPOINTS` otherwise).
    pub(crate) fn spell_can_pay(&self, cid: CreatureId, mana: u32, soul: u32) -> bool {
        let Some(CreatureKind::Player(p)) = self.creatures.get(cid) else {
            return false;
        };
        let mana_ok =
            self.player_has_flag(cid, PLAYER_FLAG_HAS_INFINITE_MANA) || p.mana >= mana as i32;
        let soul_ok = self.player_has_flag(cid, PLAYER_FLAG_HAS_INFINITE_SOUL)
            || p.economy.soul >= soul as i32;
        mana_ok && soul_ok
    }
}
