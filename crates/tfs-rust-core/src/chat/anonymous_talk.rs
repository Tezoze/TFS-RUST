//! 7.72 anonymous gamemaster talk: `Talk` arms for `TALK_ANONYMOUS_BROADCAST` and
//! `TALK_ANONYMOUS_MESSAGE` (`operate.cc:2287-2337`, `2416-2425`). Both reach their
//! listeners as an admin message with no speaker name.

use tfs_rust_common::ConnId;
use tfs_rust_net::outgoing_extra::send_text_message_simple;

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::return_value::ReturnValue;

/// 772 `TALK_ADMIN_MESSAGE` (`enums.hh:669`).
const TALK_ADMIN_MESSAGE: u8 = 18;

/// `TALK_ANONYMOUS_BROADCAST`: the text goes to every live connection as an admin
/// message (`operate.cc:2416-2425`). No statement is logged.
pub(crate) fn anonymous_broadcast(world: &mut GameWorld, text: &str) {
    let conns: Vec<ConnId> = world.sessions.conn_to_creature.keys().copied().collect();
    for conn in conns {
        let msg = send_text_message_simple(TALK_ADMIN_MESSAGE, text);
        world.enqueue_outgoing(conn, msg.into_bytes());
    }
}

/// `TALK_ANONYMOUS_MESSAGE`: an admin message to the addressee, then "Message sent to
/// %s." to the sender (`operate.cc:2287-2337`). An unknown or ambiguous name returns the
/// `IdentifyPlayer` result for `SendResult`; no message is recorded for muting.
pub(crate) fn anonymous_message(
    world: &mut GameWorld,
    cid: CreatureId,
    receiver: &str,
    text: &str,
) -> Option<ReturnValue> {
    let target = match world.identify_player_772(receiver.trim()) {
        Ok(target) => target,
        Err(rv) => return Some(rv),
    };
    let target_name = world.creatures.player(target)?.base.name.clone();
    if let Some(conn) = world.conn_for_creature(target) {
        let msg = send_text_message_simple(TALK_ADMIN_MESSAGE, text);
        world.enqueue_outgoing(conn, msg.into_bytes());
    }
    if let Some(conn) = world.conn_for_creature(cid) {
        let msg = send_text_message_simple(
            world.codec.failure_message_type(),
            &format!("Message sent to {target_name}."),
        );
        world.enqueue_outgoing(conn, msg.into_bytes());
    }
    None
}

#[cfg(test)]
#[path = "anonymous_talk_tests.rs"]
mod tests;
