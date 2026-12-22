//! 7.72 gamemaster requests (the "Rule Violations" request queue, channel 3).
//!
//! Corpus (`receiving.c`, `operate.c`, `sending.c`, `crplayer.c`):
//! - `CTalk` mode 6 (`TALK_GAMEMASTER_REQUEST`) stores the player's one open request and
//!   shows it to everyone subscribed to `REQUEST_QUEUE`; a second one is refused.
//! - `CTalk` mode 8 (`TALK_PLAYER_ANSWER`) goes to the gamemaster processing the request,
//!   and `Talk` mode 7 (`TALK_GAMEMASTER_ANSWER`) from a gamemaster reaches the player as
//!   "Gamemaster".
//! - `CJoinChannel(REQUEST_QUEUE)` sends `0xAE` and the open requests, oldest first, each
//!   with its age in rounds (`SendOpenRequestQueue`, `SendExistingRequests`).
//! - `CProcessRequest`, `CRemoveRequest` and `CCancelRequest` need `ChannelAvailable
//!   (REQUEST_QUEUE)`. The reporter's own cancel needs it too, so only a gamemaster can
//!   cancel a request of their own.
//! - `ClearConnection` closes the player's own request; `~TPlayer` also closes the
//!   requests a gamemaster was processing (`CloseProcessedRequests`).
//!
//! Every client version runs this; 8.0 only adds the speaker level to `0xAA`. The 8.60
//! client keeps the same packets (`0x9B`-`0x9D` in, `0xAE`-`0xB1` out, checked in
//! `docs/860/CLIENT_860_SEND.md` §4 and `CLIENT_860_RECV.md` §1); its talk modes are the
//! 8.40 numbers (request 9, answer 10, player answer 11), which the frame encoder and the
//! `0x96` parser convert (`tfs_rust_net::talk_modes`).
//! `READ_GAMEMASTER_CHANNEL` is the pack's gamemaster account type, as the
//! Rule Violations channel script checks it.

use std::collections::HashMap;

use tfs_rust_net::PrivateMessageWire;

use crate::chat::CHANNEL_RULE_REP;
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::return_value::ReturnValue;

const TALK_GAMEMASTER_REQUEST: u8 = 6;
const TALK_GAMEMASTER_ANSWER: u8 = 7;
const TALK_PLAYER_ANSWER: u8 = 8;
use crate::player::ACCOUNT_TYPE_GAMEMASTER;

/// `TPlayer::Request`, `RequestTimestamp` and `RequestProcessingGamemaster`.
#[derive(Debug, Clone)]
struct GamemasterRequest {
    text: String,
    timestamp: u32,
    gamemaster: Option<CreatureId>,
}

/// Open gamemaster requests by reporter.
#[derive(Debug, Default)]
pub struct RuleRequests {
    requests: HashMap<CreatureId, GamemasterRequest>,
}

impl GameWorld {
    /// `CheckRight(.., READ_GAMEMASTER_CHANNEL)` / `ChannelAvailable(REQUEST_QUEUE, ..)`.
    pub(crate) fn may_read_request_queue(&self, cid: CreatureId) -> bool {
        matches!(
            self.creatures.get(cid),
            Some(CreatureKind::Player(p)) if p.account_type >= ACCOUNT_TYPE_GAMEMASTER
        )
    }

    /// `CTalk` `TALK_GAMEMASTER_REQUEST` (`receiving.c:356-371`).
    pub(crate) fn gamemaster_request_772(&mut self, cid: CreatureId, text: &str) {
        if self.rule_requests.requests.contains_key(&cid) {
            self.send_player_failure_text(
                cid,
                "You have already submitted a request. Please wait until it is answered.",
            );
            return;
        }
        if text.is_empty() {
            return;
        }
        self.rule_requests.requests.insert(
            cid,
            GamemasterRequest {
                text: text.to_string(),
                timestamp: self.clock.round_nr,
                gamemaster: None,
            },
        );
        let Some(packet) = self.request_talk_packet(cid, 0) else {
            return;
        };
        for conn in self.request_queue_conns() {
            self.enqueue_outgoing(conn, packet.clone());
        }
    }

    /// `CTalk` `TALK_PLAYER_ANSWER` (`receiving.c:340-354`): the gamemaster's name the
    /// answer is addressed to, or `None` when the packet stops here.
    pub(crate) fn player_answer_addressee_772(&mut self, cid: CreatureId) -> Option<String> {
        let gamemaster = self.rule_requests.requests.get(&cid)?.gamemaster;
        let Some(gamemaster) = gamemaster else {
            self.send_player_failure_text(cid, "Please wait until your request is answered.");
            return None;
        };
        match self.creatures.get(gamemaster) {
            Some(kind) => Some(kind.base().name.clone()),
            None => {
                self.send_close_request(cid);
                self.rule_requests.requests.remove(&cid);
                None
            }
        }
    }

    /// `Talk` for `TALK_GAMEMASTER_ANSWER` and `TALK_PLAYER_ANSWER` (`operate.c:1557-1586`):
    /// no muting, the addressee by `IdentifyPlayer`, a gamemaster answer signed
    /// "Gamemaster", and "Message sent to ..." for the speaker.
    pub(crate) fn gamemaster_talk_772(
        &mut self,
        cid: CreatureId,
        mode: u8,
        addressee: &str,
        text: &str,
    ) -> Option<ReturnValue> {
        let target = match self.identify_player_772(addressee) {
            Ok(t) => t,
            Err(rv) => return Some(rv),
        };
        let (name, level) = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => (p.base.name.clone(), p.level),
            _ => return None,
        };
        let target_name = self.creatures.get(target)?.base().name.clone();
        let statement_id = self.log_player_speech(cid, i32::from(mode), 0, text);
        self.log_listener(statement_id, cid);
        let wire_statement = self.log_listener(statement_id, target);
        if let Some(conn) = self.conn_for_creature(target) {
            let wire = PrivateMessageWire {
                speaker_name: Some(if mode == TALK_GAMEMASTER_ANSWER {
                    "Gamemaster".to_string()
                } else {
                    name
                }),
                level: level.max(0) as u16,
                speak_type: mode,
                text: text.to_string(),
            };
            let msg = self.codec.encode_private_message(wire_statement, &wire);
            self.enqueue_outgoing(conn, msg.into_bytes());
        }
        let sent_to = if mode == TALK_PLAYER_ANSWER {
            "Gamemaster".to_string()
        } else {
            target_name
        };
        self.send_player_failure_text(cid, &format!("Message sent to {sent_to}."));
        None
    }

    /// `CJoinChannel(REQUEST_QUEUE)`: `SendOpenRequestQueue` then `SendExistingRequests`
    /// (`sending.c:1438`, `crplayer.c:385-410`).
    pub(crate) fn send_request_queue_772(&mut self, cid: CreatureId) {
        let Some(conn) = self.conn_for_creature(cid) else {
            return;
        };
        let mut open = vec![0xAE];
        open.extend_from_slice(&CHANNEL_RULE_REP.to_le_bytes());
        self.enqueue_outgoing(conn, open);
        let mut waiting: Vec<(CreatureId, u32)> = self
            .creatures
            .player_list_order()
            .iter()
            .filter_map(|&c| Some((c, self.rule_requests.requests.get(&c)?)))
            .filter(|(_, r)| r.gamemaster.is_none())
            .map(|(c, r)| (c, r.timestamp))
            .collect();
        // The original's exchange sort, which is not stable: its swaps decide how requests
        // of the same round end up.
        for i in 0..waiting.len() {
            for j in i + 1..waiting.len() {
                if waiting[i].1 > waiting[j].1 {
                    waiting.swap(i, j);
                }
            }
        }
        let round_nr = self.clock.round_nr;
        for (reporter, timestamp) in waiting {
            if let Some(packet) = self.request_talk_packet(reporter, round_nr - timestamp) {
                self.enqueue_outgoing(conn, packet);
            }
        }
    }

    /// `CProcessRequest` (`receiving.c:460-488`).
    pub(crate) fn process_request_772(&mut self, cid: CreatureId, name: &str) {
        if !self.may_read_request_queue(cid) || name.is_empty() {
            return;
        }
        let Some(target) = self.request_reporter_named(cid, name) else {
            return;
        };
        let open = self
            .rule_requests
            .requests
            .get(&target)
            .is_some_and(|r| r.gamemaster.is_none());
        if !open {
            self.send_player_failure_text(cid, "Request has already been processed.");
            self.send_finish_request(cid, "Name");
            return;
        }
        if let Some(request) = self.rule_requests.requests.get_mut(&target) {
            request.gamemaster = Some(cid);
        }
        self.delete_gamemaster_request(target);
    }

    /// `CRemoveRequest` (`receiving.c:494-517`).
    pub(crate) fn remove_request_772(&mut self, cid: CreatureId, name: &str) {
        if !self.may_read_request_queue(cid) || name.is_empty() {
            return;
        }
        let Some(target) = self.request_reporter_named(cid, name) else {
            return;
        };
        let Some(gamemaster) = self
            .rule_requests
            .requests
            .get(&target)
            .map(|r| r.gamemaster)
        else {
            return;
        };
        if gamemaster.is_some_and(|gm| gm != cid) {
            return;
        }
        if gamemaster.is_none() {
            self.delete_gamemaster_request(target);
        }
        self.send_close_request(target);
        self.rule_requests.requests.remove(&target);
    }

    /// `CCancelRequest` (`receiving.c:523-539`).
    ///
    /// 7.72 and 8.0 keep the `ChannelAvailable(REQUEST_QUEUE)` check. From 8.60 the
    /// reporter may cancel their own request without the queue right: the 8.60 client
    /// sends `0x9D` with no name (`CLIENT_860_SEND.md` §4, 0x4089f0) when the player closes
    /// the Report Rule Violation tab, and the client's own help text says so: "Please note
    /// that your message will disappear if you close this channel and that the gamemaster
    /// will not be able to process your report" (`Tibia.exe` strings; TibiaWiki `Channels`
    /// rev 296717: "If you close the window before your report is checked, the report will
    /// disappear").
    pub(crate) fn cancel_request_772(&mut self, cid: CreatureId) {
        let reporter_may_cancel = self.codec.version().raw() >= 860;
        if !(reporter_may_cancel || self.may_read_request_queue(cid))
            || !self.rule_requests.requests.contains_key(&cid)
        {
            return;
        }
        self.drop_own_request(cid);
    }

    /// `TPlayer::ClearConnection` (`crplayer.c:1170-1181`).
    pub(crate) fn request_clear_connection_772(&mut self, cid: CreatureId) {
        if self.rule_requests.requests.contains_key(&cid) {
            self.drop_own_request(cid);
        }
    }

    /// `~TPlayer` (`crplayer.c:1115-1122`): `CloseProcessedRequests` for a gamemaster, then
    /// the player's own request.
    pub(crate) fn request_player_deleted_772(&mut self, cid: CreatureId) {
        if self.may_read_request_queue(cid) {
            let requests = &self.rule_requests.requests;
            let processed: Vec<CreatureId> = self
                .creatures
                .player_list_order()
                .iter()
                .copied()
                .filter(|c| requests.get(c).is_some_and(|r| r.gamemaster == Some(cid)))
                .collect();
            for reporter in processed {
                self.send_close_request(reporter);
                self.rule_requests.requests.remove(&reporter);
            }
        }
        self.request_clear_connection_772(cid);
    }

    /// The shared tail of `CCancelRequest`, `ClearConnection` and `~TPlayer`: the
    /// gamemaster is told (`SendFinishRequest`) or the queue drops the line.
    fn drop_own_request(&mut self, cid: CreatureId) {
        let Some(request) = self.rule_requests.requests.get(&cid) else {
            return;
        };
        match request.gamemaster {
            Some(gamemaster) => {
                let name = self.creatures.get(cid).map(|k| k.base().name.clone());
                if let Some(name) = name
                    && self.creatures.get(gamemaster).is_some()
                {
                    self.send_finish_request(gamemaster, &name);
                }
            }
            None => self.delete_gamemaster_request(cid),
        }
        self.rule_requests.requests.remove(&cid);
    }

    /// `IdentifyPlayer(Name, true, true, ..)` for the queue commands; a miss sends
    /// "Player is not online any more." and `SendFinishRequest(.., "Name")`.
    fn request_reporter_named(&mut self, cid: CreatureId, name: &str) -> Option<CreatureId> {
        let found = self.player_by_name.iter().find_map(|(n, id)| {
            (n.eq_ignore_ascii_case(name)
                && matches!(self.creatures.get(*id), Some(CreatureKind::Player(_))))
            .then_some(*id)
        });
        if found.is_none() {
            self.send_player_failure_text(cid, "Player is not online any more.");
            self.send_finish_request(cid, "Name");
        }
        found
    }

    /// `DeleteGamemasterRequest` (`sending.c:1578`): `0xAF` to every queue subscriber.
    fn delete_gamemaster_request(&mut self, reporter: CreatureId) {
        let Some(name) = self.creatures.get(reporter).map(|k| k.base().name.clone()) else {
            return;
        };
        let packet = name_packet(0xAF, &name);
        for conn in self.request_queue_conns() {
            self.enqueue_outgoing(conn, packet.clone());
        }
    }

    /// `SendFinishRequest` (`0xB0`).
    fn send_finish_request(&mut self, cid: CreatureId, name: &str) {
        if let Some(conn) = self.conn_for_creature(cid) {
            self.enqueue_outgoing(conn, name_packet(0xB0, name));
        }
    }

    /// `SendCloseRequest` (`0xB1`).
    fn send_close_request(&mut self, cid: CreatureId) {
        if let Some(conn) = self.conn_for_creature(cid) {
            self.enqueue_outgoing(conn, vec![0xB1]);
        }
    }

    /// Connections subscribed to `REQUEST_QUEUE`, in creature order.
    fn request_queue_conns(&self) -> Vec<tfs_rust_common::ConnId> {
        let mut users: Vec<CreatureId> = self
            .chat
            .get_channel(CHANNEL_RULE_REP)
            .map_or_default(|ch| ch.users.iter().copied().collect());
        users.sort_unstable();
        users
            .into_iter()
            .filter_map(|c| self.conn_for_creature(c))
            .collect()
    }

    /// One request as `SendTalk(.., 0, Name, TALK_GAMEMASTER_REQUEST, Request, Data)`
    /// (`sending.c:1283-1305`); 8.0 writes the speaker level after the name.
    fn request_talk_packet(&self, reporter: CreatureId, age: u32) -> Option<Vec<u8>> {
        let request = self.rule_requests.requests.get(&reporter)?;
        let Some(CreatureKind::Player(p)) = self.creatures.get(reporter) else {
            return None;
        };
        let mut msg = tfs_rust_net::NetworkMessage::new();
        msg.write_u8(0xAA);
        msg.write_u32(0);
        msg.write_string(&p.base.name);
        if self.codec.version().raw() >= 800 {
            msg.write_u16(p.level.max(0) as u16);
        }
        msg.write_u8(TALK_GAMEMASTER_REQUEST);
        msg.write_u32(age);
        msg.write_string(&request.text);
        Some(msg.into_bytes())
    }
}

fn name_packet(opcode: u8, name: &str) -> Vec<u8> {
    let mut msg = tfs_rust_net::NetworkMessage::new();
    msg.write_u8(opcode);
    msg.write_string(name);
    msg.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::ChatChannel;
    use crate::test_support::{beat_driven_test_world, insert_spectator_player, test_player};
    use tfs_rust_common::{ConnId, Position, ProtocolVersion};

    /// A gamemaster on conn 1 subscribed to the queue and a reporter "Ann" on conn 2.
    fn world(version: ProtocolVersion) -> (GameWorld, CreatureId, CreatureId) {
        let mut world = beat_driven_test_world();
        world.codec = tfs_rust_net::Codec::from_version(version).expect("codec");
        world
            .chat
            .add_normal_channel(ChatChannel::new(CHANNEL_RULE_REP, "Rule Violations".into()));
        let mut gm = test_player("Gm", Position::new(100, 100, 7));
        gm.account_type = ACCOUNT_TYPE_GAMEMASTER;
        let gm = insert_spectator_player(&mut world, ConnId(1), gm);
        let mut ann = test_player("Ann", Position::new(101, 100, 7));
        ann.level = 12;
        let ann = insert_spectator_player(&mut world, ConnId(2), ann);
        world.player_by_name.insert("Ann".into(), ann);
        world.chat.add_user_to_channel(CHANNEL_RULE_REP, gm);
        world.sessions.outgoing.clear();
        (world, gm, ann)
    }

    fn sent(world: &GameWorld, conn: u32) -> Vec<Vec<u8>> {
        world
            .sessions
            .outgoing
            .get(&ConnId(conn))
            .map_or_default(|v| v.iter().map(|p| p.to_vec()).collect())
    }

    #[test]
    fn a_request_reaches_the_queue_with_the_8_0_level() {
        let request_772 = [
            0xAA, 0, 0, 0, 0, 3, 0, b'A', b'n', b'n', 6, 0, 0, 0, 0, 2, 0, b'h', b'i',
        ];
        let (mut w, _, ann) = world(ProtocolVersion::V772);
        w.gamemaster_request_772(ann, "hi");
        assert_eq!(sent(&w, 1), vec![request_772.to_vec()]);

        let (mut w, _, ann) = world(ProtocolVersion::V800);
        w.gamemaster_request_772(ann, "hi");
        let mut request_800 = request_772.to_vec();
        request_800.splice(10..10, [12, 0]);
        assert_eq!(sent(&w, 1), vec![request_800]);
    }

    #[test]
    fn processing_hides_the_request_and_a_gamemaster_logout_closes_it() {
        let (mut w, gm, ann) = world(ProtocolVersion::V772);
        w.gamemaster_request_772(ann, "hi");
        w.sessions.outgoing.clear();
        w.process_request_772(gm, "Ann");
        assert_eq!(sent(&w, 1), vec![name_packet(0xAF, "Ann")]);
        assert_eq!(w.player_answer_addressee_772(ann), Some("Gm".to_string()));
        w.request_player_deleted_772(gm);
        assert_eq!(sent(&w, 2), vec![vec![0xB1]]);
        assert!(w.rule_requests.requests.is_empty());
    }

    #[test]
    fn only_a_gamemaster_may_cancel_a_request() {
        let (mut w, _, ann) = world(ProtocolVersion::V772);
        w.gamemaster_request_772(ann, "hi");
        w.cancel_request_772(ann);
        assert!(w.rule_requests.requests.contains_key(&ann));
    }

    /// The packets as the 8.60 client gets them (the frame encoder's renumbering).
    fn sent_860(world: &GameWorld, conn: u32) -> Vec<Vec<u8>> {
        sent(world, conn)
            .into_iter()
            .map(|mut p| {
                tfs_rust_net::talk_modes::to_840_in_place(&mut p);
                p
            })
            .collect()
    }

    #[test]
    fn an_860_request_reaches_the_queue_as_mode_9_with_its_age() {
        let (mut w, gm, ann) = world(ProtocolVersion::V860);
        w.gamemaster_request_772(ann, "hi");
        // `CLIENT_860_RECV.md` §2: 0xAA; u32 statement; str name; u16 level; mode 9
        // GAMEMASTER_REQUEST; u32 time; str text.
        let request = vec![
            0xAA, 0, 0, 0, 0, 3, 0, b'A', b'n', b'n', 12, 0, 9, 0, 0, 0, 0, 2, 0, b'h', b'i',
        ];
        assert_eq!(sent_860(&w, 1), vec![request.clone()]);

        // Joining the channel: 0xAE u16 channel id, then the waiting request.
        w.sessions.outgoing.clear();
        w.clock.round_nr += 5;
        w.send_request_queue_772(gm);
        let mut aged = request;
        aged[13] = 5;
        assert_eq!(sent_860(&w, 1), vec![vec![0xAE, 3, 0], aged]);
    }

    #[test]
    fn an_860_gamemaster_answers_and_closes_the_request() {
        let (mut w, gm, ann) = world(ProtocolVersion::V860);
        w.gamemaster_request_772(ann, "hi");
        w.process_request_772(gm, "Ann");
        w.sessions.outgoing.clear();
        // 0x96 mode 10 GAMEMASTER_ANSWER arrives as 7.72 7; Ann gets mode 10, text only.
        assert!(
            w.gamemaster_talk_772(gm, TALK_GAMEMASTER_ANSWER, "Ann", "ok")
                .is_none()
        );
        let answer = vec![
            0xAA, 0, 0, 0, 0, 10, 0, b'G', b'a', b'm', b'e', b'm', b'a', b's', b't', b'e', b'r', 8,
            0, 10, 2, 0, b'o', b'k',
        ];
        let to_ann = sent_860(&w, 2);
        assert_eq!(to_ann.first(), Some(&answer), "{to_ann:?}");
        // Ann's reply (mode 11) is addressed to the processing gamemaster.
        assert_eq!(w.player_answer_addressee_772(ann), Some("Gm".to_string()));
        // 0x9C closes it: 0xB1 (empty) to Ann.
        w.sessions.outgoing.clear();
        w.remove_request_772(gm, "Ann");
        assert_eq!(sent_860(&w, 2), vec![vec![0xB1]]);
        assert!(w.rule_requests.requests.is_empty());
    }

    #[test]
    fn an_860_reporter_cancels_their_own_request() {
        let (mut w, gm, ann) = world(ProtocolVersion::V860);
        w.gamemaster_request_772(ann, "hi");
        w.sessions.outgoing.clear();
        w.cancel_request_772(ann);
        assert!(w.rule_requests.requests.is_empty());
        // Waiting: the queue drops the line (0xAF name).
        assert_eq!(sent_860(&w, 1), vec![name_packet(0xAF, "Ann")]);

        // Being processed: the gamemaster is told (0xB0 name).
        w.gamemaster_request_772(ann, "again");
        w.process_request_772(gm, "Ann");
        w.sessions.outgoing.clear();
        w.cancel_request_772(ann);
        assert_eq!(sent_860(&w, 1), vec![name_packet(0xB0, "Ann")]);
        assert!(w.rule_requests.requests.is_empty());
    }
}
