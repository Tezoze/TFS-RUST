//! Offline rent and auction payments: the `houses` row a payment leaves behind, written
//! with the payer's depot in one transaction (`HouseStore::pay_from_depot`, audit M2).
//!
//! 772 reference: `CollectRent` and `FinishAuctions` (`houses.cc`) pay from the depot of
//! a character that is not online. The 772 server keeps both in its own files; here the
//! depot and the house are rows, so they must commit together or a crash between the
//! two would take the money twice, or leave it taken with no payment recorded.

use tfs_rust_common::PlayerGuid;
use tfs_rust_db::HouseInfoUpsert;

use super::HouseManager;
use super::rent::HOUSE_MONTH_SECS;

impl HouseManager {
    /// The `houses` row of `house_id` once its rent is paid up to `new_paid_until`.
    pub(crate) fn rent_paid_row(
        &self,
        house_id: u32,
        new_paid_until: u32,
    ) -> Option<HouseInfoUpsert> {
        let mut row = self.house_info_upsert(house_id)?;
        row.paid = new_paid_until;
        row.warnings = 0;
        Some(row)
    }

    /// The `houses` row of `house_id` once `winner` owns it from `now`: what
    /// `GameWorld::house_set_owner` leaves in memory for a house nobody owned.
    pub(crate) fn auction_award_row(
        &self,
        house_id: u32,
        winner: PlayerGuid,
        now: u32,
    ) -> Option<HouseInfoUpsert> {
        let mut row = self.house_info_upsert(house_id)?;
        row.owner = winner.get();
        row.paid = now.saturating_add(HOUSE_MONTH_SECS);
        row.last_transition = now;
        row.warnings = 0;
        row.bid = 0;
        row.bid_end = 0;
        row.last_bid = 0;
        row.highest_bidder = 0;
        Some(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::house::House;
    use crate::test_support::minimal_world;

    fn world_with_auctioned_house() -> crate::game_world::GameWorld {
        let mut world = minimal_world();
        let mut house = House::new(7);
        house.name = "Test Hall".into();
        house.rent = 500;
        house.town_id = 1;
        house.warnings = 2;
        house.bid = 900;
        house.bid_end = 1_000;
        house.last_bid = 800;
        house.highest_bidder = 42;
        world.houses.records.insert(7, house);
        world
    }

    /// The row written with the winner's depot is the row the world holds after the
    /// award, so the later whole-world house save changes nothing about it.
    #[test]
    fn the_award_row_matches_the_house_after_the_award() {
        let mut world = world_with_auctioned_house();
        let row = world
            .houses
            .auction_award_row(7, PlayerGuid::new(42), 5_000)
            .expect("house");
        world.house_set_owner(7, PlayerGuid::new(42), 5_000);
        assert_eq!(Some(row), world.houses.house_info_upsert(7));
    }

    #[test]
    fn the_rent_row_moves_paid_until_and_clears_the_warnings() {
        let mut world = world_with_auctioned_house();
        world.houses.set_owner(7, PlayerGuid::new(9));
        let row = world.houses.rent_paid_row(7, 77_777).expect("house");
        assert_eq!(row.owner, 9);
        assert_eq!(row.paid, 77_777);
        assert_eq!(row.warnings, 0);
        assert_eq!(
            row.bid, 900,
            "a rent payment leaves the rest of the row alone"
        );
        assert!(world.houses.rent_paid_row(8, 1).is_none());
    }
}
