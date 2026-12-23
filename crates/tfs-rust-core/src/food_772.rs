//! 7.72 `UseFood` (`moveuse.cc:1815-1848`): a FOOD object adds `Nutrition * 12` seconds to
//! the `SKILL_FED` timer, or throws `FEDUP` ("You are full.") when that would pass the
//! maximum, which the use's `RESULT` catch answers with a yield.
//!
//! What feeds and for how long is in `defs/foods.lua` ([`crate::foods`]).

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::refused::LogRefused;
use crate::return_value::ReturnValue;

impl GameWorld {
    /// `UseFood(CreatureID, Obj)` (`moveuse.cc:1840-1847`).
    pub(crate) fn use_food_772(
        &mut self,
        cid: CreatureId,
        item_id: ItemId,
        nutrition: u32,
    ) -> Result<(), ReturnValue> {
        let Some(CreatureKind::Player(p)) = self.creatures.get(cid) else {
            return Err(ReturnValue::NotPossible);
        };
        let food_time = nutrition * 12;
        let current = p.food_remaining;
        if current + food_time > crate::game_world::inventory::MAX_FOOD {
            return Err(ReturnValue::YouAreFull);
        }
        if let Some(CreatureKind::Player(p)) = self.creatures.get_mut(cid) {
            p.food_remaining = current + food_time;
        }
        // `Delete(Obj, 1)`.
        self.remove_item_count(item_id, 1).log_refused();
        Ok(())
    }
}
