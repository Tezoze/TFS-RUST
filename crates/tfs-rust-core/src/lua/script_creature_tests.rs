//! Creature health, speed, target and loot changes, run as Lua against a lent world.

use slotmap::Key;
use tfs_rust_common::{ConnId, Position};
use tfs_rust_lua::LuaRuntime;

use crate::condition::{ActiveCondition, ConditionData};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::test_support::{
    beat_driven_test_world, insert_monster, insert_npc, insert_spectator_player, minimal_world,
    test_player,
};
use tfs_rust_common::enums::ConditionType;

const POS: Position = Position { x: 50, y: 50, z: 7 };

/// Run `script` on the lent world. Each name becomes a global with the creature's Lua id.
/// The script checks what it reads with `assert`.
pub(super) fn run_script(world: &mut GameWorld, ids: &[(&str, CreatureId)], script: &str) {
    crate::lua::scope::register_lua_mutation_hooks();
    let runtime = LuaRuntime::new().expect("runtime");
    runtime.register_data_lib_native().expect("native lib");
    let mut chunk = String::new();
    for (name, cid) in ids {
        let id = tfs_rust_lua::lua_creature_id::to_lua(cid.data().as_ffi());
        chunk.push_str(&format!("{name} = {id}\n"));
    }
    chunk.push_str(script);
    tfs_rust_lua::with_lua_world(world, true, true, || runtime.exec_chunk("test", &chunk))
        .expect("script runs");
}

fn health(world: &GameWorld, cid: CreatureId) -> (i32, i32) {
    let base = world.creatures.get(cid).expect("creature").base();
    (base.health, base.max_health)
}

#[test]
fn set_health_keeps_a_player_alive_and_kills_a_monster() {
    let mut world = minimal_world();
    let mut hero = test_player("Hero", POS);
    hero.base.health = 100;
    hero.base.max_health = 100;
    // An item that gives 50 hit points.
    hero.var_stats[tfs_rust_content::item_abilities::STAT_MAXHITPOINTS] = 50;
    let hero = insert_spectator_player(&mut world, ConnId(1), hero);
    let rat = insert_monster(&mut world, "Rat", Position::new(51, 50, 7), 100);
    let sam = insert_npc(&mut world, "Sam", Position::new(52, 50, 7), 100);

    run_script(
        &mut world,
        &[("HERO", hero), ("RAT", rat), ("SAM", sam)],
        r"
        local hero, rat, sam = Player(HERO), Monster(RAT), Npc(SAM)
        assert(hero:setHealth(2 ^ 40) and hero:getHealth() == 150)
        assert(hero:setHealth(-5) and hero:getHealth() == 1)
        assert(rat:setHealth(40) and rat:getHealth() == 40)
        assert(sam:setHealth(30) and sam:getHealth() == 30)
        assert(not rat:isRemoved() and rat:isDead() == false)
        assert(rat:setHealth(0))
        assert(rat:isRemoved() and rat:isDead() == nil and rat:getHealth() == nil)
        assert(rat:setHealth(10) == false)
        assert(rat:setMaxHealth(10) == false)
        ",
    );

    assert_eq!(health(&world, hero), (1, 100));
    assert!(!world.creatures.get(hero).expect("hero").base().is_dead);
    assert_eq!(health(&world, sam), (30, 100));
    assert!(world.creatures.get(rat).is_none());
}

#[test]
fn set_max_health_cuts_health_and_never_goes_below_one() {
    let mut world = minimal_world();
    let rat = insert_monster(&mut world, "Rat", POS, 100);
    let boss = insert_monster(&mut world, "Boss", Position::new(51, 50, 7), 100);
    run_script(
        &mut world,
        &[("RAT", rat), ("BOSS", boss)],
        r"
        assert(Creature(RAT):setMaxHealth(-20))
        assert(Creature(BOSS):setMaxHealth(5000) and Creature(BOSS):setHealth(5000))
        ",
    );
    assert_eq!(health(&world, rat), (1, 1));
    assert_eq!(health(&world, boss), (5000, 5000));
}

#[test]
fn change_speed_adds_to_what_equipment_gives() {
    let mut world = minimal_world();
    let hero = insert_spectator_player(&mut world, ConnId(1), test_player("Hero", POS));
    let base_speed = {
        let base = world.creatures.get_mut(hero).expect("hero").base_mut();
        base.var_speed = 20;
        base.base_speed
    };
    run_script(
        &mut world,
        &[("HERO", hero)],
        r"
        local hero = Player(HERO)
        BASE = hero:getBaseSpeed()
        assert(hero:changeSpeed(30) and hero:changeSpeed(-10))
        assert(hero:getBaseSpeed() == BASE)
        ",
    );
    let base = world.creatures.get(hero).expect("hero").base();
    assert_eq!((base.base_speed, base.var_speed), (base_speed, 40));

    run_script(
        &mut world,
        &[("HERO", hero)],
        "assert(not Player(HERO):changeSpeed(1e15))",
    );
    assert_eq!(
        world.creatures.get(hero).expect("hero").base().var_speed,
        40
    );
}

#[test]
fn has_condition_matches_type_and_sub_id() {
    let mut world = minimal_world();
    let rat = insert_monster(&mut world, "Rat", POS, 100);
    let haste = |sub_id, rounds| {
        ActiveCondition::new(
            1,
            sub_id,
            ConditionType::Haste,
            ConditionData::Speed { flat_delta: 10 },
            Some(rounds),
        )
    };
    let base = world.creatures.get_mut(rat).expect("rat").base_mut();
    base.active_conditions.push(haste(3, 5));
    let script = r"
        local rat = Creature(RAT)
        assert(rat:hasCondition(CONDITION_HASTE) == ACTIVE)
        assert(rat:hasCondition(CONDITION_HASTE, 3) == ACTIVE)
        assert(rat:hasCondition(CONDITION_HASTE, 0) == false)
        assert(rat:hasCondition(CONDITION_FIRE) == false)
        assert(rat:hasCondition(0) == false)
    ";
    run_script(
        &mut world,
        &[("RAT", rat)],
        &format!("ACTIVE = true\n{script}"),
    );
    let base = world.creatures.get_mut(rat).expect("rat").base_mut();
    base.active_conditions = vec![haste(3, 0)];
    run_script(
        &mut world,
        &[("RAT", rat)],
        &format!("ACTIVE = false\n{script}"),
    );
}

#[test]
fn has_condition_knows_every_exported_type() {
    let mut world = minimal_world();
    let rat = insert_monster(&mut world, "Rat", POS, 100);
    let of =
        |ctype| ActiveCondition::new(1, 0, ctype, ConditionData::Generic { ticks: 5000 }, Some(5));
    let base = world.creatures.get_mut(rat).expect("rat").base_mut();
    base.active_conditions = vec![
        of(ConditionType::ExhaustWeapon),
        of(ConditionType::Regeneration),
    ];
    run_script(
        &mut world,
        &[("RAT", rat)],
        "assert(Creature(RAT):hasCondition(CONDITION_EXHAUST_WEAPON))
        assert(Creature(RAT):hasCondition(CONDITION_SOUL))",
    );
}

#[test]
fn a_monster_takes_and_drops_a_target() {
    let mut world = beat_driven_test_world();
    let hero = insert_spectator_player(&mut world, ConnId(1), test_player("Hero", POS));
    let far = insert_spectator_player(
        &mut world,
        ConnId(2),
        test_player("Far", Position::new(150, 150, 7)),
    );
    let rat = insert_monster(&mut world, "Rat", Position::new(52, 50, 7), 100);
    world.monster_set_idle(rat, true);
    let pet = insert_monster(&mut world, "Pet", Position::new(53, 50, 7), 100);
    let sam = insert_npc(&mut world, "Sam", Position::new(54, 50, 7), 100);
    {
        let base = world.creatures.get_mut(pet).expect("pet").base_mut();
        base.bind_master(hero, true);
        base.follow_target = Some(hero);
    }
    let ids = [
        ("HERO", hero),
        ("FAR", far),
        ("RAT", rat),
        ("PET", pet),
        ("SAM", sam),
    ];
    run_script(
        &mut world,
        &ids,
        r"
        local rat, hero, pet = Monster(RAT), Player(HERO), Monster(PET)
        assert(rat:getTarget() == nil)
        assert(rat:setTarget(hero))
        assert(rat:getTarget():getId() == HERO)
        assert(rat:getFollowCreature():getId() == HERO)
        assert(rat:setTarget(rat) == false)
        assert(rat:setTarget(Creature(SAM)) == false)
        assert(rat:setTarget(Npc(SAM)) == false)
        -- A summon only walks after its master.
        assert(pet:getTarget() == nil and pet:getFollowCreature():getId() == HERO)
        assert(pet:setTarget(rat) == false and pet:setTarget(nil) == false)
        assert(Creature(SAM):setTarget(nil) == false)
        ",
    );
    let follow = |world: &GameWorld| world.creatures.get(rat).expect("rat").base().follow_target;
    assert_eq!(follow(&world), Some(hero));
    assert!(!world.creatures.monster(rat).expect("rat").is_idle);

    run_script(
        &mut world,
        &ids,
        "assert(Monster(RAT):setTarget(nil) and Monster(RAT):getTarget() == nil)",
    );
    assert_eq!(follow(&world), None);
    run_script(
        &mut world,
        &ids,
        "assert(Monster(RAT):setTarget(Player(FAR)) == false)",
    );
    assert_eq!(follow(&world), None);
}

#[test]
fn a_player_can_only_be_made_to_stop() {
    let mut world = minimal_world();
    let hero = insert_spectator_player(&mut world, ConnId(1), test_player("Hero", POS));
    let rat = insert_monster(&mut world, "Rat", Position::new(51, 50, 7), 100);
    world
        .creatures
        .get_mut(hero)
        .expect("hero")
        .base_mut()
        .attack_target = Some(rat);
    run_script(
        &mut world,
        &[("HERO", hero), ("RAT", rat)],
        r"
        local hero = Player(HERO)
        assert(hero:getTarget():getId() == RAT and hero:getFollowCreature() == nil)
        assert(hero:setTarget(Creature(RAT)) == false)
        assert(hero:getTarget():getId() == RAT)
        assert(hero:setTarget(nil) and hero:getTarget() == nil)
        ",
    );
    let base = world.creatures.get(hero).expect("hero").base();
    assert_eq!((base.attack_target, base.follow_target), (None, None));
}

#[test]
fn damage_map_lists_each_attacker() {
    let mut world = minimal_world();
    let hero = insert_spectator_player(&mut world, ConnId(1), test_player("Hero", POS));
    let boss = insert_monster(&mut world, "Boss", Position::new(51, 50, 7), 100);
    world.clock.round_nr = 100;
    let base = world.creatures.get_mut(boss).expect("boss").base_mut();
    base.damage_map.add(hero, 70, 90);
    base.damage_map.add(hero, 5, 98);
    run_script(
        &mut world,
        &[("HERO", hero), ("BOSS", boss)],
        r"
        local count = 0
        for id, info in pairs(Creature(BOSS):getDamageMap()) do
            count = count + 1
            assert(id == HERO and info.total == 75)
            local age = os.time() * 1000 - info.ticks
            assert(age > 0 and age < 4000, age)
        end
        assert(count == 1)
        assert(next(Creature(HERO):getDamageMap()) == nil)
        ",
    );
}

#[test]
fn drop_loot_is_for_monsters_only() {
    let mut world = minimal_world();
    let hero = insert_spectator_player(&mut world, ConnId(1), test_player("Hero", POS));
    let rat = insert_monster(&mut world, "Rat", Position::new(51, 50, 7), 100);
    run_script(
        &mut world,
        &[("HERO", hero), ("RAT", rat)],
        r"
        assert(Creature(RAT):setDropLoot(false))
        assert(Creature(HERO):setDropLoot(false) == false)
        ",
    );
    assert!(!world.creatures.get(rat).expect("rat").base().drop_loot);
    assert!(world.creatures.get(hero).expect("hero").base().drop_loot);
}
