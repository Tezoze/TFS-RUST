//! `CollisionEvent(Obj, Con)` for an item that lands on a map field: called at the end of
//! `operate.cc` `Move`, `Create` and `Merge` (`:1467`, `:1218`, `:1552`). The rules live in
//! the generated item rules (`moveuse.cc:2354-2470`, [`GameWorld::mu_collision_event`]).

use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::ItemId;
use crate::moveuse::MoveUseThing;

impl GameWorld {
    /// Run the `Collision` rules between `arrived` and every other object on its field.
    pub(crate) fn item_collision_772(&mut self, arrived: ItemId) {
        let Some(Cylinder::Tile { pos }) = self.items.get(arrived).and_then(|i| i.parent) else {
            return;
        };
        self.mu_collision_event(MoveUseThing::Item(arrived), pos);
    }
}
