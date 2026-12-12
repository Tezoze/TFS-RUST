//! 7.72 house spells, `CharacterRightSpell` arms 71-74 (`magic.cc:3348-3351`):
//!
//! - `al eta sio`: `EditGuests` (`magic.cc:2926`, `houses.cc:304` `ShowGuestList`).
//! - `al eta som`: `EditSubowners` (`magic.cc:2949`, `houses.cc:274` `ShowSubownerList`).
//! - `al ana sio para`: `KickGuest` (`magic.cc:3024`, `houses.cc:461-535`).
//! - `al eta grav`: `EditNameDoor` (`magic.cc:2972`, `houses.cc:622` `ShowNameDoor`).
//!
//! `CheckForSpell` (`magic.cc:3951`) parses the words: the first two letters pick the spell
//! class, then space-separated syllables follow; a `"quoted"` part is one parameter. These
//! spells cost no mana, have no exhaustion, and are never spoken, even when they fail
//! (`operate.cc:2253-2256`: class 1 always returns). A failure is `EFFECT_POFF` plus
//! `SendResult`.

use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::player_flags::PLAYER_FLAG_CAN_EDIT_HOUSES;
use crate::return_value::ReturnValue;
use crate::tile::Tile;
use tfs_rust_common::PlayerGuid;
use tfs_rust_common::enums::Direction;
use tfs_rust_common::position::Position;

const EFFECT_POFF: u8 = 3;
/// `MAX_SPELL_SYLLABLES` (`common.hh:112`).
const MAX_SPELL_SYLLABLES: usize = 10;
/// 7.72 `SendEditList` / `CEditList` types (`enums.hh:280-282`).
pub(super) const GUESTLIST: u8 = 1;
pub(super) const SUBOWNERLIST: u8 = 2;
pub(super) const DOORLIST: u8 = 3;

/// One of the four house spells, with its parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HouseSpell {
    EditGuests,
    EditSubowners,
    KickGuest(String),
    EditNameDoor,
}

/// `CheckForSpell` tokenizing for class `al` (`magic.cc:3951-4012`), matched against the
/// four house spells as `FindSpell` would. `None` for any other text.
pub(crate) fn parse_house_spell_772(text: &str) -> Option<HouseSpell> {
    let head = text.get(..2)?;
    if !head.eq_ignore_ascii_case("al") {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    let mut rest = &text[2..];
    while parts.len() + 1 < MAX_SPELL_SYLLABLES && !rest.is_empty() {
        rest = rest.trim_start_matches(' ');
        let part;
        if let Some(quoted) = rest.strip_prefix('"') {
            let end = quoted.find('"').unwrap_or(quoted.len());
            part = &quoted[..end];
            rest = quoted.get(end + 1..).unwrap_or("");
        } else {
            let end = rest.find(' ').unwrap_or(rest.len());
            part = &rest[..end];
            rest = &rest[end..];
        }
        if part.is_empty() {
            break;
        }
        parts.push(part.to_string());
    }
    let is = |i: usize, s: &str| parts.get(i).is_some_and(|p| p.eq_ignore_ascii_case(s));
    match parts.len() {
        2 if is(0, "eta") && is(1, "sio") => Some(HouseSpell::EditGuests),
        2 if is(0, "eta") && is(1, "som") => Some(HouseSpell::EditSubowners),
        2 if is(0, "eta") && is(1, "grav") => Some(HouseSpell::EditNameDoor),
        3 if is(0, "ana") && is(1, "sio") => Some(HouseSpell::KickGuest(parts[2].clone())),
        _ => None,
    }
}

impl GameWorld {
    /// Run a house spell said by player `cid`. `true` when `text` was one (consumed).
    pub(crate) fn house_spell_772(&mut self, cid: CreatureId, text: &str) -> bool {
        let Some(spell) = parse_house_spell_772(text) else {
            return false;
        };
        if self.creatures.player(cid).is_none() {
            return false;
        }
        let result = match spell {
            HouseSpell::EditGuests => self.house_edit_list_772(cid, GUESTLIST),
            HouseSpell::EditSubowners => self.house_edit_list_772(cid, SUBOWNERLIST),
            HouseSpell::EditNameDoor => self.house_edit_name_door_772(cid),
            HouseSpell::KickGuest(name) => self.house_kick_guest_772(cid, &name),
        };
        if let Err(rv) = result {
            if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
                self.broadcast_magic_effect(pos, EFFECT_POFF);
            }
            if let Some(conn) = self.conn_for_creature(cid) {
                self.send_cancel_message(conn, rv);
            }
        }
        true
    }

    fn house_id_at_772(&self, pos: Position) -> u32 {
        match self.map.get_tile(pos) {
            Some(Tile::House(h)) => h.house_id,
            _ => 0,
        }
    }

    pub(super) fn house_is_owner_772(&self, house_id: u32, guid: PlayerGuid) -> bool {
        self.houses.houses.get(&house_id).and_then(|a| a.owner_guid) == Some(guid)
    }

    /// `IsSubowner` (`houses.c:166`): the subowner lines as `CheckAccessRight` rules.
    fn house_is_subowner_772(&self, house_id: u32, cid: CreatureId) -> bool {
        self.creatures.player(cid).is_some_and(|p| {
            self.houses
                .is_subowner(house_id, &crate::house::HouseVisitor::of(p))
        })
    }

    /// Rights of `ShowGuestList` / `ChangeGuests` (`houses.c:304`, `:385`): owner or
    /// subowner, with a premium account either way; of `ShowSubownerList` /
    /// `ChangeSubowners` (`houses.c:274`, `:331`): the owner only. No group right edits
    /// another player's house lists.
    pub(super) fn house_may_edit_list_772(&self, cid: CreatureId, house_id: u32, list: u8) -> bool {
        let Some(guid) = self.creatures.player(cid).map(|p| p.guid) else {
            return false;
        };
        let owner = self.house_is_owner_772(house_id, guid);
        match list {
            GUESTLIST => {
                (owner || self.house_is_subowner_772(house_id, cid)) && self.player_is_premium(cid)
            }
            SUBOWNERLIST => owner,
            _ => false,
        }
    }

    /// `EditGuests` / `EditSubowners`: the house under the caster, then `ShowGuestList`
    /// or `ShowSubownerList` with their stored entries.
    fn house_edit_list_772(&mut self, cid: CreatureId, list: u8) -> Result<(), ReturnValue> {
        let Some(pos) = self.creatures.player(cid).map(|p| p.base.position) else {
            return Err(ReturnValue::NotPossible);
        };
        let house_id = self.house_id_at_772(pos);
        if house_id == 0 || !self.house_may_edit_list_772(cid, house_id, list) {
            return Err(ReturnValue::NotPossible);
        }
        let house_name = self
            .houses
            .records
            .get(&house_id)
            .map_or_default(|r| r.name.clone());
        let (list_id, max) = if list == GUESTLIST {
            (crate::house::GUEST_LIST, crate::house::MAX_GUEST_LINES)
        } else {
            (
                crate::house::SUBOWNER_LIST,
                crate::house::MAX_SUBOWNER_LINES,
            )
        };
        let raw = self
            .houses
            .get_access_list_text(house_id, list_id)
            .unwrap_or_default();
        let mut text = if list == GUESTLIST {
            format!("# Guests of {house_name}\n")
        } else {
            format!("# Subowners of {house_name}\n")
        };
        for name in super::access::stored_list_entries(&raw, max) {
            text.push_str(name);
            text.push('\n');
        }
        if let Some(conn) = self.conn_for_creature(cid) {
            let msg = tfs_rust_net::outgoing_extra::send_edit_list(list, house_id, &text);
            self.enqueue_encoded(conn, msg);
        }
        Ok(())
    }

    /// The first house door on a field (7.72 `NAMEDOOR` object).
    fn house_name_door_at_772(&self, pos: Position) -> Option<(u32, u8, ItemId)> {
        let house_id = self.house_id_at_772(pos);
        if house_id == 0 {
            return None;
        }
        let rec = self.houses.records.get(&house_id)?;
        let tile = self.map.get_tile(pos)?;
        let body = tile.body();
        body.down_items()
            .iter()
            .chain(body.top_items().iter())
            .find_map(|&item| {
                rec.doors
                    .iter()
                    .find(|(_, door)| *door == item)
                    .map(|&(door_id, _)| (house_id, door_id, item))
            })
    }

    /// `EditNameDoor`: a name door on the caster's field, else the field in front; the
    /// house owner gets its text (`ShowNameDoor`).
    fn house_edit_name_door_772(&mut self, cid: CreatureId) -> Result<(), ReturnValue> {
        let (pos, dir, guid) = match self.creatures.player(cid) {
            Some(p) => (p.base.position, p.base.direction, p.guid),
            None => return Err(ReturnValue::NotPossible),
        };
        let front = {
            let (mut x, mut y) = (i32::from(pos.x), i32::from(pos.y));
            match dir {
                Direction::North => y -= 1,
                Direction::East => x += 1,
                Direction::South => y += 1,
                Direction::West => x -= 1,
                Direction::SouthWest
                | Direction::SouthEast
                | Direction::NorthWest
                | Direction::NorthEast => {}
            }
            u16::try_from(x)
                .ok()
                .zip(u16::try_from(y).ok())
                .map(|(x, y)| Position { x, y, z: pos.z })
        };
        let door = self
            .house_name_door_at_772(pos)
            .or_else(|| front.and_then(|f| self.house_name_door_at_772(f)));
        let Some((house_id, door_id, item)) = door else {
            return Err(ReturnValue::NotPossible);
        };
        if !self.house_is_owner_772(house_id, guid) {
            return Err(ReturnValue::NotPossible);
        }
        let stored = self
            .items
            .get(item)
            .map_or_default(|i| i.text().to_string());
        let text = if stored.is_empty() {
            "# Players allowed to open this door\n".to_string()
        } else {
            stored
        };
        // The 7.72 client answers with the id it was sent; the edit session maps it back.
        self.script_env.next_window_text_id = self.script_env.next_window_text_id.wrapping_add(1);
        let window_text_id = self.script_env.next_window_text_id;
        self.houses.edit_sessions.insert(
            guid,
            crate::house::window::HouseEditSession {
                house_id,
                list_id: u32::from(door_id),
                window_text_id,
            },
        );
        if let Some(conn) = self.conn_for_creature(cid) {
            let msg = tfs_rust_net::outgoing_extra::send_edit_list(DOORLIST, window_text_id, &text);
            self.enqueue_encoded(conn, msg);
        }
        Ok(())
    }

    /// `KickGuest(Actor, GuestName)` (`magic.cc:3024`) and `KickGuest(HouseID, Host, Guest)`
    /// (`houses.cc:499`).
    fn house_kick_guest_772(&mut self, cid: CreatureId, name: &str) -> Result<(), ReturnValue> {
        let host_guid = self
            .creatures
            .player(cid)
            .map(|p| p.guid)
            .ok_or(ReturnValue::NotPossible)?;
        let guest = self.house_identify_player_772(cid, name)?;
        let (guest_pos, guest_guid) = match self.creatures.player(guest) {
            Some(p) => (p.base.position, p.guid),
            None => return Err(ReturnValue::PlayerWithThisNameIsNotOnline),
        };
        let house_id = self.house_id_at_772(guest_pos);
        if house_id == 0 {
            return Err(ReturnValue::NotPossible);
        }
        if guest != cid {
            // `ENTER_HOUSES` right: the pack's `canedithouses` group flag.
            if self.player_has_flag(guest, PLAYER_FLAG_CAN_EDIT_HOUSES) {
                return Err(ReturnValue::NotPossible);
            }
            if !self.house_is_owner_772(house_id, host_guid)
                && !self.house_is_subowner_772(house_id, cid)
            {
                return Err(ReturnValue::NotPossible);
            }
            if self.house_is_owner_772(house_id, guest_guid) {
                return Err(ReturnValue::NotPossible);
            }
        }
        self.house_kick_guest_to_exit(house_id, guest);
        Ok(())
    }

    /// `IdentifyPlayer(Name, ExactMatch = false, IgnoreGamemasters)` (`crplayer.cc:1827`);
    /// gamemasters are skipped by a `~` prefix match unless the caster may read the
    /// gamemaster channel (an access group here).
    fn house_identify_player_772(
        &self,
        caster: CreatureId,
        name: &str,
    ) -> Result<CreatureId, ReturnValue> {
        let caster_access = self
            .creatures
            .player(caster)
            .and_then(|p| self.groups.groups.get(&p.group_id))
            .is_some_and(|g| g.access);
        let (prefix, exact) = match name.strip_suffix('~') {
            Some(p) => (p, false),
            None => (name, true),
        };
        let mut hit = None;
        let mut hits = 0;
        for (id, kind) in self.creatures.iter() {
            let crate::creature::CreatureKind::Player(p) = kind else {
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
                return Ok(id);
            }
            if !exact {
                if !caster_access && p.account_type >= crate::player::ACCOUNT_TYPE_GAMEMASTER {
                    continue;
                }
                hit = Some(id);
                hits += 1;
            }
        }
        match (hits, hit) {
            (1, Some(id)) => Ok(id),
            (0, _) => Err(ReturnValue::PlayerWithThisNameIsNotOnline),
            _ => Err(ReturnValue::NameIsTooAmbiguous),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GUESTLIST, HouseSpell, SUBOWNERLIST, parse_house_spell_772};
    use crate::return_value::ReturnValue;
    use crate::test_support::{insert_player, minimal_world, test_player};
    use crate::tile::{HouseTile, Tile, TileBody};
    use tfs_rust_common::{PlayerGuid, Position};

    /// `ShowGuestList` (`houses.c:304-321`): owner or subowner, and premium either way;
    /// `ShowSubownerList` (`houses.c:274-292`): the owner, premium or not.
    #[test]
    fn edit_list_spells_check_corpus_rights() {
        let mut world = minimal_world();
        let pos = Position::new(100, 100, 7);
        world.map.insert_tile(
            pos,
            Tile::House(HouseTile {
                inner: TileBody::new(),
                house_id: 1,
            }),
        );
        world.houses.ensure_houses([1]);
        world.houses.set_owner(1, PlayerGuid::new(10));
        world
            .houses
            .apply_list_row(1, crate::house::SUBOWNER_LIST, "Sub", |_| None);
        let player = |world: &mut crate::game_world::GameWorld, name, guid, premium| {
            let mut p = test_player(name, pos);
            p.guid = PlayerGuid::new(guid);
            p.premium_ends_at = if premium { u32::MAX } else { 0 };
            insert_player(world, p)
        };
        let free_owner = player(&mut world, "Owner", 10, false);
        let free_sub = player(&mut world, "Sub", 20, false);
        let premium_sub = player(&mut world, "Sub", 21, true);
        let premium_owner = player(&mut world, "Owner", 10, true);

        let not_possible = Err(ReturnValue::NotPossible);
        assert_eq!(
            world.house_edit_list_772(free_owner, GUESTLIST),
            not_possible
        );
        assert_eq!(world.house_edit_list_772(free_sub, GUESTLIST), not_possible);
        assert_eq!(world.house_edit_list_772(premium_sub, GUESTLIST), Ok(()));
        assert_eq!(world.house_edit_list_772(premium_owner, GUESTLIST), Ok(()));
        assert_eq!(world.house_edit_list_772(free_owner, SUBOWNERLIST), Ok(()));
        assert_eq!(
            world.house_edit_list_772(premium_sub, SUBOWNERLIST),
            not_possible
        );
    }

    #[test]
    fn house_prefix_match_skips_gamemaster_but_not_senior_tutor() {
        let mut world = minimal_world();
        let caster = insert_player(&mut world, test_player("Owner", Position::new(100, 100, 7)));
        let mut gm = test_player("Bobgm", Position::new(100, 100, 7));
        gm.account_type = crate::player::ACCOUNT_TYPE_GAMEMASTER;
        insert_player(&mut world, gm);
        assert_eq!(
            world.house_identify_player_772(caster, "Bob~"),
            Err(ReturnValue::PlayerWithThisNameIsNotOnline)
        );
        let mut senior = test_player("Bobst", Position::new(100, 100, 7));
        senior.account_type = 3;
        let senior = insert_player(&mut world, senior);
        assert_eq!(world.house_identify_player_772(caster, "Bob~"), Ok(senior));
    }

    #[test]
    fn parses_like_check_for_spell() {
        assert_eq!(
            parse_house_spell_772("aleta sio"),
            Some(HouseSpell::EditGuests)
        );
        assert_eq!(
            parse_house_spell_772("al eta  som"),
            Some(HouseSpell::EditSubowners)
        );
        assert_eq!(
            parse_house_spell_772("ALETA GRAV"),
            Some(HouseSpell::EditNameDoor)
        );
        assert_eq!(
            parse_house_spell_772("alana sio \"Parity p2\""),
            Some(HouseSpell::KickGuest("Parity p2".into()))
        );
        assert_eq!(
            parse_house_spell_772("alana sio Bob"),
            Some(HouseSpell::KickGuest("Bob".into()))
        );
        // No parameter, or two unquoted words: no spell, so it is plain speech.
        assert_eq!(parse_house_spell_772("alana sio"), None);
        assert_eq!(parse_house_spell_772("alana sio Parity p2"), None);
        assert_eq!(parse_house_spell_772("aleta sio x"), None);
        assert_eq!(parse_house_spell_772("alani fast"), None);
    }
}
