//! NPC channel (8.2, `ProtocolCaps::npc_channel`).
//!
//! TibiaWiki `NPCs Channel` (revision 2010-01-06) and news 748: after "hi" the
//! conversation moves to a private NPC channel; the NPC's answers and the player's lines
//! there are seen in that channel and above the speakers' heads, and other players do not
//! see them. The 8.60 client opens its NPC tab itself when `0xAA` brings
//! `TALK_FROM_NPC` (mode 5, with the NPC's position), sends the tab's lines as `0x96`
//! `TALK_TO_NPC` (mode 4, no receiver or channel) and shows them to its own player, and
//! sends `0x9E` when the tab is closed. The server never sends `0x9E`: the 8.60 client
//! has no handler for it (`docs/860/CLIENT_860_RECV.md` §1, §2, item 12;
//! `CLIENT_860_SEND.md` §4).

use tfs_rust_net::codec::wire::CreatureSayWire;
use tfs_rust_net::talk_modes::TALK_FROM_NPC;

use crate::creature::todo::CreatureAction;
use crate::creature::{CreatureKind, NpcActivity};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;

use super::events::DialogueTrace;

impl GameWorld {
    /// One NPC answer to `player` in the NPC channel. Nothing is sent when the player is
    /// gone or has no connection.
    pub(crate) fn npc_say_to_player(&mut self, npc: CreatureId, player: CreatureId, text: &str) {
        let (name, pos) = match self.creatures.get(npc) {
            Some(CreatureKind::Npc(n)) => (n.base.name.clone(), n.base.position),
            _ => return,
        };
        if self.creatures.player(player).is_none() {
            return;
        }
        let Some(conn) = self.conn_for_creature(player) else {
            return;
        };
        let statement = self.log_player_speech(npc, i32::from(TALK_FROM_NPC), 0, text);
        let wire_statement = self.log_listener(statement, player);
        let packet = self.codec.encode_creature_say(
            wire_statement,
            &CreatureSayWire {
                speaker_name: name,
                level: 0,
                speak_type: TALK_FROM_NPC,
                pos,
                text: text.into(),
            },
        );
        self.enqueue_encoded(conn, packet);
        self.events
            .on_creature_say(player, npc, TALK_FROM_NPC, text);
        self.script_on_hear(&[player], npc, text, TALK_FROM_NPC);
    }

    /// `0x96` `TALK_TO_NPC`: a line typed into the NPC channel. Only the NPCs in hearing
    /// range get it; it is not shown to other players and does not count for muting.
    pub(crate) fn player_talk_to_npcs(&mut self, cid: CreatureId, text: &str) {
        super::deliver_npc_channel_line(self, cid, text);
    }

    /// `0x9E`: the player closed the NPC channel. Every NPC talking to the player, or
    /// with the player waiting in its queue, drops the player without a word. The 8.60
    /// client leaves no other choice: it has no handler for a server `0x9E` (it disconnects,
    /// `CLIENT_860_RECV.md` §1) and a `TALK_FROM_NPC` line opens the NPC tab again
    /// (`CLIENT_860_RECV.md` §2), so a farewell would undo the close.
    pub(crate) fn player_close_npc_channel(&mut self, cid: CreatureId) {
        if !self.codec.version().caps().npc_channel {
            return;
        }
        let npcs: Vec<CreatureId> = self.creatures.npc_ids().to_vec();
        for npc_id in npcs {
            self.npc_close_shop_of(npc_id, cid);
            let (focused, queued, session) = match self.creatures.get(npc_id) {
                Some(CreatureKind::Npc(n)) => (
                    n.runtime.focus == Some(cid),
                    n.runtime.queue.iter().any(|e| e.player == cid),
                    n.runtime.player_sessions.contains_key(&cid),
                ),
                _ => continue,
            };
            if queued {
                self.npc_prune_queue(npc_id, Some(cid), &mut DialogueTrace::default());
            }
            if session && let Some(n) = self.creatures.npc_mut(npc_id) {
                n.runtime.player_sessions.remove(&cid);
                // The NPC talks to others at once: drop only this player's pending
                // answers, an answer would open the channel again.
                n.base.todo.queue.retain(|a| {
                    !matches!(a, CreatureAction::Talk { npc_partner: Some(p), .. } if *p == cid)
                });
                if n.runtime.focus == Some(cid) {
                    n.runtime.focus = None;
                }
                if n.runtime.player_sessions.is_empty() {
                    n.runtime.activity = NpcActivity::Idle;
                }
                continue;
            }
            if focused {
                let _ = self.creature_todo_clear(npc_id);
                if let Some(n) = self.creatures.npc_mut(npc_id) {
                    n.runtime.activity = NpcActivity::Idle;
                    n.runtime.focus = None;
                }
            }
        }
    }
}
