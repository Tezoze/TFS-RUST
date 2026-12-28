use crate::game_world::GameWorld;
use crate::test_support::minimal_world;
use tfs_rust_common::ItemTypeId;
use tfs_rust_content::monsters::LootBlock;

/// How many of the 1000 draws drop an entry.
fn hits(world: &GameWorld, probability: i32, rate: f64) -> usize {
    (0..1000)
        .filter(|&draw| world.loot_entry_drops(draw, probability, rate))
        .count()
}

/// Rate 1 is the rule of the original, `random(0, 999) > Probability` skips, and it takes no
/// draw of its own.
#[test]
fn rate_one_is_the_original_rule() {
    let mut world = minimal_world();
    world.seed_parity_rng(7);
    let next = world.parity_random(0, 999);
    world.seed_parity_rng(7);
    for probability in [0, 1, 500, 999, 1000] {
        for draw in 0..1000 {
            assert_eq!(
                world.loot_entry_drops(draw, probability, 1.0),
                draw <= probability
            );
        }
    }
    assert_eq!(world.parity_random(0, 999), next);
}

#[test]
fn a_rate_multiplies_the_chance() {
    let world = minimal_world();
    assert_eq!(hits(&world, 99, 2.0), 200);
    assert_eq!(hits(&world, 99, 0.5), 50);
    assert_eq!(hits(&world, 600, 2.0), 1000);
    assert_eq!(hits(&world, 999, 0.0), 0);
}

/// One in 1000 at rate 1.5: the second value drops half of the time.
#[test]
fn a_rare_entry_gets_the_whole_rate() {
    let world = minimal_world();
    let dropped = (0..4000)
        .filter(|_| world.loot_entry_drops(1, 0, 1.5))
        .count();
    assert!((1800..2200).contains(&dropped), "{dropped}");
    assert!(world.loot_entry_drops(0, 0, 1.5));
    assert!(!world.loot_entry_drops(2, 0, 1.5));
}

/// Three stages of 20 minutes, then nothing.
const DEAD_SNAKE: [u16; 3] = [3998, 3999, 4000];

/// A monster that carries a dead snake in its bag, and the snake.
fn snake_carrier() -> (GameWorld, crate::ids::CreatureId, crate::ids::ItemId) {
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let mut world = minimal_world();
    world.items_db = std::sync::Arc::new(
        tfs_rust_content::items::ItemDatabase::load_version(
            &data,
            tfs_rust_common::ProtocolVersion::V772,
        )
        .expect("items"),
    );
    let pos = tfs_rust_common::Position::new(80, 80, 7);
    crate::test_support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(102));
    let mage = crate::test_support::insert_monster(&mut world, "Minotaur Mage", pos, 100);
    let snake = LootBlock {
        id: DEAD_SNAKE[0].into(),
        countmax: 1,
        chance: tfs_rust_content::monsters::MAX_LOOTCHANCE,
        sub_type: 0,
        action_id: 0,
        text: String::new(),
        child_loot: Vec::new(),
    };
    world.roll_monster_spawn_loot(mage, &[snake]);
    let bag = carried_bag(&world, mage);
    let snake = world.container_registry.get(bag).expect("bag").items[0];
    (world, mage, snake)
}

fn carried_bag(world: &GameWorld, monster: crate::ids::CreatureId) -> crate::ids::ItemId {
    let monster = world.creatures.monster(monster).expect("monster");
    monster.inventory.bag().expect("bag")
}

fn rounds(world: &mut GameWorld, n: u32) {
    for _ in 0..n {
        world.clock.round_nr += 1;
        let due = world.decay.tick(world.decay_clock_now());
        world.process_decay_expiry(&due);
    }
}

/// `Create` → `SetObject` → `ChangeObject` → `CronExpire` (`map.cc`): the time runs from the spawn on.
#[test]
fn loot_decays_on_a_living_monster() {
    let (mut world, mage, snake) = snake_carrier();
    let kind = |world: &GameWorld| world.items.get(snake).map(|i| i.item_type.get());
    for stage in DEAD_SNAKE {
        assert_eq!(kind(&world), Some(stage));
        rounds(&mut world, 1199);
        assert_eq!(kind(&world), Some(stage));
        rounds(&mut world, 1);
    }
    assert_eq!(kind(&world), None);
    let bag = carried_bag(&world, mage);
    assert!(
        world
            .container_registry
            .get(bag)
            .expect("bag")
            .items
            .is_empty()
    );
}

#[test]
fn loot_keeps_its_time_when_the_monster_dies() {
    let (mut world, mage, snake) = snake_carrier();
    rounds(&mut world, 1000);
    let monster = world.creatures.monster(mage).expect("monster");
    let (pos, inventory) = (monster.base.position, monster.inventory.clone());
    world
        .drop_monster_corpse(
            pos,
            ItemTypeId(4047),
            tfs_rust_common::enums::BloodType::Blood,
            &inventory,
        )
        .expect("corpse");
    assert_eq!(world.item_decay_remaining_ms(snake), Some(200_000));
}
