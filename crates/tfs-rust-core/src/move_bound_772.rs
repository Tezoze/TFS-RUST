//! 7.72 `TDMove` keeps the object `ToDoMove` found when the packet came in.
//!
//! `CMoveObject` -> `ToDoMove` resolves the object with `GetObject` and stores its
//! `ObjectID` (`cract.cc:1182-1231`); the move runs after a wait (100 ms, 1000 ms for a
//! creature) and `TCreature::Move` acts on that object wherever it is by then
//! (`cract.cc:823-826`, `:470`). If it is gone, `Move` throws `NOTACCESSIBLE`; if it is no
//! longer within reach, `CheckMoveObject` does (`operate.cc:418-425`
//! `ObjectAccessible(CreatureID, Obj, 1)`). So a monster that steps aside during the wait
//! is still pushed, from its new tile.

use crate::creature::todo::ActionObjectRef;
use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::thing::Thing;

impl GameWorld {
    /// Where the bound object is now, as a wire reference `player_move_thing` resolves,
    /// or `None` when `Move` would throw (`NOTACCESSIBLE`).
    pub(crate) fn rebind_bound_move_object(
        &self,
        cid: CreatureId,
        bound: Thing,
        obj: ActionObjectRef,
    ) -> Option<ActionObjectRef> {
        match bound {
            Thing::Creature(target) => {
                let pos = self.creatures.get(target)?.position();
                if !self.object_in_range(cid, pos, 1) {
                    return None;
                }
                Some(ActionObjectRef { pos, ..obj })
            }
            Thing::Item(item_id) => match self.items.get(item_id)?.parent? {
                Cylinder::Tile { pos } => {
                    if !self.object_accessible(cid, pos, item_id, 1) {
                        return None;
                    }
                    Some(ActionObjectRef { pos, ..obj })
                }
                // In the player's own inventory or an open container of theirs.
                Cylinder::Container { .. } | Cylinder::Inventory { .. } => {
                    self.wire_action_ref_for_item(cid, item_id, obj.sprite_id)
                }
            },
        }
    }
}
