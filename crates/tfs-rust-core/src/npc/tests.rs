//! NPC-4/5 unit and fixture-driven dialogue tests.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tfs_rust_common::ItemTypeId;

use tfs_rust_common::Position;
use tfs_rust_common::enums::{ConditionType, Direction};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::npc_import::{lower_npc, parse_npc_file};
use tfs_rust_content::npcs::{
    DialogueAction, DialogueExpr, DialoguePolicy, DialoguePredicate, DialogueProgram, DialogueRule,
    DialogueSituation, ExprOp, NpcAppearance, NpcDatabase, NpcMovement, PendingNpcDefinition,
    SessionVar, SourceSpan, validate_pending_definitions,
};
use tfs_rust_content::otb::ItemType;

use super::events::{DialogueEvent, DialogueSituationKind, DialogueTrace, MutateOp, QueueOp};
use super::expr::{EvalContext, PlayerVocationKind, eval_expr, format_npc_response};
use super::match_rule::match_dialogue_rule;
use super::words::{search_for_number, search_for_word};
use crate::condition::{ActiveCondition, ConditionData};
use crate::container::{Container, ContainerIterator};
use crate::creature::{CreatureKind, Npc, NpcActivity, NpcRuntimeState, Outfit};
use crate::formulas::NpcTuning;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::item::Item;
use crate::player::inventory::money::{ITEM_CRYSTAL_COIN, ITEM_GOLD_COIN, ITEM_PLATINUM_COIN};
use crate::test_support::{
    ensure_walkable_tile, insert_player, minimal_creature_base, sim_hero_player,
};

mod audit_medium;

fn span() -> SourceSpan {
    SourceSpan {
        file: "t".into(),
        line: 1,
        column: 1,
        original_file: "t".into(),
        original_line: 1,
    }
}

fn listed_spell_nr(name: &str) -> i32 {
    crate::spell::learn::spell_nr_for_name(&Default::default(), name).unwrap_or(0)
}

fn load_quentin_db() -> Option<Arc<NpcDatabase>> {
    let root =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/cipsoft-772/runtime/npc");
    if !root.exists() {
        return None;
    }
    let path = root.join("quentin.npc");
    let file = parse_npc_file(&root, &path).ok()?;
    let pending = lower_npc(file, None).ok()?;
    let db = validate_pending_definitions(vec![pending], None).ok()?;
    Some(Arc::new(db))
}

/// A 7.72 client: from 8.2 on an NPC talks to each player in the NPC channel.
fn minimal_world() -> GameWorld {
    let mut world = crate::test_support::minimal_world();
    world.codec =
        tfs_rust_net::Codec::from_version(tfs_rust_common::ProtocolVersion::V772).expect("codec");
    world
}

fn place_tiles(world: &mut GameWorld, center: Position) {
    for dx in -3..=3 {
        for dy in -3..=3 {
            ensure_walkable_tile(
                &mut world.map,
                Position::new(
                    (i32::from(center.x) + dx).max(0) as u16,
                    (i32::from(center.y) + dy).max(0) as u16,
                    center.z,
                ),
                ItemTypeId(100),
            );
        }
    }
}

/// Place an NPC instance from the database without spawn-slot / PZ placement gates.
fn insert_npc_from_db(world: &mut GameWorld, name: &str, pos: Position) -> CreatureId {
    let def = world
        .npcs_db
        .get_by_name(name)
        .cloned()
        .unwrap_or_else(|| panic!("missing npc def {name}"));
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let policy = def
        .dialogue
        .as_ref()
        .map_or(DialoguePolicy::QueuedSingleFocus, |d| d.policy);
    let mut base = minimal_creature_base();
    base.name = def.name.clone();
    base.position = pos;
    base.direction = Direction::South;
    base.health = def.health_max as i32;
    base.max_health = def.health_max as i32;
    base.outfit = Outfit {
        look_type: i32::from(def.appearance.look_type),
        look_head: i32::from(def.appearance.look_head),
        look_body: i32::from(def.appearance.look_body),
        look_legs: i32::from(def.appearance.look_legs),
        look_feet: i32::from(def.appearance.look_feet),
        look_addons: 0,
        look_type_ex: i32::from(def.appearance.look_type_ex),
        look_mount: 0,
    };
    base.speed = i32::from(def.movement.speed);
    base.base_speed = i32::from(def.movement.speed);
    let cid = world.creatures.insert(CreatureKind::Npc(Npc {
        base,
        definition: def.id,
        speech_bubble: def.speech_bubble,
        wire_id: 0,
        runtime: NpcRuntimeState::at_home(pos, def.movement.radius, policy),
    }));
    world.map.register_creature_at(pos, cid);
    cid
}

fn eval_ctx<'a>(
    inv: &'a dyn Fn(i32) -> i32,
    quest: &'a dyn Fn(u32) -> i32,
    sk: &'a dyn Fn(i32) -> i32,
    sl: &'a dyn Fn(i32) -> i32,
    rng: &'a mut dyn FnMut(i32, i32) -> i32,
) -> EvalContext<'a> {
    EvalContext {
        topic: 0,
        price: 0,
        amount: 0,
        item_type: 0,
        data: 0,
        captures: [-1, -1],
        player_name: "Hero",
        player_hp: 100,
        player_level: 8,
        player_magic_level: 0,
        player_sex: 1,
        player_vocation: PlayerVocationKind::None,
        player_premium: false,
        player_promoted: false,
        player_pz_block: false,
        burning: 0,
        poison: 0,
        inventory_count: inv,
        quest_value: quest,
        spell_known: sk,
        spell_nr: &listed_spell_nr,
        spell_level: sl,
        rng,
        game_hour: 10,
        game_minute: 0,
        world_pvp_enforced: false,
        world_non_pvp: false,
        tuning: NpcTuning::classic_772(),
        session_string: String::new(),
    }
}

#[test]
fn word_match_respects_dollar_boundary() {
    assert!(search_for_word("hi$", "hi").is_some());
    assert!(search_for_word("hi$", "high").is_none());
    assert_eq!(search_for_number(1, "roll 99 please"), Some(5));
}

#[test]
fn select_bang_short_circuits() {
    let sp = span();
    let program = DialogueProgram {
        policy: DialoguePolicy::QueuedSingleFocus,
        rules: vec![
            DialogueRule {
                predicates: vec![
                    DialoguePredicate::Situation {
                        kind: DialogueSituation::Default,
                        span: sp.clone(),
                    },
                    DialoguePredicate::Words {
                        patterns: vec!["help".into()],
                        span: sp.clone(),
                    },
                    DialoguePredicate::Words {
                        patterns: vec!["me".into()],
                        span: sp.clone(),
                    },
                ],
                actions: vec![DialogueAction::Say {
                    text: "longer".into(),
                    span: sp.clone(),
                }],
                span: sp.clone(),
            },
            DialogueRule {
                predicates: vec![
                    DialoguePredicate::Situation {
                        kind: DialogueSituation::Default,
                        span: sp.clone(),
                    },
                    DialoguePredicate::Words {
                        patterns: vec!["help$".into()],
                        span: sp.clone(),
                    },
                    DialoguePredicate::Select { span: sp.clone() },
                ],
                actions: vec![DialogueAction::Say {
                    text: "bang".into(),
                    span: sp.clone(),
                }],
                span: sp,
            },
        ],
    };
    let inv = |_id: i32| 0i32;
    let quest = |_id: u32| 0i32;
    let sk = |_id: i32| 0i32;
    let sl = |_id: i32| 0i32;
    let mut rng = |a: i32, _b: i32| a;
    let mut ctx = eval_ctx(&inv, &quest, &sk, &sl, &mut rng);
    let m = match_dialogue_rule(&program, "help", DialogueSituationKind::Default, &mut ctx)
        .expect("match");
    assert_eq!(m.rule_index, 1);
}

#[test]
fn capture_applies_numeric_cap() {
    let sp = span();
    let program = DialogueProgram {
        policy: DialoguePolicy::QueuedSingleFocus,
        rules: vec![DialogueRule {
            predicates: vec![
                DialoguePredicate::Situation {
                    kind: DialogueSituation::Default,
                    span: sp.clone(),
                },
                DialoguePredicate::Words {
                    patterns: vec!["bet".into()],
                    span: sp.clone(),
                },
                DialoguePredicate::NumericCapture {
                    slot: 1,
                    span: sp.clone(),
                },
            ],
            actions: vec![DialogueAction::Nop { span: sp.clone() }],
            span: sp,
        }],
    };
    let inv = |_id: i32| 0i32;
    let quest = |_id: u32| 0i32;
    let sk = |_id: i32| 0i32;
    let sl = |_id: i32| 0i32;
    let mut rng = |a: i32, _b: i32| a;
    let mut ctx = eval_ctx(&inv, &quest, &sk, &sl, &mut rng);
    let m = match_dialogue_rule(
        &program,
        "bet 999",
        DialogueSituationKind::Default,
        &mut ctx,
    )
    .unwrap();
    assert_eq!(m.captures.values[0], 500);
}

#[test]
fn greeting_farewell_trace() {
    let Some(db) = load_quentin_db() else {
        eprintln!("skip: reference quentin.npc missing");
        return;
    };
    let mut world = minimal_world();
    world.npcs_db = db;
    world.mechanics.profile.npc = NpcTuning::classic_772();
    world.clock.round_nr = 100;
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);

    let npc = insert_npc_from_db(&mut world, "Quentin", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);
    // Sector index: the sleep check after "bye" must see the player (`crnonpl.cc:1762`).
    world
        .map
        .register_creature_at(Position::new(101, 100, 7), p1);

    let mut trace = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut trace);

    assert!(
        trace
            .events
            .iter()
            .any(|e| matches!(e, DialogueEvent::Situation { name: "ADDRESS" }))
    );
    assert!(trace.events.iter().any(|e| matches!(
        e,
        DialogueEvent::Say { text, .. } if text.contains("Welcome, adventurer Hero!")
    )));
    assert!(
        trace
            .events
            .iter()
            .any(|e| matches!(e, DialogueEvent::TurnTo { player } if *player == p1))
    );
    assert!(trace.events.iter().any(|e| matches!(
        e,
        DialogueEvent::Set {
            var: "topic",
            value: 0
        }
    )));
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n))
            if n.runtime.activity == NpcActivity::Talking && n.runtime.focus == Some(p1)
    ));

    let mut trace2 = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "bye", &mut trace2);
    assert!(
        trace2
            .events
            .iter()
            .any(|e| matches!(e, DialogueEvent::Situation { name: "DEFAULT" }))
    );
    assert!(trace2.events.iter().any(|e| matches!(
        e,
        DialogueEvent::Say { text, .. } if text == "Good bye, Hero!"
    )));
    // Say then Idle → Leaving until `ToDoChangeState` executes (`crnonpl.cc:1219-1222`).
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.activity == NpcActivity::Leaving
    ));
    // Drain reply waits + ChangeState to Idle.
    world.clock.server_ms = world.clock.server_ms.saturating_add(20_000);
    crate::test_support::drain_todos_until_idle(&mut world);
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n))
            if n.runtime.activity == NpcActivity::Idle && n.runtime.focus.is_none()
    ));
}

#[test]
fn two_player_busy_queue_and_timeout() {
    let Some(db) = load_quentin_db() else {
        eprintln!("skip: reference quentin.npc missing");
        return;
    };
    let mut world = minimal_world();
    world.npcs_db = db;
    world.mechanics.profile.npc = NpcTuning::classic_772();
    world.clock.round_nr = 800;
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);

    let npc = insert_npc_from_db(&mut world, "Quentin", home);
    let mut h1 = sim_hero_player("Hero", Position::new(101, 100, 7));
    h1.base.name = "Hero".into();
    let p1 = insert_player(&mut world, h1);
    let mut h2 = sim_hero_player("Other", Position::new(102, 100, 7));
    h2.base.name = "Other".into();
    let p2 = insert_player(&mut world, h2);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);
    let last = match world.creatures.get(npc) {
        Some(CreatureKind::Npc(n)) => n.runtime.last_talk_round,
        _ => panic!("npc"),
    };
    assert_eq!(last, 807, "TalkDelay/1000 + RoundNr after welcome reply");

    let mut t2 = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p2, "hi", &mut t2);
    assert!(
        t2.events
            .iter()
            .any(|e| matches!(e, DialogueEvent::Situation { name: "BUSY" }))
    );
    assert!(t2.events.iter().any(|e| matches!(
        e,
        DialogueEvent::Queue {
            op: QueueOp::Push,
            player,
            ..
        } if *player == p2
    )));
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.focus == Some(p1)
    ));

    // `RoundNr > LastTalk + 30` (`crnonpl.c:1234`): 807 + 30 is still in the window.
    world.clock.round_nr = 838;
    let mut t3 = DialogueTrace::default();
    world.npc_idle_stimulus(npc, &mut t3);
    assert!(
        t3.events
            .iter()
            .any(|e| matches!(e, DialogueEvent::Situation { name: "VANISH" }))
    );
    assert!(t3.events.iter().any(|e| matches!(
        e,
        DialogueEvent::Situation {
            name: "ADDRESSQUEUE"
        }
    )));
    assert!(t3.events.iter().any(|e| matches!(
        e,
        DialogueEvent::Say { text, .. } if text.contains("Welcome, adventurer Other!")
    )));
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.focus == Some(p2)
    ));
}

#[test]
fn speech_candidates_same_floor_range() {
    let Some(db) = load_quentin_db() else {
        return;
    };
    let mut world = minimal_world();
    world.npcs_db = db;
    world.mechanics.profile.npc = NpcTuning::classic_772();
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    ensure_walkable_tile(&mut world.map, Position::new(120, 100, 7), ItemTypeId(100));
    ensure_walkable_tile(&mut world.map, Position::new(101, 100, 6), ItemTypeId(100));

    let mut hero = sim_hero_player("Hero", home);
    hero.base.name = "Hero".into();
    let speaker = insert_player(&mut world, hero);
    let near = insert_npc_from_db(&mut world, "Quentin", Position::new(101, 100, 7));
    let _far = insert_npc_from_db(&mut world, "Quentin", Position::new(120, 100, 7));
    let _other_z = insert_npc_from_db(&mut world, "Quentin", Position::new(101, 100, 6));

    let cands = super::stimulus::collect_npc_speech_candidates(&world, speaker, home);
    assert!(cands.contains(&near));
    assert_eq!(cands.len(), 1, "far and other-floor excluded: {cands:?}");
}

#[test]
fn remove_player_releases_focus_via_vanish() {
    let Some(db) = load_quentin_db() else {
        return;
    };
    let mut world = minimal_world();
    world.npcs_db = db;
    world.mechanics.profile.npc = NpcTuning::classic_772();
    world.clock.round_nr = 100;
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);

    let npc = insert_npc_from_db(&mut world, "Quentin", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.focus == Some(p1)
    ));

    world.remove_creature(p1);
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n))
            if n.runtime.focus.is_none() && n.runtime.activity == NpcActivity::Idle
    ));
}

// --- NPC-5: mutating actions ---

fn stackable_coin(server_id: ItemTypeId) -> ItemType {
    let mut it = crate::test_support::pickup_item_type(server_id);
    it.flags |= 1 << 7; // FLAG_STACKABLE
    it
}

fn fluid_container(server_id: ItemTypeId) -> ItemType {
    let mut it = crate::test_support::pickup_item_type(server_id);
    it.group = 12; // `ItemType::GROUP_FLUID`
    it
}

fn rune_item_type(server_id: ItemTypeId, charges: u32) -> ItemType {
    let mut it = crate::test_support::pickup_item_type(server_id);
    it.type_tag = 10; // `ItemTypes_t::ITEM_TYPE_RUNE`
    it.charges = charges;
    it
}

fn npc5_world() -> GameWorld {
    let mut world = minimal_world();
    let mut items = HashMap::new();
    items.insert(
        1987u16,
        crate::test_support::bag_item_type(ItemTypeId(1987)),
    );
    items.insert(ITEM_GOLD_COIN.get(), stackable_coin(ITEM_GOLD_COIN));
    items.insert(ITEM_PLATINUM_COIN.get(), stackable_coin(ITEM_PLATINUM_COIN));
    items.insert(ITEM_CRYSTAL_COIN.get(), stackable_coin(ITEM_CRYSTAL_COIN));
    items.insert(2006u16, fluid_container(ItemTypeId(2006)));
    world.items_db = Arc::new(ItemDatabase {
        items: tfs_rust_content::items::key_by_item_type_id(items),
        client_to_server: HashMap::new(),
    });
    world.mechanics.profile.npc = NpcTuning::classic_772();
    world
}

fn equip_backpack(world: &mut GameWorld, cid: CreatureId) {
    let bag = world.items.insert(Item::new_single(1987));
    world.container_registry.register(Container::new(bag, 20));
    if let Some(p) = world.creatures.player_mut(cid) {
        p.equipment_slots[2] = Some(bag);
    }
}

fn give_gold(world: &mut GameWorld, cid: CreatureId, count: u16) {
    equip_backpack(world, cid);
    world
        .player_add_item_count(cid, ITEM_GOLD_COIN, u32::from(count), -1)
        .expect("give gold");
}

fn register_named_npc(world: &mut GameWorld, pending: PendingNpcDefinition) {
    let db = validate_pending_definitions(vec![pending], None).expect("validate npc");
    world.npcs_db = Arc::new(db);
}

fn pending_with_rules(name: &str, rules: Vec<DialogueRule>) -> PendingNpcDefinition {
    PendingNpcDefinition {
        name: name.into(),
        source_file: "test.lua".into(),
        appearance: NpcAppearance::default(),
        health_max: 100,
        movement: NpcMovement::default(),
        speech_bubble: 0,
        sex: 1,
        race: 0,
        parameters: Default::default(),
        voices: Vec::new(),
        dialogue: Some(DialogueProgram {
            policy: DialoguePolicy::QueuedSingleFocus,
            rules,
        }),
        shop: None,
        custom_predicates: Vec::new(),
        custom_actions: Vec::new(),
        ..Default::default()
    }
}

#[test]
fn money_create_delete_and_insufficient() {
    let mut world = npc5_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let cid = insert_player(&mut world, sim_hero_player("Hero", pos));
    equip_backpack(&mut world, cid);

    world.player_create_money(cid, 250).expect("create money");
    assert_eq!(world.player_count_money(cid), 250);
    assert_eq!(
        world.player_get_item_type_count(cid, ITEM_GOLD_COIN, -1),
        50
    );
    assert_eq!(
        world.player_get_item_type_count(cid, ITEM_PLATINUM_COIN, -1),
        2
    );

    world.player_delete_money(cid, 30).expect("delete 30");
    assert_eq!(world.player_count_money(cid), 220);

    let before_g = world.player_get_item_type_count(cid, ITEM_GOLD_COIN, -1);
    let before_p = world.player_get_item_type_count(cid, ITEM_PLATINUM_COIN, -1);
    assert!(world.player_delete_money(cid, 10_000).is_err());
    assert_eq!(
        world.player_get_item_type_count(cid, ITEM_GOLD_COIN, -1),
        before_g
    );
    assert_eq!(
        world.player_get_item_type_count(cid, ITEM_PLATINUM_COIN, -1),
        before_p
    );
}

#[test]
fn bank_change_delete_then_create_ordering() {
    let sp = span();
    let rules = vec![
        DialogueRule {
            predicates: vec![DialoguePredicate::Situation {
                kind: DialogueSituation::Address,
                span: sp.clone(),
            }],
            actions: vec![DialogueAction::Say {
                text: "Welcome %N!".into(),
                span: sp.clone(),
            }],
            span: sp.clone(),
        },
        DialogueRule {
            predicates: vec![
                DialoguePredicate::Situation {
                    kind: DialogueSituation::Default,
                    span: sp.clone(),
                },
                DialoguePredicate::Words {
                    patterns: vec!["change".into()],
                    span: sp.clone(),
                },
                DialoguePredicate::Expression {
                    expr: DialogueExpr::Count {
                        item: Box::new(DialogueExpr::Lit(i32::from(ITEM_GOLD_COIN.get()))),
                    },
                    op: ExprOp::Ge,
                    rhs: DialogueExpr::Lit(200),
                    span: sp.clone(),
                },
            ],
            actions: vec![
                DialogueAction::Say {
                    text: "Here you are.".into(),
                    span: sp.clone(),
                },
                DialogueAction::Delete {
                    item: DialogueExpr::Lit(i32::from(ITEM_GOLD_COIN.get())),
                    count: DialogueExpr::Lit(200),
                    span: sp.clone(),
                },
                DialogueAction::SetSession {
                    var: SessionVar::Amount,
                    expr: DialogueExpr::Lit(2),
                    span: sp.clone(),
                },
                DialogueAction::Create {
                    item: DialogueExpr::Lit(i32::from(ITEM_PLATINUM_COIN.get())),
                    count: DialogueExpr::Session(SessionVar::Amount),
                    span: sp.clone(),
                },
            ],
            span: sp,
        },
    ];
    let mut world = npc5_world();
    register_named_npc(&mut world, pending_with_rules("Eva", rules));
    world.clock.round_nr = 400;
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let npc = insert_npc_from_db(&mut world, "Eva", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);
    give_gold(&mut world, p1, 250);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);
    let mut t2 = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "change", &mut t2);

    let mut saw_delete = false;
    let mut saw_create = false;
    for e in &t2.events {
        match e {
            DialogueEvent::Mutate {
                op:
                    MutateOp::DeleteItem {
                        item_id: 3031,
                        count: 200,
                    },
                ..
            } => {
                assert!(!saw_create, "delete before create");
                saw_delete = true;
            }
            DialogueEvent::Mutate {
                op:
                    MutateOp::CreateItem {
                        item_id: 3035,
                        count: 2,
                    },
                ..
            } => {
                assert!(saw_delete, "create after delete");
                saw_create = true;
            }
            _ => {}
        }
    }
    assert!(saw_delete && saw_create);
    assert_eq!(world.player_get_item_type_count(p1, ITEM_GOLD_COIN, -1), 50);
    assert_eq!(
        world.player_get_item_type_count(p1, ITEM_PLATINUM_COIN, -1),
        2
    );
}

#[test]
fn quentin_heal_clears_poison_and_effect() {
    let Some(db) = load_quentin_db() else {
        eprintln!("skip: reference quentin.npc missing");
        return;
    };
    let mut world = npc5_world();
    world.npcs_db = db;
    world.clock.round_nr = 200;
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let npc = insert_npc_from_db(&mut world, "Quentin", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    hero.base.active_conditions.push(ActiveCondition::new(
        0,
        0,
        ConditionType::Poison,
        ConditionData::Damage {
            total_rank: 5,
            factor_percent: 50,
        },
        Some(5),
    ));
    let p1 = insert_player(&mut world, hero);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hello", &mut t);
    let mut t2 = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "heal", &mut t2);

    assert!(t2.events.iter().any(|e| matches!(
        e,
        DialogueEvent::Mutate {
            op: MutateOp::SetCondition {
                condition: "poison",
                value: 0
            },
            ..
        }
    )));
    assert!(t2.events.iter().any(|e| matches!(
        e,
        DialogueEvent::Mutate {
            op: MutateOp::Effect {
                effect_id: 14,
                on_npc: false
            },
            ..
        }
    )));
    let poison_left = match world.creatures.get(p1) {
        Some(CreatureKind::Player(p)) => p
            .base
            .active_conditions
            .iter()
            .any(|c| c.ctype == ConditionType::Poison),
        _ => true,
    };
    assert!(!poison_left);
}

#[test]
fn set_quest_value_persists_for_read_and_save() {
    let sp = span();
    let rules = vec![
        DialogueRule {
            predicates: vec![DialoguePredicate::Situation {
                kind: DialogueSituation::Address,
                span: sp.clone(),
            }],
            actions: vec![
                DialogueAction::SetQuestValue {
                    storage_id: 325,
                    value: DialogueExpr::Lit(1),
                    span: sp.clone(),
                },
                DialogueAction::Say {
                    text: "Marked.".into(),
                    span: sp.clone(),
                },
            ],
            span: sp.clone(),
        },
        DialogueRule {
            predicates: vec![
                DialoguePredicate::Situation {
                    kind: DialogueSituation::Default,
                    span: sp.clone(),
                },
                DialoguePredicate::Words {
                    patterns: vec!["check".into()],
                    span: sp.clone(),
                },
                DialoguePredicate::Expression {
                    expr: DialogueExpr::QuestValue { storage_id: 325 },
                    op: ExprOp::Eq,
                    rhs: DialogueExpr::Lit(1),
                    span: sp.clone(),
                },
            ],
            actions: vec![DialogueAction::Say {
                text: "Quest done.".into(),
                span: sp.clone(),
            }],
            span: sp,
        },
    ];
    let mut world = npc5_world();
    register_named_npc(&mut world, pending_with_rules("Guide", rules));
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let npc = insert_npc_from_db(&mut world, "Guide", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);
    assert_eq!(world.player_get_storage(p1, 325), 1);
    assert!(t.events.iter().any(|e| matches!(
        e,
        DialogueEvent::Mutate {
            op: MutateOp::SetQuestValue { id: 325, value: 1 },
            ..
        }
    )));

    let mut t2 = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "check", &mut t2);
    assert!(t2.events.iter().any(|e| matches!(
        e,
        DialogueEvent::Say { text, .. } if text == "Quest done."
    )));

    let save = world.build_player_save_data(p1).expect("save");
    assert!(save.storage.iter().any(|(k, v)| *k == 325 && *v == 1));
}

#[test]
fn partial_failure_keeps_prior_mutations() {
    let sp = span();
    let rules = vec![DialogueRule {
        predicates: vec![DialoguePredicate::Situation {
            kind: DialogueSituation::Address,
            span: sp.clone(),
        }],
        actions: vec![
            DialogueAction::Delete {
                item: DialogueExpr::Lit(i32::from(ITEM_GOLD_COIN.get())),
                count: DialogueExpr::Lit(10),
                span: sp.clone(),
            },
            DialogueAction::Delete {
                item: DialogueExpr::Lit(i32::from(ITEM_PLATINUM_COIN.get())),
                count: DialogueExpr::Lit(1),
                span: sp.clone(),
            },
            DialogueAction::SetSession {
                var: SessionVar::Topic,
                expr: DialogueExpr::Lit(42),
                span: sp.clone(),
            },
        ],
        span: sp,
    }];
    let mut world = npc5_world();
    register_named_npc(&mut world, pending_with_rules("Clerk", rules));
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let npc = insert_npc_from_db(&mut world, "Clerk", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);
    give_gold(&mut world, p1, 50);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);

    assert_eq!(
        world.player_get_item_type_count(p1, ITEM_GOLD_COIN, -1),
        40,
        "first delete must stick after failed second delete"
    );
    // `TNPC::GetFrom` catches the failed Delete (`crnonpl.c:1391-1399`), so later
    // actions in the same rule still run.
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.topic == 42
    ));
    let delete_events: Vec<_> = t
        .events
        .iter()
        .filter(|e| {
            matches!(
                e,
                DialogueEvent::Mutate {
                    op: MutateOp::DeleteItem { .. },
                    ..
                }
            )
        })
        .collect();
    assert_eq!(delete_events.len(), 1, "only successful delete is traced");
}

fn load_tom_db() -> Option<Arc<NpcDatabase>> {
    let root =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/cipsoft-772/runtime/npc");
    if !root.exists() {
        return None;
    }
    let path = root.join("tom.npc");
    let file = parse_npc_file(&root, &path).ok()?;
    let pending = lower_npc(file, None).ok()?;
    let db = validate_pending_definitions(vec![pending], None).ok()?;
    Some(Arc::new(db))
}

#[test]
fn reply_todo_schedules_wait_talk_chain() {
    let Some(db) = load_quentin_db() else {
        eprintln!("skip: reference quentin.npc missing");
        return;
    };
    let mut world = minimal_world();
    world.npcs_db = db;
    world.mechanics.profile.npc = NpcTuning::classic_772();
    world.clock.round_nr = 100;
    world.clock.server_ms = 100_000;
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);

    let npc = insert_npc_from_db(&mut world, "Quentin", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);

    let mut trace = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut trace);

    let base = world.creatures.get(npc).expect("npc").base();
    assert!(base.todo.locked, "ToDoStart must lock the batch");
    assert!(
        base.todo.has_wait() && base.todo.has_talk(),
        "greeting must enqueue Wait+Talk"
    );
    let talks: Vec<_> = base
        .todo
        .queue
        .iter()
        .filter_map(|a| match a {
            crate::creature::todo::CreatureAction::Talk { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        talks
            .iter()
            .any(|t| t.contains("Welcome, adventurer Hero!")),
        "owned reply text queued: {talks:?}"
    );

    // Before first delay expires, Talk must not have executed yet (queue still has Talk).
    assert!(base.todo.has_talk());

    // Jump past initial 1000 ms wait and drain.
    world.clock.server_ms = 101_000;
    crate::test_support::drain_todos_until_idle(&mut world);
    // After first Wait+Talk, remaining trailing wait may still be present; speech text was queued.
}

#[test]
fn talking_keepalive_schedules_wait_2000() {
    let Some(db) = load_quentin_db() else {
        eprintln!("skip: reference quentin.npc missing");
        return;
    };
    let mut world = minimal_world();
    world.npcs_db = db;
    world.mechanics.profile.npc = NpcTuning::classic_772();
    world.clock.round_nr = 100;
    world.clock.server_ms = 50_000;
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);

    let npc = insert_npc_from_db(&mut world, "Quentin", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);
    // Clear greeting batch so IdleStimulus can run (`LockToDo` blocks otherwise).
    let _ = world.creature_todo_clear(npc);
    if let Some(n) = world.creatures.npc_mut(npc) {
        n.runtime.activity = NpcActivity::Talking;
        n.runtime.focus = Some(p1);
        n.runtime.last_talk_round = 100;
    }
    world.clock.round_nr = 110; // still within 30-round window

    let mut t2 = DialogueTrace::default();
    world.npc_idle_stimulus(npc, &mut t2);
    let base = world.creatures.get(npc).expect("npc").base();
    assert!(
        matches!(
            base.todo.queue.front(),
            Some(crate::creature::todo::CreatureAction::Wait { deadline_ms })
                if *deadline_ms == world.clock.server_ms.saturating_add(2000)
                    || *deadline_ms == 52_000
        ),
        "keepalive Wait(2000) expected, queue={:?}",
        base.todo.queue
    );
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.activity == NpcActivity::Talking
    ));
}

#[test]
fn idle_sleep_when_no_players_nearby() {
    let Some(db) = load_quentin_db() else {
        eprintln!("skip: reference quentin.npc missing");
        return;
    };
    let mut world = minimal_world();
    world.npcs_db = db;
    world.mechanics.profile.npc = NpcTuning::classic_772();
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let npc = insert_npc_from_db(&mut world, "Quentin", home);
    let _ = world.creature_todo_clear(npc);
    // NPCs start asleep (`crnonpl.cc:1533`); wake it so the idle pass can put it back to sleep.
    if let Some(n) = world.creatures.npc_mut(npc) {
        n.runtime.activity = NpcActivity::Idle;
    }

    let mut t = DialogueTrace::default();
    world.npc_idle_stimulus(npc, &mut t);
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.activity == NpcActivity::Sleeping
    ));
    assert!(
        t.events
            .iter()
            .any(|e| matches!(e, DialogueEvent::State { value: "sleeping" }))
    );
}

#[test]
fn sleep_wakes_on_player_move() {
    let Some(db) = load_quentin_db() else {
        eprintln!("skip: reference quentin.npc missing");
        return;
    };
    let mut world = minimal_world();
    world.npcs_db = db;
    world.mechanics.profile.npc = NpcTuning::classic_772();
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let npc = insert_npc_from_db(&mut world, "Quentin", home);
    if let Some(n) = world.creatures.npc_mut(npc) {
        n.runtime.activity = NpcActivity::Sleeping;
    }
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);

    let mut t = DialogueTrace::default();
    world.npc_creature_move_stimulus(npc, p1, false, &mut t);
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.activity == NpcActivity::Idle
    ));
    assert!(
        t.events
            .iter()
            .any(|e| matches!(e, DialogueEvent::State { value: "idle" }))
    );
}

#[test]
fn idle_roam_enqueues_go_with_fixed_rng() {
    let Some(db) = load_quentin_db() else {
        eprintln!("skip: reference quentin.npc missing");
        return;
    };
    let mut world = minimal_world();
    world.npcs_db = db;
    world.mechanics.profile.npc = NpcTuning::classic_772();
    world.seed_parity_rng(42);
    world.clock.server_ms = 10_000;
    let home = Position::new(100, 100, 7);
    // Large enough pad for radius + sleep search.
    for dx in -12..=12 {
        for dy in -12..=12 {
            ensure_walkable_tile(
                &mut world.map,
                Position::new(
                    (i32::from(home.x) + dx).max(0) as u16,
                    (i32::from(home.y) + dy).max(0) as u16,
                    home.z,
                ),
                ItemTypeId(100),
            );
        }
    }
    let npc = insert_npc_from_db(&mut world, "Quentin", home);
    let _ = world.creature_todo_clear(npc);
    // NPCs start asleep (`crnonpl.cc:1533`); roam runs only from Idle.
    if let Some(n) = world.creatures.npc_mut(npc) {
        n.runtime.activity = NpcActivity::Idle;
    }
    // Player in sleep range so we roam instead of sleep.
    let mut hero = sim_hero_player("Hero", Position::new(105, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);
    world
        .map
        .register_creature_at(Position::new(105, 100, 7), p1);

    let mut t = DialogueTrace::default();
    world.npc_idle_stimulus(npc, &mut t);
    let base = world.creatures.get(npc).expect("npc").base();
    assert!(
        base.todo.has_go() || base.todo.has_wait(),
        "roam must enqueue Go+Wait or Wait-only on miss; queue={:?}",
        base.todo.queue
    );
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.activity == NpcActivity::Idle
    ));
}

#[test]
fn idle_roam_wait_holds_pause_before_re_idle() {
    // C++ `ToDoWait(2000)` after roam — future Wait must arm wakeup and must not
    // immediately re-enter IdleStimulus (`crnonpl.cc:1797-1799`, `cract.cc:795-801`).
    // Exercise Wait alone: synthetic tiles often reject `Go`, and `on_walk_step_rejected`
    // clears the trailing Wait (`walk/mod.rs` ToDoClear).
    let Some(db) = load_quentin_db() else {
        eprintln!("skip: reference quentin.npc missing");
        return;
    };
    let mut world = minimal_world();
    world.npcs_db = db;
    world.mechanics.profile.npc = NpcTuning::classic_772();
    world.clock.server_ms = 10_000;
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let npc = insert_npc_from_db(&mut world, "Quentin", home);
    let _ = world.creature_todo_clear(npc);

    let delay = u64::from(world.mechanics.profile.npc.idle_roam_delay_ms);
    assert!(world.enqueue_creature_wait(npc, delay));
    world.todo_start_from_action(npc, 1);

    world.run_monster_todo_execute(npc);

    let base = world.creatures.get(npc).unwrap().base();
    assert!(
        base.todo.has_wait(),
        "a future roam Wait stays queued until it is due"
    );
    let wakeup = base.next_wakeup.expect("roam Wait must arm wakeup");
    assert!(
        wakeup >= 10_000 + delay,
        "roam pause Wait({delay}) expected; wakeup={wakeup} server_ms={}",
        world.clock.server_ms
    );
    assert!(
        base.todo.locked,
        "LockToDo must stay set through the roam pause"
    );

    // Locked + future wakeup must block immediate re-roam via IdleStimulus.
    world.idle_stimulus(npc);
    let base = world.creatures.get(npc).unwrap().base();
    assert!(
        base.todo.has_wait() && !base.todo.has_go(),
        "future Wait must block immediate re-roam"
    );
}

#[test]
fn multi_reply_delay_accounting_tom_job() {
    let Some(db) = load_tom_db() else {
        eprintln!("skip: reference tom.npc missing");
        return;
    };
    let mut world = minimal_world();
    world.npcs_db = db;
    world.mechanics.profile.npc = NpcTuning::classic_772();
    world.clock.round_nr = 700;
    world.clock.server_ms = 700_000;
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let npc = insert_npc_from_db(&mut world, "Tom", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);
    let _ = world.creature_todo_clear(npc);

    let mut t2 = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "job", &mut t2);

    let say_delays: Vec<u32> = t2
        .events
        .iter()
        .filter_map(|e| match e {
            DialogueEvent::Say { delay_ms, .. } => Some(*delay_ms),
            _ => None,
        })
        .collect();
    // multi_reply_timing.json: first job reply 1000, second 9400 (lens-dependent).
    assert!(
        say_delays.len() >= 2,
        "job rule must emit two REPLY delays, got {say_delays:?}"
    );
    assert_eq!(say_delays[0], 1000);
    assert_eq!(
        say_delays[1], 9400,
        "second reply TalkDelay after first length factor"
    );

    let base = world.creatures.get(npc).expect("npc").base();
    let waits: Vec<u64> = base
        .todo
        .queue
        .iter()
        .filter_map(|a| match a {
            crate::creature::todo::CreatureAction::Wait { deadline_ms } => {
                Some(deadline_ms.saturating_sub(700_000))
            }
            _ => None,
        })
        .collect();
    assert!(
        waits.contains(&1000) && waits.contains(&9400),
        "ToDo waits must match reply delays; waits={waits:?}"
    );
    // Final trailing wait 17600 from fixture.
    assert!(
        waits.contains(&17_600),
        "trailing Wait(17600) expected; waits={waits:?}"
    );
}

#[test]
fn custom_predicate_host_selects_rule() {
    use super::match_rule::{CustomPredicateHost, match_dialogue_rule_with_custom};
    use tfs_rust_content::npcs::NpcCallbackId;

    struct AlwaysTrue;
    impl CustomPredicateHost for AlwaysTrue {
        fn eval_custom(&mut self, _id: NpcCallbackId) -> bool {
            true
        }
    }
    struct AlwaysFalse;
    impl CustomPredicateHost for AlwaysFalse {
        fn eval_custom(&mut self, _id: NpcCallbackId) -> bool {
            false
        }
    }

    let sp = span();
    let program = DialogueProgram {
        policy: DialoguePolicy::QueuedSingleFocus,
        rules: vec![DialogueRule {
            predicates: vec![
                DialoguePredicate::Situation {
                    kind: DialogueSituation::Default,
                    span: sp.clone(),
                },
                DialoguePredicate::Custom {
                    callback_id: NpcCallbackId(1),
                    name: "ok".into(),
                    span: sp.clone(),
                },
            ],
            actions: vec![DialogueAction::Nop { span: sp.clone() }],
            span: sp,
        }],
    };
    let money = 0i32;
    let mut rng = |lo: i32, hi: i32| lo.max(hi);
    let inv = |_id: i32| 0i32;
    let quest = |_id: u32| -1i32;
    let spell_k = |_id: i32| 0i32;
    let spell_l = |_id: i32| 0i32;
    let mut ctx = EvalContext {
        topic: 0,
        price: 0,
        amount: 0,
        item_type: 0,
        data: 0,
        captures: [-1, -1],
        player_name: "Hero",
        player_hp: 100,
        player_level: 8,
        player_magic_level: 0,
        player_sex: 1,
        player_vocation: PlayerVocationKind::None,
        player_premium: false,
        player_promoted: false,
        player_pz_block: false,
        burning: 0,
        poison: 0,
        inventory_count: &inv,
        quest_value: &quest,
        spell_known: &spell_k,
        spell_nr: &listed_spell_nr,
        spell_level: &spell_l,
        rng: &mut rng,
        game_hour: 12,
        game_minute: 0,
        world_pvp_enforced: false,
        world_non_pvp: false,
        tuning: NpcTuning::classic_772(),
        session_string: String::new(),
    };
    let _ = money;
    assert!(
        match_dialogue_rule_with_custom(
            &program,
            "hi",
            DialogueSituationKind::Default,
            &mut ctx,
            &mut AlwaysTrue,
        )
        .is_some()
    );
    assert!(
        match_dialogue_rule_with_custom(
            &program,
            "hi",
            DialogueSituationKind::Default,
            &mut ctx,
            &mut AlwaysFalse,
        )
        .is_none()
    );
}

#[test]
fn custom_action_host_records_mutate() {
    use super::actions::NpcActionHost;
    use super::react::{ReactMeta, apply_dialogue_plan};
    use tfs_rust_content::npcs::NpcCallbackId;

    struct StubHost {
        called: bool,
    }
    impl NpcActionHost for StubHost {
        fn create_item(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn delete_item(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn create_money(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn delete_money(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_hp(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_poison(&mut self, _: CreatureId, _: i32, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_burning(&mut self, _: CreatureId, _: i32, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn effect_me(&mut self, _: CreatureId, _: u16) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn effect_opp(&mut self, _: CreatureId, _: u16) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_quest_value(
            &mut self,
            _: CreatureId,
            _: u32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_profession(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn teach_spell(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn summon(&mut self, _: CreatureId, _: &str) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn teleport(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_start_position(
            &mut self,
            _: CreatureId,
            _: CreatureId,
            _: Option<(i32, i32, i32)>,
        ) -> tfs_rust_lua::ScriptResult<(i32, i32, i32)> {
            Ok((0, 0, 0))
        }
        fn invoke_custom_action(
            &mut self,
            _: CreatureId,
            _: CreatureId,
            _: NpcCallbackId,
        ) -> tfs_rust_lua::ScriptResult<()> {
            self.called = true;
            Ok(())
        }
    }

    let sp = span();
    let program = DialogueProgram {
        policy: DialoguePolicy::QueuedSingleFocus,
        rules: vec![DialogueRule {
            predicates: vec![DialoguePredicate::Situation {
                kind: DialogueSituation::Default,
                span: sp.clone(),
            }],
            actions: vec![DialogueAction::Custom {
                callback_id: NpcCallbackId(42),
                name: "x".into(),
                span: sp.clone(),
            }],
            span: sp,
        }],
    };
    let inv = |_id: i32| 0i32;
    let quest = |_id: u32| -1i32;
    let spell_k = |_id: i32| 0i32;
    let spell_l = |_id: i32| 0i32;
    let mut rng = |lo: i32, _hi: i32| lo;
    let mut ctx = EvalContext {
        topic: 0,
        price: 0,
        amount: 0,
        item_type: 0,
        data: 0,
        captures: [-1, -1],
        player_name: "Hero",
        player_hp: 100,
        player_level: 8,
        player_magic_level: 0,
        player_sex: 1,
        player_vocation: PlayerVocationKind::None,
        player_premium: false,
        player_promoted: false,
        player_pz_block: false,
        burning: 0,
        poison: 0,
        inventory_count: &inv,
        quest_value: &quest,
        spell_known: &spell_k,
        spell_nr: &listed_spell_nr,
        spell_level: &spell_l,
        rng: &mut rng,
        game_hour: 12,
        game_minute: 0,
        world_pvp_enforced: false,
        world_non_pvp: false,
        tuning: NpcTuning::classic_772(),
        session_string: String::new(),
    };
    let mut host = StubHost { called: false };
    let mut trace = DialogueTrace::default();
    // Opaque ids unused by StubHost — any bits fine.
    let dummy = CreatureId::from(slotmap::KeyData::from_ffi(1));
    let meta = ReactMeta {
        npc_id: dummy,
        npc_name: "X",
    };
    let matched = super::match_rule::RuleMatch {
        rule_index: 0,
        captures: Default::default(),
    };
    apply_dialogue_plan(
        &program,
        matched,
        DialogueSituationKind::Default,
        dummy,
        "",
        &mut ctx,
        NpcTuning::classic_772(),
        &mut host,
        &meta,
        &mut trace,
    );
    assert!(host.called);
    assert!(trace.events.iter().any(|e| matches!(
        e,
        DialogueEvent::Mutate {
            op: MutateOp::CustomAction,
            ..
        }
    )));
}

#[test]
fn teach_spell_resolves_session_string() {
    use super::actions::NpcActionHost;
    use super::expr::spell_id;
    use super::react::{ReactMeta, apply_dialogue_plan};
    use tfs_rust_content::npcs::NpcCallbackId;

    struct TeachHost {
        taught: i32,
    }
    impl NpcActionHost for TeachHost {
        fn create_item(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn delete_item(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn create_money(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn delete_money(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_hp(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_poison(&mut self, _: CreatureId, _: i32, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_burning(&mut self, _: CreatureId, _: i32, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn effect_me(&mut self, _: CreatureId, _: u16) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn effect_opp(&mut self, _: CreatureId, _: u16) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_quest_value(
            &mut self,
            _: CreatureId,
            _: u32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_profession(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn teach_spell(&mut self, _: CreatureId, spell: i32) -> tfs_rust_lua::ScriptResult<()> {
            self.taught = spell;
            Ok(())
        }
        fn summon(&mut self, _: CreatureId, _: &str) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn teleport(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_start_position(
            &mut self,
            _: CreatureId,
            _: CreatureId,
            _: Option<(i32, i32, i32)>,
        ) -> tfs_rust_lua::ScriptResult<(i32, i32, i32)> {
            Ok((0, 0, 0))
        }
        fn invoke_custom_action(
            &mut self,
            _: CreatureId,
            _: CreatureId,
            _: NpcCallbackId,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
    }

    let inv = |_id: i32| 0i32;
    let quest = |_id: u32| -1i32;
    let spell_k = |_id: i32| 0i32;
    let spell_l = |_id: i32| 0i32;
    let mut rng = |lo: i32, _hi: i32| lo;
    let mut ctx = eval_ctx(&inv, &quest, &spell_k, &spell_l, &mut rng);
    ctx.session_string = "find person".into();
    assert_eq!(
        spell_id(&DialogueExpr::SessionString, &mut ctx),
        20,
        "Find Person SpellNr"
    );

    let sp = span();
    let program = DialogueProgram {
        policy: DialoguePolicy::QueuedSingleFocus,
        rules: vec![DialogueRule {
            predicates: vec![DialoguePredicate::Situation {
                kind: DialogueSituation::Default,
                span: sp.clone(),
            }],
            actions: vec![
                DialogueAction::SetString {
                    text: "find person".into(),
                    span: sp.clone(),
                },
                DialogueAction::TeachSpell {
                    spell: DialogueExpr::SessionString,
                    span: sp.clone(),
                },
            ],
            span: sp,
        }],
    };
    let mut host = TeachHost { taught: 0 };
    let mut trace = DialogueTrace::default();
    let dummy = CreatureId::from(slotmap::KeyData::from_ffi(1));
    let meta = ReactMeta {
        npc_id: dummy,
        npc_name: "X",
    };
    apply_dialogue_plan(
        &program,
        super::match_rule::RuleMatch {
            rule_index: 0,
            captures: Default::default(),
        },
        DialogueSituationKind::Default,
        dummy,
        "",
        &mut ctx,
        NpcTuning::classic_772(),
        &mut host,
        &meta,
        &mut trace,
    );
    assert_eq!(host.taught, 20);
    assert!(trace.events.iter().any(|e| matches!(
        e,
        DialogueEvent::Mutate {
            op: MutateOp::TeachSpell { spell: 20 },
            ..
        }
    )));
}

#[test]
fn npc_immune_to_combat_damage_and_conditions() {
    use crate::combat::{CombatDamage, CombatParams, apply_condition};
    use crate::test_support::insert_npc;
    use tfs_rust_common::enums::CombatType;

    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let npc = insert_npc(&mut world, "Cipfried", pos, 100);
    let hp_before = world.creatures.get(npc).unwrap().base().health;

    let applied = world.combat_execute_with_stimulus(
        None,
        npc,
        &CombatDamage {
            primary: (CombatType::Fire, -50),
            secondary: (CombatType::Undefined, 0),
        },
        &CombatParams::default(),
    );
    assert!(applied == 0, "NPC must not take spell/AoE HP damage");
    assert_eq!(
        world.creatures.get(npc).unwrap().base().health,
        hp_before,
        "NPC HP must be unchanged after fire damage"
    );

    apply_condition(
        &mut world.creatures,
        npc,
        ActiveCondition {
            id: 1,
            sub_id: 0,
            ctype: ConditionType::Poison,
            data: ConditionData::Damage {
                total_rank: 40,
                factor_percent: 50,
            },
            timer_rounds_left: None,
            skill_count: 0,
            skill_max_count: 0,
            non_lethal: false,
            full_player_damage: false,
        },
    );
    assert!(
        world
            .creatures
            .get(npc)
            .unwrap()
            .base()
            .active_conditions
            .is_empty(),
        "NPC must reject combat conditions (TFS isImmune when !attackable)"
    );
}

// --- Phase 1 regression tests (772_NPC_AUDIT.md) ---

fn add_item_type(world: &mut GameWorld, server_id: ItemTypeId, stackable: bool) {
    let mut items = HashMap::clone(&world.items_db.items);
    let mut it = crate::test_support::pickup_item_type(server_id);
    if stackable {
        it.flags |= 1 << 7; // ItemType::FLAG_STACKABLE
    }
    items.insert(server_id, it);
    world.items_db = Arc::new(ItemDatabase {
        items,
        client_to_server: world.items_db.client_to_server.clone(),
    });
}

fn count_item_instances(world: &GameWorld, cid: CreatureId, item_type: ItemTypeId) -> usize {
    let mut count = 0;
    if let Some(p) = world.creatures.player(cid)
        && let Some(bag) = p.equipment_slots[2]
    {
        for child in ContainerIterator::new(&world.container_registry, bag) {
            if world
                .items
                .get(child)
                .is_some_and(|i| i.item_type == item_type)
            {
                count += 1;
            }
        }
    }
    count
}

fn collect_stacks(world: &GameWorld, cid: CreatureId, item_type: ItemTypeId) -> Vec<u16> {
    let mut stacks = Vec::new();
    if let Some(p) = world.creatures.player(cid)
        && let Some(bag) = p.equipment_slots[2]
    {
        for child in ContainerIterator::new(&world.container_registry, bag) {
            if let Some(item) = world.items.get(child)
                && item.item_type == item_type
            {
                stacks.push(item.count);
            }
        }
    }
    stacks
}

#[test]
fn talk_interrupt_clears_pending_replies() {
    let mut world = npc5_world();
    world.clock.server_ms = 0;
    world.clock.round_nr = 1;
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let sp = span();

    let hi_rule = DialogueRule {
        predicates: vec![
            DialoguePredicate::Situation {
                kind: DialogueSituation::Address,
                span: sp.clone(),
            },
            DialoguePredicate::Words {
                patterns: vec!["hi$".into()],
                span: sp.clone(),
            },
        ],
        actions: vec![DialogueAction::Say {
            text: "Welcome!".into(),
            span: sp.clone(),
        }],
        span: sp.clone(),
    };
    let help_rule = DialogueRule {
        predicates: vec![
            DialoguePredicate::Situation {
                kind: DialogueSituation::Default,
                span: sp.clone(),
            },
            DialoguePredicate::Words {
                patterns: vec!["help$".into()],
                span: sp.clone(),
            },
        ],
        actions: vec![DialogueAction::Say {
            text: "Sure!".into(),
            span: sp.clone(),
        }],
        span: sp,
    };
    register_named_npc(
        &mut world,
        pending_with_rules("Greeter", vec![hi_rule, help_rule]),
    );

    let npc = insert_npc_from_db(&mut world, "Greeter", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);

    let base = world.creatures.get(npc).expect("npc").base();
    assert!(
        !base.todo.queue.is_empty(),
        "first ADDRESS should schedule a non-empty batch; queue={:?}",
        base.todo.queue
    );
    let first_wait = base
        .todo
        .queue
        .iter()
        .find_map(|a| match a {
            crate::creature::todo::CreatureAction::Wait { deadline_ms } => Some(*deadline_ms),
            _ => None,
        })
        .expect("wait after ADDRESS");
    assert_eq!(first_wait, 1000, "first ADDRESS wait is initial delay");

    // Interrupt before the welcome reply fires.
    world.clock.server_ms = 1500;
    let mut t2 = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "help", &mut t2);

    assert!(
        t2.events
            .iter()
            .any(|e| matches!(e, DialogueEvent::Situation { name: "DEFAULT" })),
        "second stimulus should match a DEFAULT rule; events={:?}",
        t2.events
    );
    assert!(
        t2.events
            .iter()
            .any(|e| matches!(e, DialogueEvent::Say { text, .. } if text == "Sure!")),
        "second stimulus should schedule 'Sure!' reply; events={:?}",
        t2.events
    );

    let base = world.creatures.get(npc).expect("npc").base();
    let waits: Vec<u64> = base
        .todo
        .queue
        .iter()
        .filter_map(|a| match a {
            crate::creature::todo::CreatureAction::Wait { deadline_ms } => Some(*deadline_ms),
            _ => None,
        })
        .collect();
    assert_eq!(waits.len(), 2, "only the new reaction's waits remain");
    assert_eq!(
        waits[0], 2500,
        "new reaction starts from interrupt time + initial delay"
    );
    assert_eq!(
        waits[1], 5800,
        "trailing wait is relative to interrupt time"
    );
    assert!(
        !waits.contains(&3500),
        "stale welcome trailing wait must be cleared"
    );
}

/// Say + Idle + Teleport: LEAVING is set at the Idle action, so the teleport's move stimulus
/// skips VANISH (`crnonpl.c` `TBehaviourDatabase::react` action 7, `TNPC::CreatureMoveStimulus`).
fn assert_idle_teleport_says_only_reply(npc_name: &str, word: &str, reply: &str) {
    let mut world = npc5_world();
    let home = Position::new(100, 100, 7);
    let dest = Position::new(200, 200, 7);
    place_tiles(&mut world, home);
    place_tiles(&mut world, dest);
    let sp = span();
    let say = |text: &str| DialogueAction::Say {
        text: text.into(),
        span: sp.clone(),
    };
    let rules = vec![
        DialogueRule {
            predicates: vec![
                DialoguePredicate::Situation {
                    kind: DialogueSituation::Address,
                    span: sp.clone(),
                },
                DialoguePredicate::Words {
                    patterns: vec!["hi".into()],
                    span: sp.clone(),
                },
            ],
            actions: vec![say("Welcome.")],
            span: sp.clone(),
        },
        DialogueRule {
            predicates: vec![DialoguePredicate::Words {
                patterns: vec![word.into()],
                span: sp.clone(),
            }],
            actions: vec![
                say(reply),
                DialogueAction::Idle { span: sp.clone() },
                DialogueAction::Teleport {
                    x: i32::from(dest.x),
                    y: i32::from(dest.y),
                    z: i32::from(dest.z),
                    span: sp.clone(),
                },
            ],
            span: sp.clone(),
        },
        DialogueRule {
            predicates: vec![DialoguePredicate::Situation {
                kind: DialogueSituation::Vanish,
                span: sp.clone(),
            }],
            actions: vec![say("Farewell line.")],
            span: sp.clone(),
        },
    ];
    register_named_npc(&mut world, pending_with_rules(npc_name, rules));
    let npc = insert_npc_from_db(&mut world, npc_name, home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);
    world
        .map
        .register_creature_at(Position::new(101, 100, 7), p1);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);
    let mut t2 = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, word, &mut t2);

    // The nested VANISH reaction (if any) queues its line on the NPC ToDo, not into `t2`.
    let talks: Vec<&str> = world
        .creatures
        .get(npc)
        .expect("npc")
        .base()
        .todo
        .queue
        .iter()
        .filter_map(|a| match a {
            crate::creature::todo::CreatureAction::Talk { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .filter(|t| *t != "Welcome.")
        .collect();
    assert_eq!(talks, vec![reply]);
    // No nested VANISH: focus kept while LEAVING until `ToDoChangeState(IDLE)` runs.
    assert!(
        matches!(
            world.creatures.get(npc),
            Some(CreatureKind::Npc(n))
                if n.runtime.activity == NpcActivity::Leaving && n.runtime.focus == Some(p1)
        ),
        "teleport must not run the VANISH reaction"
    );
    assert_eq!(
        world.creatures.get(p1).map(|c| c.base().position),
        Some(dest)
    );
}

#[test]
fn idle_then_teleport_oracle_skips_vanish_farewell() {
    assert_idle_teleport_says_only_reply("OracleLike", "yes", "SO BE IT!");
}

#[test]
fn idle_then_teleport_captain_skips_vanish_farewell() {
    assert_idle_teleport_says_only_reply("CaptainLike", "yes", "Set the sails!");
}

#[test]
fn deferred_idle_survives_todo_clear() {
    let mut world = npc5_world();
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    register_named_npc(&mut world, pending_with_rules("IdleNpc", vec![]));
    let npc = insert_npc_from_db(&mut world, "IdleNpc", home);

    if let Some(n) = world.creatures.npc_mut(npc) {
        n.runtime.activity = NpcActivity::Leaving;
        n.runtime.focus = Some(CreatureId::from(slotmap::KeyData::from_ffi(1)));
    }
    assert!(world.creature_todo_add(
        npc,
        crate::creature::todo::CreatureAction::ChangeNpcState { to_idle: true },
    ));

    let _ = world.creature_todo_clear(npc);
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n))
            if n.runtime.activity == NpcActivity::Idle && n.runtime.focus.is_none()
    ));
}

#[test]
fn create_non_cumulative_spawns_n_items() {
    let mut world = npc5_world();
    add_item_type(&mut world, ItemTypeId(3147), false); // blank rune
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let sp = span();

    let rule = DialogueRule {
        predicates: vec![
            DialoguePredicate::Situation {
                kind: DialogueSituation::Address,
                span: sp.clone(),
            },
            DialoguePredicate::Words {
                patterns: vec!["blank rune".into()],
                span: sp.clone(),
            },
        ],
        actions: vec![
            DialogueAction::SetSession {
                var: SessionVar::Amount,
                expr: DialogueExpr::Lit(5),
                span: sp.clone(),
            },
            DialogueAction::SetSession {
                var: SessionVar::Type,
                expr: DialogueExpr::Lit(3147),
                span: sp.clone(),
            },
            DialogueAction::Create {
                item: DialogueExpr::Session(SessionVar::Type),
                count: DialogueExpr::Session(SessionVar::Amount),
                span: sp.clone(),
            },
            DialogueAction::Idle { span: sp.clone() },
        ],
        span: sp,
    };
    register_named_npc(&mut world, pending_with_rules("RuneSeller", vec![rule]));

    let npc = insert_npc_from_db(&mut world, "RuneSeller", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);
    equip_backpack(&mut world, p1);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "blank rune", &mut t);

    assert_eq!(
        count_item_instances(&world, p1, ItemTypeId(3147)),
        5,
        "five distinct blank runes expected"
    );
    assert_eq!(
        world.player_get_item_type_count(p1, ItemTypeId(3147), -1),
        5
    );
}

#[test]
fn create_cumulative_chunks_by_100() {
    let mut world = npc5_world();
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let sp = span();

    let rule = DialogueRule {
        predicates: vec![
            DialoguePredicate::Situation {
                kind: DialogueSituation::Address,
                span: sp.clone(),
            },
            DialoguePredicate::Words {
                patterns: vec!["gold".into()],
                span: sp.clone(),
            },
        ],
        actions: vec![
            DialogueAction::SetSession {
                var: SessionVar::Amount,
                expr: DialogueExpr::Lit(250),
                span: sp.clone(),
            },
            DialogueAction::Create {
                item: DialogueExpr::Lit(i32::from(ITEM_GOLD_COIN.get())),
                count: DialogueExpr::Session(SessionVar::Amount),
                span: sp.clone(),
            },
            DialogueAction::Idle { span: sp.clone() },
        ],
        span: sp,
    };
    register_named_npc(&mut world, pending_with_rules("GoldGiver", vec![rule]));

    let npc = insert_npc_from_db(&mut world, "GoldGiver", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);
    equip_backpack(&mut world, p1);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "gold", &mut t);

    assert_eq!(
        world.player_get_item_type_count(p1, ITEM_GOLD_COIN, -1),
        250
    );
    let mut stacks = collect_stacks(&world, p1, ITEM_GOLD_COIN);
    stacks.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(stacks, vec![100, 100, 50]);
}

#[test]
fn vial_deposit_no_money_duplication() {
    let mut world = npc5_world();
    add_item_type(&mut world, ItemTypeId(2006), false); // empty vial
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let sp = span();

    let rule = DialogueRule {
        predicates: vec![
            DialoguePredicate::Situation {
                kind: DialogueSituation::Address,
                span: sp.clone(),
            },
            DialoguePredicate::Expression {
                expr: DialogueExpr::Count {
                    item: Box::new(DialogueExpr::Lit(2006)),
                },
                op: ExprOp::Gt,
                rhs: DialogueExpr::Lit(0),
                span: sp.clone(),
            },
        ],
        actions: vec![
            DialogueAction::SetSession {
                var: SessionVar::Amount,
                expr: DialogueExpr::Count {
                    item: Box::new(DialogueExpr::Lit(2006)),
                },
                span: sp.clone(),
            },
            DialogueAction::SetSession {
                var: SessionVar::Price,
                expr: DialogueExpr::Binary {
                    op: ExprOp::Mul,
                    lhs: Box::new(DialogueExpr::Session(SessionVar::Amount)),
                    rhs: Box::new(DialogueExpr::Lit(5)),
                },
                span: sp.clone(),
            },
            DialogueAction::Say {
                text: "Here you are.".into(),
                span: sp.clone(),
            },
            DialogueAction::Delete {
                item: DialogueExpr::Lit(2006),
                count: DialogueExpr::Session(SessionVar::Amount),
                span: sp.clone(),
            },
            DialogueAction::CreateMoney {
                amount: DialogueExpr::Session(SessionVar::Amount),
                span: sp.clone(),
            },
            DialogueAction::Idle { span: sp.clone() },
        ],
        span: sp,
    };
    register_named_npc(&mut world, pending_with_rules("VialBuyer", vec![rule]));

    let npc = insert_npc_from_db(&mut world, "VialBuyer", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);
    equip_backpack(&mut world, p1);

    // Five separate vials: 7.72 `DeleteAtCreature` takes non-cumulative objects one at
    // a time (`operate.cc:2756-2758`).
    for _ in 0..5 {
        world
            .player_add_item_count(p1, ItemTypeId(2006), 1, -1)
            .expect("give vial");
    }
    assert_eq!(
        world.player_get_item_type_count(p1, ItemTypeId(2006), -1),
        5
    );
    assert_eq!(world.player_count_money(p1), 0);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);

    assert_eq!(
        world.player_get_item_type_count(p1, ItemTypeId(2006), -1),
        0,
        "all vials removed"
    );
    // This rule pays `Amount` explicitly → one gold per vial. The critical invariant is that
    // the number of deleted vials equals the gold paid (no 1-vial-delete / N-gold-print exploit).
    assert_eq!(
        world.player_count_money(p1),
        5,
        "gold paid equals vial count"
    );
}

/// A rule that takes coins and then asks for `CountMoney` sees what is left, not zero.
#[test]
fn count_money_is_live_after_a_payment_in_the_same_rule() {
    let mut world = npc5_world();
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let sp = span();
    let rule = DialogueRule {
        predicates: vec![DialoguePredicate::Situation {
            kind: DialogueSituation::Address,
            span: sp.clone(),
        }],
        actions: vec![
            DialogueAction::DeleteMoney {
                amount: DialogueExpr::Lit(30),
                span: sp.clone(),
            },
            DialogueAction::CreateMoney {
                amount: DialogueExpr::CountMoney,
                span: sp.clone(),
            },
            DialogueAction::Idle { span: sp.clone() },
        ],
        span: sp,
    };
    register_named_npc(&mut world, pending_with_rules("Doubler", vec![rule]));
    let npc = insert_npc_from_db(&mut world, "Doubler", home);
    let p1 = insert_player(
        &mut world,
        sim_hero_player("Hero", Position::new(101, 100, 7)),
    );
    equip_backpack(&mut world, p1);
    world.player_create_money(p1, 250).expect("give money");

    world.npc_talk_stimulus(npc, p1, "hi", &mut DialogueTrace::default());

    assert_eq!(world.player_count_money(p1), 440, "220 left, then doubled");
}

#[test]
fn format_time_pm() {
    let ctx = EvalContext {
        topic: 0,
        price: 0,
        amount: 0,
        item_type: 0,
        data: 0,
        captures: [-1, -1],
        player_name: "Hero",
        player_hp: 100,
        player_level: 1,
        player_magic_level: 0,
        player_sex: 1,
        player_vocation: PlayerVocationKind::None,
        player_premium: false,
        player_promoted: false,
        player_pz_block: false,
        burning: 0,
        poison: 0,
        inventory_count: &|_| 0,
        quest_value: &|_| -1,
        spell_known: &|_| 0,
        spell_nr: &listed_spell_nr,
        spell_level: &|_| 0,
        rng: &mut |_, _| 0,
        game_hour: 13,
        game_minute: 0,
        world_pvp_enforced: false,
        world_non_pvp: false,
        tuning: NpcTuning::classic_772(),
        session_string: String::new(),
    };
    assert_eq!(format_npc_response("It is %T.", &ctx), "It is 1:00 pm.");
}

#[test]
fn format_npc_response_uppercase_only() {
    let inv = |_| 0;
    let quest = |_| -1;
    let sk = |_| 0;
    let sl = |_| 0;
    let mut rng = |_, _| 0;
    let mut ctx = eval_ctx(&inv, &quest, &sk, &sl, &mut rng);
    ctx.amount = 5;
    ctx.price = 10;
    ctx.game_hour = 13;
    ctx.game_minute = 0;
    assert_eq!(
        format_npc_response("%N has %A gp, price %P, time %T.", &ctx),
        "Hero has 5 gp, price 10, time 1:00 pm."
    );
}

#[test]
fn format_npc_response_unknown_escape_dropped() {
    let inv = |_| 0;
    let quest = |_| -1;
    let sk = |_| 0;
    let sl = |_| 0;
    let mut rng = |_, _| 0;
    let ctx = eval_ctx(&inv, &quest, &sk, &sl, &mut rng);
    // C++ consumes `%X` and emits nothing for any escape other than `N/A/P/T`.
    assert_eq!(format_npc_response("A %X B", &ctx), "A  B");
    assert_eq!(format_npc_response("C %% D", &ctx), "C  D");
    assert_eq!(format_npc_response("%n %a %p %t", &ctx), "   ");
}

#[test]
fn say_reply_over_255_bytes_dropped() {
    use super::actions::NpcActionHost;
    use super::events::DialogueSituationKind;
    use super::match_rule::RuleMatch;
    use super::react::{ReactMeta, apply_dialogue_plan};

    struct NullHost;
    impl NpcActionHost for NullHost {
        fn create_item(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn delete_item(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn create_money(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn delete_money(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_hp(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_poison(&mut self, _: CreatureId, _: i32, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_burning(&mut self, _: CreatureId, _: i32, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn effect_me(&mut self, _: CreatureId, _: u16) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn effect_opp(&mut self, _: CreatureId, _: u16) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_quest_value(
            &mut self,
            _: CreatureId,
            _: u32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_profession(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn teach_spell(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn summon(&mut self, _: CreatureId, _: &str) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn teleport(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_start_position(
            &mut self,
            _: CreatureId,
            _: CreatureId,
            _: Option<(i32, i32, i32)>,
        ) -> tfs_rust_lua::ScriptResult<(i32, i32, i32)> {
            Ok((0, 0, 0))
        }
        fn invoke_custom_action(
            &mut self,
            _: CreatureId,
            _: CreatureId,
            _: tfs_rust_content::npcs::NpcCallbackId,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
    }

    let sp = span();
    let program = DialogueProgram {
        policy: DialoguePolicy::QueuedSingleFocus,
        rules: vec![DialogueRule {
            predicates: vec![DialoguePredicate::Situation {
                kind: DialogueSituation::Address,
                span: sp.clone(),
            }],
            actions: vec![
                DialogueAction::Say {
                    text: "a".repeat(260),
                    span: sp.clone(),
                },
                DialogueAction::Say {
                    text: "fine".into(),
                    span: sp.clone(),
                },
            ],
            span: sp,
        }],
    };

    let inv = |_| 0;
    let quest = |_| -1;
    let sk = |_| 0;
    let sl = |_| 0;
    let mut rng = |_, _| 0;
    let mut ctx = eval_ctx(&inv, &quest, &sk, &sl, &mut rng);
    let matched = RuleMatch {
        rule_index: 0,
        captures: Default::default(),
    };
    let meta = ReactMeta {
        npc_id: CreatureId::default(),
        npc_name: "TestNpc",
    };
    let mut trace = DialogueTrace::default();
    let plan = apply_dialogue_plan(
        &program,
        matched,
        DialogueSituationKind::Address,
        CreatureId::default(),
        "",
        &mut ctx,
        NpcTuning::classic_772(),
        &mut NullHost,
        &meta,
        &mut trace,
    );
    assert_eq!(
        plan.replies.len(),
        1,
        "only the under-256-byte reply is kept"
    );
    assert_eq!(
        plan.replies[0].text, "fine",
        "the short reply after the long one is scheduled"
    );
}

#[test]
fn create_respects_data_subtype() {
    let mut world = npc5_world();
    let sp = span();
    let rule = DialogueRule {
        predicates: vec![DialoguePredicate::Situation {
            kind: DialogueSituation::Address,
            span: sp.clone(),
        }],
        actions: vec![
            DialogueAction::SetSession {
                var: SessionVar::Data,
                expr: DialogueExpr::Lit(11),
                span: sp.clone(),
            },
            DialogueAction::Create {
                item: DialogueExpr::Lit(2006),
                count: DialogueExpr::Lit(1),
                span: sp.clone(),
            },
            DialogueAction::Idle { span: sp.clone() },
        ],
        span: sp,
    };
    register_named_npc(&mut world, pending_with_rules("FluidNpc", vec![rule]));
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let npc = insert_npc_from_db(&mut world, "FluidNpc", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);
    equip_backpack(&mut world, p1);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);

    // Fluid containers store the fluid type in the `count` field, so the generic
    // type-count helpers return the fluid type value, not a stack quantity.
    assert_eq!(
        world.player_get_item_type_count(p1, ItemTypeId(2006), 0),
        0,
        "created vial is not empty"
    );
    assert_eq!(
        world.player_get_item_type_count(p1, ItemTypeId(2006), 11),
        11,
        "created vial has fluid type 11"
    );

    assert_eq!(
        count_item_instances(&world, p1, ItemTypeId(2006)),
        1,
        "exactly one vial created"
    );
}

#[test]
fn create_respects_data_rune_charges() {
    const LMM: ItemTypeId = ItemTypeId(2287);
    let mut world = npc5_world();
    let mut items = HashMap::clone(&world.items_db.items);
    items.insert(LMM, rune_item_type(LMM, 5));
    world.items_db = Arc::new(ItemDatabase {
        items,
        client_to_server: world.items_db.client_to_server.clone(),
    });

    let sp = span();
    let rule = DialogueRule {
        predicates: vec![DialoguePredicate::Situation {
            kind: DialogueSituation::Address,
            span: sp.clone(),
        }],
        actions: vec![
            DialogueAction::SetSession {
                var: SessionVar::Data,
                expr: DialogueExpr::Lit(5),
                span: sp.clone(),
            },
            DialogueAction::Create {
                item: DialogueExpr::Lit(i32::from(LMM.get())),
                count: DialogueExpr::Lit(1),
                span: sp.clone(),
            },
            DialogueAction::Idle { span: sp.clone() },
        ],
        span: sp,
    };
    register_named_npc(&mut world, pending_with_rules("RuneNpc", vec![rule]));
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let npc = insert_npc_from_db(&mut world, "RuneNpc", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);
    equip_backpack(&mut world, p1);

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);

    assert_eq!(count_item_instances(&world, p1, LMM), 1);
    let bag = match world.creatures.get(p1) {
        Some(CreatureKind::Player(p)) => p.equipment_slots[2].expect("backpack"),
        _ => panic!("player"),
    };
    let iid = ContainerIterator::new(&world.container_registry, bag)
        .find(|&child| world.items.get(child).is_some_and(|i| i.item_type == LMM))
        .expect("lmm rune");
    let item = world.items.get(iid).expect("item");
    assert_eq!(item.count, 5, "wire count must match charges");
    assert_eq!(item.charges(), 5, "772 shop runes use Npc->Data as CHARGES");
}

#[test]
fn delete_failure_keeps_remaining_actions() {
    use super::actions::NpcActionHost;
    use super::events::DialogueSituationKind;
    use super::match_rule::RuleMatch;
    use super::react::apply_dialogue_plan;

    struct FailingHost;
    impl NpcActionHost for FailingHost {
        fn create_item(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn delete_item(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Err("not enough items".into())
        }
        fn create_money(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn delete_money(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_hp(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_poison(&mut self, _: CreatureId, _: i32, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_burning(&mut self, _: CreatureId, _: i32, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn effect_me(&mut self, _: CreatureId, _: u16) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn effect_opp(&mut self, _: CreatureId, _: u16) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_quest_value(
            &mut self,
            _: CreatureId,
            _: u32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_profession(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn teach_spell(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn summon(&mut self, _: CreatureId, _: &str) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn teleport(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_start_position(
            &mut self,
            _: CreatureId,
            _: CreatureId,
            _: Option<(i32, i32, i32)>,
        ) -> tfs_rust_lua::ScriptResult<(i32, i32, i32)> {
            Ok((0, 0, 0))
        }
        fn invoke_custom_action(
            &mut self,
            _: CreatureId,
            _: CreatureId,
            _: tfs_rust_content::npcs::NpcCallbackId,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
    }

    let sp = span();
    let program = DialogueProgram {
        policy: DialoguePolicy::QueuedSingleFocus,
        rules: vec![DialogueRule {
            predicates: vec![DialoguePredicate::Situation {
                kind: DialogueSituation::Default,
                span: sp.clone(),
            }],
            actions: vec![
                DialogueAction::Delete {
                    item: DialogueExpr::Lit(i32::from(ITEM_GOLD_COIN.get())),
                    count: DialogueExpr::Lit(1),
                    span: sp.clone(),
                },
                DialogueAction::Say {
                    text: "Still said.".into(),
                    span: sp.clone(),
                },
            ],
            span: sp,
        }],
    };

    let mut rng = |_, _| 0;
    let mut ctx = eval_ctx(&|_| 0, &|_| -1, &|_| 0, &|_| 0, &mut rng);
    let matched = RuleMatch {
        rule_index: 0,
        captures: Default::default(),
    };
    let meta = super::react::ReactMeta {
        npc_id: CreatureId::default(),
        npc_name: "TestNpc",
    };
    let mut trace = DialogueTrace::default();
    let plan = apply_dialogue_plan(
        &program,
        matched,
        DialogueSituationKind::Default,
        CreatureId::default(),
        "",
        &mut ctx,
        NpcTuning::classic_772(),
        &mut FailingHost,
        &meta,
        &mut trace,
    );
    // `TNPC::GetFrom` catches the error (`crnonpl.c:1391-1399`).
    assert_eq!(plan.replies.len(), 1, "Say after failing Delete still runs");
}

#[test]
fn idle_address_queue_no_trailing_starttodo() {
    use super::actions::NpcActionHost;
    use super::events::DialogueSituationKind;
    use super::match_rule::RuleMatch;
    use super::react::apply_dialogue_plan;

    struct NullHost;
    impl NpcActionHost for NullHost {
        fn create_item(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn delete_item(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn create_money(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn delete_money(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_hp(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_poison(&mut self, _: CreatureId, _: i32, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_burning(&mut self, _: CreatureId, _: i32, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn effect_me(&mut self, _: CreatureId, _: u16) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn effect_opp(&mut self, _: CreatureId, _: u16) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_quest_value(
            &mut self,
            _: CreatureId,
            _: u32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_profession(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn teach_spell(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn summon(&mut self, _: CreatureId, _: &str) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn teleport(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_start_position(
            &mut self,
            _: CreatureId,
            _: CreatureId,
            _: Option<(i32, i32, i32)>,
        ) -> tfs_rust_lua::ScriptResult<(i32, i32, i32)> {
            Ok((0, 0, 0))
        }
        fn invoke_custom_action(
            &mut self,
            _: CreatureId,
            _: CreatureId,
            _: tfs_rust_content::npcs::NpcCallbackId,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
    }

    let sp = span();
    let program = DialogueProgram {
        policy: DialoguePolicy::QueuedSingleFocus,
        rules: vec![DialogueRule {
            predicates: vec![DialoguePredicate::Situation {
                kind: DialogueSituation::AddressQueue,
                span: sp.clone(),
            }],
            actions: vec![DialogueAction::Idle { span: sp.clone() }],
            span: sp,
        }],
    };

    let mut rng = |_, _| 0;
    let mut ctx = eval_ctx(&|_| 0, &|_| -1, &|_| 0, &|_| 0, &mut rng);
    let matched = RuleMatch {
        rule_index: 0,
        captures: Default::default(),
    };
    let meta = super::react::ReactMeta {
        npc_id: CreatureId::default(),
        npc_name: "TestNpc",
    };
    let mut trace = DialogueTrace::default();
    let plan = apply_dialogue_plan(
        &program,
        matched,
        DialogueSituationKind::AddressQueue,
        CreatureId::default(),
        "",
        &mut ctx,
        NpcTuning::classic_772(),
        &mut NullHost,
        &meta,
        &mut trace,
    );
    assert!(
        plan.go_idle,
        "Idle action under ADDRESSQUEUE goes idle immediately"
    );
    assert!(!plan.start_todo, "C++ skips StartToDo under ADDRESSQUEUE");
    assert_eq!(plan.final_talk_delay_ms, 0);
}

/// Doors Phase 4 / TFS `Player::addStorageValue`: `-1` erases the key.
#[test]
fn player_set_storage_erases_on_minus_one() {
    let mut world = minimal_world();
    let hero = sim_hero_player("Hero", Position::new(100, 100, 7));
    let p1 = insert_player(&mut world, hero);

    world.player_set_storage(p1, 320, 5).expect("set");
    assert_eq!(world.player_get_storage(p1, 320), 5);

    world.player_set_storage(p1, 320, -1).expect("erase");
    assert_eq!(world.player_get_storage(p1, 320), -1);
}

/// `Player::addStorageValue` quest line — client 7.9+, once per round.
#[test]
fn quest_storage_toasts_once_per_round_from_790() {
    use crate::test_support::insert_spectator_player;
    use tfs_rust_common::{ConnId, ProtocolVersion};

    let mut world = minimal_world();
    world.codec = tfs_rust_net::Codec::from_version(ProtocolVersion::V800).expect("800");
    world.quests = tfs_rust_content::quests::QuestCatalog::parse(
        r#"<quests>
            <quest name="Example" startstorageid="1001" startstoragevalue="1">
                <mission name="M" storageid="1001" startvalue="1" endvalue="3" />
            </quest>
        </quests>"#,
    )
    .expect("quests");
    let conn = ConnId(4);
    let cid = insert_spectator_player(
        &mut world,
        conn,
        sim_hero_player("Hero", Position::new(100, 100, 7)),
    );
    world.sessions.outgoing.clear();
    world.player_set_storage(cid, 50, 1).expect("unrelated");
    world.player_set_storage(cid, 1001, 1).expect("start");
    world.player_set_storage(cid, 1001, 2).expect("same round");

    let toast = b"Your questlog has been updated.";
    let count = |world: &GameWorld| {
        world.sessions.outgoing.get(&conn).map_or(0, |pkts| {
            pkts.iter()
                .filter(|p| p.windows(toast.len()).any(|w| w == toast))
                .count()
        })
    };
    assert_eq!(count(&world), 1);

    world.clock.round_nr += 1;
    world.player_set_storage(cid, 1001, 3).expect("next round");
    assert_eq!(count(&world), 2);

    world.codec = tfs_rust_net::Codec::from_version(ProtocolVersion::V772).expect("772");
    world.sessions.outgoing.clear();
    world.player_set_storage(cid, 1001, 1).expect("772");
    assert_eq!(count(&world), 0);
}

// ── Furniture AVOID tests (772 `Avoid` + `AvoidDamageTypes=0` → OTB `blockPathFind`) ──
//
// 772 `objects.srv` marks chairs, boxes, crates, stairs, trapdoors, etc. with `Avoid`
// + `AvoidDamageTypes=0`. OTB maps these to `blockPathFind` (bit 2), NOT `blockSolid`.
// NPC/monster `MovePossible` rejects AVOID tiles (`crnonpl.cc:1672-1679`, `:2141-2293`);
// players walk freely (`crmain.cc:893` skips AVOID at `Execute=true`).

/// Item type id for synthetic furniture (blockPathFind, not blockSolid).
const FURNITURE_TYPE: ItemTypeId = ItemTypeId(700);

/// Install a synthetic furniture item type (OTB `blockPathFind`, movable, not blockSolid).
fn install_furniture_type(world: &mut GameWorld) {
    use tfs_rust_content::otb::ItemType;
    let mut new_db = (*world.items_db).clone();
    new_db.items.insert(
        FURNITURE_TYPE,
        ItemType {
            server_id: FURNITURE_TYPE.get(),
            flags: (1 << 2) | (1 << 3) | (1 << 6), // BLOCK_PATHFIND | HAS_HEIGHT | MOVEABLE
            ..ItemType::default()
        },
    );
    world.items_db = std::sync::Arc::new(new_db);
}

/// Place a furniture item on a tile and set the BLOCKPATH tile flag.
fn place_furniture(world: &mut GameWorld, pos: Position) {
    let item_id = world.items.insert(Item::new_single(FURNITURE_TYPE));
    if let Some(tile) = world.map.get_tile_mut(pos) {
        let body = tile.body_mut();
        body.down_items_mut().push(item_id);
        body.flags |= crate::tile::flags::BLOCKPATH;
    }
}

/// NPC self-walk: `npc_move_possible` rejects a tile with furniture (blockPathFind AVOID).
#[test]
fn npc_self_walk_blocked_by_furniture() {
    use crate::test_support::insert_npc;
    let mut world = minimal_world();
    install_furniture_type(&mut world);
    let home = Position::new(100, 100, 7);
    let dest = Position::new(101, 100, 7);
    for &p in &[home, dest] {
        ensure_walkable_tile(&mut world.map, p, ItemTypeId(100));
    }
    place_furniture(&mut world, dest);

    let npc = insert_npc(&mut world, "Test", home, 100);
    // Give the NPC a roam radius so dest is in range.
    if let Some(n) = world.creatures.npc_mut(npc) {
        n.runtime.radius = 5;
    }

    // tile_has_avoid must see the furniture.
    assert!(
        world.tile_has_avoid(dest),
        "tile_has_avoid must detect furniture (blockPathFind) AVOID"
    );

    // NPC idle roam must NOT walk onto the furniture tile.
    world.mechanics.profile.npc = NpcTuning::classic_772();
    world.seed_parity_rng(42);
    world.clock.server_ms = 10_000;
    let _ = world.creature_todo_clear(npc);
    let mut trace = DialogueTrace::default();
    world.npc_idle_stimulus(npc, &mut trace);
    let base = world.creatures.get(npc).expect("npc").base();
    // The roam may enqueue Wait (all dirs blocked by furniture or out-of-range),
    // but must NOT enqueue a Go onto the furniture tile.
    if let Some(dest_queued) = base.walk_destinations.front() {
        assert_ne!(
            *dest_queued, dest,
            "NPC must not walk onto furniture tile (AVOID)"
        );
    }
}

/// Player self-walk: AVOID furniture does NOT block players (`crmain.cc:893` skips
/// AVOID at `Execute=true`). The player queryAdd only checks BLOCKSOLID, not BLOCKPATH.
#[test]
fn player_walk_unchanged_on_furniture() {
    use crate::walk::tile_query_add_creature;
    let mut world = minimal_world();
    install_furniture_type(&mut world);
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    place_furniture(&mut world, pos);

    let hero = sim_hero_player("Hero", Position::new(99, 100, 7));
    let p1 = insert_player(&mut world, hero);

    let tile = world.map.get_tile(pos).expect("tile");
    // Player queryAdd must NOT reject a BLOCKPATH (furniture AVOID) tile.
    let ret = tile_query_add_creature(&world, tile, p1, 0);
    assert_eq!(
        ret,
        Ok(()),
        "player must walk onto furniture (AVOID doesn't block players at Execute=true)"
    );
    // Sanity: the tile IS marked BLOCKPATH.
    assert!(
        tile.body().flags & crate::tile::flags::BLOCKPATH != 0,
        "test setup: tile must have BLOCKPATH flag"
    );
}

/// Push AVOID gate: pushing a creature onto a furniture tile returns NOROOM
/// (`operate.cc:525` `CoordinateFlag(Dest, AVOID)`).
#[test]
fn push_blocked_by_furniture_avoid() {
    let mut world = minimal_world();
    install_furniture_type(&mut world);
    let from = Position::new(100, 100, 7);
    let dest = Position::new(101, 100, 7);
    for &p in &[from, dest] {
        ensure_walkable_tile(&mut world.map, p, ItemTypeId(100));
    }
    place_furniture(&mut world, dest);

    // tile_has_avoid is the push AVOID gate — must detect furniture.
    assert!(
        world.tile_has_avoid(dest),
        "push AVOID gate must detect furniture (blockPathFind)"
    );
    // The source tile must NOT have AVOID.
    assert!(
        !world.tile_has_avoid(from),
        "source tile must not have AVOID"
    );
}

/// An accented character right after a `$` word must not crash the matcher. 7.72 walks
/// the Latin-1 text one byte per character (`crnonpl.cc:1015-1022`), so after `"hi$"`
/// (3 bytes) the pointer is past "hi\xe9" and " lynda" still matches.
#[test]
fn latin1_character_after_dollar_word_does_not_panic() {
    let sp = span();
    let program = DialogueProgram {
        policy: DialoguePolicy::QueuedSingleFocus,
        rules: vec![DialogueRule {
            predicates: vec![
                DialoguePredicate::Words {
                    patterns: vec!["hi$".into()],
                    span: sp.clone(),
                },
                DialoguePredicate::Words {
                    patterns: vec!["lynda".into()],
                    span: sp.clone(),
                },
            ],
            actions: vec![],
            span: sp,
        }],
    };
    let inv = |_id: i32| 0i32;
    let quest = |_id: u32| 0i32;
    let sk = |_id: i32| 0i32;
    let sl = |_id: i32| 0i32;
    let mut rng = |a: i32, _b: i32| a;
    let mut ctx = eval_ctx(&inv, &quest, &sk, &sl, &mut rng);
    for text in [
        "hi\u{e9}",
        "hi\u{e9} lynda",
        "hi\u{e9}\u{e9}lynda",
        "hi\u{20ac} 5",
    ] {
        let _ = match_dialogue_rule(&program, text, DialogueSituationKind::Default, &mut ctx);
    }
    let m = match_dialogue_rule(
        &program,
        "hi\u{e9} lynda",
        DialogueSituationKind::Default,
        &mut ctx,
    );
    assert_eq!(m.map(|m| m.rule_index), Some(0));
}

/// 772 `StartPosition(x,y,z)` (oracle.npc) sets where the player wakes after death. Rust
/// keeps that as the town whose temple is there (`crnonpl.cc:1265-1274`).
#[test]
fn start_position_sets_town_with_that_temple() {
    use super::actions::NpcActionHost;
    use tfs_rust_content::otbm::TownData;
    let mut world = minimal_world();
    for (id, name, pos) in [
        (1u32, "Rookgaard", Position::new(32097, 32219, 7)),
        (2, "Thais", Position::new(32369, 32241, 7)),
        (3, "Carlin", Position::new(32360, 31782, 7)),
    ] {
        world.map.towns.insert(
            id,
            TownData {
                id,
                name: name.into(),
                temple_position: pos,
            },
        );
    }
    let pos = Position::new(100, 100, 7);
    let p = insert_player(&mut world, sim_hero_player("Hero", pos));
    let npc = p;
    NpcActionHost::set_start_position(&mut world, p, npc, Some((32360, 31782, 7))).unwrap();
    assert_eq!(world.creatures.player(p).unwrap().town_id, 3);
    // Off by a few tiles still picks the nearest temple on that floor.
    NpcActionHost::set_start_position(&mut world, p, npc, Some((32371, 32240, 7))).unwrap();
    assert_eq!(world.creatures.player(p).unwrap().town_id, 2);
}

/// A failed `Delete` / `DeleteMoney` is caught in `TNPC::GetFrom` (`crnonpl.c:1391-1399`),
/// so the actions after it in the rule still run.
#[test]
fn failed_delete_and_delete_money_keep_running_the_rule() {
    use super::react::{ReactMeta, apply_dialogue_plan};
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let p = insert_player(&mut world, sim_hero_player("Hero", pos));
    let sp = span();
    let program = DialogueProgram {
        policy: DialoguePolicy::QueuedSingleFocus,
        rules: vec![DialogueRule {
            predicates: vec![],
            actions: vec![
                DialogueAction::Delete {
                    item: DialogueExpr::Lit(3264),
                    count: DialogueExpr::Lit(1),
                    span: sp.clone(),
                },
                DialogueAction::DeleteMoney {
                    amount: DialogueExpr::Lit(100),
                    span: sp.clone(),
                },
                DialogueAction::SetQuestValue {
                    storage_id: 5,
                    value: DialogueExpr::Lit(1),
                    span: sp.clone(),
                },
            ],
            span: sp,
        }],
    };
    let inv = |_id: i32| 0i32;
    let quest = |_id: u32| 0i32;
    let sk = |_id: i32| 0i32;
    let sl = |_id: i32| 0i32;
    let mut rng = |a: i32, _b: i32| a;
    let mut ctx = eval_ctx(&inv, &quest, &sk, &sl, &mut rng);
    let mut trace = DialogueTrace::default();
    let meta = ReactMeta {
        npc_id: p,
        npc_name: "X",
    };
    let matched = super::match_rule::RuleMatch {
        rule_index: 0,
        captures: Default::default(),
    };
    apply_dialogue_plan(
        &program,
        matched,
        DialogueSituationKind::Default,
        p,
        "",
        &mut ctx,
        NpcTuning::classic_772(),
        &mut world,
        &meta,
        &mut trace,
    );
    assert!(trace.events.iter().any(|e| matches!(
        e,
        DialogueEvent::Mutate {
            op: MutateOp::SetQuestValue { .. },
            ..
        }
    )));
}

/// `npc:say` inside a custom action becomes a reply in action order, with the 772 reply
/// delay (`crnonpl.cc:1108-1115`), not a bare Talk ahead of the rule's replies.
#[test]
fn custom_action_say_joins_replies_in_order() {
    use super::actions::NpcActionHost;
    use super::react::{ReactMeta, apply_dialogue_plan};
    use tfs_rust_content::npcs::NpcCallbackId;

    struct StubHost {
        called: bool,
        collecting: bool,
        lines: Vec<String>,
    }
    impl NpcActionHost for StubHost {
        fn create_item(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn delete_item(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn create_money(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn delete_money(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_hp(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_poison(&mut self, _: CreatureId, _: i32, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_burning(&mut self, _: CreatureId, _: i32, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn effect_me(&mut self, _: CreatureId, _: u16) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn effect_opp(&mut self, _: CreatureId, _: u16) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_quest_value(
            &mut self,
            _: CreatureId,
            _: u32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_profession(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn teach_spell(&mut self, _: CreatureId, _: i32) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn summon(&mut self, _: CreatureId, _: &str) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn teleport(
            &mut self,
            _: CreatureId,
            _: i32,
            _: i32,
            _: i32,
        ) -> tfs_rust_lua::ScriptResult<()> {
            Ok(())
        }
        fn set_start_position(
            &mut self,
            _: CreatureId,
            _: CreatureId,
            _: Option<(i32, i32, i32)>,
        ) -> tfs_rust_lua::ScriptResult<(i32, i32, i32)> {
            Ok((0, 0, 0))
        }
        fn invoke_custom_action(
            &mut self,
            _: CreatureId,
            _: CreatureId,
            _: NpcCallbackId,
        ) -> tfs_rust_lua::ScriptResult<()> {
            self.called = true;
            if self.collecting {
                self.lines.push("B".into());
            }
            Ok(())
        }
        fn invoke_custom_action_with_vars(
            &mut self,
            npc: CreatureId,
            player: CreatureId,
            id: NpcCallbackId,
            vars: &mut tfs_rust_content::npcs::NpcCustomVars,
        ) -> tfs_rust_lua::ScriptResult<()> {
            // Like a script doing `vars.topic = vars.number`.
            vars.topic = vars.numbers[0];
            self.invoke_custom_action(npc, player, id)
        }
        fn collect_npc_lines(&mut self, _: CreatureId, on: bool) {
            self.collecting = on;
        }
        fn take_npc_lines(&mut self, _: CreatureId) -> Vec<String> {
            std::mem::take(&mut self.lines)
        }
    }

    let sp = span();
    let program = DialogueProgram {
        policy: DialoguePolicy::QueuedSingleFocus,
        rules: vec![DialogueRule {
            predicates: vec![],
            actions: vec![
                DialogueAction::Say {
                    text: "A".into(),
                    span: sp.clone(),
                },
                DialogueAction::Custom {
                    callback_id: NpcCallbackId(1),
                    name: "x".into(),
                    span: sp.clone(),
                },
                DialogueAction::Say {
                    text: "C".into(),
                    span: sp.clone(),
                },
            ],
            span: sp,
        }],
    };
    let inv = |_id: i32| 0i32;
    let quest = |_id: u32| 0i32;
    let sk = |_id: i32| 0i32;
    let sl = |_id: i32| 0i32;
    let mut rng = |a: i32, _b: i32| a;
    let mut ctx = eval_ctx(&inv, &quest, &sk, &sl, &mut rng);
    let mut host = StubHost {
        called: false,
        collecting: false,
        lines: Vec::new(),
    };
    let mut trace = DialogueTrace::default();
    let dummy = CreatureId::from(slotmap::KeyData::from_ffi(1));
    let meta = ReactMeta {
        npc_id: dummy,
        npc_name: "X",
    };
    let matched = super::match_rule::RuleMatch {
        rule_index: 0,
        captures: super::match_rule::MatchCaptures { values: [42, -1] },
    };
    let plan = apply_dialogue_plan(
        &program,
        matched,
        DialogueSituationKind::Default,
        dummy,
        "",
        &mut ctx,
        NpcTuning::classic_772(),
        &mut host,
        &meta,
        &mut trace,
    );
    let texts: Vec<&str> = plan.replies.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(texts, ["A", "B", "C"]);
    let delays: Vec<u32> = plan.replies.iter().map(|r| r.delay_ms).collect();
    assert_eq!(delays, [1000, 4100, 7200]);
    assert!(!host.collecting);
    // The callback saw %1 and its topic change carried back into the conversation.
    assert_eq!(plan.topic, Some(42));
}

/// A blessing kept as a quest value (101-105) counts as owned, so the service refuses a
/// second purchase instead of charging again.
#[test]
fn bless_service_refuses_a_blessing_already_owned() {
    use tfs_rust_content::npcs::{Blessing, ServiceKind, ServiceOffer, ServicePurse};
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut hero = sim_hero_player("Hero", pos);
    hero.vocation_id = 4;
    let p = insert_player(&mut world, hero);
    let offer = ServiceOffer {
        kind: ServiceKind::Bless {
            index: Blessing::Spark.index(),
        },
        price: 0,
        premium: false,
        level: 0,
        pz_clear: false,
        purse: ServicePurse::Inventory,
        text: String::new(),
        discounts: Vec::new(),
        span: span(),
    };
    world
        .apply_npc_service(p, p, &offer)
        .expect("first purchase");
    assert_eq!(world.player_get_storage(p, 102), 1);
    let again = world.apply_npc_service(p, p, &offer);
    assert_eq!(again.unwrap_err(), "You already have this.".into());
}

/// `npc:setFocus(player)` leaves the NPC in the state a greeting does: talking to that
/// player and turned towards them. A monster or another NPC is refused.
#[test]
fn set_focus_starts_talking_and_rejects_non_players() {
    use crate::test_support::insert_npc;
    use slotmap::Key;
    let mut world = minimal_world();
    let home = Position::new(100, 100, 7);
    let npc = insert_npc(&mut world, "Test", home, 100);
    let other = insert_npc(&mut world, "Other", Position::new(102, 100, 7), 100);
    let p = insert_player(
        &mut world,
        sim_hero_player("Hero", Position::new(101, 100, 7)),
    );
    let id = |c: CreatureId| c.data().as_ffi();
    assert!(
        world
            .npc_lua_set_focus_u64(id(npc), Some(id(other)))
            .is_err()
    );
    world
        .npc_lua_set_focus_u64(id(npc), Some(id(p)))
        .expect("focus a player");
    let n = world.creatures.npc(npc).expect("npc");
    assert_eq!(n.runtime.focus, Some(p));
    assert_eq!(n.runtime.activity, crate::creature::NpcActivity::Talking);
    assert_eq!(n.base.direction, Direction::East);
    world.npc_lua_set_focus_u64(id(npc), None).expect("clear");
    let n = world.creatures.npc(npc).expect("npc");
    assert_eq!(n.runtime.focus, None);
    assert_eq!(n.runtime.activity, crate::creature::NpcActivity::Idle);
}

/// A per-player NPC forgets a player's session when that conversation times out, so the
/// session map doesn't keep an entry for everyone who ever spoke to it.
#[test]
fn per_player_session_is_dropped_when_the_conversation_ends() {
    let sp = span();
    let rules = vec![DialogueRule {
        predicates: vec![DialoguePredicate::Situation {
            kind: DialogueSituation::Address,
            span: sp.clone(),
        }],
        actions: vec![
            DialogueAction::Say {
                text: "Hello.".into(),
                span: sp.clone(),
            },
            DialogueAction::SetSession {
                var: SessionVar::Topic,
                expr: DialogueExpr::Lit(7),
                span: sp.clone(),
            },
        ],
        span: sp,
    }];
    let mut pending = pending_with_rules("Pat", rules);
    if let Some(d) = pending.dialogue.as_mut() {
        d.policy = DialoguePolicy::PerPlayer;
    }
    let mut world = npc5_world();
    register_named_npc(&mut world, pending);
    world.clock.round_nr = 400;
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let npc = insert_npc_from_db(&mut world, "Pat", home);
    let p1 = insert_player(
        &mut world,
        sim_hero_player("Hero", Position::new(101, 100, 7)),
    );

    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);
    let session = world
        .creatures
        .npc(npc)
        .unwrap()
        .runtime
        .player_sessions
        .get(&p1);
    assert_eq!(session.map(|s| s.topic), Some(7));

    world.clock.round_nr += world.mechanics.profile.npc.conversation_timeout_rounds + 1;
    let mut t = DialogueTrace::default();
    world.npc_idle_stimulus(npc, &mut t);
    assert!(
        world
            .creatures
            .npc(npc)
            .unwrap()
            .runtime
            .player_sessions
            .is_empty()
    );
}

#[test]
fn discounted_price_takes_matching_quest_values_off_and_stops_at_zero() {
    use tfs_rust_content::npcs::ServiceDiscount;
    let inv = |_| 0;
    let quest = |id: u32| if id == 80_000 || id == 80_002 { 1 } else { -1 };
    let sk = |_| 0;
    let sl = |_| 0;
    let mut rng = |_, _| 0;
    let mut ctx = eval_ctx(&inv, &quest, &sk, &sl, &mut rng);
    let discounts: Vec<ServiceDiscount> = (80_000..80_003)
        .map(|quest| ServiceDiscount {
            quest,
            value: 1,
            amount: 10,
        })
        .collect();
    let expr = DialogueExpr::Discounted {
        price: 170,
        discounts: discounts.clone(),
    };
    assert_eq!(eval_expr(&expr, &mut ctx), 150);
    let expr = DialogueExpr::Discounted {
        price: 15,
        discounts,
    };
    assert_eq!(eval_expr(&expr, &mut ctx), 0);
}

/// Queued rude address that ends in `Idle`, then a queued "hi" (`crnonpl.c:1245-1263`).
fn queue_drain_world(second: bool) -> (GameWorld, CreatureId, CreatureId, Option<CreatureId>) {
    let mut world = npc5_world();
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let sp = span();
    let say = |text: &str| DialogueAction::Say {
        text: text.into(),
        span: sp.clone(),
    };
    let rules = vec![
        DialogueRule {
            predicates: vec![
                DialoguePredicate::Situation {
                    kind: DialogueSituation::AddressQueue,
                    span: sp.clone(),
                },
                DialoguePredicate::Words {
                    patterns: vec!["rude".into()],
                    span: sp.clone(),
                },
            ],
            actions: vec![say("Go away."), DialogueAction::Idle { span: sp.clone() }],
            span: sp.clone(),
        },
        DialogueRule {
            predicates: vec![DialoguePredicate::Situation {
                kind: DialogueSituation::Address,
                span: sp.clone(),
            }],
            actions: vec![say("Welcome.")],
            span: sp.clone(),
        },
    ];
    register_named_npc(&mut world, pending_with_rules("Barb", rules));
    let npc = insert_npc_from_db(&mut world, "Barb", home);
    let p1 = insert_player(
        &mut world,
        sim_hero_player("Rude", Position::new(101, 100, 7)),
    );
    let p2 = second.then(|| {
        insert_player(
            &mut world,
            sim_hero_player("Nice", Position::new(102, 100, 7)),
        )
    });
    if let Some(n) = world.creatures.npc_mut(npc) {
        n.runtime.activity = NpcActivity::Idle;
        n.runtime
            .queue
            .push_back(crate::creature::QueuedNpcAddress {
                player: p1,
                text: "rude".into(),
            });
        if let Some(p2) = p2 {
            n.runtime
                .queue
                .push_back(crate::creature::QueuedNpcAddress {
                    player: p2,
                    text: "hi".into(),
                });
        }
    }
    (world, npc, p1, p2)
}

fn npc_todo_talks(world: &GameWorld, npc: CreatureId) -> Vec<String> {
    world
        .creatures
        .get(npc)
        .expect("npc")
        .base()
        .todo
        .queue
        .iter()
        .filter_map(|a| match a {
            crate::creature::todo::CreatureAction::Talk { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn queued_address_ending_idle_does_not_turn() {
    let (mut world, npc, p1, _) = queue_drain_world(false);
    let mut t = DialogueTrace::default();
    world.npc_idle_stimulus(npc, &mut t);
    assert!(
        !t.events
            .iter()
            .any(|e| matches!(e, DialogueEvent::TurnTo { player } if *player == p1)),
        "only TALKING turns to the interlocutor"
    );
    assert_eq!(npc_todo_talks(&world, npc), vec!["Go away.".to_string()]);
}

#[test]
fn queued_address_ending_idle_greets_next_queued_player() {
    let (mut world, npc, _, p2) = queue_drain_world(true);
    let p2 = p2.expect("second player");
    world.clock.round_nr = 500;
    let mut t = DialogueTrace::default();
    world.npc_idle_stimulus(npc, &mut t);
    // The next entry's `ToDoClear` wiped the farewell.
    assert_eq!(npc_todo_talks(&world, npc), vec!["Welcome.".to_string()]);
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n))
            if n.runtime.activity == NpcActivity::Talking
                && n.runtime.focus == Some(p2)
                && n.runtime.last_talk_round == 500
                && n.runtime.queue.is_empty()
    ));
}

/// The conversation ends only when `RoundNr > LastTalk + 30` (`crnonpl.c:1234`).
#[test]
fn talk_timeout_ends_one_round_after_window() {
    let (mut world, npc, p1, _) = queue_drain_world(false);
    if let Some(n) = world.creatures.npc_mut(npc) {
        n.runtime.queue.clear();
        n.runtime.activity = NpcActivity::Talking;
        n.runtime.focus = Some(p1);
        n.runtime.last_talk_round = 100;
    }
    world.clock.round_nr = 130;
    world.npc_idle_stimulus(npc, &mut DialogueTrace::default());
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.activity == NpcActivity::Talking
    ));
    let _ = world.creature_todo_clear(npc);
    world.clock.round_nr = 131;
    world.npc_idle_stimulus(npc, &mut DialogueTrace::default());
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.activity != NpcActivity::Talking
    ));
}

/// A queued player leaving the world (`Type == 0`) is dropped from the queue at once
/// (`crnonpl.c:1306-1318`), so the next greeter gets ADDRESS, not BUSY.
#[test]
fn removed_queued_player_leaves_the_queue() {
    let (mut world, npc, p1, _) = queue_drain_world(false);
    world.npc_creature_move_stimulus(npc, p1, true, &mut DialogueTrace::default());
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.queue.is_empty()
    ));
}

/// `GetRowObject` (`info.c:414-426`) searches a nested bag before the objects after it.
#[test]
fn delete_at_creature_searches_nested_bag_first() {
    let mut world = npc5_world();
    let sword = ItemTypeId(3264);
    add_item_type(&mut world, sword, false);
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let cid = insert_player(&mut world, sim_hero_player("Hero", pos));
    equip_backpack(&mut world, cid);
    let backpack = world
        .creatures
        .player(cid)
        .and_then(|p| p.equipment_slots[2])
        .expect("backpack");
    let inner = world.items.insert(Item::new_single(1987));
    let mut inner_bag = Container::new(inner, 20);
    let sword_c = world.items.insert(Item::new_single(sword.get()));
    inner_bag.items.push(sword_c);
    world.container_registry.register(inner_bag);
    let sword_a = world.items.insert(Item::new_single(sword.get()));
    if let Some(c) = world.container_registry.get_mut(backpack) {
        c.items = vec![inner, sword_a];
    }

    world.npc_get_from(cid, sword, 1, -1).expect("delete sword");
    let inner_items = &world.container_registry.get(inner).expect("inner").items;
    assert!(inner_items.is_empty(), "the nested sword goes first");
    assert!(
        world
            .container_registry
            .get(backpack)
            .is_some_and(|c| c.items.contains(&sword_a))
    );
}

/// NPC channel (8.2): an NPC "Eva" that greets and says good bye, Hero (conn 1) talking to
/// her and Bob (conn 2) standing next to them.
fn npc_channel_world(
    version: tfs_rust_common::ProtocolVersion,
) -> (GameWorld, CreatureId, CreatureId, CreatureId) {
    let sp = span();
    let rules = vec![
        DialogueRule {
            predicates: vec![DialoguePredicate::Situation {
                kind: DialogueSituation::Address,
                span: sp.clone(),
            }],
            actions: vec![DialogueAction::Say {
                text: "Welcome %N!".into(),
                span: sp.clone(),
            }],
            span: sp.clone(),
        },
        DialogueRule {
            predicates: vec![
                DialoguePredicate::Situation {
                    kind: DialogueSituation::Default,
                    span: sp.clone(),
                },
                DialoguePredicate::Words {
                    patterns: vec!["job".into()],
                    span: sp.clone(),
                },
            ],
            actions: vec![DialogueAction::Say {
                text: "I am a test.".into(),
                span: sp.clone(),
            }],
            span: sp,
        },
    ];
    let mut world = npc5_world();
    world.codec = tfs_rust_net::Codec::from_version(version).expect("codec");
    register_named_npc(&mut world, pending_with_rules("Eva", rules));
    world.clock.round_nr = 400;
    world.clock.server_ms = 100_000;
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let npc = insert_npc_from_db(&mut world, "Eva", home);
    let hero = crate::test_support::insert_spectator_player(
        &mut world,
        tfs_rust_common::ConnId(1),
        sim_hero_player("Hero", Position::new(101, 100, 7)),
    );
    let bob = crate::test_support::insert_spectator_player(
        &mut world,
        tfs_rust_common::ConnId(2),
        sim_hero_player("Bob", Position::new(100, 101, 7)),
    );
    world.sessions.outgoing.clear();
    (world, npc, hero, bob)
}

/// `0xAA` packets an NPC named "Eva" sent to `conn`, as the 8.60 client gets them.
fn eva_speech(world: &GameWorld, conn: u32) -> Vec<Vec<u8>> {
    let packets: Vec<Vec<u8>> = world
        .sessions
        .outgoing
        .get(&tfs_rust_common::ConnId(conn))
        .map_or_default(|v| v.iter().map(|p| p.to_vec()).collect());
    packets
        .into_iter()
        .filter(|p| p.first() == Some(&0xAA) && p.get(7..10) == Some(&b"Eva"[..]))
        .map(|mut p| {
            tfs_rust_net::talk_modes::to_840_in_place(&mut p);
            p
        })
        .collect()
}

#[test]
fn npc_channel_860_answers_only_the_player_as_talk_from_npc() {
    let (mut world, npc, hero, _bob) = npc_channel_world(tfs_rust_common::ProtocolVersion::V860);
    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, hero, "hi", &mut t);
    world.clock.server_ms += 20_000;
    crate::test_support::drain_todos_until_idle(&mut world);

    // `CLIENT_860_RECV.md` §2: 0xAA; u32 statement; str name; u16 level; mode 5
    // TALK_FROM_NPC; position; text.
    let mut expected = vec![
        0xAA, 0, 0, 0, 0, 3, 0, b'E', b'v', b'a', 0, 0, 5, 100, 0, 100, 0, 7,
    ];
    expected.extend_from_slice(&13u16.to_le_bytes());
    expected.extend_from_slice(b"Welcome Hero!");
    assert_eq!(eva_speech(&world, 1), vec![expected]);
    assert!(eva_speech(&world, 2).is_empty(), "Bob must not hear it");
}

#[test]
fn npc_speech_800_stays_in_the_viewport() {
    let (mut world, npc, hero, _bob) = npc_channel_world(tfs_rust_common::ProtocolVersion::V800);
    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, hero, "hi", &mut t);
    world.clock.server_ms += 20_000;
    crate::test_support::drain_todos_until_idle(&mut world);
    let hero_heard = world
        .sessions
        .outgoing
        .get(&tfs_rust_common::ConnId(1))
        .map_or(0, |v| v.iter().filter(|p| p.first() == Some(&0xAA)).count());
    let bob_heard = world
        .sessions
        .outgoing
        .get(&tfs_rust_common::ConnId(2))
        .map_or(0, |v| v.iter().filter(|p| p.first() == Some(&0xAA)).count());
    assert_eq!((hero_heard, bob_heard), (1, 1));
}

#[test]
fn npc_channel_860_line_reaches_only_the_npc() {
    let (mut world, npc, hero, _bob) = npc_channel_world(tfs_rust_common::ProtocolVersion::V860);
    // `0x96` mode 4 TALK_TO_NPC, parsed to the core mode.
    world.player_say(
        tfs_rust_common::ConnId(1),
        hero,
        tfs_rust_net::talk_modes::TALK_TO_NPC,
        0,
        "",
        "hi",
    );
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.focus == Some(hero)
    ));
    let bob_heard = world
        .sessions
        .outgoing
        .get(&tfs_rust_common::ConnId(2))
        .map_or(0, |v| v.iter().filter(|p| p.first() == Some(&0xAA)).count());
    assert_eq!(bob_heard, 0, "other players do not see NPC-channel lines");

    // The 7.72 and 8.0 clients have no such mode: the line is dropped.
    let (mut world, npc, hero, _) = npc_channel_world(tfs_rust_common::ProtocolVersion::V800);
    world.player_say(
        tfs_rust_common::ConnId(1),
        hero,
        tfs_rust_net::talk_modes::TALK_TO_NPC,
        0,
        "",
        "hi",
    );
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.focus.is_none()
    ));
}

#[test]
fn closing_the_npc_channel_ends_the_conversation_silently() {
    let (mut world, npc, hero, _bob) = npc_channel_world(tfs_rust_common::ProtocolVersion::V860);
    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, hero, "hi", &mut t);
    world.clock.server_ms += 20_000;
    crate::test_support::drain_todos_until_idle(&mut world);
    world.npc_talk_stimulus(npc, hero, "job", &mut t);
    world.sessions.outgoing.clear();

    world.player_close_npc_channel(hero);
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n))
            if n.runtime.focus.is_none() && n.runtime.activity == NpcActivity::Idle
    ));
    world.clock.server_ms += 20_000;
    crate::test_support::drain_todos_until_idle(&mut world);
    assert!(
        eva_speech(&world, 1).is_empty(),
        "no answer after the channel closed"
    );
}

/// 8.2: with the NPC channel an NPC talks to many players at once (TibiaWiki `Updates/8.2`,
/// news 748). Bob is greeted while Hero's conversation goes on, and each gets their own
/// answers; 8.0 keeps one partner and a wait queue.
#[test]
fn npc_channel_860_serves_many_players_at_once() {
    let (mut world, npc, hero, bob) = npc_channel_world(tfs_rust_common::ProtocolVersion::V860);
    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, hero, "hi", &mut t);
    // Bob's greeting does not drop the answer still owed to Hero.
    world.npc_talk_stimulus(npc, bob, "hi", &mut t);
    world.clock.server_ms += 20_000;
    crate::test_support::drain_todos_until_idle(&mut world);
    world.npc_talk_stimulus(npc, hero, "job", &mut t);
    world.clock.server_ms += 20_000;
    crate::test_support::drain_todos_until_idle(&mut world);
    let text = |p: &Vec<u8>| String::from_utf8_lossy(&p[20..]).into_owned();
    let hero_heard: Vec<String> = eva_speech(&world, 1).iter().map(text).collect();
    let bob_heard: Vec<String> = eva_speech(&world, 2).iter().map(text).collect();
    assert_eq!(hero_heard, ["Welcome Hero!", "I am a test."]);
    assert_eq!(bob_heard, ["Welcome Bob!"]);
    let n = world.creatures.npc(npc).expect("npc");
    assert!(n.runtime.queue.is_empty());
    assert!(world.npc_talks_to(npc, hero) && world.npc_talks_to(npc, bob));

    // Hero walks away: only Hero's conversation ends.
    let far = Position::new(110, 100, 7);
    place_tiles(&mut world, far);
    if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(hero) {
        p.base.position = far;
    }
    world.npc_creature_move_stimulus(npc, hero, false, &mut t);
    assert!(!world.npc_talks_to(npc, hero));
    assert!(world.npc_talks_to(npc, bob));

    // 8.0: the second player waits in the queue.
    let (mut world, npc, hero, bob) = npc_channel_world(tfs_rust_common::ProtocolVersion::V800);
    world.npc_talk_stimulus(npc, hero, "hi", &mut t);
    world.npc_talk_stimulus(npc, bob, "hi", &mut t);
    assert!(world.npc_talks_to(npc, hero));
    assert!(!world.npc_talks_to(npc, bob));
}

/// 8.60: aloud an NPC hears only the greeting, the rest belongs in the NPC channel. 8.0 has no
/// channel and hears all of it.
#[test]
fn after_the_greeting_the_npc_listens_in_its_channel() {
    use tfs_rust_common::ProtocolVersion;
    let heard = |world: &mut GameWorld| {
        world.clock.server_ms += 20_000;
        crate::test_support::drain_todos_until_idle(world);
        std::mem::take(&mut world.sessions.outgoing)
            .remove(&tfs_rust_common::ConnId(1))
            .into_iter()
            .flatten()
            .any(|p| String::from_utf8_lossy(p.as_ref()).contains("I am a test."))
    };
    for (version, aloud) in [
        (ProtocolVersion::V860, false),
        (ProtocolVersion::V800, true),
    ] {
        let (mut world, npc, hero, _) = npc_channel_world(version);
        let world = &mut world;
        super::deliver_npc_say_stimuli(world, hero, "job");
        assert!(!heard(world), "{version:?}: not greeted");
        super::deliver_npc_say_stimuli(world, hero, "hi");
        assert!(world.npc_talks_to(npc, hero), "{version:?}: greeted aloud");
        assert!(!heard(world));
        super::deliver_npc_say_stimuli(world, hero, "job");
        assert_eq!(heard(world), aloud, "{version:?}: aloud");
        if version == ProtocolVersion::V860 {
            world.player_talk_to_npcs(hero, "job");
            assert!(heard(world), "in the channel");
        }
    }
}

/// An answer comes one second after the question (`crnonpl.c:742`), also right after another line:
/// the pause after the greeting is not for it. And nobody waits for what others are told.
#[test]
fn an_npc_of_860_answers_after_a_second() {
    let (mut world, npc, hero, bob) = npc_channel_world(tfs_rust_common::ProtocolVersion::V860);
    let world = &mut world;
    let said = |world: &mut GameWorld, conn: u32, ms: u64| {
        world.move_creatures(ms);
        let lines = eva_speech(world, conn);
        world.sessions.outgoing.clear();
        lines.len()
    };
    super::deliver_npc_say_stimuli(world, hero, "hi");
    assert_eq!(said(world, 1, 1_100), 1, "the greeting");
    world.player_talk_to_npcs(hero, "job");
    assert_eq!(said(world, 1, 900), 0);
    assert_eq!(said(world, 1, 200), 1, "the answer");
    // Bob is still owed three lines of a story when Hero asks again.
    super::deliver_npc_say_stimuli(world, bob, "hi");
    assert_eq!(said(world, 2, 1_100), 1);
    let now = world.server_ms();
    let story = (1..=3).flat_map(|i| {
        let deadline_ms = now + i * 4_000;
        [
            crate::creature::todo::CreatureAction::Wait { deadline_ms },
            crate::creature::todo::CreatureAction::npc_reply(format!("Part {i}."), bob),
        ]
    });
    let _ = world.creature_todo_clear(npc);
    let todo = &mut world.creatures.get_mut(npc).expect("npc").base_mut().todo;
    todo.queue.extend(story);
    world.todo_start(npc);
    world.player_talk_to_npcs(hero, "job");
    assert_eq!(said(world, 1, 1_100), 1, "during the story");
    let parts: Vec<_> = (0..3).map(|_| said(world, 2, 4_000)).collect();
    assert_eq!(parts, [1, 1, 1], "and the story goes on");
}
