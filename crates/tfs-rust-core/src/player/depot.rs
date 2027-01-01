//! Player depot chest, inbox, and virtual locker runtime.
// C++ reference: `src/player.cpp` (`getDepotChest`, `getDepotLocker`, `getInbox`, `isNearDepotBox`, `getMaxDepotItems`)
//                `src/depotchest.cpp`, `src/depotlocker.cpp`, `src/inbox.cpp`

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;

use crate::container::{Container, ContainerRegistry, ContainerType};
use crate::creature::CreatureKind;
use crate::formulas::DepotLockerStructure;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::item::constants::{ITEM_DEPOT, ITEM_INBOX, ITEM_LOCKER1, ITEM_MARKET, ITEM_STORE_INBOX};
use crate::refused::LogRefused;
use crate::return_value::ReturnValue;
use crate::tile::flags as tilestate;

const INBOX_CAPACITY: u32 = 30;
const STORE_INBOX_CAPACITY: u32 = 20;

impl GameWorld {
    /// C++ `Player::getMaxDepotItems` — `player.cpp` ~4667.
    pub fn player_get_max_depot_items(&self, cid: CreatureId) -> u32 {
        let Some(p) = self.creatures.player(cid) else {
            return 2000;
        };
        if let Some(g) = self.groups.groups.get(&p.group_id)
            && g.max_depot_items != 0
        {
            return g.max_depot_items;
        }
        if self.player_is_premium(cid) {
            self.config.depot_premium_limit().unwrap_or(10_000)
        } else {
            self.config.depot_free_limit().unwrap_or(2000)
        }
    }

    /// C++ `Player::setLastDepotId` — enables depot save on logout.
    pub fn player_set_last_depot_id(&mut self, cid: CreatureId, depot_id: u32) {
        if let Some(p) = self.creatures.player_mut(cid) {
            p.last_depot_id = i32::try_from(depot_id).unwrap_or(-1);
            if let Some(ref mut persist) = p.persist {
                persist.last_depot_id = p.last_depot_id;
            }
        }
    }

    /// C++ `Player::isNearDepotBox` — `player.cpp` ~792.
    pub fn player_is_near_depot_box(&self, cid: CreatureId) -> bool {
        let Some(pos) = self.creatures.get(cid).map(|k| k.position()) else {
            return false;
        };
        for cx in -1i32..=1 {
            for cy in -1i32..=1 {
                let x = i32::from(pos.x)
                    .saturating_add(cx)
                    .clamp(0, i32::from(u16::MAX)) as u16;
                let y = i32::from(pos.y)
                    .saturating_add(cy)
                    .clamp(0, i32::from(u16::MAX)) as u16;
                let check = Position::new(x, y, pos.z);
                if let Some(tile) = self.map.get_tile(check)
                    && tile.body().flags & tilestate::DEPOT != 0
                {
                    return true;
                }
            }
        }
        false
    }

    /// Whether `root` is a depot chest, inbox, or virtual locker owned by `player`.
    pub fn player_owns_depot_root(&self, cid: CreatureId, root: ItemId) -> bool {
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        if p.inbox_root == Some(root) {
            return true;
        }
        if p.depot_chests.values().any(|&id| id == root) {
            return true;
        }
        p.depot_lockers.values().any(|&id| id == root)
    }

    /// Whether any ancestor of `item_id` is player-owned depot/inbox/locker.
    pub fn player_owns_depot_container_tree(&self, cid: CreatureId, item_id: ItemId) -> bool {
        let mut cur = Some(item_id);
        while let Some(id) = cur {
            if self.player_owns_depot_root(cid, id) {
                return true;
            }
            cur = self
                .container_registry
                .get(id)
                .and_then(|c| c.parent_container);
        }
        false
    }

    /// Resolve depot id from a map locker item — `DepotLocker::getDepotId` / `ATTR_DEPOT_ID`.
    pub fn depot_id_from_locker_item(&self, item_id: ItemId, fallback_town_id: i32) -> u32 {
        if let Some(item) = self.items.get(item_id)
            && item.attributes.as_deref().is_some_and(|a| a.has_depot_id())
        {
            return u32::from(item.depot_id());
        }
        if fallback_town_id >= 0 {
            return fallback_town_id as u32;
        }
        0
    }

    /// C++ `Player::getInbox` — `player.h` / constructor `player.cpp` ~37.
    pub fn player_get_inbox(&mut self, cid: CreatureId, auto_create: bool) -> Option<ItemId> {
        if let Some(p) = self.creatures.player(cid)
            && let Some(iid) = p.inbox_root
        {
            return Some(iid);
        }
        if !auto_create {
            return None;
        }
        let iid = self.items.insert(Item::new_single(ITEM_INBOX));
        let mut reg = std::mem::take(&mut self.container_registry);
        reg.register(Container::new_inbox(iid, INBOX_CAPACITY));
        self.container_registry = reg;
        if let Some(p) = self.creatures.player_mut(cid) {
            p.inbox_root = Some(iid);
        }
        Some(iid)
    }

    /// The Store inbox, made when it is not there yet.
    pub(crate) fn player_get_store_inbox(&mut self, cid: CreatureId) -> Option<ItemId> {
        if let Some(root) = self.creatures.player(cid)?.store_inbox_root {
            return Some(root);
        }
        let iid = self.items.insert(Item::new_single(ITEM_STORE_INBOX));
        if let Some(item) = self.items.get_mut(iid) {
            item.parent = Some(crate::cylinder::Cylinder::Inventory {
                player_id: cid,
                slot: crate::inventory::InventorySlot::StoreInbox as u8,
            });
        }
        self.container_registry
            .register(Container::new_store_inbox(iid, STORE_INBOX_CAPACITY));
        self.creatures.player_mut(cid)?.store_inbox_root = Some(iid);
        Some(iid)
    }

    /// Puts something new in front in the inbox, however full it is (`FLAG_NOLIMIT`).
    pub(crate) fn place_in_inbox(&mut self, cid: CreatureId, item_id: ItemId) {
        let Some(inbox) = self.player_get_inbox(cid, true) else {
            return;
        };
        crate::house::add_to_container_front(self, inbox, item_id);
        self.notify_container_content_changed(
            inbox,
            crate::container::ui::ContainerContentChange::Add { slot: 0 },
        );
    }

    /// C++ `Player::getDepotChest` — `player.cpp` ~810.
    pub fn player_get_depot_chest(
        &mut self,
        cid: CreatureId,
        town_id: u32,
        auto_create: bool,
    ) -> Option<ItemId> {
        if let Some(p) = self.creatures.player(cid)
            && let Some(&iid) = p.depot_chests.get(&town_id)
        {
            return Some(iid);
        }
        if !auto_create {
            return None;
        }
        let max_items = self.player_get_max_depot_items(cid);
        let cap = self.container_capacity(ITEM_DEPOT);
        let iid = self.items.insert(Item::new_single(ITEM_DEPOT));
        let mut reg = std::mem::take(&mut self.container_registry);
        reg.register(Container::new_depot(iid, town_id, cap, max_items));
        self.container_registry = reg;
        if let Some(town) = self.map.towns.get(&town_id)
            && let Some(item) = self.items.get_mut(iid)
        {
            item.set_description(format!("Depot of {}.", town.name));
        }
        self.refresh_container_derived(iid);
        if let Some(p) = self.creatures.player_mut(cid) {
            p.depot_chests.insert(town_id, iid);
        }
        Some(iid)
    }

    /// C++ `Player::getDepotLocker` — `player.cpp` ~826.
    /// 772: locker contains only a single depot chest (`crplayer.cc:2004` `LoadDepot`).
    /// 1098: locker contains market + inbox + unified depot with per-town chests.
    pub fn player_get_depot_locker(&mut self, cid: CreatureId, depot_id: u32) -> Option<ItemId> {
        let existing = self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Player(p) => p.depot_lockers.get(&depot_id).copied(),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        });
        if let Some(locker_id) = existing {
            self.sync_depot_locker_contents(cid, locker_id);
            return Some(locker_id);
        }

        use crate::formulas::DepotLockerStructure;
        match self.mechanics.profile.depot_locker_structure {
            DepotLockerStructure::ClassicDepotChest => {
                self.create_classic_depot_locker(cid, depot_id)
            }
            DepotLockerStructure::TfsMarketInbox => self.create_tfs_depot_locker(cid, depot_id),
        }
    }

    /// 772 depot locker — single depot chest directly inside the locker
    /// (`crplayer.cc:2004` `LoadDepot` → `Create(Con, GetSpecialObject(DEPOT_CHEST), 0)`).
    fn create_classic_depot_locker(&mut self, cid: CreatureId, depot_id: u32) -> Option<ItemId> {
        let locker_cap = self.container_capacity(ITEM_LOCKER1);
        let locker_iid = self.items.insert(Item::new_single(ITEM_LOCKER1));

        // Reuse existing depot chest if login already created one with loaded items.
        // `load_depot_table` calls `player_get_depot_chest` which populates
        // `player.depot_chests` but does NOT create a locker. Without this reuse,
        // creating a new empty chest would overwrite the reference to the chest
        // that holds all loaded depot items, orphaning them.
        let chest_iid = self
            .creatures
            .get(cid)
            .and_then(|k| match k {
                CreatureKind::Player(p) => p.depot_chests.get(&depot_id).copied(),
                CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
            })
            .unwrap_or_else(|| {
                let max_items = self.player_get_max_depot_items(cid);
                let chest_cap = self.container_capacity(ITEM_DEPOT);
                let new_chest = self.items.insert(Item::new_single(ITEM_DEPOT));
                let mut reg = std::mem::take(&mut self.container_registry);
                let mut chest = Container::new_depot(new_chest, depot_id, chest_cap, max_items);
                chest.parent_container = Some(locker_iid);
                reg.register(chest);
                self.container_registry = reg;
                if let Some(p) = self.creatures.player_mut(cid) {
                    p.depot_chests.insert(depot_id, new_chest);
                }
                new_chest
            });

        let mut reg = std::mem::take(&mut self.container_registry);
        let mut locker = Container::new(locker_iid, locker_cap);
        locker.depot_locker_town_id = Some(depot_id);
        reg.register(locker);
        self.container_registry = reg;

        // Re-parent the existing chest under the new locker.
        Self::link_child_in_registry(
            &mut self.container_registry,
            &mut self.items,
            locker_iid,
            chest_iid,
        );

        if let Some(p) = self.creatures.player_mut(cid) {
            p.depot_lockers.insert(depot_id, locker_iid);
        }

        self.refresh_container_chain(locker_iid);
        Some(locker_iid)
    }

    /// 1098 / TFS depot locker — market + inbox + unified depot with per-town chests.
    fn create_tfs_depot_locker(&mut self, cid: CreatureId, depot_id: u32) -> Option<ItemId> {
        let locker_cap = self.container_capacity(ITEM_LOCKER1);
        let max_items = self.player_get_max_depot_items(cid);
        let locker_iid = self.items.insert(Item::new_single(ITEM_LOCKER1));
        let market_iid = self.items.insert(Item::new_single(ITEM_MARKET));
        let inbox_id = self.player_get_inbox(cid, true)?;
        let town_count = self.map.towns.len().max(1) as u32;
        let uni_iid = self.items.insert(Item::new_single(ITEM_DEPOT));

        let mut reg = std::mem::take(&mut self.container_registry);
        let mut locker = Container::new(locker_iid, locker_cap);
        locker.depot_locker_town_id = Some(depot_id);
        reg.register(locker);

        let mut uni = Container::new(uni_iid, town_count);
        uni.max_depot_items = max_items;
        reg.register(uni);

        Self::link_child_in_registry(&mut reg, &mut self.items, locker_iid, market_iid);
        Self::link_child_in_registry(&mut reg, &mut self.items, locker_iid, inbox_id);
        Self::link_child_in_registry(&mut reg, &mut self.items, locker_iid, uni_iid);

        let mut town_ids: Vec<u32> = self.map.towns.keys().copied().collect();
        town_ids.sort_unstable_by(|a, b| b.cmp(a));
        if town_ids.is_empty() {
            town_ids.push(depot_id);
        }
        self.container_registry = reg;
        for town_id in town_ids {
            let chest_id = self.player_get_depot_chest(cid, town_id, true)?;
            let mut reg = std::mem::take(&mut self.container_registry);
            Self::link_child_in_registry(&mut reg, &mut self.items, uni_iid, chest_id);
            self.container_registry = reg;
        }

        self.refresh_container_chain(uni_iid);
        self.refresh_container_chain(locker_iid);

        if let Some(p) = self.creatures.player_mut(cid) {
            p.depot_lockers.insert(depot_id, locker_iid);
        }
        Some(locker_iid)
    }

    /// Re-parent inbox and depot chests when reopening an existing virtual locker.
    fn sync_depot_locker_contents(&mut self, cid: CreatureId, locker_id: ItemId) {
        use crate::formulas::DepotLockerStructure;
        // 772 lockers: mail/house dumps prepend in front of the chest (`SendMails`).
        // Chest stays a child; no inbox/market to sync.
        if self.mechanics.profile.depot_locker_structure == DepotLockerStructure::ClassicDepotChest
        {
            return;
        }
        let Some(inbox_id) = self.player_get_inbox(cid, false) else {
            return;
        };
        let uni_id = {
            let Some(locker) = self.container_registry.get(locker_id) else {
                return;
            };
            locker.items.get(2).copied()
        };
        let Some(uni_id) = uni_id else {
            return;
        };

        let mut reg = std::mem::take(&mut self.container_registry);
        Self::ensure_child_in_container(&mut reg, &mut self.items, locker_id, inbox_id, 1);
        let town_ids: Vec<u32> = self
            .creatures
            .get(cid)
            .and_then(|k| match k {
                CreatureKind::Player(p) => Some(p.depot_chests.keys().copied().collect()),
                CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
            })
            .unwrap_or_default();
        for town_id in town_ids {
            if let Some(chest_id) = self.player_get_depot_chest(cid, town_id, false) {
                Self::ensure_child_in_container(
                    &mut reg,
                    &mut self.items,
                    uni_id,
                    chest_id,
                    usize::MAX,
                );
            }
        }
        self.container_registry = reg;
        self.refresh_container_chain(uni_id);
        self.refresh_container_chain(locker_id);
    }

    fn link_child_in_registry(
        reg: &mut ContainerRegistry,
        items: &mut slotmap::SlotMap<ItemId, Item>,
        parent_id: ItemId,
        child_id: ItemId,
    ) {
        if let Some(parent) = reg.get_mut(parent_id)
            && !parent.contains(child_id)
        {
            parent.add_item(child_id).log_refused();
        }
        if let Some(child) = reg.get_mut(child_id) {
            child.parent_container = Some(parent_id);
        }
        if let Some(item) = items.get_mut(child_id) {
            item.parent = Some(crate::cylinder::Cylinder::Container {
                item_id: parent_id,
                index: crate::cylinder::INDEX_WHEREEVER,
            });
        }
    }

    fn ensure_child_in_container(
        reg: &mut ContainerRegistry,
        items: &mut slotmap::SlotMap<ItemId, Item>,
        parent_id: ItemId,
        child_id: ItemId,
        slot: usize,
    ) {
        if let Some(parent) = reg.get(parent_id)
            && parent.contains(child_id)
        {
            if let Some(child) = reg.get_mut(child_id) {
                child.parent_container = Some(parent_id);
            }
            if let Some(item) = items.get_mut(child_id) {
                item.parent = Some(crate::cylinder::Cylinder::Container {
                    item_id: parent_id,
                    index: crate::cylinder::INDEX_WHEREEVER,
                });
            }
            return;
        }
        if let Some(parent) = reg.get_mut(parent_id) {
            if slot == usize::MAX {
                parent.add_item(child_id).log_refused();
            } else {
                parent.insert_item(slot, child_id).log_refused();
            }
        }
        if let Some(child) = reg.get_mut(child_id) {
            child.parent_container = Some(parent_id);
        }
        if let Some(item) = items.get_mut(child_id) {
            item.parent = Some(crate::cylinder::Cylinder::Container {
                item_id: parent_id,
                index: crate::cylinder::INDEX_WHEREEVER,
            });
        }
    }

    pub(crate) fn container_capacity(&self, server_id: ItemTypeId) -> u32 {
        self.items_db
            .items
            .get(&server_id)
            .and_then(|t| t.xml_attributes.get("containersize"))
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(20)
            .max(1)
    }

    /// Universal depot parent + limit for `DepotChest::queryAdd` — `depotchest.cpp`.
    pub(crate) fn depot_limit_holder(&self, depot_chest_id: ItemId) -> Option<(ItemId, u32)> {
        let chest = self.container_registry.get(depot_chest_id)?;
        if chest.container_type != ContainerType::Depot {
            return None;
        }
        let max = chest.max_depot_items;
        if let Some(parent_id) = chest.parent_container {
            return Some((parent_id, max));
        }
        Some((depot_chest_id, max))
    }

    /// Depot places a move of `count` of `item_id` from outside the depot takes:
    /// a split part is one object, a whole object `CountObjects(Obj)` (`operate.cc:1368-1372`).
    /// A merge onto an existing stack takes none (`operate.cc:1507`, `Merge` passes 0); merges
    /// go through `stack_merge_772`, which therefore never checks depot space.
    pub(crate) fn depot_add_count_for_item(&self, item_id: ItemId, count: u32) -> u32 {
        let Some(item) = self.items.get(item_id) else {
            return 1;
        };
        let stackable = self
            .items_db
            .items
            .get(&item.item_type)
            .is_some_and(|t| t.stackable());
        if stackable && u32::from(item.count) != count {
            return 1;
        }
        if self.items_db.is_container(item.item_type) {
            return self
                .container_registry
                .get(item_id)
                .map_or(1, |c| c.total_item_count.saturating_add(1));
        }
        1
    }

    /// 772 `CheckDepotSpace` (`operate.cc:646-672`): `add_count` more objects anywhere inside a
    /// depot must fit its limit, else CONTAINERFULL. The caller has ruled out a source that is
    /// already in the same depot.
    pub(crate) fn check_depot_space(
        &self,
        dest: ItemId,
        add_count: u32,
        actor: Option<CreatureId>,
    ) -> Result<(), ReturnValue> {
        let Some((holder_id, max_items)) = self.depot_space_holder(dest, actor) else {
            return Ok(());
        };
        let held = self.container_registry.get(holder_id).map_or(0, |c| {
            // 772 `CountObjects(locker) - 1`: the chest itself is not a depot item
            // (`moveuse.cc:640`).
            if c.depot_locker_town_id.is_some()
                && self.mechanics.profile.depot_locker_structure
                    == DepotLockerStructure::ClassicDepotChest
            {
                c.total_item_count.saturating_sub(1)
            } else {
                c.total_item_count
            }
        });
        if held.saturating_add(add_count) > max_items {
            return Err(ReturnValue::ContainerNotEnoughRoom);
        }
        Ok(())
    }

    /// The container whose holding count is the depot's item count, and the depot limit, for
    /// `dest` or its nearest depot ancestor (`IsHeldByContainer(Destination, Player->Depot)`).
    pub(crate) fn depot_space_holder(
        &self,
        dest: ItemId,
        actor: Option<CreatureId>,
    ) -> Option<(ItemId, u32)> {
        let mut cur = Some(dest);
        while let Some(id) = cur {
            let c = self.container_registry.get(id)?;
            if c.container_type == ContainerType::Depot {
                return self.depot_limit_holder(id);
            }
            // 772 locker: items may lie beside the chest (mail dumps); the limit is the actor's.
            if c.depot_locker_town_id.is_some()
                && self.mechanics.profile.depot_locker_structure
                    == DepotLockerStructure::ClassicDepotChest
            {
                return actor.map(|a| (id, self.player_get_max_depot_items(a)));
            }
            cur = c.parent_container;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tfs_rust_common::Position;

    use crate::container::ContainerType;
    use crate::item::constants::ITEM_DEPOT;
    use crate::test_world::support::{insert_player, minimal_world, test_player};
    use crate::tile::{Tile, TileBody, flags as tilestate};
    use tfs_rust_common::enums::ZoneType;

    #[test]
    fn is_near_depot_box_detects_depot_tile_flag() {
        let mut world = minimal_world();
        let pos = Position::new(100, 100, 7);
        world.map.insert_tile(
            pos,
            Tile::Normal(TileBody {
                ground: Some(ItemTypeId(100)),

                ground_item: None,
                stacks: None,
                flags: tilestate::DEPOT,
                zone: ZoneType::Normal,
            }),
        );
        let cid = insert_player(&mut world, test_player("depot", pos));
        assert!(world.player_is_near_depot_box(cid));
    }

    #[test]
    fn depot_chest_lazy_create_and_owns() {
        let mut world = minimal_world();
        let pos = Position::new(50, 50, 7);
        let cid = insert_player(&mut world, test_player("depot", pos));
        let chest = world
            .player_get_depot_chest(cid, 1, true)
            .expect("depot chest");
        assert!(world.player_owns_depot_root(cid, chest));
        let cont = world.container_registry.get(chest).expect("registered");
        assert_eq!(cont.container_type, ContainerType::Depot);
        assert_eq!(
            world.items.get(chest).map(|i| i.item_type),
            Some(ITEM_DEPOT)
        );
    }

    #[test]
    fn player_set_last_depot_id_updates_runtime() {
        let mut world = minimal_world();
        let pos = Position::new(50, 50, 7);
        let cid = insert_player(&mut world, test_player("depot", pos));
        world.player_set_last_depot_id(cid, 5);
        assert_eq!(
            world.creatures.get(cid).and_then(|k| match k {
                CreatureKind::Player(p) => Some(p.last_depot_id),
                _ => None,
            }),
            Some(5)
        );
    }

    /// Regression: opening a depot locker after login must reuse the chest
    /// that `load_depot_table` already created with loaded items, not create
    /// a new empty chest that orphans the old one.
    #[test]
    fn classic_depot_locker_reuses_existing_chest() {
        let mut world = minimal_world();
        // Force 772 depot locker structure (single chest inside locker).
        world.mechanics.profile.depot_locker_structure =
            crate::formulas::DepotLockerStructure::ClassicDepotChest;
        let pos = Position::new(50, 50, 7);
        let cid = insert_player(&mut world, test_player("depot", pos));

        // Simulate login: create a depot chest and add an item to it.
        let chest = world
            .player_get_depot_chest(cid, 1, true)
            .expect("depot chest");
        let coin = world.items.insert(Item::new_single(2148));
        if let Some(cont) = world.container_registry.get_mut(chest) {
            let _ = cont.add_item(coin);
        }
        world.refresh_container_derived(chest);

        // Now open the depot locker (as the player would by clicking the depot).
        let locker = world.player_get_depot_locker(cid, 1).expect("depot locker");

        // The locker should contain the SAME chest, not a new empty one.
        let locker_cont = world
            .container_registry
            .get(locker)
            .expect("locker registered");
        assert_eq!(locker_cont.items.len(), 1);
        assert_eq!(locker_cont.items[0], chest);

        // The chest should still contain the coin.
        let chest_cont = world
            .container_registry
            .get(chest)
            .expect("chest registered");
        assert_eq!(chest_cont.items.len(), 1);
        assert_eq!(chest_cont.items[0], coin);

        // player.depot_chests should still point to the original chest.
        let stored_chest = world
            .creatures
            .get(cid)
            .and_then(|k| match k {
                CreatureKind::Player(p) => p.depot_chests.get(&1).copied(),
                _ => None,
            })
            .expect("depot_chests entry");
        assert_eq!(stored_chest, chest);
    }

    /// Virtual locker is not on a tile — `resolve_item_parent_cylinder` must not
    /// invent a tile parent (`build_container_open_packet` has_parent).
    #[test]
    fn virtual_depot_locker_parent_is_none_without_tile() {
        let mut world = minimal_world();
        world.mechanics.profile.depot_locker_structure =
            crate::formulas::DepotLockerStructure::ClassicDepotChest;
        let pos = Position::new(50, 50, 7);
        let cid = insert_player(&mut world, test_player("locker", pos));
        let locker = world.player_get_depot_locker(cid, 1).expect("locker");
        assert!(
            world.items.get(locker).is_some_and(|i| i.parent.is_none()),
            "virtual locker has no cylinder parent"
        );
        assert_eq!(
            world.resolve_item_parent_cylinder(locker),
            None,
            "locker open must not invent a tile parent"
        );
        let chest = world
            .creatures
            .get(cid)
            .and_then(|k| match k {
                CreatureKind::Player(p) => p.depot_chests.get(&1).copied(),
                _ => None,
            })
            .expect("chest");
        assert!(
            matches!(
                world.resolve_item_parent_cylinder(chest),
                Some(crate::cylinder::Cylinder::Container { item_id, .. }) if item_id == locker
            ),
            "chest parent is the virtual locker"
        );
    }
}
