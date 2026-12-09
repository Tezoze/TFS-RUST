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
    /// keeps that as the home town, so the town whose temple is nearest that field becomes
    /// home. Map temples can sit a field or a floor off the 7.72 start (Port Hope
    /// 32595,32744,6 vs 32595,32745,7; Ankrahmun 33194,32853,8 vs 33195,32853,8).
    pub(super) fn mu_set_start(&mut self, cid: CreatureId, start: Position) -> Result<(), String> {
        let town = start_town(&self.map.towns, start)
            .ok_or_else(|| format!("SetStart: no town has its temple near {start:?}"))?;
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

/// Farthest a map temple may be from a 7.72 start field, per axis, and in floors.
const START_TOWN_RANGE: u16 = 2;
const START_TOWN_FLOORS: u8 = 1;

/// The town whose temple is nearest `start`, within [`START_TOWN_RANGE`] fields and
/// [`START_TOWN_FLOORS`] floors.
fn start_town(
    towns: &std::collections::HashMap<u32, tfs_rust_content::otbm::TownData>,
    start: Position,
) -> Option<u32> {
    towns
        .iter()
        .filter_map(|(&id, t)| {
            let p = t.temple_position;
            let (dx, dy, dz) = (
                p.x.abs_diff(start.x),
                p.y.abs_diff(start.y),
                p.z.abs_diff(start.z),
            );
            (dx <= START_TOWN_RANGE && dy <= START_TOWN_RANGE && dz <= START_TOWN_FLOORS)
                .then_some(((dz, dx.max(dy), id), id))
        })
        .min_by_key(|&(key, _)| key)
        .map(|(_, id)| id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tfs_rust_content::otbm::TownData;

    fn towns() -> std::collections::HashMap<u32, TownData> {
        [
            (8, "Ankrahmun", Position::new(33195, 32853, 8)),
            (9, "Port Hope", Position::new(32595, 32745, 7)),
            (6, "Darashia", Position::new(33213, 32454, 1)),
        ]
        .into_iter()
        .map(|(id, name, temple_position)| {
            (
                id,
                TownData {
                    id,
                    name: name.into(),
                    temple_position,
                },
            )
        })
        .collect()
    }

    #[test]
    fn start_town_matches_the_exact_temple() {
        assert_eq!(
            start_town(&towns(), Position::new(33213, 32454, 1)),
            Some(6)
        );
    }

    #[test]
    fn start_town_matches_a_temple_a_field_or_floor_off() {
        // moveuse.dat home teleporters: Ankrahmun and Port Hope start fields.
        assert_eq!(
            start_town(&towns(), Position::new(33194, 32853, 8)),
            Some(8)
        );
        assert_eq!(
            start_town(&towns(), Position::new(32595, 32744, 6)),
            Some(9)
        );
    }

    #[test]
    fn start_town_ignores_far_temples() {
        assert_eq!(start_town(&towns(), Position::new(32000, 32000, 7)), None);
    }
}
