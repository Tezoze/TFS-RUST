//! 772 connection slots: the order in which `ReceiveData` serves connections.
//!
//! 772 keeps connections in a fixed array. A new connection takes the lowest free entry
//! (`AssignFreeConnection`, `connections.cc:504-516`) and keeps it until the connection is
//! freed. `ReceiveData` walks that array from entry 0 (`GetFirstConnection` /
//! `GetNextConnection`, `connections.cc:518-534`; `receiving.cc:1796-1812`), so packets
//! that wait for the game thread together run in slot order, not in arrival order.
//!
//! Rust connection ids only grow, so the slot is tracked here: taken at accept, given back
//! when the connection task ends.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tfs_rust_common::ConnId;

#[derive(Debug, Default)]
struct SlotTable {
    used: Vec<bool>,
    by_conn: HashMap<ConnId, u32>,
}

/// Lowest-free-slot table shared by the acceptor and the game loop.
#[derive(Debug, Default)]
pub struct ConnSlots {
    table: Mutex<SlotTable>,
}

impl ConnSlots {
    /// Give `conn_id` the lowest free slot. The slot is freed when the guard drops.
    pub fn assign(self: &Arc<Self>, conn_id: ConnId) -> ConnSlotGuard {
        let mut t = self
            .table
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let slot = match t.used.iter().position(|u| !u) {
            Some(i) => i,
            None => {
                t.used.push(false);
                t.used.len() - 1
            }
        };
        t.used[slot] = true;
        let slot = slot as u32;
        t.by_conn.insert(conn_id, slot);
        ConnSlotGuard {
            slots: Arc::clone(self),
            conn_id,
        }
    }

    /// The slot of a live connection.
    pub fn slot_of(&self, conn_id: ConnId) -> Option<u32> {
        let t = self
            .table
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        t.by_conn.get(&conn_id).copied()
    }

    fn release(&self, conn_id: ConnId) {
        let mut t = self
            .table
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(slot) = t.by_conn.remove(&conn_id)
            && let Some(u) = t.used.get_mut(slot as usize)
        {
            *u = false;
        }
    }
}

/// Holds a connection's slot; frees it on drop (772 `TConnection::Free`).
#[derive(Debug)]
pub struct ConnSlotGuard {
    slots: Arc<ConnSlots>,
    conn_id: ConnId,
}

impl Drop for ConnSlotGuard {
    fn drop(&mut self) {
        self.slots.release(self.conn_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_connection_takes_lowest_free_slot() {
        let slots = Arc::new(ConnSlots::default());
        let a = slots.assign(ConnId(10));
        let b = slots.assign(ConnId(11));
        assert_eq!(slots.slot_of(ConnId(10)), Some(0));
        assert_eq!(slots.slot_of(ConnId(11)), Some(1));
        drop(a);
        assert_eq!(slots.slot_of(ConnId(10)), None);
        let _c = slots.assign(ConnId(12));
        assert_eq!(slots.slot_of(ConnId(12)), Some(0));
        drop(b);
        let _d = slots.assign(ConnId(13));
        assert_eq!(slots.slot_of(ConnId(13)), Some(1));
    }
}
