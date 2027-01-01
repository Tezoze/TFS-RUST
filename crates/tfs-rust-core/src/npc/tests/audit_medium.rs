//! Regressions: spell words reach NPCs, sleep search spans floors, `poison` pool,
//! `promoted` ignores premium, Latin-1 reply length.

use super::*;
use tfs_rust_content::npcs::DialogueProperty;

fn situation(kind: DialogueSituation) -> DialoguePredicate {
    DialoguePredicate::Situation { kind, span: span() }
}

fn say(text: &str) -> DialogueAction {
    DialogueAction::Say {
        text: text.into(),
        span: span(),
    }
}

fn rule(predicates: Vec<DialoguePredicate>, actions: Vec<DialogueAction>) -> DialogueRule {
    DialogueRule {
        predicates,
        actions,
        span: span(),
    }
}

fn mark(storage_id: u32) -> DialogueAction {
    DialogueAction::SetQuestValue {
        storage_id,
        value: DialogueExpr::Lit(1),
        span: span(),
    }
}

fn says(t: &DialogueTrace, want: &str) -> bool {
    t.events
        .iter()
        .any(|e| matches!(e, DialogueEvent::Say { text, .. } if text == want))
}

/// One NPC "Guide" at (100,100,7) and player "Hero" next to it.
fn guide_world(rules: Vec<DialogueRule>) -> (GameWorld, CreatureId, CreatureId) {
    let mut world = npc5_world();
    register_named_npc(&mut world, pending_with_rules("Guide", rules));
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let npc = insert_npc_from_db(&mut world, "Guide", home);
    let mut hero = sim_hero_player("Hero", Position::new(101, 100, 7));
    hero.base.name = "Hero".into();
    let p1 = insert_player(&mut world, hero);
    (world, npc, p1)
}

fn add_exura(world: &mut GameWorld) {
    let def = tfs_rust_content::spells::InstantSpellDef {
        name: "Light Healing".into(),
        words: "exura".into(),
        level: 1,
        mana: 20,
        vocations: vec![],
        ..Default::default()
    };
    Arc::make_mut(&mut world.spells)
        .instant_by_words
        .insert("exura".into(), def);
}

/// `onCastSpell` stand-in: every spell cast reports `ok`.
struct CastResult(bool);

impl crate::event_dispatcher::EventDispatcher for CastResult {
    fn dispatch_on_cast_spell(
        &self,
        _spell_words: &str,
        _creature: CreatureId,
        _need_direction: bool,
        _has_param: bool,
        _param: &str,
    ) -> bool {
        self.0
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// A watching player two tiles from the caster; returns its connection.
fn add_watcher(world: &mut GameWorld) -> tfs_rust_common::ConnId {
    let conn = tfs_rust_common::ConnId(2);
    let pos = Position::new(102, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    crate::test_world::support::insert_spectator_player(
        world,
        conn,
        crate::test_world::support::test_player("Watcher", pos),
    );
    conn
}

fn watcher_saw(world: &GameWorld, conn: tfs_rust_common::ConnId, text: &str) -> bool {
    world.sessions.outgoing.get(&conn).is_some_and(|pkts| {
        pkts.iter()
            .any(|p| p.windows(text.len()).any(|w| w == text.as_bytes()))
    })
}

fn set_mana(world: &mut GameWorld, cid: CreatureId, mana: i32) {
    if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(cid) {
        p.level = 20;
        p.mana = mana;
        p.max_mana = 500;
    }
}

#[test]
fn spell_words_reach_npc_mid_dialogue() {
    let (mut world, npc, p1) = guide_world(vec![
        rule(
            vec![situation(DialogueSituation::Address)],
            vec![say("Hi.")],
        ),
        rule(vec![situation(DialogueSituation::Default)], vec![mark(900)]),
    ]);
    add_exura(&mut world);
    world.events = std::rc::Rc::new(CastResult(true));
    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);

    // A failed cast (no mana) returns before `Talk` reaches the NPCs.
    set_mana(&mut world, p1, 0);
    world.clock.round_nr += 5;
    world.player_say(tfs_rust_common::ConnId(1), p1, 1, 0, "", "exura");
    assert_eq!(world.player_get_storage(p1, 900), -1);

    set_mana(&mut world, p1, 500);
    world.clock.round_nr += 5;
    let round = world.clock.round_nr;
    world.player_say(tfs_rust_common::ConnId(1), p1, 1, 0, "", "exura");
    assert_eq!(world.player_get_storage(p1, 900), 1, "DEFAULT rule ran");
    let last = world.creatures.npc(npc).map(|n| n.runtime.last_talk_round);
    assert_eq!(last, Some(round), "talk timer refreshed");
}

/// 7.72 `CheckForSpell` (`magic.c:3245-3250`): a spell that throws after its checks is a
/// failed cast (`-SpellType`), and `Talk` returns (`operate.c:1518-1519`): nobody sees the
/// words and NPCs do not hear them. A successful cast is said and heard.
#[test]
fn refused_cast_words_are_neither_broadcast_nor_heard() {
    let (mut world, npc, p1) = guide_world(vec![
        rule(
            vec![situation(DialogueSituation::Address)],
            vec![say("Hi.")],
        ),
        rule(vec![situation(DialogueSituation::Default)], vec![mark(900)]),
    ]);
    world.mechanics.profile.spell_groups = false;
    add_exura(&mut world);
    let watcher = add_watcher(&mut world);
    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);
    set_mana(&mut world, p1, 500);

    world.events = std::rc::Rc::new(CastResult(false));
    world.clock.round_nr += 5;
    world.player_say(tfs_rust_common::ConnId(1), p1, 1, 0, "", "exura");
    assert!(
        !watcher_saw(&world, watcher, "exura"),
        "refused cast was broadcast"
    );
    assert_eq!(
        world.player_get_storage(p1, 900),
        -1,
        "NPC heard a refused cast"
    );

    world.events = std::rc::Rc::new(CastResult(true));
    world.clock.round_nr += 5;
    if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(p1) {
        p.base.earliest_spell_server_ms = 0;
    }
    world.player_say(tfs_rust_common::ConnId(1), p1, 1, 0, "", "exura");
    assert!(
        watcher_saw(&world, watcher, "exura"),
        "successful cast is said"
    );
    assert_eq!(world.player_get_storage(p1, 900), 1, "NPC heard the cast");
}

/// 7.72 `CastSpell` sets `BlockLogout(60, false)` for aggressive spells as its last line
/// (`magic.c:2963`); a spell that throws never reaches it, so a refused cast leaves logout
/// free. A successful aggressive cast blocks it.
#[test]
fn refused_aggressive_cast_does_not_block_logout() {
    let (mut world, _npc, _hero) = guide_world(vec![]);
    world.mechanics.profile.spell_groups = false;
    // `BlockLogout` only extends the logout lock for a connected player (`crmain.cc:444-448`).
    let conn = tfs_rust_common::ConnId(3);
    let pos = Position::new(100, 101, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let p1 = crate::test_world::support::insert_spectator_player(
        &mut world,
        conn,
        crate::test_world::support::test_player("Caster", pos),
    );
    let def = tfs_rust_content::spells::InstantSpellDef {
        name: "Test Strike".into(),
        words: "exori test".into(),
        level: 1,
        mana: 20,
        is_aggressive: true,
        vocations: vec![],
        ..Default::default()
    };
    Arc::make_mut(&mut world.spells)
        .instant_by_words
        .insert("exori test".into(), def);
    set_mana(&mut world, p1, 500);

    world.events = std::rc::Rc::new(CastResult(false));
    world.player_say(conn, p1, 1, 0, "", "exori test");
    assert!(
        matches!(
            world.logout_block(p1),
            crate::game_world::lifecycle::LogoutPossible::Ok
        ),
        "refused cast blocked logout"
    );

    world.events = std::rc::Rc::new(CastResult(true));
    if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(p1) {
        p.base.earliest_spell_server_ms = 0;
    }
    world.player_say(conn, p1, 1, 0, "", "exori test");
    assert!(
        matches!(
            world.logout_block(p1),
            crate::game_world::lifecycle::LogoutPossible::Combat
        ),
        "successful aggressive cast blocks logout"
    );
}

/// 7.72 `MagicRope` / `MagicClimbing` (`magic.c:1341-1402`) throw `NOTACCESSIBLE` before
/// `CheckMana`: "Sorry, not possible." (`sending.c:334`), no mana spent, words unsaid.
#[test]
fn refused_rope_and_levitate_say_sorry_not_possible() {
    use tfs_rust_content::spell_rule::SpellRule;
    let (mut world, _npc, _hero) = guide_world(vec![]);
    let watcher = add_watcher(&mut world);
    let conn = tfs_rust_common::ConnId(3);
    let pos = Position::new(100, 101, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let p1 = crate::test_world::support::insert_spectator_player(
        &mut world,
        conn,
        crate::test_world::support::test_player("Caster", pos),
    );
    for (words, mana, param, rule) in [
        ("exani tera", 20, false, SpellRule::MagicRope),
        ("exani hur", 50, true, SpellRule::Levitate),
    ] {
        let def = tfs_rust_content::spells::InstantSpellDef {
            name: words.into(),
            words: words.into(),
            level: 1,
            mana,
            has_param: param,
            rule: Some(rule),
            vocations: vec![],
            ..Default::default()
        };
        Arc::make_mut(&mut world.spells)
            .instant_by_words
            .insert(words.into(), def);
    }
    set_mana(&mut world, p1, 500);

    // Not on a rope spot; no direction; nothing to stand on a floor up.
    for text in [
        "exani tera",
        "exani hur",
        "exani hur sideways",
        "exani hur up",
    ] {
        world.sessions.outgoing.remove(&conn);
        world.player_say(conn, p1, 1, 0, "", text);
        assert!(
            watcher_saw(&world, conn, "Sorry, not possible."),
            "{text}: wrong or missing refusal"
        );
        assert_eq!(
            world.creatures.player(p1).map(|p| p.mana),
            Some(500),
            "{text}: mana spent"
        );
    }
    assert!(
        !watcher_saw(&world, watcher, "exani"),
        "refused words were said"
    );
}

#[test]
fn player_on_other_floor_keeps_npc_awake() {
    let mut world = npc5_world();
    register_named_npc(&mut world, pending_with_rules("Guide", vec![]));
    let home = Position::new(100, 100, 7);
    place_tiles(&mut world, home);
    let npc = insert_npc_from_db(&mut world, "Guide", home);
    let above = Position::new(100, 100, 6);
    ensure_walkable_tile(&mut world.map, above, ItemTypeId(100));
    let p1 = insert_player(&mut world, sim_hero_player("Hero", above));
    world.map.register_creature_at(above, p1);
    let _ = world.creature_todo_clear(npc);
    if let Some(n) = world.creatures.npc_mut(npc) {
        n.runtime.activity = NpcActivity::Idle;
    }
    let mut t = DialogueTrace::default();
    world.npc_idle_stimulus(npc, &mut t);
    assert!(matches!(
        world.creatures.get(npc),
        Some(CreatureKind::Npc(n)) if n.runtime.activity != NpcActivity::Sleeping
    ));
}

#[test]
fn poison_expression_reads_damage_pool() {
    let (mut world, npc, p1) = guide_world(vec![rule(
        vec![
            situation(DialogueSituation::Address),
            DialoguePredicate::Expression {
                expr: DialogueExpr::Poison,
                op: ExprOp::Gt,
                rhs: DialogueExpr::Lit(500),
                span: span(),
            },
        ],
        vec![say("You are poisoned.")],
    )]);
    if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(p1) {
        p.base.active_conditions.push(ActiveCondition::new(
            0,
            0,
            ConditionType::Poison,
            ConditionData::Damage {
                total_rank: 800,
                factor_percent: 50,
            },
            Some(1),
        ));
    }
    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);
    assert!(says(&t, "You are poisoned."));
}

#[test]
fn promoted_property_ignores_premium() {
    let (mut world, npc, p1) = guide_world(vec![
        rule(
            vec![
                situation(DialogueSituation::Address),
                DialoguePredicate::Property {
                    name: DialogueProperty::Promoted,
                    span: span(),
                },
            ],
            vec![say("You are already promoted.")],
        ),
        rule(
            vec![situation(DialogueSituation::Address)],
            vec![say("Hi.")],
        ),
    ]);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/defs/vocations.lua");
    world.vocations = Arc::new(
        tfs_rust_content::vocations::VocationRegistry::load(&path).expect("vocations.lua"),
    );
    if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(p1) {
        p.vocation_id = 8; // elite knight, premium lapsed
    }
    assert!(!world.player_is_premium(p1));
    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);
    assert!(says(&t, "You are already promoted."));
}

#[test]
fn latin1_reply_keeps_char_and_byte_delay() {
    let (mut world, npc, p1) = guide_world(vec![rule(
        vec![situation(DialogueSituation::Address)],
        vec![say("chéri"), say("x")],
    )]);
    let mut t = DialogueTrace::default();
    world.npc_talk_stimulus(npc, p1, "hi", &mut t);
    let replies: Vec<(String, u32, usize)> = t
        .events
        .iter()
        .filter_map(|e| match e {
            DialogueEvent::Say {
                text,
                delay_ms,
                byte_len,
            } => Some((text.clone(), *delay_ms, *byte_len)),
            _ => None,
        })
        .collect();
    assert_eq!(replies[0].0, "chéri");
    assert_eq!(replies[0].2, 5);
    assert_eq!(
        tfs_rust_net::message::string_to_latin1(&replies[0].0),
        b"ch\xE9ri".to_vec()
    );
    // 1000 + 3100 + (5 / 2) * 100.
    assert_eq!(replies[1].1, replies[0].1 + 3100 + 200);
}
