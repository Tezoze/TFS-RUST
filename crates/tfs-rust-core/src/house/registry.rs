//! House metadata registry (XML + map geometry).
//! Pack surface: TFS `House` fields (`house.h`); XML via `Houses::loadHousesXML`.

use tfs_rust_common::Position;

use crate::ids::ItemId;

/// Runtime house record — XML metadata + map-scanned geometry + DB owner/rent/bid.
#[derive(Debug, Clone)]
pub struct House {
    pub id: u32,
    pub name: String,
    pub rent: u32,
    pub town_id: u32,
    pub size: u32,
    /// TFS `House::guildHall` (`luaHouseIsGuildHall`). Default false — 772 XML omits the attr.
    pub is_guild_hall: bool,
    pub entry_pos: Position,
    /// Unix `paid` column (`houses.paid`).
    pub paid_until: u32,
    pub warnings: u32,
    pub tiles: Vec<Position>,
    /// `(door_id, item)` registered from `ATTR_HOUSEDOORID`.
    pub doors: Vec<(u8, ItemId)>,
    pub beds: Vec<ItemId>,
    pub bid: u32,
    pub bid_end: u32,
    pub last_bid: u32,
    pub highest_bidder: u32,
    /// Unix time the house last went to a new owner (`houses.cc` `THouse::LastTransition`,
    /// `houses.last_transition`); 0: none recorded.
    pub last_transition: u32,
}

impl House {
    pub fn new(id: u32) -> Self {
        Self {
            id,
            name: String::new(),
            rent: 0,
            town_id: 0,
            size: 0,
            is_guild_hall: false,
            entry_pos: Position::default(),
            paid_until: 0,
            warnings: 0,
            tiles: Vec::new(),
            doors: Vec::new(),
            beds: Vec::new(),
            bid: 0,
            bid_end: 0,
            last_bid: 0,
            highest_bidder: 0,
            last_transition: 0,
        }
    }

    pub fn clear_bid(&mut self) {
        self.bid = 0;
        self.bid_end = 0;
        self.last_bid = 0;
        self.highest_bidder = 0;
    }

    /// TFS `House::getDoorByPosition`: the house door whose item lies on `pos`.
    ///
    /// `tile_has_item` answers for the one tile at `pos`. The old version located every
    /// door with a full-world scan per door (audit C2, `aleta grav` froze the server).
    pub fn door_id_at(&self, tile_has_item: impl Fn(ItemId) -> bool) -> Option<u8> {
        self.doors
            .iter()
            .find(|&&(_, item_id)| tile_has_item(item_id))
            .map(|&(door_id, _)| door_id)
    }
}

/// `houseRentPeriod` of `config.lua`: rent is taken every 30 days like in 7.72, or not at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HouseRentPeriod {
    Never,
    Monthly,
}

impl HouseRentPeriod {
    /// The error says which words work.
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "monthly" => Ok(Self::Monthly),
            "never" => Ok(Self::Never),
            _ => Err("write \"monthly\" (every 30 days) or \"never\"".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use slotmap::{KeyData, SlotMap};

    use super::*;

    #[test]
    fn door_id_at_checks_only_the_given_tile() {
        let mut keys: SlotMap<ItemId, ()> = SlotMap::with_key();
        let door_a = keys.insert(());
        let door_b = keys.insert(());
        let other = ItemId::from(KeyData::from_ffi(999));
        let mut house = House::new(1);
        house.doors = vec![(3, door_a), (7, door_b)];
        assert_eq!(house.door_id_at(|iid| iid == door_b), Some(7));
        assert_eq!(house.door_id_at(|iid| iid == door_a), Some(3));
        assert_eq!(house.door_id_at(|iid| iid == other), None);
    }
}
