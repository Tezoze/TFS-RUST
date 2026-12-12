//! A 7.72 client follows its own step off a field where it stands past the tenth object.
//!
//! `sending.cc:658-694` `SendMoveCreature` treats such an origin as not visible and sends
//! `SendAddField` (`0x6A`) at the destination; the `0xFFFF` + id move form is unknown to
//! the 7.72 client.

use tfs_rust_common::{Position, ProtocolVersion};
use tfs_rust_net::Codec;
use tfs_rust_net::creature_encode::AddCreatureWire;
use tfs_rust_net::creature_known::KnownCreatureTable;
use tfs_rust_net::map_description::{
    ItemStack, TileContent, send_map_description_packet, send_notify_go, send_update_tile,
};
use tfs_rust_parity::client_model::{ClientModel, ObjectKind, ObjectKinds, StackClass};

/// The lab's first player has character id 1.
const PLAYER: u32 = 1;
const GROUND: u16 = 0x0673;
const TOP: u16 = 0x0700;

fn item(client_id: u16) -> ItemStack {
    ItemStack {
        client_id,
        count: 1,
        stackable: false,
        is_splash_or_fluid: false,
        is_animation: false,
    }
}

/// Ground, then nine top objects when `buried`, then the player when `with_player`.
fn field(buried: bool, with_player: bool) -> TileContent {
    let mut tile = TileContent {
        ground: Some(item(GROUND)),
        cip_map_order: true,
        ..TileContent::default()
    };
    if buried {
        tile.top_items = (0..9).map(|_| item(TOP)).collect();
    }
    if with_player {
        *tile.creature_slot() = AddCreatureWire {
            id: PLAYER,
            name: "p1".to_owned(),
            direction: 1,
            ..AddCreatureWire::default()
        };
    }
    tile
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn kinds() -> ObjectKinds {
    let mut kinds = ObjectKinds::default();
    let plain = |class| ObjectKind {
        class,
        data_byte: false,
    };
    kinds.insert(GROUND, plain(StackClass::Bank));
    kinds.insert(TOP, plain(StackClass::Top));
    kinds
}

/// Log in on `origin`, get buried under nine top objects, then step east with `step`.
fn replay(step: impl FnOnce(&Codec, &mut KnownCreatureTable) -> Vec<u8>) -> Vec<String> {
    let codec = Codec::from_version(ProtocolVersion::V772).expect("772");
    let origin = Position::new(100, 100, 7);
    let at = |x: i32, y: i32, z: i32| (x, y, z) == (100, 100, 7);
    let mut known = KnownCreatureTable::default();
    let mut can_see = |_id: u32| true;

    let login = send_map_description_packet(
        &codec,
        origin,
        origin,
        &mut |x, y, z| Some(field(false, at(x, y, z))),
        &mut known,
        &mut can_see,
        false,
    );
    let buried = send_update_tile(
        &codec,
        origin,
        Some(&field(true, true)),
        &mut known,
        &mut can_see,
        false,
    );
    let moved = step(&codec, &mut known);

    let kinds = kinds();
    let mut model = ClientModel::new(&kinds, &["p1".to_owned()]);
    model.feed(0, &hex(login.as_bytes()));
    model.feed(1, &hex(buried.as_bytes()));
    model.feed(2, &hex(&moved));
    model.problems().to_vec()
}

#[test]
fn client_follows_own_step_off_a_deep_field() {
    let problems = replay(|codec, known| {
        let orig = Position::new(100, 100, 7);
        let dest = Position::new(101, 100, 7);
        let mut can_see = |_id: u32| true;
        send_notify_go(
            codec,
            orig,
            dest,
            10,
            PLAYER,
            &mut |x, y, z| {
                Some(match (x, y, z) {
                    (100, 100, 7) => field(true, false),
                    (101, 100, 7) => field(false, true),
                    _ => field(false, false),
                })
            },
            known,
            &mut can_see,
            false,
        )
        .into_bytes()
    });
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The by-id move the 7.72 client does not know, to show the replay catches it.
#[test]
fn client_cannot_follow_by_id_move() {
    let problems = replay(|_, _| {
        let mut b = vec![0x6D, 0xFF, 0xFF];
        b.extend_from_slice(&PLAYER.to_le_bytes());
        b.extend_from_slice(&[101, 0, 100, 0, 7]);
        b
    });
    assert!(!problems.is_empty());
}
