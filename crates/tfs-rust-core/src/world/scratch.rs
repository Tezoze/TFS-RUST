//! Reusable game-thread buffers.
//!
//! They only keep allocated capacity between passes (GL-4 / IDLE-3); no game state lives here,
//! so a pass may `std::mem::take` a buffer and must give it back empty.

use std::cell::RefCell;

use tfs_rust_common::ConnId;

use crate::ids::CreatureId;

/// Scratch buffers owned by [`crate::game_world::GameWorld`]. Game-thread only.
pub struct WorldScratch {
    /// Reusable 772 `TShortway` search buffer — game thread only (`pathfinding.rs`).
    pub(crate) tshortway: RefCell<crate::pathfinding::TShortwayScratch>,
    /// Game-thread scratch `Vec`s — GL-4 / IDLE-3 (reuse capacity across periodic passes).
    pub(crate) creature_ids: Vec<CreatureId>,
    pub(crate) stats_dirty: Vec<CreatureId>,
    pub(crate) pk_marks: Vec<CreatureId>,
    pub(crate) dead: Vec<CreatureId>,
    pub(crate) spectators: Vec<CreatureId>,
    /// IDLE-3: temporary buffer for one-floor sector collect before gen-dedup into `spectators`.
    pub(crate) sector_buf: Vec<CreatureId>,
    /// IDLE-3: generation-stamped spectator dedup (avoids sort+dedup across Z / old+new).
    pub(crate) spectator_seen: rustc_hash::FxHashMap<CreatureId, u32>,
    pub(crate) spectator_gen: u32,
    /// Grid player ids for one spectator-conn collect. Separate from `spectators`,
    /// which the monster fan-out holds across a step.
    pub(crate) grid_players: Vec<CreatureId>,
    /// Old+new viewport connection ids for one move broadcast.
    pub(crate) conn_ids: Vec<ConnId>,
    /// Phase grid of one `search_spawn_field` call (up to 61 x 61 cells).
    pub(crate) spawn_phases: Vec<i32>,
    /// Tests fix the pack `math.random(1, 3)` roll of a tool use.
    #[cfg(test)]
    pub(crate) force_dice_1_3: Option<u32>,
}

impl Default for WorldScratch {
    fn default() -> Self {
        Self {
            tshortway: RefCell::new(crate::pathfinding::TShortwayScratch::new()),
            creature_ids: Vec::new(),
            stats_dirty: Vec::new(),
            pk_marks: Vec::new(),
            dead: Vec::new(),
            spectators: Vec::new(),
            sector_buf: Vec::new(),
            spectator_seen: rustc_hash::FxHashMap::default(),
            spectator_gen: 0,
            grid_players: Vec::new(),
            conn_ids: Vec::new(),
            spawn_phases: Vec::new(),
            #[cfg(test)]
            force_dice_1_3: None,
        }
    }
}
