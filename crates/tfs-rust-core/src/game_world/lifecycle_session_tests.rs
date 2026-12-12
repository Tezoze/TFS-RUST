//! Logout during the closing countdown, TakeOver and the party, own channels on removal.

use tfs_rust_common::enums::ZoneType;
use tfs_rust_common::{ConnId, PlayerGuid, Position};

use crate::game_state::GameState;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, insert_spectator_player, minimal_world, test_player,
};
use crate::tile::{Tile, TileBody, flags as tilestate};

/// Online player with a connection, indexed by name and guid like a logged-in one.
fn online_player(world: &mut GameWorld, conn: ConnId, name: &str, guid: u32, x: u16) -> CreatureId {
    let mut p = test_player(name, Position::new(x, 100, 7));
    p.guid = PlayerGuid::new(guid);
    p.premium_ends_at = u32::MAX;
    let cid = insert_spectator_player(world, conn, p);
    world.player_by_guid.insert(PlayerGuid::new(guid), cid);
    world.player_by_name.insert(name.to_string(), cid);
    cid
}

fn combat_lock(world: &mut GameWorld, cid: CreatureId) {
    world.clock.round_nr = 100;
    if let Some(p) = world.creatures.player_mut(cid) {
        p.earliest_logout_round = 160;
    }
}

fn outgoing_contains(world: &GameWorld, needle: &[u8]) -> bool {
    world
        .sessions
        .outgoing
        .values()
        .flatten()
        .any(|pkt| pkt.windows(needle.len()).any(|w| w == needle))
}

/// `LogoutPossible`: `GameEnding()` returns 0 before the combat lock (`crmain.c:588`).
#[test]
fn closing_server_lets_a_combat_locked_player_quit() {
    let mut world = minimal_world();
    let cid = online_player(&mut world, ConnId(1), "Fighter", 1, 100);
    combat_lock(&mut world, cid);
    assert!(!world.player_logout_allowed(ConnId(1), cid, false));

    world.game_state = GameState::Closed;
    assert!(world.player_logout_allowed(ConnId(1), cid, false));
}

/// `GameEnding()` comes before `IsNoLogoutField` too (`crmain.c:588-591`).
#[test]
fn closing_server_lets_a_player_quit_on_a_no_logout_field() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    world.map.insert_tile(
        pos,
        Tile::Normal(TileBody {
            ground: Some(TEST_SYNTHETIC_GROUND_WP),
            ground_item: None,
            stacks: None,
            flags: tilestate::NOLOGOUT,
            zone: ZoneType::Normal,
        }),
    );
    let cid = online_player(&mut world, ConnId(1), "Stuck", 1, 100);
    assert!(!world.player_logout_allowed(ConnId(1), cid, false));

    world.game_state = GameState::Closed;
    assert!(world.player_logout_allowed(ConnId(1), cid, false));
}

/// An x-logged, combat-locked body leaves at the next `ProcessCreatures` once the
/// server is closing (`crmain.c:120` + `:588`).
#[test]
fn closing_server_removes_a_combat_locked_logging_out_body() {
    let mut world = minimal_world();
    let cid = online_player(&mut world, ConnId(1), "Xlogger", 1, 100);
    combat_lock(&mut world, cid);
    world.creature_begin_logout(cid, false, false);
    world.process_creatures();
    assert!(world.creatures.contains_key(cid), "combat lock holds it");

    world.game_state = GameState::Closed;
    world.process_creatures();
    assert!(!world.creatures.contains_key(cid));
}

/// `TPlayer::TakeOver` never calls `LeaveParty` (`crplayer.c:1352-1413`).
#[test]
fn takeover_keeps_the_party() {
    let mut world = minimal_world();
    let leader = online_player(&mut world, ConnId(1), "Leader", 10, 100);
    let member = online_player(&mut world, ConnId(2), "Member", 11, 101);
    world.player_party_invite(ConnId(1), leader, 11);
    world.player_party_join(ConnId(2), member, 10);
    let party = world.player_party_id(member).expect("joined");
    world.sessions.outgoing.clear();

    let (cid, old_conn) = world
        .player_try_takeover_for_login(PlayerGuid::new(11), "Member", 0, 0)
        .expect("takeover")
        .expect("living body");
    assert_eq!((cid, old_conn), (member, Some(ConnId(2))));
    assert_eq!(world.player_party_id(member), Some(party));
    assert_eq!(world.player_party_id(leader), Some(party));
    assert_eq!(
        world.player_get_party_mark(leader, member),
        crate::party::PartyShield::Leader as u8,
        "the full screen resend shows the party shields again"
    );
    assert!(!outgoing_contains(&world, b"has left the party"));
}

/// Owner and invited member in the owner's channel.
fn channel_with_member(world: &mut GameWorld) -> (CreatureId, CreatureId, u16) {
    let owner = online_player(world, ConnId(1), "Owner", 20, 100);
    let member = online_player(world, ConnId(2), "Member", 21, 101);
    world.open_own_channel_772(ConnId(1), owner);
    let id = world.own_channel_of(owner).expect("own channel");
    world.channel_invite_772(owner, "Member");
    world.player_open_channel(ConnId(2), member, id);
    assert!(world.chat.is_user_in_channel(id, member));
    (owner, member, id)
}

/// `~TPlayer` → `LeaveAllChannels` (`crplayer.c:1122`); the channel keeps its
/// moderator's character id, so `OpenChannel` hands it back (`operate.c:2295-2308`).
#[test]
fn relogged_owner_reopens_the_same_channel() {
    let mut world = minimal_world();
    let (owner, member, id) = channel_with_member(&mut world);

    world.remove_creature(owner);
    assert!(!world.chat.is_user_in_channel(id, owner));
    assert!(world.chat.is_user_in_channel(id, member), "member stays");

    let owner = online_player(&mut world, ConnId(3), "Owner", 20, 100);
    world.open_own_channel_772(ConnId(3), owner);
    assert_eq!(world.own_channel_of(owner), Some(id));
    assert_eq!(world.chat.private_channels.len(), 1);
    assert!(world.chat.is_user_in_channel(id, member));
}

/// `LeaveChannel` closes an own channel left with no subscriber (`operate.c:2474`).
#[test]
fn owner_alone_logging_out_closes_the_channel() {
    let mut world = minimal_world();
    let owner = online_player(&mut world, ConnId(1), "Owner", 20, 100);
    world.open_own_channel_772(ConnId(1), owner);
    assert!(world.own_channel_of(owner).is_some());

    world.remove_creature(owner);
    assert!(world.chat.private_channels.is_empty());
}

/// TakeOver leaves every channel the same way (`crplayer.c:1389`).
#[test]
fn takeover_leaves_channels_and_closes_an_empty_one() {
    let mut world = minimal_world();
    let (owner, _member, id) = channel_with_member(&mut world);

    world
        .player_try_takeover_for_login(PlayerGuid::new(20), "Owner", 0, 0)
        .expect("takeover");
    assert!(!world.chat.is_user_in_channel(id, owner));
    assert_eq!(
        world.own_channel_of(owner),
        Some(id),
        "member keeps it open"
    );

    world
        .player_try_takeover_for_login(PlayerGuid::new(21), "Member", 0, 0)
        .expect("takeover");
    assert!(world.chat.private_channels.is_empty(), "no subscriber left");
}
