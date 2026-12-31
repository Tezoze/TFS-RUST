//! Creature release, removal, logout, death, and relog TakeOver.
//!
//! - `Game::removeCreature`, `Game::ReleaseCreature`, `Game::cleanup` — `game.cpp`.
//! - `ProtocolGame::logout` — `protocolgame.cpp`.
//! - 772 `TConnection` login TakeOver — `connections.cc:224-253`; `TPlayer::TakeOver` —
//!   `crplayer.c:1352-1413`.

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::enums::{PlayerSex, SkullType};
use tfs_rust_common::{ConnId, Position};

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::return_value::ReturnValue;
use crate::tile::flags as tilestate;
use tfs_rust_common::PlayerGuid;

/// 772 `TCreature::LogoutPossible` result (`crmain.cc:417-431`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogoutPossible {
    Ok,
    Combat,
    NoLogoutField,
}

/// 772 player-corpse look text — `crmain.cc:253-264` (`Change(Corpse, TEXTSTRING, …)`).
/// Domain: TFS/TVP `Player::getCorpse` `setSpecialDescription` (`player.cpp:1943-1948`).
fn player_corpse_special_description(
    victim_name: &str,
    sex: PlayerSex,
    killer_name: Option<&str>,
) -> String {
    let pronoun = match sex {
        PlayerSex::Female => "She",
        PlayerSex::Male => "He",
    };
    match killer_name.filter(|n| !n.is_empty()) {
        Some(killer) => format!("You recognize {victim_name}. {pronoun} was killed by {killer}."),
        None => format!("You recognize {victim_name}."),
    }
}

impl GameWorld {
    /// TFS `Game::ReleaseCreature` — deferred until [`Self::cleanup`] (`src/game.cpp` ~4766).
    pub fn release_creature(&mut self, id: CreatureId) {
        self.creatures_pending_release.push(id);
    }

    /// TFS `Game::ReleaseItem` — deferred until [`Self::cleanup`] (`src/game.cpp` ~4771).
    pub fn release_item(&mut self, id: ItemId) {
        self.items_pending_release.push(id);
    }

    /// TFS `Game::cleanup` (`src/game.cpp` ~4752) — after `Creature::onWalk` (`src/game.cpp` ~3778).
    pub fn cleanup(&mut self) {
        let creatures = std::mem::take(&mut self.creatures_pending_release);
        for id in creatures {
            if self.creatures.contains_key(id) {
                self.remove_creature(id);
            }
        }
        let items = std::mem::take(&mut self.items_pending_release);
        for id in items {
            self.decay.cancel(id);
            let _ = self.items.remove(id);
        }
    }

    /// Session line in the server log.
    /// `config.lua` `showPlayerLogInConsole` (default true).
    pub(crate) fn console_player_session(&self, name: &str, logged_in: bool) {
        if !self
            .config
            .get_bool("showPlayerLogInConsole")
            .unwrap_or(true)
        {
            return;
        }
        // Through the logger, not `eprintln!`: a direct console write blocks the game
        // thread for as long as the console takes.
        let verb = if logged_in { "in" } else { "out" };
        tracing::info!(target: "session", "{name} has logged {verb}");
    }

    /// Remove creature from map index, player lookups, guild online.
    // C++ reference: `Game::removeCreature` — spectator disappear. Summons idle-despawn.
    pub fn remove_creature(&mut self, id: CreatureId) {
        if self.creatures.player(id).is_some() {
            self.player_destructor_teardown(id);
        }
        self.remove_creature_body(id);
    }

    /// `~TPlayer` tail (`crplayer.c:1115-1124`): requests, `LeaveAllChannels`, `LeaveParty`,
    /// `ClearPlayerkillingMarks`, then `DelInList` (VIP offline). Runs before `~TCreature`
    /// lays a death corpse and takes the body off the map; pair with `remove_creature_body`.
    pub(crate) fn player_destructor_teardown(&mut self, id: CreatureId) {
        self.request_player_deleted_772(id);
        self.chat.leave_all_channels(id);
        self.player_forced_leave_party(id);
        self.player_close_shop(id, true);
        self.clear_playerkilling_marks(id);
        self.broadcast_vip_status(id, false);
    }

    /// `~TCreature` body removal (`crmain.c:483` `DelOnMap` onward). Players must have run
    /// `player_destructor_teardown` first; `remove_creature` does both.
    pub(crate) fn remove_creature_body(&mut self, id: CreatureId) {
        // 772 `TMonster::~TMonster` decrements the master's counter (`crnonpl.cc:2129-2133`).
        if let Some(master) = self.creatures.get(id).and_then(|k| k.base().master) {
            self.note_summon_released(master);
        }
        // NPC-7: fire onDisappear before teardown when registered.
        let disappear_cb = match self.creatures.get(id) {
            Some(CreatureKind::Npc(n)) => {
                self.npcs_db.get(n.definition).and_then(|d| d.on_disappear)
            }
            _ => None,
        };
        if let Some(cb) = disappear_cb {
            crate::lua::scope::fire_npc_disappear(self, id, cb);
        }

        // `~TCreature` → `DelOnMap` → `Delete` runs `SeparationEvent` while the body is still on
        // the field, after a death corpse is laid, and only then announces that it is gone
        // (`operate.c:1157`): the clients count the body for what the closing door moves.
        if let Some(at) = self.creatures.get(id).map(|k| k.position()) {
            crate::doors::close_doors_on_removal(self, id, at);
        }

        let now_ms = self.now_ms();
        self.on_creature_removed_for_spawn(id, now_ms);

        // Summons despawn via their own IdleStimulus (`crnonpl.cc:2363-2415`), not a
        // remove cascade. Master gone → `StartLogout` / `Kill()` on the next idle.

        let pos = self.creatures.get(id).map(|k| k.position());
        let player_cleanup = self.creatures.get(id).and_then(|k| {
            if let CreatureKind::Player(pl) = k {
                let session_logout = pl.base.logging_out && !pl.base.is_dead;
                Some((
                    pl.base.name.clone(),
                    pl.guid,
                    pl.social.guild_id.is_some(),
                    session_logout,
                ))
            } else {
                None
            }
        });

        if let Some(p) = pos {
            // 772 `TNPC::CreatureMoveStimulus` with OBJECT_DELETED — prune queue / VANISH focus.
            self.npc_dispatch_creature_move(id, p, p, true);
            tracing::debug!(?id, at = ?p, "unregistering creature from map");
            self.map.unregister_creature_at(p, id);
        }
        // `Delete` skips `NotifyTrades` for a creature object (`operate.c:649`), announces
        // the body's removal, then `NotifyDelete` → `RejectTrade` tells only the partner
        // (`operate.c:1158-1163`, `cract.c:661`, `crplayer.c:1664-1676`).
        self.reject_trade(id);

        let player_cleanup_done = player_cleanup.is_some();
        crate::analytics::record_session(self, id, tfs_rust_db::analytics::SessionKind::Logout);
        if let Some((name, guid, in_guild, session_logout)) = player_cleanup {
            // 772 `TPlayer::SaveData` keeps the exhaust and mute timers (`crplayer.cc:574-580`).
            self.stash_relog_timers(id);
            if session_logout {
                self.console_player_session(&name, false);
            }
            self.player_by_name.remove(&name);
            self.player_by_guid.remove(&guid);
            let db = self.db.clone();
            crate::persistence::db_writer::submit(async move {
                if let Err(e) = tfs_rust_db::delete_player_online(&db, guid.get()).await {
                    tracing::warn!(error = %e, %guid, "players_online delete failed");
                }
            });
            if in_guild {
                self.guilds.unregister_online(id);
            }
        }

        let _ = self.container_registry.close_all_for_player(id);
        if player_cleanup_done {
            // Audit H3: the body's inventory and depot trees leave with it.
            self.release_player_item_trees(id);
        }

        self.questlog_toasted_round.remove(&id);
        self.sleep_until_damage.remove(&id);
        self.stop_event_walk(id);
        self.unindex_creature_wire(id);
        self.creatures.remove(id);
    }

    /// 772 `Master->SummonedCreatures += 1` — `crnonpl.cc:2022`.
    pub(crate) fn note_summon_bound(&mut self, master: CreatureId) {
        if let Some(k) = self.creatures.get_mut(master) {
            let count = &mut k.base_mut().summoned_creatures;
            *count = count.saturating_add(1);
        }
    }

    /// 772 `Master->SummonedCreatures -= 1` when still above 0 — `crnonpl.cc:2131`.
    pub(crate) fn note_summon_released(&mut self, master: CreatureId) {
        if let Some(k) = self.creatures.get_mut(master) {
            let count = &mut k.base_mut().summoned_creatures;
            if *count > 0 {
                *count -= 1;
            }
        }
    }

    /// 772 `TCreature::LogoutPossible` — `crmain.c:587-594`.
    ///
    /// On success, sets `LogoutAllowed = true` (sticky). Used by `CQuitGame` before
    /// `Logout`, and by `ProcessCreatures` to finalize `LoggingOut` bodies. The
    /// `GameEnding()` early return does not latch it.
    pub fn player_logout_possible(&mut self, cid: CreatureId) -> LogoutPossible {
        let verdict = self.logout_block(cid);
        if verdict == LogoutPossible::Ok
            && !self.game_ending()
            && let Some(k) = self.creatures.get_mut(cid)
        {
            k.base_mut().logout_allowed = true;
        }
        verdict
    }

    /// 772 `GameEnding()` (`shm.c:135-140`): `GAME_CLOSING` from the 5-minute warning or
    /// SIGTERM (`main.c:126-131`, `:276-279`) is `Closed` here; `GAME_ENDING` is `Shutdown`.
    pub(crate) fn game_ending(&self) -> bool {
        matches!(
            self.game_state,
            crate::game_state::GameState::Closed | crate::game_state::GameState::Shutdown
        )
    }

    /// `player_logout_possible` without latching `LogoutAllowed`: what the next
    /// `ProcessCreatures` would answer if nothing changes until then.
    pub(crate) fn logout_block(&self, cid: CreatureId) -> LogoutPossible {
        let Some(kind) = self.creatures.get(cid) else {
            return LogoutPossible::Ok;
        };
        // 772 `LogoutPossible`: `LogoutAllowed || GameEnding()`, then `IsDead`, are always
        // OK (`crmain.c:588-589`): a closing server lets combat-locked bodies leave.
        if kind.base().logout_allowed
            || self.game_ending()
            || kind.base().is_dead
            || kind.base().health <= 0
        {
            return LogoutPossible::Ok;
        }
        let CreatureKind::Player(p) = kind else {
            // Non-players: Force/`Death` set `logout_allowed` / `is_dead`; otherwise wait.
            return LogoutPossible::Combat;
        };
        let round_nr = self.clock.round_nr;
        let earliest = p.earliest_logout_round;
        let pos = p.base.position;
        if earliest > round_nr && !self.net_load.lag_detected(round_nr) {
            return LogoutPossible::Combat;
        }
        // NoLogout is an orthogonal tile flag — TFS `getZone()` never returns
        // `ZONE_NOLOGOUT`; OTBM sets `TILESTATE_NOLOGOUT` only (`iomap.cpp:270-280`).
        // 772: `IsNoLogoutField` (`map.cc`).
        if self
            .map
            .get_tile(pos)
            .is_some_and(|t| t.body().flags & tilestate::NOLOGOUT != 0)
        {
            return LogoutPossible::NoLogoutField;
        }
        LogoutPossible::Ok
    }

    /// TFS / 772 logout gates — returns `false` when logout is cancelled
    /// (no-logout tile, in-fight, or `onLogout` script). Caller then issues `PlayerDisconnect`.
    // C++ ref: 772 `TCreature::LogoutPossible` (`crmain.cc:417-431`) + `CQuitGame`
    // (`receiving.cc:88-98`); TFS `ProtocolGame::logout` (`protocolgame.cpp:336-372`).
    pub fn player_logout_allowed(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        forced: bool,
    ) -> bool {
        // Body already removed after death, or CONNECTION_DEAD — OK must still close TCP.
        // 772 `CommandAllowed` + `CQuitGame` after `TConnection::Die` (`receiving.cc:17-21`).
        if self.sessions.dead.contains(&conn_id) || self.creatures.get(cid).is_none() {
            return true;
        }

        let Some(player) = self.creatures.player(cid) else {
            return true;
        };

        // 772 `LogoutPossible`: dead always OK — skip Infight / combat / nologout gates
        // (`crmain.cc:417-418` `!IsDead` guard).
        if player.base.health <= 0 || player.base.is_dead {
            return true;
        }

        if !forced {
            // No rights exemption: `LogoutPossible` checks the no-logout field for everyone;
            // `NO_LOGOUT_BLOCK` only stops the combat lock being set (`crmain.cc:417-438`).
            // The combat lock is `EarliestLogoutRound` alone (the Infight icon mirrors it), so
            // `GameEnding()` and `LagDetected()` let a fighting player quit (`crmain.c:588-590`).
            match self.player_logout_possible(cid) {
                LogoutPossible::Ok => {}
                LogoutPossible::Combat => {
                    self.send_cancel_message(conn_id, ReturnValue::YouMayNotLogoutDuringAFight);
                    return false;
                }
                LogoutPossible::NoLogoutField => {
                    self.send_cancel_message(conn_id, ReturnValue::YouCannotLogoutHere);
                    return false;
                }
            }

            // Scripting event - onLogout
            // C++ ref: src/protocolgame.cpp:357 (`g_creatureEvents->playerLogout(player)`).
            if !crate::lua::lend::with_script_context(self, |events| events.on_logout(cid)) {
                return false;
            }
        }

        true
    }

    /// 772 `TCreature::StartLogout` — `crmain.cc:404-415`.
    ///
    /// Sets `LoggingOut`, optionally forces `LogoutAllowed`, and schedules
    /// `StopAttack(0)` or `StopAttack(60)` from `stop_fight`. Does **not** remove the
    /// creature — `ProcessCreatures` finalizes when `LogoutPossible` succeeds.
    pub(crate) fn creature_begin_logout(&mut self, cid: CreatureId, force: bool, stop_fight: bool) {
        let force_or_lag = force || self.net_load.lag_detected(self.clock.round_nr);
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().logging_out = true;
            if force_or_lag {
                k.base_mut().logout_allowed = true;
            }
        }
        self.creature_start_logout_stop_fight(cid, stop_fight);
    }

    /// 772 login TakeOver gate + attach — `connections.cc:231-252`, `crplayer.cc:721-775`.
    ///
    /// When `player_by_guid` already has a live body:
    /// - dead → `Err` (dying — login failed)
    /// - `LoggingOut && LogoutPossible == Ok` → `Err` (about to despawn)
    /// - else → cancel logout, `StopAttack(0)`, leave channels, close containers, detach
    ///   old conn mapping (caller closes that TCP **without** `StartLogout`), return
    ///   `Some((cid, old_conn))`
    ///
    /// `None` = no existing body — caller should spawn from DB.
    pub(crate) fn player_try_takeover_for_login(
        &mut self,
        guid: PlayerGuid,
        name: &str,
        operating_system: u16,
        otclient_v8: u16,
    ) -> Result<Option<(CreatureId, Option<ConnId>)>, tfs_rust_common::error::TfsRustError> {
        let Some(&cid) = self.player_by_guid.get(&guid) else {
            return Ok(None);
        };
        let Some(p) = self.creatures.player(cid) else {
            // Stale index — drop and allow a fresh spawn.
            self.player_by_guid.remove(&guid);
            if self.player_by_name.get(name).copied() == Some(cid) {
                self.player_by_name.remove(name);
            }
            return Ok(None);
        };

        if p.base.health <= 0 || p.base.is_dead {
            return Err(tfs_rust_common::error::TfsRustError::Database(format!(
                "player `{name}` is dying — login failed"
            )));
        }

        let logging_out = p.base.logging_out;
        if logging_out && self.player_logout_possible(cid) == LogoutPossible::Ok {
            // `connections.cc:238-241` — body is finalize-ready; reject until removed.
            return Err(tfs_rust_common::error::TfsRustError::Database(format!(
                "player `{name}` is logging out — login failed"
            )));
        }

        let old_conn = self.player_takeover(cid, operating_system, otclient_v8);
        Ok(Some((cid, old_conn)))
    }

    /// 772 `TPlayer::TakeOver` — `crplayer.c:1352-1413`.
    ///
    /// Clears `LoggingOut` / `LogoutAllowed`, stops attack, leaves channels, closes
    /// open containers. The party stays: only `~TPlayer` leaves it (`crplayer.c:1123`), and
    /// `SendFullScreen` gives the new client the party shields again. Detaches any prior
    /// connection mapping and returns that
    /// `ConnId` so the caller can close TCP without `StartLogout` (772 sets
    /// `OldConnection->CharacterID = 0` before `Logout`).
    pub(crate) fn player_takeover(
        &mut self,
        cid: CreatureId,
        operating_system: u16,
        otclient_v8: u16,
    ) -> Option<ConnId> {
        let old_conn = self.sessions.creature_to_conn.get(&cid).copied();
        if let Some(old) = old_conn {
            // `ClearConnection` — do not `StartLogout` (CharacterID already conceptually 0).
            self.request_clear_connection_772(cid);
            self.unregister_conn_mapping(old);
            self.forget_known_creatures_for_conn(old);
        }

        if let Some(p) = self.creatures.player_mut(cid) {
            p.base.logging_out = false;
            p.base.logout_allowed = false;
            p.operating_system = operating_system;
            p.otclient_v8 = otclient_v8;
        }

        // `Combat.StopAttack(0)` — TakeOver always clears dest (`crplayer.cc:757`).
        self.combat_stop_attack(cid, 0);
        self.chat.leave_all_channels(cid);
        let _ = self.container_registry.close_all_for_player(cid);
        self.cancel_trade_for_player(cid);
        self.player_close_shop(cid, false);

        tracing::info!(?cid, old_conn = ?old_conn.map(|c| c.0), "player takeover");
        old_conn
    }

    /// Finalize a `LoggingOut` player when `LogoutPossible` — `crmain.cc:1113-1124`.
    ///
    /// Returns `true` if the creature was removed.
    pub(crate) fn player_try_finalize_logout(&mut self, cid: CreatureId) -> bool {
        let logging_out = self
            .creatures
            .get(cid)
            .is_some_and(|k| matches!(k, CreatureKind::Player(_)) && k.base().logging_out);
        if !logging_out {
            return false;
        }
        if self.player_logout_possible(cid) != LogoutPossible::Ok {
            return false;
        }
        // Re-save: body may have taken damage / finished strikes while deferred.
        // Chained behind the disconnect save of the same character (audit H1).
        if let Ok(data) = self.build_player_save_data(cid) {
            self.queue_player_save(data, "deferred logout");
        }
        // `~TPlayer`: `SaveData`, then the poff for a live body, then `~TCreature`
        // takes it off the map (`crplayer.cc:231-245`, `crmain.cc:293-294`).
        self.broadcast_player_logout_poff(cid);
        self.remove_creature(cid);
        true
    }

    /// TFS `CONST_ME_POFF` / 772 `EFFECT_POFF` — logout puff (`protocolgame.cpp` logout).
    /// Not `CONST_ME_BLOCKHIT` (4); that is the gray spark, not the smoke poff.
    const MAGIC_EFFECT_POFF: u8 = 3;

    /// Spectator logout puff — TFS `addMagicEffect(..., CONST_ME_POFF)` when
    /// `displayEffect && health > 0 && !ghost`. Used by protocol logout and TCP disconnect.
    pub(crate) fn broadcast_player_logout_poff(&mut self, cid: CreatureId) {
        let Some(player) = self.creatures.player(cid) else {
            return;
        };
        if player.base.health <= 0 || player.ghost_mode {
            return;
        }
        let pos = player.base.position;
        self.broadcast_magic_effect(pos, Self::MAGIC_EFFECT_POFF);
    }

    /// TFS `ProtocolGame::logout` (`protocolgame.cpp:336-372`).
    /// Validates then removes the player; prefer game-loop `PlayerDisconnect` so TCP closes.
    // C++ ref: src/protocolgame.cpp:336-372
    pub fn player_logout(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        display_effect: bool,
        forced: bool,
    ) {
        if !self.player_logout_allowed(conn_id, cid, forced) {
            return;
        }

        let Some(_) = self.creatures.player(cid) else {
            return;
        };

        if display_effect {
            self.broadcast_player_logout_poff(cid);
        }

        // Intentional quit — `StopFight=true` (`receiving.cc:84,91`). Connection cleared by caller.
        self.creature_begin_logout(cid, forced, true);

        self.unregister_conn_mapping(conn_id);
        self.forget_known_creatures_for_conn(conn_id);

        // `LogoutPossible` already succeeded in `player_logout_allowed` → remove now.
        if self.player_logout_possible(cid) == LogoutPossible::Ok {
            self.remove_creature(cid);
        }
    }

    /// Mark + destructor in one call — tests and Lua helpers that need immediate remove.
    /// Combat lethal sites call [`Self::mark_dead`] only; `ProcessCreatures` finalizes.
    pub fn apply_creature_death(&mut self, victim: CreatureId) {
        if self.creatures.get(victim).is_none() {
            return;
        }
        if !self.creatures.get(victim).is_some_and(|k| k.base().is_dead) {
            self.mark_dead(victim);
        }
        self.finalize_creature_death(victim);
    }

    /// TFS / TVP `Player::death` prep for the next login (`player.cpp:2065`, `2157-2161`).
    ///
    /// Restores HP/mana and clears conditions for the death-save. Does **not** move
    /// `base.position` — TFS keeps the corpse tile for remove fan-out and stores temple
    /// separately as `loginPosition` (patched onto the save row after build).
    pub(crate) fn prepare_player_death_save(&mut self, victim: CreatureId) {
        let Some(p) = self.creatures.player_mut(victim) else {
            return;
        };
        // Black skull — TFS `player.cpp:2157-2161` (40 HP / 0 mana); else full vitals.
        if p.base.skull == SkullType::Black {
            p.base.health = 40.min(p.base.max_health.max(1));
            p.mana = 0;
        } else {
            p.base.health = p.base.max_health.max(1);
            p.mana = p.max_mana.max(0);
        }
        // Persistent combat/buff conditions must not survive death into the next login.
        p.base.active_conditions.clear();
        p.food_remaining = 0;
        p.item_regen_interval = 0;
    }

    /// Town temple used as TFS `loginPosition` after death (`Player::getTemplePosition`).
    pub(crate) fn player_temple_position(&self, victim: CreatureId) -> Option<Position> {
        let town_id = match self.creatures.get(victim) {
            Some(CreatureKind::Player(p)) => p.town_id,
            _ => return None,
        };
        self.map
            .towns
            .get(&(town_id as u32))
            .map(|t| t.temple_position)
    }

    /// Death loss fraction for skills and magic, folding quest blessings first.
    /// 772 `TPlayer::Death` works out `LossPercent` once, before any decrease.
    pub(crate) fn player_death_loss_fraction(&mut self, victim: CreatureId) -> Option<f64> {
        let profile = self.mechanics.profile;
        if matches!(
            profile.death_penalty_model,
            crate::formulas::DeathPenaltyModel::Flat
        ) && let Some(v) = self.creatures.player_mut(victim)
        {
            let storage = v.persist.as_ref().map(|b| b.storage.clone());
            if let Some(storage) = storage {
                v.blessings = crate::blessing::fold_quest_blessings(v.blessings, &storage);
            }
        }
        // `GetActivePromotion` (`crplayer.c`): a promotion counts only on a premium
        // account, the same test as the level loss.
        let promoted = self.player_active_promotion(victim);
        let v = self.creatures.player(victim)?;
        Some(
            crate::death::death_loss_fraction_for_profile(
                &profile,
                self.config.as_ref(),
                v.level,
                v.experience,
                v.blessings,
                promoted,
            )
            .clamp(0.0, 1.0),
        )
    }

    /// Death skill and magic loss in 7.72 order (`TPlayer::Death`, `crplayer.c`):
    /// `Skills[8]` sword, 10 axe, 9 club, 7 distance, 11 fist, 6 shielding, 1 magic,
    /// 13 fishing (the level, `Skills[0]`, comes after, in the caller). fusion32 used
    /// another order. Each `TSkillProbe::Decrease` (`crskill.c`) sends player data
    /// (magic) or skills only when that skill's level or progress moved.
    pub(crate) fn apply_player_death_skill_loss(&mut self, victim: CreatureId, fraction: f64) {
        use crate::player::combat::SkillNr;
        const BEFORE_MAGIC: [SkillNr; 6] = [
            SkillNr::Sword,
            SkillNr::Axe,
            SkillNr::Club,
            SkillNr::Distance,
            SkillNr::Fist,
            SkillNr::Shielding,
        ];
        for skill in BEFORE_MAGIC {
            self.apply_player_death_one_skill_loss(victim, skill, fraction);
        }
        self.apply_player_death_magic_loss(victim, fraction);
        self.apply_player_death_one_skill_loss(victim, SkillNr::Fishing, fraction);
    }

    fn apply_player_death_magic_loss(&mut self, victim: CreatureId, fraction: f64) {
        let profile = self.mechanics.profile;
        let moved = {
            let hooks = &self.mechanics.hooks;
            let Some(v) = self.creatures.player_mut(victim) else {
                return;
            };
            let before = (v.magic_level(), v.magic_percent(&profile, hooks));
            let lose =
                crate::death::death_loss_amount(v.magic_total_tries(&profile, hooks), fraction);
            let _ = v.magic_decrease(lose, &profile, hooks);
            before != (v.magic_level(), v.magic_percent(&profile, hooks))
        };
        if moved {
            self.send_player_stats(victim);
        }
    }

    fn apply_player_death_one_skill_loss(
        &mut self,
        victim: CreatureId,
        skill: crate::player::combat::SkillNr,
        fraction: f64,
    ) {
        let profile = self.mechanics.profile;
        let hooks = &self.mechanics.hooks;
        let Some(v) = self.creatures.player_mut(victim) else {
            return;
        };
        let before = (
            v.skill_level(skill),
            v.skill_percent(skill, &profile, hooks),
        );
        let lose =
            crate::death::death_loss_amount(v.skill_total_tries(skill, &profile, hooks), fraction);
        let _ = v.skill_decrease(skill, lose, &profile, hooks);
        let after = (
            v.skill_level(skill),
            v.skill_percent(skill, &profile, hooks),
        );
        if before != after {
            self.send_player_skills(victim);
        }
    }

    /// 772 `Damage` AoL scan **before** `Death()` (`crmain.cc:790-817`).
    ///
    /// Called from [`Self::mark_dead`] so the amulet is gone during the body linger,
    /// not at `~TCreature`. Sets `Player::amulet_of_loss_saved` for the destructor drop mode.
    /// Catalog id 3057 stands in for 772 `GetNewObjectType(77,12)` (old server id 2173).
    pub(crate) fn consume_amulet_of_loss_on_death(&mut self, victim: CreatureId) {
        const AMULET_OF_LOSS: ItemTypeId = ItemTypeId(3057);
        let keep_inventory =
            self.player_has_flag(victim, crate::player_flags::PLAYER_FLAG_KEEP_INVENTORY);
        let exact_lethal = match self.creatures.get(victim) {
            Some(CreatureKind::Player(p)) => p.exact_lethal_blow,
            _ => return,
        };
        if keep_inventory || !exact_lethal {
            return;
        }
        for slot in crate::inventory::PLAYER_INVENTORY_SLOT_FIRST
            ..=crate::inventory::PLAYER_INVENTORY_SLOT_LAST
        {
            let Some(iid) = self.get_player_inventory_item(victim, slot) else {
                continue;
            };
            let Some(item) = self.items.get(iid) else {
                continue;
            };
            if item.item_type != AMULET_OF_LOSS {
                continue;
            }
            let Some(it) = self.items_db.items.get(&item.item_type) else {
                continue;
            };
            if !crate::inventory::item_fits_equipment_slot(slot, it) {
                continue;
            }
            // `Delete(Obj, -1)`: empty slot, then the player data with the new capacity.
            self.unequip_decayed_item(victim, slot, iid);
            if let Some(p) = self.creatures.player_mut(victim) {
                p.amulet_of_loss_saved = true;
            }
            tracing::info!(?victim, slot, "player died with amulet of loss");
            break;
        }
    }

    /// PC-5 M7 — inventory drop onto dead-human corpse (`~TCreature`).
    ///
    /// `crmain.cc:267-281` drop logic: `LOSE_INVENTORY_ALL` drops everything,
    /// `LOSE_INVENTORY_SOME` drops containers always + 10% chance per slot.
    /// `crplayer.cc:292,296-300`: `LOSE_INVENTORY_ALL` when red skull
    /// (`PlayerkillerEnd != 0`); `LOSE_INVENTORY_NONE` under `KEEP_INVENTORY` right
    /// or after AoL consume in [`Self::consume_amulet_of_loss_on_death`].
    /// Corpse type by sex from the human race (`human.mon` `Corpses = 4240, 4247`,
    /// `crmain.cc:228-230`). Default player mode is SOME (`crplayer.cc:30`).
    /// Returns the corpse when it landed on the tile (the pack `onDeath` corpse argument).
    pub(crate) fn player_death_drop_inventory(&mut self, victim: CreatureId) -> Option<ItemId> {
        const DEAD_HUMAN_MALE: u16 = 4240;
        const DEAD_HUMAN_FEMALE: u16 = 4247;

        let last_hit = self.creatures.get(victim).and_then(|k| match k {
            CreatureKind::Player(p) => p.base.last_hit_by,
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        });
        // `Murderer` is `TCreature::Name`, which has the article for a monster.
        let killer_name = last_hit.and_then(|kid| self.creature_talk_name(kid));
        // Snapshot flags before borrowing the victim — `player_has_flag` also
        // reads `self.creatures`.
        let keep_inventory =
            self.player_has_flag(victim, crate::player_flags::PLAYER_FLAG_KEEP_INVENTORY);
        let (pos, aol_saved, playerkiller_end, victim_name, sex, reset) =
            match self.creatures.get(victim) {
                Some(CreatureKind::Player(p)) => (
                    p.base.position,
                    p.amulet_of_loss_saved,
                    p.playerkiller_end,
                    p.base.name.clone(),
                    p.sex,
                    // `~TPlayer` (`crplayer.cc:253-259`): a reset character drops everything.
                    crate::death::character_reset::character_reset_due(
                        self.mechanics.profile.death_reset_level,
                        p.vocation_id,
                        p.level,
                        p.base.max_health,
                    ),
                ),
                _ => return None,
            };

        // LoseInventory (`crplayer.c` `~TPlayer`, then `crmain.c` `~TCreature`): an amulet
        // of loss sets 0 in `Damage`; the reset and a red skull (PlayerkillerEnd != 0) set 2
        // over it; the KEEP_INVENTORY right sets 0 last. Otherwise 1 (some items).
        let lose_all = !keep_inventory && (reset || playerkiller_end != 0);
        let lose_none = keep_inventory || (aol_saved && !lose_all);

        // C++ `~TCreature` blood pool before corpse (`crmain.cc:216-226`).
        let blood = self.creature_blood_type(victim);
        self.create_death_blood_pool(pos, blood);

        let corpse_type = match sex {
            PlayerSex::Male => DEAD_HUMAN_MALE,
            PlayerSex::Female => DEAD_HUMAN_FEMALE,
        };
        let corpse_id = self.items.insert(crate::item::Item::new(corpse_type, 1));
        if let Some(item) = self.items.get_mut(corpse_id) {
            item.set_description(player_corpse_special_description(
                &victim_name,
                sex,
                killer_name.as_deref(),
            ));
        }
        self.hydrate_container_if_needed(corpse_id);
        // The corpse decays on its own type's duration, like a monster corpse.
        let (decay_deadline, decay_to) = crate::creature::item_decay_schedule(
            &self.items_db,
            ItemTypeId(corpse_type),
            self.now_ms(),
        );
        self.decay.schedule(corpse_id, decay_deadline, decay_to);
        let placed = self
            .internal_add_item_to_tile(pos, corpse_id, crate::cylinder::CylinderFlags::NO_LIMIT)
            .is_ok();
        if !placed {
            tracing::warn!(?pos, "player corpse could not be placed on tile");
        }

        // M7 — LOSE_INVENTORY_ALL drops everything; LOSE_INVENTORY_SOME uses 10% chance
        // + containers always (`crmain.cc:276-281`). KEEP_INVENTORY / AoL skip the drop
        // but still receive the 7.9+ bag below. 8.41: blessings lower both chances.
        let blessed_loss = self.take_death_item_loss(victim);
        if !lose_none {
            for slot in 1u8..=10u8 {
                let Some(iid) = self.get_player_inventory_item(victim, slot) else {
                    continue;
                };
                let drop = if lose_all {
                    true
                } else {
                    let is_container = self
                        .items
                        .get(iid)
                        .is_some_and(|i| self.items_db.is_container(i.item_type));
                    match blessed_loss {
                        Some((container, other)) => {
                            let chance = if is_container { container } else { other };
                            chance > 0 && self.parity_rand_mod(1000) < chance
                        }
                        None => is_container || self.parity_rand_mod(10) == 0,
                    }
                };
                if !drop {
                    continue;
                }
                if self
                    .internal_remove_item_from_inventory_slot(victim, slot, iid)
                    .is_ok()
                {
                    let _ = self.move_body_item_into_corpse(corpse_id, iid);
                    // `::Move(0, Item, Corpse, ...)` still notifies the dead player's connection:
                    // the emptied slot, then `NotifyTrades` cancels a trade offering this item
                    // (or its content), then the player data with the new weight
                    // (`crmain.c:476-478`, `operate.c:929-932`).
                    self.send_player_inventory_slot(victim, slot, None);
                    self.notify_trades(iid);
                    // `CloseContainer(Obj, true)`: moved by nobody (`CreatureID == 0`), a bag
                    // closes for everyone, even next to the corpse.
                    self.auto_close_all_containers_for_item(iid);
                    self.player_post_remove_notification(
                        victim,
                        iid,
                        slot,
                        crate::cylinder::CylinderLink::Owner,
                        crate::player_inventory_notifications::NotificationParent::Container(
                            corpse_id,
                        ),
                    );
                }
            }
        }

        // `Player::dropLoot` — `800src/player.cpp`. Client 7.9+ puts a bag in the
        // backpack slot when that slot is empty after the drop (including AoL / keep).
        self.grant_empty_backpack_bag(victim);
        placed.then_some(corpse_id)
    }

    fn grant_empty_backpack_bag(&mut self, victim: CreatureId) {
        const ITEM_BAG: ItemTypeId = ItemTypeId(2853); // `800src/const.h` `ITEM_BAG`
        const SLOT_BACKPACK: u8 = 3; // `CONST_SLOT_BACKPACK`
        if self.codec.version().raw() < 790 {
            return;
        }
        if self
            .get_player_inventory_item(victim, SLOT_BACKPACK)
            .is_some()
        {
            return;
        }
        if !self.items_db.items.contains_key(&ITEM_BAG) {
            return;
        }
        let iid = self.items.insert(crate::item::Item::new(ITEM_BAG, 1));
        if self
            .equip_item_to_inventory_slot(
                victim,
                SLOT_BACKPACK,
                iid,
                crate::player_inventory_notifications::NotificationParent::None,
            )
            .is_err()
        {
            self.items.remove(iid);
        }
    }
}

#[cfg(test)]
#[path = "lifecycle_session_tests.rs"]
mod session_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{
        ensure_walkable_tile, insert_player, insert_spectator_player, minimal_world, test_player,
    };
    use tfs_rust_common::Position;

    /// Place a non-container item in a player's inventory slot.
    fn place_item(
        world: &mut GameWorld,
        cid: CreatureId,
        slot: u8,
        item_type: ItemTypeId,
    ) -> ItemId {
        let iid = world.items.insert(crate::item::Item::new(item_type, 1));
        world
            .internal_add_item_to_inventory_slot(cid, slot, iid)
            .expect("place item");
        iid
    }

    /// M7 — red skull (PlayerkillerEnd != 0) → LOSE_INVENTORY_ALL: every slot drops.
    #[test]
    fn m7_red_skull_drops_all_inventory() {
        let mut world = minimal_world();
        let cid = insert_player(&mut world, {
            let mut p = test_player("RedSkull", Position::new(100, 100, 7));
            p.playerkiller_end = 1_000_000; // non-zero → red skull
            p.exact_lethal_blow = false; // no AoL scan
            p
        });
        let iid1 = place_item(&mut world, cid, 1, ItemTypeId(2148)); // gold
        let iid2 = place_item(&mut world, cid, 2, ItemTypeId(2148)); // gold
        let iid3 = place_item(&mut world, cid, 5, ItemTypeId(2148)); // gold

        world.player_death_drop_inventory(cid);

        // All three items should have been removed from inventory (parent changed to corpse).
        let still_in_inv = [iid1, iid2, iid3]
            .iter()
            .filter(|iid| {
                world.items.get(**iid).is_some_and(|i| {
                    matches!(i.parent, Some(crate::cylinder::Cylinder::Inventory { .. }))
                })
            })
            .count();
        assert_eq!(still_in_inv, 0, "red skull drops all inventory items");
    }

    /// M7 — KEEP_INVENTORY flag → LOSE_INVENTORY_NONE: no items drop.
    #[test]
    fn m7_keep_inventory_flag_drops_nothing() {
        let mut world = minimal_world();
        // Register a group with the keepinventory flag.
        let mut groups = std::collections::HashMap::new();
        let mut flags = std::collections::HashMap::new();
        flags.insert("keepinventory".to_string(), true);
        groups.insert(
            1u16,
            tfs_rust_content::groups::Group {
                id: 1,
                name: "test".into(),
                access: true,
                max_depot_items: 0,
                max_vip_entries: 0,
                flags,
            },
        );
        world.groups = std::sync::Arc::new(tfs_rust_content::groups::GroupDatabase { groups });

        let cid = insert_player(&mut world, {
            let mut p = test_player("Keeper", Position::new(100, 100, 7));
            p.group_id = 1;
            p.exact_lethal_blow = false;
            p
        });
        let iid1 = place_item(&mut world, cid, 1, ItemTypeId(2148));
        let iid2 = place_item(&mut world, cid, 5, ItemTypeId(2148));

        world.player_death_drop_inventory(cid);

        // Both items should still be in inventory.
        for iid in [iid1, iid2] {
            let in_inv = world.items.get(iid).is_some_and(|i| {
                matches!(i.parent, Some(crate::cylinder::Cylinder::Inventory { .. }))
            });
            assert!(in_inv, "KEEP_INVENTORY flag preserves item in inventory");
        }
    }

    /// M7 — default (no red skull, no KEEP_INVENTORY) → LOSE_INVENTORY_SOME:
    /// containers always drop, other slots 1/10 chance.
    #[test]
    fn m7_default_mode_is_some_creates_corpse() {
        let mut world = minimal_world();
        let cid = insert_player(&mut world, {
            let mut p = test_player("Normal", Position::new(100, 100, 7));
            p.playerkiller_end = 0;
            p.exact_lethal_blow = false;
            p
        });
        let _iid = place_item(&mut world, cid, 1, ItemTypeId(2148));

        world.player_death_drop_inventory(cid);

        // Corpse item 4240 should exist on the tile.
        let corpse = world
            .items
            .iter()
            .find(|(_, i)| i.item_type == ItemTypeId(4240))
            .map(|(_, i)| i);
        assert!(corpse.is_some(), "corpse 4240 always created on death");
        assert_eq!(
            corpse.map(|i| i.description()),
            Some("You recognize Normal."),
            "no murderer → recognize-only look text (`crmain.cc:255`)"
        );
    }

    #[test]
    fn pvp_corpse_sets_killed_by_description() {
        // 772 `crmain.cc:253-264` — `Murderer` from last-hit attacker name.
        let mut world = minimal_world();
        let killer = insert_player(&mut world, test_player("Bob", Position::new(101, 100, 7)));
        let victim = insert_player(&mut world, {
            let mut p = test_player("Alice", Position::new(100, 100, 7));
            p.base.last_hit_by = Some(killer);
            p
        });
        world.player_death_drop_inventory(victim);
        let desc = world.items.iter().find_map(|(_, i)| {
            (i.item_type == ItemTypeId(4240)).then(|| i.description().to_string())
        });
        assert_eq!(
            desc.as_deref(),
            Some("You recognize Alice. He was killed by Bob.")
        );
    }

    fn pkt_is_poff_at(pkt: &[u8], pos: Position) -> bool {
        pkt.len() >= 7
            && pkt[0] == 0x83
            && u16::from_le_bytes([pkt[1], pkt[2]]) == pos.x
            && u16::from_le_bytes([pkt[3], pkt[4]]) == pos.y
            && pkt[5] == pos.z
            && pkt[6] == 3
    }

    #[test]
    fn logout_broadcasts_poff_not_blockhit_to_spectators() {
        let mut world = minimal_world();
        let spectator_pos = Position::new(100, 100, 7);
        let leaver_pos = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, spectator_pos, ItemTypeId(100));
        ensure_walkable_tile(&mut world.map, leaver_pos, ItemTypeId(100));

        let spectator_conn = ConnId(1);
        let _spectator = insert_spectator_player(
            &mut world,
            spectator_conn,
            test_player("Watcher", spectator_pos),
        );
        let leaver =
            insert_spectator_player(&mut world, ConnId(2), test_player("Leaver", leaver_pos));

        world.sessions.outgoing.clear();
        world.broadcast_player_logout_poff(leaver);

        let pkts = world
            .sessions
            .outgoing
            .get(&spectator_conn)
            .expect("spectator must receive logout packets");
        assert!(
            pkts.iter().any(|p| pkt_is_poff_at(p, leaver_pos)),
            "logout must broadcast CONST_ME_POFF (3), not BLOCKHIT (4); packets={pkts:?}"
        );
        assert!(
            !pkts
                .iter()
                .any(|p| p.len() >= 7 && p[0] == 0x83 && p[6] == 4),
            "logout must not send CONST_ME_BLOCKHIT"
        );
    }

    #[test]
    fn login_place_sends_add_creature_to_spectators() {
        // 772 `LoginPossible` needs a BANK ground (`info.cc:822`).
        let mut world = crate::test_support::beat_driven_test_world();
        let spectator_pos = Position::new(100, 100, 7);
        let joiner_pos = Position::new(101, 100, 7);
        ensure_walkable_tile(
            &mut world.map,
            spectator_pos,
            crate::test_support::TEST_SYNTHETIC_GROUND_WP,
        );
        ensure_walkable_tile(
            &mut world.map,
            joiner_pos,
            crate::test_support::TEST_SYNTHETIC_GROUND_WP,
        );

        let spectator_conn = ConnId(1);
        let _spectator = insert_spectator_player(
            &mut world,
            spectator_conn,
            test_player("Watcher", spectator_pos),
        );
        let joiner = insert_player(&mut world, test_player("Joiner", joiner_pos));

        world.sessions.outgoing.clear();
        let placed = world
            .place_player_on_login(joiner, joiner_pos, 1)
            .expect("login place");
        assert_eq!(placed, joiner_pos);

        let pkts = world
            .sessions
            .outgoing
            .get(&spectator_conn)
            .expect("spectator must receive login appear");
        assert!(
            pkts.iter().any(|p| !p.is_empty() && p[0] == 0x6A),
            "login placeCreature must send AddCreature (0x6A) to nearby clients; packets={pkts:?}"
        );
        assert!(
            pkts.iter().any(|p| {
                p.len() >= 7
                    && p[0] == 0x83
                    && u16::from_le_bytes([p[1], p[2]]) == joiner_pos.x
                    && u16::from_le_bytes([p[3], p[4]]) == joiner_pos.y
                    && p[5] == joiner_pos.z
                    && p[6] == 11
            }),
            "login placeCreature must broadcast CONST_ME_TELEPORT (11); packets={pkts:?}"
        );
    }

    fn enable_death_bag(world: &mut GameWorld, version: tfs_rust_common::ProtocolVersion) {
        let mut db = (*world.items_db).clone();
        db.items.insert(
            ItemTypeId(2853),
            crate::test_support::bag_item_type(ItemTypeId(2853)),
        );
        world.items_db = std::sync::Arc::new(db);
        world.codec = tfs_rust_net::Codec::from_version(version).expect("codec");
    }

    /// Client 7.9+ `Player::dropLoot` fills an empty backpack slot with item 2853.
    #[test]
    fn death_from_790_puts_bag_in_empty_backpack_slot() {
        let mut world = minimal_world();
        enable_death_bag(&mut world, tfs_rust_common::ProtocolVersion::V800);
        let cid = insert_player(&mut world, {
            let mut p = test_player("Bag", Position::new(100, 100, 7));
            p.exact_lethal_blow = false;
            p
        });

        world.player_death_drop_inventory(cid);

        let iid = world
            .get_player_inventory_item(cid, 3)
            .expect("backpack bag");
        assert_eq!(world.items.get(iid).unwrap().item_type, ItemTypeId(2853));
    }

    #[test]
    fn death_on_772_does_not_grant_bag() {
        let mut world = minimal_world();
        enable_death_bag(&mut world, tfs_rust_common::ProtocolVersion::V772);
        let cid = insert_player(&mut world, {
            let mut p = test_player("NoBag", Position::new(100, 100, 7));
            p.exact_lethal_blow = false;
            p
        });

        world.player_death_drop_inventory(cid);

        assert!(world.get_player_inventory_item(cid, 3).is_none());
    }

    #[test]
    fn death_does_not_replace_a_kept_backpack() {
        let mut world = minimal_world();
        enable_death_bag(&mut world, tfs_rust_common::ProtocolVersion::V800);
        let mut groups = std::collections::HashMap::new();
        let mut flags = std::collections::HashMap::new();
        flags.insert("keepinventory".to_string(), true);
        groups.insert(
            1u16,
            tfs_rust_content::groups::Group {
                id: 1,
                name: "test".into(),
                access: true,
                max_depot_items: 0,
                max_vip_entries: 0,
                flags,
            },
        );
        world.groups = std::sync::Arc::new(tfs_rust_content::groups::GroupDatabase { groups });
        let cid = insert_player(&mut world, {
            let mut p = test_player("Keep", Position::new(100, 100, 7));
            p.group_id = 1;
            p.exact_lethal_blow = false;
            p
        });
        let backpack = place_item(&mut world, cid, 3, ItemTypeId(2853));

        world.player_death_drop_inventory(cid);

        assert_eq!(world.get_player_inventory_item(cid, 3), Some(backpack));
    }
}
