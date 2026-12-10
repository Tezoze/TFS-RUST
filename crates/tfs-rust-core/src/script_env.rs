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

/// Script environment owned by [`crate::game_world::GameWorld`]. Game-thread only.
pub struct ScriptEnv {
    /// Ephemeral quest globals; reset on restart (772 pack parity).
    pub global_storage: HashMap<u32, i32>,
    /// TFS `ScriptEnvironment::localMap` — per-script-execution UID → ItemId mapping
    /// for items without `ATTR_UNIQUE_ID` (`luascript.cpp:110-134`). Generated UIDs
    /// start at 65536 (`> u16::MAX`) to distinguish from `ATTR_UNIQUE_ID` lookups.
    /// Not cleared between executions (UIDs are unique; depot items are static map items).
    /// Interior-mutable because `ScriptContext` trait methods receive `&self`.
    pub(crate) local_map: RefCell<HashMap<u32, ItemId>>,
    /// Reverse index for `local_map` — O(1) "is this item already registered?".
    pub(crate) item_to_uid: RefCell<HashMap<ItemId, u32>>,
    pub(crate) last_uid: Cell<u32>,
    /// Open writable text window — `Player::writeItem` (`player.h`).
    pub(crate) write_windows: HashMap<CreatureId, WriteWindow>,
    /// TFS `Player::windowTextId` — incremented per `showTextDialog` / `sendTextWindow`.
    pub next_window_text_id: u32,
    /// Set while a rune's `onCastSpell` runs, so `Combat` / `MassCombat` / `CreateField`
    /// move `EarliestSpellTime` (`magic.cc:829`, `:882`, `:1079`).
    pub(crate) rune_effect_exhaust: bool,
}

impl Default for ScriptEnv {
    fn default() -> Self {
        Self {
            global_storage: HashMap::new(),
            local_map: RefCell::new(HashMap::new()),
            item_to_uid: RefCell::new(HashMap::new()),
            // Generated UIDs start above `u16::MAX` so they never collide with `ATTR_UNIQUE_ID`.
            last_uid: Cell::new(65536),
            write_windows: HashMap::new(),
            next_window_text_id: 0,
            rune_effect_exhaust: false,
        }
    }
}
