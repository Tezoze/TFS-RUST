//! Per-connection cap on game packets queued for the game thread (audit H4).
//!
//! 772 reads one packet per connection and waits for the game thread's ACK before
//! reading the next (`communication.cc:1132`, `receiving.cc:1799-1801`). Before this
//! gate every connection could queue as many packets as the shared game lane holds, so
//! one flooding client filled the lane and whichever *other* reader found it full was
//! shed. Now a reader holds at most [`MAX_GAME_PACKETS_IN_FLIGHT`] packets in the lane
//! and pauses reading (TCP backpressure) until the game loop handles one.
//!
//! The cap is 2, not 1: the loop coalesces a turn or stop-auto-walk with the walk packet
//! right behind it (`game_loop.rs` `handle_game_packet`), which needs both in the lane.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::Notify;

use tfs_rust_common::ConnId;

/// Game packets one connection may have queued for the game thread.
pub const MAX_GAME_PACKETS_IN_FLIGHT: usize = 2;

#[derive(Debug, Default)]
pub struct ConnIngressSlot {
    in_flight: AtomicUsize,
    freed: Notify,
}

impl ConnIngressSlot {
    /// Wait until this connection may queue another packet, then take the slot.
    pub async fn acquire(&self) {
        loop {
            let n = self.in_flight.load(Ordering::Acquire);
            if n < MAX_GAME_PACKETS_IN_FLIGHT {
                if self
                    .in_flight
                    .compare_exchange(n, n + 1, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                {
                    return;
                }
                continue;
            }
            // `notify_one` stores a permit when nobody waits, so a release between the
            // load above and this await is not lost.
            self.freed.notified().await;
        }
    }

    /// Give a slot back (packet handled by the game loop, or never sent).
    pub fn release(&self) {
        let mut n = self.in_flight.load(Ordering::Acquire);
        while n > 0 {
            match self
                .in_flight
                .compare_exchange(n, n - 1, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => break,
                Err(cur) => n = cur,
            }
        }
        self.freed.notify_one();
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight.load(Ordering::Acquire)
    }
}

/// Slots for every live game connection.
#[derive(Debug, Default)]
pub struct IngressGate {
    slots: Mutex<HashMap<ConnId, Arc<ConnIngressSlot>>>,
}

impl IngressGate {
    pub fn slot(&self, conn_id: ConnId) -> Arc<ConnIngressSlot> {
        let mut g = self
            .slots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        g.entry(conn_id).or_default().clone()
    }

    /// Game loop handled a packet from `conn_id`.
    pub fn release(&self, conn_id: ConnId) {
        let slot = {
            let g = self
                .slots
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            g.get(&conn_id).cloned()
        };
        if let Some(s) = slot {
            s.release();
        }
    }

    /// Connection closed: forget its slot.
    pub fn remove(&self, conn_id: ConnId) {
        let mut g = self
            .slots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        g.remove(&conn_id);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn reader_pauses_at_cap_until_game_loop_releases() {
        let gate = Arc::new(IngressGate::default());
        let conn = ConnId(9);
        let slot = gate.slot(conn);
        for _ in 0..MAX_GAME_PACKETS_IN_FLIGHT {
            slot.acquire().await;
        }
        let blocked = tokio::time::timeout(Duration::from_millis(50), slot.acquire()).await;
        assert!(blocked.is_err(), "reader must wait at the cap");

        let g2 = gate.clone();
        let waiter = tokio::spawn(async move { g2.slot(conn).acquire().await });
        tokio::time::sleep(Duration::from_millis(10)).await;
        gate.release(conn);
        tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .expect("release must wake the reader")
            .unwrap();
        assert_eq!(slot.in_flight(), MAX_GAME_PACKETS_IN_FLIGHT);
    }

    #[test]
    fn release_never_underflows() {
        let gate = IngressGate::default();
        let conn = ConnId(1);
        let slot = gate.slot(conn);
        gate.release(conn);
        assert_eq!(slot.in_flight(), 0);
    }
}
