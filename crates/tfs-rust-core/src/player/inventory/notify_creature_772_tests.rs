//! Expiry of body objects: 7.72 `Delete` (`operate.c:1130`) and `NotifyCreature`.

use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::{ConnId, ItemTypeId, Position};

use crate::creature::CreatureKind;
use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::inventory::InventorySlot;
use crate::item::Item;
use crate::test_support::{
    ensure_walkable_tile, insert_player, load_items_db_for, minimal_world, test_player,
};

const MAGIC_LIGHT_WAND: u16 = 3047;
const SWORD_RING_ACTIVE: u16 = 3094;

/// A world with the 772 item data, one player on `pos` with connection 1.
fn world_with_player(pos: Position) -> (GameWorld, CreatureId) {
    let mut world = minimal_world();
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    world.items_db = Arc::new(load_items_db_for(&data).expect("772 items.ron"));
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let cid = insert_player(&mut world, test_player("Wearer", pos));
    world.register_conn_mapping(ConnId(1), cid);
    (world, cid)
}

/// Put an object of `type_id` on in `slot`, as a finished move leaves it, and start it.
fn dress(world: &mut GameWorld, cid: CreatureId, slot: u8, type_id: u16) -> ItemId {
    let iid = world.items.insert(Item::new_single(type_id));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(slot).expect("body slot");
        p.equipment_slots[idx] = Some(iid);
    }
    if let Some(item) = world.items.get_mut(iid) {
        item.parent = Some(Cylinder::Inventory {
            player_id: cid,
            slot,
        });
    }
    world.apply_equip_item_abilities(cid, iid, slot);
    world.update_player_items_light(cid, true);
    world.start_decay(iid);
    iid
}

fn expire_all(world: &mut GameWorld) {
    let expired = world.decay.tick(u64::MAX);
    assert!(!expired.is_empty(), "something expires");
    world.process_decay_expiry(&expired);
}

fn sent(world: &GameWorld, conn: ConnId) -> Vec<Arc<[u8]>> {
    world
        .sessions
        .outgoing
        .get(&conn)
        .cloned()
        .unwrap_or_default()
}

fn opcodes(world: &GameWorld, conn: ConnId) -> Vec<u8> {
    sent(world, conn)
        .iter()
        .filter_map(|p| p.first().copied())
        .collect()
}

/// A burnt-out wand in the hand announces the creature light (`NotifyCreature` with a
/// `LIGHT` type, `operate.c:577-586`) and the player's light goes out.
#[test]
fn expired_light_wand_in_hand_announces_light_off() {
    let (mut world, cid) = world_with_player(Position::new(100, 100, 7));
    let slot = InventorySlot::Right as u8;
    dress(&mut world, cid, slot, MAGIC_LIGHT_WAND);
    let lit = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.items_light.level,
        _ => panic!("player"),
    };
    assert_eq!(lit, 8);
    world.sessions.outgoing.clear();

    expire_all(&mut world);

    let ops = opcodes(&world, ConnId(1));
    let slot_clear = ops.iter().position(|&o| o == 0x79).expect("slot clear");
    let light = ops.iter().position(|&o| o == 0x8D).expect("creature light");
    assert!(slot_clear < light, "slot, then light: {ops:02X?}");
    let level = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.items_light.level,
        _ => panic!("player"),
    };
    assert_eq!(level, 0, "the wand's light is gone");
}

/// Before 7.6 a carried item gives white light, 215, as the light spell does.
#[test]
fn carried_light_has_a_colour_only_since_7_6() {
    for (white, color) in [(true, 215), (false, 209)] {
        let (mut world, cid) = world_with_player(Position::new(100, 100, 7));
        world.mechanics.profile.white_item_light = white;
        dress(
            &mut world,
            cid,
            InventorySlot::Right as u8,
            MAGIC_LIGHT_WAND,
        );
        let light = world.player_creature_light(cid);
        assert_eq!((light.level, light.color), (8, color));
    }
}

/// An offered ring that expires cancels the trade (`Delete`: `NotifyTrades`).
#[test]
fn expired_offered_ring_cancels_trade() {
    let pos = Position::new(100, 100, 7);
    let (mut world, cid) = world_with_player(pos);
    let partner_pos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, partner_pos, ItemTypeId(100));
    let mut partner = test_player("Partner", partner_pos);
    partner.guid = tfs_rust_common::PlayerGuid::new(77);
    let partner = insert_player(&mut world, partner);
    world.register_conn_mapping(ConnId(2), partner);

    let ring = dress(
        &mut world,
        cid,
        InventorySlot::Ring as u8,
        SWORD_RING_ACTIVE,
    );
    world
        .internal_start_trade(cid, partner, ring, None)
        .expect("ring offered");
    world.sessions.outgoing.clear();

    expire_all(&mut world);

    assert!(world.items.get(ring).is_none());
    assert!(world.trades.sides.is_empty(), "the trade is gone");
    let cancelled = sent(&world, ConnId(1))
        .iter()
        .any(|p| p.windows(16).any(|w| w == b"Trade cancelled."));
    assert!(cancelled, "the trader reads \"Trade cancelled.\"");
}

/// An expired sword ring clears its slot before the skills and the player data
/// (`Delete` then `NotifyChangeInventory`, `cract.c:723-727`).
#[test]
fn expired_sword_ring_sends_slot_before_skills_and_data() {
    let (mut world, cid) = world_with_player(Position::new(100, 100, 7));
    dress(
        &mut world,
        cid,
        InventorySlot::Ring as u8,
        SWORD_RING_ACTIVE,
    );
    let boosted = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.dact_skills,
        _ => panic!("player"),
    };
    assert!(boosted.contains(&4), "sword ring boosts");
    world.sessions.outgoing.clear();

    expire_all(&mut world);

    let ops = opcodes(&world, ConnId(1));
    let at = |op: u8| ops.iter().position(|&o| o == op);
    let (slot, skills, data) = (at(0x79), at(0xA1), at(0xA0));
    assert!(
        slot.is_some() && skills.is_some() && data.is_some(),
        "{ops:02X?}"
    );
    assert!(
        slot < skills && skills < data,
        "0x79, then 0xA1, then 0xA0: {ops:02X?}"
    );
    assert_eq!(ops.iter().filter(|&&o| o == 0xA0).count(), 1, "{ops:02X?}");
    let after = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.dact_skills,
        _ => panic!("player"),
    };
    assert!(after.iter().all(|&d| d == 0), "the boost is gone");
}
