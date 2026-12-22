//! 7.72 gamemaster movement spells, all `CharacterRightSpell` arms (`magic.cc:3324`):
//!
//! - 37 `al ani para`: `Teleport` (`magic.cc:1416-1515`): `up` / `down`, `fast` /
//!   `fastest` / `slow` / `normal`, coordinates `x,y,z` or `[x,y,z]` (absolute, else
//!   relative), else a map mark.
//! - 47 `al ani sio para`: `TeleportToCreature` (`magic.cc:1517-1572`).
//! - 99 `al ani hur para`: GM `MagicClimbing` (`magic.cc:1641-1713`).
//!
//! 7.72 checks one character right per form (`TELEPORT_VERTICAL`, `MODIFY_GOSTRENGTH`,
//! `TELEPORT_TO_COORDINATE`, `TELEPORT_TO_MARK`, `TELEPORT_TO_CHARACTER`, `LEVITATE`). TFS
//! Rust has no per-character rights, so the talkaction scripts gate these on the group's
//! access flag and the code here assumes the right is held.
//!
//! A refused spell is `CheckForSpell`'s catch (`magic.cc:4033-4049`): `EFFECT_POFF` on the
//! caster, then `SendResult`.

use crate::condition::{ActiveCondition, ConditionData};
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::return_value::ReturnValue;
use crate::tile::Tile;
use tfs_rust_common::enums::{ConditionType, Direction, ZoneType};
use tfs_rust_common::position::Position;

const EFFECT_POFF: u8 = 3;
const EFFECT_ENERGY: u8 = 11;
const EFFECT_MAGIC_BLUE: u8 = 13;
/// `SearchFreeField` distance of both teleports.
const SEARCH_FREE_FIELD_DISTANCE: i32 = 1;
/// `SearchFreeField` `HouseID` that accepts any house field.
const ANY_HOUSE: u32 = 0xFFFF;

/// Which gamemaster spell a script asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GmSpell {
    /// `al ani para`.
    Teleport,
    /// `al ani sio para`.
    TeleportToPlayer,
    /// `al ani hur para`.
    Levitate,
}

impl GmSpell {
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Teleport),
            1 => Some(Self::TeleportToPlayer),
            2 => Some(Self::Levitate),
            _ => None,
        }
    }
}

/// How a spell ended short of its effect.
enum GmFail {
    /// `throw`: `EFFECT_POFF` plus `SendResult`.
    Result(ReturnValue),
    /// `SendMessage(TALK_FAILURE_MESSAGE, ...)` and return, no effect.
    Message(&'static str),
    /// `return` with nothing sent.
    Silent,
}

/// `sscanf(Param, "%d,%d,%d")` then `sscanf(Param, "[%d,%d,%d]")`: three integers, any
/// trailing text ignored.
fn parse_coordinates(param: &str) -> Option<(i32, i32, i32)> {
    fn int(s: &str) -> Option<(i32, &str)> {
        let s = s.trim_start();
        let digits_at = usize::from(s.starts_with(['-', '+']));
        let len = s[digits_at..]
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(s.len() - digits_at);
        if len == 0 {
            return None;
        }
        let end = digits_at + len;
        Some((s[..end].parse().ok()?, &s[end..]))
    }
    fn three(s: &str) -> Option<(i32, i32, i32)> {
        let (x, s) = int(s)?;
        let s = s.strip_prefix(',')?;
        let (y, s) = int(s)?;
        let s = s.strip_prefix(',')?;
        let (z, _) = int(s)?;
        Some((x, y, z))
    }
    three(param).or_else(|| three(param.strip_prefix('[')?))
}

impl GameWorld {
    /// Run a gamemaster spell for `cid`. `mark` is the position of the map mark named by
    /// `param`, when the script knows one. `true` when the spell took effect.
    pub(crate) fn gm_spell_772(
        &mut self,
        cid: CreatureId,
        spell: GmSpell,
        param: &str,
        mark: Option<Position>,
    ) -> bool {
        if self.creatures.player(cid).is_none() {
            return false;
        }
        let param = param.trim().trim_matches('"');
        let result = match spell {
            GmSpell::Teleport => self.gm_teleport_772(cid, param, mark),
            GmSpell::TeleportToPlayer => self.gm_teleport_to_player_772(cid, param),
            GmSpell::Levitate => self.gm_levitate_772(cid, param),
        };
        let Err(fail) = result else {
            return true;
        };
        let conn = self.conn_for_creature(cid);
        match fail {
            GmFail::Result(rv) => {
                if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
                    self.broadcast_magic_effect(pos, EFFECT_POFF);
                }
                if let Some(conn) = conn {
                    self.send_cancel_message(conn, rv);
                }
            }
            GmFail::Message(text) => {
                if let Some(conn) = conn {
                    let ty = self.codec.failure_message_type();
                    self.enqueue_outgoing(
                        conn,
                        tfs_rust_net::outgoing_extra::send_text_message_simple(ty, text)
                            .into_bytes(),
                    );
                }
            }
            GmFail::Silent => {}
        }
        false
    }

    /// `IsOnMap` (`map.cc:2428`): inside the loaded map's sector box.
    fn gm_is_on_map(&self, x: i32, y: i32, z: i32) -> bool {
        self.map.grid.is_on_map(x, y, z)
    }

    /// `GetHouseID`; `0` outside houses.
    fn gm_house_id(&self, pos: Position) -> u32 {
        match self.map.get_tile(pos) {
            Some(Tile::House(h)) => h.house_id,
            _ => 0,
        }
    }

    /// `SearchFreeField(x, y, z, Distance, HouseID, Jump = true)` (`info.cc:761-820`).
    fn gm_search_free_field(&self, center: Position, house_id: u32) -> Option<Position> {
        crate::spawn::placement::spiral_free_field_positions(center, SEARCH_FREE_FIELD_DISTANCE)
            .into_iter()
            .find(|&pos| {
                if !self.jump_possible(pos, true) {
                    return false;
                }
                let field_house = self.gm_house_id(pos);
                house_id == ANY_HOUSE
                    || field_house == 0
                    || (house_id != 0 && field_house == house_id)
            })
    }

    /// `Teleport` (`magic.cc:1416-1515`).
    fn gm_teleport_772(
        &mut self,
        cid: CreatureId,
        param: &str,
        mark: Option<Position>,
    ) -> Result<(), GmFail> {
        let Some(kind) = self.creatures.get(cid) else {
            return Err(GmFail::Silent);
        };
        let origin = kind.position();
        let current_md = gm_go_strength_md(kind);
        let (mut dx, mut dy, mut dz) = (
            i32::from(origin.x),
            i32::from(origin.y),
            i32::from(origin.z),
        );
        let mut house_id = ANY_HOUSE;
        let mut md = None;
        match param.to_ascii_lowercase().as_str() {
            "up" => dz -= 1,
            "down" => dz += 1,
            "fast" => md = Some(100),
            "fastest" => md = Some(200),
            "slow" | "normal" => md = Some(0),
            _ => {
                if let Some((px, py, pz)) = parse_coordinates(param) {
                    if self.gm_is_on_map(px, py, pz) {
                        (dx, dy, dz) = (px, py, pz);
                    } else if self.gm_is_on_map(dx + px, dy + py, dz + pz) {
                        (dx, dy, dz) = (dx + px, dy + py, dz + pz);
                    } else {
                        return Err(GmFail::Message("Invalid coordinates."));
                    }
                } else if let Some(m) = mark {
                    (dx, dy, dz) = (i32::from(m.x), i32::from(m.y), i32::from(m.z));
                    house_id = self.gm_house_id(m);
                } else {
                    return Err(GmFail::Message("There is no mark of this name."));
                }
            }
        }
        let moved = (dx, dy, dz)
            != (
                i32::from(origin.x),
                i32::from(origin.y),
                i32::from(origin.z),
            );
        if moved {
            let dest = to_position(dx, dy, dz).ok_or(GmFail::Result(ReturnValue::NotEnoughRoom))?;
            let dest = self
                .gm_search_free_field(dest, house_id)
                .ok_or(GmFail::Result(ReturnValue::NotEnoughRoom))?;
            self.move_creature_772(cid, dest);
            self.broadcast_magic_effect(dest, EFFECT_ENERGY);
        } else if let Some(md) = md {
            // 7.72 `Teleport` (`magic.c`) runs `SetMDAct`, `AnnounceChangedCreature` and
            // `GraphicalEffect(Obj, 13)` for every speed form, even when the speed does not
            // change (`alani normal` twice). fusion32 skipped an unchanged speed.
            self.gm_set_go_strength_md(cid, md);
            // `SetMDAct` runs `CheckState` (`crskill.cc:3-8`): the icons change when the
            // go-strength state flips between none and haste/paralysis.
            if (md == 0) != (current_md == 0) {
                self.send_player_icons(cid);
            }
            self.announce_creature_speed(cid);
            self.broadcast_magic_effect(origin, EFFECT_MAGIC_BLUE);
        }
        Ok(())
    }

    /// `Skills[SKILL_GO_STRENGTH]->SetMDAct(MD)` with no timer.
    fn gm_set_go_strength_md(&mut self, cid: CreatureId, md: i32) {
        let Some(kind) = self.creatures.get_mut(cid) else {
            return;
        };
        let base = kind.base_mut();
        base.active_conditions
            .retain(|c| !matches!(c.ctype, ConditionType::Haste | ConditionType::Paralyze));
        if md != 0 {
            let ctype = if md > 0 {
                ConditionType::Haste
            } else {
                ConditionType::Paralyze
            };
            base.active_conditions.push(ActiveCondition {
                id: 0,
                sub_id: 0,
                ctype,
                data: ConditionData::Speed { flat_delta: md },
                timer_rounds_left: None,
                skill_count: 0,
                skill_max_count: 0,
                non_lethal: false,
                full_player_damage: false,
            });
        }
        Self::recompute_speed_from_conditions(base);
    }

    /// `TeleportToCreature` (`magic.cc:1517-1572`).
    fn gm_teleport_to_player_772(&mut self, cid: CreatureId, name: &str) -> Result<(), GmFail> {
        if name.is_empty() {
            return Err(GmFail::Message("You must enter a name."));
        }
        let target = self.gm_identify_player(name).map_err(GmFail::Result)?;
        let Some(actor_pos) = self.creatures.get(cid).map(|k| k.position()) else {
            return Err(GmFail::Silent);
        };
        if target == cid {
            self.broadcast_magic_effect(actor_pos, EFFECT_ENERGY);
            return Ok(());
        }
        self.broadcast_magic_effect(actor_pos, EFFECT_POFF);
        let Some(target_pos) = self.creatures.get(target).map(|k| k.position()) else {
            return Err(GmFail::Result(ReturnValue::PlayerWithThisNameIsNotOnline));
        };
        let house_id = self.gm_house_id(target_pos);
        let dest = self
            .gm_search_free_field(target_pos, house_id)
            .filter(|&p| !self.gm_is_protection_zone(p))
            .ok_or(GmFail::Result(ReturnValue::NotEnoughRoom))?;
        self.move_creature_772(cid, dest);
        self.broadcast_magic_effect(dest, EFFECT_ENERGY);
        tracing::info!(target: "banish", "teleport to player: {:?} -> {:?}", cid, target);
        Ok(())
    }

    /// `IdentifyPlayer(Name, ExactMatch = false, IgnoreGamemasters = false)`
    /// (`crplayer.cc:1827`): a GM caster holds `READ_GAMEMASTER_CHANNEL`.
    fn gm_identify_player(&self, name: &str) -> Result<CreatureId, ReturnValue> {
        let (prefix, exact) = match name.strip_suffix('~') {
            Some(p) => (p, false),
            None => (name, true),
        };
        let mut hit = None;
        let mut hits = 0;
        for (cid, kind) in self.creatures.iter() {
            let CreatureKind::Player(p) = kind else {
                continue;
            };
            let player_name = p.base.name.as_str();
            let Some(head) = player_name.get(..prefix.len()) else {
                continue;
            };
            if !head.eq_ignore_ascii_case(prefix) {
                continue;
            }
            if player_name.len() == prefix.len() {
                return Ok(cid);
            }
            if !exact {
                hit = Some(cid);
                hits += 1;
            }
        }
        match (hits, hit) {
            (1, Some(cid)) => Ok(cid),
            (0, _) => Err(ReturnValue::PlayerWithThisNameIsNotOnline),
            _ => Err(ReturnValue::NameIsTooAmbiguous),
        }
    }

    fn gm_is_protection_zone(&self, pos: Position) -> bool {
        self.map
            .get_tile(pos)
            .is_some_and(|t| t.body().zone == ZoneType::Protection)
    }

    /// `CoordinateFlag(x, y, z, BANK)`.
    fn gm_coordinate_bank(&self, pos: Position) -> bool {
        self.map
            .get_tile(pos)
            .and_then(|t| t.body().ground)
            .is_some_and(|g| self.items_db.is_terrain_bank(g))
    }

    /// `CoordinateFlag(x, y, z, UNPASS)`.
    fn gm_coordinate_unpass(&self, pos: Position) -> bool {
        self.map
            .get_tile(pos)
            .is_some_and(|t| crate::walk::walk_tile::tile_has_unpass(self, t.body()))
    }

    /// GM `MagicClimbing(Actor, Param)` → `MagicClimbing(Actor, 0, 0, Param)`
    /// (`magic.cc:1641-1713`).
    fn gm_levitate_772(&mut self, cid: CreatureId, param: &str) -> Result<(), GmFail> {
        let Some(kind) = self.creatures.get(cid) else {
            return Err(GmFail::Silent);
        };
        let orig = kind.position();
        let (mut fx, mut fy) = (i32::from(orig.x), i32::from(orig.y));
        match kind.base().direction {
            Direction::North => fy -= 1,
            Direction::East => fx += 1,
            Direction::South => fy += 1,
            Direction::West => fx -= 1,
            Direction::SouthWest
            | Direction::SouthEast
            | Direction::NorthWest
            | Direction::NorthEast => {}
        }
        let oz = i32::from(orig.z);
        let mut dz = oz;
        let at = |x: i32, y: i32, z: i32| to_position(x, y, z);
        let ox = i32::from(orig.x);
        let oy = i32::from(orig.y);
        if param.eq_ignore_ascii_case("up") {
            if oz > 0
                && let (Some(above), Some(dest)) = (at(ox, oy, oz - 1), at(fx, fy, oz - 1))
                && !self.gm_coordinate_bank(above)
                && !self.gm_coordinate_unpass(above)
                && self
                    .player_move_possible_push(cid, dest, orig, true)
                    .map_err(GmFail::Result)?
            {
                dz = oz - 1;
            }
        } else if param.eq_ignore_ascii_case("down")
            && oz < 15
            && let (Some(front), Some(dest)) = (at(fx, fy, oz), at(fx, fy, oz + 1))
            && !self.gm_coordinate_bank(front)
            && !self.gm_coordinate_unpass(front)
            && self
                .player_move_possible_push(cid, dest, orig, true)
                .map_err(GmFail::Result)?
        {
            dz = oz + 1;
        }
        if dz == oz {
            return Err(GmFail::Result(ReturnValue::NotPossible));
        }
        // `CheckMana(Actor, 0, 0, 1000)`: `Mana->Change(0)` and `Soul->Change(0)` each send
        // the player data unless the caster has unlimited mana, and the spell clock moves.
        self.spell_spend_mana(cid, 0, 0);
        let now = self.server_ms();
        if let Some(kind) = self.creatures.get_mut(cid) {
            kind.base_mut().delay_spell_ms(now, 1000);
        }
        let dest = at(fx, fy, dz).ok_or(GmFail::Result(ReturnValue::NotPossible))?;
        self.move_creature_772(cid, dest);
        self.broadcast_magic_effect(orig, EFFECT_ENERGY);
        Ok(())
    }
}

/// `SKILL_GO_STRENGTH` `MDAct`: the go delta of the running haste or paralysis.
fn gm_go_strength_md(kind: &CreatureKind) -> i32 {
    kind.base()
        .active_conditions
        .iter()
        .find_map(|c| match (c.ctype, &c.data) {
            (
                ConditionType::Haste | ConditionType::Paralyze,
                ConditionData::Speed { flat_delta },
            ) => Some(*flat_delta),
            _ => None,
        })
        .unwrap_or(0)
}

fn to_position(x: i32, y: i32, z: i32) -> Option<Position> {
    Some(Position {
        x: u16::try_from(x).ok()?,
        y: u16::try_from(y).ok()?,
        z: u8::try_from(z).ok().filter(|z| *z <= 15)?,
    })
}

#[cfg(test)]
mod tests {
    use super::parse_coordinates;

    #[test]
    fn coordinates_like_sscanf() {
        assert_eq!(parse_coordinates("3,0,0"), Some((3, 0, 0)));
        assert_eq!(parse_coordinates("[-2,1,0]"), Some((-2, 1, 0)));
        assert_eq!(
            parse_coordinates("32016, 32014, 7"),
            Some((32016, 32014, 7))
        );
        assert_eq!(parse_coordinates("1,2,3abc"), Some((1, 2, 3)));
        assert_eq!(parse_coordinates("thais"), None);
        assert_eq!(parse_coordinates("1,2"), None);
        assert_eq!(parse_coordinates("1 ,2,3"), None);
    }
}
