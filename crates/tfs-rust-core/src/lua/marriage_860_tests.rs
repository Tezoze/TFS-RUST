//! The 8.5 marriage actions (`data/versions/860/npc/lib/marriage.lua`) run against a lent
//! world: the ceremony engraves both wedding rings and binds the couple; a divorce at
//! Brewster breaks both rings.

use std::path::Path;
use std::sync::Arc;

use slotmap::Key;
use tfs_rust_common::{DataPaths, ItemTypeId, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_lua::LuaRuntime;
use tfs_rust_lua::actions::load_data_lib;

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::item::Item;
use crate::test_support::{insert_player, minimal_world, test_player};

const WEDDING_RING: u16 = 3004;
const ENGRAVED_RING: u16 = 9585;
const BROKEN_RING: u16 = 9593;
const OUTFIT_BOX: u16 = 9586;
const SPOUSE: u32 = 8500;

const CEREMONY: &str = r#"
local npc = {}
function npc:say(text) LAST = text end
function npc:getPosition() return Player(BRIDE):getPosition() end
local bride, groom = Player(BRIDE), Player(GROOM)
local vars = { message = "marriage", text = "", topic = 0 }
NpcSharedActions.marriage_start(npc, bride, vars)
Game.setStorageValue(1, vars.topic)
NpcSharedActions.marriage_vow(npc, bride, vars)
local heart = { message = "my heart belongs to Bride", text = "", topic = 0 }
NpcSharedActions.marriage_heart(npc, groom, heart)
NpcSharedActions.marriage_wed(npc, groom, heart)
Game.setStorageValue(2, string.find(LAST, "bound together for eternity") and 1 or 0)
"#;

const DIVORCE: &str = r#"
local npc = {}
function npc:say(text) LAST = text end
local vars = { message = "yes", text = "", topic = 1303 }
NpcSharedActions.divorce(npc, Player(GROOM), vars)
Game.setStorageValue(3, string.find(LAST, "free soul") and 1 or 0)
"#;

fn lua_id(cid: CreatureId) -> u64 {
    tfs_rust_lua::lua_creature_id::to_lua(cid.data().as_ffi())
}

fn hold(world: &mut GameWorld, cid: CreatureId, slot: u8, id: u16) {
    let iid = world.items.insert(Item::new_single(ItemTypeId(id)));
    world
        .internal_add_item_to_inventory_slot(cid, slot, iid)
        .expect("held");
}

fn held(world: &GameWorld, cid: CreatureId, slot: u8) -> Option<(u16, String)> {
    let p = world.creatures.player(cid)?;
    let iid = p.equipment_slots[usize::from(slot) - 1]?;
    let item = world.items.get(iid)?;
    Some((item.item_type.get(), item.description().to_string()))
}

fn storage(world: &GameWorld, cid: CreatureId, key: u32) -> i32 {
    world.player_get_storage(cid, key)
}

#[test]
fn ceremony_engraves_both_rings_and_divorce_breaks_them() {
    crate::lua::scope::register_lua_mutation_hooks();
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(&data, ProtocolVersion::V860))
        .expect("data paths");
    load_data_lib(&runtime, &data).expect("data lib");
    runtime.register_data_lib_native().expect("native lib");
    runtime
        .load_npc_lib(&data.join("npc/lib"))
        .expect("npc lib");

    let mut world = minimal_world();
    world.items_db = Arc::new(
        ItemDatabase::load_version(&data, tfs_rust_common::ProtocolVersion::V860).expect("catalog"),
    );
    let mut bride = test_player("Bride", Position::new(50, 50, 7));
    bride.guid = tfs_rust_common::PlayerGuid::new(11);
    let mut groom = test_player("Groom", Position::new(51, 50, 7));
    groom.guid = tfs_rust_common::PlayerGuid::new(12);
    let bride = insert_player(&mut world, bride);
    let groom = insert_player(&mut world, groom);
    world.player_by_name.insert("Bride".into(), bride);
    world.player_by_name.insert("Groom".into(), groom);
    world
        .player_by_guid
        .insert(tfs_rust_common::PlayerGuid::new(11), bride);
    world
        .player_by_guid
        .insert(tfs_rust_common::PlayerGuid::new(12), groom);
    for cid in [bride, groom] {
        hold(&mut world, cid, 6, WEDDING_RING);
        hold(&mut world, cid, 5, OUTFIT_BOX);
    }

    let script = CEREMONY
        .replace("BRIDE", &lua_id(bride).to_string())
        .replace("GROOM", &lua_id(groom).to_string());
    tfs_rust_lua::with_lua_world(&mut world, true, true, || {
        runtime.exec_chunk("ceremony", &script)
    })
    .expect("ceremony runs");

    assert_eq!(world.get_global_storage(1), Some(5), "the 7.72 question");
    assert_eq!(world.get_global_storage(2), Some(1), "Lynda's last line");
    for (cid, spouse) in [(bride, 12), (groom, 11)] {
        let (ring, text) = held(&world, cid, 6).expect("ring");
        assert_eq!(ring, ENGRAVED_RING);
        assert!(
            text.starts_with("Bride & Groom forever - married on "),
            "{text}"
        );
        assert!(
            held(&world, cid, 5).is_none(),
            "the outfit box is handed over"
        );
        assert_eq!(storage(&world, cid, SPOUSE), spouse);
    }

    // Brewster takes the gold carried, not bank gold: 50 platinum coins in the free hand.
    let coins = world.items.insert(Item::new(ItemTypeId(3035), 50));
    world
        .internal_add_item_to_inventory_slot(groom, 5, coins)
        .expect("coins");
    let script = DIVORCE.replace("GROOM", &lua_id(groom).to_string());
    tfs_rust_lua::with_lua_world(&mut world, true, true, || {
        runtime.exec_chunk("divorce", &script)
    })
    .expect("divorce runs");
    assert_eq!(world.get_global_storage(3), Some(1));
    for cid in [bride, groom] {
        let (ring, text) = held(&world, cid, 6).expect("ring");
        assert_eq!(ring, BROKEN_RING);
        assert!(text.is_empty(), "the engraving goes");
        assert_eq!(storage(&world, cid, SPOUSE), -1);
    }
}
