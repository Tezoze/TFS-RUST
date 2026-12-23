//! Houses: access lists, beds, rent, auctions, persistence, edit windows.
//!
//! Domain: TFS `house.cpp` `House` / `Door` / `AccessList`.
//! Outcomes: 772 `houses.cc` rent/eviction/auction settlement; TFS pack lists/XML/Lua.

mod access;
mod auction;
mod depot_cash;
mod fields;
mod kick;
mod legacy_ids;
mod look;
pub mod loss_guard;
mod offline_payment;
mod ownership;
mod persist;
mod policy;
mod registry;
mod rent;
mod serialize;
mod spells_772;
mod tick;
mod window;

pub use access::{
    AccessHouseLevel, AccessList, GUEST_LIST, HouseAccess, HouseVisitor, MAX_GUEST_LINES,
    MAX_SUBOWNER_LINES, SUBOWNER_LIST, can_edit_access_list, door_text_allows, list_allows,
};
pub use auction::{AuctionOutcome, auction_paid_until, decide_auction};
pub(crate) use fields::house_field_owner;
pub(crate) use ownership::add_to_container_front;
pub use registry::{House, HouseRentPeriod};
pub use rent::{HOUSE_GRACE_SECS, HOUSE_MONTH_SECS, RentAction, decide_rent};
pub use serialize::{
    DecodedHouseItems, HouseItemLoss, LoadedHouseItem, apply_decoded_house_items,
    decode_all_tile_store_rows, decode_tile_store_blob, encode_house_tile_store,
    encode_house_tiles,
};
pub use window::{HouseEditSession, house_window_door_id_ok, house_window_id_ok};

use std::collections::{HashMap, HashSet};

use tfs_rust_common::Position;
use tfs_rust_content::house_prices::{HouseRentPolicy, compute_rent};
use tfs_rust_content::houses_xml::HouseXmlEntry;

use crate::ids::ItemId;
use tfs_rust_common::PlayerGuid;

/// Runtime house registry + access lists (`Houses` / `House` in TFS).
#[derive(Debug, Default)]
pub struct HouseManager {
    pub houses: HashMap<u32, HouseAccess>,
    pub records: HashMap<u32, House>,
    /// Per-door access lists keyed by `(house_id, door_id)` — C++ `Door::accessList`.
    pub door_lists: HashMap<(u32, u8), AccessList>,
    /// TFS `Game::bedSleepersMap` — sleeper GUID → occupied bed item (`game.cpp`).
    pub bed_sleepers: HashMap<PlayerGuid, ItemId>,
    /// `Player::setEditHouse` session keyed by player GUID.
    pub edit_sessions: HashMap<PlayerGuid, HouseEditSession>,
    /// Name → GUID cache for access-list parse (boot + logins).
    pub name_to_guid: HashMap<String, u32>,
    /// Offline eviction: item ids waiting to be written into `player_depotitems`
    /// (772 locker-root pid `0x10000+town`, same as mail).
    pub pending_depot_dumps: HashMap<u32, Vec<ItemId>>,
    pub pending_depot_town: HashMap<u32, u32>,
    pub last_process_unix: i64,
    /// Rent/auction/owner mutation since last `save_houses` (skip boot `tile_store` rewrite).
    pub persist_needed: bool,
    /// Houses and players that exchanged items since their last save.
    pub save_links: crate::persistence::house_save_links::HouseSaveLinks,
}

impl HouseManager {
    /// Ensure empty house records exist (map OTBM house tiles / houses.xml seed).
    pub fn ensure_houses(&mut self, ids: impl IntoIterator<Item = u32>) {
        for id in ids {
            self.houses.entry(id).or_default();
            self.records.entry(id).or_insert_with(|| House::new(id));
        }
    }

    pub fn apply_xml_entries(&mut self, entries: &[HouseXmlEntry]) {
        for e in entries {
            self.houses.entry(e.id).or_default();
            let rec = self.records.entry(e.id).or_insert_with(|| House::new(e.id));
            rec.name.clone_from(&e.name);
            rec.rent = e.rent;
            rec.town_id = e.town_id;
            rec.size = e.size;
            rec.is_guild_hall = e.is_guild_hall;
            rec.entry_pos = e.entry;
        }
    }

    /// `rent = sqm * XML size` (`forgotten-houses.xml` `size`).
    pub fn apply_sqm_rents(&mut self, policy: &HouseRentPolicy) {
        for rec in self.records.values_mut() {
            if let Some(rent) = compute_rent(&rec.name, rec.size, policy) {
                rec.rent = rent;
            }
        }
    }

    pub fn mark_persist(&mut self) {
        self.persist_needed = true;
    }

    /// OTBM housetiles are unique; callers must not attach the same pos twice.
    pub fn attach_tile(&mut self, house_id: u32, pos: Position) {
        self.houses.entry(house_id).or_default();
        let rec = self
            .records
            .entry(house_id)
            .or_insert_with(|| House::new(house_id));
        rec.tiles.push(pos);
    }

    pub fn attach_door(&mut self, house_id: u32, door_id: u8, item_id: ItemId) {
        let rec = self
            .records
            .entry(house_id)
            .or_insert_with(|| House::new(house_id));
        if !rec
            .doors
            .iter()
            .any(|(d, i)| *d == door_id && *i == item_id)
        {
            rec.doors.push((door_id, item_id));
        }
    }

    pub fn attach_bed(&mut self, house_id: u32, item_id: ItemId) {
        let rec = self
            .records
            .entry(house_id)
            .or_insert_with(|| House::new(house_id));
        if !rec.beds.contains(&item_id) {
            rec.beds.push(item_id);
        }
    }

    pub fn set_owner(&mut self, house_id: u32, guid: PlayerGuid) {
        let access = self.houses.entry(house_id).or_default();
        access.owner_guid = if guid == PlayerGuid::new(0) {
            None
        } else {
            Some(guid)
        };
        access.owner_name.clear();
        self.records
            .entry(house_id)
            .or_insert_with(|| House::new(house_id));
    }

    /// TFS `Map::getHouseByPlayerId` — first house owned by `guid`, if any.
    pub fn house_id_for_owner(&self, guid: PlayerGuid) -> Option<u32> {
        self.houses
            .iter()
            .find_map(|(id, access)| (access.owner_guid == Some(guid)).then_some(*id))
    }

    /// TFS `House::ownerName` after `IOLoginData::getNameByGuid`.
    pub fn set_owner_name(&mut self, house_id: u32, name: String) {
        if let Some(access) = self.houses.get_mut(&house_id) {
            access.owner_name = name;
        }
    }

    /// Login / takeover: fill `ownerName` for every house this GUID owns.
    pub fn set_owner_name_for_guid(&mut self, guid: PlayerGuid, name: &str) {
        for access in self.houses.values_mut() {
            if access.owner_guid == Some(guid) {
                access.owner_name = name.to_string();
            }
        }
    }

    pub fn apply_owner_names(&mut self, guid_to_name: &HashMap<PlayerGuid, String>) {
        for access in self.houses.values_mut() {
            if let Some(g) = access.owner_guid
                && let Some(n) = guid_to_name.get(&g)
            {
                access.owner_name.clone_from(n);
            }
        }
    }

    /// The visitor's level in the house: owner (`IsOwner`, by character id), subowner
    /// (`IsSubowner`), guest (`IsGuest`), each list read as 7.72 `CheckAccessRight`
    /// rules (`houses.c:103-210`).
    pub fn access_level(
        &self,
        house_id: u32,
        visitor: &HouseVisitor<'_>,
        can_edit_houses: bool,
    ) -> AccessHouseLevel {
        if can_edit_houses {
            return AccessHouseLevel::Owner;
        }
        let Some(access) = self.houses.get(&house_id) else {
            return AccessHouseLevel::NotInvited;
        };
        if access.owner_guid == Some(visitor.guid) {
            return AccessHouseLevel::Owner;
        }
        if list_allows(&access.subowner_list_raw, MAX_SUBOWNER_LINES, visitor) {
            return AccessHouseLevel::SubOwner;
        }
        if list_allows(&access.guest_list_raw, MAX_GUEST_LINES, visitor) {
            return AccessHouseLevel::Guest;
        }
        AccessHouseLevel::NotInvited
    }

    /// `IsSubowner` (`houses.c:166`).
    pub fn is_subowner(&self, house_id: u32, visitor: &HouseVisitor<'_>) -> bool {
        self.houses
            .get(&house_id)
            .is_some_and(|a| list_allows(&a.subowner_list_raw, MAX_SUBOWNER_LINES, visitor))
    }

    /// `IsInvited` (`houses.c:212`): owner, subowner or guest.
    /// Unknown house id stays unrestricted for tile/item moves (existing contract).
    pub fn is_invited(&self, house_id: u32, visitor: &HouseVisitor<'_>) -> bool {
        if !self.houses.contains_key(&house_id) {
            return true;
        }
        self.access_level(house_id, visitor, false) != AccessHouseLevel::NotInvited
    }

    /// `IsInvited(HouseID, pl, TimeStamp)` (`houses.c:166-218`): the owner always; a
    /// subowner or guest only if `timestamp` is not older than the house's last change of
    /// owner (`LastTransition`).
    pub fn is_invited_as_of(
        &self,
        house_id: u32,
        visitor: &HouseVisitor<'_>,
        timestamp: u64,
    ) -> bool {
        let level = self.access_level(house_id, visitor, false);
        if level == AccessHouseLevel::Owner {
            return true;
        }
        let last_transition = self.records.get(&house_id).map_or(0, |r| r.last_transition);
        timestamp >= u64::from(last_transition) && level != AccessHouseLevel::NotInvited
    }

    /// C++ `Door::canUse` — `house.cpp` (~535) / TVP `house.cpp` (~600).
    pub fn door_can_use(
        &self,
        house_id: u32,
        door_id: u8,
        visitor: &HouseVisitor<'_>,
        can_edit_houses: bool,
    ) -> bool {
        if self.access_level(house_id, visitor, can_edit_houses) >= AccessHouseLevel::SubOwner {
            return true;
        }
        self.door_lists
            .get(&(house_id, door_id))
            .is_some_and(|list| list.is_in_list(visitor.guid))
    }

    pub fn can_edit_list(
        &self,
        house_id: u32,
        list_id: u32,
        visitor: &HouseVisitor<'_>,
        can_edit_houses: bool,
    ) -> bool {
        can_edit_access_list(
            self.access_level(house_id, visitor, can_edit_houses),
            list_id,
        )
    }

    pub fn get_access_list_text(&self, house_id: u32, list_id: u32) -> Option<String> {
        match list_id {
            GUEST_LIST => self.houses.get(&house_id).map(|a| a.guest_list_raw.clone()),
            SUBOWNER_LIST => self
                .houses
                .get(&house_id)
                .map(|a| a.subowner_list_raw.clone()),
            door => {
                let door_id = u8::try_from(door).ok()?;
                self.door_lists
                    .get(&(house_id, door_id))
                    .map(|l| l.raw.clone())
                    .or(Some(String::new()))
            }
        }
    }

    /// Apply one `house_lists` row (`IOMapSerialize::loadHouseInfo` / `House::setAccessList`).
    /// Guest and subowner lists keep only what `ChangeGuests` / `ChangeSubowners` store
    /// (`houses.c:340-358`, `:399-417`): at most 100 / 10 entries of at most 59 bytes.
    pub fn apply_list_row(
        &mut self,
        house_id: u32,
        list_id: u32,
        text: &str,
        mut resolve: impl FnMut(&str) -> Option<u32>,
    ) {
        let stored = match list_id {
            GUEST_LIST => Some(access::stored_list_text(text, MAX_GUEST_LINES)),
            SUBOWNER_LIST => Some(access::stored_list_text(text, MAX_SUBOWNER_LINES)),
            _ => None,
        };
        let parsed = AccessList::parse_list(stored.as_deref().unwrap_or(text), &mut resolve);
        match list_id {
            GUEST_LIST => {
                let access = self.houses.entry(house_id).or_default();
                access.guests_allow_everyone = parsed.allow_everyone;
                access.guest_list_raw.clone_from(&parsed.raw);
                access.guests = if parsed.allow_everyone {
                    HashSet::new()
                } else {
                    parsed.player_guids
                };
            }
            SUBOWNER_LIST => {
                let access = self.houses.entry(house_id).or_default();
                access.subowner_list_raw.clone_from(&parsed.raw);
                access.subowners = parsed.player_guids;
            }
            door => {
                let door_id = u8::try_from(door).unwrap_or(0);
                if parsed.raw.is_empty() && !parsed.allow_everyone && parsed.player_guids.is_empty()
                {
                    self.door_lists.remove(&(house_id, door_id));
                } else {
                    self.door_lists.insert((house_id, door_id), parsed);
                }
            }
        }
    }

    pub fn clear_lists(&mut self, house_id: u32) {
        if let Some(access) = self.houses.get_mut(&house_id) {
            access.guests.clear();
            access.subowners.clear();
            access.guests_allow_everyone = false;
            access.guest_list_raw.clear();
            access.subowner_list_raw.clear();
        }
        self.door_lists.retain(|(hid, _), _| *hid != house_id);
    }

    pub fn list_ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self.records.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// Stub kept for call-site compatibility; teleport lives on [`GameWorld::house_kick_player`].
    pub fn kick_player(&mut self, _house_id: u32, _player_guid: PlayerGuid) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(id: u32, name: &'static str) -> HouseVisitor<'static> {
        HouseVisitor {
            guid: PlayerGuid::new(id),
            name,
            guild: None,
        }
    }

    #[test]
    fn lists_read_as_772_rules_first_match_wins() {
        let mut h = HouseManager::default();
        h.set_owner(1, PlayerGuid::new(10));
        h.apply_list_row(
            1,
            GUEST_LIST,
            "# guests\n!Bad*\nB*\n@Red Rose\n!Leader@Blue Moon\n*@Blue Moon",
            |_| None,
        );
        assert!(h.is_invited(1, &who(30, "Bob")));
        assert!(!h.is_invited(1, &who(31, "Badger")));
        assert!(!h.is_invited(1, &who(32, "Carl")));
        let rose = HouseVisitor {
            guild: Some(("", "Red Rose")),
            ..who(33, "Carl")
        };
        assert!(h.is_invited(1, &rose));
        let ranked_rose = HouseVisitor {
            guild: Some(("Leader", "Red Rose")),
            ..who(34, "Dan")
        };
        assert!(
            !h.is_invited(1, &ranked_rose),
            "@Red Rose matches only rankless members"
        );
        let moon_leader = HouseVisitor {
            guild: Some(("Leader", "Blue Moon")),
            ..who(35, "Eve")
        };
        assert!(!h.is_invited(1, &moon_leader));
        let moon_member = HouseVisitor {
            guild: Some(("Member", "Blue Moon")),
            ..who(36, "Fay")
        };
        assert!(h.is_invited(1, &moon_member));
        assert!(h.is_invited(1, &who(10, "Owner")));
    }

    /// `ChangeSubowners` / `ChangeGuests` (`houses.c:340-358`, `:399-417`) store at most
    /// 10 / 100 entries, comments and empty lines dropped, each cut to 59 bytes; the list
    /// window shows only those.
    #[test]
    fn lists_store_only_what_the_corpus_keeps() {
        let mut h = HouseManager::default();
        h.set_owner(1, PlayerGuid::new(10));
        let long = "L".repeat(70);
        let mut text = format!("# header\n\n{long}\n");
        for i in 0..12 {
            text.push_str(&format!("Sub{i}\n"));
        }
        h.apply_list_row(1, SUBOWNER_LIST, &text, |_| None);
        let mut want = format!("{}\n", "L".repeat(59));
        for i in 0..9 {
            want.push_str(&format!("Sub{i}\n"));
        }
        assert_eq!(
            h.get_access_list_text(1, SUBOWNER_LIST).as_deref(),
            Some(want.as_str())
        );
        assert!(
            !h.is_subowner(1, &who(20, "Sub9")),
            "the 11th entry is dropped"
        );

        let guests: String = (0..120).map(|i| format!("G{i}\n")).collect();
        h.apply_list_row(1, GUEST_LIST, &guests, |_| None);
        let stored = h.get_access_list_text(1, GUEST_LIST).unwrap_or_default();
        assert_eq!(stored.lines().count(), MAX_GUEST_LINES);
        assert!(stored.ends_with("G99\n"));
    }

    #[test]
    fn door_can_use_owner_and_subowner() {
        let mut h = HouseManager::default();
        h.set_owner(1, PlayerGuid::new(10));
        h.apply_list_row(1, SUBOWNER_LIST, "Sub", |_| None);
        h.apply_list_row(1, GUEST_LIST, "Guest", |_| None);
        assert!(h.door_can_use(1, 1, &who(10, "Owner"), false));
        assert!(h.door_can_use(1, 1, &who(20, "Sub"), false));
        assert!(!h.door_can_use(1, 1, &who(30, "Guest"), false));
        assert!(!h.door_can_use(1, 1, &who(99, "Nobody"), false));
    }

    #[test]
    fn door_can_use_per_door_list() {
        let mut h = HouseManager::default();
        h.set_owner(1, PlayerGuid::new(10));
        h.apply_list_row(1, 3, "alice\nbob", |name| match name {
            "alice" => Some(100),
            "bob" => Some(200),
            _ => None,
        });
        assert!(h.door_can_use(1, 3, &who(100, "Nobody"), false));
        assert!(h.door_can_use(1, 3, &who(200, "Nobody"), false));
        assert!(!h.door_can_use(1, 3, &who(300, "Nobody"), false));
        assert!(!h.door_can_use(1, 4, &who(100, "Nobody"), false));
    }

    #[test]
    fn door_can_use_star_allows_everyone() {
        let mut h = HouseManager::default();
        h.set_owner(1, PlayerGuid::new(10));
        h.apply_list_row(1, 2, "*", |_| None);
        assert!(h.door_can_use(1, 2, &who(999, "Nobody"), false));
    }

    #[test]
    fn door_can_use_can_edit_houses() {
        let mut h = HouseManager::default();
        h.set_owner(1, PlayerGuid::new(10));
        assert!(h.door_can_use(1, 1, &who(999, "Nobody"), true));
    }

    #[test]
    fn guest_and_subowner_lists_from_db_ids() {
        let mut h = HouseManager::default();
        h.set_owner(1, PlayerGuid::new(10));
        h.apply_list_row(1, GUEST_LIST, "guest", |n| {
            if n == "guest" { Some(30) } else { None }
        });
        h.apply_list_row(1, SUBOWNER_LIST, "sub", |n| {
            if n == "sub" { Some(20) } else { None }
        });
        assert!(h.is_invited(1, &who(30, "guest")));
        assert!(h.door_can_use(1, 1, &who(20, "sub"), false));
        assert!(!h.door_can_use(1, 1, &who(30, "guest"), false));
    }

    #[test]
    fn guest_star_invites_everyone() {
        let mut h = HouseManager::default();
        h.set_owner(1, PlayerGuid::new(10));
        h.apply_list_row(1, GUEST_LIST, "*", |_| None);
        assert!(h.is_invited(1, &who(999, "Nobody")));
        assert!(!h.door_can_use(1, 1, &who(999, "Nobody"), false));
    }

    #[test]
    fn house_id_for_owner_finds_owned_house() {
        let mut h = HouseManager::default();
        h.set_owner(7, PlayerGuid::new(42));
        h.set_owner(8, PlayerGuid::new(99));
        assert_eq!(h.house_id_for_owner(PlayerGuid::new(42)), Some(7));
        assert_eq!(h.house_id_for_owner(PlayerGuid::new(99)), Some(8));
        assert_eq!(h.house_id_for_owner(PlayerGuid::new(1)), None);
        h.set_owner(7, PlayerGuid::new(0));
        assert_eq!(h.house_id_for_owner(PlayerGuid::new(42)), None);
    }
}
