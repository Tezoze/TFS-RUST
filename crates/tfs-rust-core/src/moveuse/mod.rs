//! Native ports of the `moveuse.dat` conditions and actions (`moveuse.cc`), and the hooks
//! that hand 7.72 move/use events to the generated rules in `data/scripts/item_rules/`.
//!
//! The rules themselves are Lua (`tfs-rust-lua` `moveuse`); each `e:method(...)` they call
//! lands in [`GameWorld::moveuse_condition`] or [`GameWorld::moveuse_action`], one match arm
//! per `CheckCondition` / `ExecuteAction` case.

mod actions;
mod conditions;
mod objects;
mod player_actions;
mod tile_events;

use tfs_rust_lua::moveuse::{MoveUseKind, MoveUseObject, MoveUseObjects};

use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use slotmap::Key;

pub(crate) use objects::MoveUseThing;

/// `UseObject` / `UseObjects` (`moveuse.cc:2213-2260`): run the `Use` rules (no second
/// object) or `MultiUse` rules for `item`. `None` when `item`'s type has no rules of that
/// kind, so the caller falls through to its other handlers; `Some(false)` is 7.72's
/// `NOTUSABLE` (rules exist, none matched).
pub(crate) fn try_use_event(
    world: &mut GameWorld,
    user: CreatureId,
    item: ItemId,
    target: Option<MoveUseThing>,
) -> Option<bool> {
    let item_type = world.items.get(item)?.item_type;
    let kind = if target.is_some() {
        MoveUseKind::MultiUse
    } else {
        MoveUseKind::Use
    };
    if !world.events.has_moveuse(kind, item_type) {
        return None;
    }
    let objects = MoveUseObjects {
        user: MoveUseObject::Creature(user.data().as_ffi()),
        obj1: MoveUseObject::Item(item.data().as_ffi()),
        obj2: target.map_or(MoveUseObject::None, MoveUseThing::to_object),
        temp: MoveUseObject::None,
    };
    crate::lua::lend::with_script_world(world, |events| {
        events.dispatch_moveuse(kind, item_type, objects)
    })
}
