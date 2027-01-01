use super::*;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
    insert_spectator_player, test_player,
};
use tfs_rust_common::enums::ZoneType;
use tfs_rust_common::game_packet::SetOutfitPayload;
use tfs_rust_common::{ConnId, PlayerSex, Position, ProtocolVersion};
use tfs_rust_content::mounts::MountDatabase;
use tfs_rust_content::outfits::OutfitDatabase;
use tfs_rust_net::Codec;

const CONN: ConnId = ConnId(1);
const FIELD: Position = Position {
    x: 100,
    y: 100,
    z: 7,
};
const ZONE: Position = Position {
    x: 101,
    y: 100,
    z: 7,
};
const QUEEN: (u8, u16) = (1, 368);
const BIRD: (u8, u16) = (2, 369);

/// A premium knight with the first two mounts, and a protection zone beside them.
fn world(version: ProtocolVersion) -> (GameWorld, CreatureId) {
    let mut world = beat_driven_test_world();
    world.codec = Codec::from_version(version).expect("codec");
    let list = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/versions/1098/XML/");
    let file = |name: &str| std::path::PathBuf::from(format!("{list}{name}"));
    world.outfits_db =
        std::sync::Arc::new(OutfitDatabase::load(&file("outfits.xml")).expect("outfits"));
    world.mounts_db =
        std::sync::Arc::new(MountDatabase::load(&file("mounts.xml")).expect("mounts"));
    for pos in [FIELD, ZONE] {
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    }
    let zone = world.map.get_tile_mut(ZONE).expect("tile");
    zone.body_mut().zone = ZoneType::Protection;
    let mut hero = test_player("Hero", FIELD);
    hero.sex = PlayerSex::Male;
    hero.base.outfit.look_type = 128;
    hero.premium_ends_at = u32::MAX;
    let cid = insert_spectator_player(&mut world, CONN, hero);
    world.clock.server_ms = 100_000;
    for (id, _) in [QUEEN, BIRD] {
        assert!(world.player_set_mount_owned(cid, id, true));
    }
    (world, cid)
}

fn sent(world: &mut GameWorld, opcode: u8) -> Vec<Vec<u8>> {
    let packets = world.sessions.outgoing.remove(&CONN).unwrap_or_default();
    let mut found: Vec<Vec<u8>> = packets.into_iter().map(|p| p.to_vec()).collect();
    found.retain(|p| p.first() == Some(&opcode));
    found
}

fn choose(world: &mut GameWorld, cid: CreatureId, look_mount: u16) {
    let look = SetOutfitPayload {
        look_type: 128,
        look_head: 1,
        look_body: 2,
        look_legs: 3,
        look_feet: 4,
        look_addons: 0,
        look_mount,
    };
    world.player_change_outfit(CONN, cid, look);
}

fn ridden(world: &GameWorld, cid: CreatureId) -> i32 {
    world.creatures.player(cid).unwrap().base.outfit.look_mount
}

fn speed(world: &GameWorld, cid: CreatureId) -> i32 {
    world.creatures.player(cid).unwrap().base.var_speed
}

#[test]
fn riding_changes_look_and_speed_and_back() {
    let (mut w, cid) = world(ProtocolVersion::V1098);
    choose(&mut w, cid, QUEEN.1);
    assert_eq!(ridden(&w, cid), 0, "choosing one on foot is not riding it");
    sent(&mut w, 0x8E);

    w.player_toggle_mount(cid, true);
    assert_eq!((ridden(&w, cid), speed(&w, cid)), (368, 20));
    let look = sent(&mut w, 0x8E);
    assert_eq!(look[0][look[0].len() - 2..], QUEEN.1.to_le_bytes());

    // Another mount while riding: the same speed, not twice.
    choose(&mut w, cid, BIRD.1);
    assert_eq!((ridden(&w, cid), speed(&w, cid)), (369, 20));

    // Not within 3 seconds.
    w.player_toggle_mount(cid, false);
    assert_eq!(ridden(&w, cid), 369);
    w.clock.server_ms += TOGGLE_WAIT_MS;
    w.player_toggle_mount(cid, false);
    assert_eq!((ridden(&w, cid), speed(&w, cid)), (0, 0));
}

#[test]
fn the_window_lists_the_mounts_owned() {
    let (mut w, cid) = world(ProtocolVersion::V1098);
    choose(&mut w, cid, BIRD.1);
    sent(&mut w, 0);
    w.player_request_outfit(CONN, cid);
    let window = sent(&mut w, 0xC8).remove(0);
    // Look 128 with its colours and addons, then the mount chosen.
    assert_eq!(window[1..10], [128, 0, 1, 2, 3, 4, 0, 113, 1]);
    let mut end = vec![2, 112, 1, 11, 0];
    end.extend(b"Widow Queen");
    end.extend([113, 1, 11, 0]);
    end.extend(b"Racing Bird");
    assert!(window.ends_with(&end));
}

#[test]
fn a_protection_zone_takes_the_mount_until_the_player_leaves_it() {
    let (mut w, cid) = world(ProtocolVersion::V1098);
    choose(&mut w, cid, QUEEN.1);
    w.player_toggle_mount(cid, true);
    w.move_creature_772(cid, ZONE);
    assert_eq!((ridden(&w, cid), speed(&w, cid)), (0, 0));
    w.clock.server_ms += TOGGLE_WAIT_MS;
    w.player_toggle_mount(cid, true);
    assert_eq!(ridden(&w, cid), 0, "nobody gets on in a protection zone");
    w.move_creature_772(cid, FIELD);
    assert_eq!((ridden(&w, cid), speed(&w, cid)), (368, 20));
}

#[test]
fn only_what_the_character_owns_and_may_use() {
    let (mut w, cid) = world(ProtocolVersion::V1098);
    // Not owned: nothing of the choice is taken.
    choose(&mut w, cid, 370);
    assert!(w.player_current_mount(cid).is_none());
    // Without premium the premium mount stays in the stable.
    choose(&mut w, cid, QUEEN.1);
    w.creatures.player_mut(cid).unwrap().premium_ends_at = 0;
    w.player_toggle_mount(cid, true);
    assert_eq!(ridden(&w, cid), 0);
    w.creatures.player_mut(cid).unwrap().premium_ends_at = u32::MAX;
    w.player_toggle_mount(cid, true);
    assert_eq!(ridden(&w, cid), 368);
    // Taken away while riding.
    assert!(w.player_set_mount_owned(cid, QUEEN.0, false));
    assert_eq!((ridden(&w, cid), speed(&w, cid)), (0, 0));
    assert!(w.player_current_mount(cid).is_none());
    assert!(!w.player_set_mount_owned(cid, 255, true), "no such mount");
}

#[test]
fn owned_mounts_are_where_tfs_keeps_them() {
    let (mut w, cid) = world(ProtocolVersion::V1098);
    assert!(w.player_set_mount_owned(cid, 32, true));
    assert_eq!(w.player_get_storage(cid, 10_002_001), 0b11);
    assert_eq!(w.player_get_storage(cid, 10_002_002), 1);
}

#[test]
fn older_clients_have_no_mounts() {
    for version in [ProtocolVersion::V772, ProtocolVersion::V860] {
        let (mut w, cid) = world(version);
        choose(&mut w, cid, QUEEN.1);
        w.player_toggle_mount(cid, true);
        assert_eq!((ridden(&w, cid), speed(&w, cid)), (0, 0), "{version:?}");
    }
}
