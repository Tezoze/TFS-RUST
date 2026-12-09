//! `SetStart` and `LoadDepot` (`moveuse.cc:1142-1160`, `:620-656`): the actions that touch
//! a player's saved home and depot.

use slotmap::Key;
use tfs_rust_common::Position;

use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};

/// `TALK_STATUS_MESSAGE` on the 7.72 wire.
const MESSAGE_STATUS_DEFAULT: u8 = 0x15;
/// `TALK_INFO_MESSAGE` on the 7.72 wire.
const MESSAGE_INFO_DESCR: u8 = 0x16;

impl GameWorld {
    /// `SetStart(Obj,[x,y,z])`: `startx/y/z` are where the player wakes after death. Rust
    /// keeps that as the home town, so the town whose temple is that field becomes home.
    pub(super) fn mu_set_start(&mut self, cid: CreatureId, start: Position) -> Result<(), String> {
        let town = self
            .map
            .towns
            .iter()
            .find(|(_, t)| t.temple_position == start)
            .map(|(&id, _)| id)
            .ok_or_else(|| format!("SetStart: no town has its temple at {start:?}"))?;
        self.lua_script_player_set_town(cid.data().as_ffi(), town)
    }

    /// `LoadDepotBox` (`moveuse.cc:620-656`) for the locker `locker`: the depot count and,
    /// when it is full, the full notice. Rust's depot is the player's own locker for the
    /// locker's town, so nothing is loaded onto the map.
    pub(crate) fn mu_load_depot(&mut self, cid: CreatureId, locker: ItemId, _nr: i32) {
        let uid = self.items.get(locker).map_or(0, |i| i.unique_id());
        let depot_id = self.depot_id_from_locker_item(locker, i32::from(uid));
        if depot_id == 0 {
            tracing::warn!(?locker, "LoadDepot: the locker has no depot id");
            return;
        }
        let Some(depot) = self.player_get_depot_locker(cid, depot_id) else {
            return;
        };
        // `CountObjects(Con) - 1` (`moveuse.cc:640`, `info.cc:525`): every object inside the
        // locker, nested ones too, so the depot chest counts (an empty depot holds 1 item).
        let objects = self
            .container_registry
            .get(depot)
            .map_or(0, |c| c.total_item_count);
        let plural = if objects != 1 { "s" } else { "" };
        let _ = self.lua_script_player_send_text_message(
            cid.data().as_ffi(),
            MESSAGE_STATUS_DEFAULT,
            format!("Your depot contains {objects} item{plural}."),
        );
        if objects >= self.player_get_max_depot_items(cid) {
            let _ = self.lua_script_player_send_text_message(
                cid.data().as_ffi(),
                MESSAGE_INFO_DESCR,
                "Your depot is full. Remove surplus items before storing new ones.".into(),
            );
        }
    }
}
