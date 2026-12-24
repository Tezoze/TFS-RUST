//! Byte-level tests of the 8.60 wire against the real CipSoft 8.60 client.
//!
//! Every expected byte vector is built from the client's own readers and writers
//! (`docs/860/CLIENT_860_RECV.md`, `docs/860/CLIENT_860_SEND.md`, `docs/860/WIRE_860.md`;
//! client function addresses in the comments), never from TFS or OTClient. Each server
//! packet is also fed to [`client::Reader`], which consumes it the way the client does and
//! fails where the client would throw, assert or leave bytes unread.

#[path = "wire_860/client.rs"]
mod client;

use client::{BACKPACK, Bytes, GOLD, GROUND, LETTER, POOL, VIAL, read_all, read_one};
use tfs_rust_common::game_packet::GamePacket;
use tfs_rust_common::{Position, ProtocolCaps, ProtocolVersion};
use tfs_rust_net::codec::wire::{
    AnimatedTextWire, ChannelMessageWire, ChannelOpenWire, ChannelsDialogWire, ContainerOpenWire,
    CreatePrivateChannelWire, CreatureHealthWire, CreatureSayWire, CreatureSpeedWire,
    CreatureSquareWire, DistanceShootWire, MagicEffectWire, PrivateMessageWire, TextWindowWire,
    ToChannelWire,
};
use tfs_rust_net::creature_encode::{AddCreatureWire, OutfitWire};
use tfs_rust_net::creature_known::KnownCreatureTable;
use tfs_rust_net::map_description::{ItemStack, TileContent, send_map_description_packet};
use tfs_rust_net::outgoing_extra::{
    ShopItemWire, send_add_marker, send_channels_dialog_full, send_close_private, send_close_shop,
    send_creature_shield, send_creature_skull, send_creature_walkthrough, send_death_dialog_800,
    send_edit_list, send_house_window, send_icons, send_inventory_slot_empty,
    send_open_private_channel, send_outfit_window_800, send_outfit_window_860, send_quest_line,
    send_quest_log, send_report_answer, send_sale_item_list, send_shop, send_text_message_simple,
    send_tutorial, send_world_light,
};
use tfs_rust_net::talk_modes::{TALK_FROM_NPC, to_840_in_place};
use tfs_rust_net::{
    Codec, ItemTemplateArgs, NetworkMessage, PlayerSkillsWire, PlayerStatsWire, adler,
    frame_coalesce, game_parse, xtea_tfs,
};

fn codec() -> Codec {
    Codec::from_version(ProtocolVersion::V860).unwrap()
}

fn caps() -> ProtocolCaps {
    ProtocolVersion::V860.caps()
}

/// What leaves the server for one logical packet: the frame encoder renumbers talk modes
/// and message classes for 8.40+ (`frame_coalesce`), so tests compare after that step.
fn wire(m: NetworkMessage) -> Vec<u8> {
    let mut b = m.into_bytes();
    to_840_in_place(&mut b);
    b
}

/// Exact bytes, then the client reader consumes all of them.
fn check(m: NetworkMessage, expected: Vec<u8>) {
    let b = wire(m);
    assert_eq!(b, expected);
    read_one(&b);
}

fn item(id: u16) -> ItemTemplateArgs {
    ItemTemplateArgs {
        client_id: id,
        count: 1,
        stackable: false,
        is_splash_or_fluid: false,
        is_animation: false,
        with_description: false,
    }
}

fn stack(id: u16, count: u8) -> ItemTemplateArgs {
    ItemTemplateArgs {
        count,
        stackable: true,
        ..item(id)
    }
}

fn fluid(id: u16, fluid: u8) -> ItemTemplateArgs {
    ItemTemplateArgs {
        count: fluid,
        is_splash_or_fluid: true,
        ..item(id)
    }
}

fn rat(known: bool) -> AddCreatureWire {
    AddCreatureWire {
        id: 0x4000_0001,
        remove_known: 0x4000_0009,
        known,
        uptodate: known,
        name: "Rat".into(),
        health_percent: 100,
        direction: 2,
        outfit: OutfitWire {
            look_type: 21,
            ..OutfitWire::default()
        },
        light_level: 0,
        light_color: 0,
        step_speed: 220,
        skull: 0,
        party_shield: 0,
        guild_emblem: 0,
        walkthrough_blocked: 1,
        ..AddCreatureWire::default()
    }
}

fn knight() -> AddCreatureWire {
    AddCreatureWire {
        id: 0x1000_0001,
        remove_known: 0,
        known: false,
        uptodate: false,
        name: "Bob".into(),
        health_percent: 100,
        direction: 2,
        outfit: OutfitWire {
            look_type: 131,
            look_head: 78,
            look_body: 69,
            look_legs: 58,
            look_feet: 76,
            look_addons: 3,
            ..OutfitWire::default()
        },
        light_level: 6,
        light_color: 215,
        step_speed: 220,
        skull: 4,
        party_shield: 7,
        guild_emblem: 1,
        walkthrough_blocked: 1,
        ..AddCreatureWire::default()
    }
}

fn stats() -> PlayerStatsWire {
    PlayerStatsWire {
        health: 185,
        max_health: 185,
        free_capacity: 47_050,
        total_capacity: 47_050,
        experience: 4_200,
        level: 8,
        level_percent: 0,
        mana: 35,
        max_mana: 35,
        magic_level: 1,
        base_magic_level: 1,
        magic_level_percent: 30,
        soul: 100,
        stamina_minutes: 2_520,
        base_speed_half: 0,
        regeneration_ticks_sec: 0,
        offline_training_time: 0,
    }
}

// ---------------------------------------------------------------------------------------
// Framing and login
// ---------------------------------------------------------------------------------------

/// Adler-32 the client computes in 0x55a1d0 (mod 0xFFF1, 0x15B0-byte blocks): the
/// reference value for "Wikipedia" is 0x11E60398.
#[test]
fn adler32_is_the_client_checksum() {
    assert_eq!(adler::adler_checksum(b"Wikipedia"), 0x11E6_0398);
    let long = vec![0xFFu8; 0x15B0 * 3 + 7];
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &long {
        a = (a + u32::from(x)) % 0xFFF1;
        b = (b + a) % 0xFFF1;
    }
    assert_eq!(adler::adler_checksum(&long), (b << 16) | a);
}

/// Plain XTEA as the client's 0x5557d0 / 0x5557f0 (32 cycles, delta 0x9E3779B9).
fn xtea_encrypt_client(data: &mut [u8], key: [u32; 4]) {
    for block in data.as_chunks_mut::<8>().0 {
        let mut v0 = u32::from_le_bytes(block[0..4].try_into().unwrap());
        let mut v1 = u32::from_le_bytes(block[4..8].try_into().unwrap());
        let mut sum = 0u32;
        for _ in 0..32 {
            v0 = v0.wrapping_add(
                (((v1 << 4) ^ (v1 >> 5)).wrapping_add(v1))
                    ^ sum.wrapping_add(key[(sum & 3) as usize]),
            );
            sum = sum.wrapping_add(0x9E37_79B9);
            v1 = v1.wrapping_add(
                (((v0 << 4) ^ (v0 >> 5)).wrapping_add(v0))
                    ^ sum.wrapping_add(key[((sum >> 11) & 3) as usize]),
            );
        }
        block[0..4].copy_from_slice(&v0.to_le_bytes());
        block[4..8].copy_from_slice(&v1.to_le_bytes());
    }
}

fn xtea_decrypt_client(data: &mut [u8], key: [u32; 4]) {
    for block in data.as_chunks_mut::<8>().0 {
        let mut v0 = u32::from_le_bytes(block[0..4].try_into().unwrap());
        let mut v1 = u32::from_le_bytes(block[4..8].try_into().unwrap());
        let mut sum = 0x9E37_79B9u32.wrapping_mul(32);
        for _ in 0..32 {
            v1 = v1.wrapping_sub(
                (((v0 << 4) ^ (v0 >> 5)).wrapping_add(v0))
                    ^ sum.wrapping_add(key[((sum >> 11) & 3) as usize]),
            );
            sum = sum.wrapping_sub(0x9E37_79B9);
            v0 = v0.wrapping_sub(
                (((v1 << 4) ^ (v1 >> 5)).wrapping_add(v1))
                    ^ sum.wrapping_add(key[(sum & 3) as usize]),
            );
        }
        block[0..4].copy_from_slice(&v0.to_le_bytes());
        block[4..8].copy_from_slice(&v1.to_le_bytes());
    }
}

/// The client's receive validator 0x4f9270 and read loop 0x4fb96e, applied to one frame:
/// outer length >= 12 and <= 16392, `(len - 4) % 8 == 0`, adler32 over the rest, then XTEA,
/// then the inner `u16` length. Returns the packet bytes.
fn client_open_frame(frame: &[u8], key: [u32; 4]) -> Vec<u8> {
    let outer = usize::from(u16::from_le_bytes([frame[0], frame[1]]));
    assert_eq!(frame.len(), 2 + outer);
    assert!(outer >= 12, "error 0x18d: frame too small");
    assert!(
        outer <= 16_392,
        "error 0x399: frame larger than the receive buffer"
    );
    assert_eq!((outer - 4) % 8, 0, "error 0x18e");
    let sum = u32::from_le_bytes(frame[2..6].try_into().unwrap());
    assert_eq!(
        sum,
        adler::adler_checksum(&frame[6..]),
        "checksum is not correct"
    );
    let mut plain = frame[6..].to_vec();
    xtea_decrypt_client(&mut plain, key);
    let inner = usize::from(u16::from_le_bytes([plain[0], plain[1]]));
    assert!(2 + inner <= plain.len());
    plain[2..2 + inner].to_vec()
}

/// Server → client frame: `u16 outer; u32 adler(rest); XTEA(u16 inner; packets; pad)`.
#[test]
fn server_frame_has_adler_and_inner_length() {
    let key = [0x0102_0304, 0x0506_0708, 0x090A_0B0C, 0x0D0E_0F10];
    let keys = xtea_tfs::expand_key(&key);
    let packets = vec![vec![0x1Eu8], vec![0xB4, 22, 2, 0, b'h', b'i']];
    let mut out = Vec::new();
    frame_coalesce::encode_coalesced_frames(&packets, &keys, &caps(), &mut out);
    // 7 bytes of packets + 2 inner length = 9 → 16 bytes of XTEA; + 4 adler = 20.
    assert_eq!(&out[..2], &20u16.to_le_bytes());
    let body = client_open_frame(&out, key);
    // 7.72 class 22 (info) is 25 on the 8.60 client (`TALK_INFO_MESSAGE`).
    assert_eq!(body, vec![0x1E, 0xB4, 25, 2, 0, b'h', b'i']);
    assert_eq!(read_all(&body), vec![0x1E, 0xB4]);
}

/// A beat too large for one frame is split so every frame fits the 16394-byte client
/// receive buffer (0x4fb910), and each opens on its own.
#[test]
fn server_frames_fit_the_client_receive_buffer() {
    let key = [9, 8, 7, 6];
    let keys = xtea_tfs::expand_key(&key);
    let packets: Vec<Vec<u8>> = (0..300)
        .map(|_| send_world_light(250, 215, false).into_bytes())
        .chain(
            (0..2000).map(|i| send_text_message_simple(22, &format!("line {i:05}")).into_bytes()),
        )
        .collect();
    let mut out = Vec::new();
    frame_coalesce::encode_coalesced_frames(&packets, &keys, &caps(), &mut out);
    let mut at = 0;
    let mut ops = 0;
    while at < out.len() {
        let outer = usize::from(u16::from_le_bytes([out[at], out[at + 1]]));
        let body = client_open_frame(&out[at..at + 2 + outer], key);
        ops += read_all(&body).len();
        at += 2 + outer;
    }
    assert_eq!(ops, packets.len());
}

/// Client → server frame from the client's sender 0x4f8e40: `u16 outer; u32 adler;
/// XTEA(u16 inner; opcode; payload; random pad)`. The pad is random (0x541870), not 0x33.
#[test]
fn client_frame_with_random_padding_decrypts() {
    let key = [0x1111_1111, 0x2222_2222, 0x3333_3333, 0x4444_4444];
    // 0xA1 attack: u32 id; u32 sequence (0x408f20).
    let payload = Bytes::op(0xA1).u32(0x4000_0001).u32(7).done();
    let mut plain = Bytes::default()
        .u16(payload.len() as u16)
        .raw(&payload)
        .done();
    let mut pad = 0x5Au8;
    while plain.len() % 8 != 0 {
        plain.push(pad);
        pad = pad.wrapping_mul(31).wrapping_add(7);
    }
    xtea_encrypt_client(&mut plain, key);
    let mut body = adler::adler_checksum(&plain).to_le_bytes().to_vec();
    body.extend_from_slice(&plain);
    let keys = xtea_tfs::expand_key(&key);
    let opened = tfs_rust_net::protocol_game::decrypt_xtea_game_body(&mut body, &keys, &caps())
        .expect("server opens a client frame")
        .to_vec();
    assert_eq!(opened, payload);
}

/// `0x1F` challenge (0x40dca0: `u32 timestamp; u8 random`). The client is in state 6 and
/// does not decrypt it (0x4f9270), but still checks length and adler.
#[tokio::test]
async fn challenge_frame_is_plain_with_adler() {
    let mut out: Vec<u8> = Vec::new();
    let ch = tfs_rust_net::game_challenge::send_game_challenge(&mut out, &caps())
        .await
        .unwrap()
        .expect("8.60 sends a challenge");
    let inner = Bytes::default()
        .u16(6)
        .u8(0x1F)
        .u32(ch.timestamp)
        .u8(ch.random)
        .done();
    let expected = Bytes::default()
        .u16(12)
        .u32(adler::adler_checksum(&inner))
        .raw(&inner)
        .done();
    assert_eq!(out, expected);
    let outer = usize::from(u16::from_le_bytes([out[0], out[1]]));
    assert!(outer >= 12 && (outer - 4) % 8 == 0);
    assert_eq!(read_one(&out[8..]), 0x1F);
}

fn key_pem() -> rsa::PrivateKey {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../key.pem");
    let pem = std::fs::read_to_string(path).expect("read key.pem");
    tfs_rust_net::rsa::private_key_from_pkcs1_pem(&pem).expect("key.pem")
}

fn rsa_block(plain: &[u8], key: &rsa::PrivateKey) -> [u8; 128] {
    // The client pre-fills the 128 bytes with random bytes (0x541870) and writes from 0.
    let mut block = [0u8; 128];
    for (i, b) in block.iter_mut().enumerate() {
        *b = (i as u8).wrapping_mul(97).wrapping_add(13);
    }
    block[..plain.len()].copy_from_slice(plain);
    let (n, e) = tfs_rust_net::rsa::public_parts(key);
    tfs_rust_net::rsa::encrypt(&block, &n, &e).unwrap()
}

/// First game packet from builder 0x4162d0: `0x0A; u16 OS 2; u16 860; RSA(0; xtea[16]; u8 gm;
/// str account; str character; str password; u32 ts; u8 random; random)`, adler over the
/// body after the checksum, outer length 137.
#[test]
fn game_login_packet_echoes_the_challenge() {
    let key = key_pem();
    let rsa_plain = Bytes::op(0)
        .u32(11)
        .u32(22)
        .u32(33)
        .u32(44)
        .u8(0)
        .str("myacc")
        .str("Bob")
        .str("secret")
        .u32(0x6000_0001)
        .u8(0x9A)
        .done();
    let after_sum = Bytes::op(0x0A)
        .u16(2)
        .u16(860)
        .raw(&rsa_block(&rsa_plain, &key))
        .done();
    let body = Bytes::default()
        .u32(adler::adler_checksum(&after_sum))
        .raw(&after_sum)
        .done();
    assert_eq!(body.len(), 137);
    let g = tfs_rust_net::game_first_packet::parse_first_game_packet(&body, &key, &caps())
        .expect("parse the client's game login");
    assert_eq!(g.xtea_key, [11, 22, 33, 44]);
    assert_eq!(g.operating_system, 2);
    assert_eq!(
        g.identity,
        tfs_rust_net::game_first_packet::LoginIdentity::AccountName("myacc".into())
    );
    assert_eq!(
        (g.character_name.as_str(), g.password.as_str()),
        ("Bob", "secret")
    );
    assert_eq!((g.challenge_ts, g.challenge_rand), (0x6000_0001, 0x9A));
}

/// Login-server packet from builder 0x415c70: `0x01; u16 OS; u16 860; u32 dat, spr, pic
/// signatures; RSA(0; xtea; str account; str password; 47-byte system info; random)`.
#[test]
fn login_server_packet_from_the_client() {
    let key = key_pem();
    let rsa_plain = Bytes::op(0)
        .u32(1)
        .u32(2)
        .u32(3)
        .u32(4)
        .str("myacc")
        .str("pw")
        .raw(&[0x2F; 47])
        .done();
    let after_sum = Bytes::op(0x01)
        .u16(2)
        .u16(860)
        .u32(0x4C28_B721)
        .u32(0x4C22_0594)
        .u32(0x4AE5_C3D3)
        .raw(&rsa_block(&rsa_plain, &key))
        .done();
    let body = Bytes::default()
        .u32(adler::adler_checksum(&after_sum))
        .raw(&after_sum)
        .done();
    assert_eq!(body.len(), 149);
    let p = tfs_rust_net::game_first_packet::parse_first_client_packet(&body, &key, &caps())
        .expect("parse the client's login");
    let tfs_rust_net::game_first_packet::FirstClientPacket::Login {
        xtea_key,
        identity,
        password,
        operating_system,
        ..
    } = p
    else {
        panic!("expected the login shape");
    };
    assert_eq!(xtea_key, [1, 2, 3, 4]);
    assert_eq!(operating_system, 2);
    assert_eq!(
        identity,
        tfs_rust_net::game_first_packet::LoginIdentity::AccountName("myacc".into())
    );
    assert_eq!(password, "pw");
}

/// Login-server answer (0x45c370 state 4): `0x14 str motd ("num\ntext")`, `0x64 u8 n;
/// {str name; str world; 4 × u8 ip; u16 port}; u16 premiumDays` (0x40ce70), `0x0A str`.
#[test]
fn login_server_answer_is_the_classic_character_list() {
    let chars = vec!["Bob".to_string()];
    let s = tfs_rust_net::LoginSuccess {
        motd_num: 7,
        motd: "Hi",
        account_name: "myacc",
        password: "pw",
        token: "",
        ticks: 0,
        server_name: "Shard",
        ip: "127.0.0.1",
        game_port: 7172,
        characters: &chars,
        premium_ends_at: 0,
        free_premium: false,
        now_unix: 1,
    };
    let b = tfs_rust_net::build_login_success(&caps(), &s);
    let expected = Bytes::op(0x14)
        .str("7\nHi")
        .u8(0x64)
        .u8(1)
        .str("Bob")
        .str("Shard")
        .raw(&[127, 0, 0, 1])
        .u16(7172)
        .u16(0)
        .done();
    assert_eq!(b, expected);
    assert_eq!(
        tfs_rust_net::build_login_error(&caps(), "No"),
        Bytes::op(0x0A).str("No").done()
    );
}

/// `0x0A u32 id; u16 beat; u8 canReportBugs` (0x40d260), and for a gamemaster `0x0B` with
/// exactly 20 bytes (0x40d430 `i < 0x14`).
#[test]
fn self_appear_and_gamemaster_actions() {
    let c = codec();
    check(
        c.encode_self_appear_login(0x1000_0001, 50, true, false),
        Bytes::op(0x0A).u32(0x1000_0001).u16(50).u8(1).done(),
    );
    let gm = wire(c.encode_self_appear_login(0x1000_0001, 50, false, true));
    let expected = Bytes::op(0x0A)
        .u32(0x1000_0001)
        .u16(50)
        .u8(0)
        .u8(0x0B)
        .raw(&[0xFF; 20])
        .done();
    assert_eq!(gm, expected);
    assert_eq!(read_all(&gm), vec![0x0A, 0x0B]);
}

fn ground_tile(creatures: Vec<AddCreatureWire>) -> TileContent {
    TileContent {
        ground: Some(ItemStack {
            client_id: GROUND,
            count: 1,
            stackable: false,
            is_splash_or_fluid: false,
            is_animation: false,
        }),
        creatures,
        ..TileContent::default()
    }
}

/// `0x64` (0x417880): position, then 8 floors (7..0) × 18 × 14 tiles through the tile
/// reader 0x4172c0. The player's own creature is the first creature: `0x61` with the 8.54
/// emblem and the unpassable byte.
#[test]
fn login_map_carries_the_player_as_0x61() {
    let center = Position::new(1000, 1000, 7);
    let me = knight();
    let mut known = KnownCreatureTable::default();
    let tile = ground_tile(vec![me]);
    let mut get =
        move |x: i32, y: i32, z: i32| (x == 1000 && y == 1000 && z == 7).then(|| tile.clone());
    let b = wire(send_map_description_packet(
        &codec(),
        center,
        center,
        &mut get,
        &mut known,
        &mut |_| true,
        false,
    ));
    // Header, then 118 empty tiles (the centre is column 8, row 6 of floor 7: 8 × 14 + 6)
    // as `skip 117` closing tile 0, then the tile.
    let head = Bytes::op(0x64)
        .pos(1000, 1000, 7)
        .u8(117)
        .u8(0xFF)
        .u16(GROUND)
        .u16(0x61)
        .u32(0)
        .u32(0x1000_0001)
        .str("Bob")
        .u8(100)
        .u8(2)
        .u16(131)
        .raw(&[78, 69, 58, 76, 3])
        .u8(6)
        .u8(215)
        .u16(220)
        .u8(4)
        .u8(7)
        .u8(1)
        .u8(1)
        .done();
    assert_eq!(&b[..head.len()], &head[..]);

    let mut r = client::Reader::new(&b);
    assert_eq!(r.u8(), 0x64);
    assert_eq!(r.pos(), (1000, 1000, 7));
    let tiles = r.area(8);
    assert!(r.done(), "client left {} bytes", b.len() - r.at);
    let occupied: Vec<usize> = (0..tiles.len()).filter(|&i| !tiles[i].is_empty()).collect();
    assert_eq!(occupied, vec![8 * 14 + 6]);
    let client::Thing::Creature(c) = &tiles[8 * 14 + 6][1] else {
        panic!("creature expected");
    };
    assert_eq!(c.marker, 0x61);
    assert_eq!((c.id, c.name.as_str()), (0x1000_0001, "Bob"));
    assert_eq!(
        (c.skull, c.shield, c.emblem, c.unpassable),
        (4, 7, Some(1), true)
    );
    assert_eq!(c.colors, [78, 69, 58, 76, 3]);
}

/// Underground the map carries z-2..z+2 (0x417880 / 0x417650).
#[test]
fn underground_map_reads_five_floors() {
    let center = Position::new(1000, 1000, 9);
    let mut known = KnownCreatureTable::default();
    let tile = ground_tile(vec![rat(false)]);
    let mut get =
        move |x: i32, y: i32, z: i32| (x == 1000 && y == 1000 && z == 9).then(|| tile.clone());
    let b = wire(send_map_description_packet(
        &codec(),
        center,
        center,
        &mut get,
        &mut known,
        &mut |_| true,
        false,
    ));
    assert_eq!(read_one(&b), 0x64);
}

/// The whole login burst of `enqueue_initial_login_packets` (classic path) in one frame,
/// read packet by packet by the client.
#[test]
fn login_burst_reads_through_in_one_frame() {
    let c = codec();
    let center = Position::new(1000, 1000, 7);
    let mut known = KnownCreatureTable::default();
    let tile = ground_tile(vec![knight()]);
    let mut get =
        move |x: i32, y: i32, z: i32| (x == 1000 && y == 1000 && z == 7).then(|| tile.clone());
    let mut packets: Vec<Vec<u8>> = vec![
        c.encode_self_appear_login(0x1000_0001, 50, false, false)
            .into_bytes(),
        send_map_description_packet(
            &c,
            center,
            center,
            &mut get,
            &mut known,
            &mut |_| true,
            false,
        )
        .into_bytes(),
    ];
    packets.push(c.encode_inventory_item(3, item(BACKPACK)).into_bytes());
    for slot in [1u8, 2, 4, 5, 6, 7, 8, 9] {
        packets.push(send_inventory_slot_empty(slot).into_bytes());
    }
    packets.push(c.encode_inventory_item(10, stack(GOLD, 100)).into_bytes());
    packets.push(c.encode_player_stats(&stats()).into_bytes());
    packets.push(
        c.encode_player_skills(&PlayerSkillsWire {
            levels: [10, 10, 10, 10, 10, 10, 10],
            bases: [10; 7],
            percents: [0; 7],
            additional_levels: [0; 6],
            additional_bases: [0; 6],
        })
        .into_bytes(),
    );
    packets.push(send_world_light(250, 215, false).into_bytes());
    packets.push(
        c.encode_creature_light(0x1000_0001, 0, 0, false)
            .into_bytes(),
    );
    packets.push(c.encode_vip_entry(7, "Ann", "", 0, false, 1).into_bytes());
    packets.push(send_icons(0).into_bytes());
    packets.push(
        c.encode_magic_effect(&MagicEffectWire {
            pos: center,
            effect_id: 11,
        })
        .into_bytes(),
    );
    let key = [5, 6, 7, 8];
    let mut out = Vec::new();
    frame_coalesce::encode_coalesced_frames(
        &packets,
        &xtea_tfs::expand_key(&key),
        &caps(),
        &mut out,
    );
    let body = client_open_frame(&out, key);
    let ops = read_all(&body);
    assert_eq!(
        ops,
        vec![
            0x0A, 0x64, 0x78, 0x79, 0x79, 0x79, 0x79, 0x79, 0x79, 0x79, 0x79, 0x78, 0xA0, 0xA1,
            0x82, 0x8D, 0xD2, 0xA2, 0x83
        ]
    );
}

// ---------------------------------------------------------------------------------------
// Creatures and map things
// ---------------------------------------------------------------------------------------

/// `0x61` (unknown): removeId, id, name, health, direction, outfit, light, speed, skull,
/// shield, emblem, unpassable. `0x62` (known): the same without remove id, name and emblem
/// (0x40dff0). Inside `0x6A` after `pos; u8 stackpos` (0x40e5e0).
#[test]
fn add_creature_unknown_and_known_with_stackpos() {
    let c = codec();
    let pos = Position::new(100, 200, 7);
    check(
        c.encode_add_tile_creature(pos, 1, &rat(false), false),
        Bytes::op(0x6A)
            .pos(100, 200, 7)
            .u8(1)
            .u16(0x61)
            .u32(0x4000_0009)
            .u32(0x4000_0001)
            .str("Rat")
            .u8(100)
            .u8(2)
            .u16(21)
            .raw(&[0, 0, 0, 0, 0])
            .u8(0)
            .u8(0)
            .u16(220)
            .u8(0)
            .u8(0)
            .u8(0)
            .u8(1)
            .done(),
    );
    check(
        c.encode_add_tile_creature(pos, 0xFF, &rat(true), false),
        Bytes::op(0x6A)
            .pos(100, 200, 7)
            .u8(0xFF)
            .u16(0x62)
            .u32(0x4000_0001)
            .u8(100)
            .u8(2)
            .u16(21)
            .raw(&[0, 0, 0, 0, 0])
            .u8(0)
            .u8(0)
            .u16(220)
            .u8(0)
            .u8(0)
            .u8(1)
            .done(),
    );
    // A passable creature (unpassable 0).
    let mut ghost = rat(true);
    ghost.walkthrough_blocked = 0;
    let b = wire(c.encode_add_tile_creature(pos, 2, &ghost, false));
    assert_eq!(*b.last().unwrap(), 0);
    read_one(&b);
    // Lengths the map encoder budgets with.
    for k in [rat(false), rat(true), knight()] {
        let mut m = NetworkMessage::new();
        c.write_add_creature(&mut m, &k);
        assert_eq!(m.into_bytes().len(), c.add_creature_wire_len(&k));
    }
}

/// `0x6B pos; u8 stackpos; 0x63 u32 id; u8 direction` is a turn (0x418350 accepts 0x63).
#[test]
fn creature_turn_is_0x6b_with_0x63() {
    check(
        codec().encode_creature_turn(0x4000_0001, 1, Position::new(100, 200, 7), 3, false),
        Bytes::op(0x6B)
            .pos(100, 200, 7)
            .u8(1)
            .u16(0x63)
            .u32(0x4000_0001)
            .u8(3)
            .done(),
    );
}

/// `0x6A` item, `0x6B` item, `0x6C pos; u8 stackpos` (0x40e5e0, 0x418350, 0x418960) and
/// `0x6D oldPos; u8 stackpos; newPos` (0x418f10).
#[test]
fn tile_item_add_update_remove_and_move() {
    let c = codec();
    let pos = Position::new(100, 200, 7);
    check(
        c.encode_add_tile_item(pos, 2, stack(GOLD, 37), false),
        Bytes::op(0x6A)
            .pos(100, 200, 7)
            .u8(2)
            .u16(GOLD)
            .u8(37)
            .done(),
    );
    check(
        c.encode_add_tile_item(pos, 0xFF, item(BACKPACK), false),
        Bytes::op(0x6A)
            .pos(100, 200, 7)
            .u8(0xFF)
            .u16(BACKPACK)
            .done(),
    );
    check(
        c.encode_update_tile_item(pos, 1, fluid(POOL, 5)),
        Bytes::op(0x6B)
            .pos(100, 200, 7)
            .u8(1)
            .u16(POOL)
            .u8(5)
            .done(),
    );
    check(
        c.encode_remove_tile_thing(pos, 3),
        Bytes::op(0x6C).pos(100, 200, 7).u8(3).done(),
    );
    let mv = tfs_rust_net::map_description::send_move_creature_spectator(
        &c,
        pos,
        Position::new(101, 200, 7),
        1,
        0x4000_0001,
    )
    .unwrap();
    check(
        mv,
        Bytes::op(0x6D)
            .pos(100, 200, 7)
            .u8(1)
            .pos(101, 200, 7)
            .done(),
    );
}

/// `0x69 pos; tile; 0xFF00` (0x418130).
#[test]
fn tile_update_ends_its_tile() {
    let mut known = KnownCreatureTable::default();
    let tile = ground_tile(vec![rat(false)]);
    let b = wire(tfs_rust_net::map_description::send_update_tile(
        &codec(),
        Position::new(100, 200, 7),
        Some(&tile),
        &mut known,
        &mut |_| true,
        false,
    ));
    assert_eq!(
        &b[..8],
        &Bytes::op(0x69).pos(100, 200, 7).u16(GROUND).done()[..]
    );
    assert_eq!(&b[b.len() - 2..], &[0x00, 0xFF]);
    read_one(&b);
}

/// Creature updates: `0x8E` outfit (u16 lookType, 5 × u8 or u16 lookTypeEx, no mount,
/// 0x410ff0), `0x8C` health, `0x8D` light, `0x8F` speed (u16), `0x90` skull, `0x91` shield,
/// `0x92` unpassable, `0x86` square.
#[test]
fn creature_update_packets() {
    let c = codec();
    let id = 0x1000_0001;
    check(
        c.encode_creature_outfit(id, &knight().outfit),
        Bytes::op(0x8E)
            .u32(id)
            .u16(131)
            .raw(&[78, 69, 58, 76, 3])
            .done(),
    );
    check(
        c.encode_creature_outfit(
            id,
            &OutfitWire {
                look_type: 0,
                look_type_ex: 2148,
                ..OutfitWire::default()
            },
        ),
        Bytes::op(0x8E).u32(id).u16(0).u16(2148).done(),
    );
    check(
        c.encode_creature_health(&CreatureHealthWire {
            creature_id: id,
            health_percent: 55,
        }),
        Bytes::op(0x8C).u32(id).u8(55).done(),
    );
    check(
        c.encode_creature_light(id, 6, 215, false),
        Bytes::op(0x8D).u32(id).u8(6).u8(215).done(),
    );
    check(
        c.encode_creature_speed(&CreatureSpeedWire {
            creature_id: id,
            speed: 440,
            base_speed: 220,
        }),
        Bytes::op(0x8F).u32(id).u16(440).done(),
    );
    check(
        send_creature_skull(id, 5),
        Bytes::op(0x90).u32(id).u8(5).done(),
    );
    check(
        c.encode_creature_square(&CreatureSquareWire {
            creature_id: id,
            color: 0xB4,
        }),
        Bytes::op(0x86).u32(id).u8(0xB4).done(),
    );
    // `0x92 u32 id; u8 unpassable` (0x411770).
    check(
        send_creature_walkthrough(id, false),
        Bytes::op(0x92).u32(id).u8(1).done(),
    );
    check(
        send_creature_walkthrough(id, true),
        Bytes::op(0x92).u32(id).u8(0).done(),
    );
}

/// Party shields 0-10 (8.1 shared-experience states 5-10); 0x4f4540 throws above 10.
#[test]
fn party_shields_cover_the_client_range() {
    for shield in 0..=10u8 {
        check(
            send_creature_shield(0x1000_0002, shield),
            Bytes::op(0x91).u32(0x1000_0002).u8(shield).done(),
        );
    }
}

// ---------------------------------------------------------------------------------------
// Player
// ---------------------------------------------------------------------------------------

/// `0xA0` (0x411d00): u16 hp, max; u32 free capacity (hundredths of an ounce, 8.40);
/// u32 exp; u16 level; u8 %; u16 mana, max; u8 ml, ml%; u8 soul; u16 stamina.
#[test]
fn stats_have_u32_capacity_and_stamina() {
    check(
        codec().encode_player_stats(&stats()),
        Bytes::op(0xA0)
            .u16(185)
            .u16(185)
            .u32(47_050)
            .u32(4_200)
            .u16(8)
            .u8(0)
            .u16(35)
            .u16(35)
            .u8(1)
            .u8(30)
            .u8(100)
            .u16(2_520)
            .done(),
    );
}

/// `0xA1` (0x411f70): 7 × (u8 level, u8 percent).
#[test]
fn skills_are_seven_byte_pairs() {
    check(
        codec().encode_player_skills(&PlayerSkillsWire {
            levels: [10, 11, 12, 13, 14, 15, 16],
            bases: [10; 7],
            percents: [1, 2, 3, 4, 5, 6, 7],
            additional_levels: [0; 6],
            additional_bases: [0; 6],
        }),
        Bytes::op(0xA1)
            .raw(&[10, 1, 11, 2, 12, 3, 13, 4, 14, 5, 15, 6, 16, 7])
            .done(),
    );
}

/// `0xA2 u16` (0x412130). Bits the client tests (0x45d720-0x45d800): strengthened 12,
/// PZ block 13, in PZ 14.
#[test]
fn icons_are_u16_with_the_8_4_and_8_5_bits() {
    check(
        send_icons(0x7000 | 0x80),
        Bytes::op(0xA2).u16(0x7080).done(),
    );
}

/// `0x28` (0x40de50) opens the death dialog and has no payload.
#[test]
fn death_dialog_is_one_byte() {
    check(send_death_dialog_800(), vec![0x28]);
}

/// `0xDC u8 id` (0x4145d0), `0xDD pos; u8 icon; str text` (0x414780).
#[test]
fn tutorial_hint_and_map_mark() {
    check(send_tutorial(3), vec![0xDC, 3]);
    check(
        send_add_marker(Position::new(32369, 32241, 7), 2, "Temple"),
        Bytes::op(0xDD)
            .pos(32369, 32241, 7)
            .u8(2)
            .str("Temple")
            .done(),
    );
}

/// `0xC8` (0x413d70): u16 lookType and always 5 × u8 (no lookTypeEx branch), u8 n in 1..=25,
/// n × {u16 lookType; str name; u8 addons}, no mounts.
#[test]
fn outfit_window_with_addons_and_names() {
    let current = knight().outfit;
    check(
        send_outfit_window_860(&current, &[(128, "Citizen", 0), (131, "Knight", 3)]),
        Bytes::op(0xC8)
            .u16(131)
            .raw(&[78, 69, 58, 76, 3])
            .u8(2)
            .u16(128)
            .str("Citizen")
            .u8(0)
            .u16(131)
            .str("Knight")
            .u8(3)
            .done(),
    );
    // A list longer than 25 or empty never reaches the client as 0 or > 25.
    let many: Vec<(u16, &str, u8)> = (0..30).map(|i| (128 + i, "X", 0)).collect();
    read_one(&wire(send_outfit_window_860(&current, &many)));
    read_one(&wire(send_outfit_window_860(&current, &[])));
}

/// `0xF0 u16 n; {u16 id; str name; u8 completed}` (0x414980), `0xF1 u16 id; u8 n;
/// {str name; str description}` (0x414b70).
#[test]
fn quest_log_and_quest_line() {
    check(
        send_quest_log(&[(1, "The Postman Missions", false), (2, "Tutorial", true)]),
        Bytes::op(0xF0)
            .u16(2)
            .u16(1)
            .str("The Postman Missions")
            .u8(0)
            .u16(2)
            .str("Tutorial")
            .u8(1)
            .done(),
    );
    check(
        send_quest_line(1, &[("Mission 1", "Deliver the letter.")]),
        Bytes::op(0xF1)
            .u16(1)
            .u8(1)
            .str("Mission 1")
            .str("Deliver the letter.")
            .done(),
    );
}

/// `0xF2 str text` (0x414d70) ends the client's report wait.
#[test]
fn report_answer() {
    check(
        send_report_answer("Your report has been sent."),
        Bytes::op(0xF2).str("Your report has been sent.").done(),
    );
}

// ---------------------------------------------------------------------------------------
// Talk and messages
// ---------------------------------------------------------------------------------------

/// `0xAA u32 statement; str name; u16 level; u8 mode; tail; str text` (0x412480) for every
/// 7.72 talk mode the game sends, after the 8.40 renumbering (§2 of `CLIENT_860_RECV.md`).
#[test]
fn speech_modes_and_tails_after_renumbering() {
    let c = codec();
    let pos = Position::new(100, 200, 7);
    // say / whisper / yell 1-3, monster say / yell 16-17 → 19-20, NPC answer → 5: position.
    for (core, wire_mode) in [
        (1u8, 1u8),
        (2, 2),
        (3, 3),
        (16, 19),
        (17, 20),
        (TALK_FROM_NPC, 5),
    ] {
        check(
            c.encode_creature_say(
                9,
                &CreatureSayWire {
                    speaker_name: "Bob".into(),
                    level: 8,
                    speak_type: core,
                    pos,
                    text: "hi".into(),
                },
            ),
            Bytes::op(0xAA)
                .u32(9)
                .str("Bob")
                .u16(8)
                .u8(wire_mode)
                .pos(100, 200, 7)
                .str("hi")
                .done(),
        );
    }
    // Channel modes: 5 call → 7, 10 GM call → 13, 12 → 15, 14 anonymous call → 17.
    for (core, wire_mode) in [(5u8, 7u8), (10, 13), (12, 15)] {
        check(
            c.encode_to_channel(
                9,
                &ToChannelWire {
                    speaker_name: Some("Bob".into()),
                    level: 8,
                    speak_type: core,
                    channel_id: 5,
                    text: "hi".into(),
                },
            ),
            Bytes::op(0xAA)
                .u32(9)
                .str("Bob")
                .u16(8)
                .u8(wire_mode)
                .u16(5)
                .str("hi")
                .done(),
        );
    }
    check(
        c.encode_to_channel(
            0,
            &ToChannelWire {
                speaker_name: None,
                level: 0,
                speak_type: 14,
                channel_id: 5,
                text: "hi".into(),
            },
        ),
        Bytes::op(0xAA)
            .u32(0)
            .str("")
            .u16(0)
            .u8(17)
            .u16(5)
            .str("hi")
            .done(),
    );
    check(
        c.encode_channel_message(&ChannelMessageWire {
            author: "Bob".into(),
            speak_type: 5,
            channel_id: 1,
            text: "hi".into(),
        }),
        Bytes::op(0xAA)
            .u32(0)
            .str("Bob")
            .u16(0)
            .u8(7)
            .u16(1)
            .str("hi")
            .done(),
    );
    // Text-only modes: private 4 → 6, GM answer 7 → 10, player answer 8 → 11,
    // GM broadcast 9 → 12, GM message 11 → 14.
    for (core, wire_mode) in [(4u8, 6u8), (7, 10), (8, 11), (9, 12), (11, 14)] {
        check(
            c.encode_private_message(
                9,
                &PrivateMessageWire {
                    speaker_name: Some("Bob".into()),
                    level: 8,
                    speak_type: core,
                    text: "hi".into(),
                },
            ),
            Bytes::op(0xAA)
                .u32(9)
                .str("Bob")
                .u16(8)
                .u8(wire_mode)
                .str("hi")
                .done(),
        );
    }
    // GM request: 7.72 6 → 9 with `u32 time` (rule_request_772 builds it by hand).
    let mut m = NetworkMessage::new();
    m.write_u8(0xAA);
    m.write_u32(0);
    m.write_string("Ann");
    m.write_u16(12);
    m.write_u8(6);
    m.write_u32(5);
    m.write_string("help");
    check(
        m,
        Bytes::op(0xAA)
            .u32(0)
            .str("Ann")
            .u16(12)
            .u8(9)
            .u32(5)
            .str("help")
            .done(),
    );
}

/// The renumbering never produces a mode the client rejects in `0xAA` (4, 16, 18, > 20) or
/// in `0xB4` (> 29), for any core value the game uses.
#[test]
fn no_core_mode_reaches_the_client_unreadable() {
    let accepted_aa = [1u8, 2, 3, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 17, 19, 20];
    for core in (1..=17u8).chain([TALK_FROM_NPC]) {
        let w = tfs_rust_net::talk_modes::to_840(core);
        assert!(accepted_aa.contains(&w), "core {core} → {w}");
    }
    for core in 18..=23u8 {
        let w = tfs_rust_net::talk_modes::to_840(core);
        assert!((21..=26).contains(&w), "class {core} → {w}");
    }
}

/// `0xB4 u8 class; str` (0x413a80): 7.72 18 admin, 19 event advance, 20 event default,
/// 21 status default, 22 info, 23 status small → 21-26.
#[test]
fn text_message_classes() {
    for (core, wire_mode) in [
        (18u8, 21u8),
        (19, 22),
        (20, 23),
        (21, 24),
        (22, 25),
        (23, 26),
    ] {
        check(
            send_text_message_simple(core, "hi"),
            Bytes::op(0xB4).u8(wire_mode).str("hi").done(),
        );
    }
    let c = codec();
    for t in [c.failure_message_type(), c.status_message_type()] {
        read_one(&wire(send_text_message_simple(t, "x")));
    }
}

/// `0xAB u8 n; {u16 id; str name}` (0x4129d0) with the party channel and the rule
/// violation queue; `0xAC u16; str`; `0xAD str`; `0xAE u16`; `0xB2 u16; str` (40);
/// `0xB3 u16`.
#[test]
fn channel_list_and_open() {
    let c = codec();
    let list = vec![
        (1u16, "Party".to_string()),
        (3, "Rule Violations".to_string()),
        (5, "Game-Chat".to_string()),
    ];
    let expected = Bytes::op(0xAB)
        .u8(3)
        .u16(1)
        .str("Party")
        .u16(3)
        .str("Rule Violations")
        .u16(5)
        .str("Game-Chat")
        .done();
    check(send_channels_dialog_full(&list), expected.clone());
    check(
        c.encode_channels_dialog(&ChannelsDialogWire { channels: list }),
        expected,
    );
    check(
        c.encode_channel_open(&ChannelOpenWire {
            channel_id: 1,
            name: "Party".into(),
            users: vec!["Bob".into()],
            invited: vec![],
        }),
        Bytes::op(0xAC).u16(1).str("Party").done(),
    );
    check(
        send_open_private_channel("Ann"),
        Bytes::op(0xAD).str("Ann").done(),
    );
    check(
        c.encode_create_private_channel(&CreatePrivateChannelWire {
            channel_id: 0x100,
            name: "Bob's Channel".into(),
            owner_name: "Bob".into(),
            invited: vec![],
        }),
        Bytes::op(0xB2).u16(0x100).str("Bob's Channel").done(),
    );
    check(send_close_private(1), Bytes::op(0xB3).u16(1).done());
    // Rule-violation queue: 0xAE u16, 0xAF / 0xB0 str, 0xB1 empty (0x412f60-0x413520).
    read_one(&Bytes::op(0xAE).u16(3).done());
    read_one(&Bytes::op(0xAF).str("Ann").done());
    read_one(&Bytes::op(0xB0).str("Ann").done());
    read_one(&[0xB1]);
}

// ---------------------------------------------------------------------------------------
// Items, containers, trade, NPC shop
// ---------------------------------------------------------------------------------------

/// `GetItem` 0x4011b0: `u16 id`, plus `u8` only for cumulative, liquid container and
/// liquid pool. No mark and no animation byte.
#[test]
fn item_encoding_count_and_fluid_bytes() {
    let c = codec();
    let enc = |a: ItemTemplateArgs| {
        let mut m = NetworkMessage::new();
        c.write_item_template(&mut m, a);
        let b = m.into_bytes();
        assert_eq!(b.len(), c.item_template_wire_len(a));
        b
    };
    assert_eq!(enc(item(BACKPACK)), BACKPACK.to_le_bytes().to_vec());
    assert_eq!(
        enc(stack(GOLD, 100)),
        Bytes::default().u16(GOLD).u8(100).done()
    );
    let animated = ItemTemplateArgs {
        is_animation: true,
        with_description: true,
        ..item(GROUND)
    };
    assert_eq!(enc(animated), GROUND.to_le_bytes().to_vec());
    // The client keeps the byte as the fluid type (CipSoft numbering, the server's 0-13), turns
    // it into a sprite colour only when drawing (0x5067a0 → 0x4fec60) and sends it back on a
    // hotkey use. So the type goes out as is: a colour byte would make mana (10) wine (2).
    for f in 0..=13u8 {
        let b = enc(fluid(VIAL, f));
        assert_eq!(&b[..2], &VIAL.to_le_bytes());
        assert_eq!(b[2], f, "fluid {f} must go out as its type");
        assert_eq!(
            client::liquid_sprite_colour(b[2]),
            client::liquid_sprite_colour(f)
        );
        let splash = enc(fluid(POOL, f));
        assert_eq!(splash[2], b[2]);
    }
}

/// `0x6E u8 cid; item; str name; u8 capacity; u8 hasParent; u8 n; n × item` (0x40e8f0),
/// `0x6F u8`, `0x70 u8; item`, `0x71 u8; u8 slot; item`, `0x72 u8; u8 slot`; inventory
/// `0x78 u8 slot; item` (0x40f310), `0x79 u8 slot`.
#[test]
fn container_and_inventory_packets() {
    let c = codec();
    check(
        c.encode_container_open(&ContainerOpenWire {
            cid: 0,
            header_item: item(BACKPACK),
            name: "backpack".into(),
            capacity: 20,
            has_parent: false,
            unlocked: true,
            pagination: false,
            total_size: 3,
            first_index: 0,
            items: vec![stack(GOLD, 3), fluid(VIAL, 5), item(LETTER)],
        }),
        Bytes::op(0x6E)
            .u8(0)
            .u16(BACKPACK)
            .str("backpack")
            .u8(20)
            .u8(0)
            .u8(3)
            .u16(GOLD)
            .u8(3)
            .u16(VIAL)
            .u8(5)
            .u16(LETTER)
            .done(),
    );
    check(
        tfs_rust_net::outgoing_extra::send_close_container(1),
        vec![0x6F, 1],
    );
    check(
        c.encode_add_container_item(1, 0, stack(GOLD, 7)),
        Bytes::op(0x70).u8(1).u16(GOLD).u8(7).done(),
    );
    check(
        c.encode_update_container_item(1, 4, item(LETTER)),
        Bytes::op(0x71).u8(1).u8(4).u16(LETTER).done(),
    );
    check(
        c.encode_remove_container_item(1, 4),
        Bytes::op(0x72).u8(1).u8(4).done(),
    );
    check(
        c.encode_inventory_item(3, item(BACKPACK)),
        Bytes::op(0x78).u8(3).u16(BACKPACK).done(),
    );
    check(send_inventory_slot_empty(10), vec![0x79, 10]);
}

/// `0x7D/0x7E str name; u8 n; n × item` (0x40fd00 / 0x40ff00), `0x7F` empty.
#[test]
fn player_trade_packets() {
    let c = codec();
    check(
        c.encode_trade_item_request("Ann", true, &[item(BACKPACK), stack(GOLD, 50)]),
        Bytes::op(0x7D)
            .str("Ann")
            .u8(2)
            .u16(BACKPACK)
            .u16(GOLD)
            .u8(50)
            .done(),
    );
    check(
        c.encode_trade_item_request("Ann", false, &[item(LETTER)]),
        Bytes::op(0x7E).str("Ann").u8(1).u16(LETTER).done(),
    );
    check(c.encode_close_trade(), vec![0x7F]);
}

/// `0x7A u8 n; {u16 id; u8 subtype; str name; u32 weight; u32 buy; u32 sell}` (0x40f6a0),
/// no NPC name. The fluid subtype is the CipSoft fluid type. `0x7B u32 money; u8 n;
/// {u16 id; u8 amount}` (0x40f900). `0x7C` empty.
#[test]
fn npc_trade_classic_layout() {
    let items = [
        ShopItemWire {
            client_id: VIAL,
            fluid_subtype: 10,
            is_fluid: true,
            real_name: "mana fluid".into(),
            weight: 180,
            buy_price: 55,
            sell_price: 0,
        },
        ShopItemWire {
            client_id: 2389,
            fluid_subtype: 0,
            is_fluid: false,
            real_name: "spear".into(),
            weight: 2000,
            buy_price: 10,
            sell_price: 3,
        },
    ];
    check(
        send_shop("Frodo", &items, ProtocolVersion::V860),
        Bytes::op(0x7A)
            .u8(2)
            .u16(VIAL)
            .u8(10)
            .str("mana fluid")
            .u32(180)
            .u32(55)
            .u32(0)
            .u16(2389)
            .u8(0)
            .str("spear")
            .u32(2000)
            .u32(10)
            .u32(3)
            .done(),
    );
    check(
        send_sale_item_list(1_234, &[(2389, 2)], ProtocolVersion::V860),
        Bytes::op(0x7B).u32(1_234).u8(1).u16(2389).u8(2).done(),
    );
    // Money above u32 saturates instead of desyncing the client.
    let b = wire(send_sale_item_list(u64::MAX, &[], ProtocolVersion::V860));
    assert_eq!(b, Bytes::op(0x7B).u32(u32::MAX).u8(0).done());
    check(send_close_shop(), vec![0x7C]);
}

/// `0x96 u32 window; u16 itemId; u16 maxLen; str text; str writer; str date` (0x411940).
/// The item is a bare id: a stackable or fluid item must not add a count byte.
#[test]
fn text_window_with_date_and_bare_item_id() {
    let c = codec();
    check(
        c.encode_text_window(&TextWindowWire {
            window_text_id: 3,
            item: item(LETTER),
            text: "Dear Ann".into(),
            writer: "Bob".into(),
            written_date: Some("21.12.2026".into()),
            can_write: true,
            max_text_len: 1000,
        }),
        Bytes::op(0x96)
            .u32(3)
            .u16(LETTER)
            .u16(1000)
            .str("Dear Ann")
            .str("Bob")
            .str("21.12.2026")
            .done(),
    );
    check(
        c.encode_text_window(&TextWindowWire {
            window_text_id: 4,
            item: stack(GOLD, 5),
            text: "read".into(),
            writer: String::new(),
            written_date: None,
            can_write: false,
            max_text_len: 0,
        }),
        Bytes::op(0x96)
            .u32(4)
            .u16(GOLD)
            .u16(4)
            .str("read")
            .str("")
            .str("")
            .done(),
    );
}

/// `0x97 u8 kind; u32 id; str text` (0x411b40).
#[test]
fn house_window_and_edit_list() {
    check(
        send_house_window(9, "Ann"),
        Bytes::op(0x97).u8(0).u32(9).str("Ann").done(),
    );
    check(
        send_edit_list(2, 9, "Ann"),
        Bytes::op(0x97).u8(2).u32(9).str("Ann").done(),
    );
}

/// VIP `0xD2 u32; str; u8 online` (0x414080), `0xD3 u32`, `0xD4 u32`.
#[test]
fn vip_packets() {
    let c = codec();
    check(
        c.encode_vip_entry(7, "Ann", "friend", 3, true, 1),
        Bytes::op(0xD2).u32(7).str("Ann").u8(1).done(),
    );
    check(c.encode_vip_status(7, 1), Bytes::op(0xD3).u32(7).done());
    check(c.encode_vip_status(7, 0), Bytes::op(0xD4).u32(7).done());
}

/// Effects and the rest of the small packets: `0x82`, `0x83 pos; u8`, `0x84 pos; u8; str`,
/// `0x85 pos; pos; u8`, `0xA3 u32` (0x4122d0: 0 always clears), `0xB5 u8`, `0x1E`.
#[test]
fn effects_and_small_packets() {
    let c = codec();
    let p = Position::new(100, 200, 7);
    check(send_world_light(250, 215, false), vec![0x82, 250, 215]);
    check(
        c.encode_magic_effect(&MagicEffectWire {
            pos: p,
            effect_id: 70,
        }),
        Bytes::op(0x83).pos(100, 200, 7).u8(70).done(),
    );
    check(
        c.encode_animated_text(&AnimatedTextWire {
            pos: p,
            color: 180,
            text: "100".into(),
        }),
        Bytes::op(0x84).pos(100, 200, 7).u8(180).str("100").done(),
    );
    check(
        c.encode_distance_shoot(&DistanceShootWire {
            from: p,
            to: Position::new(103, 200, 7),
            shoot_type: 42,
        }),
        Bytes::op(0x85)
            .pos(100, 200, 7)
            .pos(103, 200, 7)
            .u8(42)
            .done(),
    );
    // Type 0 asserts in the client (0x4e62f0 "Effect.Type > 0", 0x4e5930 "Type>0"): not sent.
    assert!(
        c.encode_magic_effect(&MagicEffectWire {
            pos: p,
            effect_id: 0
        })
        .into_bytes()
        .is_empty()
    );
    assert!(
        c.encode_distance_shoot(&DistanceShootWire {
            from: p,
            to: p,
            shoot_type: 0
        })
        .into_bytes()
        .is_empty()
    );
    check(c.encode_clear_target(0), Bytes::op(0xA3).u32(0).done());
    check(c.encode_cancel_walk(2), vec![0xB5, 2]);
    check(c.periodic_ping_packet(false), vec![0x1E]);
}

// ---------------------------------------------------------------------------------------
// Client → server
// ---------------------------------------------------------------------------------------

fn parse(bytes: &[u8]) -> GamePacket {
    let mut msg = NetworkMessage::from_bytes(bytes);
    let (op, p) = game_parse::parse_game_packet(&mut msg, ProtocolVersion::V860)
        .unwrap_or_else(|e| panic!("{:#04x}: {e}", bytes[0]));
    assert_eq!(op, bytes[0]);
    assert_eq!(msg.unread_bytes(), 0, "{op:#04x} left bytes unread");
    p
}

/// Every packet the client builds (`CLIENT_860_SEND.md` §4, all 64 `BeginPacket` sites),
/// with the bytes its sender writes. The server must read each one to the last byte.
#[test]
fn every_client_packet_parses_exactly() {
    let pos = |b: Bytes| b.pos(0xFFFF, 0x40, 0);
    let sites: Vec<Vec<u8>> = vec![
        vec![0x14],                                   // 0x4048b0 logout
        vec![0x1E],                                   // 0x404b00 ping answer
        Bytes::op(0x64).u8(3).raw(&[1, 3, 5]).done(), // 0x416e20 auto-walk
        vec![0x65],
        vec![0x66],
        vec![0x67],
        vec![0x68], // 0x416e20 steps
        vec![0x69], // 0x417110 stop
        vec![0x6A],
        vec![0x6B],
        vec![0x6C],
        vec![0x6D], // 0x416e20 diagonal steps
        vec![0x6F],
        vec![0x70],
        vec![0x71],
        vec![0x72], // turns
        pos(Bytes::op(0x78))
            .u16(GOLD)
            .u8(0)
            .pos(100, 200, 7)
            .u8(10)
            .done(), // 0x405320 move
        Bytes::op(0x79).u16(VIAL).u8(10).done(), // 0x405560 look in shop
        Bytes::op(0x7A).u16(VIAL).u8(10).u8(5).u8(1).u8(0).done(), // 0x405710 purchase
        Bytes::op(0x7B).u16(VIAL).u8(0).u8(5).u8(1).done(), // 0x4058f0 sell
        vec![0x7C], // 0x405ac0 close shop
        Bytes::op(0x7D)
            .pos(100, 200, 7)
            .u16(GOLD)
            .u8(1)
            .u32(0x1000_0002)
            .done(), // 0x405c60
        Bytes::op(0x7E).u8(1).u8(0).done(), // 0x405e40 look in trade
        vec![0x7F],
        vec![0x80],                                            // accept, close trade
        pos(Bytes::op(0x82)).u16(BACKPACK).u8(0).u8(1).done(), // 0x406340 use
        pos(Bytes::op(0x83))
            .u16(VIAL)
            .u8(0)
            .pos(100, 200, 7)
            .u16(GROUND)
            .u8(0)
            .done(), // 0x406530
        pos(Bytes::op(0x84)).u16(VIAL).u8(0).u32(0x1000_0001).done(), // 0x406750
        Bytes::op(0x85).pos(100, 200, 7).u16(GROUND).u8(1).done(), // 0x406940 rotate
        vec![0x87, 1],
        vec![0x88, 1],                                  // close / up container
        Bytes::op(0x89).u32(3).str("text").done(),      // 0x406e80 edit text
        Bytes::op(0x8A).u8(1).u32(9).str("Ann").done(), // 0x407040 edit house list
        Bytes::op(0x8C).pos(100, 200, 7).u16(GROUND).u8(0).done(), // 0x407210 look
        Bytes::op(0x96).u8(1).str("hi").done(),         // 0x4073f0 say
        Bytes::op(0x96).u8(6).str("Ann").str("hi").done(), // 0x4077a0 private
        Bytes::op(0x96).u8(7).u16(5).str("hi").done(),  // 0x407c50 channel
        vec![0x97],                                     // request channels
        Bytes::op(0x98).u16(5).done(),
        Bytes::op(0x99).u16(5).done(),
        Bytes::op(0x9A).str("Ann").done(),
        Bytes::op(0x9B).str("Ann").done(),
        Bytes::op(0x9C).str("Ann").done(),
        vec![0x9D],
        vec![0x9E],
        Bytes::op(0xA0).u8(1).u8(0).u8(1).done(), // 0x408d30 tactics
        Bytes::op(0xA1).u32(0x4000_0001).u32(1).done(), // 0x408f20 attack + seq
        Bytes::op(0xA2).u32(0x1000_0002).u32(2).done(), // 0x4090f0 follow + seq
        Bytes::op(0xA3).u32(0x1000_0002).done(),
        Bytes::op(0xA4).u32(0x1000_0002).done(),
        Bytes::op(0xA5).u32(0x1000_0002).done(),
        Bytes::op(0xA6).u32(0x1000_0002).done(),
        vec![0xA7],
        Bytes::op(0xA8).u32(1).done(), // 0x40a020 shared exp u32
        vec![0xAA],
        Bytes::op(0xAB).str("Ann").done(),
        Bytes::op(0xAC).str("Ann").done(),
        vec![0xBE],    // 0x40a1d0 cancel
        vec![0xCA, 1], // 0x40a370 refresh container
        vec![0xD2],
        Bytes::op(0xD3).u16(131).raw(&[1, 2, 3, 4, 3]).done(), // 0x40a6d0 set outfit
        Bytes::op(0xDC).str("Ann").done(),
        Bytes::op(0xDD).u32(7).done(),
        Bytes::op(0xE6).str("bug").done(), // 0x40ae10 bug report
        Bytes::op(0xE7)
            .str("Ann")
            .u8(1)
            .u8(2)
            .str("c")
            .u32(9)
            .u8(0)
            .done(), // 0x40afc0
        Bytes::op(0xE8).str("a").str("d").str("x").str("c").done(), // 0x40b1d0
        vec![0xF0],
        Bytes::op(0xF1).u16(1).done(),
        Bytes::op(0xF2)
            .u8(0)
            .u8(1)
            .str("Ann")
            .str("c")
            .str("t")
            .done(), // 0x40b720 name
        Bytes::op(0xF2)
            .u8(1)
            .u8(1)
            .str("Ann")
            .str("c")
            .str("t")
            .u32(9)
            .done(), // statement
        Bytes::op(0xF2).u8(2).u8(1).str("Ann").str("c").done(), // bot
    ];
    for b in &sites {
        parse(b);
    }
}

/// `0x96` (0x4073f0 / 0x4077a0 / 0x407c50): receiver for 6, 10, 14, 18; channel for 7, 8,
/// 13, 17; text only otherwise. Modes come back as the 7.72 numbers the game uses.
#[test]
fn client_talk_modes_map_back() {
    for (mode, core) in [
        (1u8, 1u8),
        (2, 2),
        (3, 3),
        (9, 6),
        (11, 8),
        (12, 9),
        (16, 13),
    ] {
        let GamePacket::Say(s) = parse(&Bytes::op(0x96).u8(mode).str("hi").done()) else {
            panic!()
        };
        assert_eq!(
            (s.speak_class, s.text.as_str()),
            (core, "hi"),
            "mode {mode}"
        );
    }
    let GamePacket::Say(s) = parse(&Bytes::op(0x96).u8(4).str("hi").done()) else {
        panic!()
    };
    assert_eq!(s.speak_class, tfs_rust_net::talk_modes::TALK_TO_NPC);
    for (mode, core) in [(6u8, 4u8), (10, 7), (14, 11), (18, 15)] {
        let GamePacket::Say(s) = parse(&Bytes::op(0x96).u8(mode).str("Ann").str("hi").done())
        else {
            panic!()
        };
        assert_eq!(
            (s.speak_class, s.receiver.as_str()),
            (core, "Ann"),
            "mode {mode}"
        );
    }
    for (mode, core) in [(7u8, 5u8), (8, 5), (13, 10), (17, 14)] {
        let GamePacket::Say(s) = parse(&Bytes::op(0x96).u8(mode).u16(9).str("hi").done()) else {
            panic!()
        };
        assert_eq!((s.speak_class, s.channel_id), (core, 9), "mode {mode}");
    }
}

/// `0xA1` / `0xA2` `u32 id; u32 seq` (0x408f20 / 0x4090f0); the server's cancel `0xA3` echoes
/// the last sequence it read, and the client clears its target only for 0 or its current
/// counter (0x4122d0).
#[test]
fn attack_sequence_and_cancel() {
    assert!(matches!(
        parse(&Bytes::op(0xA1).u32(0x4000_0001).u32(41).done()),
        GamePacket::Attack {
            creature_id: 0x4000_0001,
            sequence: 41
        }
    ));
    assert!(matches!(
        parse(&Bytes::op(0xA2).u32(0x1000_0002).u32(42).done()),
        GamePacket::Follow {
            creature_id: 0x1000_0002,
            sequence: 42
        }
    ));
    check(
        codec().encode_clear_target(0),
        Bytes::op(0xA3).u32(0).done(),
    );
    check(
        codec().encode_clear_target(42),
        Bytes::op(0xA3).u32(42).done(),
    );
}

/// `0xF2` reports (0x40b720): name (translation), statement (translation, u32 id), bot.
#[test]
fn player_reports_parse() {
    let GamePacket::RuleViolationReport(r) = parse(
        &Bytes::op(0xF2)
            .u8(1)
            .u8(4)
            .str("Ann")
            .str("spam")
            .str("")
            .u32(77)
            .done(),
    ) else {
        panic!()
    };
    assert_eq!((r.report_type, r.report_reason), (1, 4));
    assert_eq!(
        (r.target_name.as_str(), r.comment.as_str()),
        ("Ann", "spam")
    );
    assert_eq!(r.statement_id, Some(77));
}

/// NPC trade from the client: `0x79 u16; u8`, `0x7A u16; u8; u8; u8; u8`, `0x7B u16; u8; u8;
/// u8` (0x405560 / 0x405710 / 0x4058f0).
#[test]
fn npc_trade_client_packets() {
    let GamePacket::PlayerPurchase {
        item_id,
        count,
        amount,
        ignore_cap,
        in_backpacks,
    } = parse(&Bytes::op(0x7A).u16(VIAL).u8(10).u8(5).u8(1).u8(0).done())
    else {
        panic!()
    };
    assert_eq!(
        (item_id, count, amount, ignore_cap, in_backpacks),
        (VIAL, 10, 5, true, false)
    );
    let GamePacket::PlayerSale {
        item_id,
        count,
        amount,
        ignore_equipped,
    } = parse(&Bytes::op(0x7B).u16(2389).u8(0).u8(2).u8(1).done())
    else {
        panic!()
    };
    assert_eq!(
        (item_id, count, amount, ignore_equipped),
        (2389, 0, 2, true)
    );
}

// ---------------------------------------------------------------------------------------
// 8.0 (gates that start at 7.8-8.0, shared with 8.60)
// ---------------------------------------------------------------------------------------

/// The 8.0 codec keeps its own bytes: no emblem or unpassable, `u16` capacity, `0x6A`
/// without a stack position, 32 GM bytes; outfit addons, `u16` icons, quest log and the
/// death dialog are the same functions as 8.60.
#[test]
fn v800_keeps_its_layouts() {
    let c = Codec::from_version(ProtocolVersion::V800).unwrap();
    let mut m = NetworkMessage::new();
    c.write_add_creature(&mut m, &rat(true));
    assert_eq!(
        m.into_bytes(),
        Bytes::default()
            .u16(0x62)
            .u32(0x4000_0001)
            .u8(100)
            .u8(2)
            .u16(21)
            .raw(&[0, 0, 0, 0, 0])
            .u8(0)
            .u8(0)
            .u16(220)
            .u8(0)
            .u8(0)
            .done()
    );
    let s = c.encode_player_stats(&stats()).into_bytes();
    assert_eq!(&s[5..7], &470u16.to_le_bytes());
    assert_eq!(s.len(), 1 + 2 + 2 + 2 + 4 + 2 + 1 + 2 + 2 + 1 + 1 + 1 + 2);
    assert_eq!(
        c.encode_add_tile_item(Position::new(1, 2, 7), 3, item(BACKPACK), false)
            .into_bytes(),
        Bytes::op(0x6A).pos(1, 2, 7).u16(BACKPACK).done()
    );
    let gm = c.encode_self_appear_login(1, 50, false, true).into_bytes();
    assert_eq!(gm.len(), 8 + 1 + 32);
    assert_eq!(
        send_outfit_window_800(&knight().outfit, &[(131, "Knight", 3)]).into_bytes(),
        Bytes::op(0xC8)
            .u16(131)
            .raw(&[78, 69, 58, 76, 3])
            .u8(1)
            .u16(131)
            .str("Knight")
            .u8(3)
            .done()
    );
    assert!(ProtocolVersion::V800.caps().icons_u16);
    assert!(ProtocolVersion::V800.caps().quest_log && ProtocolVersion::V800.caps().death_dialog);
}
