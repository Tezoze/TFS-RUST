//! House ownership change — TFS `House::setOwner` with corpus eviction target.
//!
//! Pack surface: `house.cpp` `House::setOwner` (~27) / `kickPlayer` (~143).
//! Corpus: `CleanHouse` (`houses.cc` ~855) `MoveObject` into a temp **DEPOT_LOCKER**
//! (`CreateTempDepot`), same layer as `SendMail` — not nested `DEPOT_CHEST`, not inbox.

use tfs_rust_common::Position;

use crate::container::ui::ContainerContentChange;
use crate::formulas::DepotLockerStructure;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::item::constants::ITEM_LETTER_STAMPED;
use crate::player_flags::{PLAYER_FLAG_CAN_EDIT_HOUSES, has_player_flag};
use crate::tile::Tile;

use super::access::AccessHouseLevel;
use super::rent::HOUSE_MONTH_SECS;
use crate::refused::LogRefused;
use tfs_rust_common::PlayerGuid;

impl GameWorld {
    /// C++ `House::setOwner` — eviction, kick, wake beds, clear lists, then assign.
    /// Sends no letter; a won auction sends its own (`house_deliver_auction_welcome`).
    pub fn house_set_owner(&mut self, house_id: u32, new_guid: PlayerGuid, now_unix: u32) {
        let old = self
            .houses
            .houses
            .get(&house_id)
            .and_then(|a| a.owner_guid)
            .unwrap_or(PlayerGuid::new(0));
        if old == new_guid && self.houses.records.contains_key(&house_id) {
            self.houses.set_owner(house_id, new_guid);
            return;
        }
        self.houses.mark_persist();
        if old != PlayerGuid::new(0) {
            // `CleanHouse` runs only when nobody takes the house over (`houses.c:954` and
            // the eviction paths): a transfer leaves the items and door lists in place.
            if new_guid == PlayerGuid::new(0) {
                self.house_transfer_to_depot(house_id, old);
            }
            self.house_kick_occupants(house_id);
            self.house_wake_beds(house_id);
            self.houses.clear_lists(house_id);
        }
        self.houses.set_owner(house_id, new_guid);
        if new_guid != PlayerGuid::new(0)
            && let Some(&cid) = self.player_by_guid.get(&new_guid)
            && let Some(k) = self.creatures.get(cid)
        {
            self.houses.set_owner_name(house_id, k.base().name.clone());
        }
        if let Some(rec) = self.houses.records.get_mut(&house_id) {
            rec.clear_bid();
            rec.warnings = 0;
            if new_guid != PlayerGuid::new(0) {
                rec.paid_until = now_unix.saturating_add(HOUSE_MONTH_SECS);
                // `LastTransition` moves on a paid auction and a transfer (`houses.c:850`,
                // `:960`); an eviction leaves it (`ClearHouse`).
                rec.last_transition = now_unix;
            }
        }
    }

    /// `CleanHouse` (`houses.c:731-770`): every field of the house and the hooked walls
    /// next to it, field by field (floor, x, y), into the owner's depot locker. Each moved
    /// object goes to the front, so the last one moved ends on top.
    pub fn house_transfer_to_depot(&mut self, house_id: u32, owner_guid: PlayerGuid) {
        let town_id = self.houses.records.get(&house_id).map_or(0, |r| r.town_id);
        let mut move_ids: Vec<ItemId> = Vec::new();
        for pos in super::fields::house_clean_fields(self, house_id) {
            self.house_clean_field(pos, &mut move_ids);
        }
        if let Some(&cid) = self.player_by_guid.get(&owner_guid)
            && self.town_depot_insert_root(cid, town_id).is_some()
        {
            for iid in move_ids {
                self.house_add_item_to_town_depot(cid, town_id, iid);
            }
            return;
        }
        self.houses
            .pending_depot_dumps
            .entry(owner_guid.get())
            .or_default()
            .extend(move_ids);
        self.houses
            .pending_depot_town
            .insert(owner_guid.get(), town_id);
    }

    /// `CleanField` (`houses.c:690-725`), objects in field order (top layer, then the
    /// stack from its top): a name door loses its text and editor; a movable TAKE object
    /// goes to the depot; any other container gives its contents to the depot; any other
    /// movable object is deleted.
    fn house_clean_field(&mut self, pos: Position, moved: &mut Vec<ItemId>) {
        let Some(tile) = self.map.get_tile(pos) else {
            return;
        };
        let body = tile.body();
        let objects: Vec<ItemId> = body
            .top_items()
            .iter()
            .chain(body.down_items().iter())
            .copied()
            .collect();
        for id in objects {
            let Some(item) = self.items.get(id) else {
                continue;
            };
            let item_type = item.item_type;
            if self.door_ids.is_name_door(item_type.get())
                && let Some(door) = self.items.get_mut(id)
            {
                door.reset_text();
                door.reset_writer();
            }
            let Some(it) = self.items_db.items.get(&item_type) else {
                continue;
            };
            let (movable, take) = (it.moveable(), it.takeable());
            if movable && take {
                // `MoveObject`: detach only; `internal_remove_item_from_tile` would free the
                // item and leave the depot with dead ids.
                if self.detach_item_from_tile(pos, id).is_ok() {
                    moved.push(id);
                }
                continue;
            }
            let contents = self
                .container_registry
                .get(id)
                .map_or_default(|c| c.items.clone());
            for child in contents {
                self.internal_remove_item_from_container(id, child)
                    .log_refused();
                moved.push(child);
            }
            if movable {
                self.internal_remove_item_from_tile(pos, id, u16::MAX)
                    .log_refused();
            }
        }
    }

    /// Attach house tiles, doors, and beds from the OTBM index (TFS `House::addTile`).
    pub fn house_scan_map(&mut self) {
        let found = std::mem::take(&mut self.map.house_tiles);
        for (house_id, pos, items) in found {
            self.houses.attach_tile(house_id, pos);
            for iid in items {
                let Some(item) = self.items.get(iid) else {
                    continue;
                };
                let door = item.attributes.as_deref().map_or(0, |a| a.get_door_id());
                if door != 0 {
                    self.houses.attach_door(house_id, door, iid);
                }
                if self
                    .items_db
                    .items
                    .get(&item.item_type)
                    .is_some_and(|t| t.is_bed())
                {
                    self.houses.attach_bed(house_id, iid);
                }
            }
        }
    }

    pub fn house_kick_occupants(&mut self, house_id: u32) {
        let entry = self
            .houses
            .records
            .get(&house_id)
            .map_or_default(|r| r.entry_pos);
        let tiles = self
            .houses
            .records
            .get(&house_id)
            .map_or_default(|r| r.tiles.clone());
        let mut cids = Vec::new();
        for pos in tiles {
            if let Some(tile) = self.map.get_tile(pos) {
                cids.extend(tile.body().creatures().iter().copied());
            }
        }
        for cid in cids {
            self.teleport_creature(cid, entry.x, entry.y, entry.z, false)
                .log_refused();
        }
    }

    pub fn house_wake_beds(&mut self, house_id: u32) {
        let beds: Vec<ItemId> = self
            .houses
            .records
            .get(&house_id)
            .map_or_default(|r| r.beds.clone());
        for bed in beds {
            self.bed_wake_up(bed);
        }
    }

    /// [`crate::house::HouseManager::access_level`] of a player creature.
    pub(crate) fn house_access_level_of(
        &self,
        house_id: u32,
        cid: CreatureId,
        can_edit_houses: bool,
    ) -> AccessHouseLevel {
        match self.creatures.player(cid) {
            Some(p) => self.houses.access_level(
                house_id,
                &crate::house::HouseVisitor::of(p),
                can_edit_houses,
            ),
            None => AccessHouseLevel::NotInvited,
        }
    }

    /// [`crate::house::HouseManager::can_edit_list`] of a player creature.
    pub(crate) fn house_can_edit_list_of(
        &self,
        house_id: u32,
        list_id: u32,
        cid: CreatureId,
        can_edit_houses: bool,
    ) -> bool {
        crate::house::can_edit_access_list(
            self.house_access_level_of(house_id, cid, can_edit_houses),
            list_id,
        )
    }

    /// C++ `House::kickPlayer` — `house.cpp` (~143).
    pub fn house_kick_player(
        &mut self,
        house_id: u32,
        kicker: CreatureId,
        target: CreatureId,
    ) -> bool {
        if self.creatures.player(kicker).is_none() || self.creatures.player(target).is_none() {
            return false;
        }
        let kicker_edit =
            has_player_flag(self.player_group_flags(kicker), PLAYER_FLAG_CAN_EDIT_HOUSES);
        let target_edit =
            has_player_flag(self.player_group_flags(target), PLAYER_FLAG_CAN_EDIT_HOUSES);
        if target_edit {
            return false;
        }
        let kicker_lv = self.house_access_level_of(house_id, kicker, kicker_edit);
        let target_lv = self.house_access_level_of(house_id, target, false);
        if kicker_lv < target_lv || kicker_lv == AccessHouseLevel::NotInvited {
            return false;
        }
        let pos = self.creatures.get(target).map(|k| k.position());
        let on_house = pos.is_some_and(
            |p| matches!(self.map.get_tile(p), Some(Tile::House(h)) if h.house_id == house_id),
        );
        if !on_house {
            return false;
        }
        let entry = self
            .houses
            .records
            .get(&house_id)
            .map_or_default(|r| r.entry_pos);
        self.teleport_creature(target, entry.x, entry.y, entry.z, false)
            .unwrap_or(false)
    }

    /// Login on a house field: a player not invited as of their last logout, without
    /// `ENTER_HOUSES`, goes to the exit (`crplayer.c:1016-1017`, `IsInvited(HouseID, this,
    /// LastLogoutTime)`).
    pub fn house_relocate_if_uninvited(&mut self, cid: CreatureId) {
        let Some(p) = self.creatures.player(cid) else {
            return;
        };
        let edit = has_player_flag(self.player_group_flags(cid), PLAYER_FLAG_CAN_EDIT_HOUSES);
        let pos = p.base.position;
        let last_logout = p.persist.as_ref().map_or(0, |b| b.player_row.lastlogout);
        let Some(Tile::House(h)) = self.map.get_tile(pos) else {
            return;
        };
        let house_id = h.house_id;
        if edit
            || !self.houses.houses.contains_key(&house_id)
            || self.houses.is_invited_as_of(
                house_id,
                &crate::house::HouseVisitor::of(p),
                last_logout,
            )
        {
            return;
        }
        let Some(entry) = self.houses.records.get(&house_id).map(|r| r.entry_pos) else {
            return;
        };
        self.teleport_creature(cid, entry.x, entry.y, entry.z, false)
            .log_refused();
    }

    pub fn house_deliver_letter(&mut self, owner_guid: PlayerGuid, town_id: u32, text: String) {
        let mut letter = Item::new_single(ITEM_LETTER_STAMPED);
        letter.set_text(text);
        let iid = self.items.insert(letter);
        if let Some(&cid) = self.player_by_guid.get(&owner_guid)
            && self.town_depot_insert_root(cid, town_id).is_some()
        {
            self.house_add_item_to_town_depot(cid, town_id, iid);
            return;
        }
        self.houses
            .pending_depot_dumps
            .entry(owner_guid.get())
            .or_default()
            .push(iid);
        self.houses
            .pending_depot_town
            .insert(owner_guid.get(), town_id);
    }

    pub fn lua_script_house_set_owner(&mut self, house_id: u32, guid: PlayerGuid) {
        let now = super::persist::unix_now();
        self.house_set_owner(house_id, guid, now);
    }

    /// TFS `House:setAccessList`; guest and subowner lists then `KickGuests` (`houses.c:363`).
    pub fn lua_script_house_set_access_list(&mut self, house_id: u32, list_id: u32, text: String) {
        let cache = self.houses.name_to_guid.clone();
        self.houses
            .apply_list_row(house_id, list_id, &text, |n| cache.get(n).copied());
        self.house_access_list_changed(house_id, list_id);
    }

    pub fn lua_script_house_kick_player(
        &mut self,
        house_id: u32,
        kicker: u64,
        target: u64,
    ) -> bool {
        let Some(kicker_cid) = self.resolve_creature_u64(kicker) else {
            return false;
        };
        let Some(target_cid) = self.resolve_creature_u64(target) else {
            return false;
        };
        self.house_kick_player(house_id, kicker_cid, target_cid)
    }

    /// 772 `CleanHouse` / `SendMail`: locker root. 1098: town chest (`queryAdd` rejects locker).
    pub(super) fn town_depot_insert_root(
        &mut self,
        cid: CreatureId,
        town_id: u32,
    ) -> Option<ItemId> {
        match self.mechanics.profile.depot_locker_structure {
            DepotLockerStructure::ClassicDepotChest => self.player_get_depot_locker(cid, town_id),
            DepotLockerStructure::TfsMarketInbox => self.player_get_depot_chest(cid, town_id, true),
        }
    }

    pub fn house_add_item_to_town_depot(&mut self, cid: CreatureId, town_id: u32, item_id: ItemId) {
        let Some(dest) = self.town_depot_insert_root(cid, town_id) else {
            return;
        };
        add_to_container_front(self, dest, item_id);
        self.notify_container_content_changed(dest, ContainerContentChange::Add { slot: 0 });
    }
}

pub(crate) fn add_to_container_front(world: &mut GameWorld, container: ItemId, item_id: ItemId) {
    let mut reg = std::mem::take(&mut world.container_registry);
    if reg.get(container).is_none() {
        let cap = 32;
        reg.register(crate::container::Container::new(container, cap));
    }
    if let Some(c) = reg.get_mut(container) {
        c.internal_add_item_front(item_id);
    }
    if let Some(ch) = reg.get_mut(item_id) {
        ch.parent_container = Some(container);
    }
    if let Some(item) = world.items.get_mut(item_id) {
        item.parent = Some(crate::cylinder::Cylinder::Container {
            item_id: container,
            index: crate::cylinder::INDEX_WHEREEVER,
        });
    }
    world.container_registry = reg;
    // `internal_add_item_front` does not touch `total_item_count`. Depot-tile
    // "Your depot contains N items" reads that cache (`stepping_tiles.rs`).
    world.refresh_container_chain(container);
    // Mail or house items reaching an unloaded depot pause (`SaveDepot`, `moveuse.c:1076`).
    world.start_decay(item_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::house::HouseManager;
    use crate::test_support::{insert_player, minimal_world, test_player};
    use crate::tile::{HouseTile, Tile, TileBody};
    use tfs_rust_common::ItemTypeId;
    use tfs_rust_common::Position;
    use tfs_rust_common::enums::ZoneType;

    #[test]
    fn eviction_clears_lists_and_kicks() {
        let mut world = minimal_world();
        let pos = Position::new(50, 50, 7);
        let entry = Position::new(51, 50, 7);
        world.map.insert_tile(
            pos,
            Tile::House(HouseTile {
                inner: TileBody {
                    flags: 0,
                    zone: ZoneType::Protection,
                    ..TileBody::new()
                },
                house_id: 1,
            }),
        );
        world.map.insert_tile(entry, Tile::empty_normal());
        world.houses.ensure_houses([1]);
        if let Some(rec) = world.houses.records.get_mut(&1) {
            rec.entry_pos = entry;
            rec.tiles.push(pos);
            rec.town_id = 1;
        }
        world.houses.set_owner(1, PlayerGuid::new(10));
        world
            .houses
            .apply_list_row(1, crate::house::GUEST_LIST, "guest", |_| Some(30));
        let cid = insert_player(&mut world, test_player("Owner", pos));
        if let crate::creature::CreatureKind::Player(p) = world.creatures.get_mut(cid).unwrap() {
            p.guid = PlayerGuid::new(10);
        }
        world.player_by_guid.insert(PlayerGuid::new(10), cid);
        world.house_set_owner(1, PlayerGuid::new(0), 1_000);
        assert!(world.houses.houses.get(&1).unwrap().owner_guid.is_none());
        assert!(world.houses.houses.get(&1).unwrap().guests.is_empty());
        let _ = HouseManager::default();
    }

    /// House 1 on (50,50,7) owned by guid 10 with name door 1210 listing "Alice", and
    /// Alice (guid 1) beside it. Returns `(door, alice)`.
    fn house_with_name_door(world: &mut GameWorld) -> (ItemId, CreatureId) {
        let pos = Position::new(50, 50, 7);
        world.map.insert_tile(
            pos,
            Tile::House(HouseTile {
                inner: TileBody::new(),
                house_id: 1,
            }),
        );
        world.houses.ensure_houses([1]);
        if let Some(rec) = world.houses.records.get_mut(&1) {
            rec.tiles.push(pos);
            rec.town_id = 1;
        }
        world.houses.set_owner(1, PlayerGuid::new(10));
        world.door_ids.name_door.insert(1210, 1211);
        let mut door = Item::new_single(1210);
        door.parent = Some(crate::cylinder::Cylinder::Tile { pos });
        door.set_text("Alice\n");
        door.set_writer("Owner");
        let door = world.items.insert(door);
        if let Some(tile) = world.map.get_tile_mut(pos) {
            tile.add_item(door);
        }
        let alice = insert_player(world, test_player("Alice", Position::new(50, 51, 7)));
        assert!(crate::doors::name_door_allowed(world, alice, door));
        (door, alice)
    }

    /// `CleanHouse` → `CleanField` (`houses.c:700-705`) empties every name door when the
    /// house goes back to nobody: the old list opens nothing.
    #[test]
    fn eviction_clears_name_door_lists() {
        let mut world = minimal_world();
        let (door, alice) = house_with_name_door(&mut world);
        world.house_set_owner(1, PlayerGuid::new(0), 1_000);
        assert!(!crate::doors::name_door_allowed(&world, alice, door));
        let item = world.items.get(door).expect("door stays");
        assert_eq!((item.text(), item.writer()), ("", ""));
    }

    /// A transfer to a new owner skips `CleanHouse` (`houses.c:954`): the door keeps
    /// its list, and the old owner's items stay in the house.
    #[test]
    fn transfer_to_new_owner_keeps_name_door_lists_and_items() {
        use std::sync::Arc;
        use tfs_rust_content::otb::ItemType;

        let mut world = minimal_world();
        let mut db = (*world.items_db).clone();
        db.items.insert(
            ItemTypeId(2148),
            ItemType {
                server_id: 2148,
                flags: (1 << 5) | (1 << 6),
                ..ItemType::default()
            },
        );
        world.items_db = Arc::new(db);
        let (door, alice) = house_with_name_door(&mut world);
        let pos = Position::new(50, 50, 7);
        let gold = world.items.insert(Item::new_single(2148));
        let _ =
            world.internal_add_item_to_tile(pos, gold, crate::cylinder::CylinderFlags::NO_LIMIT);
        world.house_set_owner(1, PlayerGuid::new(20), 1_000);
        assert!(crate::doors::name_door_allowed(&world, alice, door));
        let tile = world.map.get_tile(pos).expect("tile");
        assert!(tile.body().down_items().contains(&gold), "items stay put");
        assert!(!world.houses.pending_depot_dumps.contains_key(&10));
    }

    const ROOM: Position = Position {
        x: 100,
        y: 100,
        z: 7,
    };
    const EXIT: Position = Position {
        x: 100,
        y: 102,
        z: 7,
    };

    /// House 1 handed from guid 10 to guid 20 at time 5000, with "Guest" on its guest
    /// list. A player `name`/`guid` who last logged out at `last_logout` logs in on its
    /// floor; returns where they end up.
    fn login_position_after_transfer(name: &str, guid: u32, last_logout: u64) -> Position {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        };
        let mut world = beat_driven_test_world();
        ensure_walkable_tile(&mut world.map, EXIT, TEST_SYNTHETIC_GROUND_WP);
        world.map.insert_tile(
            ROOM,
            Tile::House(HouseTile {
                inner: TileBody {
                    ground: Some(TEST_SYNTHETIC_GROUND_WP),
                    ..TileBody::new()
                },
                house_id: 1,
            }),
        );
        world.houses.attach_tile(1, ROOM);
        if let Some(rec) = world.houses.records.get_mut(&1) {
            rec.entry_pos = EXIT;
        }
        world.houses.set_owner(1, PlayerGuid::new(10));
        world.house_set_owner(1, PlayerGuid::new(20), 5_000);
        world
            .houses
            .apply_list_row(1, crate::house::GUEST_LIST, "Guest", |_| None);
        let mut player = test_player(name, ROOM);
        player.guid = PlayerGuid::new(guid);
        if let Some(persist) = player.persist.as_mut() {
            persist.player_row.lastlogout = last_logout;
        }
        let cid = insert_player(&mut world, player);
        world.map.register_creature_at(ROOM, cid);
        world.house_relocate_if_uninvited(cid);
        world.creatures.get(cid).map_or(ROOM, |k| k.position())
    }

    /// `crplayer.c:1017` checks `IsInvited` as of the last logout: a guest who logged out
    /// before the house changed hands (`LastTransition`, `houses.c:177,200`) goes to the
    /// exit; one who logged out after it stays.
    #[test]
    fn login_relocates_guest_whose_logout_predates_transfer() {
        assert_eq!(login_position_after_transfer("Guest", 30, 4_999), EXIT);
        assert_eq!(login_position_after_transfer("Guest", 30, 5_000), ROOM);
        assert_eq!(login_position_after_transfer("Guest", 30, 6_000), ROOM);
        // The owner is always invited (`IsOwner` takes no time).
        assert_eq!(login_position_after_transfer("Owner", 20, 0), ROOM);
        assert_eq!(login_position_after_transfer("Stranger", 40, 6_000), EXIT);
    }

    #[test]
    fn house_scan_uses_otbm_index() {
        let mut world = minimal_world();
        let pos = Position::new(50, 50, 7);
        world.map.insert_tile(
            pos,
            Tile::House(HouseTile {
                inner: TileBody {
                    flags: 0,
                    zone: ZoneType::Protection,
                    ..TileBody::new()
                },
                house_id: 9,
            }),
        );
        world
            .map
            .insert_tile(Position::new(1, 1, 7), Tile::empty_normal());
        world.map.house_tiles.push((9, pos, Vec::new()));
        world.house_scan_map();
        let rec = world.houses.records.get(&9).expect("house");
        assert_eq!(rec.tiles, vec![pos]);
        assert!(world.map.house_tiles.is_empty());
    }

    #[test]
    fn leavehouse_keeps_unmoveable_table_moves_takeable() {
        use std::sync::Arc;
        use tfs_rust_content::otb::ItemType;

        let mut world = minimal_world();
        let mut db = (*world.items_db).clone();
        db.items.insert(
            ItemTypeId(1632),
            ItemType {
                server_id: 1632,
                allow_pickupable: true,
                moveable_override: Some(false),
                ..ItemType::default()
            },
        );
        db.items.insert(
            ItemTypeId(2148),
            ItemType {
                server_id: 2148,
                flags: (1 << 5) | (1 << 6),
                ..ItemType::default()
            },
        );
        world.items_db = Arc::new(db);

        let pos = Position::new(50, 50, 7);
        world.map.insert_tile(
            pos,
            Tile::House(HouseTile {
                inner: TileBody {
                    flags: 0,
                    zone: ZoneType::Protection,
                    ..TileBody::new()
                },
                house_id: 1,
            }),
        );
        world.houses.ensure_houses([1]);
        if let Some(rec) = world.houses.records.get_mut(&1) {
            rec.tiles.push(pos);
            rec.town_id = 1;
        }
        world.houses.set_owner(1, PlayerGuid::new(10));

        let table = world.items.insert(Item::new_single(1632));
        let gold = world.items.insert(Item::new_single(2148));
        let _ =
            world.internal_add_item_to_tile(pos, table, crate::cylinder::CylinderFlags::NO_LIMIT);
        let _ =
            world.internal_add_item_to_tile(pos, gold, crate::cylinder::CylinderFlags::NO_LIMIT);

        world.house_set_owner(1, PlayerGuid::new(0), 1_000);

        let tile = world.map.get_tile(pos).expect("tile");
        let on_tile: Vec<_> = tile
            .body()
            .down_items()
            .iter()
            .chain(tile.body().top_items().iter())
            .copied()
            .collect();
        assert!(on_tile.contains(&table), "unmoveable table must stay");
        assert!(!on_tile.contains(&gold), "TAKE gold goes to depot");
        assert!(
            world
                .houses
                .pending_depot_dumps
                .get(&10)
                .is_some_and(|v| v.contains(&gold))
        );
        assert!(
            world.items.get(gold).is_some(),
            "TAKE items must survive tile detach"
        );
    }

    #[test]
    fn leavehouse_online_depot_keeps_item_instances() {
        use std::sync::Arc;
        use tfs_rust_content::otb::ItemType;

        let mut world = minimal_world();
        world.mechanics.profile.depot_locker_structure =
            crate::formulas::DepotLockerStructure::ClassicDepotChest;
        let mut db = (*world.items_db).clone();
        db.items.insert(
            ItemTypeId(2148),
            ItemType {
                server_id: 2148,
                flags: (1 << 5) | (1 << 6),
                ..ItemType::default()
            },
        );
        world.items_db = Arc::new(db);

        let pos = Position::new(50, 50, 7);
        world.map.insert_tile(
            pos,
            Tile::House(HouseTile {
                inner: TileBody {
                    flags: 0,
                    zone: ZoneType::Protection,
                    ..TileBody::new()
                },
                house_id: 1,
            }),
        );
        world.houses.ensure_houses([1]);
        if let Some(rec) = world.houses.records.get_mut(&1) {
            rec.tiles.push(pos);
            rec.town_id = 1;
        }
        world.houses.set_owner(1, PlayerGuid::new(10));
        let cid = insert_player(&mut world, test_player("Owner", pos));
        if let crate::creature::CreatureKind::Player(p) = world.creatures.get_mut(cid).unwrap() {
            p.guid = PlayerGuid::new(10);
        }
        world.player_by_guid.insert(PlayerGuid::new(10), cid);

        let gold = world.items.insert(Item::new_single(2148));
        let _ =
            world.internal_add_item_to_tile(pos, gold, crate::cylinder::CylinderFlags::NO_LIMIT);

        world.house_set_owner(1, PlayerGuid::new(0), 1_000);

        let locker = world.player_get_depot_locker(cid, 1).expect("locker");
        let chest = world.player_get_depot_chest(cid, 1, false).expect("chest");
        let in_locker = world
            .container_registry
            .get(locker)
            .is_some_and(|c| c.items.contains(&gold));
        let in_chest = world
            .container_registry
            .get(chest)
            .is_some_and(|c| c.items.contains(&gold));
        assert!(in_locker, "gold must be in town depot locker (CleanHouse)");
        assert!(!in_chest, "gold must not be nested inside the depot chest");
        assert!(world.items.get(gold).is_some());
        assert_eq!(
            world.items.get(gold).map(|i| i.item_type),
            Some(ItemTypeId(2148))
        );
    }
}
