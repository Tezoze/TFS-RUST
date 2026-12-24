//! Player mana, capacity, money, saving, spells, blessings, fight settings and channels, run as
//! Lua against a lent world.

use std::sync::Arc;

use tfs_rust_common::{ConnId, ItemTypeId, Position};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::npcs::Blessing;
use tfs_rust_content::spells::{InstantSpellDef, SpellRegistry};

use super::script_creature_tests::run_script;
use crate::creature::ChaseMode;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player::combat::SkillNr;
use crate::test_support::{
    insert_monster, insert_spectator_player, minimal_world, pickup_item_type, test_player,
};

const POS: Position = Position { x: 50, y: 50, z: 7 };

fn world_with_hero() -> (GameWorld, CreatureId) {
    let mut world = minimal_world();
    let hero = insert_spectator_player(&mut world, ConnId(1), test_player("Hero", POS));
    (world, hero)
}

#[test]
fn max_mana_and_capacity_are_set_within_limits() {
    let (mut world, hero) = world_with_hero();
    let rat = insert_monster(&mut world, "Rat", Position::new(51, 50, 7), 100);
    {
        let p = world.creatures.player_mut(hero).expect("hero");
        p.max_mana = 100;
        p.mana = 80;
    }
    run_script(
        &mut world,
        &[("HERO", hero), ("RAT", rat)],
        r"
        local hero, rat = Player(HERO), Creature(RAT)
        assert(hero:getMaxMana() == 100)
        assert(hero:setMaxMana(60) and hero:getMaxMana() == 60 and hero:getMana() == 60)
        assert(hero:setCapacity(12300) and hero:getCapacity() == 12300)
        assert(rat:getMaxMana() == nil and rat:getManaSpent() == nil and rat:getMaxSoul() == nil)
        assert(rat:setMaxMana(5) == false and rat:setCapacity(5) == false)
        assert(rat:save() == false and rat:addMoney(5) == false)
        ",
    );
    let p = world.creatures.player(hero).expect("hero");
    assert_eq!((p.max_mana, p.mana, p.capacity), (60, 60, 12_300));

    run_script(
        &mut world,
        &[("HERO", hero)],
        "local p = Player(HERO) assert(p:setMaxMana(-1) and p:setCapacity(-1))",
    );
    let p = world.creatures.player(hero).expect("hero");
    assert_eq!((p.max_mana, p.mana, p.capacity), (0, 0, 0));
}

#[test]
fn skill_progress_and_fight_settings_are_read() {
    let (mut world, hero) = world_with_hero();
    let (sword_percent, magic_percent) = {
        world.player_set_fight_modes(hero, 1, 1, 0);
        let p = world.creatures.player_mut(hero).expect("hero");
        p.vocation_profile.soul_max = 100;
        SkillNr::Sword.set_tries(&mut p.skills, 7);
        p.skills.manaspent = 33;
        assert_eq!(p.base.chase_mode, ChaseMode::Close);
        let (profile, hooks) = (&world.mechanics.profile, &world.mechanics.hooks);
        let p = world.creatures.player(hero).expect("hero");
        (
            p.skill_percent(SkillNr::Sword, profile, hooks),
            p.magic_percent(profile, hooks),
        )
    };
    run_script(
        &mut world,
        &[("HERO", hero)],
        &format!(
            r"
        local hero = Player(HERO)
        assert(hero:getSkillTries(SKILL_SWORD) == 7)
        assert(hero:getSkillPercent(SKILL_SWORD) == {sword_percent})
        assert(hero:getManaSpent() == 33 and hero:getSkillTries(SKILL_MAGLEVEL) == 33)
        assert(hero:getSkillPercent(SKILL_MAGLEVEL) == {magic_percent})
        assert(hero:getSkillTries(99) == nil and hero:getSkillPercent(-1) == nil)
        assert(hero:getMaxSoul() == 100)
        assert(hero:getFightMode() == 1 and hero:hasChaseMode() and not hero:hasSecureMode())
        "
        ),
    );
    world.player_set_fight_modes(hero, 3, 0, 1);
    run_script(
        &mut world,
        &[("HERO", hero)],
        r"
        local hero = Player(HERO)
        assert(hero:getFightMode() == 3 and not hero:hasChaseMode() and hero:hasSecureMode())
        ",
    );
}

#[test]
fn add_money_gives_coins() {
    let (mut world, hero) = world_with_hero();
    let mut items = world.items_db.items.clone();
    for id in [3031, 3035, 3043] {
        let id = ItemTypeId(id);
        items.insert(id, pickup_item_type(id));
    }
    world.items_db = Arc::new(ItemDatabase {
        items,
        client_to_server: world.items_db.client_to_server.clone(),
    });
    let bag = world
        .items
        .insert(crate::item::Item::new_single(ItemTypeId(1987)));
    world
        .internal_add_item_to_inventory_slot(hero, 3, bag)
        .expect("bag");
    world.creatures.player_mut(hero).expect("hero").capacity = 1_000_000;

    run_script(
        &mut world,
        &[("HERO", hero)],
        r"
        local hero = Player(HERO)
        assert(hero:addMoney(10203) and hero:getMoney() == 10203)
        assert(hero:addMoney(-1) == false and hero:addMoney(2 ^ 40) == false)
        assert(hero:addMoney(0))
        ",
    );
    assert_eq!(world.player_count_money(hero), 10_203);
}

#[test]
fn save_queues_the_character() {
    let (mut world, hero) = world_with_hero();
    world.save_capture = Some(Vec::new());
    run_script(
        &mut world,
        &[("HERO", hero)],
        "assert(Player(HERO):setCapacity(77700) and Player(HERO):save())",
    );
    let saved = world.save_capture.take().expect("capture");
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].1.player.cap, 777);

    // Without the loaded database row there is nothing to save onto.
    world.save_capture = Some(Vec::new());
    world.creatures.player_mut(hero).expect("hero").persist = None;
    run_script(
        &mut world,
        &[("HERO", hero)],
        "assert(Player(HERO):save() == false)",
    );
    assert!(world.save_capture.take().expect("capture").is_empty());
}

#[test]
fn spells_are_learned_and_forgotten_by_name() {
    let (mut world, hero) = world_with_hero();
    let mut spells = SpellRegistry::default();
    for (name, level) in [("Cure Poison", 10), ("Berserk", 35)] {
        spells.instant_by_name.insert(
            name.into(),
            InstantSpellDef {
                // 7.72 calls Cure Poison number 29, "Antidote".
                id: if name == "Cure Poison" { 29 } else { 0 },
                name: name.into(),
                level,
                ..Default::default()
            },
        );
    }
    world.spells = Arc::new(spells);
    {
        let p = world.creatures.player_mut(hero).expect("hero");
        p.level = 20;
        let known = &mut p.persist.as_mut().expect("persist").spells;
        known.extend(["Antidote".to_string(), "Light".to_string()]);
    }
    run_script(
        &mut world,
        &[("HERO", hero)],
        r#"
        local hero = Player(HERO)
        assert(hero:canLearnSpell("cure poison") and not hero:canLearnSpell("Berserk"))
        assert(not hero:canLearnSpell("Nothing"))
        assert(hero:learnSpell("Cure Poison")) -- known already, under its old name
        assert(hero:learnSpell("berserk") and hero:hasLearnedSpell("Berserk"))
        assert(hero:learnSpell("Nothing") == false)
        assert(hero:forgetSpell("Cure Poison") and not hero:hasLearnedSpell("Cure Poison"))
        assert(hero:forgetSpell("Cure Poison") == false)
        "#,
    );
    let p = world.creatures.player(hero).expect("hero");
    assert_eq!(
        p.persist.as_ref().expect("persist").spells,
        ["Light", "Berserk"]
    );
}

#[test]
fn blessings_change_the_bit_and_the_quest_value() {
    let (mut world, hero) = world_with_hero();
    let quest = Blessing::Spark.quest_id().expect("quest");
    run_script(
        &mut world,
        &[("HERO", hero)],
        r"
        local hero = Player(HERO)
        assert(not hero:hasBlessing(4))
        assert(hero:addBlessing(4) and hero:hasBlessing(4) and hero:addBlessing(4) == false)
        assert(hero:addBlessing(6) and hero:hasBlessing(6))
        assert(hero:addBlessing(0) == false and hero:hasBlessing(7) == false)
        ",
    );
    let bits = |world: &GameWorld| {
        let p = world.creatures.player(hero).expect("hero");
        let row = p.persist.as_ref().expect("persist").player_row.blessings;
        assert_eq!(row, p.blessings);
        p.blessings
    };
    assert_eq!(
        bits(&world),
        Blessing::Spark.mask() | Blessing::Twist.mask()
    );
    assert_eq!(world.player_get_storage(hero, quest), 1);

    run_script(
        &mut world,
        &[("HERO", hero)],
        r"
        local hero = Player(HERO)
        assert(hero:removeBlessing(4) and not hero:hasBlessing(4))
        assert(hero:removeBlessing(4) == false)
        ",
    );
    assert_eq!(bits(&world), Blessing::Twist.mask());
    assert_eq!(world.player_get_storage(hero, quest), 0);
}

#[test]
fn open_channel_says_whether_the_player_is_in() {
    let (mut world, hero) = world_with_hero();
    let mut owner = test_player("Owner", Position::new(51, 50, 7));
    owner.guid = tfs_rust_common::PlayerGuid::new(77);
    owner.premium_ends_at = u32::MAX;
    let owner = insert_spectator_player(&mut world, ConnId(2), owner);
    world.player_by_name.insert("Hero".into(), hero);
    world.open_own_channel_772(ConnId(2), owner);
    let id = world.own_channel_of(owner).expect("own channel");
    let open = |world: &mut GameWorld, who: CreatureId, want: bool| {
        run_script(
            world,
            &[("WHO", who)],
            &format!("assert(Player(WHO):openChannel({id}) == {want})"),
        );
    };
    open(&mut world, owner, true);
    // Not invited.
    open(&mut world, hero, false);
    assert!(!world.chat.is_user_in_channel(id, hero));
    world.channel_invite_772(owner, "Hero");
    open(&mut world, hero, true);
    assert!(world.chat.is_user_in_channel(id, hero));
    run_script(
        &mut world,
        &[("HERO", hero)],
        "assert(Player(HERO):openChannel(-1) == false and Player(HERO):openChannel(9999) == false)",
    );
}
