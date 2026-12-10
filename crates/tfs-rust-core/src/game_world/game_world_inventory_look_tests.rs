use super::*;
use crate::test_support::{insert_player, minimal_world, test_player};
use std::sync::Arc;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_content::vocations::{VocationDef, VocationFormula, VocationRegistry};

/// `data/defs/vocations.lua` sorcerer (id=1) — only the fields `player_look_description`
/// reads (`id`, `description`) need to be accurate; the rest are zeros for the test.
fn sorcerer_vocation_db() -> Arc<VocationRegistry> {
    let mut vocations = std::collections::HashMap::new();
    vocations.insert(
        1u16,
        VocationDef {
            id: 1,
            client_id: 3,
            name: "Sorcerer".into(),
            description: "a sorcerer".into(),
            from_vocation: 1,
            gain_cap: 0,
            gain_hp: 0,
            gain_mana: 0,
            gain_hp_ticks: 0,
            gain_hp_amount: 0,
            gain_mana_ticks: 0,
            gain_mana_amount: 0,
            mana_multiplier: 0.0,
            attack_speed_ms: 0,
            base_speed: 0,
            soul_max: 0,
            gain_soul_ticks: 0,
            allow_pvp: false,
            base_hp: 0,
            base_mana: 0,
            base_cap: 0,
            formula: VocationFormula::default(),
            skill_multipliers: [0.0; 7],
        },
    );
    Arc::new(VocationRegistry { vocations })
}

/// 772 decompile `operate.cc:1863-1872` — self look yields
/// `"You see yourself. You are a sorcerer."`.
#[test]
fn self_look_includes_vocation() {
    let mut world = minimal_world();
    world.vocations = sorcerer_vocation_db();
    let pos = Position::new(100, 100, 7);
    let mut viewer = test_player("Sorcerer Sample", pos);
    viewer.vocation_id = 1;
    viewer.level = 100;
    let viewer_cid = insert_player(&mut world, viewer);
    let msg = world.player_look_description(viewer_cid, viewer_cid);
    assert_eq!(msg, "You see yourself. You are a sorcerer.");
}

/// Self look with vocation 0 ⇒ `"You have no vocation."` (`player.cpp:103`).
#[test]
fn self_look_no_vocation() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let viewer_cid = insert_player(&mut world, test_player("Nobody", pos));
    let msg = world.player_look_description(viewer_cid, viewer_cid);
    assert_eq!(msg, "You see yourself. You have no vocation.");
}

/// 772 decompile `operate.cc:1873-1886` — other-player look yields
/// `"You see <Name> (Level <N>). He is a sorcerer."` for a male target.
#[test]
fn other_player_look_male() {
    let mut world = minimal_world();
    world.vocations = sorcerer_vocation_db();
    let pos = Position::new(100, 100, 7);
    let viewer_cid = insert_player(&mut world, test_player("Viewer", pos));
    let mut target = test_player("Sorcerer Sample", pos);
    target.vocation_id = 1;
    target.level = 100;
    // `test_player` defaults to `PlayerSex::Male` (test_support).
    let target_cid = insert_player(&mut world, target);
    let msg = world.player_look_description(viewer_cid, target_cid);
    assert_eq!(
        msg,
        "You see Sorcerer Sample (Level 100). He is a sorcerer."
    );
}

/// `PLAYERSEX_FEMALE` ⇒ "She" pronoun (`player.cpp:112-113`).
#[test]
fn other_player_look_female() {
    let mut world = minimal_world();
    world.vocations = sorcerer_vocation_db();
    let pos = Position::new(100, 100, 7);
    let viewer_cid = insert_player(&mut world, test_player("Viewer", pos));
    let mut target = test_player("Sorceress Sample", pos);
    target.vocation_id = 1;
    target.level = 100;
    target.sex = crate::creature::PlayerSex::Female;
    let target_cid = insert_player(&mut world, target);
    let msg = world.player_look_description(viewer_cid, target_cid);
    assert_eq!(
        msg,
        "You see Sorceress Sample (Level 100). She is a sorcerer."
    );
}

/// Other player with no vocation ⇒ `"<Pronoun> has no vocation."` (`player.cpp:123`).
#[test]
fn other_player_look_no_vocation() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let viewer_cid = insert_player(&mut world, test_player("Viewer", pos));
    let target_cid = insert_player(&mut world, test_player("RookSample", pos));
    let msg = world.player_look_description(viewer_cid, target_cid);
    assert_eq!(msg, "You see RookSample (Level 8). He has no vocation.");
}

/// 772 `operate.cc:1900-1927` guild membership clause.
#[test]
fn other_player_look_includes_guild_rank_and_nick() {
    let mut world = minimal_world();
    world.vocations = sorcerer_vocation_db();
    let pos = Position::new(100, 100, 7);
    let viewer_cid = insert_player(&mut world, test_player("Viewer", pos));
    let mut target = test_player("Guildie", pos);
    target.vocation_id = 1;
    target.level = 50;
    target.social.guild_name = "Test Guild".into();
    target.social.guild_rank = "Leader".into();
    target.social.guild_nick = "the nick".into();
    let target_cid = insert_player(&mut world, target);
    let msg = world.player_look_description(viewer_cid, target_cid);
    assert_eq!(
        msg,
        "You see Guildie (Level 50). He is a sorcerer. He is Leader of the Test Guild (the nick)."
    );
}

#[test]
fn self_look_guild_member_without_rank() {
    let mut world = minimal_world();
    world.vocations = sorcerer_vocation_db();
    let pos = Position::new(100, 100, 7);
    let mut viewer = test_player("Guildie", pos);
    viewer.vocation_id = 1;
    viewer.social.guild_name = "Test Guild".into();
    let viewer_cid = insert_player(&mut world, viewer);
    let msg = world.player_look_description(viewer_cid, viewer_cid);
    assert_eq!(
        msg,
        "You see yourself. You are a sorcerer. You are a member of the Test Guild."
    );
}

/// Helper: build a minimal `CreatureBase` for monster/npc look tests.
/// Reuses `test_player`'s `base` (fully constructed) and overrides the name.
fn creature_base_named(name: &str, pos: Position) -> crate::CreatureBase {
    let mut base = test_player("x", pos).base;
    base.name = name.into();
    base
}

/// Monster look uses `MonsterType::name_description` (TFS `Monster::getDescription`
/// `monster.h:62-64`; default `"a " + lowercase(name)` `monsters.cpp:860`).
/// `base.name` is "Dog" (capitalized from TFS XML) but `name_description` is "a dog".
#[test]
fn monster_look_uses_name_description() {
    use tfs_rust_content::monsters::{
        MonsterDatabase, MonsterDefenses, MonsterOutfit, MonsterType, MonsterTypeFlags,
    };

    let mut world = minimal_world();
    // Register "Dog" in the monster DB with `name_description = "a dog"`.
    let mut monsters = std::collections::HashMap::new();
    monsters.insert(
        "dog".into(),
        MonsterType {
            name: "Dog".into(),
            filename: "dog.xml".into(),
            name_description: "a dog".into(),
            race: "blood".into(),
            experience: 0,
            carry_strength: None,
            speed: 22,
            health_now: 20,
            health_max: 20,
            outfit: MonsterOutfit::default(),
            flags: MonsterTypeFlags::default(),
            mana_cost: 0,
            loot: Vec::new(),
            attack_spells: Vec::new(),
            defenses: MonsterDefenses {
                armor: None,
                defense: None,
                spells: Vec::new(),
                immunity_poison: false,
                immunity_fire: false,
                immunity_energy: false,
                immunity_life_drain: false,
                see_invisible: false,
                immunity_physical: false,
                immunity_paralyze: false,
                immunity_outfit: false,
            },
            max_summons: 0,
            summons: Vec::new(),
            talk_texts: Vec::new(),
        },
    );
    world.monsters_db = Arc::new(MonsterDatabase { monsters });

    // Insert a monster with `base.name = "Dog"` (as `spawn_monster` would set).
    let pos = Position::new(100, 100, 7);
    let monster_cid = world
        .creatures
        .insert(CreatureKind::Monster(crate::creature::Monster::new(
            creature_base_named("Dog", pos),
            pos,
        )));

    let viewer_cid = insert_player(&mut world, test_player("Viewer", pos));
    let msg = world.player_look_description(viewer_cid, monster_cid);
    assert_eq!(msg, "You see a dog.");
}

/// Monster not in `monsters_db` falls back to lowercased `base.name`
/// (matches 772 decompile `Target->Name` which is lowercase in `.mon` files).
#[test]
fn monster_look_falls_back_to_lowercase_name() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let monster_cid = world
        .creatures
        .insert(CreatureKind::Monster(crate::creature::Monster::new(
            creature_base_named("Cyclops", pos),
            pos,
        )));
    let viewer_cid = insert_player(&mut world, test_player("Viewer", pos));
    let msg = world.player_look_description(viewer_cid, monster_cid);
    assert_eq!(msg, "You see cyclops.");
}

/// NPC look uses `base.name` as-is (proper noun) — TFS `Npc::getDescription`
/// (`npc.cpp:365-371`); 772 decompile `operate.cc:1918`.
#[test]
fn npc_look_uses_name_as_is() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let npc_cid = world
        .creatures
        .insert(CreatureKind::Npc(crate::creature::Npc::placeholder(
            creature_base_named("Leeland", pos),
        )));
    let viewer_cid = insert_player(&mut world, test_player("Viewer", pos));
    let msg = world.player_look_description(viewer_cid, npc_cid);
    assert_eq!(msg, "You see Leeland.");
}

/// Food `item:remove` must work when `Item.parent` was never stamped (loot/corpse gap).
#[test]
fn lua_item_remove_repairs_missing_container_parent() {
    use crate::container::Container;
    use crate::item::Item;
    use slotmap::Key;
    use std::sync::Arc;
    use tfs_rust_content::otb::ItemType;

    let mut world = minimal_world();
    // Register meat as stackable so partial remove keeps the stack.
    let mut meat_ty = ItemType::default();
    meat_ty.id = 2666;
    meat_ty.server_id = 2666;
    meat_ty.flags = 1 << 7; // FLAG_STACKABLE — otb.rs
    {
        let mut db = (*world.items_db).clone();
        db.items.insert(ItemTypeId(2666), meat_ty);
        world.items_db = Arc::new(db);
    }

    let pos = Position::new(50, 50, 7);
    let cid = insert_player(&mut world, test_player("Eater", pos));

    let bp = world.items.insert(Item::new_single(1987));
    {
        let CreatureKind::Player(p) = world.creatures.get_mut(cid).expect("player") else {
            panic!("not player");
        };
        p.equipment_slots[2] = Some(bp);
    }
    if let Some(item) = world.items.get_mut(bp) {
        item.parent = Some(crate::cylinder::Cylinder::Inventory {
            player_id: cid,
            slot: 3,
        });
    }
    world.container_registry.register(Container::new(bp, 20));

    let meat = world.items.insert(Item::new(2666, 5));
    {
        let cont = world.container_registry.get_mut(bp).expect("bp");
        cont.add_item(meat).expect("add meat");
    }
    assert!(world.items.get(meat).unwrap().parent.is_none());

    let ok = world
        .lua_script_item_remove(meat.data().as_ffi(), 1)
        .expect("remove");
    assert!(ok);
    assert_eq!(world.items.get(meat).map(|i| i.count), Some(4));
    assert!(world.items.get(meat).unwrap().parent.is_some());
}

/// TFS `luaPlayerRemoveItem` (`luascript.cpp`) pushes a boolean.
/// Fishing `not player:removeItem(3976, 1)` must get `false`, not a Lua error.
#[test]
fn lua_player_remove_item_returns_false_when_short() {
    use slotmap::Key;

    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    let cid = insert_player(&mut world, test_player("Fisher", pos));
    let ok = world
        .lua_script_remove_item(cid.data().as_ffi(), ItemTypeId(3976), 1, -1, false)
        .expect("player exists");
    assert!(!ok, "missing worms must be false, not an error");
}

/// `item:transform(id, FLUID_NONE)` must empty the vial, not clamp to water (`FLUID_WATER=1`).
/// TFS `Item::setSubType` → `setFluidType(0)` (`item.cpp` ~367–371); `Game::transformItem`.
#[test]
fn lua_transform_empty_fluid_is_not_water() {
    use crate::item::Item;
    use slotmap::Key;
    use tfs_rust_common::ScriptContext;
    use tfs_rust_content::otb::ItemType;

    let mut world = minimal_world();
    let vial = ItemType {
        id: 2006,
        server_id: 2006,
        client_id: 2006,
        group: ItemType::GROUP_FLUID,
        ..ItemType::default()
    };
    {
        let mut db = (*world.items_db).clone();
        db.items.insert(ItemTypeId(2006), vial);
        world.items_db = Arc::new(db);
    }

    let mut item = Item::new(2006, 10);
    item.set_fluid_type(10);
    let iid = world.items.insert(item);
    world
        .lua_script_item_transform(iid.data().as_ffi(), ItemTypeId(2006), 0)
        .expect("transform");

    let it = world
        .items_db
        .items
        .get(&ItemTypeId(2006))
        .expect("vial type");
    let item = world.items.get(iid).expect("vial");
    assert_eq!(item.get_sub_type(it), 0, "empty fluid subtype");
    assert_eq!(item.wire_count_byte(it), 0, "wire must not send water=1");
    assert_eq!(item.count, 0);
    assert_eq!(item.fluid_type(), 0);
    assert_eq!(
        world
            .get_item_data(iid.data().as_ffi())
            .map(|d| d.fluid_type),
        Some(0)
    );
}

/// `player:addItem(1987, 1, false, 1, CONST_SLOT_BACKPACK)` — hydrate so
/// `container:addItem` is Container userdata (`firstlogin.lua`).
#[test]
fn add_item_full_backpack_hydrates_container_registry() {
    use crate::inventory::InventorySlot;
    use crate::test_support::{ensure_walkable_tile, insert_player, minimal_world, test_player};
    use slotmap::Key;
    use tfs_rust_common::{Position, ScriptContext};

    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let cid = insert_player(&mut world, test_player("Newbie", pos));
    let bag = world
        .lua_script_player_add_item_full(
            cid.data().as_ffi(),
            ItemTypeId(1987),
            1,
            1,
            false,
            InventorySlot::Backpack as u8,
        )
        .expect("addItem")
        .expect("backpack id");
    assert!(
        world.is_registered_container(bag),
        "backpack must be a registered Container"
    );
    let ham = world
        .lua_script_container_add_item(bag, ItemTypeId(2674), 1, -1, 0)
        .expect("addItem into backpack");
    assert!(ham.is_some(), "hydrated backpack accepts addItem");
}
