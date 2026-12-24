//! Corpus `Collision` rules for an object that lands on a tile holding a trap
//! (`moveuse.cc` `CollisionEvent`, called at the end of `operate.cc` `Move`, `Create` and
//! `Merge`).
//!
//! `moveuse.dat`:
//! - `:1528` `Collision, IsType (Obj1,3482) -> Change(Obj1,3481,0), Effect(Obj1,3)`
//! - `:1530` `Collision, IsType (Obj1,3944) -> Change(Obj1,3945,0), Effect(Obj1,3)`
//! - `:1018`-`:1021` `Collision, IsType (Obj1,1718..1721) -> Delete(Obj2), Effect(Obj1,2)`
//! - `:1509`-`:1515` `Collision, IsType (Obj1, harmless field) -> Effect(Obj2,3)`
//!
//! `Obj1` is the trap already on the tile and `Obj2` the object that arrived, so any object
//! springs an armed bear trap or jungle maw. A creature entering the tile is a step, not this
//! path (`creature_collision_772.rs`).

use tfs_rust_common::ItemTypeId;

use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::ItemId;
use crate::refused::LogRefused;

/// Armed trap → sprung trap.
const SPRING: &[(u16, u16)] = &[
    (3482, 3481), // bear trap
    (3944, 3945), // jungle maw
];
const CONST_ME_POFF: u8 = 3;
/// Waterfall objects of the "Liquid Deletions" rules that the item data does not mark
/// as a trash holder.
const WATERFALLS: [u16; 4] = [1718, 1719, 1720, 1721];
const EFFECT_LOSE_ENERGY: u8 = 2;

impl GameWorld {
    /// Run the trap `Collision` rules for every object that shares a map tile with `arrived`.
    pub(crate) fn item_collision_772(&mut self, arrived: ItemId) {
        let Some(Cylinder::Tile { pos }) = self.items.get(arrived).and_then(|i| i.parent) else {
            return;
        };
        // `moveuse.dat` mailbox rule `Collision, IsType(Obj1, mailbox) -> SendMail(Obj2)`
        // (`moveuse.cc:600-660` `SendMail`), run after `NotifyCreature` like every
        // collision of a `Move` (`operate.cc:1448-1455`).
        if self
            .map
            .get_tile(pos)
            .is_some_and(|t| t.body().flags & crate::tile::flags::MAILBOX != 0)
        {
            self.apply_mailbox_send(pos, arrived);
            return;
        }
        // `:1018`-`:1021` `Collision, IsType (Obj1, waterfall) -> Delete(Obj2), Effect(Obj1,2)`:
        // whatever lands in a waterfall is washed away.
        // An add-item script for the item id says what the item does.
        let scripted =
            |world: &Self, t: ItemTypeId| world.events.has_item_id_move_event(true, true, t, 0, 0);
        let waterfall = self.tile_move_event_items(pos).into_iter().any(|t| {
            t.item_id != arrived
                && WATERFALLS.contains(&t.item_type.get())
                && !scripted(self, t.item_type)
        });
        if waterfall {
            let count = self.items.get(arrived).map_or(1, |i| i.count.max(1));
            self.internal_remove_item_from_tile(pos, arrived, count)
                .log_refused();
            self.broadcast_magic_effect(pos, EFFECT_LOSE_ENERGY);
            return;
        }
        self.harmless_fields_puff_at(pos, arrived);
        let traps: Vec<(ItemId, u16)> = self
            .tile_move_event_items(pos)
            .into_iter()
            .filter(|t| t.item_id != arrived && !scripted(self, t.item_type))
            .filter_map(|t| {
                SPRING
                    .iter()
                    .find(|(armed, _)| *armed == t.item_type.get())
                    .map(|&(_, sprung)| (t.item_id, sprung))
            })
            .collect();
        for (trap, sprung) in traps {
            self.change_item_type(trap, ItemTypeId(sprung));
            self.broadcast_magic_effect(pos, CONST_ME_POFF);
        }
    }
}
