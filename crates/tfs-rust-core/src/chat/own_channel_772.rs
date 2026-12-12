//! 7.72 own chat channels and private-message channels: `operate.c` `MayOpenChannel`,
//! `OpenChannel`, `InviteToChannel`, `ExcludeFromChannel`, `LeaveChannel`, and
//! `receiving.c` `CPrivateChannel`.
//!
//! A premium player opens one own channel, numbered from `PUBLIC_CHANNELS` (8) up and
//! named "<name>'s Channel". Invitations and exclusions name any character: an offline
//! one is looked up by name (`GetCharacterID`) off the game thread.

use tfs_rust_common::{ConnId, GameCommand, PlayerGuid};
use tfs_rust_db::player::PlayerStore;
use tfs_rust_net::outgoing_extra;

use crate::chat::PrivateChatChannel;
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::return_value::ReturnValue;

/// 7.72 `PUBLIC_CHANNELS` (`operate.h`): own channels are numbered from here.
pub const FIRST_OWN_CHANNEL: u16 = 8;
/// `TALK_INFO_MESSAGE` (`operate.h`), the class of the invite/exclude answers.
const TALK_INFO_MESSAGE: u8 = 0x16;
const PLAYER_NOT_EXISTING: &str = "A player with this name does not exist.";

/// The channel command waiting for an offline name lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelNameRequest {
    Invite = 0,
    Exclude = 1,
    PrivateChat = 2,
}

impl ChannelNameRequest {
    fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Invite),
            1 => Some(Self::Exclude),
            2 => Some(Self::PrivateChat),
            _ => None,
        }
    }
}

impl GameWorld {
    /// The own channel `cid` moderates: 7.72 matches `Moderator` against the character
    /// id (`operate.c:2284-2308`), so a relogged owner finds the same channel.
    pub(crate) fn own_channel_of(&self, cid: CreatureId) -> Option<u16> {
        let guid = self.creatures.player(cid)?.guid;
        self.chat
            .private_channels
            .iter()
            .find(|(_, pc)| pc.owner == guid)
            .map(|(id, _)| *id)
    }

    /// `MayOpenChannel`: premium and no own channel yet (the list then offers one).
    pub(crate) fn may_open_own_channel_772(&self, cid: CreatureId) -> bool {
        self.player_is_premium(cid) && self.own_channel_of(cid).is_none()
    }

    /// `OpenChannel` (`COpenChannel`).
    pub(crate) fn open_own_channel_772(&mut self, conn_id: ConnId, cid: CreatureId) {
        let Some((name, guid)) = self
            .creatures
            .player(cid)
            .map(|p| (p.base.name.clone(), p.guid))
        else {
            return;
        };
        if !self.player_is_premium(cid) {
            self.send_cancel_message(conn_id, ReturnValue::YouNeedPremiumAccount);
            return;
        }
        let channel_id = match self.own_channel_of(cid) {
            Some(id) => id,
            None => {
                let id = self.chat.allocate_own_channel_id();
                let mut channel = PrivateChatChannel::new(id, format!("{name}'s Channel"), guid);
                channel.base.users.insert(cid);
                self.chat.private_channels.insert(id, channel);
                id
            }
        };
        self.send_open_own_channel(conn_id, channel_id);
    }

    /// `SendOpenOwnChannel`: `0xB2`, id and name.
    pub(crate) fn send_open_own_channel(&mut self, conn_id: ConnId, channel_id: u16) {
        let Some(name) = self
            .chat
            .get_private_channel(channel_id)
            .map(|pc| pc.base.name.clone())
        else {
            return;
        };
        let wire = tfs_rust_net::CreatePrivateChannelWire {
            channel_id,
            name,
            owner_name: String::new(),
            invited: Vec::new(),
        };
        let msg = self.codec.encode_create_private_channel(&wire);
        self.enqueue_outgoing(conn_id, msg.into_bytes());
    }

    /// `InviteToChannel` (`CInviteToChannel`).
    pub(crate) fn channel_invite_772(&mut self, cid: CreatureId, name: &str) {
        if self.own_channel_of(cid).is_none() {
            return;
        }
        match self.online_player_named(name) {
            Some((guid, display, tid)) => self.finish_channel_invite(cid, guid, display, Some(tid)),
            None => self.lookup_channel_name(cid, ChannelNameRequest::Invite, name),
        }
    }

    /// `ExcludeFromChannel` (`CExcludeFromChannel`).
    pub(crate) fn channel_exclude_772(&mut self, cid: CreatureId, name: &str) {
        if self.own_channel_of(cid).is_none() {
            return;
        }
        match self.online_player_named(name) {
            Some((guid, display, tid)) => {
                self.finish_channel_exclude(cid, guid, display, Some(tid));
            }
            None => self.lookup_channel_name(cid, ChannelNameRequest::Exclude, name),
        }
    }

    /// `CPrivateChannel`: an unknown name is `PLAYERNOTEXISTING`, oneself a failure
    /// text, anyone else opens a private-message channel under their stored name.
    pub(crate) fn open_private_chat_772(&mut self, conn_id: ConnId, cid: CreatureId, name: &str) {
        if name.is_empty() {
            return;
        }
        match self.online_player_named(name) {
            Some((_, display, tid)) => {
                if tid == cid {
                    let ty = self.codec.failure_message_type();
                    let msg = outgoing_extra::send_text_message_simple(
                        ty,
                        "You cannot set up a private message channel with yourself.",
                    );
                    self.enqueue_outgoing(conn_id, msg.into_bytes());
                } else {
                    let msg = outgoing_extra::send_open_private_channel(&display);
                    self.enqueue_outgoing(conn_id, msg.into_bytes());
                }
            }
            None => self.lookup_channel_name(cid, ChannelNameRequest::PrivateChat, name),
        }
    }

    /// `LeaveChannel(Channel, Player, true)`: the moderator leaving closes the channel
    /// for every subscriber. Returns whether `channel_id` was `cid`'s own channel.
    pub(crate) fn leave_own_channel_772(&mut self, cid: CreatureId, channel_id: u16) -> bool {
        if self.own_channel_of(cid) != Some(channel_id) {
            return false;
        }
        let Some(channel) = self.chat.private_channels.remove(&channel_id) else {
            return false;
        };
        for user in channel.base.users {
            if user == cid {
                continue;
            }
            if let Some(conn) = self.conn_for_creature(user) {
                let msg = outgoing_extra::send_close_private(channel_id);
                self.enqueue_outgoing(conn, msg.into_bytes());
            }
        }
        true
    }

    /// The offline lookup's answer, back on the game thread.
    pub fn apply_channel_name_lookup(
        &mut self,
        requester_guid: PlayerGuid,
        request: u8,
        typed_name: String,
        found: Option<(PlayerGuid, String)>,
    ) {
        let Some(&cid) = self.player_by_guid.get(&requester_guid) else {
            return;
        };
        let Some(request) = ChannelNameRequest::from_u8(request) else {
            return;
        };
        let Some((guid, stored_name)) = found else {
            self.send_player_failure_text(cid, PLAYER_NOT_EXISTING);
            return;
        };
        let online = self.player_by_guid.get(&guid).copied();
        match request {
            ChannelNameRequest::Invite => {
                if self.own_channel_of(cid).is_some() {
                    self.finish_channel_invite(cid, guid, stored_name, online);
                }
            }
            // `ExcludeFromChannel` keeps the typed name for an offline character.
            ChannelNameRequest::Exclude => {
                if self.own_channel_of(cid).is_some() {
                    self.finish_channel_exclude(cid, guid, typed_name, online);
                }
            }
            ChannelNameRequest::PrivateChat => {
                if let Some(conn) = self.conn_for_creature(cid) {
                    if online == Some(cid) {
                        let ty = self.codec.failure_message_type();
                        let msg = outgoing_extra::send_text_message_simple(
                            ty,
                            "You cannot set up a private message channel with yourself.",
                        );
                        self.enqueue_outgoing(conn, msg.into_bytes());
                    } else {
                        let msg = outgoing_extra::send_open_private_channel(&stored_name);
                        self.enqueue_outgoing(conn, msg.into_bytes());
                    }
                }
            }
        }
    }

    fn finish_channel_invite(
        &mut self,
        cid: CreatureId,
        guid: PlayerGuid,
        name: String,
        target: Option<CreatureId>,
    ) {
        let Some(channel_id) = self.own_channel_of(cid) else {
            return;
        };
        let (owner_name, owner_guid, female) = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => (
                p.base.name.clone(),
                p.guid,
                p.sex == crate::creature::PlayerSex::Female,
            ),
            _ => return,
        };
        if guid == owner_guid {
            return;
        }
        if self
            .chat
            .get_private_channel(channel_id)
            .is_some_and(|pc| pc.invited.contains(&guid))
        {
            self.send_player_info_text(cid, &format!("{name} has already been invited."));
            return;
        }
        self.chat.invite_to_private_channel(channel_id, guid);
        self.send_player_info_text(cid, &format!("{name} has been invited."));
        if let Some(tid) = target {
            let poss = if female { "her" } else { "his" };
            self.send_player_info_text(
                tid,
                &format!("{owner_name} invites you to {poss} private chat channel."),
            );
        }
    }

    fn finish_channel_exclude(
        &mut self,
        cid: CreatureId,
        guid: PlayerGuid,
        name: String,
        target: Option<CreatureId>,
    ) {
        let Some(channel_id) = self.own_channel_of(cid) else {
            return;
        };
        if self.creatures.player(cid).map(|p| p.guid) == Some(guid) {
            return;
        }
        if !self.chat.exclude_from_private_channel(channel_id, guid) {
            self.send_player_info_text(cid, &format!("{name} has not been invited."));
            return;
        }
        self.send_player_info_text(cid, &format!("{name} has been excluded."));
        if let Some(tid) = target
            && self.chat.is_user_in_channel(channel_id, tid)
        {
            // `LeaveChannel(channel, OppID, false)` (`operate.c:2422-2425`).
            self.chat.leave_channel(channel_id, tid);
            if let Some(conn) = self.conn_for_creature(tid) {
                let msg = outgoing_extra::send_close_private(channel_id);
                self.enqueue_outgoing(conn, msg.into_bytes());
            }
        }
    }

    /// An online player by name (case-insensitive): guid, stored name, creature.
    fn online_player_named(&self, name: &str) -> Option<(PlayerGuid, String, CreatureId)> {
        let tid = self.find_online_player_by_name(name)?;
        let p = self.creatures.player(tid)?;
        Some((p.guid, p.base.name.clone(), tid))
    }

    /// `GetCharacterID` for a character that is not online. Without a database (the
    /// parity lab) no such character exists.
    fn lookup_channel_name(&mut self, cid: CreatureId, request: ChannelNameRequest, name: &str) {
        let Some(requester_guid) = self.creatures.player(cid).map(|p| p.guid) else {
            return;
        };
        let Some(sched) = self.scheduler.as_ref() else {
            self.apply_channel_name_lookup(requester_guid, request as u8, name.to_string(), None);
            return;
        };
        let tx = sched.ctrl_sender();
        let db = self.db.clone();
        let typed_name = name.to_string();
        let _ = crate::io_runtime::spawn_io(async move {
            let found = PlayerStore::new(&db)
                .guid_and_name_by_name(&typed_name)
                .await
                .ok()
                .flatten()
                .map(|(guid, name)| (PlayerGuid::new(guid), name));
            let _ = tx.send(GameCommand::ChannelNameLookupFinished {
                requester_guid,
                request: request as u8,
                typed_name,
                found,
            });
        });
    }

    fn send_player_info_text(&mut self, cid: CreatureId, text: &str) {
        if let Some(conn) = self.conn_for_creature(cid) {
            let msg = outgoing_extra::send_text_message_simple(TALK_INFO_MESSAGE, text);
            self.enqueue_outgoing(conn, msg.into_bytes());
        }
    }
}
