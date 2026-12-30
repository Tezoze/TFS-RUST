//! Tile, sight, type, vocation, house and guild reads, `doAreaCombat` and methods an owner
//! adds to `Party`, `Guild`, `Town` and `MonsterType`, run as Lua against a lent world.

use std::path::Path;
use std::sync::Arc;

use slotmap::Key;
use tfs_rust_common::{ItemTypeId, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::monsters::MonsterDatabase;
use tfs_rust_content::vocations::VocationRegistry;
use tfs_rust_lua::LuaRuntime;
use tfs_rust_lua::actions::load_data_lib;

use crate::CylinderFlags;
use crate::game_world::GameWorld;
use crate::house::House;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::party::Party;
use crate::test_support::{
    insert_monster, insert_player, lay_arena_tiles, minimal_world, test_player,
};

fn pos(x: u16, y: u16) -> Position {
    Position::new(x, y, 7)
}

fn bench() -> (LuaRuntime, GameWorld) {
    crate::lua::scope::register_lua_mutation_hooks();
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let runtime = LuaRuntime::new().expect("runtime");
    load_data_lib(&runtime, &data).expect("data lib");
    runtime.register_data_lib_native().expect("native lib");
    let mut world = minimal_world();
    let items = ItemDatabase::load_version(&data, ProtocolVersion::V772).expect("catalog");
    world.monsters_db =
        Arc::new(MonsterDatabase::load_dir(&data.join("monster"), &items).expect("monsters"));
    world.items_db = Arc::new(items);
    world.vocations =
        Arc::new(VocationRegistry::load(&data.join("defs/vocations.lua")).expect("vocations"));
    lay_arena_tiles(&mut world.map, 50, 50, 6, 7, ItemTypeId(100));
    (runtime, world)
}

fn run(runtime: &LuaRuntime, world: &mut GameWorld, script: &str) {
    tfs_rust_lua::with_lua_world(world, true, true, || {
        runtime.exec_chunk("type_reads", script)
    })
    .expect("script runs");
}

fn put(world: &mut GameWorld, item_type: u16, count: u16, at: Position) -> ItemId {
    let id = world.items.insert(Item::new(ItemTypeId(item_type), count));
    world
        .internal_add_item_to_tile(at, id, CylinderFlags::NO_LIMIT)
        .expect("placed")
}

/// A creature that stands on its tile.
fn stand(world: &mut GameWorld, cid: CreatureId, at: Position) -> u64 {
    world.map.register_creature_at(at, cid);
    tfs_rust_lua::lua_creature_id::to_lua(cid.data().as_ffi())
}

#[test]
fn tile_reads() {
    let (rt, mut w) = bench();
    let at = pos(50, 50);
    put(&mut w, 2118, 1, at);
    put(&mut w, 3031, 60, at);
    put(&mut w, 2853, 1, at);
    let rat = insert_monster(&mut w, "Rat", at, 27);
    stand(&mut w, rat, at);
    run(
        &rt,
        &mut w,
        r#"
        local t = Tile(Position(50, 50, 7))
        assert(t:getFieldItem():getId() == 2118)
        assert(Tile(Position(51, 50, 7)):getFieldItem() == nil)
        assert(t:getItemCount() == #t:getItems() and t:getItemCount() == 3)
        assert(t:getItemCountById(3031) == 60)
        assert(t:getItemCountById("gold coin") == 60)
        assert(t:getItemCountById(3264) == 0)
        assert(t:getTopVisibleCreature():getName() == "Rat")
        assert(Tile(Position(51, 50, 7)):getTopVisibleCreature() == nil)
        local gold = t:getItemById(3031)
        assert(t:getThing(t:getThingIndex(gold)):getId() == 3031)
        assert(t:getThingIndex(t:getTopVisibleCreature()) >= 0)
        assert(Tile(Position(51, 50, 7)):getThingIndex(gold) == -1)
        assert(t:getThingIndex("x") == nil)
        "#,
    );
}

#[test]
fn distance_and_sight() {
    let (rt, mut w) = bench();
    put(&mut w, 1387, 1, pos(50, 50));
    run(
        &rt,
        &mut w,
        r"
        local from = Position(48, 50, 7)
        assert(from:getDistance(Position(52, 51, 7)) == 4)
        assert(from:getDistance(Position(48, 50, 1)) == 6)
        assert(not from:isSightClear(Position(52, 50, 7)))
        assert(from:isSightClear(Position(48, 53, 7)))
        assert(not from:isSightClear(Position(48, 53, 6)))
        assert(not from:isSightClear(Position(48, 53, 8), false))
        ",
    );
}

#[test]
fn item_type_reads() {
    let (rt, mut w) = bench();
    run(
        &rt,
        &mut w,
        r"
        local sword = ItemType(3264)
        assert(sword:getAttack() == 14 and sword:getDefense() == 12)
        assert(sword:getWeaponType() == WEAPON_SWORD and sword:isPickupable())
        assert(sword:getExtraDefense() == 0 and sword:getArmor() == 0)
        assert(ItemType(3349):getShootRange() == 5 and ItemType(3349):getAmmoType() ~= 0)
        assert(ItemType(2853):getCapacity() == 8 and ItemType(2853):getGroup() ~= 0)
        assert(ItemType(2853):getSlotPosition() ~= 0)
        assert(ItemType(2118):isMagicField() and ItemType(2118):getDecayId() == 2119)
        assert(ItemType(2118):getType() == ITEM_TYPE_MAGICFIELD)
        assert(ItemType(1629):isDoor() and ItemType(1629):isBlocking())
        assert(ItemType(3155):isRune() and not sword:isRune())
        assert(ItemType(2813):isWritable() and ItemType(2813):isReadable())
        assert(sword:getHitChance() == ItemType(3264):getHitChance())
        assert(sword:getMinReqLevel() == 0 and sword:getMinReqMagicLevel() == 0)
        local none = ItemType(65000)
        assert(none:getAttack() == 0 and not none:isBlocking())
        ",
    );
}

#[test]
fn monster_type_reads() {
    let (rt, mut w) = bench();
    run(
        &rt,
        &mut w,
        r#"
        local rat = MonsterType("Rat")
        assert(rat:getMaxHealth() == 20 and rat:getExperience() == 5)
        assert(rat:getRace() == "blood" and rat:getCorpseId() == 3994)
        assert(rat:getBaseSpeed() == 27 and rat:getArmor() == 1 and rat:getDefense() == 3)
        assert(rat:getMaxSummons() == 0 and rat:isHostile() and rat:isPushable())
        assert(rat:getNameDescription() == "a rat")
        local gold
        for _, e in ipairs(rat:getLoot()) do
            if e.itemId == 3031 then gold = e end
        end
        assert(gold.chance == 70000 and gold.maxCount == 4 and #gold.childLoot == 0)
        local o = rat:getOutfit()
        assert(o.lookType == 21 and o.lookHead == 0 and o.lookFeet == 0 and o.lookAddons == 0)
        "#,
    );
}

#[test]
fn get_outfit_is_the_look_the_player_has_now() {
    let (rt, mut w) = bench();
    let player = insert_player(&mut w, test_player("Disguised", pos(50, 50)));
    let id = stand(&mut w, player, pos(50, 50));
    let own = w
        .creatures
        .get(player)
        .expect("player")
        .base()
        .outfit
        .look_type;
    let script = format!(
        r"
        local player = Player({id})
        local disguise = Condition(CONDITION_OUTFIT)
        disguise:setTicks(60000)
        disguise:setOutfit({{ lookType = 66 }})
        assert(player:getOutfit().lookType == {own})
        player:addCondition(disguise)
        assert(player:getOutfit().lookType == 66)
        player:removeCondition(CONDITION_OUTFIT)
        assert(player:getOutfit().lookType == {own})
        "
    );
    run(&rt, &mut w, &script);
}

#[test]
fn vocation_reads() {
    let (rt, mut w) = bench();
    run(
        &rt,
        &mut w,
        r#"
        local k = Vocation(4)
        assert(k:getName() == "Knight" and k:getDescription() == "a knight")
        assert(k:getMaxSoul() == 100 and k:getHealthGain() == 15 and k:getManaGain() == 5)
        assert(k:getCapacityGain() == 25 and k:getAttackSpeed() == 2000 and k:getBaseSpeed() == 70)
        -- 50 * 1.1 ^ n for sword, 1600 * 3 ^ n for the magic level.
        assert(k:getRequiredSkillTries(SKILL_SWORD, 11) == 50)
        assert(k:getRequiredSkillTries(SKILL_SWORD, 12) == 55)
        assert(k:getRequiredManaSpent(1) == 1600 and k:getRequiredManaSpent(2) == 4800)
        assert(k:getRequiredSkillTries(99, 12) == nil)
        k:getRequiredSkillTries(SKILL_SWORD, -2147483648)
        k:getRequiredManaSpent(2147483647)
        "#,
    );
}

#[test]
fn house_and_guild_reads() {
    let (rt, mut w) = bench();
    let mut house = House::new(7);
    house.tiles = vec![pos(50, 50), pos(51, 50)];
    let bed = put(&mut w, 3264, 1, pos(50, 50));
    let other = put(&mut w, 2853, 1, pos(51, 50));
    put(&mut w, 3031, 5, pos(53, 50));
    house.beds = vec![bed, other, bed];
    house.doors = vec![(1, bed)];
    w.houses.records.insert(7, house);
    let mut ids = Vec::new();
    for (n, guild) in [("Ann", Some(9)), ("Ben", Some(9)), ("Cid", Some(8))] {
        let mut p = test_player(n, pos(48, 48));
        p.social.guild_id = guild;
        p.social.guild_name = "Order".into();
        let cid = insert_player(&mut w, p);
        ids.push(stand(&mut w, cid, pos(48, 48)));
    }
    run(
        &rt,
        &mut w,
        &format!(
            r"
            local h = House(7)
            assert(h:getBedCount() == 2 and h:getDoorCount() == 1)
            assert(#h:getItems() == 2)
            local names = {{}}
            for _, p in ipairs(Player({}):getGuild():getMembersOnline()) do
                names[p:getName()] = true
            end
            assert(names.Ann and names.Ben and not names.Cid)
            ",
            ids[0]
        ),
    );
}

#[test]
fn area_combat_hurts_what_the_area_covers() {
    let (rt, mut w) = bench();
    let rats = [pos(50, 50), pos(51, 50), pos(54, 50)].map(|at| {
        let cid = insert_monster(&mut w, "Rat", at, 27);
        stand(&mut w, cid, at);
        cid
    });
    let hp = |w: &GameWorld| rats.map(|c| w.creatures.get(c).expect("rat").base().health);
    let full = hp(&w);
    run(
        &rt,
        &mut w,
        r"
        local area = createCombatArea({ { 1, 1, 1 }, { 1, 3, 1 }, { 1, 1, 1 } })
        assert(doAreaCombat(nil, COMBAT_FIREDAMAGE, Position(50, 50, 7), area, -3, -3, 7))
        ",
    );
    assert_eq!(hp(&w), [full[0] - 3, full[1] - 3, full[2]]);

    let mage = insert_player(&mut w, test_player("Mage", pos(48, 50)));
    let lua_id = stand(&mut w, mage, pos(48, 50));
    let script = format!(
        "assert(doAreaCombat({lua_id}, COMBAT_ENERGYDAMAGE, Position(54, 50, 7), nil, 4, 4))
        assert(not doAreaCombat({lua_id} + 1000, COMBAT_FIREDAMAGE, Position(54, 50, 7), 0, 9, 9))
        assert(doAreaCombat(0, COMBAT_HEALING, Position(50, 50, 7), nil, 2, 2))
        assert(Position(1, 1, 7):isSightClear(Position(65535, 65535, 7)) ~= nil)
        assert(Vocation(4):getRequiredManaSpent(120) > 0)"
    );
    run(&rt, &mut w, &script);
    assert_eq!(hp(&w), [full[0] - 1, full[1] - 3, full[2] - 4]);
    assert_eq!(
        w.creatures.player(mage).expect("mage").base.health,
        w.creatures.player(mage).expect("mage").base.max_health
    );
}

#[test]
fn owner_methods_on_party_guild_town_and_monster_type() {
    let (rt, mut w) = bench();
    let mut p = test_player("Ann", pos(48, 48));
    p.social.guild_id = Some(9);
    p.social.guild_name = "Order".into();
    let ann = insert_player(&mut w, p);
    let ann_id = stand(&mut w, ann, pos(48, 48));
    w.parties.insert(1, Party::new(1, ann));
    w.creatures.player_mut(ann).expect("ann").social.party_id = Some(1);
    run(
        &rt,
        &mut w,
        &format!(
            r#"
            local n = 0
            local function add(self) n = n + 1 return self end
            Party.foo, Guild.foo, Town.foo, MonsterType.foo = add, add, add, add
            function Party:getLeader() error("a native method must win") end
            local ann = Player({ann_id})
            ann:getParty():foo():getLeader()
            ann:getGuild():foo()
            Town(1):foo()
            MonsterType("Rat"):foo()
            assert(n == 4)
            assert(Town(1).nothing == nil)
            Game.setStorageValue(1, n)
            "#
        ),
    );
    assert_eq!(w.get_global_storage(1), Some(4));
}
