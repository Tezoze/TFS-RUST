//! Item decay apply — schedule, pause, transform/remove on expiry.
//!
//! Domain: TFS `Game::startDecay` / `stopDecay` / `internalDecayItem`,
//! `Item::canDecay` (`game.cpp` / `item.cpp`).
//! Outcomes: decompile `CronExpire` / `CronStop` / `ProcessCronSystem`
//! (`map.cc` / `operate.cc`) — deadline fire on all cylinders.

use crate::container::ui::ContainerContentChange;
use crate::cylinder::{Cylinder, CylinderFlags};
use crate::decay::DecayEntry;
use crate::game_world::GameWorld;
use crate::ids::ItemId;
use crate::item::Item;
use crate::item::attributes::DecayState;
use crate::refused::LogRefused;
use tfs_rust_common::ItemTypeId;

/// Resolved fire action for an expired (or immediately decaying) item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DecayFire {
    Transform(u16),
    Remove,
    /// `decay_to < 0` — type cannot decay further.
    None,
}

/// A unique id, or an action id of the quests.
fn has_quest_number(item: &Item) -> bool {
    item.attributes.as_ref().is_some_and(|a| a.has_unique_id())
        || (1000..=2000).contains(&item.action_id())
}

impl GameWorld {
    /// TVP `Item::canDecay` — uniqueId, quest actionId band, unloaded depot, typed duration.
    ///
    /// Domain: TVP `item.cpp` `Item::canDecay`; TFS uniqueId + duration/decayTo.
    /// Depot: only a loaded depot's objects are on the cron (`moveuse.c:1067` / `:1076`).
    pub fn can_decay(&self, item_id: ItemId) -> bool {
        let Some(item) = self.items.get(item_id) else {
            return false;
        };
        if has_quest_number(item) {
            return false;
        }
        let Some(decay_time) = self
            .items_db
            .items
            .get(&item.item_type)
            .map(|t| t.decay_time)
        else {
            return false;
        };
        // Type duration, or instance duration + decay target (one lever type, puzzle state).
        let instance_timed = item
            .attributes
            .as_ref()
            .is_some_and(|a| a.has_duration() && a.get_duration_raw() > 0);
        if decay_time == 0 && !instance_timed {
            return false;
        }
        if self.effective_decay_to(item) < 0 {
            return false;
        }
        !self.in_unloaded_depot(item_id) && !self.in_quest_chest(item_id)
    }

    /// Whether `item_id` is a reward that still lies in the quest chest on the map (8.0, 8.60).
    /// Finders get copies of it, so it has to last. The chests of 7.72 are empty: `Create`
    /// makes their rewards (`moveuse.dat`).
    fn in_quest_chest(&self, item_id: ItemId) -> bool {
        let mut parent = self.items.get(item_id).and_then(|i| i.parent);
        while let Some(Cylinder::Container { item_id, .. }) = parent {
            let Some(container) = self.items.get(item_id) else {
                return false;
            };
            parent = container.parent;
            if matches!(parent, Some(Cylinder::Tile { .. })) {
                return has_quest_number(container);
            }
        }
        false
    }

    /// Instance decay on a type that has no `duration` (puzzle lever on the switched id).
    ///
    /// Writes duration in milliseconds and `decay_to`, then [`Self::start_decay`].
    /// `decay_to == 0` vanishes. A type-level `decay_time` of 0 is allowed.
    pub fn set_item_decay(&mut self, item_id: ItemId, seconds: u32, decay_to: u16) -> bool {
        if self.items.get(item_id).is_none() {
            return false;
        }
        if self
            .items
            .get(item_id)
            .is_some_and(|i| i.decaying() == DecayState::True)
        {
            self.stop_decay(item_id);
        }
        if let Some(item) = self.items.get_mut(item_id) {
            item.set_duration((seconds as i32).saturating_mul(1000));
            item.set_decay_to(u32::from(decay_to));
        }
        self.start_decay(item_id);
        self.items
            .get(item_id)
            .is_some_and(|i| i.decaying() == DecayState::True)
    }

    /// TFS `Game::startDecay` — schedule remaining duration, or fire immediately if ≤ 0.
    ///
    /// Everything inside `item_id` follows it: contents carried into an unloaded depot
    /// pause, contents carried out of one resume (`moveuse.c:1067` `LoadDepotBox`,
    /// `:1076` `SaveDepotBox`). Nested objects of a loaded tree start too, as every object
    /// `LoadObjects` reads is entered in the cron (`map.c:1395-1415`).
    pub fn start_decay(&mut self, item_id: ItemId) {
        self.start_decay_one(item_id);
        if self
            .container_registry
            .get(item_id)
            .is_some_and(|c| !c.items.is_empty())
        {
            for id in self.container_descendants(item_id) {
                self.start_decay_one(id);
            }
        }
    }

    /// [`Self::start_decay`] for one object. A decaying object that now lies in an
    /// unloaded depot pauses with its remaining time (`SaveDepot` keeps `CronInfo`).
    fn start_decay_one(&mut self, item_id: ItemId) {
        let Some(state) = self.items.get(item_id).map(Item::decaying) else {
            return;
        };
        if !self.can_decay(item_id) {
            if state == DecayState::True && self.in_unloaded_depot(item_id) {
                self.stop_decay(item_id);
            }
            return;
        }
        if self
            .items
            .get(item_id)
            .is_some_and(|i| i.decaying() == DecayState::True)
        {
            return;
        }

        let decay_time_sec = self
            .items
            .get(item_id)
            .and_then(|i| self.items_db.items.get(&i.item_type))
            .map_or(0, |t| t.decay_time);

        let mut duration_ms = self.item_duration_raw_ms(item_id);
        if duration_ms <= 0 {
            duration_ms = (decay_time_sec as i32).saturating_mul(1000);
            if let Some(item) = self.items.get_mut(item_id) {
                item.set_duration(duration_ms);
            }
        }

        if duration_ms > 0 {
            let replace_with = match self
                .items
                .get(item_id)
                .map_or(-1, |i| self.effective_decay_to(i))
            {
                to if to > 0 => Some(to as u16),
                _ => None,
            };
            if let Some(item) = self.items.get_mut(item_id) {
                item.set_decaying(DecayState::True);
            }
            let deadline = self.decay_schedule_deadline(duration_ms);
            self.decay.schedule(item_id, deadline, replace_with);
        } else {
            self.internal_decay_item(item_id, None, None);
        }
    }

    /// TFS `Game::stopDecay` — cancel cron and keep remaining **item milliseconds** on the item.
    ///
    /// Returns remaining duration in **item ms** (same units as `Item::duration` / `change_item_type`),
    /// not raw decay-clock ticks. On 772 (`RoundNumber`) the heap stores rounds; converting here
    /// prevents `change_item_type` from treating rounds as milliseconds.
    pub fn stop_decay(&mut self, item_id: ItemId) -> u64 {
        let now = self.decay_clock_now();
        let remaining = self.decay.remaining_ms(item_id, now).unwrap_or(0);
        self.decay.cancel(item_id);
        let item_ms = self.decay_clock_remaining_to_item_ms(remaining);
        if let Some(item) = self.items.get_mut(item_id) {
            item.set_duration(item_ms.min(i32::MAX as u64) as i32);
            item.set_decaying(DecayState::False);
        }
        item_ms
    }

    /// Cancel scheduler entry when the item is being destroyed (`CronStop` / `stopDecaying`).
    pub(crate) fn cancel_item_decay(&mut self, item_id: ItemId) {
        self.decay.cancel(item_id);
    }

    /// In-place type change with `stopduration` pause/resume (plan §4.3).
    ///
    /// Domain: TFS `Item::setID` + `transformItem` duration block (`item.cpp` / `game.cpp`).
    /// Outcomes: decompile `ChangeObject` Expire / ExpireStop (`map.cc`).
    ///
    /// On tiles: `Tile::updateThing` — `resetTileFlags(old)` then `setTileFlags(new)`
    /// (`tile.cpp:963-966`) so door open/close updates `BLOCKSOLID` / walkability.
    pub fn change_item_type(&mut self, item_id: ItemId, new_type: ItemTypeId) {
        self.change_item_type_inner(item_id, new_type, None);
    }

    /// `saved_clock` is `CronInfo` units from a popped cron entry (`map.cc:316-318`).
    fn change_item_type_inner(
        &mut self,
        item_id: ItemId,
        new_type: ItemTypeId,
        saved_clock: Option<u64>,
    ) {
        let Some(item) = self.items.get(item_id) else {
            return;
        };
        let old_type = item.item_type;
        if old_type == new_type {
            return;
        }
        if !self.items_db.items.contains_key(&new_type) {
            return;
        }

        // `Change` closes every window on a container that stops being one, before
        // `ChangeObject` (`operate.c:1077` `CloseContainer(Obj, true)`).
        if self.items_db.is_container(old_type) && !self.items_db.is_container(new_type) {
            self.auto_close_all_containers_for_item(item_id);
        }

        // Use the maintained parent only. `resolve_item_parent_cylinder` would
        // scan every registered container (and used to walk the whole map) when
        // parent is None.
        let tile_pos = match self.items.get(item_id).and_then(|i| i.parent) {
            Some(crate::cylinder::Cylinder::Tile { pos }) => Some(pos),
            _ => None,
        };
        if let Some(pos) = tile_pos {
            self.snapshot_refresh_tile(pos);
            self.note_live_tile(pos);
        }

        // Only containers accept objects. A container that stops being one drops its
        // registry entry; `Change` refuses one still holding objects (`operate.c:1052-1054`),
        // so a non-empty one keeps its contents reachable.
        if self.items_db.is_container(old_type)
            && !self.items_db.is_container(new_type)
            && self
                .container_registry
                .get(item_id)
                .is_some_and(|c| c.items.is_empty())
        {
            self.container_registry.remove(item_id);
        }

        // Reset old-type tile flags before the id swap — TFS `updateThing`
        // (`tile.cpp:963-966`): `resetTileFlags` then `setTileFlags`.
        if let Some(pos) = tile_pos
            && let Some(old_it) = self.items_db.items.get(&old_type).cloned()
            && let Some(tile) = self.map.get_tile(pos)
        {
            let rem =
                crate::map::tile_remaining_props(tile.body(), &self.items, &self.items_db, item_id);
            if let Some(tile) = self.map.get_tile_mut(pos) {
                crate::map::reset_item_tile_flags(tile.body_mut(), &old_it, &rem, &self.items_db);
            }
        }

        let restack = tile_pos
            .filter(|_| self.changes_stack_class(item_id, old_type, new_type))
            .map(|pos| (pos, self.item_stack_pos_pair(pos, item_id)));

        let (old_stop_time, old_decay_time) = self
            .items_db
            .items
            .get(&old_type)
            .map_or((false, 0), |t| (t.stop_time, t.decay_time));
        let remaining = if let Some(clock) = saved_clock {
            // Entry already left the heap. `CronInfo` stored at least 1 clock unit.
            let _ = self.stop_decay(item_id);
            self.decay_clock_remaining_to_item_ms(clock)
        } else if old_decay_time > 0 {
            self.stop_decay(item_id)
        } else {
            self.item_duration_raw_ms(item_id).max(0) as u64
        };

        let (new_stop_time, new_decay_time) = self
            .items_db
            .items
            .get(&new_type)
            .map_or((false, 0), |t| (t.stop_time, t.decay_time));

        // `ChangeObject` clears `RESPONSIBLE` when the old type is a `MAGICFIELD`
        // (`map.cc:1945-1947`), so a decayed field no longer credits its caster.
        let old_is_field = self
            .items_db
            .items
            .get(&old_type)
            .is_some_and(|t| t.is_magic_field());
        if let Some(item) = self.items.get_mut(item_id) {
            item.item_type = new_type;
            if old_is_field && let Some(attrs) = item.attributes.as_mut() {
                attrs.set_owner(0);
            }
        }

        if new_stop_time {
            if let Some(item) = self.items.get_mut(item_id) {
                item.set_duration(remaining.min(i32::MAX as u64) as i32);
                item.set_decaying(DecayState::False);
            }
        } else if new_decay_time > 0 {
            // `Delay` stays -1, the whole time of the new type, unless the old type is an
            // `EXPIRESTOP` with time left (`map.cc:1939-1943`, `:1981`).
            let duration_ms = if old_stop_time && remaining > 0 {
                remaining.min(i32::MAX as u64) as i32
            } else {
                (new_decay_time as i32).saturating_mul(1000)
            };
            if let Some(item) = self.items.get_mut(item_id) {
                item.set_duration(duration_ms);
                item.set_decaying(DecayState::False);
            }
            self.start_decay(item_id);
        } else if let Some(item) = self.items.get_mut(item_id) {
            item.set_duration(0);
            item.set_decaying(DecayState::False);
        }

        if let Some(pos) = tile_pos
            && let Some(new_it) = self.items_db.items.get(&new_type).cloned()
            && let Some(tile) = self.map.get_tile_mut(pos)
        {
            // Sync cached ground type if the transformed item is this tile's ground.
            if tile.body().ground_item == Some(item_id) {
                tile.body_mut().ground = Some(new_type);
            }
            crate::map::apply_item_tile_flags(tile.body_mut(), &new_it, &self.items_db);
        }

        if let Some((pos, old_stack)) = restack {
            self.restack_changed_item(pos, item_id, old_stack);
            self.notify_trades(item_id);
        } else {
            self.notify_item_appearance_changed(item_id, old_type);
        }
    }

    /// Whether the change moves an item of a field over the creatures or under them. Since 8.0
    /// closed doors are ordinary objects and open ones lie on top; 7.72 has no such pair, and
    /// `ChangeObject` (`map.cc:1908`) leaves the object where it is.
    fn changes_stack_class(
        &self,
        item_id: ItemId,
        old_type: ItemTypeId,
        new_type: ItemTypeId,
    ) -> bool {
        let class = |id: ItemTypeId| {
            let it = self.items_db.items.get(&id)?;
            (!it.is_ground_tile()).then(|| it.always_on_top())
        };
        self.mechanics.profile.changed_items_restack
            && matches!((class(old_type), class(new_type)), (Some(was), Some(now)) if was != now)
            && self.item_is_on_its_tile(item_id)
    }

    fn item_is_on_its_tile(&self, item_id: ItemId) -> bool {
        match self.items.get(item_id).and_then(|i| i.parent) {
            Some(Cylinder::Tile { pos }) => (self.map.get_tile(pos)).is_some_and(|t| {
                let body = t.body();
                body.top_items().contains(&item_id) || body.down_items().contains(&item_id)
            }),
            _ => false,
        }
    }

    /// TFS `Game::internalDecayItem` — transform to `decay_to` or remove.
    ///
    /// Outcomes: decompile `ProcessCronSystem` empties containers before `Change`
    /// (`operate.cc` `Empty` + `ProcessCronSystem`).
    ///
    /// `replace_hint` comes from a popped [`DecayEntry`] when firing from cron;
    /// otherwise the effective type/attr `decay_to` is used.
    pub fn internal_decay_item(
        &mut self,
        item_id: ItemId,
        replace_hint: Option<u16>,
        saved_clock: Option<u64>,
    ) {
        if self.items.get(item_id).is_none() {
            self.decay.cancel(item_id);
            return;
        }

        let fire = match replace_hint {
            Some(id) if id > 0 => DecayFire::Transform(id),
            Some(_) => DecayFire::Remove,
            None => {
                let to = self
                    .items
                    .get(item_id)
                    .map_or(-1, |i| self.effective_decay_to(i));
                match to {
                    t if t > 0 => DecayFire::Transform(t as u16),
                    0 => DecayFire::Remove,
                    _ => DecayFire::None,
                }
            }
        };

        // Cron already removed the entry; cancel any residual / transform reschedule path.
        self.decay.cancel(item_id);

        match fire {
            DecayFire::None => {}
            DecayFire::Transform(new_type) => {
                if !self.items_db.items.contains_key(&ItemTypeId(new_type)) {
                    self.empty_container_for_expire(item_id, 0);
                    self.remove_decayed_item(item_id);
                    return;
                }
                let remainder = self.expire_empty_remainder(ItemTypeId(new_type));
                self.empty_container_for_expire(item_id, remainder);
                self.change_item_type_inner(item_id, ItemTypeId(new_type), saved_clock);
            }
            DecayFire::Remove => {
                self.empty_container_for_expire(item_id, 0);
                self.remove_decayed_item(item_id);
            }
        }
    }

    /// Next-stage container capacity, or 0 if target is not a container (`operate.cc`).
    fn expire_empty_remainder(&self, new_type: ItemTypeId) -> usize {
        if !self.items_db.is_container(new_type) {
            return 0;
        }
        self.items_db
            .items
            .get(&new_type)
            .map_or(0, |t| t.max_items as usize)
    }

    /// `Empty(Con, Rest)` before expire transform (`operate.c:1184`): close all windows, then trim.
    ///
    /// Corpse: delete excess beyond `remainder`. Non-corpse: move excess to parent cylinder.
    /// Batch path: snapshot children once, incremental chain deltas, one carry-weight notify.
    fn empty_container_for_expire(&mut self, container_id: ItemId, remainder: usize) {
        let Some(item_type) = self.items.get(container_id).map(|i| i.item_type) else {
            return;
        };
        if !self.items_db.is_container(item_type) {
            return;
        }

        // Ensure registry entry so we can iterate children (map corpses may be lazy).
        self.hydrate_container_if_needed(container_id);
        let Some(children) = self
            .container_registry
            .get(container_id)
            .map(|c| c.items.clone())
        else {
            return;
        };

        // `CloseContainer(Con, true)` runs unconditionally, before the count check.
        self.auto_close_all_containers_for_item(container_id);

        let count = children.len();
        if count <= remainder {
            return;
        }

        let is_corpse = self.is_corpse_item_type(item_type);
        let excess = count - remainder;
        let to_remove: Vec<ItemId> = children[..excess].to_vec();

        let mut total_weight_delta = 0u32;
        let mut total_count_delta = 0u32;
        for &child in &to_remove {
            let (w, h) = self.item_subtree_weight_and_holding_count(child);
            total_weight_delta = total_weight_delta.saturating_add(w);
            total_count_delta = total_count_delta.saturating_add(h);
        }

        if let Some(cont) = self.container_registry.get_mut(container_id) {
            if remainder == 0 {
                cont.items.clear();
            } else {
                cont.items.drain(..excess);
            }
        }
        for &child in &to_remove {
            if let Some(ch) = self.container_registry.get_mut(child) {
                ch.parent_container = None;
            }
            if let Some(item) = self.items.get_mut(child) {
                item.parent = None;
            }
        }

        self.apply_container_remove_delta_chain(
            container_id,
            total_weight_delta,
            total_count_delta,
        );
        self.notify_container_front_removals(container_id, excess);

        for child in to_remove {
            if is_corpse {
                self.destroy_item_tree(child);
            } else {
                self.move_detached_item_to_parent_of(container_id, child);
            }
        }
    }

    fn is_corpse_item_type(&self, item_type: ItemTypeId) -> bool {
        self.items_db
            .items
            .get(&item_type)
            .is_some_and(|t| t.is_corpse())
    }

    /// Iteratively destroy an item and nested container contents (post-order stack).
    ///
    /// Outcomes: decompile `Empty` corpse delete path (`operate.cc`).
    fn destroy_item_tree(&mut self, root: ItemId) {
        self.delete_item_tree(root);
    }

    /// Move a detached child onto the parent cylinder of `container_id` (non-corpse Empty).
    fn move_detached_item_to_parent_of(&mut self, container_id: ItemId, child: ItemId) {
        match self.resolve_item_parent_cylinder(container_id) {
            Some(Cylinder::Tile { pos }) => {
                self.place_detached_item_or_destroy(pos, child, CylinderFlags::NO_LIMIT);
            }
            Some(Cylinder::Container {
                item_id: parent, ..
            }) => {
                if let Err(reason) = self.container_add_thing(parent, 0, child) {
                    tracing::warn!(?reason, "container refused a detached item; destroying it");
                    self.destroy_item_tree(child);
                }
            }
            Some(Cylinder::Inventory { player_id, slot }) => {
                // Prefer tile under player if inventory add is awkward; try container-like fallback.
                if let Some(pos) = self.creatures.get(player_id).map(|c| c.position()) {
                    self.place_detached_item_or_destroy(pos, child, CylinderFlags::NO_LIMIT);
                } else {
                    let _ = slot; // unused — destroy if no position
                    self.destroy_item_tree(child);
                }
            }
            None => {
                self.destroy_item_tree(child);
            }
        }
    }

    /// Cron apply — all cylinders (`ProcessCronSystem`, `operate.c`).
    ///
    /// A body object's boosts go with its `Change` / `Delete` notify, after the slot
    /// packet (`cract.c:723-727`), not before it.
    pub(crate) fn process_decay_expiry(&mut self, expired: &[(ItemId, DecayEntry)]) {
        for &(item_id, ref entry) in expired {
            // Scheduler `replace_with: None` means vanish (`decayto` 0).
            match entry.replace_with {
                Some(id) if id > 0 => {
                    self.internal_decay_item(item_id, Some(id), Some(entry.saved_remaining));
                }
                _ => self.internal_decay_item(item_id, Some(0), Some(entry.saved_remaining)),
            }
        }
    }

    fn item_duration_raw_ms(&self, item_id: ItemId) -> i32 {
        self.items
            .get(item_id)
            .and_then(|i| i.attributes.as_ref())
            .map_or(0, |a| a.get_duration_raw())
    }

    /// Attr `DecayTo` override, else [`ItemType::decay_to`] (default −1).
    fn effective_decay_to(&self, item: &Item) -> i32 {
        if let Some(attrs) = item.attributes.as_ref()
            && attrs.has_decay_to()
        {
            return attrs.get_decay_to() as i32;
        }
        self.items_db
            .items
            .get(&item.item_type)
            .map_or(-1, |t| t.decay_to)
    }

    /// `Change` notifications (`operate.c:1085-1088`): `AnnounceChangedObject`, then
    /// `NotifyTrades` for any object, then the body-slot `NotifyCreature`.
    fn notify_item_appearance_changed(&mut self, item_id: ItemId, old_type: ItemTypeId) {
        // An object not placed anywhere has no viewer, slot or trade to notify.
        let Some(parent) = self.items.get(item_id).and_then(|i| i.parent) else {
            return;
        };
        match parent {
            Cylinder::Inventory { player_id, slot } => {
                // 7.72 `Change` in a body slot: slot, light, skills, player data.
                self.notify_body_object_changed_772(player_id, slot, item_id, old_type);
            }
            Cylinder::Container {
                item_id: container_id,
                ..
            } => {
                if let Some(slot) = self.get_thing_index_in_container(container_id, item_id) {
                    self.notify_container_content_changed(
                        container_id,
                        ContainerContentChange::Update { slot: slot as u16 },
                    );
                } else {
                    self.notify_container_content_changed(
                        container_id,
                        ContainerContentChange::FullRefresh,
                    );
                }
                self.notify_trades(item_id);
            }
            Cylinder::Tile { pos } => {
                let (tvp_stack_pos, cip_stack_pos) = self.item_stack_pos_pair(pos, item_id);
                // Only broadcast if the item is still findable on the tile.
                if self
                    .map
                    .get_tile(pos)
                    .and_then(|t| t.get_item_stack_pos(item_id))
                    .is_some()
                {
                    self.broadcast_tile_item_update(pos, item_id, tvp_stack_pos, cip_stack_pos);
                }
                self.notify_trades(item_id);
            }
        }
    }

    fn remove_decayed_item(&mut self, item_id: ItemId) {
        self.decay.cancel(item_id);
        match self.resolve_item_parent_cylinder(item_id) {
            Some(Cylinder::Inventory { player_id, slot }) => {
                self.unequip_decayed_item(player_id, slot, item_id);
            }
            Some(Cylinder::Tile { pos }) => {
                self.internal_remove_item_from_tile(pos, item_id, u16::MAX)
                    .log_refused();
            }
            Some(Cylinder::Container {
                item_id: container_id,
                ..
            }) => {
                self.container_remove_thing(container_id, item_id, u32::MAX)
                    .log_refused();
            }
            None => {
                self.items.remove(item_id);
            }
        }
    }
}

#[cfg(test)]
#[path = "decay_apply_tests.rs"]
mod tests;
