//! 7.72 `CloseContainer(Con, false)` after a creature moves a container
//! (`operate.cc:1057-1103`, called at the end of `Move`, `operate.cc:1452`).
//!
//! Every open window showing the container, or a container inside it, is closed when the
//! viewer can no longer reach it (`ObjectAccessible(Player, Con, 1)`, `info.cc:252`: held by
//! another creature, or more than one tile away on the map), and otherwise sent again in
//! full (`SendContainer`, 0x6E).
//!
//! The decompile only searches players within 22x18 tiles of the container (the original
//! binary used 12x10, which let a far-thrown bag keep a window open so items could be
//! dropped into it from anywhere). Rust checks every viewer at any distance, so that
//! original bug stays fixed (Tezoze's decision).

use crate::container::ContainerIterator;
use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};

impl GameWorld {
    /// 772 `CloseContainer(Con, false)` for a container a creature just moved.
    pub(crate) fn close_moved_container_772(&mut self, con: ItemId) {
        self.close_container_772(con, false);
    }

    /// 772 `CloseContainer(Con, true)` for `CreatureID == 0`: every window on the container
    /// and on what lies inside it closes, for every viewer.
    pub(crate) fn auto_close_all_containers_for_item(&mut self, con: ItemId) {
        self.close_container_772(con, true);
    }

    fn close_container_772(&mut self, con: ItemId, force: bool) {
        let Some(cont) = self.container_registry.get(con) else {
            return;
        };
        let mut viewers: Vec<CreatureId> = cont.open_by.clone();
        for nested in ContainerIterator::new(&self.container_registry, con) {
            if let Some(c) = self.container_registry.get(nested) {
                viewers.extend(c.open_by.iter().copied());
            }
        }
        viewers.sort_unstable();
        viewers.dedup();
        for viewer in viewers {
            self.close_or_refresh_for_viewer(viewer, con, force);
        }
    }

    fn close_or_refresh_for_viewer(&mut self, viewer: CreatureId, con: ItemId, force: bool) {
        let Some(conn) = self.conn_id_for_creature(viewer) else {
            return;
        };
        let mut entries = self.container_registry.open_container_entries(viewer);
        entries.sort_unstable_by_key(|(cid, _)| *cid);
        let accessible = !force && self.container_accessible_772(viewer, con);
        for (client_cid, open_con) in entries {
            let held = open_con == con
                || self
                    .container_registry
                    .get(con)
                    .is_some_and(|c| c.is_holding_item(&self.container_registry, open_con));
            if !held {
                continue;
            }
            if accessible {
                let first = self
                    .container_registry
                    .get_container_first_index(viewer, client_cid)
                    .unwrap_or(0);
                self.send_container_open_to_player(conn, viewer, client_cid, open_con, first);
            } else {
                let _ = self
                    .container_registry
                    .close_container_for_player(viewer, client_cid);
                self.send_close_container_packet(conn, client_cid);
            }
        }
    }

    /// 772 `ObjectAccessible(Player, Con, 1)` (`info.cc:252-300`) for a container: owned
    /// by a creature means only that creature; on the map it means within one tile on the
    /// same floor (hooks included).
    fn container_accessible_772(&self, viewer: CreatureId, con: ItemId) -> bool {
        if let Some(owner) = self.item_owner(con) {
            return owner == viewer;
        }
        let top = self.top_container_item_id(con);
        match self.items.get(top).and_then(|i| i.parent) {
            Some(Cylinder::Tile { pos }) => self.object_accessible(viewer, pos, top, 1),
            // Depot lockers have no map tile in Rust; their viewer stays in front of them.
            _ => true,
        }
    }
}
