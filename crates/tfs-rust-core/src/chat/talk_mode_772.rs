//! 7.72 `CTalk` (`receiving.c`): the talk mode checks that run before `Talk`.
//!
//! - Only the client talk modes are accepted (say, whisper, yell, private message,
//!   channel call, the gamemaster request/answer modes, the gamemaster and anonymous
//!   broadcast, channel call and message modes); any other mode drops the packet.
//! - A private-style mode without an addressee, or a line with no text, is dropped.
//! - A privileged mode without its right falls back: gamemaster answer, gamemaster
//!   message and anonymous message to a private message, gamemaster and anonymous
//!   channel calls to a channel call, gamemaster and anonymous broadcasts to a say.
//!   The 7.72 rights map to TFS Rust flags: `GAMEMASTER_BROADCAST` and
//!   `ANONYMOUS_BROADCAST` to `CanBroadcast` (broadcasts) or `CanTalkRedPrivate` /
//!   `CanTalkRedChannel` (messages, channel calls), `READ_GAMEMASTER_CHANNEL` to access.
//! - Level 1 players may not yell or speak into channels.

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player::flags::{
    PLAYER_FLAG_CAN_BROADCAST, PLAYER_FLAG_CAN_TALK_RED_CHANNEL, PLAYER_FLAG_CAN_TALK_RED_PRIVATE,
};

const TALK_SAY: u8 = 1;
const TALK_WHISPER: u8 = 2;
const TALK_YELL: u8 = 3;
const TALK_PRIVATE_MESSAGE: u8 = 4;
const TALK_CHANNEL_CALL: u8 = 5;
const TALK_GAMEMASTER_REQUEST: u8 = 6;
const TALK_GAMEMASTER_ANSWER: u8 = 7;
const TALK_PLAYER_ANSWER: u8 = 8;
const TALK_GAMEMASTER_BROADCAST: u8 = 9;
const TALK_GAMEMASTER_CHANNELCALL: u8 = 10;
const TALK_GAMEMASTER_MESSAGE: u8 = 11;
const TALK_ANONYMOUS_BROADCAST: u8 = 13;
const TALK_ANONYMOUS_CHANNELCALL: u8 = 14;
const TALK_ANONYMOUS_MESSAGE: u8 = 15;

impl GameWorld {
    /// The mode `Talk` gets for a client line, or `None` when `CTalk` drops it (after
    /// sending its failure text, if it has one).
    pub(crate) fn talk_mode_772(
        &mut self,
        cid: CreatureId,
        mode: u8,
        receiver: &str,
        text: &str,
        yell_minimum_level: i32,
    ) -> Option<u8> {
        let accepted = matches!(
            mode,
            TALK_SAY
                | TALK_WHISPER
                | TALK_YELL
                | TALK_PRIVATE_MESSAGE
                | TALK_CHANNEL_CALL
                | TALK_GAMEMASTER_REQUEST
                | TALK_GAMEMASTER_ANSWER
                | TALK_PLAYER_ANSWER
                | TALK_GAMEMASTER_MESSAGE
                | TALK_ANONYMOUS_MESSAGE
                | TALK_GAMEMASTER_CHANNELCALL
                | TALK_ANONYMOUS_CHANNELCALL
                | TALK_GAMEMASTER_BROADCAST
                | TALK_ANONYMOUS_BROADCAST
        ) || (mode == tfs_rust_net::talk_modes::TALK_TO_NPC
            && self.codec.version().caps().npc_channel);
        if !accepted || text.is_empty() || text.contains('\n') {
            return None;
        }
        let addressed = matches!(
            mode,
            TALK_PRIVATE_MESSAGE
                | TALK_GAMEMASTER_ANSWER
                | TALK_GAMEMASTER_MESSAGE
                | TALK_ANONYMOUS_MESSAGE
        );
        if addressed && receiver.is_empty() {
            return None;
        }
        let flag = |w: &Self, f: u64| w.player_has_flag(cid, f);
        let mode = match mode {
            TALK_GAMEMASTER_ANSWER if !self.player_is_access_player(cid) => TALK_PRIVATE_MESSAGE,
            TALK_GAMEMASTER_BROADCAST | TALK_ANONYMOUS_BROADCAST
                if !flag(self, PLAYER_FLAG_CAN_BROADCAST) =>
            {
                TALK_SAY
            }
            TALK_GAMEMASTER_CHANNELCALL | TALK_ANONYMOUS_CHANNELCALL
                if !flag(self, PLAYER_FLAG_CAN_TALK_RED_CHANNEL) =>
            {
                TALK_CHANNEL_CALL
            }
            TALK_GAMEMASTER_MESSAGE | TALK_ANONYMOUS_MESSAGE
                if !flag(self, PLAYER_FLAG_CAN_TALK_RED_PRIVATE) =>
            {
                TALK_PRIVATE_MESSAGE
            }
            m => m,
        };
        let level = self.creatures.player(cid).map_or(0, |p| p.level);
        if mode == TALK_YELL && level < yell_minimum_level {
            self.send_player_failure_text(
                cid,
                &format!(
                    "You may not yell as long as you are on level {}.",
                    yell_minimum_level - 1
                ),
            );
            return None;
        }
        if mode == TALK_CHANNEL_CALL && level < 2 {
            self.send_player_failure_text(
                cid,
                "You may not speak into channels as long as you are on level 1.",
            );
            return None;
        }
        Some(mode)
    }
}
