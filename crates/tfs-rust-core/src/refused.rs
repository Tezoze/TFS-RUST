//! What to do when a world change is refused and the caller has no way to report it.
//!
//! Item and creature operations return `Result`. A caller deep inside a tile rule or a
//! decay step often cannot pass the refusal on, and 7.72 logs it and carries on in the
//! same places. [`LogRefused`] keeps that behaviour and leaves a trace of the refusal.
//! The two placement helpers cover the case where carrying on would leave an item in no
//! tile, container or slot: it would stay in the item table for ever.

use std::fmt::Debug;
use std::panic::Location;

use tfs_rust_common::Position;

use crate::cylinder::{Cylinder, CylinderFlags};
use crate::game_world::GameWorld;
use crate::ids::ItemId;

/// Log a refused operation and carry on.
pub(crate) trait LogRefused {
    /// Record the refusal at debug level with the caller's file and line.
    fn log_refused(self);
}

impl<T, E: Debug> LogRefused for Result<T, E> {
    #[track_caller]
    fn log_refused(self) {
        if let Err(reason) = self {
            let at = Location::caller();
            tracing::debug!(
                file = at.file(),
                line = at.line(),
                ?reason,
                "world change refused"
            );
        }
    }
}

impl GameWorld {
    /// Put an item that is in no cylinder onto a tile. A refused item is destroyed with its
    /// contents, so it does not stay in the item table without a place in the world.
    ///
    /// Returns whether the item is on the tile.
    #[track_caller]
    pub(crate) fn place_detached_item_or_destroy(
        &mut self,
        pos: Position,
        item_id: ItemId,
        flags: CylinderFlags,
    ) -> bool {
        match self.internal_add_item_to_tile(pos, item_id, flags) {
            Ok(_) => true,
            Err(reason) => {
                let at = Location::caller();
                tracing::warn!(
                    file = at.file(),
                    line = at.line(),
                    ?reason,
                    ?pos,
                    "tile refused a detached item; destroying it"
                );
                self.delete_item_tree(item_id);
                false
            }
        }
    }

    /// Move an item from one tile to another. When the destination refuses it the item goes
    /// back to the tile it came from, as a refused 7.72 `Move` leaves the object in place.
    ///
    /// Returns whether the item is on `to`.
    #[track_caller]
    pub(crate) fn move_tile_item_or_restore(
        &mut self,
        from: Position,
        to: Position,
        item_id: ItemId,
        flags: CylinderFlags,
    ) -> bool {
        self.note_item_move_for_house_save(
            None,
            &Cylinder::Tile { pos: from },
            &Cylinder::Tile { pos: to },
        );
        if let Err(reason) = self.detach_item_from_tile(from, item_id) {
            let at = Location::caller();
            tracing::debug!(
                file = at.file(),
                line = at.line(),
                ?reason,
                "world change refused"
            );
            return false;
        }
        if self.internal_add_item_to_tile(to, item_id, flags).is_ok() {
            return true;
        }
        self.place_detached_item_or_destroy(from, item_id, CylinderFlags::NO_LIMIT);
        false
    }
}

#[cfg(test)]
mod tests {
    use tfs_rust_common::Position;

    use crate::cylinder::CylinderFlags;
    use crate::item::Item;
    use crate::test_world::support::{beat_driven_test_world, ensure_walkable_tile};

    /// A move onto a position with no tile is refused: the item is back on its own tile,
    /// not left in the item table without a place.
    #[test]
    fn a_refused_tile_move_puts_the_item_back() {
        let mut world = beat_driven_test_world();
        let from = Position::new(100, 100, 7);
        let nowhere = Position::new(3, 3, 0);
        ensure_walkable_tile(&mut world.map, from, tfs_rust_common::ItemTypeId(150));
        assert!(world.map.get_tile(nowhere).is_none());
        let coin = world.items.insert(Item::new_single(2148));
        world
            .internal_add_item_to_tile(from, coin, CylinderFlags::NO_LIMIT)
            .expect("place coin");

        let moved = world.move_tile_item_or_restore(from, nowhere, coin, CylinderFlags::NONE);

        assert!(!moved);
        let tile = world.map.get_tile(from).expect("origin tile");
        assert!(
            tile.body().down_items().contains(&coin) || tile.body().top_items().contains(&coin)
        );
    }

    /// A new item that its tile refuses is freed.
    #[test]
    fn a_refused_detached_item_is_destroyed() {
        let mut world = beat_driven_test_world();
        let nowhere = Position::new(3, 3, 0);
        assert!(world.map.get_tile(nowhere).is_none());
        let baseline = world.items.len();
        let coin = world.items.insert(Item::new_single(2148));

        let placed = world.place_detached_item_or_destroy(nowhere, coin, CylinderFlags::NO_LIMIT);

        assert!(!placed);
        assert_eq!(world.items.len(), baseline);
    }
}
