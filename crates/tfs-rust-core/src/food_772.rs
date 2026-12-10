//! 7.72 `UseFood` (`moveuse.cc:1815-1848`): a FOOD object adds `Nutrition * 12` seconds to
//! the `SKILL_FED` timer, or throws `FEDUP` ("You are full.") when that would pass the
//! maximum, which the use's `RESULT` catch answers with a yield.
//!
//! Runs natively before the action scripts, so `data/scripts/actions/other/food.lua` no
//! longer handles these types.

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::refused::LogRefused;
use crate::return_value::ReturnValue;
use tfs_rust_common::ItemTypeId;

/// `Nutrition` of every 7.72 FOOD type (objects.srv `Flags` has `Food`).
const NUTRITION_772: &[(u16, u32)] = &[
    (3250, 8),
    (3577, 15),
    (3578, 12),
    (3579, 10),
    (3580, 17),
    (3581, 4),
    (3582, 30),
    (3583, 60),
    (3584, 5),
    (3585, 6),
    (3586, 13),
    (3587, 8),
    (3588, 1),
    (3589, 18),
    (3590, 1),
    (3591, 2),
    (3592, 9),
    (3593, 20),
    (3594, 17),
    (3595, 8),
    (3596, 6),
    (3597, 9),
    (3598, 2),
    (3599, 2),
    (3600, 10),
    (3601, 3),
    (3602, 8),
    (3606, 6),
    (3607, 9),
    (3723, 9),
    (3724, 4),
    (3725, 22),
    (3726, 30),
    (3727, 9),
    (3728, 6),
    (3729, 12),
    (3730, 3),
    (3731, 36),
    (3732, 5),
];

/// `Nutrition` of a 7.72 food type, `None` for anything else.
pub(crate) fn nutrition_772(type_id: ItemTypeId) -> Option<u32> {
    NUTRITION_772
        .iter()
        .find(|(t, _)| *t == type_id.get())
        .map(|(_, n)| *n)
}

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
        let ffi = slotmap::Key::data(&item_id).as_ffi();
        self.lua_script_item_remove(ffi, 1).log_refused();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::nutrition_772;
    use tfs_rust_common::ItemTypeId;

    #[test]
    fn nutrition_table_matches_objects_srv_samples() {
        assert_eq!(nutrition_772(ItemTypeId(3582)), Some(30));
        assert_eq!(nutrition_772(ItemTypeId(3583)), Some(60));
        assert_eq!(nutrition_772(ItemTypeId(3031)), None);
    }
}
