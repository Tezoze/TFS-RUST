//! 7.72 beds: the `"Beds"` Use rules of `dat/moveuse.dat` (lines 5-16), run by
//! `UseObjects` (`moveuse.c`).
//!
//! A free head part (`IsHouse`, `HasRight PREMIUM_ACCOUNT`, `MayLogout`) moves the user
//! onto the bed (`MoveRel`), turns both halves occupied (`Change`, `ChangeRel`), writes
//! the user's name on it (`WriteName`) and logs them out (`Logout` = `StartLogout(true,
//! true)`, `crmain.c`). An occupied head part is cleared by the house owner only
//! (`IsHouseOwner`): both halves back to free and effect 3. Any other use matches no rule:
//! "You cannot use this object.".

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::{ConnId, Position};

use crate::creature::CreatureKind;
use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::game_world::lifecycle::LogoutPossible;
use crate::ids::{CreatureId, ItemId};
use crate::return_value::ReturnValue;
use crate::tile::Tile;

/// One `moveuse.dat` bed: free head, occupied head, offset of the foot part, free foot,
/// occupied foot.
struct BedRule {
    free: u16,
    occupied: u16,
    foot: (i32, i32),
    foot_free: u16,
    foot_occupied: u16,
}

/// `dat/moveuse.dat` lines 6-16, in file order.
const BEDS: [BedRule; 6] = [
    BedRule {
        free: 2487,
        occupied: 2495,
        foot: (0, 1),
        foot_free: 2488,
        foot_occupied: 2496,
    },
    BedRule {
        free: 2489,
        occupied: 2501,
        foot: (1, 0),
        foot_free: 2490,
        foot_occupied: 2502,
    },
    BedRule {
        free: 2491,
        occupied: 2499,
        foot: (0, 1),
        foot_free: 2492,
        foot_occupied: 2500,
    },
    BedRule {
        free: 2493,
        occupied: 2497,
        foot: (1, 0),
        foot_free: 2494,
        foot_occupied: 2498,
    },
    BedRule {
        free: 2503,
        occupied: 2507,
        foot: (0, 1),
        foot_free: 2504,
        foot_occupied: 2508,
    },
    BedRule {
        free: 2505,
        occupied: 2509,
        foot: (1, 0),
        foot_free: 2506,
        foot_occupied: 2510,
    },
];

/// `Effect(Obj1,3)` when the owner clears a bed.
const BED_CLEAR_EFFECT: u8 = 3;

impl GameWorld {
    /// `UseObjects` on a bed object: the `"Beds"` rules, or no rule (`CannotUseThisObject`).
    pub(crate) fn player_use_bed_772(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        let Some(item) = self.items.get(item_id) else {
            return Err(ReturnValue::CannotUseThisObject);
        };
        let item_type = item.item_type;
        let Some(Cylinder::Tile { pos }) = item.parent else {
            return Err(ReturnValue::CannotUseThisObject);
        };
        let house_id = match self.map.get_tile(pos) {
            Some(Tile::House(h)) => Some(h.house_id),
            _ => None,
        };
        if let Some(rule) = BEDS.iter().find(|r| r.free == item_type.get()) {
            // `IsHouse (Obj1), HasRight (User,PREMIUM_ACCOUNT), MayLogout (User)`.
            if house_id.is_none()
                || !self.player_is_premium(cid)
                || self.player_logout_possible(cid) != LogoutPossible::Ok
            {
                return Err(ReturnValue::CannotUseThisObject);
            }
            let name = match self.creatures.get(cid) {
                Some(CreatureKind::Player(p)) => p.base.name.clone(),
                _ => return Err(ReturnValue::CannotUseThisObject),
            };
            // `MoveRel(User,Obj1,[0,0,0])`.
            self.move_creature_772(cid, pos);
            // `Change(Obj1,occupied,0)`, then `WriteName(User,"%N",Obj1)`.
            self.change_item_type(item_id, ItemTypeId(rule.occupied));
            if let Some(bed) = self.items.get_mut(item_id) {
                bed.set_text(name);
            }
            self.bed_change_rel(pos, rule.foot, rule.foot_free, rule.foot_occupied);
            // `Logout(User)` = `StartLogout(true, true)`: `LogoutAllowed`, then
            // `Connection->Logout(0, true)` drops the connection before `StopAttack`, so
            // the sleeper gets no attack cancel.
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().logging_out = true;
                k.base_mut().logout_allowed = true;
            }
            self.schedule_connection_logout(conn_id, 0, true, false);
            return Ok(());
        }
        if let Some(rule) = BEDS.iter().find(|r| r.occupied == item_type.get()) {
            // `IsHouse (Obj1), IsHouseOwner (Obj1,User)` (`IsOwner`, `houses.c`).
            let guid = self.creatures.player(cid).map(|p| p.guid);
            let owner = house_id
                .and_then(|hid| self.houses.houses.get(&hid))
                .and_then(|h| h.owner_guid);
            if guid.is_none() || owner != guid {
                return Err(ReturnValue::CannotUseThisObject);
            }
            self.change_item_type(item_id, ItemTypeId(rule.free));
            // `ChangeObject` drops `TEXTSTRING` when the new type has no `TEXT` flag
            // (`map.c`); free beds have none, so the sleeper's name goes.
            if let Some(bed) = self.items.get_mut(item_id) {
                bed.reset_text();
            }
            self.broadcast_magic_effect(pos, BED_CLEAR_EFFECT);
            self.bed_change_rel(pos, rule.foot, rule.foot_occupied, rule.foot_free);
            return Ok(());
        }
        Err(ReturnValue::CannotUseThisObject)
    }

    /// `ChangeRel(Obj1,[dx,dy,0],from,to,0)`: the first `from` object on that field
    /// becomes `to`; a missing one only logs an error (`moveuse.c` `ACTION_CHANGEREL`).
    fn bed_change_rel(&mut self, pos: Position, (dx, dy): (i32, i32), from: u16, to: u16) {
        let target = Position::new(
            (i32::from(pos.x) + dx) as u16,
            (i32::from(pos.y) + dy) as u16,
            pos.z,
        );
        let Some(tile) = self.map.get_tile(target) else {
            return;
        };
        let body = tile.body();
        let found = body
            .ground_item
            .into_iter()
            .chain(body.top_items().iter().copied())
            .chain(body.down_items().iter().copied())
            .find(|&id| {
                self.items
                    .get(id)
                    .is_some_and(|i| i.item_type == ItemTypeId(from))
            });
        if let Some(part) = found {
            self.change_item_type(part, ItemTypeId(to));
        }
    }
}
