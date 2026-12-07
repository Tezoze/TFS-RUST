//! 772 `ReceiveData` order for packets that wait for the game thread together.
//!
//! `ReceiveData(void)` (`receiving.cc:1796-1812`) walks the connection array from slot 0
//! and handles one waiting packet per connection, so packets that are ready in the same
//! wakeup run in connection-slot order (`connections.cc:504-534`), not in arrival order.
//! Rust keeps the one-packet-per-connection rule in the game loop; this module adds the
//! slot order. Slots come from `tfs_rust_net::conn_slots` (live server) or the parity
//! runner (login order).

use std::collections::VecDeque;
use std::time::Instant;

use tfs_rust_common::{ConnId, GameCommand, GamePacket};
use tokio::sync::mpsc::Receiver;
use tokio::sync::mpsc::error::TryRecvError;

/// Put the game packets of a wakeup batch in connection-slot order.
///
/// Only runs of consecutive game packets are reordered: a control command (login,
/// disconnect, shutdown) keeps its place, so a packet never moves past its connection's
/// disconnect. A connection with no slot (already freed) sorts after those with one.
/// Ties keep arrival order.
pub fn order_receive_batch<F>(batch: &mut [GameCommand], slot_of: F)
where
    F: Fn(ConnId) -> Option<u32>,
{
    let mut start = 0;
    while start < batch.len() {
        if !matches!(batch[start], GameCommand::Game { .. }) {
            start += 1;
            continue;
        }
        let mut end = start;
        while end < batch.len() && matches!(batch[end], GameCommand::Game { .. }) {
            end += 1;
        }
        // Stable sort: equal slots keep arrival order.
        batch[start..end].sort_by_key(|cmd| match cmd {
            GameCommand::Game { conn_id, .. } => slot_of(*conn_id).unwrap_or(u32::MAX),
            _ => u32::MAX,
        });
        start = end;
    }
}

/// The packet right behind a turn or stop-auto-walk from `conn_id`, for the walk
/// coalescing in `handle_game_packet`.
///
/// A same-connection packet held back from this wakeup sits in `pending`. If the first
/// such packet is a walk it is taken from there; if it is anything else there is nothing
/// to coalesce. Otherwise the next packet comes off the game lane, as before.
pub(crate) fn next_walk_followup(
    conn_id: ConnId,
    pending: &mut VecDeque<(Instant, GameCommand)>,
    game_rx: &mut Receiver<GameCommand>,
) -> Result<GameCommand, TryRecvError> {
    let held = pending
        .iter()
        .position(|(_, cmd)| matches!(cmd, GameCommand::Game { conn_id: c, .. } if *c == conn_id));
    match held {
        Some(i) => {
            let is_walk = matches!(
                &pending[i].1,
                GameCommand::Game {
                    packet: GamePacket::Move(_) | GamePacket::AutoWalk { .. },
                    ..
                }
            );
            if is_walk {
                pending
                    .remove(i)
                    .map(|(_, cmd)| cmd)
                    .ok_or(TryRecvError::Empty)
            } else {
                Err(TryRecvError::Empty)
            }
        }
        None => game_rx.try_recv(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tfs_rust_common::Direction;

    fn game(conn: u32) -> GameCommand {
        GameCommand::Game {
            conn_id: ConnId(conn),
            packet: GamePacket::Move(Direction::North),
        }
    }

    fn conns(batch: &[GameCommand]) -> Vec<Option<u32>> {
        batch
            .iter()
            .map(|c| match c {
                GameCommand::Game { conn_id, .. } => Some(conn_id.0),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn same_wakeup_packets_run_in_slot_order() {
        // conn 7 holds slot 0, conn 3 slot 1, conn 9 has no slot any more.
        let slot = |c: ConnId| match c.0 {
            7 => Some(0),
            3 => Some(1),
            _ => None,
        };
        let mut batch = vec![game(9), game(3), game(7)];
        order_receive_batch(&mut batch, slot);
        assert_eq!(conns(&batch), vec![Some(7), Some(3), Some(9)]);
    }

    #[test]
    fn control_commands_keep_their_place() {
        let slot = |c: ConnId| Some(c.0);
        let mut batch = vec![
            game(2),
            game(1),
            GameCommand::PlayerDisconnect {
                conn_id: ConnId(1),
                display_effect: false,
                stop_fight: false,
            },
            game(5),
            game(4),
        ];
        order_receive_batch(&mut batch, slot);
        assert_eq!(
            conns(&batch),
            vec![Some(1), Some(2), None, Some(4), Some(5)]
        );
    }

    #[test]
    fn walk_followup_comes_from_held_packets_first() {
        let (_tx, mut rx) = tokio::sync::mpsc::channel(4);
        let mut pending = VecDeque::new();
        pending.push_back((Instant::now(), game(2)));
        pending.push_back((Instant::now(), game(1)));
        let next = next_walk_followup(ConnId(1), &mut pending, &mut rx);
        assert!(matches!(
            next,
            Ok(GameCommand::Game {
                conn_id: ConnId(1),
                ..
            })
        ));
        assert_eq!(pending.len(), 1);
    }

    #[test]
    fn held_non_walk_packet_blocks_coalescing() {
        let (_tx, mut rx) = tokio::sync::mpsc::channel(4);
        let mut pending = VecDeque::new();
        pending.push_back((
            Instant::now(),
            GameCommand::Game {
                conn_id: ConnId(1),
                packet: GamePacket::Ping,
            },
        ));
        let next = next_walk_followup(ConnId(1), &mut pending, &mut rx);
        assert!(matches!(next, Err(TryRecvError::Empty)));
        assert_eq!(pending.len(), 1);
    }
}
