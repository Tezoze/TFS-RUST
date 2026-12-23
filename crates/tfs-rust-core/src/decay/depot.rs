//! Depot decay follows the depot's load state.
//!
//! Corpus: a depot is loaded into the map locker only while its owner stands on the depot
//! switch (`moveuse.c:1067` `LoadDepotBox`) and saved, with each object's remaining expiry
//! time, when they step off (`moveuse.c:1076` `SaveDepotBox` → `SaveDepot`, `map.c`
//! `SaveObjects` `CronInfo`). Loaded objects run on the cron like any other; unloaded ones
//! do not exist on the map, so their time stands still.
//!
//! Rust keeps every depot in memory for the whole session, so an unloaded depot's objects
//! are kept paused instead: [`GameWorld::load_depot_box`] resumes them and
//! [`GameWorld::unload_depot_box`] pauses them with their time left on the item.

use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};

impl GameWorld {
    /// `LoadDepotBox` (`moveuse.c:509-534`): `cid` stands on the switch of depot `depot_id`,
    /// whose locker is `locker`. Every object inside resumes decaying.
    pub(crate) fn load_depot_box(&mut self, cid: CreatureId, depot_id: u32, locker: ItemId) {
        self.stepping_tiles.open_depot.insert(cid, depot_id);
        self.start_decay(locker);
    }

    /// `SaveDepotBox` (`moveuse.c:544-575`): `cid` steps off its depot switch. Every object in
    /// the depot pauses with its remaining time kept on the item, and leaves the windows the
    /// player has open.
    pub(crate) fn unload_depot_box(&mut self, cid: CreatureId) {
        let Some(depot_id) = self.stepping_tiles.open_depot.remove(&cid) else {
            return;
        };
        let locker = self
            .creatures
            .player(cid)
            .and_then(|p| p.depot_lockers.get(&depot_id).copied());
        if let Some(locker) = locker {
            self.start_decay(locker);
            self.show_depot_emptied(cid, locker);
        }
    }

    /// `SaveDepotBox` deletes the locker's objects one by one (`moveuse.c:570-574`): the windows
    /// on such an object close (`Delete` → `CloseContainer`), then a window on the locker loses it.
    fn show_depot_emptied(&mut self, cid: CreatureId, locker: ItemId) {
        let Some(conn) = self.conn_id_for_creature(cid) else {
            return;
        };
        let objects = self
            .container_registry
            .get(locker)
            .map_or_else(Vec::new, |c| c.items.clone());
        for object in objects {
            if self.container_registry.get(object).is_some() {
                self.auto_close_all_containers_for_item(object);
            }
            let mut windows = self.container_registry.open_container_entries(cid);
            windows.sort_unstable_by_key(|&(window, _)| window);
            for (window, shown) in windows {
                if shown == locker {
                    let packet = self.codec.encode_remove_container_item(window, 0);
                    self.enqueue_outgoing(conn, packet.into_bytes());
                }
            }
        }
    }

    /// Whether `item_id` lies in a depot that is not loaded (its owner is not on its switch).
    pub(crate) fn in_unloaded_depot(&self, item_id: ItemId) -> bool {
        let Some(root) = self.outermost_depot_root(item_id) else {
            return false;
        };
        let Some(depot_id) = self
            .container_registry
            .get(root)
            .and_then(|c| c.depot_locker_town_id.or(c.depot_town_id))
        else {
            return false;
        };
        !self
            .stepping_tiles
            .open_depot
            .iter()
            .any(|(&cid, &open)| open == depot_id && self.player_owns_depot_root(cid, root))
    }

    /// The outermost depot locker or chest holding `item_id` (the item itself counts).
    /// The locker wins over the chest inside it: the whole locker loads at once.
    fn outermost_depot_root(&self, item_id: ItemId) -> Option<ItemId> {
        let mut found = None;
        let mut cur = Some(item_id);
        while let Some(id) = cur {
            if self.container_is_depot_root(id) {
                found = Some(id);
            }
            // A non-container item has no registry entry; its parent is on the item.
            cur = self
                .container_registry
                .get(id)
                .and_then(|c| c.parent_container)
                .or_else(|| match self.items.get(id).and_then(|i| i.parent) {
                    Some(crate::cylinder::Cylinder::Container { item_id, .. }) => Some(item_id),
                    _ => None,
                });
        }
        found
    }

    fn container_is_depot_root(&self, id: ItemId) -> bool {
        self.container_registry.get(id).is_some_and(|c| {
            c.container_type == crate::container::ContainerType::Depot
                || c.depot_locker_town_id.is_some()
        })
    }

    /// Every object nested inside `root`, `root` excluded.
    pub(crate) fn container_descendants(&self, root: ItemId) -> Vec<ItemId> {
        let mut out = Vec::new();
        let mut stack: Vec<ItemId> = self
            .container_registry
            .get(root)
            .map_or_else(Vec::new, |c| c.items.clone());
        while let Some(id) = stack.pop() {
            out.push(id);
            if let Some(c) = self.container_registry.get(id) {
                stack.extend(c.items.iter().copied());
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "depot_tests.rs"]
mod tests;
