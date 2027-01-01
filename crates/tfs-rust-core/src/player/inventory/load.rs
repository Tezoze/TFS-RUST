//! Load `player_items` / `player_storeinboxitems` into `Player::equipment_slots` and `ContainerRegistry`.
// C++ reference: `src/iologindata.cpp` `IOLoginData::loadPlayer` (inventory blocks).

use std::collections::HashMap;
use tfs_rust_common::ItemTypeId;

use tfs_rust_db::ItemRecord;

use crate::container::{Container, ContainerRegistry, ContainerType};
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::inventory::slot_to_array_index;
use crate::item::Item;
use crate::item::attributes::DecayState;

impl GameWorld {
    /// Hydrate runtime items from DB rows (`loadItems` + placement loop — `iologindata.cpp`).
    pub fn hydrate_player_inventory_from_db(
        &mut self,
        cid: CreatureId,
        inventory: &[ItemRecord],
        store_inbox: &[ItemRecord],
        depot: &[ItemRecord],
        inbox: &[ItemRecord],
    ) {
        if self.creatures.get(cid).is_none() {
            return;
        }
        self.load_one_item_table(cid, inventory);
        self.load_store_inbox_table(cid, store_inbox);
        self.load_depot_table(cid, depot);
        self.load_inbox_table(cid, inbox);
        self.refresh_player_container_totals(cid);
        self.resync_loaded_item_parents(cid);
        self.recompute_player_inventory_weight(cid);
        // No light broadcast: the player is not on the map yet. The login burst
        // announces it (772 `AnnounceChangedCreature`, `crplayer.cc:206`) and the
        // placement `AddCreature` carries it for other versions.
        // 7.72 places the player before `LoadInventory` (`crplayer.cc:197-209`), so its
        // `AddCreature` and full screen carry no item light; the 772 login burst sets it
        // at the inventory step.
        if !matches!(self.codec, tfs_rust_net::Codec::V772(_)) {
            self.update_player_items_light(cid, true);
        }
        // TFS login: equipped items get `EquipItem` abilities when placed
        // (`iologindata` → inventory; MoveEvent equip runs on add). Apply here after slots fill.
        self.apply_login_equipment_abilities(cid);
        // Domain: `iologindata.cpp` / `iomapserialize.cpp` `startDecaying` after load.
        // Blob maps non-zero DecayingState → Pending; re-queue into DecayManager.
        self.restart_pending_decay_for_player(cid);
        // 7.72 runs `CheckCombatValues` once the inventory is loaded (`TPlayer::TPlayer`,
        // `NotifyChangeInventory`), so the weapons the player logs in with are the
        // baseline. Without it the first later change of a hand or the ammo slot, even
        // one that touches no weapon, looked like a weapon change and delayed the attack
        // by `DelayAttack(2000)` (`crcombat.c` `CheckCombatValues`).
        let weapons = self.player_resolve_combat_weapons(cid);
        if let Some(p) = self.creatures.player_mut(cid) {
            p.last_combat_weapons = weapons;
        }
    }

    /// Re-schedule items loaded as [`DecayState::Pending`] (login / future house hydrate).
    ///
    /// Domain: TFS `Item::startDecaying` after `loadItem` (`iologindata.cpp` / `iomapserialize.cpp`).
    pub fn restart_pending_decay_for_player(&mut self, cid: CreatureId) {
        let pending: Vec<ItemId> = self
            .collect_player_item_ids(cid)
            .into_iter()
            .filter(|&id| {
                self.items
                    .get(id)
                    .is_some_and(|i| i.decaying() == DecayState::Pending)
            })
            .collect();
        for id in pending {
            self.start_decay(id);
        }
    }

    /// After DB hydrate (bypass hubs), stamp `Item.parent` from slots + container registry.
    fn resync_loaded_item_parents(&mut self, cid: CreatureId) {
        let slots: Vec<(u8, ItemId)> = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p
                .equipment_slots
                .iter()
                .enumerate()
                .filter_map(|(idx, id)| id.map(|id| ((idx as u8) + 1, id)))
                .collect(),
            _ => return,
        };
        for (slot, item_id) in slots {
            if let Some(item) = self.items.get_mut(item_id) {
                item.parent = Some(crate::cylinder::Cylinder::Inventory {
                    player_id: cid,
                    slot,
                });
            }
        }
        let pairs: Vec<(ItemId, ItemId)> = self
            .container_registry
            .registered_container_ids()
            .flat_map(|parent_id| {
                self.container_registry
                    .get(parent_id)
                    .into_iter()
                    .flat_map(move |c| c.items.iter().copied().map(move |child| (parent_id, child)))
            })
            .collect();
        for (parent_id, child_id) in pairs {
            if let Some(item) = self.items.get_mut(child_id) {
                item.parent = Some(crate::cylinder::Cylinder::Container {
                    item_id: parent_id,
                    index: crate::cylinder::INDEX_WHEREEVER,
                });
            }
        }
    }

    /// BFS over equipment slots + depot/inbox/store trees owned by `cid`.
    /// Recompute weight and item-count totals for this player's containers only.
    /// Each item table used to refresh every container registered in the world, so a
    /// login cost grew with everyone else's depots (1000 online with full depots: one
    /// login held the game thread for seconds).
    fn refresh_player_container_totals(&mut self, cid: CreatureId) {
        let containers: Vec<ItemId> = self
            .collect_player_item_ids(cid)
            .into_iter()
            .filter(|&id| self.container_registry.get(id).is_some())
            .collect();
        for id in containers {
            self.refresh_container_derived(id);
        }
    }

    fn collect_player_item_ids(&self, cid: CreatureId) -> Vec<ItemId> {
        let Some(p) = self.creatures.player(cid) else {
            return Vec::new();
        };
        let mut roots: Vec<ItemId> = p.equipment_slots.iter().flatten().copied().collect();
        roots.extend(p.depot_chests.values().copied());
        roots.extend(p.depot_lockers.values().copied());
        if let Some(inbox) = p.inbox_root {
            roots.push(inbox);
        }

        let mut out = Vec::new();
        let mut stack = roots;
        while let Some(id) = stack.pop() {
            out.push(id);
            if let Some(cont) = self.container_registry.get(id) {
                stack.extend(cont.items.iter().copied());
            }
        }
        out
    }

    /// Apply `EquipItem` abilities for every filled equipment slot (login / hydrate).
    pub(crate) fn apply_login_equipment_abilities(&mut self, cid: CreatureId) {
        let slots: Vec<(u8, ItemId)> = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p
                .equipment_slots
                .iter()
                .enumerate()
                .filter_map(|(idx, iid)| {
                    // Array index `i` → slot `i + 1` (`CONST_SLOT_*` / store inbox = 11).
                    let slot = (idx as u8).saturating_add(1);
                    if !(1..=10).contains(&slot) {
                        return None; // skip store inbox — no equip abilities
                    }
                    iid.map(|id| (slot, id))
                })
                .collect(),
            _ => return,
        };
        for (slot, iid) in slots {
            self.apply_equip_item_abilities(cid, iid, slot);
        }
        self.recompute_item_regen_interval(cid);
    }

    pub(crate) fn ensure_container_registered(
        &mut self,
        registry: &mut ContainerRegistry,
        container_item_id: ItemId,
        cid: CreatureId,
        container_type: ContainerType,
        depot_town_id: Option<u32>,
    ) {
        if registry.get(container_item_id).is_some() {
            return;
        }
        let Some(item) = self.items.get(container_item_id) else {
            return;
        };
        let cap = self.container_capacity(item.item_type);
        let mut c = match container_type {
            ContainerType::StoreInbox => Container::new_store_inbox(container_item_id, cap),
            ContainerType::Depot => {
                let town = depot_town_id.unwrap_or(0);
                let max = self.player_get_max_depot_items(cid);
                Container::new_depot(container_item_id, town, cap, max)
            }
            ContainerType::Inbox => Container::new_inbox(container_item_id, cap),
            ContainerType::Normal | ContainerType::BrowseField => {
                Container::new(container_item_id, cap)
            }
        };
        // Contents may be registered long after they were put in, as when a bag is first opened.
        c.parent_container = self.item_holder(container_item_id);
        registry.register(c);
    }

    /// Register a standard bag/chest when `cid` is known (equipment / map containers).
    pub(crate) fn ensure_container_registered_simple(
        &mut self,
        registry: &mut ContainerRegistry,
        container_item_id: ItemId,
        cid: CreatureId,
    ) {
        self.ensure_container_registered(
            registry,
            container_item_id,
            cid,
            ContainerType::Normal,
            None,
        );
    }

    /// Ensure a container item has a registry entry and recomputed `total_weight` / chain — C++ `Container::totalWeight` after equip.
    pub(crate) fn hydrate_container_if_needed(&mut self, item_id: ItemId) {
        let Some(item) = self.items.get(item_id) else {
            return;
        };
        if !self.items_db.is_openable_container(item.item_type) {
            return;
        }
        let mut reg = std::mem::take(&mut self.container_registry);
        let dummy = CreatureId::default();
        self.ensure_container_registered(&mut reg, item_id, dummy, ContainerType::Normal, None);
        self.container_registry = reg;
        self.refresh_container_chain(item_id);
    }

    /// Whether saved contents go back into an item of this type. An unknown type (other rules,
    /// or an item somebody took out of the pack) keeps its contents too: nobody can open it
    /// here, but the next save must not empty it.
    fn keeps_saved_contents(&self, item_type: ItemTypeId) -> bool {
        self.items_db.is_openable_container(item_type)
            || !self.items_db.items.contains_key(&item_type)
    }

    fn load_one_item_table(&mut self, cid: CreatureId, rows: &[ItemRecord]) {
        if rows.is_empty() {
            return;
        }
        let mut sid_map: HashMap<i32, ItemId> = HashMap::new();
        let mut sorted: Vec<&ItemRecord> = rows.iter().collect();
        sorted.sort_by_key(|r| r.sid);
        sorted.reverse();

        for rec in sorted.iter().copied() {
            let item = match Item::from_player_item_record(ItemId::default(), rec, &self.items_db) {
                Ok(i) => i,
                Err(e) => {
                    tracing::warn!(?e, "skip item row sid={}", rec.sid);
                    continue;
                }
            };
            let iid = self.items.insert(item);
            sid_map.insert(rec.sid, iid);
        }

        let mut registry = std::mem::take(&mut self.container_registry);

        for rec in sorted.iter().copied() {
            let Some(&item_id) = sid_map.get(&rec.sid) else {
                continue;
            };
            let pid = rec.pid;
            if (1..=10).contains(&pid) {
                if let Some(player) = self.creatures.player_mut(cid)
                    && let Some(idx) = slot_to_array_index(pid as u8)
                {
                    player.equipment_slots[idx] = Some(item_id);
                }
                if let Some(item) = self.items.get_mut(item_id) {
                    item.parent = Some(crate::cylinder::Cylinder::Inventory {
                        player_id: cid,
                        slot: pid as u8,
                    });
                }
            } else if let Some(&parent_id) = sid_map.get(&pid) {
                let parent_type = self
                    .items
                    .get(parent_id)
                    .map_or(ItemTypeId(0), |i| i.item_type);
                if self.keeps_saved_contents(parent_type) {
                    self.ensure_container_registered(
                        &mut registry,
                        parent_id,
                        cid,
                        ContainerType::Normal,
                        None,
                    );
                    if let Some(cont) = registry.get_mut(parent_id) {
                        cont.internal_add_item_front(item_id);
                    }
                    // An unknown bag inside this one: its own contents came first.
                    if let Some(ch) = registry.get_mut(item_id) {
                        ch.parent_container = Some(parent_id);
                    }
                    if let Some(item) = self.items.get_mut(item_id) {
                        item.parent = Some(crate::cylinder::Cylinder::Container {
                            item_id: parent_id,
                            index: crate::cylinder::INDEX_WHEREEVER,
                        });
                    }
                    if self.items_db.is_container(
                        self.items
                            .get(item_id)
                            .map_or(ItemTypeId(0), |i| i.item_type),
                    ) {
                        self.ensure_container_registered(
                            &mut registry,
                            item_id,
                            cid,
                            ContainerType::Normal,
                            None,
                        );
                        if let Some(ch) = registry.get_mut(item_id) {
                            ch.parent_container = Some(parent_id);
                        }
                    }
                }
            }
        }

        self.container_registry = registry;
    }

    /// `player_storeinboxitems` — `iologindata.cpp` ~508–533.
    fn load_store_inbox_table(&mut self, cid: CreatureId, rows: &[ItemRecord]) {
        if rows.is_empty() {
            return;
        }
        let anchor_rec = rows
            .iter()
            .find(|r| (0..100).contains(&r.pid))
            .or_else(|| rows.first());

        let mut sid_map: HashMap<i32, ItemId> = HashMap::new();
        let mut sorted: Vec<&ItemRecord> = rows.iter().collect();
        sorted.sort_by_key(|r| r.sid);
        sorted.reverse();

        for rec in sorted.iter().copied() {
            let item = match Item::from_player_item_record(ItemId::default(), rec, &self.items_db) {
                Ok(i) => i,
                Err(e) => {
                    tracing::warn!(?e, "skip store inbox sid={}", rec.sid);
                    continue;
                }
            };
            let iid = self.items.insert(item);
            sid_map.insert(rec.sid, iid);
        }

        if let Some(rec) = anchor_rec
            && let Some(&iid) = sid_map.get(&rec.sid)
            && let Some(p) = self.creatures.player_mut(cid)
        {
            p.equipment_slots[10] = Some(iid);
        }

        let mut registry = std::mem::take(&mut self.container_registry);

        let store_root = self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Player(p) => p.equipment_slots[10],
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        });

        for rec in sorted.iter().copied() {
            let Some(&item_id) = sid_map.get(&rec.sid) else {
                continue;
            };
            let pid = rec.pid;
            if (0..100).contains(&pid) {
                if let Some(root) = store_root {
                    if item_id == root {
                        continue;
                    }
                    if self
                        .items_db
                        .is_container(self.items.get(root).map_or(ItemTypeId(0), |i| i.item_type))
                    {
                        self.ensure_container_registered(
                            &mut registry,
                            root,
                            cid,
                            ContainerType::StoreInbox,
                            None,
                        );
                        if let Some(cont) = registry.get_mut(root) {
                            cont.internal_add_item_front(item_id);
                        }
                        if self.items_db.is_container(
                            self.items
                                .get(item_id)
                                .map_or(ItemTypeId(0), |i| i.item_type),
                        ) {
                            self.ensure_container_registered(
                                &mut registry,
                                item_id,
                                cid,
                                ContainerType::Normal,
                                None,
                            );
                            if let Some(ch) = registry.get_mut(item_id) {
                                ch.parent_container = Some(root);
                            }
                        }
                    }
                }
            } else if let Some(&parent_id) = sid_map.get(&pid) {
                let parent_type = self
                    .items
                    .get(parent_id)
                    .map_or(ItemTypeId(0), |i| i.item_type);
                if self.keeps_saved_contents(parent_type) {
                    self.ensure_container_registered(
                        &mut registry,
                        parent_id,
                        cid,
                        ContainerType::Normal,
                        None,
                    );
                    if let Some(cont) = registry.get_mut(parent_id) {
                        cont.internal_add_item_front(item_id);
                    }
                    // An unknown bag inside this one: its own contents came first.
                    if let Some(ch) = registry.get_mut(item_id) {
                        ch.parent_container = Some(parent_id);
                    }
                    if self.items_db.is_container(
                        self.items
                            .get(item_id)
                            .map_or(ItemTypeId(0), |i| i.item_type),
                    ) {
                        self.ensure_container_registered(
                            &mut registry,
                            item_id,
                            cid,
                            ContainerType::Normal,
                            None,
                        );
                        if let Some(ch) = registry.get_mut(item_id) {
                            ch.parent_container = Some(parent_id);
                        }
                    }
                }
            }
        }

        self.container_registry = registry;
    }

    /// `player_depotitems` — `iologindata.cpp` ~449–477.
    fn load_depot_table(&mut self, cid: CreatureId, rows: &[ItemRecord]) {
        if rows.is_empty() {
            return;
        }
        let mut sid_map: HashMap<i32, ItemId> = HashMap::new();
        let mut sorted: Vec<&ItemRecord> = rows.iter().collect();
        sorted.sort_by_key(|r| r.sid);
        sorted.reverse();

        for rec in sorted.iter().copied() {
            let item = match Item::from_player_item_record(ItemId::default(), rec, &self.items_db) {
                Ok(i) => i,
                Err(e) => {
                    tracing::warn!(?e, "skip depot sid={}", rec.sid);
                    continue;
                }
            };
            let iid = self.items.insert(item);
            sid_map.insert(rec.sid, iid);
        }

        let mut registry = std::mem::take(&mut self.container_registry);

        for rec in sorted.iter().copied() {
            let Some(&item_id) = sid_map.get(&rec.sid) else {
                continue;
            };
            let pid = rec.pid;
            // 772 loose locker items: `pid = 0x10000 + town_id` — place directly in the
            // depot locker (not the chest), preserving their original placement.
            if pid >= 0x10000 {
                let town_id = (pid - 0x10000) as u32;
                self.container_registry = registry;
                let Some(locker_id) = self.player_get_depot_locker(cid, town_id) else {
                    registry = std::mem::take(&mut self.container_registry);
                    continue;
                };
                registry = std::mem::take(&mut self.container_registry);
                if let Some(cont) = registry.get_mut(locker_id) {
                    cont.internal_add_item_front(item_id);
                }
                if self.items_db.is_container(
                    self.items
                        .get(item_id)
                        .map_or(ItemTypeId(0), |i| i.item_type),
                ) {
                    self.ensure_container_registered(
                        &mut registry,
                        item_id,
                        cid,
                        ContainerType::Normal,
                        None,
                    );
                    if let Some(ch) = registry.get_mut(item_id) {
                        ch.parent_container = Some(locker_id);
                    }
                }
            } else if (0..100).contains(&pid) {
                let town_id = pid as u32;
                self.container_registry = registry;
                let Some(chest_id) = self.player_get_depot_chest(cid, town_id, true) else {
                    registry = std::mem::take(&mut self.container_registry);
                    continue;
                };
                registry = std::mem::take(&mut self.container_registry);
                if item_id == chest_id {
                    continue;
                }
                if let Some(cont) = registry.get_mut(chest_id) {
                    cont.internal_add_item_front(item_id);
                }
                if self.items_db.is_container(
                    self.items
                        .get(item_id)
                        .map_or(ItemTypeId(0), |i| i.item_type),
                ) {
                    self.ensure_container_registered(
                        &mut registry,
                        item_id,
                        cid,
                        ContainerType::Normal,
                        None,
                    );
                    if let Some(ch) = registry.get_mut(item_id) {
                        ch.parent_container = Some(chest_id);
                    }
                }
            } else if let Some(&parent_id) = sid_map.get(&pid) {
                let parent_type = self
                    .items
                    .get(parent_id)
                    .map_or(ItemTypeId(0), |i| i.item_type);
                if self.keeps_saved_contents(parent_type) {
                    self.ensure_container_registered(
                        &mut registry,
                        parent_id,
                        cid,
                        ContainerType::Normal,
                        None,
                    );
                    if let Some(cont) = registry.get_mut(parent_id) {
                        cont.internal_add_item_front(item_id);
                    }
                    // An unknown bag inside this one: its own contents came first.
                    if let Some(ch) = registry.get_mut(item_id) {
                        ch.parent_container = Some(parent_id);
                    }
                    if self.items_db.is_container(
                        self.items
                            .get(item_id)
                            .map_or(ItemTypeId(0), |i| i.item_type),
                    ) {
                        self.ensure_container_registered(
                            &mut registry,
                            item_id,
                            cid,
                            ContainerType::Normal,
                            None,
                        );
                        if let Some(ch) = registry.get_mut(item_id) {
                            ch.parent_container = Some(parent_id);
                        }
                    }
                }
            }
        }

        self.container_registry = registry;
    }

    /// `player_inboxitems` — `iologindata.cpp` ~479–506.
    fn load_inbox_table(&mut self, cid: CreatureId, rows: &[ItemRecord]) {
        if rows.is_empty() {
            return;
        }
        let mut sid_map: HashMap<i32, ItemId> = HashMap::new();
        let mut sorted: Vec<&ItemRecord> = rows.iter().collect();
        sorted.sort_by_key(|r| r.sid);
        sorted.reverse();

        for rec in sorted.iter().copied() {
            let item = match Item::from_player_item_record(ItemId::default(), rec, &self.items_db) {
                Ok(i) => i,
                Err(e) => {
                    tracing::warn!(?e, "skip inbox sid={}", rec.sid);
                    continue;
                }
            };
            let iid = self.items.insert(item);
            sid_map.insert(rec.sid, iid);
        }

        let Some(inbox_root) = self.player_get_inbox(cid, true) else {
            return;
        };

        let mut registry = std::mem::take(&mut self.container_registry);

        for rec in sorted.iter().copied() {
            let Some(&item_id) = sid_map.get(&rec.sid) else {
                continue;
            };
            let pid = rec.pid;
            if (0..100).contains(&pid) {
                if item_id == inbox_root {
                    continue;
                }
                if let Some(cont) = registry.get_mut(inbox_root) {
                    cont.internal_add_item_front(item_id);
                }
                if self.items_db.is_container(
                    self.items
                        .get(item_id)
                        .map_or(ItemTypeId(0), |i| i.item_type),
                ) {
                    self.ensure_container_registered(
                        &mut registry,
                        item_id,
                        cid,
                        ContainerType::Normal,
                        None,
                    );
                    if let Some(ch) = registry.get_mut(item_id) {
                        ch.parent_container = Some(inbox_root);
                    }
                }
            } else if let Some(&parent_id) = sid_map.get(&pid) {
                let parent_type = self
                    .items
                    .get(parent_id)
                    .map_or(ItemTypeId(0), |i| i.item_type);
                if self.keeps_saved_contents(parent_type) {
                    self.ensure_container_registered(
                        &mut registry,
                        parent_id,
                        cid,
                        ContainerType::Normal,
                        None,
                    );
                    if let Some(cont) = registry.get_mut(parent_id) {
                        cont.internal_add_item_front(item_id);
                    }
                    // An unknown bag inside this one: its own contents came first.
                    if let Some(ch) = registry.get_mut(item_id) {
                        ch.parent_container = Some(parent_id);
                    }
                    if self.items_db.is_container(
                        self.items
                            .get(item_id)
                            .map_or(ItemTypeId(0), |i| i.item_type),
                    ) {
                        self.ensure_container_registered(
                            &mut registry,
                            item_id,
                            cid,
                            ContainerType::Normal,
                            None,
                        );
                        if let Some(ch) = registry.get_mut(item_id) {
                            ch.parent_container = Some(parent_id);
                        }
                    }
                }
            }
        }

        self.container_registry = registry;
    }

    /// TFS `Player::updateInventoryWeight` — `player.cpp` ~419–436.
    pub fn recompute_player_inventory_weight(&mut self, cid: CreatureId) {
        if self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_HAS_INFINITE_CAPACITY) {
            return;
        }
        let Some(player) = self.creatures.player(cid) else {
            return;
        };
        let slots = player.equipment_slots;
        let mut total = 0u32;
        for slot in slots.iter().flatten() {
            total = total.saturating_add(self.item_recursive_weight_oz(*slot));
        }
        if let Some(player) = self.creatures.player_mut(cid) {
            player.inventory_weight = total;
        }
    }

    pub(crate) fn item_recursive_weight_oz(&self, id: ItemId) -> u32 {
        let Some(item) = self.items.get(id) else {
            return 0;
        };
        let it = self.items_db.items.get(&item.item_type);
        let tw = it.map_or(0, |t| t.weight);
        let stack = it.is_some_and(|t| t.stackable());
        let mut w = item.total_weight_oz(tw, stack);
        // C++ `Container::getWeight` — only container item types aggregate child weight (`item.cpp` / `container.cpp`).
        if !self.items_db.is_container(item.item_type) {
            return w;
        }
        if let Some(c) = self.container_registry.get(id) {
            for &ch in &c.items {
                w = w.saturating_add(self.item_recursive_weight_oz(ch));
            }
        }
        w
    }
}

#[cfg(test)]
#[path = "load_tests.rs"]
mod tests;
