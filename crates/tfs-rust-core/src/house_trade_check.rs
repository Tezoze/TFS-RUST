//! Re-check of a `!sellhouse` trade at the moment both sides have accepted.
//!
//! No 7.72 counterpart: house sales by trade window are a TFS feature (`luaHouseStartTrade`
//! checks, `Game::playerAcceptTrade` house branch). The start-of-trade checks alone leave a
//! hole: the window can stay open while the seller gives the house up (or loses it to
//! unpaid rent) and somebody else buys it, or while the buyer gets another house.

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;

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
}
