//! Per-connection state of the game world, keyed by [`ConnId`].
//!
//! Every map here is keyed by a connection (or maps to one), so a closed connection must leave
//! none of them holding its id; `login_logout_churn_leaves_no_per_connection_state`
//! (`game_loop_disconnect_tests.rs`) checks that over 200 login and logout cycles.
//!
//! C++ reference: `connections.cc` `TConnection` (state, `KnownCreatureTable`, timestamps).

use std::collections::{HashMap, HashSet};

use rustc_hash::{FxHashMap, FxHashSet};
use tfs_rust_common::ConnId;
use tfs_rust_net::creature_known::KnownCreatureTable;

use crate::game_world::OutgoingPacket;
use crate::ids::CreatureId;

/// Connection state owned by [`crate::game_world::GameWorld`]. Game-thread only.
#[derive(Default)]
pub struct Sessions {
    /// TCP connection → logged-in player (`conn_id` from `tfs-rust-net`).
    pub conn_to_creature: FxHashMap<ConnId, CreatureId>,
    /// Reverse index of [`Self::conn_to_creature`] — `CreatureId → ConnId`.
    /// Maintained by `GameWorld::register_conn_mapping` / `unregister_conn_mapping`
    /// so spatial fan-out (`spectator_conns_via_grid`, audit #4) can resolve a creature's
    /// connection in O(1) instead of scanning all online players.
    pub creature_to_conn: FxHashMap<CreatureId, ConnId>,
    /// `CONNECTION_LOGIN` sockets not yet mapped to a creature (`connections.cc:42–44`).
    pub(crate) login_pending: HashSet<ConnId>,
    /// 772 `CONNECTION_DEAD` — set on player death (`connections.cc` `TConnection::Die`).
    /// Survives `remove_creature` so OK→`CL_CMD_LOGOUT` still finalizes the TCP session
    /// after the body is gone. Cleared on disconnect.
    pub dead: HashSet<ConnId>,
    /// Keepalive / kick stamps for [`Self::dead`] (`connections.cc:21-38`).
    pub(crate) dead_state: HashMap<ConnId, crate::connections::DeadConnState>,
    /// `CONNECTION_LOGOUT` round stamp — `connections.cc:294` `TimeStamp = RoundNr + Delay`.
    pub(crate) logout_at_round: HashMap<ConnId, u32>,
    /// Idle-kick / dead-connection disconnects queued from `process_connections`.
    /// Bed sleep uses the same queue (`BedItem::sleep` → `kickPlayer`): the beat drain
    /// saves the player and closes TCP.
    /// `(ConnId, stop_fight)` — idle kick uses `stop_fight=true`, command-timeout uses `false`
    /// (`connections.cc:35-38`).
    pub(crate) idle_kicks: Vec<(ConnId, bool)>,
    /// Per-connection outgoing payloads queued on the game thread; drained each tick (`flush_output_buffers`).
    pub outgoing: FxHashMap<ConnId, Vec<OutgoingPacket>>,
    /// `TConnection::KnownCreatureTable` — must persist across `0x64` / move strips (`connections.cc`).
    pub known_creatures: FxHashMap<ConnId, KnownCreatureTable>,
    /// Wire ids this conn received with a full `AddCreature` block (map `known=false` or `0x6A`).
    /// Prevents `known=true` short encoding before the client has outfit/name data.
    pub fully_sent: FxHashMap<ConnId, FxHashSet<u32>>,
    /// Wire ids whose sprite is on this client's map right now.
    ///
    /// The known table keeps a creature after the map shift drops the column.
    /// A later `0x6D` then names an empty tile (`Communication.cpp` `bug0000017`).
    pub(crate) on_client: FxHashMap<ConnId, FxHashSet<u32>>,
    /// Reverse of [`Self::known_creatures`] — `AnnounceChangedCreature` knowers.
    pub(crate) conns_by_known_wire: FxHashMap<u32, FxHashSet<ConnId>>,
    /// 8.60: the client's attack / follow counter, last value it sent with `0xA1` / `0xA2`.
    /// `0xA3` echoes it, and the client clears its target only for 0 or its current counter
    /// (`CLIENT_860_RECV.md` 0x4122d0), so a cancel never clears a newer pick.
    pub(crate) attack_sequence: FxHashMap<ConnId, u32>,
}
