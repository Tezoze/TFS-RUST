use super::*;
use std::path::Path;

use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::monsters::MonsterDatabase;

use crate::creature::MonsterAiConfig;

fn empty_items() -> ItemDatabase {
    ItemDatabase {
        items: Default::default(),
        client_to_server: Default::default(),
    }
}

fn spell_node(name: &str, attrs: &[(&str, &str)], children: &[(&str, &str)]) -> MonsterSpellNode {
    MonsterSpellNode {
        element: "attack".into(),
        attributes: attrs
            .iter()
            .chain(std::iter::once(&("name", name)))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        attribute_children: children
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

fn load_monster_type(index_name: &str) -> MonsterType {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let items = empty_items();
    let db = MonsterDatabase::load_dir(&Path::new(manifest).join("../../data/monster"), &items)
        .expect("load monsters");
    db.monsters
        .get(&index_name.to_lowercase())
        .cloned()
        .unwrap_or_else(|| panic!("missing monster type {index_name}"))
}

#[test]
fn test_e0_rat_combat_from_xml() {
    let mtype = load_monster_type("rat");
    let cfg = MonsterAiConfig::from_monster_type(&mtype);
    assert_eq!(cfg.melee_skill, 15);
    assert_eq!(cfg.melee_attack, 7);
    assert_eq!(cfg.defense, 3);
    assert_eq!(cfg.armor, 1);
    assert_eq!(cfg.poison_cycles, 0);
    assert!(cfg.spells.is_empty());
}

#[test]
fn test_dragon_strategy_and_losetarget_from_xml() {
    let mtype = load_monster_type("dragon");
    let cfg = MonsterAiConfig::from_monster_type(&mtype);
    assert_eq!(cfg.strategy_nearest, 70);
    assert_eq!(cfg.strategy_health, 10);
    assert_eq!(cfg.strategy_damage, 10);
    assert_eq!(cfg.lose_target_percent, 5);
    assert_eq!(mtype.flags.strategy_random, 10);
}

/// XML `<summons>` merges into CASTING as `SpellImpact::Summon` / Origin r=0
/// (`crnonpl.cc:2647`, `magic.cc` `TSummonImpact`).
#[test]
fn test_giant_spider_summon_spell_from_xml() {
    let mtype = load_monster_type("giant spider");
    assert_eq!(mtype.max_summons, 2);
    assert_eq!(mtype.summons.len(), 1);
    assert_eq!(mtype.summons[0].name, "Poison Spider");
    assert_eq!(mtype.summons[0].delay, 10);
    assert_eq!(mtype.summons[0].max, 2);

    let cfg = MonsterAiConfig::from_monster_type(&mtype);
    let summon = cfg
        .spells
        .iter()
        .find(|s| matches!(s.impact, SpellImpact::Summon { .. }))
        .expect("summon spell from <summons>");
    assert_eq!(summon.delay, 10);
    assert_eq!(summon.shape, SpellShape::Origin);
    assert_eq!(summon.radius, 0);
    assert!(matches!(
        &summon.impact,
        SpellImpact::Summon { race, max, force: false }
            if race == "Poison Spider" && *max == 2
    ));
}

/// Giant spider `poisonfield` → `SpellImpact::Field { Poison }` Destination
/// (`crnonpl.cc:2598` `IMPACT_FIELD` / `TFieldImpact`).
///
/// 772 `giantspider.mon`: `Destination (7, 15, 0, 0) -> Field (2) : 6`
/// — range 7, `CONST_ANI_POISON` (15), disc radius 0 (XML `radius="1"` → `setupArea(1)`).
#[test]
fn test_giant_spider_poisonfield_from_xml() {
    let mtype = load_monster_type("giant spider");
    let cfg = MonsterAiConfig::from_monster_type(&mtype);
    let field = cfg
        .spells
        .iter()
        .find(|s| matches!(s.impact, SpellImpact::Field { .. }))
        .expect("poisonfield spell");
    assert_eq!(field.delay, 6);
    assert_eq!(field.range, 7);
    assert_eq!(
        field.radius, 0,
        "TFS radius=1 → 772 disc radius 0 (center only)"
    );
    assert_eq!(field.shape, SpellShape::Destination);
    assert!(matches!(
        field.impact,
        SpellImpact::Field {
            field_type: MonsterFieldType::Poison
        }
    ));
    assert_eq!(field.shoot_effect, Some(ShootEffect::Poison as u8));
}

/// Field casters: TFS XML `radius` / `shooteffect` → 772 `.mon` Destination params.
///
/// Refs: `demon.mon` `Destination (7,4,0,0) -> Field (1)`; `dragonlord.mon`
/// `(7,4,3,0)`; `warlock.mon` `(7,4,1,0)` + `(7,4,0,0)`; `demodras.mon` `(7,4,5,0)`.
#[test]
fn test_field_casters_radius_and_shoot_match_772_mon() {
    let cases: &[(&str, &[(i32, i32, u8, MonsterFieldType)])] = &[
        // name, [(delay, 772_radius, shoot, field)]
        (
            "demon",
            &[(7, 0, ShootEffect::Fire as u8, MonsterFieldType::Fire)],
        ),
        (
            "dragon lord",
            &[(7, 3, ShootEffect::Fire as u8, MonsterFieldType::Fire)],
        ),
        (
            "fire elemental",
            &[(3, 0, ShootEffect::Fire as u8, MonsterFieldType::Fire)],
        ),
        (
            "witch",
            &[(8, 0, ShootEffect::Fire as u8, MonsterFieldType::Fire)],
        ),
        (
            "warlock",
            &[
                (5, 1, ShootEffect::Fire as u8, MonsterFieldType::Fire),
                (7, 0, ShootEffect::Fire as u8, MonsterFieldType::Fire),
            ],
        ),
        (
            "orshabaal",
            &[(11, 3, ShootEffect::Fire as u8, MonsterFieldType::Fire)],
        ),
        (
            "demodras",
            &[(10, 5, ShootEffect::Fire as u8, MonsterFieldType::Fire)],
        ),
        (
            "minotaur mage",
            &[(9, 0, ShootEffect::Energy as u8, MonsterFieldType::Energy)],
        ),
        (
            "merlkin",
            // 772 uses energy missile (5) for poison field — XML `shooteffect="energy"`.
            &[(7, 0, ShootEffect::Energy as u8, MonsterFieldType::Poison)],
        ),
        (
            "the old widow",
            &[(11, 3, ShootEffect::Poison as u8, MonsterFieldType::Poison)],
        ),
    ];

    for &(name, expected) in cases {
        let mtype = load_monster_type(name);
        let cfg = MonsterAiConfig::from_monster_type(&mtype);
        let mut fields: Vec<_> = cfg
            .spells
            .iter()
            .filter(|s| matches!(s.impact, SpellImpact::Field { .. }))
            .collect();
        fields.sort_by_key(|s| s.delay);
        assert_eq!(fields.len(), expected.len(), "{name}: field spell count");
        for (spell, &(delay, radius, shoot, field_type)) in fields.iter().zip(expected.iter()) {
            assert_eq!(spell.delay, delay, "{name} delay");
            assert_eq!(spell.radius, radius, "{name} 772 disc radius");
            assert_eq!(spell.shape, SpellShape::Destination, "{name} shape");
            assert_eq!(spell.shoot_effect, Some(shoot), "{name} shoot");
            assert!(
                matches!(
                    spell.impact,
                    SpellImpact::Field { field_type: ft } if ft == field_type
                ),
                "{name} field type"
            );
        }
    }
}

#[test]
fn test_dragon_merges_defense_spells_at_spawn() {
    let mtype = load_monster_type("dragon");
    let cfg = MonsterAiConfig::from_monster_type(&mtype);
    assert_eq!(cfg.spells.len(), 3, "2 attacks + 1 healing defense");
    // dragon.mon lists the Actor healing first, then Destination, then Angle.
    assert!(matches!(
        cfg.spells.first().map(|s| &s.impact),
        Some(SpellImpact::Healing { .. })
    ));
}

/// Audit #7: many spell-capable monsters share prebuilt spells; idle passes do not rebuild.
#[test]
fn spell_idle_burst_uses_prebuilt_spells() {
    use std::time::Instant;

    use crate::test_world::support::{
        beat_driven_test_world, ensure_walkable_tile, insert_monster_with_config,
    };
    use tfs_rust_common::Position;

    let mtype = load_monster_type("dragon");
    let cfg = MonsterAiConfig::from_monster_type(&mtype);
    let spell_len = cfg.spells.len();
    assert!(
        spell_len >= 2,
        "dragon must have merged attack/defense spells"
    );

    let mut world = beat_driven_test_world();
    let mut monsters = Vec::new();
    for i in 0..32 {
        let pos = Position::new(200 + (i % 8) as u16, 200 + (i / 8) as u16, 7);
        ensure_walkable_tile(&mut world.map, pos, tfs_rust_common::ItemTypeId(100));
        let id = insert_monster_with_config(&mut world, "Dragon", pos, 200, cfg.clone());
        monsters.push(id);
    }

    // Snapshot spell lengths at spawn — IDLE-1 must not rebuild per pass.
    let spawn_lens: Vec<usize> = monsters
        .iter()
        .map(|&id| {
            world
                .creatures
                .get(id)
                .and_then(|k| match k {
                    crate::creature::CreatureKind::Monster(m) => Some(m.spells.len()),
                    _ => None,
                })
                .unwrap_or(0)
        })
        .collect();
    assert!(spawn_lens.iter().all(|&n| n == spell_len));

    let start = Instant::now();
    for &id in &monsters {
        for _ in 0..4 {
            world.request_idle_stimulus(id);
            // Drain-style: run idle if queue empty.
            if world.creature_todo_queue_empty(id) {
                world.monster_idle_stimulus(id);
            }
        }
    }
    let elapsed = start.elapsed();

    for (i, &id) in monsters.iter().enumerate() {
        let len = world
            .creatures
            .get(id)
            .and_then(|k| match k {
                crate::creature::CreatureKind::Monster(m) => Some(m.spells.len()),
                _ => None,
            })
            .unwrap_or(0);
        assert_eq!(
            len, spawn_lens[i],
            "idle must not rebuild/grow spell vec for monster {i}"
        );
    }
    assert!(
        elapsed.as_secs() < 3,
        "32×4 idle spell passes must stay fast (took {elapsed:?})"
    );
}

#[test]
fn test_e0_cobra_poison_spell_from_xml() {
    let mtype = load_monster_type("cobra");
    let cfg = MonsterAiConfig::from_monster_type(&mtype);
    assert_eq!(cfg.melee_skill, 23);
    assert_eq!(cfg.melee_attack, 15);
    assert_eq!(cfg.poison_cycles, 100);
    assert_eq!(cfg.spells.len(), 1);
    let spell = &cfg.spells[0];
    assert_eq!(spell.delay, 4);
    assert_eq!(spell.range, 5);
    assert_eq!(spell.min_cycle, 6);
    assert_eq!(spell.shape, SpellShape::Victim);
    assert!(matches!(
        spell.impact,
        SpellImpact::Condition {
            condition: ConditionType::Poison,
            cycle: 20,
            min_cycle: 6,
        }
    ));
    // cobra.xml `shooteffect="poison"` / cobra.mon `Victim (5, 15, 0)` → CONST_ANI_POISON.
    assert_eq!(spell.shoot_effect, Some(ShootEffect::Poison as u8));
}

/// Dragon fire wave (`length`+`spread`) → `Angle`; fireball (`target`+`range`+`radius`)
/// → `Destination`. 772 refs: `dragon.mon` `Angle(30,8,7)` / `Destination(7,4,3,7)`.
#[test]
fn test_e0_dragon_fire_spells_shape_mapping() {
    let mtype = load_monster_type("dragon");
    let cfg = MonsterAiConfig::from_monster_type(&mtype);
    // melee + two fire spells (wave + fireball).
    assert!(cfg.spells.len() >= 2, "dragon must parse its fire spells");

    let wave = cfg
        .spells
        .iter()
        .find(|s| s.shape == SpellShape::Angle)
        .expect("dragon fire wave must parse as Angle (length+spread)");
    assert_eq!(wave.length, 8, "length → 772 Range");
    assert_eq!(wave.spread, 3, "spread → 772 Angle/10");
    assert_eq!(wave.delay, 9);
    assert_eq!(wave.area_effect, Some(7), "firearea → CONST_ME_FIREAREA 7");
    assert!(matches!(
        wave.impact,
        SpellImpact::Damage {
            element: CombatType::Fire,
            ..
        }
    ));

    let fireball = cfg
        .spells
        .iter()
        .find(|s| s.shape == SpellShape::Destination)
        .expect("dragon fireball must parse as Destination (target+radius)");
    assert_eq!(fireball.range, 7);
    // XML `radius="4"` → 772 disc radius 3 (`Destination (7, 4, 3, 7)`).
    assert_eq!(fireball.radius, 3);
    assert_eq!(fireball.shoot_effect, Some(ShootEffect::Fire as u8));
    assert!(matches!(
        fireball.impact,
        SpellImpact::Damage {
            element: CombatType::Fire,
            ..
        }
    ));
}

#[test]
fn test_e0_unknown_spell_skipped() {
    let node = spell_node("weirdattack", &[("delay", "1")], &[]);
    assert!(MonsterSpell::try_from_node(&node).is_none());
    let mut mtype = load_monster_type("rat");
    mtype.attack_spells.push(node);
    let snap = combat_from_monster_type(&mtype);
    assert_eq!(snap.spells.len(), 0);
    assert_eq!(snap.melee_skill, 15);
}

#[test]
fn test_e0_runtime_spell_range() {
    let spell = MonsterSpell {
        delay: 4,
        range: 5,
        radius: 0,
        length: 0,
        spread: 0,
        min_cycle: 6,
        shape: SpellShape::Victim,
        impact: SpellImpact::Condition {
            condition: ConditionType::Poison,
            cycle: 20,
            min_cycle: 6,
        },
        shoot_effect: None,
        area_effect: None,
    };
    assert!(runtime_spell_in_attack_range(&spell, 5));
    assert!(!runtime_spell_in_attack_range(&spell, 6));
    assert!(monster_has_melee_strike(15, 1));
    assert!(!monster_has_melee_strike(15, 2));
    assert!(!monster_has_melee_strike(0, 1));
}

fn test_creature_base() -> crate::creature::base::CreatureBase {
    use std::collections::VecDeque;
    use tfs_rust_common::Position;
    use tfs_rust_common::enums::{Direction, SkullType};

    crate::creature::base::CreatureBase {
        name: "Test".into(),
        position: Position::new(100, 100, 7),
        direction: Direction::South,
        health: 100,
        max_health: 100,
        outfit: Default::default(),
        speed: 200,
        base_speed: 200,
        var_speed: 0,
        skull: SkullType::None,
        drunkenness: 0,
        active_conditions: Vec::new(),
        walk_queue: VecDeque::new(),
        walk_destinations: VecDeque::new(),
        last_step: None,
        last_step_cost: 1,
        last_step_ground_speed: 150,
        next_wakeup: None,
        last_step_server_ms: None,
        earliest_walk_server_ms: 0,
        earliest_spell_server_ms: 0,
        earliest_multiuse_server_ms: 0,
        cancel_next_walk: false,
        force_update_follow_path: false,
        walk_update_ticks: 0,
        is_updating_path: false,
        has_follow_path: false,
        movement_blocked: false,
        stairhop_blocked_until: None,
        follow_target: None,
        attack_target: None,
        attack_target_wire: 0,
        master: None,
        master_is_player: false,
        summoned_creatures: 0,
        damage_map: Default::default(),
        last_hit_by: None,
        last_damage_type: CombatType::Physical,
        poison_damage_origin: None,
        fire_damage_origin: None,
        energy_damage_origin: None,
        earliest_attack_ms: 0,
        latest_attack_round: 0,
        earliest_defend_ms: 0,
        last_defend_ms: 0,
        learning_points: 0,
        todo: Default::default(),
        chase_mode: Default::default(),
        last_auto_walk_armed_ms: u64::MAX,
        drop_loot: true,
        skill_loss: true,
        is_dead: false,
        logging_out: false,
        logout_allowed: false,
    }
}

#[test]
fn test_defense_gate_allows_pair_then_blocks() {
    use crate::formulas::{FormulaHooks, Mechanics};
    use crate::sim_glibc_rand::GlibcRngState;
    use tfs_rust_common::ProtocolVersion;

    let mechanics = Mechanics::for_version(ProtocolVersion::V772);
    let hooks = FormulaHooks::default();
    let mut base = test_creature_base();
    let snap = MeleeDefenseSnapshot {
        defense_skill: 0,
        defense_value: 10,
        armor: 0,
        defend_mode: FightMode::Balanced,
        has_shield: false,
    };
    let parity = GlibcRngState::seed(7);

    let _ = roll_target_defense(&mut base, 1000, &mechanics.profile, &hooks, snap, &parity);
    assert_eq!(base.last_defend_ms, 1000);
    assert_eq!(base.earliest_defend_ms, 2000);

    let _ = roll_target_defense(&mut base, 2100, &mechanics.profile, &hooks, snap, &parity);
    assert_eq!(base.last_defend_ms, 2100);
    assert_eq!(base.earliest_defend_ms, 3000);

    let blocked = roll_target_defense(&mut base, 2200, &mechanics.profile, &hooks, snap, &parity);
    assert_eq!(
        blocked, 0,
        "defense must gate until LastDefendTime + 2000 ms"
    );
}

#[test]
fn test_defend_fight_mode_non_attacker_is_defensive() {
    use crate::creature::{CreatureKind, Monster};
    use tfs_rust_common::Position;

    let base = test_creature_base();
    let m = Monster::with_config(base, Position::new(100, 100, 7), MonsterAiConfig::default());
    let snap = melee_defense_snapshot(&CreatureKind::Monster(m), 0);
    assert_eq!(snap.defend_mode, FightMode::Defensive);
}

/// Player Following forces DEFENSIVE even when AttackDest is set (`crcombat.cc:245-247`).
#[test]
fn test_defend_fight_mode_player_following_is_defensive() {
    use crate::creature::CreatureKind;
    use crate::ids::CreatureId;
    use crate::test_support::sim_hero_player;
    use tfs_rust_common::Position;

    let dummy = CreatureId::default();
    let mut player = sim_hero_player("Hero", Position::new(100, 100, 7));
    player.attack_mode = FightMode::Offensive;
    player.base.attack_target = Some(dummy);
    player.base.follow_target = Some(dummy);
    assert_eq!(
        defend_fight_mode_for_target(&CreatureKind::Player(player), 0),
        FightMode::Defensive,
        "Following must force DEFENSIVE defend mode"
    );
}

/// Monster chase `follow_target` is not Combat.Following — keep Balanced when attacking.
#[test]
fn test_defend_fight_mode_monster_chase_follow_stays_balanced() {
    use crate::creature::{CreatureKind, Monster};
    use crate::ids::CreatureId;
    use tfs_rust_common::Position;

    let mut base = test_creature_base();
    let dummy = CreatureId::default();
    base.attack_target = Some(dummy);
    base.follow_target = Some(dummy); // pathfinding chase, not Following
    let m = Monster::with_config(base, Position::new(100, 100, 7), MonsterAiConfig::default());
    assert_eq!(
        defend_fight_mode_for_target(&CreatureKind::Monster(m), 0),
        FightMode::Balanced
    );
}

#[test]
fn test_e4_marid_fire_energy_parse() {
    let mtype = load_monster_type("marid");
    let cfg = MonsterAiConfig::from_monster_type(&mtype);
    let fire = cfg
        .spells
        .iter()
        .find(|s| {
            matches!(
                s.impact,
                SpellImpact::Damage {
                    element: CombatType::Fire,
                    ..
                }
            )
        })
        .expect("marid fire spell");
    assert_eq!(fire.delay, 2);
    assert_eq!(fire.range, 7);
    assert_eq!(fire.shape, SpellShape::Victim);
    assert!(matches!(
        fire.impact,
        SpellImpact::Damage {
            element: CombatType::Fire,
            base: 75,
            variation: 35,
        }
    ));
    assert_eq!(fire.shoot_effect, Some(ShootEffect::Fire as u8));

    let energy_cond = cfg
        .spells
        .iter()
        .find(|s| {
            matches!(
                s.impact,
                SpellImpact::Condition {
                    condition: ConditionType::Energy,
                    ..
                }
            )
        })
        .expect("marid energycondition");
    assert_eq!(energy_cond.shape, SpellShape::Origin);
    // XML `radius="3"` → 772 `Origin (2, …)` disc radius (`marid.mon`).
    assert_eq!(energy_cond.radius, 2);

    let lifedrain = cfg
        .spells
        .iter()
        .find(|s| {
            matches!(
                s.impact,
                SpellImpact::Damage {
                    element: CombatType::LifeDrain,
                    ..
                }
            )
        })
        .expect("marid lifedrain");
    assert_eq!(lifedrain.shoot_effect, Some(ShootEffect::Death as u8));
}

/// Ghoul XML `lifedrain … range="1"` → 772 `Victim (1,0,0)` (`ghoul.mon`), not Actor.
/// Regression: `range > 1` left melee-range drains as self-casts.
#[test]
fn test_e0_ghoul_lifedrain_range_1_is_victim() {
    let mtype = load_monster_type("ghoul");
    let cfg = MonsterAiConfig::from_monster_type(&mtype);
    let drain = cfg
        .spells
        .iter()
        .find(|s| {
            matches!(
                s.impact,
                SpellImpact::Damage {
                    element: CombatType::LifeDrain,
                    ..
                }
            )
        })
        .expect("ghoul lifedrain");
    assert_eq!(drain.range, 1);
    assert_eq!(
        drain.shape,
        SpellShape::Victim,
        "range=1 must be Victim (player), not Actor (self)"
    );
}

#[test]
fn test_e4_drunk_and_speed_parse() {
    let node = spell_node(
        "drunk",
        &[
            ("delay", "5"),
            ("range", "7"),
            ("duration", "60000"),
            ("drunkness", "120"),
        ],
        &[("shooteffect", "energy")],
    );
    let spell = MonsterSpell::try_from_node(&node).expect("drunk spell");
    assert_eq!(spell.shape, SpellShape::Victim);
    assert!(matches!(
        spell.impact,
        SpellImpact::Drunk {
            drunkness: 120,
            duration: 60000
        }
    ));

    let speed_node = spell_node(
        "speed",
        &[
            ("delay", "8"),
            ("duration", "15000"),
            ("speed", "-75"),
            ("speedvariation", "25"),
            ("range", "7"),
        ],
        &[],
    );
    let speed = MonsterSpell::try_from_node(&speed_node).expect("speed spell");
    assert!(matches!(
        speed.impact,
        SpellImpact::Speed {
            percent: -75,
            variation: 25,
            duration: 15000,
        }
    ));
}

#[test]
fn test_cobra_poison_immunity_from_xml() {
    let mtype = load_monster_type("cobra");
    let cfg = MonsterAiConfig::from_monster_type(&mtype);
    assert!(cfg.immunity_poison, "cobra.xml immunity poison=1");
    let rat = MonsterAiConfig::from_monster_type(&load_monster_type("rat"));
    assert!(!rat.immunity_poison);
}

#[test]
fn test_ancient_scarab_paralyze_life_drain_from_xml() {
    let mtype = load_monster_type("ancient scarab");
    let cfg = MonsterAiConfig::from_monster_type(&mtype);
    assert!(cfg.immunity_paralyze, "ancient scarab.xml paralyze=1");
    assert!(cfg.immunity_outfit, "ancient scarab.xml outfit=1");
    assert!(cfg.immunity_life_drain, "ancient scarab.xml lifedrain=1");
    assert!(cfg.see_invisible, "ancient scarab.xml invisible=1");
    let cobra = MonsterAiConfig::from_monster_type(&load_monster_type("cobra"));
    assert!(cobra.immunity_poison);
    assert!(!cobra.immunity_paralyze);
    assert!(!cobra.immunity_life_drain);
}

#[test]
fn test_creature_immune_paralyze_respects_spawn_flag() {
    use crate::creature::{CreatureKind, Monster};
    use tfs_rust_common::Position;

    let mut cfg = MonsterAiConfig::default();
    cfg.immunity_paralyze = true;
    let m = Monster::with_config(test_creature_base(), Position::new(100, 100, 7), cfg);
    assert!(creature_immune_paralyze(&CreatureKind::Monster(m)));
}

#[test]
fn test_creature_immune_poison_respects_spawn_flag() {
    use crate::creature::{CreatureKind, Monster};
    use tfs_rust_common::Position;

    let mut cfg = MonsterAiConfig::default();
    cfg.immunity_poison = true;
    let m = Monster::with_config(test_creature_base(), Position::new(100, 100, 7), cfg);
    assert!(creature_immune_poison(&CreatureKind::Monster(m)));
}

#[test]
fn test_parse_poison_and_manadrain_damage() {
    let poison = MonsterSpell::try_from_node(&spell_node(
        "poison",
        &[
            ("delay", "5"),
            ("range", "7"),
            ("min", "-50"),
            ("max", "-100"),
        ],
        &[("shooteffect", "poison")],
    ))
    .expect("poison");
    assert!(matches!(
        poison.impact,
        SpellImpact::Damage {
            element: CombatType::Earth,
            ..
        }
    ));

    let mana = MonsterSpell::try_from_node(&spell_node(
        "manadrain",
        &[
            ("delay", "5"),
            ("range", "7"),
            ("min", "-20"),
            ("max", "-40"),
        ],
        &[],
    ))
    .expect("manadrain");
    assert!(matches!(
        mana.impact,
        SpellImpact::Damage {
            element: CombatType::ManaDrain,
            ..
        }
    ));
}

#[test]
fn test_parse_shoot_knife_rock_stone() {
    assert_eq!(
        parse_shoot_effect_name("throwingknife"),
        Some(ShootEffect::ThrowingKnife as u8)
    );
    assert_eq!(
        parse_shoot_effect_name("smallstone"),
        Some(ShootEffect::SmallStone as u8)
    );
    assert_eq!(
        parse_shoot_effect_name("largerock"),
        Some(ShootEffect::LargeRock as u8)
    );
    assert_eq!(
        parse_shoot_effect_name("infernalbolt"),
        Some(ShootEffect::InfernalBolt as u8)
    );
    assert_eq!(
        parse_shoot_effect_name("whirldwindclub"),
        Some(ShootEffect::WhirlwindClub as u8)
    );
    assert_eq!(
        parse_shoot_effect_name("etherealspear"),
        Some(ShootEffect::EtherealSpear as u8)
    );
}

#[test]
fn test_parse_outfit_and_invisible() {
    let outfit = MonsterSpell::try_from_node(&spell_node(
        "outfit",
        &[
            ("delay", "6"),
            ("duration", "20000"),
            ("range", "7"),
            ("monster", "Rabbit"),
        ],
        &[],
    ))
    .expect("outfit");
    assert!(matches!(
        &outfit.impact,
        SpellImpact::Outfit {
            monster: Some(name),
            item: None,
            duration: 20000,
        } if name == "Rabbit"
    ));
    assert!(outfit.impact.is_aggressive());

    let invis = MonsterSpell::try_from_node(&spell_node(
        "invisible",
        &[("delay", "12"), ("duration", "2000")],
        &[],
    ))
    .expect("invisible");
    assert!(matches!(
        invis.impact,
        SpellImpact::Invisible { duration: 2000 }
    ));
    assert!(invis.impact.is_aggressive());
}

#[test]
fn test_drunk_power_and_speed_mdact_helpers() {
    assert_eq!(drunk_power_from_xml(120), 6);
    assert_eq!(drunk_power_from_xml(60), 3);
    assert_eq!(drunk_power_from_xml(140), 6);
    assert_eq!(duration_ms_to_rounds(30000), Some(30));
    assert_eq!(duration_ms_to_rounds(3000), Some(3));
    assert_eq!(speed_mdact(100, 60), 60);
    assert_eq!(speed_mdact(100, -50), -50);
    assert_eq!(speed_mdact(100, -120), -120); // -Act - 20
    // Level-1 go 70: haste 30% → 21, strong haste 70% → 49, paralyze −101 → −90.
    assert_eq!(spell_speed_flat_delta(70, 30), 21);
    assert_eq!(spell_speed_flat_delta(70, 70), 49);
    assert_eq!(spell_speed_flat_delta(70, -101), -90);
    assert_eq!(spell_speed_flat_delta(70, 200), 200);
    assert!(
        SpellImpact::Speed {
            percent: 60,
            variation: 5,
            duration: 3000,
        }
        .is_aggressive()
    );
    assert!(
        SpellImpact::Speed {
            percent: -75,
            variation: 25,
            duration: 15000,
        }
        .is_aggressive()
    );
}

#[test]
fn test_fist_only_weapon_distance() {
    assert_eq!(monster_weapon_attack_distance(0, true), 1);
    assert_eq!(monster_weapon_attack_distance(50, false), 1);
}

fn load_860_type(index_name: &str) -> Option<MonsterType> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    if !root.join("versions/860/monster/hydra.lua").is_file() {
        return None;
    }
    let paths =
        tfs_rust_common::DataPaths::for_version(&root, tfs_rust_common::ProtocolVersion::V860);
    let db = MonsterDatabase::load_paths(&paths, &empty_items()).expect("load monsters");
    db.monsters.get(index_name).cloned()
}

fn damage_spells(snap: &MonsterCombatSnapshot, element: CombatType) -> Vec<(i32, i32, i32)> {
    snap.spells
        .iter()
        .filter_map(|s| match s.impact {
            SpellImpact::Damage {
                element: e,
                base,
                variation,
            } if e == element => Some((s.delay, base - variation, base + variation)),
            _ => None,
        })
        .collect()
}

/// 8.11 (TibiaWiki Updates/8.11): the hydra gains an ice strike and its hot water wave does
/// ice damage; the giant spider gains a poison missile (2010 pages: Ice Missile 71-153,
/// Hot Water Wave 100-250, Stalagmite 40-70). 7.72 keeps neither.
#[test]
fn creatures_860_have_the_8_11_spells() {
    let Some(hydra) = load_860_type("hydra") else {
        return;
    };
    let snap = combat_from_monster_type(&hydra);
    let ice = damage_spells(&snap, CombatType::Ice);
    assert_eq!(ice.len(), 2, "{ice:?}");
    assert!(ice.contains(&(7, 100, 250)), "hot water wave {ice:?}");
    assert!(ice.contains(&(10, 71, 153)), "ice missile {ice:?}");
    assert!(
        damage_spells(&snap, CombatType::Physical).is_empty(),
        "the wave is no longer physical"
    );
    let missile = snap
        .spells
        .iter()
        .find(|s| s.delay == 10 && matches!(s.impact, SpellImpact::Damage { .. }))
        .expect("ice missile");
    assert_eq!(missile.shape, SpellShape::Victim);
    assert_eq!(missile.shoot_effect, Some(ShootEffect::SmallIce as u8));

    let spider = load_860_type("giant spider").expect("giant spider");
    let earth = damage_spells(&combat_from_monster_type(&spider), CombatType::Earth);
    assert_eq!(earth, vec![(10, 40, 70)]);

    let hydra_772 = load_monster_type("hydra");
    assert!(damage_spells(&combat_from_monster_type(&hydra_772), CombatType::Ice).is_empty());
    let spider_772 = load_monster_type("giant spider");
    assert!(damage_spells(&combat_from_monster_type(&spider_772), CombatType::Earth).is_empty());
}
