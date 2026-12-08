//! 7.72 `CheckTopMoveObject` (`operate.cc:296-341`): a player may only move the top move
//! object of a map tile.
//!
//! The walk goes down the tile's object chain (ground, bottom items, top items, creatures,
//! then low items) and keeps a best candidate: the first object, then any later movable
//! object, except that once a creature is best only a non-creature replaces it. It stops
//! after the first low-priority object. So a movable low item on top hides the creatures
//! under it (a player standing on parcels cannot be pushed), while an unmovable low item on
//! top (a field dropped on the parcels) ends the walk early and leaves the creature as the
//! top move object.

use tfs_rust_common::Position;

use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::thing::Thing;

impl GameWorld {
    /// The top move object of the tile at `pos`, skipping `ignore`. `None` when the tile
    /// is missing or empty. The ground counts as an unmovable first object.
    pub(crate) fn top_move_object_772(
        &self,
        pos: Position,
        ignore: Option<ItemId>,
    ) -> Option<Thing> {
        let body = self.map.get_tile(pos)?.body();
        let movable = |id: ItemId| {
            self.items
                .get(id)
                .and_then(|i| self.items_db.items.get(&i.item_type))
                .is_some_and(|t| t.moveable())
        };
        let mut best: Option<Thing> = None;
        let mut best_is_creature = false;
        // `Best == NONE` takes the first object whatever it is; the ground is one even
        // when it has no item of its own.
        let ground_first = body.ground.is_some() || body.ground_item.is_some();
        let mut has_first = ground_first;
        if let Some(g) = body.ground_item {
            best = Some(Thing::Item(g));
        }
        let mut consider = |thing: Thing, is_creature: bool, unmove: bool| {
            if !has_first || (!unmove && (!best_is_creature || !is_creature)) {
                best = Some(thing);
                best_is_creature = is_creature;
                has_first = true;
            }
        };
        let bottoms = body
            .down_items()
            .iter()
            .rev()
            .copied()
            .filter(|&id| self.item_is_cip_priority_bottom(id));
        for id in bottoms.chain(body.top_items().iter().copied()) {
            if ignore != Some(id) {
                consider(Thing::Item(id), false, !movable(id));
            }
        }
        for &c in body.creatures() {
            consider(Thing::Creature(c), true, false);
        }
        // `GetObjectPriority(Help) == PRIORITY_LOW` ends the walk after that object.
        if let Some(low) = body
            .down_items()
            .iter()
            .copied()
            .filter(|&id| !self.item_is_cip_priority_bottom(id))
            .find(|&id| ignore != Some(id))
        {
            consider(Thing::Item(low), false, !movable(low));
        }
        best
    }

    /// `CheckTopMoveObject` for a player moving a creature on the map: `false` means
    /// `NOTACCESSIBLE`. A player dragging himself is never refused.
    pub(crate) fn creature_is_top_move_object(
        &self,
        actor: CreatureId,
        moving: CreatureId,
        pos: Position,
    ) -> bool {
        if actor == moving {
            return true;
        }
        self.top_move_object_772(pos, None) == Some(Thing::Creature(moving))
    }
}

/// **772 deviation (approved by Tezoze):** pushing another creature up a floor is refused.
/// In 7.72 it only happens through the parcels-plus-field bug (see the module docs).
pub(crate) fn push_up_a_floor_blocked(
    actor: CreatureId,
    moving: CreatureId,
    from: Position,
    to: Position,
) -> bool {
    actor != moving && to.z < from.z
}
