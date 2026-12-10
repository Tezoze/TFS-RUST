//! 772 `CUseObject` type gate (`receiving.cc:402-405`).
//!
//! A plain "use" packet naming a multi-use type (vials, runes, rope, shovel...) is
//! dropped before anything is queued: those types are only used with a target, through
//! `CUseTwoObjects`. The OTB `Useable` flag is the 7.72 `MULTIUSE` flag.

use crate::game_world::GameWorld;

impl GameWorld {
    /// `true` when `CUseObject` returns at once for this client type id.
    pub(crate) fn use_object_type_refused(&self, client_type: u16) -> bool {
        self.items_db
            .client_to_server
            .get(&client_type)
            .and_then(|server| {
                self.items_db
                    .items
                    .get(&tfs_rust_common::ItemTypeId(*server))
            })
            .is_some_and(|t| t.useable())
    }
}
