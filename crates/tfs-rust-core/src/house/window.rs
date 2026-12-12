//! House access-list edit window — TFS `Player::setEditHouse` / `Game::playerUpdateHouseWindow`.
//! Wire: S→C `0x97` (`sendHouseWindow`), C→S `0x8A` (`parseHouseWindow`).

use super::spells_772::{DOORLIST, GUESTLIST, SUBOWNERLIST};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player_flags::{PLAYER_FLAG_CAN_EDIT_HOUSES, has_player_flag};
use crate::return_value::ReturnValue;

/// In-progress list editor (`Player::editHouse` + `editListId` + `windowTextId`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HouseEditSession {
    pub house_id: u32,
    pub list_id: u32,
    pub window_text_id: u32,
}

/// C++ `Game::playerUpdateHouseWindow` (`game.cpp` ~2598): first byte must be 0.
pub fn house_window_door_id_ok(door_id: u8) -> bool {
    door_id == 0
}

/// Session `windowTextId` must match the client submission.
pub fn house_window_id_ok(session: &HouseEditSession, window_text_id: u32) -> bool {
    session.window_text_id == window_text_id
}

impl GameWorld {
    /// `Player::setEditHouse` + `sendHouseWindow` (`protocolgame.cpp` ~1937).
    pub fn player_open_house_window(
        &mut self,
        cid: CreatureId,
        house_id: u32,
        list_id: u32,
    ) -> bool {
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        let guid = p.guid;
        let edit = has_player_flag(self.player_group_flags(cid), PLAYER_FLAG_CAN_EDIT_HOUSES);
        if !self.house_can_edit_list_of(house_id, list_id, cid, edit) {
            return false;
        }
        let text = self
            .houses
            .get_access_list_text(house_id, list_id)
            .unwrap_or_default();
        self.script_env.next_window_text_id = self.script_env.next_window_text_id.wrapping_add(1);
        let window_text_id = self.script_env.next_window_text_id;
        self.houses.edit_sessions.insert(
            guid,
            HouseEditSession {
                house_id,
                list_id,
                window_text_id,
            },
        );
        if let Some(conn) = self.conn_for_creature(cid) {
            self.enqueue_house_list_window(conn, house_id, list_id, window_text_id, &text);
        }
        true
    }

    /// `Game::playerUpdateHouseWindow` (`game.cpp` ~2598).
    /// 772 `CEditList` (`receiving.cc:679`) uses list type `1`/`2`/`3` plus the house or door id.
    ///
    /// `Err(Some(rv))`: refused, tell the player `rv`. `Err(None)`: refused silently.
    pub fn player_update_house_window(
        &mut self,
        cid: CreatureId,
        door_id: u8,
        window_text_id: u32,
        text: String,
    ) -> Result<(), Option<ReturnValue>> {
        if self.codec.version().raw() < 1098 {
            return self.player_update_classic_house_list(cid, door_id, window_text_id, text);
        }
        if !house_window_door_id_ok(door_id) {
            return Err(None);
        }
        let Some(p) = self.creatures.player(cid) else {
            return Err(None);
        };
        let guid = p.guid;
        let edit = has_player_flag(self.player_group_flags(cid), PLAYER_FLAG_CAN_EDIT_HOUSES);
        let Some(session) = self.houses.edit_sessions.get(&guid).copied() else {
            return Err(None);
        };
        if !house_window_id_ok(&session, window_text_id) {
            return Err(None);
        }
        if !self.house_can_edit_list_of(session.house_id, session.list_id, cid, edit) {
            return Err(None);
        }
        self.houses.edit_sessions.remove(&guid);
        self.house_commit_list_edit(session.house_id, session.list_id, &text);
        Ok(())
    }

    /// Store an edited list, resolving names from the cache and online players, kick
    /// whoever lost access, and look up the remaining names in the database.
    fn house_commit_list_edit(&mut self, house_id: u32, list_id: u32, text: &str) {
        let cache = self.houses.name_to_guid.clone();
        let mut online: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
        for (name, &oid) in &self.player_by_name {
            if let Some(p) = self.creatures.player(oid) {
                online.insert(name.to_ascii_lowercase(), p.guid.get());
            }
        }
        self.houses.apply_list_row(house_id, list_id, text, |name| {
            cache
                .get(name)
                .copied()
                .or_else(|| online.get(name).copied())
        });
        self.house_access_list_changed(house_id, list_id);
        self.queue_unresolved_house_names(house_id, list_id, text);
    }

    fn queue_unresolved_house_names(&self, house_id: u32, list_id: u32, text: &str) {
        let unresolved: Vec<String> = crate::house::AccessList::candidate_names(text)
            .into_iter()
            .filter(|n| !self.houses.name_to_guid.contains_key(n))
            .collect();
        if unresolved.is_empty() {
            return;
        }
        let Some(sched) = self.scheduler.as_ref() else {
            return;
        };
        let tx = sched.ctrl_sender();
        let db = self.db.clone();
        let text = text.to_string();
        let _ = crate::io_runtime::spawn_io(async move {
            let store = tfs_rust_db::HouseStore::new(&db);
            let mut resolved = Vec::new();
            for name in unresolved {
                if let Ok(Some(guid)) = store.guid_by_name(&name).await {
                    resolved.push((name, guid));
                }
            }
            if resolved.is_empty() {
                return;
            }
            let _ = tx.send(tfs_rust_common::GameCommand::HouseNamesResolved {
                house_id,
                list_id,
                text,
                resolved,
            });
        });
    }

    /// `Player::setEditHouse` — store session, do not send the window yet.
    pub fn lua_script_player_set_edit_house(
        &mut self,
        creature_u64: u64,
        house_id: u32,
        list_id: u32,
    ) -> bool {
        let Some(cid) = self.resolve_creature_u64(creature_u64) else {
            return false;
        };
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        let guid = p.guid;
        let edit = has_player_flag(self.player_group_flags(cid), PLAYER_FLAG_CAN_EDIT_HOUSES);
        if !self.house_can_edit_list_of(house_id, list_id, cid, edit) {
            return false;
        }
        self.script_env.next_window_text_id = self.script_env.next_window_text_id.wrapping_add(1);
        let window_text_id = self.script_env.next_window_text_id;
        self.houses.edit_sessions.insert(
            guid,
            HouseEditSession {
                house_id,
                list_id,
                window_text_id,
            },
        );
        true
    }

    /// `Player::sendHouseWindow` — send 0x97 for the stored (or newly opened) session.
    pub fn lua_script_player_send_house_window(
        &mut self,
        creature_u64: u64,
        house_id: u32,
        list_id: u32,
    ) -> bool {
        let Some(cid) = self.resolve_creature_u64(creature_u64) else {
            return false;
        };
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        let guid = p.guid;
        if let Some(session) = self.houses.edit_sessions.get(&guid).copied()
            && session.house_id == house_id
            && session.list_id == list_id
        {
            let text = self
                .houses
                .get_access_list_text(house_id, list_id)
                .unwrap_or_default();
            if let Some(conn) = self.conn_for_creature(cid) {
                self.enqueue_house_list_window(
                    conn,
                    house_id,
                    list_id,
                    session.window_text_id,
                    &text,
                );
            }
            return true;
        }
        self.player_open_house_window(cid, house_id, list_id)
    }

    /// 772 `SendEditList` / `CEditList`. Types: guest `1`, subowner `2`, door `3`.
    fn enqueue_house_list_window(
        &mut self,
        conn: tfs_rust_common::ConnId,
        house_id: u32,
        list_id: u32,
        window_text_id: u32,
        list_text: &str,
    ) {
        if self.codec.version().raw() >= 1098 {
            let msg = self.codec.encode_house_window(window_text_id, list_text);
            self.enqueue_encoded(conn, msg);
            return;
        }
        let (list_type, id, text) = classic_edit_list(self, house_id, list_id, window_text_id);
        let text = text.unwrap_or_else(|| list_text.to_string());
        let msg = tfs_rust_net::outgoing_extra::send_edit_list(list_type, id, &text);
        self.enqueue_encoded(conn, msg);
    }

    /// 772 `CEditList` (`receiving.c:1146-1177`): type 1 `ChangeGuests` and 2
    /// `ChangeSubowners` for house `id`, type 3 `ChangeNameDoor` for the door the window
    /// was opened on (`id` is that window's id). A refused edit answers `NOTACCESSIBLE`;
    /// an unknown house or type sends nothing (`SendResult(ERROR)`).
    fn player_update_classic_house_list(
        &mut self,
        cid: CreatureId,
        list_type: u8,
        id: u32,
        text: String,
    ) -> Result<(), Option<ReturnValue>> {
        let Some(guid) = self.creatures.player(cid).map(|p| p.guid) else {
            return Err(None);
        };
        let refused = Some(ReturnValue::NotPossible);
        let (house_id, list_id) = match list_type {
            GUESTLIST | SUBOWNERLIST => {
                if !self.houses.houses.contains_key(&id) {
                    return Err(None);
                }
                if !self.house_may_edit_list_772(cid, id, list_type) {
                    return Err(refused);
                }
                let list_id = if list_type == GUESTLIST {
                    crate::house::GUEST_LIST
                } else {
                    crate::house::SUBOWNER_LIST
                };
                (id, list_id)
            }
            DOORLIST => {
                // A window id with no open door window stands for a door that is gone.
                let Some(session) = self
                    .houses
                    .edit_sessions
                    .get(&guid)
                    .copied()
                    .filter(|s| s.window_text_id == id)
                else {
                    return Err(refused);
                };
                let door = u8::try_from(session.list_id)
                    .ok()
                    .and_then(|door_id| house_door_item(self, session.house_id, door_id));
                let Some(door) = door else {
                    return Err(refused);
                };
                if !self.house_is_owner_772(session.house_id, guid) {
                    return Err(refused);
                }
                if let Some(item) = self.items.get_mut(door) {
                    item.set_text(text.clone());
                }
                self.houses.edit_sessions.remove(&guid);
                (session.house_id, session.list_id)
            }
            _ => return Err(None),
        };
        self.house_commit_list_edit(house_id, list_id, &text);
        Ok(())
    }

    pub fn apply_house_names_resolved(
        &mut self,
        house_id: u32,
        list_id: u32,
        text: String,
        resolved: Vec<(String, u32)>,
    ) {
        for (name, guid) in resolved {
            self.houses.name_to_guid.insert(name, guid);
        }
        let cache = self.houses.name_to_guid.clone();
        self.houses
            .apply_list_row(house_id, list_id, &text, |n| cache.get(n).copied());
    }
}

/// 772 list type + id. Door lists echo `window_text_id` and prefer the door item text.
fn classic_edit_list(
    world: &GameWorld,
    house_id: u32,
    list_id: u32,
    window_text_id: u32,
) -> (u8, u32, Option<String>) {
    match list_id {
        crate::house::GUEST_LIST => (1, house_id, None),
        crate::house::SUBOWNER_LIST => (2, house_id, None),
        door => {
            let text = u8::try_from(door).ok().and_then(|door_id| {
                let item_id = house_door_item(world, house_id, door_id)?;
                let text = world.items.get(item_id)?.text();
                if text.is_empty() {
                    None
                } else {
                    Some(text.to_string())
                }
            });
            (3, window_text_id, text)
        }
    }
}

/// The door item of `house_id` whose `ATTR_HOUSEDOORID` is `door_id`.
///
/// Walks the house's own tiles. It used to walk every item in the world (8.5 million on
/// the full map, about 30 ms) each time a door list was opened or saved. Of several
/// matches the lowest item slot wins, which is the one the world walk met first.
fn house_door_item(world: &GameWorld, house_id: u32, door_id: u8) -> Option<crate::ids::ItemId> {
    use slotmap::Key;

    if door_id == 0 {
        return None;
    }
    let rec = world.houses.records.get(&house_id)?;
    rec.tiles
        .iter()
        .filter_map(|&pos| match world.map.get_tile(pos)? {
            crate::tile::Tile::House(h) if h.house_id == house_id => Some((pos, &h.inner)),
            _ => None,
        })
        .flat_map(|(pos, body)| {
            body.ground_item
                .into_iter()
                .chain(body.down_items().iter().copied())
                .chain(body.top_items().iter().copied())
                .map(move |id| (pos, id))
        })
        .filter(|&(pos, id)| {
            world.items.get(id).is_some_and(|item| {
                item.attributes.as_ref().map_or(0, |a| a.get_door_id()) == door_id
                    && item.parent == Some(crate::cylinder::Cylinder::Tile { pos })
            })
        })
        .map(|(_, id)| id)
        .min_by_key(|id| id.data().as_ffi() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_nonzero_door_id_and_mismatched_window() {
        assert!(house_window_door_id_ok(0));
        assert!(!house_window_door_id_ok(1));
        let session = HouseEditSession {
            house_id: 1,
            list_id: 0x100,
            window_text_id: 7,
        };
        assert!(house_window_id_ok(&session, 7));
        assert!(!house_window_id_ok(&session, 8));
    }

    use crate::test_support::{beat_driven_test_world, insert_player, test_player};
    use tfs_rust_common::{PlayerGuid, Position};

    /// House 4 owned by guid 1, and a player with guid `guid` and premium as given.
    fn world_with_house_player(guid: u32, premium: bool) -> (GameWorld, CreatureId) {
        let mut world = beat_driven_test_world();
        world.houses.set_owner(4, PlayerGuid::new(1));
        let mut p = test_player("Player", Position::new(100, 100, 7));
        p.guid = PlayerGuid::new(guid);
        if premium {
            p.premium_ends_at = u32::MAX;
        }
        let cid = insert_player(&mut world, p);
        (world, cid)
    }

    #[test]
    fn classic_guest_list_type_updates_guests() {
        let (mut world, cid) = world_with_house_player(1, true);
        world.houses.name_to_guid.insert("alice".into(), 42);
        assert_eq!(
            world.player_update_house_window(cid, 1, 4, "alice".into()),
            Ok(())
        );
        let guests = &world.houses.houses.get(&4).unwrap().guests;
        assert!(
            guests.contains(&PlayerGuid::new(42)),
            "type 1 writes the guest list, got {guests:?}"
        );
    }

    /// `ChangeGuests` (`houses.c:398-399`) needs a premium account, owner or not, and
    /// `CEditList` answers the refusal with "Sorry, not possible." (`receiving.c:1173`).
    #[test]
    fn classic_guest_list_refuses_free_owner() {
        let (mut world, cid) = world_with_house_player(1, false);
        assert_eq!(
            world.player_update_house_window(cid, 1, 4, "alice".into()),
            Err(Some(ReturnValue::NotPossible))
        );
        assert!(world.houses.houses[&4].guest_list_raw.is_empty());
    }

    /// `ChangeSubowners` (`houses.c:345`) checks only that the editor owns the house.
    #[test]
    fn classic_subowner_list_takes_free_owner() {
        let (mut world, cid) = world_with_house_player(1, false);
        assert_eq!(
            world.player_update_house_window(cid, 2, 4, "Bob".into()),
            Ok(())
        );
        assert_eq!(world.houses.houses[&4].subowner_list_raw, "Bob\n");
    }

    /// No group right lets a stranger edit a house's lists (`ChangeGuests` /
    /// `ChangeSubowners` check owner and subowner only).
    #[test]
    fn classic_list_edit_refuses_house_editor_group_on_foreign_house() {
        let (mut world, cid) = world_with_house_player(2, true);
        let groups = std::sync::Arc::make_mut(&mut world.groups);
        groups.groups.insert(
            9,
            tfs_rust_content::groups::Group {
                id: 9,
                name: "god".into(),
                access: true,
                max_depot_items: 0,
                max_vip_entries: 0,
                flags: std::collections::HashMap::from([("canedithouses".to_string(), true)]),
            },
        );
        if let Some(p) = world.creatures.player_mut(cid) {
            p.group_id = 9;
        }
        assert!(has_player_flag(
            world.player_group_flags(cid),
            PLAYER_FLAG_CAN_EDIT_HOUSES
        ));
        for list_type in [1, 2] {
            assert_eq!(
                world.player_update_house_window(cid, list_type, 4, "Eve".into()),
                Err(Some(ReturnValue::NotPossible)),
                "list type {list_type}"
            );
        }
        let access = &world.houses.houses[&4];
        assert!(access.guest_list_raw.is_empty() && access.subowner_list_raw.is_empty());
    }

    /// An unknown house is `ERROR` in `ChangeGuests`: nothing is sent.
    #[test]
    fn classic_list_edit_of_unknown_house_is_silent() {
        let (mut world, cid) = world_with_house_player(1, true);
        assert_eq!(
            world.player_update_house_window(cid, 1, 77, "alice".into()),
            Err(None)
        );
    }
}
