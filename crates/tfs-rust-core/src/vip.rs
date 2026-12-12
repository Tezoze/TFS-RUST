//! VIP list add / remove / edit — TFS pack surface, 7.72 buddy outcomes.
//!
//! Corpus: `crplayer.cc` `TPlayer::AddBuddy` / `RemoveBuddy` / `SendBuddies` /
//! `NotifyBuddies` — the list is per character, at most 100 entries (20 without
//! `PREMIUM_ACCOUNT` or `READ_GAMEMASTER_CHANNEL`), and a `NO_STATISTICS` character
//! shows online only to `READ_GAMEMASTER_CHANNEL` watchers. Both rights map to the
//! gamemaster account type, as the Rule Violations queue does (`rule_request_772.rs`).
//!
//! Pack: `Game::playerAddVip` / `playerRemoveVip` / `playerEditVip` — `game.cpp`;
//! `Player::addVIP` / `removeVIP` / `getMaxVIPEntries` / `notifyStatusChange` — `player.cpp`.
//! DB: `IOLoginData::{add,remove,edit}VIPEntry` — `iologindata.cpp` (immediate SQL, not `savePlayer`).
//! Wire: 772 `gameserver/src/protocolgame.cpp` `sendVIP` / `sendVIPLogout`;
//! 1098 `src/protocolgame.cpp` `sendVIP` / `sendVIPStatus`.

use tfs_rust_common::GameCommand;
use tfs_rust_db::player::{PlayerStore, VipEntry};
use tfs_rust_net::outgoing_extra::send_text_message_simple;

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use tfs_rust_common::PlayerGuid;

/// `crplayer.cc:1278`: nobody lists more than 100 buddies.
const VIP_MAX: u32 = 100;
/// `crplayer.cc:1284-1286`: 20 without `PREMIUM_ACCOUNT` / `READ_GAMEMASTER_CHANNEL`.
const VIP_FREE_MAX: u32 = 20;
/// `ACCOUNT_TYPE_GAMEMASTER` (`800src/enums.h`): the pack's holder of `NO_STATISTICS`.
const ACCOUNT_TYPE_GAMEMASTER: u8 = 4;
const VIP_DESC_MAX: usize = 128;
const VIP_STATUS_ONLINE: u8 = 1;
const VIP_STATUS_OFFLINE: u8 = 0;

impl GameWorld {
    /// `TPlayer::AddBuddy` limit (`crplayer.cc:1278-1290`): 100, or 20 unless the
    /// player has `PREMIUM_ACCOUNT` or `READ_GAMEMASTER_CHANNEL`.
    pub fn player_get_max_vip_entries(&self, cid: CreatureId) -> u32 {
        if self.player_is_premium(cid) || self.may_read_request_queue(cid) {
            VIP_MAX
        } else {
            VIP_FREE_MAX
        }
    }

    /// `CheckRight(.., NO_STATISTICS)`: gamemaster accounts and up.
    fn player_has_no_statistics(&self, cid: CreatureId) -> bool {
        matches!(
            self.creatures.get(cid),
            Some(CreatureKind::Player(p)) if p.account_type >= ACCOUNT_TYPE_GAMEMASTER
        )
    }

    /// Status `watcher` sees for the online `buddy` (`crplayer.cc:1322-1323`, `:1366`):
    /// online unless the buddy has `NO_STATISTICS` and the watcher lacks
    /// `READ_GAMEMASTER_CHANNEL` (`may_read_request_queue`).
    fn vip_online_status(&self, watcher: CreatureId, buddy: CreatureId) -> u8 {
        if self.player_has_no_statistics(buddy) && !self.may_read_request_queue(watcher) {
            VIP_STATUS_OFFLINE
        } else {
            VIP_STATUS_ONLINE
        }
    }

    /// `TPlayer::SendBuddies` (`crplayer.cc:1352-1366`): status of one listed character
    /// in the login burst.
    pub(crate) fn vip_entry_status(&self, watcher: CreatureId, buddy_guid: u32) -> u8 {
        self.player_by_guid
            .get(&PlayerGuid::new(buddy_guid))
            .map_or(VIP_STATUS_OFFLINE, |&buddy| {
                self.vip_online_status(watcher, buddy)
            })
    }

    /// 772 `CAddBuddy` / `TPlayer::AddBuddy` (`receiving.cc:1416-1429`,
    /// `crplayer.cc:1266-1326`): an empty name is ignored, the list limit is checked first,
    /// then the name; adding yourself is allowed.
    pub fn player_add_vip(&mut self, cid: CreatureId, name: String) {
        if name.is_empty() {
            return;
        }
        let Some(p) = self.creatures.player(cid) else {
            return;
        };
        let requester_guid = p.guid;
        let len = p.vip_list.len();
        if len >= self.player_get_max_vip_entries(cid) as usize {
            self.send_vip_fail(cid, "You cannot add more buddies.");
            return;
        }
        if let Some(target) = self.find_online_player_by_name(&name) {
            let (vip_guid, vip_name) = match self.creatures.get(target) {
                Some(CreatureKind::Player(t)) => (t.guid, t.base.name.clone()),
                _ => {
                    self.send_vip_fail(cid, "A player with this name does not exist.");
                    return;
                }
            };
            let status = self.vip_online_status(cid, target);
            self.finish_add_vip(cid, vip_guid, vip_name, status);
            return;
        }
        if self.scheduler.is_none() {
            self.send_vip_fail(cid, "A player with this name does not exist.");
            return;
        }
        self.spawn_vip_lookup(requester_guid, name);
    }

    /// Offline `getGuidByNameEx` result — re-run add checks on the game thread.
    pub fn apply_vip_lookup_finished(
        &mut self,
        requester_guid: PlayerGuid,
        target_guid: Option<PlayerGuid>,
        target_name: String,
    ) {
        let Some(&cid) = self.player_by_guid.get(&requester_guid) else {
            return;
        };
        let Some(vip_guid) = target_guid else {
            self.send_vip_fail(cid, "A player with this name does not exist.");
            return;
        };
        let (vip_name, status) = if let Some(&tid) = self.player_by_guid.get(&vip_guid) {
            match self.creatures.get(tid) {
                Some(CreatureKind::Player(t)) => {
                    (t.base.name.clone(), self.vip_online_status(cid, tid))
                }
                _ => (target_name, VIP_STATUS_OFFLINE),
            }
        } else {
            (target_name, VIP_STATUS_OFFLINE)
        };
        self.finish_add_vip(cid, vip_guid, vip_name, status);
    }

    /// C++ `Game::playerRemoveVip` / `Player::removeVIP`.
    pub fn player_remove_vip(&mut self, cid: CreatureId, guid: PlayerGuid) {
        let Some(p) = self.creatures.player_mut(cid) else {
            return;
        };
        let Some(i) = p.vip_list.iter().position(|e| e.player_id == guid.get()) else {
            return;
        };
        p.vip_list.remove(i);
        let owner = p.guid;
        self.persist_vip_remove(owner, guid);
    }

    /// C++ `Game::playerEditVip` — 1098 `0xDE` only.
    pub fn player_edit_vip(
        &mut self,
        cid: CreatureId,
        guid: PlayerGuid,
        description: String,
        icon: u32,
        notify: bool,
    ) {
        if icon > u32::from(u8::MAX) {
            return;
        }
        let description: String = description.chars().take(VIP_DESC_MAX).collect();
        let Some(p) = self.creatures.player_mut(cid) else {
            return;
        };
        let Some(entry) = p.vip_list.iter_mut().find(|e| e.player_id == guid.get()) else {
            return;
        };
        entry.description.clone_from(&description);
        entry.icon = icon;
        entry.notify = notify;
        let owner = p.guid;
        self.persist_vip_edit(owner, guid, description, icon, notify);
    }

    /// 772 `NotifyBuddies` (`crplayer.cc:1910-1935`) — login/logout status to watchers.
    /// A `NO_STATISTICS` subject is announced, in or out, only to
    /// `READ_GAMEMASTER_CHANNEL` watchers.
    pub fn broadcast_vip_status(&mut self, subject: CreatureId, online: bool) {
        let Some(p) = self.creatures.player(subject) else {
            return;
        };
        let guid = p.guid;
        let hide = self.player_has_no_statistics(subject);
        let watchers: Vec<CreatureId> = self
            .player_by_guid
            .values()
            .copied()
            .filter(|&c| c != subject)
            .collect();
        let status = if online {
            VIP_STATUS_ONLINE
        } else {
            VIP_STATUS_OFFLINE
        };
        for watcher in watchers {
            if hide && !self.may_read_request_queue(watcher) {
                continue;
            }
            let has = matches!(
                self.creatures.get(watcher),
                Some(CreatureKind::Player(w)) if w.vip_list.iter().any(|e| e.player_id == guid.get())
            );
            if !has {
                continue;
            }
            let Some(conn) = self.conn_for_creature(watcher) else {
                continue;
            };
            let pkt = self.codec.encode_vip_status(guid.get(), status);
            self.enqueue_encoded(conn, pkt);
            // 772 `NotifyBuddies` sends only the status (`crplayer.cc:208-226`); no text.
        }
    }

    fn finish_add_vip(
        &mut self,
        cid: CreatureId,
        vip_guid: PlayerGuid,
        vip_name: String,
        status: u8,
    ) {
        let (owner, already, len) = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => (
                p.guid,
                p.vip_list.iter().any(|e| e.player_id == vip_guid.get()),
                p.vip_list.len(),
            ),
            _ => return,
        };
        if already {
            self.send_vip_fail(cid, "This player is already in your list.");
            return;
        }
        if len >= self.player_get_max_vip_entries(cid) as usize {
            self.send_vip_fail(cid, "You cannot add more buddies.");
            return;
        }
        if let Some(p) = self.creatures.player_mut(cid) {
            p.vip_list.push(VipEntry {
                player_id: vip_guid.get(),
                name: vip_name.clone(),
                description: String::new(),
                icon: 0,
                notify: false,
            });
        }
        self.persist_vip_add(owner, vip_guid);
        let Some(conn) = self.conn_for_creature(cid) else {
            return;
        };
        let pkt = self
            .codec
            .encode_vip_entry(vip_guid.get(), &vip_name, "", 0, false, status);
        self.enqueue_encoded(conn, pkt);
    }

    pub(crate) fn find_online_player_by_name(&self, name: &str) -> Option<CreatureId> {
        if let Some(&cid) = self.player_by_name.get(name) {
            return Some(cid);
        }
        self.player_by_name
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, &cid)| cid)
    }

    fn send_vip_fail(&mut self, cid: CreatureId, text: &str) {
        let Some(conn) = self.conn_for_creature(cid) else {
            return;
        };
        let ty = self.codec.failure_message_type();
        self.enqueue_outgoing(conn, send_text_message_simple(ty, text).into_bytes());
    }

    fn spawn_vip_lookup(&self, requester_guid: PlayerGuid, name: String) {
        let Some(sched) = self.scheduler.as_ref() else {
            return;
        };
        let tx = sched.ctrl_sender();
        let db = self.db.clone();
        let _ = crate::io_runtime::spawn_io(async move {
            let found = PlayerStore::new(&db)
                .guid_and_name_by_name(&name)
                .await
                .ok()
                .flatten();
            let (target_guid, target_name) = match found {
                Some((guid, n)) => (Some(guid), n),
                None => (None, name),
            };
            let _ = tx.send(GameCommand::VipLookupFinished {
                requester_guid,
                target_guid: target_guid.map(PlayerGuid::new),
                target_name,
            });
        });
    }

    /// Rows are keyed by the owning character (`TPlayerData::Buddy[]`).
    fn persist_vip_add(&self, owner: PlayerGuid, vip: PlayerGuid) {
        let Some((owner_id, vip_id)) = vip_row_key(owner, vip) else {
            return;
        };
        let db = self.db.clone();
        crate::persistence::db_writer::submit(async move {
            if let Err(e) = PlayerStore::new(&db)
                .add_vip_entry(owner_id, vip_id, "", 0, false)
                .await
            {
                tracing::error!(?e, owner_id, vip_id, "VIP add persist failed");
            }
        });
    }

    fn persist_vip_remove(&self, owner: PlayerGuid, vip: PlayerGuid) {
        let Some((owner_id, vip_id)) = vip_row_key(owner, vip) else {
            return;
        };
        let db = self.db.clone();
        crate::persistence::db_writer::submit(async move {
            if let Err(e) = PlayerStore::new(&db)
                .remove_vip_entry(owner_id, vip_id)
                .await
            {
                tracing::error!(?e, owner_id, vip_id, "VIP remove persist failed");
            }
        });
    }

    fn persist_vip_edit(
        &self,
        owner: PlayerGuid,
        vip: PlayerGuid,
        description: String,
        icon: u32,
        notify: bool,
    ) {
        let Some((owner_id, vip_id)) = vip_row_key(owner, vip) else {
            return;
        };
        let db = self.db.clone();
        crate::persistence::db_writer::submit(async move {
            if let Err(e) = PlayerStore::new(&db)
                .edit_vip_entry(owner_id, vip_id, &description, icon, notify)
                .await
            {
                tracing::error!(?e, owner_id, vip_id, "VIP edit persist failed");
            }
        });
    }
}

/// `player_viplist` `(player_id, vip_id)` as SQL `int`s.
fn vip_row_key(owner: PlayerGuid, vip: PlayerGuid) -> Option<(i32, i32)> {
    Some((
        i32::try_from(owner.get()).ok()?,
        i32::try_from(vip.get()).ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{ensure_walkable_tile, insert_player, minimal_world, test_player};
    use tfs_rust_common::ConnId;
    use tfs_rust_common::Position;
    use tfs_rust_common::protocol_opcodes::server;

    const ACCOUNT_TYPE_NORMAL: u8 = 1;

    /// Online player with its own connection `ConnId(conn)`.
    fn add_online(
        world: &mut GameWorld,
        name: &str,
        guid: u32,
        account_id: u32,
        account_type: u8,
        conn: u32,
    ) -> CreatureId {
        let mut p = test_player(name, Position::new(100, 100, 7));
        p.guid = PlayerGuid::new(guid);
        p.account_id = account_id;
        p.account_type = account_type;
        let cid = insert_player(world, p);
        world.player_by_guid.insert(PlayerGuid::new(guid), cid);
        world.player_by_name.insert(name.into(), cid);
        world.register_conn_mapping(ConnId(conn), cid);
        cid
    }

    fn vip_fixture() -> (GameWorld, CreatureId, CreatureId) {
        let mut world = minimal_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, tfs_rust_common::ItemTypeId(100));
        let alice = add_online(&mut world, "Alice", 10, 1, ACCOUNT_TYPE_NORMAL, 1);
        let bob = add_online(&mut world, "Bob", 20, 2, ACCOUNT_TYPE_NORMAL, 2);
        (world, alice, bob)
    }

    fn fill_list(world: &mut GameWorld, cid: CreatureId, count: u32) {
        if let Some(p) = world.creatures.player_mut(cid) {
            p.vip_list = (1000..1000 + count)
                .map(|i| VipEntry {
                    player_id: i,
                    name: format!("n{i}"),
                    description: String::new(),
                    icon: 0,
                    notify: false,
                })
                .collect();
        }
    }

    fn vip_list(world: &GameWorld, cid: CreatureId) -> Vec<VipEntry> {
        match world.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.vip_list.clone(),
            _ => Vec::new(),
        }
    }

    fn packets(world: &GameWorld, conn: ConnId) -> &[crate::game_world::OutgoingPacket] {
        world
            .sessions
            .outgoing
            .get(&conn)
            .map_or(&[][..], Vec::as_slice)
    }

    #[test]
    fn add_online_buddy_appends_and_sends_entry() {
        let (mut world, alice, bob) = vip_fixture();
        world.player_add_vip(alice, "Bob".into());
        let list = vip_list(&world, alice);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].player_id, 20);
        assert_eq!(list[0].name, "Bob");
        let last = packets(&world, ConnId(1)).last().expect("0xD2");
        assert_eq!(last[0], server::VIP_ENTRY);
        let _ = bob;
    }

    #[test]
    /// 7.72 `CAddBuddy` has no self check: a player can list themself.
    fn add_self_is_allowed() {
        let (mut world, alice, _) = vip_fixture();
        world.player_add_vip(alice, "Alice".into());
        assert_eq!(vip_list(&world, alice).len(), 1);
        let last = packets(&world, ConnId(1)).last().expect("0xD2");
        assert_eq!(last[0], server::VIP_ENTRY);
    }

    #[test]
    fn add_duplicate_is_rejected() {
        let (mut world, alice, _) = vip_fixture();
        world.player_add_vip(alice, "Bob".into());
        world.sessions.outgoing.clear();
        world.player_add_vip(alice, "bob".into());
        assert_eq!(vip_list(&world, alice).len(), 1);
        let last = packets(&world, ConnId(1)).last().expect("fail text");
        assert_eq!(last[0], 0xB4);
    }

    #[test]
    fn add_over_free_cap_is_rejected() {
        let (mut world, alice, _) = vip_fixture();
        fill_list(&mut world, alice, 20);
        world.player_add_vip(alice, "Bob".into());
        assert_eq!(vip_list(&world, alice).len(), 20);
        assert!(!vip_list(&world, alice).iter().any(|e| e.player_id == 20));
    }

    #[test]
    fn remove_by_guid() {
        let (mut world, alice, _) = vip_fixture();
        world.player_add_vip(alice, "Bob".into());
        world.player_remove_vip(alice, PlayerGuid::new(20));
        assert!(vip_list(&world, alice).is_empty());
    }

    #[test]
    fn edit_updates_memory() {
        let (mut world, alice, _) = vip_fixture();
        world.player_add_vip(alice, "Bob".into());
        world.player_edit_vip(alice, PlayerGuid::new(20), "friend".into(), 3, true);
        let e = &vip_list(&world, alice)[0];
        assert_eq!(e.description, "friend");
        assert_eq!(e.icon, 3);
        assert!(e.notify);
    }

    #[test]
    fn login_notify_reaches_watcher() {
        let (mut world, alice, bob) = vip_fixture();
        world.player_add_vip(alice, "Bob".into());
        world.sessions.outgoing.clear();
        world.broadcast_vip_status(bob, true);
        let out = packets(&world, ConnId(1));
        assert!(out.iter().any(|p| p.first() == Some(&server::VIP_STATUS)));
        // 7.72 sends only the status change, no "has logged in." text.
        assert!(!out.iter().any(|p| p.first() == Some(&0xB4)));
    }

    #[test]
    fn logout_notify_reaches_watcher() {
        let (mut world, alice, bob) = vip_fixture();
        world.player_add_vip(alice, "Bob".into());
        world.sessions.outgoing.clear();
        world.broadcast_vip_status(bob, false);
        let out = packets(&world, ConnId(1));
        assert!(out.iter().any(|p| p.first() == Some(&server::VIP_STATUS)));
    }

    #[test]
    fn max_vip_entries_free_default_is_20() {
        let (world, alice, _) = vip_fixture();
        assert_eq!(world.player_get_max_vip_entries(alice), 20);
    }

    #[test]
    /// `TPlayerData::Buddy[]` is per character: two characters of one account online
    /// together keep their own lists.
    fn characters_of_one_account_keep_separate_lists() {
        let (mut world, alice, bob) = vip_fixture();
        let carol = add_online(&mut world, "Carol", 30, 1, ACCOUNT_TYPE_NORMAL, 3);
        world.player_add_vip(alice, "Bob".into());
        world.player_add_vip(carol, "Alice".into());
        let alice_list: Vec<u32> = vip_list(&world, alice)
            .iter()
            .map(|e| e.player_id)
            .collect();
        let carol_list: Vec<u32> = vip_list(&world, carol)
            .iter()
            .map(|e| e.player_id)
            .collect();
        assert_eq!(alice_list, vec![20]);
        assert_eq!(carol_list, vec![10]);
        // Bob's login reaches Alice only, not her account mate Carol.
        world.sessions.outgoing.clear();
        world.broadcast_vip_status(bob, true);
        assert!(!packets(&world, ConnId(1)).is_empty());
        assert!(packets(&world, ConnId(3)).is_empty());
    }

    #[test]
    /// `crplayer.cc:1322-1323`, `:1366`: a `NO_STATISTICS` buddy shows offline unless the
    /// watcher has `READ_GAMEMASTER_CHANNEL`.
    fn no_statistics_buddy_shows_online_only_to_gamemasters() {
        let (mut world, alice, _) = vip_fixture();
        let gm = add_online(&mut world, "Gm", 40, 4, ACCOUNT_TYPE_GAMEMASTER, 4);
        let watcher_gm = add_online(&mut world, "Watcher", 50, 5, ACCOUNT_TYPE_GAMEMASTER, 5);
        world.sessions.outgoing.clear();
        world.player_add_vip(alice, "Gm".into());
        world.player_add_vip(watcher_gm, "Gm".into());
        let offline = world
            .codec
            .encode_vip_entry(40, "Gm", "", 0, false, VIP_STATUS_OFFLINE)
            .into_bytes();
        let online = world
            .codec
            .encode_vip_entry(40, "Gm", "", 0, false, VIP_STATUS_ONLINE)
            .into_bytes();
        assert_eq!(
            packets(&world, ConnId(1)).last().map(|p| &p[..]),
            Some(&offline[..])
        );
        assert_eq!(
            packets(&world, ConnId(5)).last().map(|p| &p[..]),
            Some(&online[..])
        );
        // `SendBuddies` at login uses the same rule.
        assert_eq!(world.vip_entry_status(alice, 40), VIP_STATUS_OFFLINE);
        assert_eq!(world.vip_entry_status(watcher_gm, 40), VIP_STATUS_ONLINE);
        let _ = gm;
    }

    #[test]
    /// `NotifyBuddies` (`crplayer.cc:1915-1923`): a `NO_STATISTICS` character's login and
    /// logout reach only `READ_GAMEMASTER_CHANNEL` watchers.
    fn no_statistics_login_and_logout_reach_only_gamemasters() {
        let (mut world, alice, _) = vip_fixture();
        let gm = add_online(&mut world, "Gm", 40, 4, ACCOUNT_TYPE_GAMEMASTER, 4);
        let watcher_gm = add_online(&mut world, "Watcher", 50, 5, ACCOUNT_TYPE_GAMEMASTER, 5);
        world.player_add_vip(alice, "Gm".into());
        world.player_add_vip(watcher_gm, "Gm".into());
        for online in [true, false] {
            world.sessions.outgoing.clear();
            world.broadcast_vip_status(gm, online);
            assert!(packets(&world, ConnId(1)).is_empty());
            let status = if online {
                VIP_STATUS_ONLINE
            } else {
                VIP_STATUS_OFFLINE
            };
            let expected = world.codec.encode_vip_status(40, status).into_bytes();
            assert_eq!(
                packets(&world, ConnId(5)).last().map(|p| &p[..]),
                Some(&expected[..])
            );
        }
    }

    #[test]
    /// `crplayer.cc:1284-1286`: `READ_GAMEMASTER_CHANNEL` lifts the free 20 limit.
    fn free_gamemaster_can_add_a_21st_entry() {
        let (mut world, _, _) = vip_fixture();
        let gm = add_online(&mut world, "Gm", 40, 4, ACCOUNT_TYPE_GAMEMASTER, 4);
        fill_list(&mut world, gm, 20);
        world.player_add_vip(gm, "Bob".into());
        assert_eq!(vip_list(&world, gm).len(), 21);
    }

    #[test]
    /// `crplayer.cc:1278`: 100 is the limit for everyone, group `maxvipentries` or not.
    fn nobody_lists_more_than_100() {
        let (mut world, _, _) = vip_fixture();
        let gm = add_online(&mut world, "Gm", 40, 4, ACCOUNT_TYPE_GAMEMASTER, 4);
        fill_list(&mut world, gm, 100);
        world.player_add_vip(gm, "Bob".into());
        assert_eq!(vip_list(&world, gm).len(), 100);
        let fail = packets(&world, ConnId(4)).last().expect("fail text");
        assert_eq!(fail[0], 0xB4);
    }
}
