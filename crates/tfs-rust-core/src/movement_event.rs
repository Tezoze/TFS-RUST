//! Corpus `MOVEMENTEVENT` after cylinder transfer (`moveuse.cc:2263-2287`).
//!
//! `moveuse.dat` Movement rules (not TFS tile `MoveEvent`): eternal lit
//! candelabrum 2927→2912, armed trap, dress-toggle rings. OTB has no flag bit
//! — match known type ids. Normal lit 2912 is ChangeUse only (stays lit on move).

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;

use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::ItemId;

/// Eternal (non-expiring) lit candelabrum — catalog id for corpus 2927.
const ITEM_CANDELABRUM_ETERNAL: ItemTypeId = ItemTypeId(2927);
/// Expiring lit candelabrum — catalog id for corpus 2912 (`Change(Obj1,2912)`).
const ITEM_CANDELABRUM_LIT: ItemTypeId = ItemTypeId(2912);
const ITEM_TRAP_ARMED: ItemTypeId = ItemTypeId(3482);
const ITEM_TRAP: ItemTypeId = ItemTypeId(3481);
const CONST_ME_POFF: u8 = 3;

/// The life ring: `Movement, IsType (Obj1,3052), IsDressed (Obj1) ->
/// ChangeAttribute(Obj1,SavedExpireTime,-2), Change(Obj1,3089,0)` (`moveuse.dat`).
const ITEM_LIFE_RING: ItemTypeId = ItemTypeId(3052);
/// `ChangeAttribute(Obj1,SavedExpireTime,-2)`, in milliseconds.
const LIFE_RING_SAVED_EXPIRE_CHANGE_MS: i32 = -2000;

impl GameWorld {
    /// After a successful Move/Create onto a container or tile cylinder.
    pub(crate) fn fire_movement_event(&mut self, item_id: ItemId) {
        let Some(ty) = self.items.get(item_id).map(|i| i.item_type) else {
            return;
        };
        // Corpus `moveuse.dat` Movement: eternal lit → expiring lit (stays lit).
        // Normal lit 2912 has ChangeUse only — Use toggles to 2911, Move does not.
        if ty == ITEM_CANDELABRUM_ETERNAL {
            self.change_item_type(item_id, ITEM_CANDELABRUM_LIT);
            return;
        }
        if ty == ITEM_TRAP_ARMED {
            let pos = self.movement_event_pos(item_id);
            self.change_item_type(item_id, ITEM_TRAP);
            if let Some(pos) = pos {
                self.broadcast_magic_effect(pos, CONST_ME_POFF);
            }
            return;
        }
        // The ring rules: `Movement, IsType (Obj1,<off>), IsDressed (Obj1) ->
        // Change(Obj1,<on>,0)` and `IsType (Obj1,<on>), !IsDressed (Obj1) ->
        // Change(Obj1,<off>,0)` (`moveuse.dat`). The item data carries each pair as
        // `transformequipto` / `transformdeequipto`.
        let dressed = self.item_is_dressed(item_id);
        let rule = |key: &str| {
            self.items_db
                .items
                .get(&ty)
                .and_then(|it| it.xml_attributes.get(key))
                .and_then(|v| v.parse::<u16>().ok())
                .filter(|&id| id > 0)
        };
        let target = if dressed {
            rule("transformequipto")
        } else {
            rule("transformdeequipto")
        };
        let Some(target) = target else {
            return;
        };
        if ty == ITEM_LIFE_RING && dressed {
            self.change_saved_expire_time_772(item_id, LIFE_RING_SAVED_EXPIRE_CHANGE_MS);
        }
        self.change_item_type(item_id, ItemTypeId(target));
    }

    /// moveuse `ChangeAttribute(Obj, SavedExpireTime, Amount)` (`moveuse.cc`
    /// `MOVEUSE_ACTION_CHANGEATTRIBUTE`): a value that would drop to 0 or below stays 0 when
    /// it was 0 (a fresh ring) and becomes 1 otherwise. `Change(Obj, Attribute, Value)`
    /// (`operate.cc`) announces nothing for this attribute but still runs
    /// `NotifyCreature`, which sends the owner's player data.
    fn change_saved_expire_time_772(&mut self, item_id: ItemId, amount_ms: i32) {
        let Some(item) = self.items.get_mut(item_id) else {
            return;
        };
        let old = item.attributes.as_ref().map_or(0, |a| a.get_duration_raw());
        let mut new = old.saturating_add(amount_ms);
        if new <= 0 {
            new = if old == 0 { 0 } else { 1000 };
        }
        item.set_duration(new);
        if let Some(cid) = self.item_holding_player(item_id) {
            self.send_player_stats(cid);
        }
    }

    fn movement_event_pos(&self, item_id: ItemId) -> Option<Position> {
        match self.items.get(item_id)?.parent {
            Some(Cylinder::Tile { pos }) => Some(pos),
            _ => self
                .creatures
                .get(self.item_holding_player(item_id)?)
                .map(|k| k.position()),
        }
    }

    fn item_holding_player(&self, item_id: ItemId) -> Option<crate::ids::CreatureId> {
        match self.items.get(item_id)?.parent {
            Some(Cylinder::Inventory { player_id, .. }) => Some(player_id),
            Some(Cylinder::Container { item_id: cid, .. }) => self.item_holding_player(cid),
            _ => None,
        }
    }

    /// moveuse `IsDressed` (`moveuse.cc` `MOVEUSE_CONDITION_ISDRESSED`): the object sits
    /// in its own `BodyPosition` slot. A ring in a hand is not dressed.
    fn item_is_dressed(&self, item_id: ItemId) -> bool {
        let Some(item) = self.items.get(item_id) else {
            return false;
        };
        let Some(Cylinder::Inventory { slot, .. }) = item.parent else {
            return false;
        };
        // Every object fits a hand, so the hands are never a body position here.
        if slot == 5 || slot == 6 || !(1..=10).contains(&slot) {
            return false;
        }
        self.items_db
            .items
            .get(&item.item_type)
            .is_some_and(|it| it.slot_position & (1 << (slot - 1)) != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cylinder::{Cylinder, CylinderFlags};
    use crate::item::Item;
    use crate::test_support::{ensure_walkable_tile, minimal_world};
    use std::sync::Arc;
    use tfs_rust_common::Position;

    fn register_types(world: &mut GameWorld, ids: &[u16]) {
        let db = Arc::make_mut(&mut world.items_db);
        for &id in ids {
            db.items.entry(ItemTypeId(id)).or_default();
        }
    }

    /// Regression: moving a lit candelabrum on the ground must not unlight it.
    /// `moveuse.dat` Movement is 2927→2912, not 2912→2911 (that is ChangeUse).
    #[test]
    fn lit_candelabrum_stays_lit_when_moved_on_ground() {
        let mut world = minimal_world();
        register_types(&mut world, &[2911, 2912, 2927]);
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, from, ItemTypeId(100));
        ensure_walkable_tile(&mut world.map, to, ItemTypeId(100));

        let iid = world.items.insert(Item::new_single(2912));
        world
            .internal_add_item_to_tile(from, iid, CylinderFlags::NONE)
            .expect("place lit candelabrum");
        assert_eq!(
            world.items.get(iid).map(|i| i.item_type),
            Some(ItemTypeId(2912))
        );

        world
            .internal_move_item(
                None,
                Cylinder::Tile { pos: from },
                Cylinder::Tile { pos: to },
                iid,
                1,
                CylinderFlags::NONE,
                None,
            )
            .expect("move on ground");
        assert_eq!(
            world.items.get(iid).map(|i| i.item_type),
            Some(ItemTypeId(2912)),
            "expiring lit candelabrum stays lit on move"
        );
    }

    #[test]
    fn eternal_candelabrum_becomes_expiring_on_tile_add() {
        let mut world = minimal_world();
        register_types(&mut world, &[2911, 2912, 2927]);
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
        let iid = world.items.insert(Item::new_single(2927));
        world
            .internal_add_item_to_tile(pos, iid, CylinderFlags::NONE)
            .expect("place eternal candelabrum");
        assert_eq!(
            world.items.get(iid).map(|i| i.item_type),
            Some(ItemTypeId(2912))
        );
    }
}
