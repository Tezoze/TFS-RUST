//! The objects of the map start to decay when the map is loaded.

use rustc_hash::FxHashSet;
use tfs_rust_common::ItemTypeId;

use crate::game_world::GameWorld;
use crate::ids::ItemId;

impl GameWorld {
    /// 7.72 `LoadMap` → `LoadObjects` → `AppendObject` → `ChangeObject` → `CronExpire`
    /// (`map.cc`): every object that expires is in the cron from the start, contents included.
    pub(crate) fn start_map_decay(&mut self) {
        let expires: FxHashSet<ItemTypeId> = self
            .items_db
            .items
            .iter()
            .filter(|(_, kind)| kind.decay_time > 0)
            .map(|(&id, _)| id)
            .collect();
        let things: Vec<ItemId> = self
            .items
            .iter()
            .filter(|(_, item)| expires.contains(&item.item_type))
            .map(|(id, _)| id)
            .collect();
        for thing in things {
            self.start_decay(thing);
        }
        tracing::info!(things = self.decay.live_count(), "Map decay started");
    }
}

#[cfg(test)]
#[path = "boot_tests.rs"]
mod tests;
