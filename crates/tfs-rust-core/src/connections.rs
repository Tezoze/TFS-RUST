//! 772 `ProcessConnections` — idle kick and round tracking.
//!
//! C++ reference: `connections.cc:21` `TConnection::Process`, `connections.cc:53` `ResetTimer`.

use tfs_rust_common::ConnId;
use tfs_rust_common::GamePacket;
use tfs_rust_net::outgoing::send_text_message;

use crate::game_world::GameWorld;
use crate::ids::CreatureId;

/// Keepalive stamp for a `CONNECTION_DEAD` session (`connections.cc:21-38`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct DeadConnState {
    pub last_command_round: u32,
    pub is_otclient: bool,
}

/// C++ `TALK_ADMIN_MESSAGE` (`enums.hh`).
const TALK_ADMIN_MESSAGE: u8 = 18;

/// Rounds without any command before proactive ping #1 — `connections.cc:24`.
const PING_ROUND_1: u32 = 30;
/// Rounds without any command before proactive ping #2 — `connections.cc:24`.
const PING_ROUND_2: u32 = 60;
/// Rounds without any command before dead-connection logout — `connections.cc:37`.
const COMMAND_TIMEOUT_ROUNDS: u32 = 90;

/// C++ `TConnection::Process` — `connections.cc:21-51`.
///
/// All timing is **round-counter based** (`RoundNr`), never wallclock:
/// - Ping at `LastCommand == 30 || == 60` (`connections.cc:24`).
/// - Idle warn at `LastAction == 900` (`connections.cc:29`).
/// - Idle kick at `LastAction >= 960` (`connections.cc:35`).
/// - Connection timeout logout at `LastCommand >= 90` (`connections.cc:37`).
impl GameWorld {
    /// C++ `TConnection::ResetTimer` — update command/action round stamps on incoming packets.
    pub(crate) fn player_reset_connection_rounds(
        &mut self,
        cid: CreatureId,
        counts_as_action: bool,
    ) {
        // Phase 4: 1098 defer deleted — both eras use 772 round tracking.
        let round = self.clock.round_nr;
        if let Some(p) = self.creatures.player_mut(cid) {
            p.last_command_round = round;
            if counts_as_action {
                p.last_action_round = round;
            }
        }
    }

    /// C++ `ProcessConnections` idle kick + round-based ping + connection timeout
    /// (`connections.cc:21-51`). Returns `(conn, stop_fight)` pairs to disconnect.
    ///
    /// Idle warn/kick rounds are config-driven via `kickIdlePlayerAfterMinutes`
    /// (`config.lua`): warning at `N*60` rounds, kick at `(N+1)*60` rounds. The proactive
    /// ping cadence (30/60) and the dead-connection timeout (round 90) are 772 engine
    /// constants. Idle kick → `Logout(..., StopFight=true)`; command timeout →
    /// `StopFight=false` (`connections.cc:35-38`).
    pub(crate) fn process_connections(&mut self) -> Vec<(ConnId, bool)> {
        // Phase 4: 1098 defer deleted — both eras use 772 ProcessConnections.
        let round = self.clock.round_nr;
        let idle_warn_rounds = self.settings.connection.idle_warn_rounds();
        let idle_kick_rounds = self.settings.connection.idle_kick_rounds();
        let mut kick: Vec<(ConnId, bool)> = Vec::new();

        // Due `CONNECTION_LOGOUT` sockets (`connections.cc:44-49`), including Shutdown.
        kick.extend(self.take_due_connection_logouts());

        // CONNECTION_LOGIN — `connections.cc:40-43`. `GameRunning` includes
        // GAME_CLOSING, so Closed keeps the socket. Disconnect only when the
        // process is no longer running (Shutdown) or the socket is already dead.
        if self.game_state == crate::game_state::GameState::Shutdown {
            for conn_id in self.sessions.login_pending.drain() {
                kick.push((conn_id, false));
            }
        }
        if self.game_state == crate::game_state::GameState::Shutdown {
            for conn_id in self.sessions.dead_state.keys().copied() {
                kick.push((conn_id, false));
            }
        }

        let online: Vec<(ConnId, CreatureId)> = self
            .sessions
            .conn_to_creature
            .iter()
            .map(|(&conn, &cid)| (conn, cid))
            .collect();

        // CONNECTION_DEAD sessions stay in `conn_to_creature` until the body is
        // removed (`Die()` at `TPlayer::Death`, destructor later). Skip them here —
        // idle warn/kick is GAME-only; ping/90-round kick is the dead arm below
        // (`connections.cc:21-38`).
        for (conn_id, cid) in online {
            if self.sessions.dead.contains(&conn_id) {
                continue;
            }
            let (last_command, last_action) = {
                let Some(p) = self.creatures.player(cid) else {
                    continue;
                };
                (
                    round.saturating_sub(p.last_command_round),
                    round.saturating_sub(p.last_action_round),
                )
            };
            // 772 `NO_LOGOUT_BLOCK` — skip idle warn+kick only (`connections.cc:29-36`).
            let idle_exempt =
                self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_NOT_GAIN_IN_FIGHT);

            // C++ `LastCommand == 30 || LastCommand == 60` → `SendPing` (`connections.cc:24`).
            // Opcode via codec: official 772 is 0x1E, not 0x1D (`protocolgame.cpp:1516`).
            let should_ping = last_command == PING_ROUND_1 || last_command == PING_ROUND_2;
            if should_ping {
                self.enqueue_periodic_ping(conn_id, cid);
            }

            // The lab's clients never answer pings, so its connections run only the idle
            // arms (the oracle's `ParityProcessConnections` does the same).
            let lab = crate::parity_trace::lab_active();
            if !idle_exempt && last_action == idle_warn_rounds {
                let msg = format!(
                    "You have been idle for {} minutes. You will be disconnected in one minute if you are still idle then.",
                    self.settings.connection.kick_idle_after_minutes
                );
                self.enqueue_outgoing(
                    conn_id,
                    send_text_message(TALK_ADMIN_MESSAGE, &msg).into_bytes(),
                );
            }
            if !idle_exempt && last_action >= idle_kick_rounds {
                // `Logout(0, true)` — StopFight now; TCP waits for the next Process
                // (`connections.cc:35-36`, logout branch is not this call).
                self.schedule_connection_logout(conn_id, 0, true, false);
            } else if !lab && last_command >= COMMAND_TIMEOUT_ROUNDS {
                // `Logout(0, false)` — keep fighting on map (`connections.cc:37-38`).
                self.schedule_connection_logout(conn_id, 0, false, false);
            }
        }

        // CONNECTION_DEAD — ping / 90-round kick, no idle-action arm (`connections.cc:21-38`).
        // Shutdown already queued every dead conn above; Closed still InGame().
        if self.game_state != crate::game_state::GameState::Shutdown {
            let dead: Vec<(ConnId, DeadConnState)> = self
                .sessions
                .dead_state
                .iter()
                .map(|(&conn, &state)| (conn, state))
                .collect();
            for (conn_id, state) in dead {
                let last_command = round.saturating_sub(state.last_command_round);
                if last_command == PING_ROUND_1 || last_command == PING_ROUND_2 {
                    self.enqueue_conn_ping(conn_id, state.is_otclient);
                }
                if last_command >= COMMAND_TIMEOUT_ROUNDS {
                    self.schedule_connection_logout(conn_id, 0, false, false);
                }
            }
        }

        kick
    }

    /// Current `(brightness, color)` for `0x82` — `GetAmbiente` plus `setWorldLight` override.
    pub(crate) fn current_world_light(&self) -> (u8, u8) {
        if let Some((level, color)) = self.world_light_override {
            return (level, color);
        }
        if !self.config.default_world_light().unwrap_or(true) {
            // TFS default day light when automatic world light is disabled.
            return (0xFA, 0xD7);
        }
        let wt = crate::world::light::world_time_from_local_clock();
        crate::world::light::ambient_from_world_time(wt)
    }

    /// C++ `SendAmbiente` on brightness change (`main.cc:361-372`).
    pub(crate) fn tick_ambient_light(&mut self) {
        let (brightness, color) = self.current_world_light();
        if i16::from(brightness) == self.last_ambiente_brightness {
            return;
        }
        self.last_ambiente_brightness = i16::from(brightness);
        let packet =
            tfs_rust_net::outgoing_extra::send_world_light(brightness, color, false).into_bytes();
        for conn_id in self.ambiente_recipient_conns() {
            self.enqueue_outgoing(conn_id, packet.clone());
        }
    }

    /// TFS `setWorldLight(level, color)` — `gameserver/src/luascript.cpp:3132-3145`.
    pub(crate) fn set_world_light(&mut self, level: u8, color: u8) -> bool {
        if self.config.default_world_light().unwrap_or(true) {
            return false;
        }
        self.world_light_override = Some((level, color));
        self.last_ambiente_brightness = i16::from(level);
        let packet =
            tfs_rust_net::outgoing_extra::send_world_light(level, color, false).into_bytes();
        for conn_id in self.ambiente_recipient_conns() {
            self.enqueue_outgoing(conn_id, packet.clone());
        }
        true
    }

    /// Every connection once: 7.72 sends `SendAmbiente` once per connection, and a dead
    /// player's connection can sit in both maps until its creature is gone.
    fn ambiente_recipient_conns(&self) -> Vec<ConnId> {
        let mut conns: Vec<ConnId> = self.sessions.conn_to_creature.keys().copied().collect();
        for conn in self.sessions.dead_state.keys() {
            if !self.sessions.conn_to_creature.contains_key(conn) {
                conns.push(*conn);
            }
        }
        conns
    }

    /// Who hears a message for everybody (`BroadcastMessage`): also a player who is dead or
    /// logged out while the connection is still open (`IsOnline`).
    pub(crate) fn broadcast_recipient_conns(&self) -> Vec<ConnId> {
        let mut conns = self.ambiente_recipient_conns();
        for conn in self.sessions.logout_at_round.keys() {
            if !self.sessions.conn_to_creature.contains_key(conn)
                && !self.sessions.dead_state.contains_key(conn)
            {
                conns.push(*conn);
            }
        }
        conns
    }
}

/// Whether a client packet counts as player action for idle kick.
///
/// Mirrors `TConnection::ResetTimer` (`tibia-game-master/src/connections.cc:53-63`): the five
/// 772 opcodes that refresh `TimeStamp` but **not** `TimeStampAction` are
/// `CL_CMD_PING` (0x1E → `Ping`), `CL_CMD_GO_STOP` (0x69 → `StopAutoWalk`),
/// `CL_CMD_CANCEL` (0xBE → `CancelAttackAndFollow`), `CL_CMD_REFRESH_FIELD` (0xC9 → `UpdateTile`
/// in the shared decoder; the 772 "browse field" request) and `CL_CMD_REFRESH_CONTAINER`
/// (0xCA → `UpdateContainer`).
///
/// `Turn` (0x6F–0x72) is **not** in the C++ exemption list and therefore does count as an action —
/// turning to dodge the idle kick is not 772-faithful.
///
/// `PingBack` (0x1D) is not a 772 opcode. Clients that measure their ping send it by themselves
/// (OTClient, Patella-Plus), so it must not keep an idle player online.
pub(crate) fn packet_counts_as_action(packet: &GamePacket) -> bool {
    !matches!(
        packet,
        GamePacket::Ping
            | GamePacket::PingBack
            | GamePacket::StopAutoWalk
            | GamePacket::CancelAttackAndFollow
            | GamePacket::UpdateTile { .. }
            | GamePacket::UpdateContainer { .. }
            | GamePacket::NotUsed { .. }
    )
}

#[cfg(test)]
#[path = "connections_tests.rs"]
mod tests;
