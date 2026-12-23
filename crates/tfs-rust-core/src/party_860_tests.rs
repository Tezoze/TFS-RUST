//! 8.1 shared experience, 8.4 party channel and loot, 8.60 shields.

use super::*;
use tfs_rust_common::{ConnId, ItemTypeId, Position, ProtocolVersion};

use crate::chat::{CHANNEL_PARTY, ChatChannel};
use crate::formulas::SharedExpRules;
use crate::test_support::{
    ensure_walkable_tile, insert_monster, insert_player, minimal_world, test_player,
};

/// Alice leads, Bob joins; 8.60 codec and shared-experience rules.
fn party_860() -> (GameWorld, CreatureId, CreatureId) {
    let mut world = minimal_world();
    world.codec = tfs_rust_net::Codec::from_version(ProtocolVersion::V860).expect("860");
    world.mechanics.profile.shared_exp = SharedExpRules::for_version(860);
    world.clock.round_nr = 1000;
    let pos_a = Position::new(100, 100, 7);
    let pos_b = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, pos_a, ItemTypeId(100));
    ensure_walkable_tile(&mut world.map, pos_b, ItemTypeId(100));
    let mut pa = test_player("Alice", pos_a);
    pa.guid = tfs_rust_common::PlayerGuid::new(10);
    pa.level = 30;
    let mut pb = test_player("Bob", pos_b);
    pb.guid = tfs_rust_common::PlayerGuid::new(11);
    pb.level = 20;
    let a = insert_player(&mut world, pa);
    let b = insert_player(&mut world, pb);
    world.register_conn_mapping(ConnId(1), a);
    world.register_conn_mapping(ConnId(2), b);
    world.player_party_invite(ConnId(1), a, 11);
    world.player_party_join(ConnId(2), b, 10);
    (world, a, b)
}

fn party_of(world: &GameWorld, cid: CreatureId) -> u32 {
    world.player_party_id(cid).expect("in party")
}

fn set_active(world: &mut GameWorld, cids: &[CreatureId]) {
    let round_nr = world.clock.round_nr;
    for &cid in cids {
        if let Some(p) = world.creatures.player_mut(cid) {
            p.social.party_activity_round = round_nr;
        }
    }
}

fn sent(world: &GameWorld, conn: ConnId) -> Vec<Vec<u8>> {
    world
        .sessions
        .outgoing
        .get(&conn)
        .map_or_default(|v| v.iter().map(|p| p.to_vec()).collect())
}

#[test]
fn the_leader_turns_sharing_on_and_it_needs_every_condition() {
    let (mut world, a, b) = party_860();
    let id = party_of(&world, a);
    assert!(!world.parties[&id].shared_experience_enabled);
    world.player_party_share_experience(a, true);
    assert!(world.parties[&id].shared_experience_enabled);
    // Nobody has hunted yet.
    assert!(!world.party_shares_experience(id));
    set_active(&mut world, &[a, b]);
    assert!(world.party_shares_experience(id));
    // 2 minutes without attacking or healing.
    world.clock.round_nr += 121;
    assert!(!world.party_shares_experience(id));
    set_active(&mut world, &[a, b]);
    // Level 19 is below 2/3 of 30.
    world.creatures.player_mut(b).unwrap().level = 19;
    assert!(!world.party_shares_experience(id));
    assert!(world.party_member_may_share(id, a));
    world.creatures.player_mut(b).unwrap().level = 20;
    // 31 squares from the leader, or two floors away.
    world.creatures.player_mut(b).unwrap().base.position = Position::new(131, 100, 7);
    assert!(!world.party_shares_experience(id));
    world.creatures.player_mut(b).unwrap().base.position = Position::new(130, 100, 6);
    assert!(world.party_shares_experience(id));
    world.creatures.player_mut(b).unwrap().base.position = Position::new(130, 100, 5);
    assert!(!world.party_shares_experience(id));
}

#[test]
fn attacking_a_monster_or_healing_a_member_is_activity() {
    let (mut world, a, b) = party_860();
    let rat = insert_monster(&mut world, "Rat", Position::new(102, 100, 7), 200);
    world.note_party_activity(Some(a), rat, false);
    assert_eq!(
        world
            .creatures
            .player(a)
            .unwrap()
            .social
            .party_activity_round,
        1000
    );
    // Healing yourself does not count; healing a member does.
    world.note_party_activity(Some(b), b, true);
    assert_eq!(
        world
            .creatures
            .player(b)
            .unwrap()
            .social
            .party_activity_round,
        0
    );
    world.note_party_activity(Some(b), a, true);
    assert_eq!(
        world
            .creatures
            .player(b)
            .unwrap()
            .social
            .party_activity_round,
        1000
    );
}

#[test]
fn pooled_experience_is_split_evenly_rounded_up_with_the_bonus() {
    let (mut world, a, b) = party_860();
    world.player_party_share_experience(a, true);
    set_active(&mut world, &[a, b]);
    // Only Alice hit the creature; 101 * 105% / 2 = 53.025 -> 54 each.
    let got = crate::death::pool_shared_experience(&mut world, vec![(a, 101)], 101);
    assert_eq!(got, vec![(a, 54), (b, 54)]);
    // "more than 20": a 20-experience creature gets no bonus; 21 / 2 -> 11.
    let got = crate::death::pool_shared_experience(&mut world, vec![(a, 21)], 20);
    assert_eq!(got, vec![(a, 11), (b, 11)]);
    // Inactive: everyone keeps their own share.
    world.clock.round_nr += 200;
    let got = crate::death::pool_shared_experience(&mut world, vec![(a, 101)], 101);
    assert_eq!(got, vec![(a, 101)]);
}

#[test]
fn shields_show_the_shared_experience_state_on_860_only() {
    let (mut world, a, b) = party_860();
    assert_eq!(world.player_get_party_mark(a, b), PartyShield::Leader as u8);
    world.player_party_share_experience(a, true);
    set_active(&mut world, &[a, b]);
    assert_eq!(
        world.player_get_party_mark(a, b),
        PartyShield::LeaderShared as u8
    );
    assert_eq!(
        world.player_get_party_mark(b, a),
        PartyShield::MemberShared as u8
    );
    // Bob is out of range: his shield blinks, Alice's shows the cross.
    world.creatures.player_mut(b).unwrap().base.position = Position::new(140, 100, 7);
    assert_eq!(
        world.player_get_party_mark(b, a),
        PartyShield::MemberNoSharedBlink as u8
    );
    assert_eq!(
        world.player_get_party_mark(a, b),
        PartyShield::LeaderNoShared as u8
    );
    // The 8.0 client has no such shields.
    world.codec = tfs_rust_net::Codec::from_version(ProtocolVersion::V800).expect("800");
    assert_eq!(world.player_get_party_mark(a, b), PartyShield::Leader as u8);
}

#[test]
fn a_change_of_state_resends_the_shields() {
    let (mut world, a, b) = party_860();
    world.player_party_share_experience(a, true);
    // Bob's client knows Alice.
    let wire_a = crate::login_out::creature_wire_id(a, world.creatures.get(a).unwrap());
    world
        .sessions
        .known_creatures
        .entry(ConnId(2))
        .or_insert_with(|| tfs_rust_net::creature_known::KnownCreatureTable::with_limit(250))
        .insert(wire_a);
    world.sessions.outgoing.clear();
    world.tick_party_shared_exp();
    assert!(sent(&world, ConnId(1)).is_empty(), "state unchanged");
    set_active(&mut world, &[a, b]);
    world.tick_party_shared_exp();
    let shield = |s: &[Vec<u8>]| {
        s.iter()
            .any(|p| p.first() == Some(&0x91) && p.last() == Some(&6))
    };
    assert!(
        shield(&sent(&world, ConnId(2))),
        "Bob sees the yellow shared shield"
    );
}

#[test]
fn party_channel_reaches_only_the_party_and_closes_on_leave() {
    let (mut world, a, b) = party_860();
    world
        .chat
        .add_normal_channel(ChatChannel::new(CHANNEL_PARTY, "Party".into()));
    let pos_c = Position::new(102, 100, 7);
    ensure_walkable_tile(&mut world.map, pos_c, ItemTypeId(100));
    let mut pc = test_player("Carol", pos_c);
    pc.guid = tfs_rust_common::PlayerGuid::new(12);
    let c = insert_player(&mut world, pc);
    world.register_conn_mapping(ConnId(3), c);
    for cid in [a, b, c] {
        world.chat.add_user_to_channel(CHANNEL_PARTY, cid);
    }
    world.sessions.outgoing.clear();
    world.player_talk_to_channel(a, 5, CHANNEL_PARTY, "hello");
    let has_text = |s: &[Vec<u8>]| s.iter().any(|p| p.windows(5).any(|w| w == b"hello"));
    assert!(has_text(&sent(&world, ConnId(2))));
    assert!(
        !has_text(&sent(&world, ConnId(3))),
        "Carol is not in the party"
    );

    world.sessions.outgoing.clear();
    world.player_party_leave(b, false);
    assert!(!world.chat.is_user_in_channel(CHANNEL_PARTY, b));
    assert!(
        sent(&world, ConnId(2))
            .iter()
            .any(|p| p.as_slice() == [0xB3, CHANNEL_PARTY as u8, 0])
    );
}

#[test]
fn loot_message_goes_to_the_whole_party() {
    let (mut world, a, _b) = party_860();
    world.mechanics.profile.loot_message = true;
    let rat = insert_monster(&mut world, "Rat", Position::new(102, 100, 7), 200);
    let round_nr = world.clock.round_nr;
    world
        .creatures
        .monster_mut(rat)
        .unwrap()
        .base
        .damage_map
        .add(a, 10, round_nr);
    let owner = world.loot_message_owner(rat).expect("owner");
    assert_eq!(owner, a);
    let corpse = world
        .items
        .insert(crate::item::Item::new(ItemTypeId(3058), 1));
    world.sessions.outgoing.clear();
    world.send_loot_message(rat, owner, corpse);
    let text = b"Loot of rat: nothing";
    for conn in [ConnId(1), ConnId(2)] {
        assert!(
            sent(&world, conn)
                .iter()
                .any(|p| p.windows(text.len()).any(|w| w == text))
        );
    }
    // Off before 8.4.
    world.mechanics.profile.loot_message = false;
    assert!(world.loot_message_owner(rat).is_none());
}

#[test]
fn a_kill_shares_the_experience_with_the_whole_party() {
    let (mut world, a, b) = party_860();
    world.player_party_share_experience(a, true);
    set_active(&mut world, &[a, b]);
    let rat = insert_monster(&mut world, "Rat", Position::new(102, 100, 7), 200);
    let round_nr = world.clock.round_nr;
    {
        let m = world.creatures.monster_mut(rat).unwrap();
        m.experience = 101;
        m.base.damage_map.add(a, 10, round_nr);
    }
    let exp_before = |w: &GameWorld, c| w.creatures.player(c).unwrap().experience;
    let (a0, b0) = (exp_before(&world, a), exp_before(&world, b));
    let (_, grants) = crate::death::handle_creature_death(
        &mut world,
        rat,
        0,
        None,
        crate::formulas::StepSpeedModel::LinearGo,
        false,
        0,
        tfs_rust_common::enums::WorldType::Pvp,
        round_nr,
        false,
        true,
        None,
    );
    assert_eq!(exp_before(&world, a) - a0, 54);
    assert_eq!(exp_before(&world, b) - b0, 54);
    assert_eq!(grants.iter().filter(|g| g.amount == 54).count(), 2);
}
