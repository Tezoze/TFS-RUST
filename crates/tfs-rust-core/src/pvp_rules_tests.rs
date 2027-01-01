use super::*;
use crate::config::PvpConfig;
use crate::formulas::PvpRules;
use crate::return_value::ReturnValue;
use crate::test_support::{ensure_walkable_tile, minimal_world, test_player};
use tfs_rust_common::ItemTypeId;

/// A world on the 8.60 PvP rules with `world_type`.
fn world_860(world_type: WorldType) -> GameWorld {
    let mut world = minimal_world();
    world.mechanics.profile.pvp_rules = PvpRules::for_version(860);
    world.settings.pvp = PvpConfig {
        world_type,
        ..PvpConfig::defaults()
    };
    world
}

fn player_at(world: &mut GameWorld, name: &str, pos: Position) -> CreatureId {
    if world.map.get_tile(pos).is_none() {
        ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    }
    let mut p = test_player(name, pos);
    p.guid = tfs_rust_common::PlayerGuid::new(
        name.bytes().map(u32::from).sum::<u32>() + name.len() as u32 * 1000,
    );
    let cid = world.creatures.insert(CreatureKind::Player(p));
    world.map.register_creature_at(pos, cid);
    cid
}

#[test]
fn rules_are_dated_from_7_8() {
    let r = PvpRules::for_version(860);
    assert_eq!(r.loot_protection_ms, 10_000);
    assert!(r.spawn_block_same_floor && r.blessing_death_rules);
    assert_eq!(r.move_attack_delay_ms, 2_000);
    assert_eq!(r.black_skull_days, 45);
    assert!(r.kill_credit_all_damage_dealers && r.self_defence_without_pz_block);
    assert!(r.hardcore_pvp_rules && r.stacking_rules);
    assert_eq!(r.optional_pvp_walk_through_ms, 1_000);
    assert_eq!(PvpRules::for_version(772), PvpRules::CLASSIC);
    // 8.0 has the 7.8 rules only.
    assert_eq!(
        PvpRules::for_version(800),
        PvpRules {
            loot_protection_ms: 10_000,
            spawn_block_same_floor: true,
            ..PvpRules::CLASSIC
        }
    );
}

#[test]
fn death_loss_841_matches_the_wiki_example() {
    // `Blessings` rev 317823: level 100 loses 4.5%, promoted 3.15%.
    let level = 100;
    // TFS experience table: level 100 needs 15 694 800 points.
    let exp = 15_694_800;
    let base = crate::death::death_loss_fraction_841(level, exp, 0, false);
    assert!((base - 0.045).abs() < 0.001, "{base}");
    let promoted = crate::death::death_loss_fraction_841(level, exp, 0, true);
    assert!((promoted - base * 0.7).abs() < 1e-12);
    let five = crate::death::death_loss_fraction_841(level, exp, 0b1_1111, true);
    assert!((five - base * 0.7 * 0.92f64.powi(5)).abs() < 1e-12);
    // Up to level 24: 10%.
    assert!((crate::death::death_loss_fraction_841(20, 50_000, 0, false) - 0.10).abs() < 1e-12);
}

#[test]
fn item_loss_841_follows_the_death_table() {
    use crate::death::item_loss_permille_841 as loss;
    assert_eq!(loss(0), (1000, 100));
    assert_eq!(loss(1), (700, 70));
    assert_eq!(loss(2), (450, 45));
    assert_eq!(loss(3), (250, 25));
    assert_eq!(loss(4), (100, 10));
    assert_eq!(loss(5), (0, 0));
}

#[test]
fn loot_protection_lets_only_the_top_damage_dealer_open_the_corpse() {
    let mut world = world_860(WorldType::Pvp);
    let pos = Position::new(100, 100, 7);
    let killer = player_at(&mut world, "Killer", pos);
    let other = player_at(&mut world, "Other", Position::new(101, 100, 7));
    let rat =
        crate::test_support::insert_monster(&mut world, "Rat", Position::new(102, 100, 7), 100);
    let round = world.clock.round_nr;
    if let Some(k) = world.creatures.get_mut(rat) {
        k.base_mut().damage_map.add(other, 5, round);
        k.base_mut().damage_map.add(killer, 20, round);
    }
    let corpse = world
        .items
        .insert(crate::item::Item::new(ItemTypeId(4240), 1));
    let loot = world
        .items
        .insert(crate::item::Item::new(ItemTypeId(3031), 1));
    if let Some(i) = world.items.get_mut(loot) {
        i.parent = Some(Cylinder::Container {
            item_id: corpse,
            index: 0,
        });
    }
    world.protect_corpse_loot(corpse, rat);
    assert!(!world.loot_protection_denies(killer, corpse));
    assert!(world.loot_protection_denies(other, corpse));
    assert!(
        world.loot_protection_denies(other, loot),
        "inside the corpse too"
    );
    world.clock.server_ms += 10_000;
    assert!(
        !world.loot_protection_denies(other, corpse),
        "10 s later anyone may"
    );
}

#[test]
fn loot_protection_is_off_on_the_classic_rules() {
    let mut world = minimal_world();
    world.mechanics.profile.pvp_rules = crate::formulas::PvpRules::CLASSIC;
    let pos = Position::new(100, 100, 7);
    let killer = player_at(&mut world, "Killer", pos);
    let other = player_at(&mut world, "Other", Position::new(101, 100, 7));
    let rat =
        crate::test_support::insert_monster(&mut world, "Rat", Position::new(102, 100, 7), 100);
    let round = world.clock.round_nr;
    if let Some(k) = world.creatures.get_mut(rat) {
        k.base_mut().damage_map.add(killer, 20, round);
    }
    let corpse = world
        .items
        .insert(crate::item::Item::new(ItemTypeId(4240), 1));
    world.protect_corpse_loot(corpse, rat);
    assert!(!world.loot_protection_denies(other, corpse));
}

#[test]
fn floor_change_holds_off_aggressive_casts_for_two_seconds() {
    let mut world = world_860(WorldType::Pvp);
    let cid = player_at(&mut world, "Hopper", Position::new(100, 100, 7));
    world.note_player_relocated(cid, Position::new(100, 100, 7), Position::new(101, 100, 7));
    assert!(
        !world.move_attack_delay_active(cid),
        "a plain step is no delay"
    );
    world.note_player_relocated(cid, Position::new(100, 100, 7), Position::new(100, 100, 6));
    assert!(world.move_attack_delay_active(cid));
    assert_eq!(
        world.pvp_cast_refusal(cid, true, true, None, "Fireball"),
        Some(ReturnValue::YouAreExhausted)
    );
    assert_eq!(
        world.pvp_cast_refusal(cid, false, false, None, "Light Healing"),
        None
    );
    world.clock.server_ms += 2_000;
    assert!(!world.move_attack_delay_active(cid));
}

#[test]
fn twice_the_red_skull_frags_give_a_black_skull_instead_of_a_ban() {
    let mut world = world_860(WorldType::Pvp);
    let a = player_at(&mut world, "Alice", Position::new(100, 100, 7));
    let b = player_at(&mut world, "Bob", Position::new(101, 100, 7));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    if let Some(p) = world.creatures.player_mut(a) {
        for i in 0..5 {
            p.murder_timestamps[15 + i] = now - 10 - i as i64;
        }
    }
    assert!(!world.player_record_murder(a, b), "no banishment");
    assert!(world.player_has_black_skull(a));
    assert_eq!(world.player_get_killing_mark(a, b), SkullType::Black);
    let end = world.creatures.player(a).map_or(0, |p| p.playerkiller_end);
    assert!(end >= now + 45 * 86_400 - 5);
    // A black skull may not attack an unmarked character, nor cast area spells.
    assert!(world.black_skull_blocks_target(a, b));
    assert_eq!(
        world.pvp_cast_refusal(a, true, true, None, "Great Fireball"),
        Some(ReturnValue::NotPossible)
    );
    assert_eq!(
        world.pvp_cast_refusal(a, false, false, None, "Summon Creature"),
        Some(ReturnValue::NotPossible)
    );
}

#[test]
fn fighting_back_and_party_attacks_give_no_pz_block_on_open_pvp() {
    let mut world = world_860(WorldType::Pvp);
    let a = player_at(&mut world, "Alice", Position::new(100, 100, 7));
    let b = player_at(&mut world, "Bob", Position::new(101, 100, 7));
    assert!(world.attack_blocks_pz(a, b), "the first attack blocks");
    world.player_record_attack(a, b);
    assert!(!world.attack_blocks_pz(b, a), "hitting back does not");
    let c = player_at(&mut world, "Carol", Position::new(102, 100, 7));
    for p in [a, c] {
        if let Some(pl) = world.creatures.player_mut(p) {
            pl.social.party_id = Some(7);
        }
    }
    assert!(!world.attack_blocks_pz(a, c), "a party member does not");

    let mut classic = minimal_world();
    classic.mechanics.profile.pvp_rules = crate::formulas::PvpRules::CLASSIC;
    let x = player_at(&mut classic, "Xavier", Position::new(100, 100, 7));
    let y = player_at(&mut classic, "Yvonne", Position::new(101, 100, 7));
    classic.player_record_attack(x, y);
    assert!(
        classic.attack_blocks_pz(y, x),
        "7.72 blocks self-defence too"
    );
}

#[test]
fn optional_pvp_walks_through_on_the_second_step_within_a_second() {
    let mut world = world_860(WorldType::NoPvp);
    let a = player_at(&mut world, "Alice", Position::new(100, 100, 7));
    let dest = Position::new(101, 100, 7);
    let b = player_at(&mut world, "Bob", dest);
    assert!(world.creature_passable_for(a, b));
    assert!(!world.creature_passable_for(a, a));
    assert!(
        !world.optional_pvp_walk_through(a, dest),
        "first bump snaps back"
    );
    world.clock.server_ms += 500;
    assert!(
        world.optional_pvp_walk_through(a, dest),
        "second within 1 s passes"
    );
    assert!(
        !world.optional_pvp_walk_through(a, dest),
        "then it starts over"
    );
    world.clock.server_ms += 1_001;
    assert!(!world.optional_pvp_walk_through(a, dest), "too late");

    let mut open = world_860(WorldType::Pvp);
    let c = player_at(&mut open, "Carol", Position::new(100, 100, 7));
    let d = player_at(&mut open, "Dave", dest);
    assert!(
        !open.creature_passable_for(c, d),
        "Open PvP characters block"
    );
    assert!(!open.optional_pvp_walk_through(c, dest));
    assert!(!open.optional_pvp_walk_through(c, dest));
}

#[test]
fn only_the_first_character_on_a_square_may_attack_or_heal_others() {
    let mut world = world_860(WorldType::NoPvp);
    let pos = Position::new(100, 100, 7);
    let first = player_at(&mut world, "First", pos);
    let second = player_at(&mut world, "Second", pos);
    assert!(!world.player_too_crowded(first));
    assert!(world.player_too_crowded(second));
    assert_eq!(
        world.pvp_cast_refusal(second, true, false, Some(first), "Sudden Death"),
        Some(ReturnValue::TooCrowded)
    );
    assert_eq!(
        world.pvp_cast_refusal(second, false, false, Some(first), "Ultimate Healing"),
        Some(ReturnValue::TooCrowded)
    );
    assert_eq!(
        world.pvp_cast_refusal(second, false, false, None, "Light Healing"),
        None,
        "healing yourself is allowed"
    );
}

/// `Skull System` rev 297293 and `Burst Arrow` rev 301254: a black skull cannot use burst
/// arrows. The 8.60 `burst_arrow.lua` reads `SKULL_BLACK` and bursts on no one.
#[test]
fn burst_arrows_do_not_burst_for_a_black_skull() {
    use std::path::PathBuf;
    use tfs_rust_common::{DataPaths, ProtocolVersion};
    use tfs_rust_lua::{LuaRuntime, MoveEventsRegistry, load_data_lib};

    crate::lua::scope::register_lua_mutation_hooks();
    let mut world = world_860(WorldType::Pvp);
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(&root, ProtocolVersion::V860))
        .expect("data paths");
    load_data_lib(&runtime, &root).expect("data lib");
    runtime.register_data_lib_native().expect("native lib");
    runtime.load_weapon_scripts(&root).expect("weapons");
    world.events = std::rc::Rc::new(crate::lua::event_dispatcher::LuaEventDispatcher::new(
        runtime,
        MoveEventsRegistry::default(),
    ));
    let a = player_at(&mut world, "Alice", Position::new(100, 100, 7));
    let b = player_at(&mut world, "Bob", Position::new(102, 100, 7));
    let fire = |world: &mut GameWorld| {
        crate::lua::scope::fire_on_use_weapon(world, ItemTypeId(3449), a, Some(b), None, true)
    };
    assert!(fire(&mut world), "an unmarked archer bursts");
    if let Some(p) = world.creatures.player_mut(a) {
        p.base.skull = SkullType::Black;
        p.playerkiller_end = 1;
    }
    assert!(world.player_has_black_skull(a));
    let hp = world.creatures.player(b).map(|p| p.base.health);
    assert!(!fire(&mut world), "a black skull does not");
    assert_eq!(world.creatures.player(b).map(|p| p.base.health), hp);
}

/// tibia.com news 1107: no Optional PvP walk-through in front of a depot.
#[test]
fn optional_pvp_does_not_walk_through_in_front_of_a_depot() {
    let mut world = world_860(WorldType::NoPvp);
    let a = player_at(&mut world, "Alice", Position::new(100, 100, 7));
    let dest = Position::new(101, 100, 7);
    player_at(&mut world, "Bob", dest);
    let locker = Position::new(101, 99, 7);
    ensure_walkable_tile(&mut world.map, locker, ItemTypeId(100));
    if let Some(t) = world.map.get_tile_mut(locker) {
        t.body_mut().flags |= crate::tile::flags::DEPOT;
    }
    assert!(!world.optional_pvp_walk_through(a, dest));
    world.clock.server_ms += 500;
    assert!(!world.optional_pvp_walk_through(a, dest), "depot front");
    // Diagonal to the locker is not its front.
    let side = Position::new(102, 100, 7);
    let c = player_at(&mut world, "Carol", Position::new(103, 100, 7));
    player_at(&mut world, "Dave", side);
    assert!(!world.optional_pvp_walk_through(c, side));
    world.clock.server_ms += 500;
    assert!(world.optional_pvp_walk_through(c, side));
}
