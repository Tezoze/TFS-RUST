//! The one `UseLiquidContainer` outcome (`moveuse.c`) the fluid Lua cannot give: an empty
//! liquid container used on something that is neither a liquid source nor the user
//! throws `NOTUSABLE`, which the use's `RESULT` catch answers with "You cannot use this
//! object." and a `ToDoYield`. Filling, pouring over, drinking and spilling stay in
//! `data/scripts/actions/other/fluids.lua`, which runs after this check.

use tfs_rust_common::Position;

use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::return_value::ReturnValue;

impl GameWorld {
    /// `Err(CannotUseThisObject)` when `UseLiquidContainer` would throw `NOTUSABLE`.
    pub(crate) fn liquid_container_not_usable_772(
        &self,
        cid: CreatureId,
        item_id: ItemId,
        target_item: Option<ItemId>,
        target_creature: Option<CreatureId>,
        to: Position,
    ) -> Result<(), ReturnValue> {
        let Some(item) = self.items.get(item_id) else {
            return Ok(());
        };
        let Some(it) = self.items_db.items.get(&item.item_type) else {
            return Ok(());
        };
        if !it.is_fluid_container() || item.get_sub_type(it) != 0 || to.x == 0xFFFF {
            return Ok(());
        }
        // `Dest.getFlag(LIQUIDSOURCE)` fills the empty container.
        let dest_is_source = target_item
            .and_then(|t| self.items.get(t))
            .and_then(|t| self.items_db.items.get(&t.item_type))
            .is_some_and(|t| t.fluid_source != 0);
        if dest_is_source {
            return Ok(());
        }
        // The user, as the target or anywhere on the target's field, drinks: an empty
        // container just returns.
        let dest_is_self = target_creature == Some(cid)
            || self
                .map
                .get_tile(to)
                .is_some_and(|t| t.body().creatures().contains(&cid));
        if dest_is_self {
            return Ok(());
        }
        Err(ReturnValue::CannotUseThisObject)
    }
}
