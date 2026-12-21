//! 7.72 `TDUse` keeps the objects `ToDoUse` found when the packet came in.
//!
//! `CUseTwoObjects` -> `ToDoUse` resolves both objects with `GetObject` and stores their
//! `ObjectID`s (`cract.cc:1317-1355`). For a creature target that is the creature itself,
//! so a rune aimed at a monster hits it on whatever tile it has stepped to by the time the
//! use runs (after `Wait(100)` and the multiuse delay). If a bound object is gone,
//! `TCreature::Use` throws `DESTROYED` (`cract.c:499-500`), which `SendResult` answers
//! with no text (`sending.c:363`).

use crate::creature::todo::ActionObjectRef;
use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::return_value::ReturnValue;

impl GameWorld {
    /// Bind a map target of client type 99 to its creature at packet time: `GetObject`
    /// returns the first creature in the tile's object chain (`info.cc:412-427`).
    pub(crate) fn bind_use_target_creature(&self, target: ActionObjectRef) -> ActionObjectRef {
        if target.creature_id.is_some() || target.pos.x == 0xFFFF || target.sprite_id != 99 {
            return target;
        }
        let first = self
            .map
            .get_tile(target.pos)
            .and_then(|t| t.body().creatures().first().copied());
        ActionObjectRef {
            creature_id: first,
            ..target
        }
    }

    /// Where a bound creature target is now. `Err` when it no longer exists (`Use` on a
    /// deleted object throws `DESTROYED`, `cract.c:500`).
    pub(crate) fn rebind_use_target_creature(
        &self,
        target: ActionObjectRef,
    ) -> Result<ActionObjectRef, ReturnValue> {
        let Some(c) = target.creature_id else {
            return Ok(target);
        };
        let _: CreatureId = c;
        match self.creatures.get(c) {
            Some(k) => Ok(ActionObjectRef {
                pos: k.position(),
                ..target
            }),
            None => Err(ReturnValue::Destroyed),
        }
    }

    /// Where the bound Obj1 is now, as the wire reference the executor resolves. A type
    /// change keeps the object (`Change` keeps its `ObjectID`), so a second pull of a
    /// lever that was pulled meanwhile acts on the lever as it is now. `Err` when the
    /// object is gone (`DESTROYED`, `cract.c:499`).
    pub(crate) fn rebind_use_object(
        &self,
        cid: CreatureId,
        bound: Option<ItemId>,
        obj: ActionObjectRef,
    ) -> Result<ActionObjectRef, ReturnValue> {
        let Some(item_id) = bound else {
            return Ok(obj);
        };
        // A 7.8 hotkey names a type, not an object: the executor finds a carried one by
        // type (`Game::internalGetThing`). Rebinding it to a slot or window reference lost
        // the hotkey line and refused objects in a container no window shows.
        if crate::lua::scope::is_hotkey_use_position(obj.pos) {
            return Ok(obj);
        }
        let item = self.items.get(item_id).ok_or(ReturnValue::Destroyed)?;
        let sprite_id = self.items_db.wire_id_for_server(item.item_type);
        match item.parent {
            Some(Cylinder::Tile { pos }) => {
                let stack_pos = self
                    .map
                    .get_tile(pos)
                    .and_then(|t| t.get_item_stack_pos(item_id))
                    .unwrap_or(obj.stack_pos);
                Ok(ActionObjectRef {
                    pos,
                    stack_pos,
                    sprite_id,
                    ..obj
                })
            }
            _ => self
                .wire_action_ref_for_item(cid, item_id, sprite_id)
                .ok_or(ReturnValue::NotPossible),
        }
    }
}
