use tfs_rust_common::protocol_constants::{client_viewport_height, client_viewport_width};
use tfs_rust_common::{Position, ProtocolVersion};

use super::*;
use crate::NetworkMessage;
use crate::codec::Codec;
use crate::creature_encode::AddCreatureWire;
use crate::creature_known::KnownCreatureTable;
use crate::map_description::{
    ItemStack, TileContent, send_map_description_packet, write_map_description_body,
};

fn codec_772() -> Codec {
    Codec::from_version(ProtocolVersion::V772).expect("772 codec")
}

fn empty_tile(_: i32, _: i32, _: i32) -> Option<TileContent> {
    None
}

#[test]
fn skip_empty_full_map_then_magic_effect_byte() {
    let player = Position::new(32369, 32241, 7);
    let mut known = KnownCreatureTable::default();
    let mut get_tile = empty_tile;
    let mut can_see = |_id: u32| true;
    let msg = send_map_description_packet(
        &codec_772(),
        player,
        player,
        &mut get_tile,
        &mut known,
        &mut can_see,
        false,
    );
    let mut payload = msg.into_bytes();
    payload.push(0x83);
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&2u16.to_le_bytes());
    payload.push(7);
    payload.push(11);

    assert_eq!(payload[0], 0x64);
    let mut i = 1usize;
    i += 5; // position
    assert!(skip_772_map_description_body(
        &payload,
        &mut i,
        7,
        client_viewport_width(),
        client_viewport_height(),
        |_| false,
    ));
    assert_eq!(payload[i], 0x83);
    assert_eq!(i, payload.len() - 7);
}

#[test]
fn skip_empty_north_strip() {
    let mut msg = NetworkMessage::new();
    let mut known = KnownCreatureTable::default();
    let mut get_tile = empty_tile;
    let mut can_see = |_id: u32| true;
    write_map_description_body(
        &codec_772(),
        &mut msg,
        100,
        200,
        7,
        client_viewport_width(),
        1,
        &mut get_tile,
        &mut known,
        &mut can_see,
        false,
    );
    let body = msg.into_bytes();
    let mut i = 0usize;
    assert!(skip_772_map_description_body(
        &body,
        &mut i,
        7,
        client_viewport_width(),
        1,
        |_| false,
    ));
    assert_eq!(i, body.len());
}

#[test]
fn skip_ground_tile_without_extra_byte() {
    let center = Position::new(100, 200, 7);
    let mut known = KnownCreatureTable::default();
    let mut get_tile = |x: i32, y: i32, z: i32| -> Option<TileContent> {
        if x == i32::from(center.x) && y == i32::from(center.y) && z == i32::from(center.z) {
            Some(TileContent {
                ground: Some(ItemStack {
                    client_id: 0x0673,
                    count: 1,
                    stackable: false,
                    is_splash_or_fluid: false,
                    is_animation: false,
                }),
                ..TileContent::default()
            })
        } else {
            None
        }
    };
    let mut can_see = |_id: u32| true;
    let msg = send_map_description_packet(
        &codec_772(),
        center,
        center,
        &mut get_tile,
        &mut known,
        &mut can_see,
        false,
    );
    let bytes = msg.into_bytes();
    let mut i = 6usize; // opcode + pos
    assert!(skip_772_map_description_body(
        &bytes,
        &mut i,
        7,
        client_viewport_width(),
        client_viewport_height(),
        |_| false,
    ));
    assert_eq!(i, bytes.len());
}

#[test]
fn skip_stackable_needs_extra_byte() {
    let center = Position::new(100, 200, 7);
    let gold = 3031u16;
    let mut known = KnownCreatureTable::default();
    let mut get_tile = |x: i32, y: i32, z: i32| -> Option<TileContent> {
        if x == i32::from(center.x) && y == i32::from(center.y) && z == i32::from(center.z) {
            Some(TileContent {
                ground: Some(ItemStack {
                    client_id: gold,
                    count: 5,
                    stackable: true,
                    is_splash_or_fluid: false,
                    is_animation: false,
                }),
                ..TileContent::default()
            })
        } else {
            None
        }
    };
    let mut can_see = |_id: u32| true;
    let msg = send_map_description_packet(
        &codec_772(),
        center,
        center,
        &mut get_tile,
        &mut known,
        &mut can_see,
        false,
    );
    let bytes = msg.into_bytes();
    let mut i = 6usize;
    assert!(
        !skip_772_map_description_body(
            &bytes,
            &mut i,
            7,
            client_viewport_width(),
            client_viewport_height(),
            |_| false,
        ),
        "stackable extra byte must not be treated as skip/item"
    );
    i = 6;
    assert!(skip_772_map_description_body(
        &bytes,
        &mut i,
        7,
        client_viewport_width(),
        client_viewport_height(),
        |id| id == gold,
    ));
    assert_eq!(i, bytes.len());
}

fn grass() -> ItemStack {
    ItemStack {
        client_id: 0x0673,
        count: 1,
        stackable: false,
        is_splash_or_fluid: false,
        is_animation: false,
    }
}

#[test]
fn skip_south_row_with_ground_and_uptodate_creature() {
    let gold = 3031u16;
    let mut msg = NetworkMessage::new();
    let mut known = KnownCreatureTable::default();
    known.insert(42);
    let mut get_tile = |x: i32, y: i32, z: i32| -> Option<TileContent> {
        if z != 7 || y != 200 {
            return None;
        }
        if x == 100 {
            Some(TileContent {
                ground: Some(grass()),
                creatures: vec![AddCreatureWire {
                    id: 42,
                    known: true,
                    uptodate: true,
                    ..Default::default()
                }],
                ..TileContent::default()
            })
        } else if x == 101 {
            Some(TileContent {
                ground: Some(ItemStack {
                    client_id: gold,
                    count: 5,
                    stackable: true,
                    is_splash_or_fluid: false,
                    is_animation: false,
                }),
                ..TileContent::default()
            })
        } else if x == 102 {
            Some(TileContent {
                ground: Some(grass()),
                creatures: vec![AddCreatureWire {
                    id: 99,
                    known: false,
                    uptodate: false,
                    name: "Cyclops".into(),
                    ..Default::default()
                }],
                ..TileContent::default()
            })
        } else {
            None
        }
    };
    let mut can_see = |_id: u32| true;
    write_map_description_body(
        &codec_772(),
        &mut msg,
        100,
        200,
        7,
        client_viewport_width(),
        1,
        &mut get_tile,
        &mut known,
        &mut can_see,
        false,
    );
    let body = msg.into_bytes();
    let mut i = 0usize;
    assert!(
        skip_772_map_description_body(&body, &mut i, 7, client_viewport_width(), 1, |id| id
            == gold,),
        "south row with 0x63/0x61/stackable must skip to end"
    );
    assert_eq!(i, body.len());
}

#[test]
fn skip_south_row_ten_item_tile() {
    let mut items = vec![grass()];
    for k in 0..9 {
        items.push(ItemStack {
            client_id: 0x0100 + k,
            count: 1,
            stackable: false,
            is_splash_or_fluid: false,
            is_animation: false,
        });
    }
    let mut msg = NetworkMessage::new();
    let mut known = KnownCreatureTable::default();
    let mut get_tile = |x: i32, y: i32, z: i32| -> Option<TileContent> {
        if x == 100 && y == 200 && z == 7 {
            Some(TileContent {
                ground: items.first().cloned(),
                top_items: items[1..].to_vec(),
                ..TileContent::default()
            })
        } else {
            None
        }
    };
    let mut can_see = |_id: u32| true;
    write_map_description_body(
        &codec_772(),
        &mut msg,
        100,
        200,
        7,
        client_viewport_width(),
        1,
        &mut get_tile,
        &mut known,
        &mut can_see,
        false,
    );
    let body = msg.into_bytes();
    let mut i = 0usize;
    assert!(skip_772_map_description_body(
        &body,
        &mut i,
        7,
        client_viewport_width(),
        1,
        |_| false,
    ));
    assert_eq!(i, body.len());
}

#[test]
fn skip_ten_things_then_next_tile_without_ff00() {
    // `SendMapPoint` 10 objects, no terminator; next tile starts at `0x2411`
    // (client id luxurious couch — the residual peek `11241200ff`).
    let mut buf = Vec::new();
    for k in 0..10u16 {
        buf.extend_from_slice(&(0x0100 + k).to_le_bytes());
    }
    buf.extend_from_slice(&0x2411u16.to_le_bytes());
    buf.extend_from_slice(&0x0012u16.to_le_bytes());
    buf.extend_from_slice(&0xFF00u16.to_le_bytes());

    let mut i = 0usize;
    assert_eq!(
        skip_772_tile_description(&buf, &mut i, |_| false),
        Some(0),
        "10 things must end the tile without requiring 0xFF00"
    );
    assert_eq!(skip_772_tile_description(&buf, &mut i, |_| false), Some(0));
    assert_eq!(i, buf.len());
}

#[test]
fn skip_last_tile_ten_things_leaves_orphan_ff() {
    // 8 floors × 1×1: 7 empty tiles (`[6, 0xFF]`), then a 10-thing last cell
    // with no terminator, then leftover `0xFF` then `0x83`. Peek `[0xFF, 0x83]`
    // is `0x83FF < 0xFF00`, so the 10-thing cap leaves the cursor on `0xFF`.
    // Do not eat it here — a live 0xBE at z=8 leftover `ff980100ff…` is more
    // skip-stream, not a skip high byte (`20260919T221503Z`).
    let mut buf = Vec::new();
    buf.extend_from_slice(&0xFF06u16.to_le_bytes());
    for k in 0..10u16 {
        buf.extend_from_slice(&(0x0100 + k).to_le_bytes());
    }
    buf.push(0xFF);
    buf.push(0x83);

    let mut i = 0usize;
    assert!(skip_772_map_description_body(&buf, &mut i, 7, 1, 1, |_| {
        false
    },));
    assert_eq!(buf[i], 0xFF);
    assert_eq!(buf[i + 1], 0x83);
}

#[test]
fn skip_empty_map_does_not_eat_following_ff() {
    // Blanket leftover-`0xFF` eat after a terminated/empty stream stole the next
    // `0x65`/`0xBF` body (`20260919T214742Z`). Last tile here is a skip pair, not
    // an unterminated 10-thing — leave `0xFF` for inbound.
    let player = Position::new(32369, 32241, 7);
    let mut known = KnownCreatureTable::default();
    let mut get_tile = empty_tile;
    let mut can_see = |_id: u32| true;
    let msg = send_map_description_packet(
        &codec_772(),
        player,
        player,
        &mut get_tile,
        &mut known,
        &mut can_see,
        false,
    );
    let mut payload = msg.into_bytes();
    payload.push(0xFF);
    payload.push(0x65);

    assert_eq!(payload[0], 0x64);
    let mut i = 1usize;
    i += 5; // position
    assert!(skip_772_map_description_body(
        &payload,
        &mut i,
        7,
        client_viewport_width(),
        client_viewport_height(),
        |_| false,
    ));
    assert_eq!(payload[i], 0xFF);
    assert_eq!(payload[i + 1], 0x65);
}
