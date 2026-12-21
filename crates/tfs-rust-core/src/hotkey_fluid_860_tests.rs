//! A hotkey use of a fluid container finds the vial by the fluid byte the client sends back.
//! The 8.60 client got the CipSoft fluid type with the item (`ItemPackets800::V860`) and
//! returns it, so mana (10) and wine (2) are told apart; the 8.0 client returns the colour
//! byte, which both share (purple 2 -> `reverseFluidMap` mana).
//!
//! 8.60 heals with potions, which are plain stackable items and carry no fluid byte. Manafluid
//! is obsolete from 8.1 and no NPC sells it, but vials of it still exist (old stock, the
//! potion stands' respawns), and every pair of fluids that share an 8.0 colour (wine and
//! mana, lemonade and urine, ...) would mix up the same way.

use std::collections::HashMap;
use std::sync::Arc;

use tfs_rust_common::{ItemTypeId, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::otb::ItemType;

use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::test_support::{insert_player, pickup_item_type, test_player};
use crate::test_world::support::{ensure_walkable_tile, minimal_world};

const VIAL: ItemTypeId = ItemTypeId(2874);
const LEFT_HAND: u8 = 6;
const RIGHT_HAND: u8 = 5;
const WINE: u16 = 2;
const MANA: u16 = 10;

fn world_with_two_vials(version: ProtocolVersion) -> (GameWorld, CreatureId, ItemId, ItemId) {
    let mut world = minimal_world();
    world.codec = tfs_rust_net::Codec::from_version(version).expect("codec");
    let mut vial: ItemType = pickup_item_type(VIAL);
    vial.group = ItemType::GROUP_FLUID;
    world.items_db = Arc::new(ItemDatabase {
        items: HashMap::from([(VIAL, vial)]),
        client_to_server: HashMap::new(),
    });
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(102));
    let cid = insert_player(&mut world, test_player("Drinker", pos));
    let wine = world.items.insert(Item::new(VIAL, WINE));
    world
        .internal_add_item_to_inventory_slot(cid, RIGHT_HAND, wine)
        .expect("right hand");
    let mana = world.items.insert(Item::new(VIAL, MANA));
    world
        .internal_add_item_to_inventory_slot(cid, LEFT_HAND, mana)
        .expect("left hand");
    (world, cid, wine, mana)
}

#[test]
fn hotkey_on_860_finds_the_vial_by_its_fluid_type() {
    let (world, cid, wine, mana) = world_with_two_vials(ProtocolVersion::V860);
    assert_eq!(
        world.resolve_hotkey_use_item(cid, VIAL.0, 10),
        Some(mana),
        "the 8.60 client sends back 10 for mana"
    );
    assert_eq!(world.resolve_hotkey_use_item(cid, VIAL.0, 2), Some(wine));
}

#[test]
fn hotkey_on_800_reads_the_colour_byte() {
    let (world, cid, _wine, mana) = world_with_two_vials(ProtocolVersion::V800);
    // Purple 2 is mana in the 8.0 `reverseFluidMap`: the 8.0 client cannot ask for wine.
    assert_eq!(world.resolve_hotkey_use_item(cid, VIAL.0, 2), Some(mana));
}
