//! 772 creature placement: `TCreature::SetOnMap` (`cract.cc:314-358`) with
//! `SearchLoginField` (`info.cc:861`) and its `LoginPossible` probe (`info.cc:822`), for
//! player login, new monsters (`TMonster` ctor, `crnonpl.cc:2042`) and NPCs.
//!
//! Both searches walk the east-first spiral of `SearchFreeField` and draw no random numbers.

use tfs_rust_common::Position;

use crate::game_world::GameWorld;
use crate::tile::{MapStackEntry, Tile, flags as tilestate};

use super::placement::{search_login_field, spiral_free_field_positions};

/// `SetOnMap` searches one field around the login position.
const LOGIN_DISTANCE: i32 = 1;

impl GameWorld {
    /// `GetHouseID` of a field; `0` outside houses.
    fn login_house_id(&self, pos: Position) -> u32 {
        match self.map.get_tile(pos) {
            Some(Tile::House(h)) => h.house_id,
            _ => 0,
        }
    }

    /// `IsNoLogoutField`.
    fn login_no_logout_field(&self, pos: Position) -> bool {
        self.map
            .get_tile(pos)
            .is_some_and(|t| t.body().flags & tilestate::NOLOGOUT != 0)
    }

    /// `SearchFreeField` house gate (`info.cc:782-783`): outside houses, or the same house
    /// when `house_id != 0`.
    fn login_house_gate(&self, pos: Position, house_id: u32) -> bool {
        let field_house = self.login_house_id(pos);
        field_house == 0 || (house_id != 0 && field_house == house_id)
    }

    /// `LoginPossible` (`info.cc:822-859`).
    fn login_possible_772(&self, pos: Position, house_id: u32, player: bool) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        let chain = body.map_object_chain();
        if chain.is_empty() {
            return false;
        }
        if player && self.login_no_logout_field(pos) {
            return false;
        }
        let field_house = self.login_house_id(pos);
        if field_house != 0 && (house_id == 0 || field_house != house_id) {
            return false;
        }
        let mut has_bank = false;
        for entry in &chain {
            let sid = match entry {
                MapStackEntry::Creature(_) => return false,
                MapStackEntry::Ground(sid) => *sid,
                MapStackEntry::Item(item_id) => match self.items.get(*item_id) {
                    Some(item) => item.item_type,
                    None => return false,
                },
            };
            if self.items_db.is_terrain_bank(sid) {
                has_bank = true;
            }
            let unmove = self.items_db.is_immovable(sid);
            if unmove && self.items_db.is_unpassable_for_field(sid) {
                return false;
            }
            if !player && unmove && self.items_db.is_avoid_hazard(sid) {
                return false;
            }
        }
        has_bank
    }

    /// `SearchLoginField` (`info.cc:861-909`): the first `SearchFreeField` hit unless it is a
    /// no-logout field for a player, else the first `LoginPossible` field of the spiral.
    pub(crate) fn search_login_field_772(
        &self,
        center: Position,
        distance: i32,
        player: bool,
    ) -> Option<Position> {
        let house_id = self.login_house_id(center);
        let spiral = spiral_free_field_positions(center, distance.max(0));
        let free = spiral
            .iter()
            .copied()
            .find(|&p| self.free_field_move_possible(p) && self.login_house_gate(p, house_id));
        if let Some(p) = free
            && (!player || !self.login_no_logout_field(p))
        {
            return Some(p);
        }
        search_login_field(center, distance, |p| {
            self.login_possible_772(p, house_id, player)
        })
    }

    /// `TCreature::SetOnMap` field choice (`cract.cc:314-334`): the login search, then the
    /// house exit's search when the login field is a house, else `start` (the home temple).
    pub(crate) fn set_on_map_field_772(
        &self,
        login: Position,
        start: Option<Position>,
        player: bool,
    ) -> Option<Position> {
        if let Some(p) = self.search_login_field_772(login, LOGIN_DISTANCE, player) {
            return Some(p);
        }
        let house_id = self.login_house_id(login);
        if house_id != 0
            && let Some(exit) = self.houses.records.get(&house_id).map(|r| r.entry_pos)
            && let Some(p) = self.search_login_field_772(exit, LOGIN_DISTANCE, player)
        {
            return Some(p);
        }
        start
    }

    /// `new TMonster(...)` / `new TNPC(...)` placement: `SetOnMap` with `Player = false` and
    /// `start` = the requested field (`crnonpl.cc:2001` `startx = x`), then `Create`.
    /// Fails only when the chosen field has no map container.
    pub(crate) fn place_created_creature_772(
        &mut self,
        cid: crate::ids::CreatureId,
        at: Position,
    ) -> bool {
        let pos = self.set_on_map_field_772(at, Some(at), false).unwrap_or(at);
        self.commit_set_on_map_create(cid, pos)
    }
}

#[cfg(test)]
#[path = "set_on_map_772_tests.rs"]
mod tests;
