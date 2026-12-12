use super::*;
use crate::formulas::{MechanicsProfile, StepSpeedModel};
use crate::test_support::{insert_monster, insert_player, minimal_world, test_player};
use tfs_rust_common::Position;
use tfs_rust_common::enums::WorldType;

#[test]
fn blessing_count_bits_0_to_4() {
    assert_eq!(blessing_count(0), 0);
    assert_eq!(blessing_count(0b00111), 3);
    assert_eq!(blessing_count(0b11111), 5);
    // Twist of fate alone does not count as a standard blessing.
    assert_eq!(blessing_count(1 << 5), 0);
}

#[test]
fn clear_blessings_twist_pve_keeps_twist() {
    let with_twist = 0b0010_1111; // 5 bless + twist
    assert_eq!(clear_blessings_on_death(with_twist, false), 1 << 5);
    assert_eq!(clear_blessings_on_death(with_twist, true), 0b0000_1111);
    assert_eq!(clear_blessings_on_death(0b11111, false), 0);
}

#[test]
fn blessing_reduces_default_loss_curve() {
    // Level < 25 → base 10%; 5 blessings × 8% → 60% of base.
    let base = default_death_loss_fraction(20, 1000);
    assert!((base - 0.10).abs() < 1e-9);
    let reduced = base * (1.0 - 5.0 * 0.08);
    assert!((reduced - 0.06).abs() < 1e-9);
    assert_eq!(blessing_count(0b11111), 5);
}

fn death_call(
    world: &mut crate::game_world::GameWorld,
    victim: CreatureId,
    world_type: WorldType,
) -> (Vec<CreatureId>, Vec<XpShareGrant>) {
    let victim_active_promotion = world.player_active_promotion(victim);
    let round_nr = world.clock.round_nr;
    let (mut leveled, mut grants) = handle_creature_death(
        world,
        victim,
        0,
        None,
        StepSpeedModel::LinearGo,
        false,
        0,
        world_type,
        round_nr,
        victim_active_promotion,
        true,
        Some(DeathEventInfo::default()),
    );
    for grant in &mut grants {
        if apply_victim_experience_loss(world, grant, StepSpeedModel::LinearGo) {
            leveled.push(grant.cid);
        }
    }
    (leveled, grants)
}

#[test]
fn zero_exp_loss_still_queues_victim_stats_grant() {
    // `deathLosePercent = 0` → lose == 0, but blessings still clear; must still emit a
    // victim grant so `apply_creature_death` calls `send_player_stats`.
    let mut world = minimal_world();
    // Override config with zero death loss.
    let path = std::env::temp_dir().join(format!(
        "tfs_death_zero_loss_{}_{}.lua",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    ));
    std::fs::write(&path, "depotFreeLimit = 2000\ndeathLosePercent = 0\n").expect("write config");
    world.config = std::rc::Rc::new(ConfigManager::load(&path).expect("load config"));

    let cid = insert_player(&mut world, {
        let mut p = test_player("ZeroLoss", Position::new(100, 100, 7));
        p.blessings = 0b11111;
        p.experience = 10_000;
        p.level = 20;
        p
    });

    let (_, grants) = death_call(&mut world, cid, WorldType::Pvp);

    assert!(
        grants.iter().any(|g| g.cid == cid && g.amount == 0),
        "victim must get a zero-amount grant for sendStats"
    );
    let blessings = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.blessings,
        _ => panic!("victim missing"),
    };
    assert_eq!(blessings, 0, "blessings cleared even with zero exp loss");
}

#[test]
fn pvp_kill_exp_open_pvp_is_zero() {
    let mut world = minimal_world();
    let victim = insert_player(&mut world, {
        let mut p = test_player("Vic", Position::new(100, 100, 7));
        p.experience = 20_000;
        p.level = 50;
        p
    });
    let killer = insert_player(&mut world, {
        let mut p = test_player("Atk", Position::new(101, 100, 7));
        p.level = 40;
        p.experience = 0;
        p
    });
    if let Some(v) = world.creatures.player_mut(victim) {
        v.base.damage_map.insert(killer, 100);
    }

    let (_, grants) = death_call(&mut world, victim, WorldType::Pvp);
    assert!(
        !grants.iter().any(|g| g.cid == killer && g.amount > 0),
        "open PvP must not grant player-kill XP"
    );
}

#[test]
fn pvp_kill_exp_enforced_scales_by_max_level() {
    let mut world = minimal_world();
    let victim = insert_player(&mut world, {
        let mut p = test_player("Vic", Position::new(100, 100, 7));
        // Pool = 20_000 / 20 = 1000; sole damager takes all before scale.
        p.experience = 20_000;
        p.level = 100;
        p
    });
    let killer = insert_player(&mut world, {
        let mut p = test_player("Atk", Position::new(101, 100, 7));
        p.level = 100;
        p.experience = 0;
        p
    });
    if let Some(v) = world.creatures.player_mut(victim) {
        v.base.damage_map.insert(killer, 100);
    }

    let (_, grants) = death_call(&mut world, victim, WorldType::PvpEnforced);
    // MaxLevel=110; ((110-100)*1000)/100 = 100.
    let got = grants
        .iter()
        .find(|g| g.cid == killer)
        .map_or(0, |g| g.amount);
    assert_eq!(got, 100);
}

#[test]
fn pvp_kill_exp_party_skip() {
    let mut world = minimal_world();
    let victim = insert_player(&mut world, {
        let mut p = test_player("Vic", Position::new(100, 100, 7));
        p.experience = 20_000;
        p.level = 50;
        p.social.party_id = Some(1);
        p
    });
    let killer = insert_player(&mut world, {
        let mut p = test_player("Atk", Position::new(101, 100, 7));
        p.level = 40;
        p.experience = 0;
        p.social.party_id = Some(1);
        p
    });
    if let Some(v) = world.creatures.player_mut(victim) {
        v.base.damage_map.insert(killer, 100);
    }

    let (_, grants) = death_call(&mut world, victim, WorldType::PvpEnforced);
    assert!(
        !grants.iter().any(|g| g.cid == killer && g.amount > 0),
        "same-party killer must be skipped"
    );
}

#[test]
fn pvp_kill_experience_amount_unit() {
    let profile = MechanicsProfile::for_version(tfs_rust_common::ProtocolVersion::V772);
    assert_eq!(pvp_kill_experience_amount(&profile, 100, 110, 1000), 0);
    assert_eq!(pvp_kill_experience_amount(&profile, 100, 100, 1000), 100);
}

// M6 — 772 flat death penalty: (promoted ? 7 : 10) - blessings percent.

fn world_772() -> crate::game_world::GameWorld {
    let mut world = minimal_world();
    world.mechanics.profile = MechanicsProfile::for_version(tfs_rust_common::ProtocolVersion::V772);
    let path =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/defs/vocations.lua");
    world.vocations = std::sync::Arc::new(
        tfs_rust_content::vocations::VocationRegistry::load(&path).expect("vocations.lua"),
    );
    world
}

#[test]
fn m6_death_penalty_flat_772_unpromoted_10_percent() {
    let mut world = world_772();
    let cid = insert_player(&mut world, {
        let mut p = test_player("Vic", Position::new(100, 100, 7));
        p.experience = 10_000;
        p.level = 20;
        p.blessings = 0;
        p
    });
    let (_, grants) = death_call(&mut world, cid, WorldType::Pvp);
    let grant = grants.iter().find(|g| g.cid == cid).expect("victim grant");
    // 10% of 10_000 = 1_000 exp lost → level may drop; check exp delta via grant levels.
    // The grant amount is 0 (loss path); verify exp was reduced.
    let exp = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.experience,
        _ => panic!("victim missing"),
    };
    assert_eq!(exp, 9_000, "unpromoted 772 death loses 10% exp");
    let _ = grant;
}

#[test]
fn m6_death_penalty_flat_772_promoted_7_percent() {
    let mut world = world_772();
    let cid = insert_player(&mut world, {
        let mut p = test_player("Vic", Position::new(100, 100, 7));
        p.experience = 10_000;
        p.level = 20;
        p.blessings = 0;
        // Master sorcerer (id 5, from vocation 1) on a premium account.
        p.vocation_id = 5;
        p.premium_ends_at = u32::MAX;
        p
    });
    let _ = death_call(&mut world, cid, WorldType::Pvp);
    let exp = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.experience,
        _ => panic!("victim missing"),
    };
    assert_eq!(exp, 9_300, "promoted 772 death loses 7% exp");
}

#[test]
fn m6_death_penalty_flat_772_blessings_reduce() {
    let mut world = world_772();
    let cid = insert_player(&mut world, {
        let mut p = test_player("Vic", Position::new(100, 100, 7));
        p.experience = 10_000;
        p.level = 20;
        p.blessings = 0b00111; // 3 blessings
        p
    });
    let _ = death_call(&mut world, cid, WorldType::Pvp);
    let exp = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.experience,
        _ => panic!("victim missing"),
    };
    // 10% - 3 = 7% → lose 700.
    assert_eq!(exp, 9_300, "3 blessings reduce 772 loss to 7%");
}

#[test]
fn m6_death_penalty_flat_772_promoted_with_all_blessings_zero() {
    let mut world = world_772();
    let cid = insert_player(&mut world, {
        let mut p = test_player("Vic", Position::new(100, 100, 7));
        p.experience = 10_000;
        p.level = 20;
        p.blessings = 0b11111; // 5 blessings
        p.vocation_id = 5;
        p.premium_ends_at = u32::MAX;
        p
    });
    let _ = death_call(&mut world, cid, WorldType::Pvp);
    let exp = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.experience,
        _ => panic!("victim missing"),
    };
    // 7% - 5 = 2% → lose 200.
    assert_eq!(exp, 9_800, "promoted + 5 blessings → 2% loss");
}

#[test]
fn blessing_quests_set_named_bits() {
    use tfs_rust_content::npcs::Blessing;
    let mut world = world_772();
    let cid = insert_player(
        &mut world,
        test_player("Pilgrim", Position::new(100, 100, 7)),
    );
    world.player_set_storage(cid, 199, 1).expect("kawill gate");
    world.player_set_storage(cid, 104, 1).expect("norf");
    world.player_set_storage(cid, 105, 1).expect("humphrey");
    world.player_set_storage(cid, 103, 3).expect("edala");
    world.player_set_storage(cid, 102, 1).expect("pydar");
    world.player_set_storage(cid, 101, 1).expect("eremo");
    let bits = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.blessings,
        _ => panic!("player"),
    };
    let expected = Blessing::Shielding.mask()
        | Blessing::Embrace.mask()
        | Blessing::Suns.mask()
        | Blessing::Spark.mask()
        | Blessing::Solitude.mask();
    assert_eq!(bits, expected);
    world.player_set_storage(cid, 102, 0).expect("clear spark");
    let bits = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.blessings,
        _ => panic!("player"),
    };
    assert_eq!(bits & Blessing::Spark.mask(), 0);
    assert_ne!(bits & Blessing::Shielding.mask(), 0);
}

#[test]
fn m6_spark_quest_counts_and_is_consumed() {
    let mut world = world_772();
    let cid = insert_player(&mut world, {
        let mut p = test_player("Vic", Position::new(100, 100, 7));
        p.experience = 10_000;
        p.level = 20;
        p.blessings = 0;
        p.persist.as_mut().expect("persist").storage.push((102, 1));
        p.persist.as_mut().expect("persist").storage.push((199, 1));
        p
    });
    let _ = death_call(&mut world, cid, WorldType::Pvp);
    match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => {
            assert_eq!(p.experience, 9_100, "spark alone leaves a 9% loss");
            assert_eq!(p.blessings, 0);
            let spark = p
                .persist
                .as_ref()
                .and_then(|b| b.storage.iter().find(|(id, _)| *id == 102))
                .map(|(_, value)| *value);
            let gate = p
                .persist
                .as_ref()
                .and_then(|b| b.storage.iter().find(|(id, _)| *id == 199))
                .map(|(_, value)| *value);
            assert_eq!(spark, Some(0));
            assert_eq!(gate, Some(1));
        }
        _ => panic!("victim missing"),
    }
}

#[test]
fn monster_xp_grant_does_not_insert_generic_corpse() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let kicker = insert_player(&mut world, test_player("Hero", pos));
    let victim = insert_monster(&mut world, "Rat", pos, 200);
    if let Some(m) = world.creatures.monster_mut(victim) {
        m.experience = 5;
        m.base.damage_map.insert(kicker, 100);
    }
    let before = world.items.len();
    death_call(&mut world, victim, WorldType::Pvp);
    assert_eq!(world.items.len(), before, "item 3058 must not be inserted");
    assert!(
        world
            .items
            .iter()
            .all(|(_, item)| item.item_type != tfs_rust_common::ItemTypeId(3058))
    );
}

#[test]
fn monster_killer_gains_skill_level_exp() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let kicker = insert_monster(&mut world, "Cyclops", pos, 200);
    let victim = insert_monster(&mut world, "Rat", pos, 200);
    if let Some(m) = world.creatures.monster_mut(victim) {
        m.experience = 5;
        m.base.damage_map.insert(kicker, 100);
    }
    let (_, grants) = death_call(&mut world, victim, WorldType::Pvp);
    assert!(
        grants.iter().any(|g| g.cid == kicker && g.amount == 5),
        "white-popup grant must include the monster killer"
    );
    let got = match world.creatures.get(kicker) {
        Some(CreatureKind::Monster(m)) => m.skill_level_exp,
        _ => panic!("kicker"),
    };
    assert_eq!(
        got, 5,
        "SKILL_LEVEL Increase is not player-gated (`crcombat.cc:957`)"
    );
}

#[test]
fn dead_monster_killer_is_skipped() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let kicker = insert_monster(&mut world, "Cyclops", pos, 200);
    let victim = insert_monster(&mut world, "Rat", pos, 200);
    if let Some(k) = world.creatures.get_mut(kicker) {
        k.base_mut().is_dead = true;
    }
    if let Some(m) = world.creatures.monster_mut(victim) {
        m.experience = 5;
        m.base.damage_map.insert(kicker, 100);
    }
    let _ = death_call(&mut world, victim, WorldType::Pvp);
    let got = match world.creatures.get(kicker) {
        Some(CreatureKind::Monster(m)) => m.skill_level_exp,
        _ => panic!("kicker"),
    };
    assert_eq!(got, 0, "IsDead attackers are skipped (`crcombat.cc:917`)");
}

#[test]
fn a_kill_adds_its_experience_to_the_killers_analytics_minute() {
    let mut world = minimal_world();
    let (analytics, mut rx) = crate::analytics::Analytics::channel(16);
    world.analytics = analytics;
    let pos = Position::new(100, 100, 7);
    let hunter = insert_player(&mut world, test_player("Hunter", pos));
    let victim = insert_monster(&mut world, "Rat", pos, 200);
    if let Some(m) = world.creatures.monster_mut(victim) {
        m.experience = 5;
        m.base.damage_map.insert(hunter, 100);
    }
    let (_, grants) = death_call(&mut world, victim, WorldType::Pvp);
    let granted: u64 = grants
        .iter()
        .filter(|g| g.cid == hunter)
        .map(|g| g.amount)
        .sum();
    assert!(granted > 0, "the hunter gets the rat's experience");
    crate::analytics::security::flush_creature(&mut world, hunter);
    let Ok(crate::analytics::AnalyticsEvent::Activity(row)) = rx.try_recv() else {
        panic!("expected an activity row");
    };
    assert_eq!(row.exp_gained, granted);
}
