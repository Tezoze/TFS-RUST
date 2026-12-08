//! 7.72 `CheckVisibility` (`receiving.cc:46-61`): `CMoveObject`, `CUseObject` and
//! `CUseTwoObjects` drop a packet without an answer when a map coordinate in it is not on
//! the player's screen (`TConnection::IsVisible`, `connections.cc:357-378`), before
//! anything is queued (`receiving.cc:267-270`, `:415-417`, `:463-466`).

use tfs_rust_common::Position;

use crate::game_world::GameWorld;
use crate::ids::CreatureId;

impl GameWorld {
    /// Whether every map coordinate (`x != 0xFFFF`) of a packet is on `cid`'s screen.
    pub(crate) fn packet_positions_visible(&self, cid: CreatureId, positions: &[Position]) -> bool {
        positions
            .iter()
            .all(|&pos| pos.x == 0xFFFF || self.can_see_position(cid, pos))
    }
}
