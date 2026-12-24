//! 7.4 box climbing: a player steps onto a stack at most one box higher than their own
//! (docs/740.md). Since 7.5 the height of a stack only matters for climbing a floor.

use tfs_rust_common::Position;

use super::walk_tile::tile_get_height;
use crate::game_world::GameWorld;

/// `GetHeight` of one box, crate or parcel (`objects.srv` Elevation).
const ONE_BOX: i32 = 8;
/// Four boxes: the client draws no stack higher, and from there every stack can be stepped onto.
const TOP_OF_STACK: i32 = 4 * ONE_BOX;

/// Whether a player at `from` cannot step onto `to`, on the same floor, for its height.
pub(crate) fn stack_too_high(world: &GameWorld, from: Position, to: Position) -> bool {
    if !world.mechanics.profile.climb_one_box_at_a_time {
        return false;
    }
    let own = tile_get_height(world, from);
    own < TOP_OF_STACK && tile_get_height(world, to) > own + ONE_BOX
}
