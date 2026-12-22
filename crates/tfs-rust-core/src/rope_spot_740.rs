//! 7.4: a creature or an item on a rope spot blocks it (`docs/740.md`).
//!
//! The 7.72 `Tibia.dat` marks rope spots as force-use, so that client names the ground as the
//! target whatever lies on it, and `CheckTopMultiuseObject` accepts it (`operate.cc:404`). The
//! server has to refuse a covered spot itself.
//!
//! What counts is what the player saw on the click: a rope used just as a bag lands still
//! works. The packet can reach the server after the bag did, so an item that landed at most
//! [`UNSEEN_MS`] ago does not block yet. Nothing is checked again when the rope is used.

use tfs_rust_common::Position;

use crate::game_world::GameWorld;
use crate::ids::ItemId;

/// Time for the item to show on the player's screen and for the click to come back. An
/// estimate, not a 7.4 value.
const UNSEEN_MS: u64 = 250;

impl GameWorld {
    pub(crate) fn is_rope_spot(&self, pos: Position) -> bool {
        self.map
            .get_tile(pos)
            .and_then(|t| t.body().ground)
            .is_some_and(|g| self.tool_ids.rope_spots.contains(&g.get()))
    }

    /// Remembers when an item landed on a rope spot.
    pub(crate) fn note_rope_spot_landing(&mut self, pos: Position, item: ItemId) {
        if !self.mechanics.profile.rope_spots_can_be_blocked || !self.is_rope_spot(pos) {
            return;
        }
        let now = self.clock.server_ms;
        self.rope_spot_landings
            .retain(|&(_, at)| at + UNSEEN_MS >= now);
        self.rope_spot_landings.push((item, now));
    }

    /// A rope spot with something on it that the player could see when they clicked.
    pub(crate) fn rope_spot_blocked_740(&self, pos: Position) -> bool {
        if !self.mechanics.profile.rope_spots_can_be_blocked || !self.is_rope_spot(pos) {
            return false;
        }
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let just_landed = |id: ItemId| {
            self.rope_spot_landings
                .iter()
                .any(|&(item, at)| item == id && at + UNSEEN_MS >= self.clock.server_ms)
        };
        !tile.body().creatures().is_empty()
            || tile
                .body()
                .down_items()
                .iter()
                .any(|&id| !self.item_is_cip_priority_bottom(id) && !just_landed(id))
    }
}
