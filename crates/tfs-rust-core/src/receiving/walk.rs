//! Walk packets that need more than one call into the world.

use std::time::Instant;

use tfs_rust_common::{ConnId, GameCommand, GamePacket};
use tfs_rust_net::GameCmdTx;
use tokio::sync::mpsc::Receiver;
use tokio::sync::mpsc::error::TryRecvError;

use super::{PendingQueue, pending_push};
use crate::game_world::GameWorld;

/// Stop auto-walk (`0x69`). The official 772 client has no such packet; it sends a
/// `CGoDirection`. Coalesced with a walk packet already queued on the same connection.
pub(super) fn stop_auto_walk(
    world: &mut GameWorld,
    conn_id: ConnId,
    now: Instant,
    game_rx: &mut Receiver<GameCommand>,
    cmd_tx: &GameCmdTx,
    pending: &mut PendingQueue,
) {
    if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
        // Official 772 client sends only `CGoDirection` to interrupt auto-walk.
        // OTClient sends `0x69` (Stop) then `0x65–0x68` (Move). One-packet-per-conn
        // plus a due beat would `ToDoStop` then complete the next `TDGo` before
        // the Move arrives — same skip as beat-before-ReceiveData. Coalesce to
        // `CGoDirection` when the walk packet is already on the wire.
        match crate::receive_order::next_walk_followup(conn_id, pending, game_rx) {
            Ok(next) => match next {
                GameCommand::Game {
                    conn_id: next_conn,
                    packet: next_pkt,
                } if next_conn == conn_id => match next_pkt {
                    GamePacket::Move(d) => {
                        cmd_tx.release_game_slot(next_conn);
                        world.player_move_request(conn_id, cid, d, now);
                    }
                    GamePacket::AutoWalk { path } => {
                        cmd_tx.release_game_slot(next_conn);
                        world.player_auto_walk_path(conn_id, cid, path, now);
                    }
                    other => {
                        world.player_stop_auto_walk(cid);
                        pending_push(
                            pending,
                            GameCommand::Game {
                                conn_id: next_conn,
                                packet: other,
                            },
                        );
                    }
                },
                other => {
                    world.player_stop_auto_walk(cid);
                    pending_push(pending, other);
                }
            },
            Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => {
                world.player_stop_auto_walk(cid);
            }
        }
    }
}
