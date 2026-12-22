//! PC-4 — Fight/chase/secure mode setters + PVP gating.
//!
//! C++ reference (mechanics, `tibia-game-master/src/`):
//! - `TCombat::SetAttackMode` — `crcombat.cc:325-337` (change → `DelayAttack(2000)`).
//! - `TCombat::SetChaseMode` — `crcombat.cc:339-346` (NONE/CLOSE only).
//! - `TCombat::SetSecureMode` — `crcombat.cc:348-355` (DISABLED/ENABLED only).
//! - `TCreature::BlockLogout` — `crmain.cc:433-453` (sets `EarliestLogoutRound` +
//!   `EarliestProtectionZoneRound`).
//! - `TPlayer::AttackStimulus` / `DamageStimulus` — `crplayer.cc:382-410`
//!   (`BlockLogout(60, false)` on being targeted or taking `Damage()`, including
//!   field collision with `Attacker == NULL`).
//! - `TCombat::SetAttackDest` !Follow arm — `crcombat.cc:432-437` (AttackStimulus + Master BlockLogout).
//! - Secure-mode gate — `crcombat.cc:374-381` (`SetAttackDest` `!Follow`) + `:563-568` (`Attack`).
//!
//! Skull marks (`IsAttackJustified`, `RecordAttack`, …) live in [`super::skulls`].
//! `RecordMurder` / assigning `PlayerkillerEnd` remain P2.

use tfs_rust_common::WorldType;

use crate::combat::math::FightMode;
use crate::creature::{ChaseMode, CreatureKind};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player_flags::{
    PLAYER_FLAG_CANNOT_ATTACK_MONSTER, PLAYER_FLAG_CANNOT_ATTACK_PLAYER,
    PLAYER_FLAG_CANNOT_BE_ATTACKED, PLAYER_FLAG_CANNOT_USE_COMBAT, has_player_flag,
};

impl GameWorld {
    /// 772 `0xA7` `FIGHT_MODES` packet body — `SetAttackMode` + `SetChaseMode` + `SetSecureMode`
    /// (`crcombat.cc:325-355`, `receiving.cc` `FIGHT_MODES`).
    ///
    /// - `SetAttackMode`: validates `OFFENSIVE`/`BALANCED`/`DEFENSIVE`; on change, calls
    ///   `DelayAttack(2000)` before writing `AttackMode` (`crcombat.cc:333-336`).
    /// - `SetChaseMode`: validates `NONE`/`CLOSE`; writes `ChaseMode` (`crcombat.cc:339-345`).
    ///   Does **not** override `Close` forced by an active follow (`Following ⇒ CLOSE`).
    /// - `SetSecureMode`: validates `DISABLED`/`ENABLED`; writes `SecureMode`
    ///   (`crcombat.cc:348-354`).
    /// - Any invalid byte drops the whole packet (`CSetTactics`, `receiving.cc:1105-1126`).
    pub(crate) fn player_set_fight_modes(
        &mut self,
        cid: CreatureId,
        raw_fight_mode: u8,
        raw_chase_mode: u8,
        raw_secure_mode: u8,
    ) {
        // 772 `CSetTactics` (`receiving.cc:1105-1126`) checks all three bytes first and
        // drops the whole packet if any is out of range: nothing changes.
        let chase = match raw_chase_mode {
            0 => ChaseMode::None,
            1 => ChaseMode::Close,
            _ => return,
        };
        let secure = match raw_secure_mode {
            0 => false,
            1 => true,
            _ => return,
        };
        if !(1..=3).contains(&raw_fight_mode) {
            tracing::debug!(
                ?cid,
                raw_fight_mode,
                "CSetTactics: invalid attack mode; ignored"
            );
            return;
        }
        let server_ms = self.clock.server_ms;

        // `SetAttackMode` — `crcombat.cc:325-337`.
        let new_attack_mode = FightMode::from_wire(raw_fight_mode);
        let attack_mode_changed = self.creatures.get(cid).is_some_and(|k| match k {
            CreatureKind::Player(p) => p.attack_mode != new_attack_mode,
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => false,
        });
        if attack_mode_changed {
            // `DelayAttack(2000)` before writing the new mode (`crcombat.cc:334`).
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().delay_attack_ms(server_ms, 2000);
            }
        }

        if let Some(p) = self.creatures.player_mut(cid) {
            p.attack_mode = new_attack_mode;
            // Do not override `Close` forced by an active follow (`Following ⇒ CLOSE`).
            if p.base.follow_target.is_none() {
                p.base.chase_mode = chase;
            }
            p.secure_mode = secure;
        }
    }

    /// Ordinary combat / aggressive-spell logout block — delay from `config.lua` `pzLocked`.
    ///
    /// 772 callers hardcode `BlockLogout(60, …)`; we map `pzLocked` ms → rounds
    /// ([`PvpConfig::pz_locked_rounds`](crate::config::PvpConfig::pz_locked_rounds)).
    pub(crate) fn player_block_logout_infight(&mut self, cid: CreatureId, block_pz: bool) {
        let delay = self.settings.pvp.pz_locked_rounds();
        self.player_block_logout(cid, delay, block_pz);
    }

    /// 772 `TPlayer::AttackStimulus` / `DamageStimulus` — `crplayer.cc:382-410`.
    ///
    /// `SetAttackDest(!Follow)` on the **target** (`crcombat.cc:433`), and `Damage()`
    /// including field collision with `Attacker == NULL`. No-op for non-players / dead.
    pub(crate) fn player_attack_stimulus(&mut self, cid: CreatureId) {
        let alive_player = self
            .creatures
            .get(cid)
            .is_some_and(|k| matches!(k, CreatureKind::Player(_)) && k.base().health > 0);
        if alive_player {
            self.player_block_logout_infight(cid, false);
        }
    }

    /// 772 `TCombat::SetAttackDest` success arm for `!Follow` — `crcombat.cc:432-437`.
    ///
    /// Call only when `AttackDest` actually changes (C++ early-outs on same dest+follow).
    /// `Target->AttackStimulus` then `Master->BlockLogout(60, Target->Type == PLAYER)`.
    pub(crate) fn combat_on_attack_dest_changed(&mut self, master: CreatureId, target: CreatureId) {
        self.player_attack_stimulus(target);
        // 8.5: no protection-zone block for self-defence or a party member (`pvp_rules.rs`).
        let block_pz = self.attack_blocks_pz(master, target);
        self.player_block_logout_infight(master, block_pz);
    }

    /// Unjustified PvP / white-skull logout block — delay from `config.lua` `whiteSkullTime`.
    ///
    /// 772 `BlockLogout(900, true)` on player kill (`crmain.cc:823`); TFS extends
    /// `CONDITION_INFIGHT` by `WHITE_SKULL_TIME * 1000` (`player.cpp:3671-3673`).
    /// `block_pz` is false only for the 8.5 self-defence kill (`pvp_rules.rs`).
    pub(crate) fn player_block_logout_white_skull(&mut self, cid: CreatureId, block_pz: bool) {
        let delay = self.settings.pvp.white_skull_rounds();
        self.player_block_logout(cid, delay, block_pz);
    }

    /// 772 `TCreature::BlockLogout` — `crmain.cc:433-453` + `CheckState` (`crplayer.cc:1246`).
    ///
    /// Sets `EarliestLogoutRound = max(., RoundNr + Delay)` and, when `block_pz` is true (or
    /// the player already has a pending PZ block), `EarliestProtectionZoneRound = max(.,
    /// RoundNr + Delay)`. In `NON_PVP` worlds, `block_pz` is cleared (`crmain.cc:434-436`).
    /// Also refreshes TFS-domain `CONDITION_INFIGHT` (scripts / `ICON_SWORDS`) and sends icons
    /// (`CheckState` / `Player::sendIcons`).
    /// Skipped for non-players and for `PlayerFlag_NotGainInFight` / 772 `NO_LOGOUT_BLOCK`
    /// (`crmain.cc:438`, TFS `Player::addInFightTicks` — `player.cpp:2246`).
    pub(crate) fn player_block_logout(
        &mut self,
        cid: CreatureId,
        delay_rounds: u32,
        block_pz: bool,
    ) {
        if self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_NOT_GAIN_IN_FIGHT) {
            return;
        }
        let world_type = self.settings.pvp.world_type;
        let round_nr = self.clock.round_nr;
        // `NON_PVP` clears `BlockProtectionZone` (`crmain.cc:434-436`).
        let block_pz = block_pz && world_type != WorldType::NoPvp;
        // Capture before `get_mut` — failsafe uses Connection==NULL (`crmain.cc:444-448`).
        let has_conn = self.conn_for_creature(cid).is_some();

        let Some(p) = self.creatures.player_mut(cid) else {
            return;
        };

        // `EarliestProtectionZoneRound` — only extended when `block_pz` or already pending
        // (`crmain.cc:439-443`).
        let in_pz_branch = block_pz || p.earliest_protection_zone_round > round_nr;
        if in_pz_branch {
            let earliest = round_nr.saturating_add(delay_rounds);
            if p.earliest_protection_zone_round < earliest {
                p.earliest_protection_zone_round = earliest;
            }
        } else if !has_conn {
            // Disconnected failsafe — do not extend `EarliestLogoutRound`.
            return;
        }

        // `EarliestLogoutRound` — always extended when not caught by the failsafe above.
        let earliest = round_nr.saturating_add(delay_rounds);
        if p.earliest_logout_round < earliest {
            p.earliest_logout_round = earliest;
        }

        let remaining = p.earliest_logout_round.saturating_sub(round_nr);
        if remaining == 0 {
            return;
        }

        // TFS `addInFightTicks` domain — `CONDITION_INFIGHT` for scripts + swords icon.
        // Duration tracks the pending logout round (same clock as 772 `EarliestLogoutRound`).
        let remaining_i32 = remaining.min(i32::MAX as u32) as i32;
        let ticks_ms = remaining_i32.saturating_mul(1000);
        let cond = crate::condition::ActiveCondition {
            id: 0,
            sub_id: 0,
            ctype: tfs_rust_common::enums::ConditionType::Infight,
            data: crate::condition::ConditionData::Generic { ticks: ticks_ms },
            timer_rounds_left: Some(remaining_i32),
            skill_count: 0,
            skill_max_count: 0,
            non_lethal: false,
            full_player_damage: false,
        };
        crate::combat::apply_condition(&mut self.creatures, cid, cond);
        self.on_condition_started(cid, tfs_rust_common::enums::ConditionType::Infight);
    }

    /// Secure-mode PVP gate — `crcombat.cc:374-381` (`SetAttackDest` `!Follow`) + `:563-568`
    /// (`Attack`). Returns `true` when the attack is blocked by secure mode.
    ///
    /// Fires when: attacker is a player, target is a player, `SecureMode == ENABLED`,
    /// `WorldType == Pvp`, and `!IsAttackJustified(target)`. In `PvpEnforced` / `NoPvp` worlds,
    /// secure mode does not gate (the `WorldType == NORMAL` check in C++ maps to `== Pvp`).
    pub(crate) fn player_secure_mode_blocks_attack(
        &self,
        attacker: CreatureId,
        target: CreatureId,
    ) -> bool {
        if self.settings.pvp.world_type != WorldType::Pvp {
            return false;
        }
        let (attacker_secure, both_players) =
            match (self.creatures.get(attacker), self.creatures.get(target)) {
                (Some(CreatureKind::Player(a)), Some(CreatureKind::Player(_))) => {
                    (a.secure_mode, true)
                }
                _ => return false,
            };
        both_players && attacker_secure && !self.player_is_attack_justified(attacker, target)
    }

    /// `CheckRight(NO_ATTACK)` equivalent — `crcombat.cc:391-394,589-593`. Returns `true` when
    /// the player has the `CannotUseCombat` group flag (772 `NO_ATTACK` right), blocking all
    /// attack actions. Non-players are never blocked.
    pub(crate) fn player_attack_blocked_by_right(&self, cid: CreatureId) -> bool {
        let flags = self.player_group_flags(cid);
        has_player_flag(flags, PLAYER_FLAG_CANNOT_USE_COMBAT)
    }

    /// TFS `PlayerFlag_CannotAttackPlayer` — GM/God groups must not PvP.
    pub(crate) fn player_cannot_attack_player(&self, cid: CreatureId) -> bool {
        has_player_flag(
            self.player_group_flags(cid),
            PLAYER_FLAG_CANNOT_ATTACK_PLAYER,
        )
    }

    /// TFS `PlayerFlag_CannotAttackMonster`.
    pub(crate) fn player_cannot_attack_monster(&self, cid: CreatureId) -> bool {
        has_player_flag(
            self.player_group_flags(cid),
            PLAYER_FLAG_CANNOT_ATTACK_MONSTER,
        )
    }

    /// Group-flag PvP / PvE attack deny — TFS `Combat::canDoCombat` flag arms
    /// (`PlayerFlag_CannotAttackPlayer` / `CannotAttackMonster`).
    pub(crate) fn player_group_blocks_attack_on(
        &self,
        attacker: CreatureId,
        target: CreatureId,
    ) -> bool {
        match self.creatures.get(target) {
            Some(CreatureKind::Player(_)) => self.player_cannot_attack_player(attacker),
            Some(CreatureKind::Monster(_)) => self.player_cannot_attack_monster(attacker),
            _ => false,
        }
    }

    /// M1 — `CheckRight(target, INVULNERABLE)` equivalent — `crmain.cc:536-538`. Returns `true`
    /// when the target player has the `CannotBeAttacked` group flag (772 `INVULNERABLE` right),
    /// which zeroes incoming damage. Non-players are never invulnerable via this check
    /// (monsters use race-data immunities, handled separately in `combat_execute_with_stimulus`).
    pub(crate) fn player_is_invulnerable(&self, target: CreatureId) -> bool {
        let flags = self.player_group_flags(target);
        has_player_flag(flags, PLAYER_FLAG_CANNOT_BE_ATTACKED)
    }
}

#[cfg(test)]
#[path = "fight_mode_tests.rs"]
mod tests;
