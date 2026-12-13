//! Own move of a player standing past the client's ten-object field.

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::{ConnId, Position, ProtocolVersion};

use crate::game_world::GameWorld;
use crate::test_world::support;

/// Player at `origin` under ten monsters (stack index >= 10), stepping east to `dest`.
/// Returns the bytes its own connection was sent and the player's wire id.
fn deep_stack_step(version: ProtocolVersion, otclient: bool) -> (Vec<Vec<u8>>, u32) {
    let mut world: GameWorld = support::minimal_world();
    world.codec = tfs_rust_net::Codec::from_version(version).expect("codec");
    let origin = Position::new(100, 100, 7);
    let dest = Position::new(101, 100, 7);
    for pos in [origin, dest] {
        support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(2148));
    }
    let conn = ConnId(70);
    let mut player = support::test_player("Mover", origin);
    if otclient {
        player.otclient_v8 = 1;
    }
    let cid = support::insert_spectator_player(&mut world, conn, player);
    for _ in 0..10 {
        support::insert_monster(&mut world, "Rat", origin, 200);
    }
    // The player is the oldest creature on the field: below the ten monsters.
    if let Some(tile) = world.map.get_tile_mut(origin) {
        let creatures = tile.body_mut().creatures_mut();
        creatures.retain(|c| *c != cid);
        creatures.insert(0, cid);
    }
    let old_stack = world.creature_self_stack_at(cid, origin);
    assert!(old_stack >= 10, "setup: stack index {old_stack}");
    let wire_id = world.creatures.player(cid).expect("player").guid.get();

    world.move_creature_on_map(cid, origin, dest);
    world.emit_player_relocate_self_packets(cid, origin, dest, old_stack);
    let sent = world
        .sessions
        .outgoing
        .get(&conn)
        .map_or_else(Vec::new, |pkts| pkts.iter().map(|p| p.to_vec()).collect());
    (sent, wire_id)
}

/// `sending.cc:658-694` `SendMoveCreature`: the mover's own origin index >= 10 is not
/// visible, so the 7.72 client gets `SendAddField` (`0x6A`) at the destination before
/// `NotifyGo`'s row (`cract.cc:1496-1499`), never `0x6D` `0xFFFF` + id.
#[test]
fn own_step_from_deep_stack_772_is_add_field_then_row() {
    let (sent, _) = deep_stack_step(ProtocolVersion::V772, false);
    let bytes: Vec<u8> = sent.concat();
    let head = [0x6A, 101, 0, 100, 0, 7];
    assert!(bytes.starts_with(&head), "{bytes:02x?}");
    assert!(
        !sent.iter().any(|p| p.first() == Some(&0x6D)),
        "7.72 client must not get 0x6D: {sent:02x?}"
    );
    assert!(
        bytes.contains(&0x66),
        "east row after the add: {bytes:02x?}"
    );
}

/// The 8.0 client's `0x6D` is always position + stack index, so a by-id move would be
/// read as x = 65535 and misalign the stream. 8.0 sends only `sendMapDescription(newPos)`
/// (`reference/800src/protocolgame.cpp:2019-2020`): one `0x64` at the destination, no
/// `0x6C`/`0x6D`.
#[test]
fn own_step_from_deep_stack_800_is_one_full_map_description() {
    let (sent, _) = deep_stack_step(ProtocolVersion::V800, false);
    assert_eq!(sent.len(), 1, "{sent:02x?}");
    assert!(
        sent[0].starts_with(&[0x64, 101, 0, 100, 0, 7]),
        "{:02x?}",
        &sent[0][..sent[0].len().min(16)]
    );
}

/// OTClient keeps the `0x6D` `0xFFFF` + id form.
#[test]
fn own_step_from_deep_stack_otclient_keeps_by_id_move() {
    let (sent, wire_id) = deep_stack_step(ProtocolVersion::V772, true);
    let mut ffff = vec![0x6D, 0xFF, 0xFF];
    ffff.extend_from_slice(&wire_id.to_le_bytes());
    assert!(
        sent.iter().any(|p| p.starts_with(&ffff)),
        "OTClient keeps 0x6D 0xFFFF + id: {sent:02x?}"
    );
}
