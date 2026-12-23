//! Online half of the once-per-start house settlement — 7.72 `InitHouses` order:
//! auctions then rent (`houses.c:1577-1587`, `FinishAuctions`, `CollectRents`).

use crate::game_world::GameWorld;

use super::HOUSE_GRACE_SECS;
use super::auction::{AuctionOutcome, auction_paid_until, decide_auction};
use super::depot_cash::{player_town_depot_delete_money, player_town_depot_money};
use super::registry::HouseRentPeriod;
use super::rent::{RentAction, decide_rent};
use tfs_rust_common::PlayerGuid;

impl GameWorld {
    /// `FinishAuctions` for online bidders (`houses.c:1584`).
    pub(crate) fn process_house_auctions_online(&mut self, now_unix: u32, period: HouseRentPeriod) {
        if period == HouseRentPeriod::Never {
            return;
        }
        self.settle_auctions_online(now_unix);
    }

    /// The rent pass of `CollectRents` for online owners (`houses.c:1046-1094`), which
    /// runs after the transfers and evictions.
    pub(crate) fn process_house_rents_online(
        &mut self,
        now_unix: u32,
        period: HouseRentPeriod,
        grace_secs: u32,
    ) {
        if period == HouseRentPeriod::Never {
            return;
        }
        self.collect_rent_online(now_unix, grace_secs);
        self.houses.last_process_unix = i64::from(now_unix);
    }

    fn settle_auctions_online(&mut self, now: u32) {
        let ids: Vec<u32> = self.houses.list_ids();
        for id in ids {
            let (owner, bid_end, bidder, bid, rent, town_id) = {
                let Some(rec) = self.houses.records.get(&id) else {
                    continue;
                };
                let owner = self
                    .houses
                    .houses
                    .get(&id)
                    .and_then(|a| a.owner_guid)
                    .unwrap_or(PlayerGuid::new(0));
                (
                    owner,
                    rec.bid_end,
                    rec.highest_bidder,
                    rec.bid,
                    rec.rent,
                    rec.town_id,
                )
            };
            let Some(&cid) = self.player_by_guid.get(&PlayerGuid::new(bidder)) else {
                continue;
            };
            let cash = player_town_depot_money(self, cid, town_id);
            match decide_auction(now, owner.get(), bid_end, bidder, bid, rent, cash) {
                AuctionOutcome::Skip => {}
                AuctionOutcome::Award { cost } => {
                    if player_town_depot_delete_money(self, cid, town_id, cost) {
                        self.house_set_owner(id, PlayerGuid::new(bidder), now);
                        if let Some(rec) = self.houses.records.get_mut(&id) {
                            rec.paid_until = auction_paid_until(now);
                            rec.clear_bid();
                        }
                        self.houses.mark_persist();
                        self.house_deliver_auction_welcome(id, PlayerGuid::new(bidder));
                    }
                }
                AuctionOutcome::InsufficientFunds => {
                    if let Some(rec) = self.houses.records.get_mut(&id) {
                        rec.clear_bid();
                    }
                    self.houses.mark_persist();
                }
            }
        }
    }

    fn collect_rent_online(&mut self, now: u32, grace_secs: u32) {
        let ids: Vec<u32> = self.houses.list_ids();
        for id in ids {
            let (owner, paid, warnings, rent, town_id, name) = {
                let Some(rec) = self.houses.records.get(&id) else {
                    continue;
                };
                let owner = self
                    .houses
                    .houses
                    .get(&id)
                    .and_then(|a| a.owner_guid)
                    .unwrap_or(PlayerGuid::new(0));
                if owner == PlayerGuid::new(0) {
                    continue;
                }
                (
                    owner,
                    rec.paid_until,
                    rec.warnings,
                    rec.rent,
                    rec.town_id,
                    rec.name.clone(),
                )
            };
            let Some(&cid) = self.player_by_guid.get(&owner) else {
                continue;
            };
            let cash = player_town_depot_money(self, cid, town_id);
            match decide_rent(now, paid, warnings, rent, cash, grace_secs) {
                RentAction::Skip => {}
                RentAction::Paid { new_paid_until } => {
                    let _ = player_town_depot_delete_money(self, cid, town_id, u64::from(rent));
                    if let Some(rec) = self.houses.records.get_mut(&id) {
                        rec.paid_until = new_paid_until;
                        rec.warnings = 0;
                    }
                    self.houses.mark_persist();
                }
                RentAction::Warn { days_left } => {
                    self.house_deliver_letter(
                        owner,
                        town_id,
                        super::rent::rent_warning_letter(rent, &name, days_left),
                    );
                    if let Some(rec) = self.houses.records.get_mut(&id) {
                        rec.warnings = rec.warnings.saturating_add(1);
                    }
                    self.houses.mark_persist();
                }
                RentAction::Evict => {
                    self.house_set_owner(id, PlayerGuid::new(0), now);
                }
            }
        }
    }

    /// The one stamped letter of a won auction, into the winner's depot
    /// (`FinishAuctions`, `houses.c:836-848`), whether the winner is online or not.
    pub(super) fn house_deliver_auction_welcome(&mut self, house_id: u32, winner: PlayerGuid) {
        let Some(rec) = self.houses.records.get(&house_id) else {
            return;
        };
        let town_id = rec.town_id;
        let text = auction_welcome_letter(&rec.name);
        self.house_deliver_letter(winner, town_id, text);
    }

    /// `houseRentPeriod`, checked when `config.lua` is read. Left out, rent is monthly.
    pub fn house_rent_period_from_config(&self) -> HouseRentPeriod {
        self.config
            .get_string("houseRentPeriod")
            .ok()
            .and_then(|raw| HouseRentPeriod::parse(&raw).ok())
            .unwrap_or(HouseRentPeriod::Monthly)
    }

    pub fn house_grace_secs_from_config(&self) -> u32 {
        let days = crate::config::get_i64_or(&self.config, "houseRentGraceDays", 7).unwrap_or(7);
        if days <= 0 {
            HOUSE_GRACE_SECS
        } else {
            (days as u32).saturating_mul(86_400)
        }
    }
}

/// The 7.72 auction welcome letter (`FinishAuctions`, `houses.c:837-845`).
fn auction_welcome_letter(house_name: &str) -> String {
    format!(
        "Welcome!\n\n\
         Congratulations on your choice\n\
         for house \"{house_name}\".\n\
         The rent for the first month\n\
         has already been debited to your\n\
         depot. The next rent will be\n\
         payable in thirty days.\n\
         Have a good time in your new home!"
    )
}
