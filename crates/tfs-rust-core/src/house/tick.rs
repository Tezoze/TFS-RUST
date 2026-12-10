//! Daily house processing — 772 `ProcessHouses` order: auctions then rent.
//! C++ reference: `houses.cc` `ProcessHouses` (~1943), `FinishAuctions`, `CollectRent`.

use crate::game_world::GameWorld;

use super::HOUSE_GRACE_SECS;
use super::auction::{AuctionOutcome, auction_paid_until, decide_auction};
use super::depot_cash::{container_tree_delete_money, player_town_depot_money};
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
            let (owner, bid_end, bidder, bid, rent, town_id, name) = {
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
                    rec.name.clone(),
                )
            };
            let Some(&cid) = self.player_by_guid.get(&PlayerGuid::new(bidder)) else {
                continue;
            };
            let cash = player_town_depot_money(self, cid, town_id);
            match decide_auction(now, owner.get(), bid_end, bidder, bid, rent, cash) {
                AuctionOutcome::Skip => {}
                AuctionOutcome::Award { cost } => {
                    if let Some(chest) = self.player_get_depot_chest(cid, town_id, true)
                        && container_tree_delete_money(self, chest, cost)
                    {
                        self.house_set_owner(id, PlayerGuid::new(bidder), now);
                        if let Some(rec) = self.houses.records.get_mut(&id) {
                            rec.paid_until = auction_paid_until(now);
                            rec.clear_bid();
                        }
                        self.houses.mark_persist();
                        self.house_deliver_letter(
                            PlayerGuid::new(bidder),
                            town_id,
                            format!("You won the auction for {name}."),
                        );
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
                    if let Some(chest) = self.player_get_depot_chest(cid, town_id, true) {
                        let _ = container_tree_delete_money(self, chest, u64::from(rent));
                    }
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

    pub fn house_rent_period_from_config(&self) -> HouseRentPeriod {
        let raw = crate::config::get_string_or(&self.config, "houseRentPeriod", "monthly")
            .unwrap_or_else(|_| "monthly".into());
        super::registry::HouseRentPeriod::from_config(&raw)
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
