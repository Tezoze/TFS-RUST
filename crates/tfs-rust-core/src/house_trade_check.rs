//! Re-check of a `!sellhouse` trade at the moment both sides have accepted.
//!
//! No 7.72 counterpart: house sales by trade window are a TFS feature (`luaHouseStartTrade`
//! checks, `Game::playerAcceptTrade` house branch). The start-of-trade checks alone leave a
//! hole: the window can stay open while the seller gives the house up (or loses it to
//! unpaid rent) and somebody else buys it, or while the buyer gets another house.

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use tfs_rust_common::PlayerGuid;

impl GameWorld {
    /// Whether the seller still owns `house_id` and the buyer still owns no house.
    pub(crate) fn house_trade_still_allowed(
        &self,
        house_id: u32,
        seller: CreatureId,
        buyer: CreatureId,
    ) -> bool {
        let guid_of = |cid| match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => Some(p.guid),
            _ => None,
        };
        let (Some(seller_guid), Some(buyer_guid)) = (guid_of(seller), guid_of(buyer)) else {
            return false;
        };
        let owner = self.houses.houses.get(&house_id).and_then(|h| h.owner_guid);
        owner == Some(seller_guid) && self.houses.house_id_for_owner(buyer_guid).is_none()
    }

    /// Hand the house to the buyer. The rent stays paid until the date the seller had
    /// paid it to: a fresh month on every sale would let two characters pass a house
    /// back and forth and never pay rent.
    pub(crate) fn house_change_owner_by_trade(&mut self, house_id: u32, buyer: PlayerGuid) {
        let paid_until = self.houses.records.get(&house_id).map(|r| r.paid_until);
        self.lua_script_house_set_owner(house_id, buyer);
        if let (Some(paid_until), Some(rec)) = (paid_until, self.houses.records.get_mut(&house_id))
        {
            rec.paid_until = paid_until;
        }
    }
}
