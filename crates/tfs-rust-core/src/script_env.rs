//! State the Lua script API keeps on the world between script calls.
//!
//! C++ reference: `luascript.cpp` `ScriptEnvironment` (`localMap`, `lastUID`), `Game::globalStorage`,
//! `Player::writeItem` / `windowTextId`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use crate::ids::{CreatureId, ItemId};

/// TFS `Player::writeItem` + `windowTextId` — `playerWriteItem` (`game.cpp`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct WriteWindow {
    pub window_id: u32,
    pub item_id: ItemId,
    pub max_len: u16,
}

/// Smallest `local_map` size at which deleted items are dropped from it.
pub(crate) const UID_PRUNE_FLOOR: usize = 1024;

/// Script environment owned by [`crate::game_world::GameWorld`]. Game-thread only.
pub struct ScriptEnv {
    /// Ephemeral quest globals; reset on restart (772 pack parity).
    pub global_storage: HashMap<u32, i32>,
    /// TFS `ScriptEnvironment::localMap` — per-script-execution UID → ItemId mapping
    /// for items without `ATTR_UNIQUE_ID` (`luascript.cpp:110-134`). Generated UIDs
    /// start at 65536 (`> u16::MAX`) to distinguish from `ATTR_UNIQUE_ID` lookups.
    /// Not cleared between executions (UIDs are unique; depot items are static map items).
    /// Entries of deleted items are dropped each time the map doubles (`uid_prune_at`).
    /// Interior-mutable because `ScriptContext` trait methods receive `&self`.
    pub(crate) local_map: RefCell<HashMap<u32, ItemId>>,
    /// Reverse index for `local_map` — O(1) "is this item already registered?".
    pub(crate) item_to_uid: RefCell<HashMap<ItemId, u32>>,
    pub(crate) last_uid: Cell<u32>,
    /// Size of `local_map` at which entries of deleted items are next dropped.
    pub(crate) uid_prune_at: Cell<usize>,
    /// Open writable text window — `Player::writeItem` (`player.h`).
    pub(crate) write_windows: HashMap<CreatureId, WriteWindow>,
    /// TFS `Player::windowTextId` — incremented per `showTextDialog` / `sendTextWindow`.
    pub next_window_text_id: u32,
    /// Set while a rune's `onCastSpell` runs, so `Combat` / `MassCombat` / `CreateField`
    /// move `EarliestSpellTime` (`magic.cc:829`, `:882`, `:1079`).
    pub(crate) rune_effect_exhaust: bool,
    /// The one creature a `combat:execute` acts on while an `onCastSpell` runs: the target of a
    /// rune that is not aggressive, or the caster of an `isSelfTarget` spell.
    pub(crate) combat_only_target: Option<CreatureId>,
    /// The healing rune that runs was refused (`Heal` throws `NOTACCESSIBLE` on a non-PvP world).
    pub(crate) heal_refused: bool,
}

impl Default for ScriptEnv {
    fn default() -> Self {
        Self {
            global_storage: HashMap::new(),
            local_map: RefCell::new(HashMap::new()),
            item_to_uid: RefCell::new(HashMap::new()),
            // Generated UIDs start above `u16::MAX` so they never collide with `ATTR_UNIQUE_ID`.
            last_uid: Cell::new(65536),
            uid_prune_at: Cell::new(UID_PRUNE_FLOOR),
            write_windows: HashMap::new(),
            next_window_text_id: 0,
            rune_effect_exhaust: false,
            combat_only_target: None,
            heal_refused: false,
        }
    }
}

impl crate::game_world::GameWorld {
    /// Drop generated uids of items that no longer exist, once the map has doubled since
    /// the last pass. Without it every item a script ever asked the uid of stayed in both
    /// maps for good. A uid of a deleted item resolved to nothing before and still does.
    pub(crate) fn prune_script_item_uids(&self) {
        let env = &self.script_env;
        if env.local_map.borrow().len() < env.uid_prune_at.get() {
            return;
        }
        env.local_map
            .borrow_mut()
            .retain(|_, item| self.items.contains_key(*item));
        env.item_to_uid
            .borrow_mut()
            .retain(|item, _| self.items.contains_key(*item));
        let live = env.local_map.borrow().len();
        env.uid_prune_at.set((live * 2).max(UID_PRUNE_FLOOR));
    }
}

#[cfg(test)]
mod tests {
    use tfs_rust_common::script_context::ScriptContext;

    use super::UID_PRUNE_FLOOR;
    use crate::item::Item;
    use crate::test_world::support;

    /// Items that get a generated uid and are then deleted do not pile up in the maps,
    /// and a live item keeps its uid across a prune.
    #[test]
    fn generated_uids_of_deleted_items_are_dropped() {
        let mut world = support::minimal_world();
        let keeper = world
            .items
            .insert(Item::new_single(support::TEST_SYNTHETIC_GROUND_WP));
        let keeper_uid = world.register_script_item_uid(slotmap::Key::data(&keeper).as_ffi());
        assert!(keeper_uid > 65535);
        for _ in 0..UID_PRUNE_FLOOR * 4 {
            let id = world
                .items
                .insert(Item::new_single(support::TEST_SYNTHETIC_GROUND_WP));
            assert!(world.register_script_item_uid(slotmap::Key::data(&id).as_ffi()) > 65535);
            world.items.remove(id);
        }
        assert!(world.script_env.local_map.borrow().len() <= UID_PRUNE_FLOOR + 1);
        assert_eq!(
            world.script_env.local_map.borrow().len(),
            world.script_env.item_to_uid.borrow().len()
        );
        assert_eq!(
            world.register_script_item_uid(slotmap::Key::data(&keeper).as_ffi()),
            keeper_uid
        );
    }
}
