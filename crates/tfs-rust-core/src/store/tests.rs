use std::sync::Arc;

use tfs_rust_common::{ConnId, ItemTypeId, Position, ProtocolVersion};
use tfs_rust_content::mounts::{Mount, MountDatabase};
use tfs_rust_content::store::{StoreCategory, StoreOffer};

use super::*;
use crate::test_world::support::{
    insert_spectator_player, minimal_world, pickup_item_type, test_player,
};

const SWORD: u16 = 3264;

fn store_world() -> (GameWorld, CreatureId, PlayerGuid) {
    let mut w = minimal_world();
    w.codec = tfs_rust_net::Codec::from_version(ProtocolVersion::V1098).expect("codec");
    let items = &mut Arc::make_mut(&mut w.items_db).items;
    items.insert(ItemTypeId(SWORD), pickup_item_type(ItemTypeId(SWORD)));
    w.mounts_db = Arc::new(MountDatabase {
        mounts: vec![Mount {
            id: 3,
            client_id: 370,
            name: "War Bear".into(),
            speed: 20,
            premium: false,
        }],
    });
    let offer = |id, gives| StoreOffer {
        id,
        category: "All".into(),
        name: format!("Offer {id}"),
        description: String::new(),
        price: 10,
        icons: Vec::new(),
        gives,
    };
    w.store.catalogue = Arc::new(StoreCatalogue {
        categories: vec![StoreCategory {
            name: "All".into(),
            description: String::new(),
            icons: Vec::new(),
            parent: String::new(),
        }],
        offers: vec![
            offer(1, StoreGoods::Mount(3)),
            offer(
                2,
                StoreGoods::Item {
                    id: SWORD,
                    count: 3,
                },
            ),
            offer(3, StoreGoods::NameChange),
        ],
    });
    let mut p = test_player("Buyer", Position::new(100, 100, 7));
    p.guid = PlayerGuid::new(1);
    p.account_id = 1;
    let cid = insert_spectator_player(&mut w, ConnId(1), p);
    w.player_by_guid.insert(PlayerGuid::new(1), cid);
    (w, cid, PlayerGuid::new(1))
}

fn paid(offer: u64) -> StoreReply {
    StoreReply::Paid {
        offer,
        price: 10,
        new_name: None,
        result: Ok(CoinBalance::default()),
    }
}

#[test]
fn a_mount_is_handed_out_once_it_is_paid_and_then_refused() {
    let (mut w, cid, guid) = store_world();
    assert_eq!(w.start_store_purchase(cid, 1, None), Ok(()));
    assert!(!w.player_owns_mount(cid, 3), "not paid yet");
    assert!(
        w.start_store_purchase(cid, 1, None).is_err(),
        "still paying"
    );
    w.apply_store_reply(guid, paid(1));
    assert!(w.player_owns_mount(cid, 3));
    assert_eq!(
        w.start_store_purchase(cid, 1, None),
        Err("You already have this mount.".to_string())
    );
}

#[test]
fn what_was_not_paid_is_not_handed_out() {
    let (mut w, cid, guid) = store_world();
    let result = Err(requests::TOO_FEW.to_string());
    w.apply_store_reply(
        guid,
        StoreReply::Paid {
            offer: 1,
            price: 10,
            new_name: None,
            result,
        },
    );
    assert!(!w.player_owns_mount(cid, 3));
}

#[test]
fn items_go_to_the_store_inbox_which_stays_where_it_is() {
    let (mut w, cid, guid) = store_world();
    w.apply_store_reply(guid, paid(2));
    let inbox = w.get_player_inventory_item(cid, 11).expect("Store inbox");
    let contents = w.container_registry.get(inbox).expect("container");
    assert_eq!(contents.items.len(), 3);
    assert!(
        w.internal_remove_item_from_inventory_slot(cid, 11, inbox)
            .is_err()
    );
    assert!(w.player_holds_container_tree(cid, inbox));
    let sword = w
        .items
        .insert(crate::item::Item::new_single(ItemTypeId(SWORD)));
    let flags = crate::cylinder::CylinderFlags::NONE;
    assert!(
        w.container_query_add(inbox, 0, sword, 1, flags, Some(cid))
            .is_err()
    );
}

#[test]
fn a_new_name_is_asked_for_and_checked() {
    let (mut w, cid, guid) = store_world();
    assert_eq!(w.start_store_purchase(cid, 3, None), Ok(()));
    assert!(!w.store.paying.contains(&guid), "only asked");
    for bad in ["ab", "lower", "Two  Spaces", "A Bc", "Num3er", "McDonald"] {
        let name = Some(bad.to_string());
        assert!(w.start_store_purchase(cid, 3, name).is_err(), "{bad}");
    }
    let name = Some("Knight of Thais".to_string());
    assert_eq!(w.start_store_purchase(cid, 3, name), Ok(()));
    assert!(w.store.paying.contains(&guid));
}
