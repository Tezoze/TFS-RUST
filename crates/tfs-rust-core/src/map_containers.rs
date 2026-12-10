//! Containers that come with the map: the OTBM's nested `OTBM_ITEM` contents.
//!
//! 7.72 `LoadSector` → `LoadObjects` (`map.c`) loads a map object's contents with it, so
//! bookcases, barrels and chests on the map hold their books and items from boot.
//! `Map::from_otbm` creates those items; the registry entries are made here.

use crate::container::Container;
use crate::game_world::GameWorld;

impl GameWorld {
    /// Register every container that `Map::from_otbm` filled, with its slots in file order.
    pub(crate) fn register_loaded_map_containers(&mut self) {
        let loaded = std::mem::take(&mut self.map.loaded_container_contents);
        if loaded.is_empty() {
            return;
        }
        let mut reg = std::mem::take(&mut self.container_registry);
        for (container, slots) in &loaded {
            let Some(item) = self.items.get(*container) else {
                continue;
            };
            let slot_count = u32::try_from(slots.len()).unwrap_or(u32::MAX);
            let capacity = self.container_capacity(item.item_type).max(slot_count);
            let mut c = Container::new(*container, capacity);
            c.items.clone_from(slots);
            reg.register(c);
        }
        for (container, slots) in &loaded {
            for &slot in slots {
                if let Some(inner) = reg.get_mut(slot) {
                    inner.parent_container = Some(*container);
                }
            }
        }
        self.container_registry = reg;
        // Innermost first: children follow their parent in `loaded`.
        for (container, _) in loaded.iter().rev() {
            self.refresh_container_derived(*container);
        }
    }
}

#[cfg(test)]
#[path = "map_containers_tests.rs"]
mod tests;
