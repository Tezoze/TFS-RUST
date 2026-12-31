//! 8.1 engine changes gated on the 8.60 profile: separate attack and healing exhaustion,
//! instants cast at the attack target, Heal Friend's additive heal, the native damage
//! runes switched off, Charge and the Ice / Holy / Death hit visuals.

use std::cell::RefCell;
use std::rc::Rc;

use tfs_rust_common::enums::CombatType;
use tfs_rust_common::{Position, ProtocolVersion};
use tfs_rust_content::spell_rule::{HealFriendRule, SpellRule};
use tfs_rust_content::spells::InstantSpellDef;

use super::{SPELL_GROUP_ATTACK, SPELL_GROUP_HEALING, spell_exhaust_group, spell_group_exhaust_ms};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
    insert_player, test_player,
};

/// What `onCastSpell` was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Cast {
    Plain(String),
    At(String, CreatureId),
}

#[derive(Default)]
struct Recorder(Rc<RefCell<Vec<Cast>>>);

impl crate::event_dispatcher::EventDispatcher for Recorder {
    fn dispatch_on_cast_spell(
        &self,
        spell_words: &str,
        _creature: CreatureId,
        _need_direction: bool,
        _has_param: bool,
        _param: &str,
    ) -> bool {
        self.0.borrow_mut().push(Cast::Plain(spell_words.into()));
        true
    }
    fn dispatch_on_cast_spell_at(
        &self,
        spell_words: &str,
        _creature: CreatureId,
        target: CreatureId,
    ) -> bool {
        self.0
            .borrow_mut()
            .push(Cast::At(spell_words.into(), target));
        true
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

fn instant(words: &str, aggressive: bool) -> InstantSpellDef {
    InstantSpellDef {
        name: words.into(),
        words: words.into(),
        level: 1,
        mana: 10,
        is_aggressive: aggressive,
        range: -1,
        ..Default::default()
    }
}

fn world_with(
    version: ProtocolVersion,
    spells: Vec<InstantSpellDef>,
) -> (GameWorld, CreatureId, Rc<RefCell<Vec<Cast>>>) {
    let mut world = beat_driven_test_world();
    world.mechanics = crate::formulas::Mechanics::for_version(version);
    world.clock.server_ms = 10_000;
    let pos = Position::new(100, 100, 7);
    for x in 95..=106 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    let mut player = test_player("Caster", pos);
    player.level = 50;
    player.mana = 1000;
    player.max_mana = 1000;
    let cid = insert_player(&mut world, player);
    world.map.register_creature_at(pos, cid);
    let registry = std::sync::Arc::make_mut(&mut world.spells);
    for s in spells {
        registry
            .instant_by_words
            .insert(s.words.to_ascii_lowercase(), s);
    }
    let log = Rc::new(RefCell::new(Vec::new()));
    world.events = Rc::new(Recorder(Rc::clone(&log)));
    (world, cid, log)
}

fn mana(world: &GameWorld, cid: CreatureId) -> i32 {
    world.creatures.player(cid).unwrap().mana
}

#[test]
fn groups_default_from_the_aggressive_flag() {
    assert_eq!(spell_exhaust_group(0, true), SPELL_GROUP_ATTACK);
    assert_eq!(spell_exhaust_group(0, false), SPELL_GROUP_HEALING);
    assert_eq!(spell_exhaust_group(5, true), 5);
    assert_eq!(spell_group_exhaust_ms(0, 1000, true), 2000);
    assert_eq!(spell_group_exhaust_ms(0, 1000, false), 1000);
    assert_eq!(spell_group_exhaust_ms(1, 2000, false), 2000);
}

/// 8.1: an attack spell does not exhaust healing (TibiaWiki "Exhaust" rev 200405).
#[test]
fn attack_and_healing_spells_exhaust_separately_in_860() {
    let spells = vec![instant("ex,ori, vis", true), instant("ex,ura", false)];
    let (mut world, cid, _) = world_with(ProtocolVersion::V860, spells);
    assert!(world.player_say_spell(cid, 1, "exori vis"));
    assert_eq!(mana(&world, cid), 990);
    assert!(world.player_say_spell(cid, 1, "exura"));
    assert_eq!(
        mana(&world, cid),
        980,
        "healing is not blocked by the attack"
    );
    assert!(world.player_say_spell(cid, 1, "exori vis"));
    assert_eq!(
        mana(&world, cid),
        980,
        "a second attack within 2 s is exhausted"
    );
    world.clock.server_ms += 1000;
    assert!(world.player_say_spell(cid, 1, "exura"));
    assert_eq!(mana(&world, cid), 970, "healing is exhausted for 1 s");
    assert!(world.player_say_spell(cid, 1, "exori vis"));
    assert_eq!(mana(&world, cid), 970, "attack is exhausted for 2 s");
    world.clock.server_ms += 1000;
    assert!(world.player_say_spell(cid, 1, "exori vis"));
    assert_eq!(mana(&world, cid), 960);
}

/// 7.72 keeps one shared spell clock.
#[test]
fn spells_share_one_clock_in_772() {
    let spells = vec![instant("ex,ori, vis", true), instant("ex,ura", false)];
    let (mut world, cid, _) = world_with(ProtocolVersion::V772, spells);
    assert!(world.player_say_spell(cid, 1, "exori vis"));
    assert!(world.player_say_spell(cid, 1, "exura"));
    assert_eq!(
        mana(&world, cid),
        990,
        "7.72: the heal waits for the spell clock"
    );
}

/// The 8.1 strikes hit the attack target within range, else the square in front;
/// a `needTarget` spell without a target is refused before any mana is spent.
#[test]
fn targeted_instants_use_the_attack_target() {
    let mut strike = instant("ex,ori, vis", true);
    strike.need_target = true;
    strike.need_direction = true;
    strike.range = 3;
    let mut throw = instant("ex,ori, hur", true);
    throw.need_target = true;
    throw.range = 5;
    let (mut world, cid, log) = world_with(ProtocolVersion::V860, vec![strike, throw]);

    // No target: the strike goes forward, the throw is refused.
    assert!(world.player_say_spell(cid, 1, "exori vis"));
    assert_eq!(
        log.borrow().last(),
        Some(&Cast::Plain("ex,ori, vis".into()))
    );
    world.clock.server_ms += 2000;
    assert!(world.player_say_spell(cid, 1, "exori hur"));
    assert_eq!(log.borrow().len(), 1, "no target, no throw");
    assert_eq!(mana(&world, cid), 990);

    // A target two squares away.
    let rat = insert_monster(&mut world, "Rat", Position::new(102, 100, 7), 100);
    world
        .creatures
        .get_mut(cid)
        .unwrap()
        .base_mut()
        .attack_target = Some(rat);
    assert!(world.player_say_spell(cid, 1, "exori vis"));
    assert_eq!(
        log.borrow().last(),
        Some(&Cast::At("ex,ori, vis".into(), rat))
    );
    world.clock.server_ms += 2000;

    // Out of the strike's range of 3: refused, nothing spent.
    world.move_creature_on_map(rat, Position::new(102, 100, 7), Position::new(105, 100, 7));
    let before = mana(&world, cid);
    assert!(world.player_say_spell(cid, 1, "exori vis"));
    assert_eq!(mana(&world, cid), before);
    // Still within the throw's range of 5.
    assert!(world.player_say_spell(cid, 1, "exori hur"));
    assert_eq!(
        log.borrow().last(),
        Some(&Cast::At("ex,ori, hur".into(), rat))
    );
}

#[test]
fn profile_gates_for_860() {
    let p860 = crate::formulas::MechanicsProfile::for_version(ProtocolVersion::V860);
    let p772 = crate::formulas::MechanicsProfile::for_version(ProtocolVersion::V772);
    let p1098 = crate::formulas::MechanicsProfile::for_version(ProtocolVersion::V1098);
    assert!(p860.spell_groups && !p772.spell_groups && p1098.spell_groups);
}

#[test]
fn element_hits_have_visuals() {
    use crate::combat::combat_type_hit_effect;
    assert_eq!(combat_type_hit_effect(CombatType::Ice), Some(44));
    assert_eq!(combat_type_hit_effect(CombatType::Holy), Some(40));
    assert_eq!(combat_type_hit_effect(CombatType::Death), Some(39));
}

/// 8.1 Heal Friend: floor(level / 5) + magicLevel * 10 to floor(level / 5) + magicLevel * 14.
#[test]
fn heal_friend_uses_the_8_1_formula() {
    let mut sio = instant("ex,ura, sio", false);
    sio.has_param = true;
    sio.has_player_name_param = true;
    sio.need_target = true;
    sio.rule = Some(SpellRule::HealFriend(HealFriendRule::PerMagicLevel {
        min: 10,
        max: 14,
    }));
    let (mut world, cid, _) = world_with(ProtocolVersion::V860, vec![sio]);
    world.creatures.player_mut(cid).unwrap().skills.maglevel = 20;
    let friend_pos = Position::new(101, 100, 7);
    let mut friend = test_player("Friend", friend_pos);
    friend.base.health = 100;
    friend.base.max_health = 5000;
    let fid = insert_player(&mut world, friend);
    world.map.register_creature_at(friend_pos, fid);
    assert!(world.player_say_spell(cid, 1, "exura sio \"Friend\""));
    let health = world.creatures.player(fid).unwrap().base.health;
    // level 50: 10 + 20 * 10 .. 10 + 20 * 14 on top of 100.
    assert!((310..=390).contains(&health), "got {health}");
}

/// The spells of 10.98 wait for themselves and for their groups, and the client is told.
#[test]
fn spells_of_1098_have_their_own_cooldown_too() {
    use tfs_rust_content::spell_cooldowns::SpellCooldowns;
    let words = ["ex,evo, vis, hur", "ex,ori, vis", "ex,ura"];
    let spells = words.map(|w| instant(w, w != "ex,ura")).to_vec();
    let (mut world, cid, _) = world_with(ProtocolVersion::V1098, spells);
    let conn = tfs_rust_common::ConnId(1);
    world.register_conn_mapping(conn, cid);
    let list = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/versions/1098/spell_cooldowns.ron"
    );
    let list = SpellCooldowns::load(std::path::Path::new(list)).expect("cooldowns");
    world.spell_cooldowns = std::sync::Arc::new(list);
    let cooldowns = |world: &mut GameWorld| {
        let packets = world.sessions.outgoing.remove(&conn).unwrap_or_default();
        let told = packets.iter().filter(|p| matches!(p[0], 0xA4 | 0xA5));
        told.map(|p| (p[0], p[1], u32::from_le_bytes([p[2], p[3], p[4], p[5]])))
            .collect::<Vec<_>>()
    };

    assert!(world.player_say_spell(cid, 1, "exevo vis hur"));
    assert_eq!(cooldowns(&mut world), [(0xA4, 13, 8000), (0xA5, 1, 2000)]);
    assert!(world.player_say_spell(cid, 1, "exura"));
    assert_eq!(cooldowns(&mut world), [(0xA4, 1, 1000), (0xA5, 2, 1000)]);
    assert_eq!(mana(&world, cid), 980);
    // The group first, then the wave alone, still waits.
    assert!(world.player_say_spell(cid, 1, "exori vis"));
    assert_eq!(mana(&world, cid), 980);
    world.clock.server_ms += 2000;
    assert!(world.player_say_spell(cid, 1, "exevo vis hur"));
    assert_eq!((mana(&world, cid), cooldowns(&mut world).len()), (980, 0));
    assert!(world.player_say_spell(cid, 1, "exori vis"));
    assert_eq!(mana(&world, cid), 970);
    world.clock.server_ms += 6000;
    assert!(world.player_say_spell(cid, 1, "exevo vis hur"));
    assert_eq!(mana(&world, cid), 960);
}

/// A rune starts the cooldown of its kind, and waits for the group of the spells.
#[test]
fn runes_of_1098_share_the_groups() {
    use tfs_rust_content::spell_cooldowns::SpellCooldowns;
    let (mut world, cid, _) = world_with(ProtocolVersion::V1098, Vec::new());
    let list = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/versions/1098/spell_cooldowns.ron"
    );
    let list = SpellCooldowns::load(std::path::Path::new(list)).expect("cooldowns");
    let strike = list.of_words("exori vis").expect("strike").clone();
    let heal = list.of_words("exura").expect("heal").clone();
    world.spell_cooldowns = std::sync::Arc::new(list);
    let rune = tfs_rust_content::spells::RuneSpellDef {
        rune_id: 3155,
        is_aggressive: true,
        ..Default::default()
    };
    world.player_apply_rune_exhaust(cid, &rune);
    assert!(!world.spell_cooldown_over(cid, &strike));
    assert!(world.spell_cooldown_over(cid, &heal));
    world.clock.server_ms += 2000;
    assert!(world.spell_cooldown_over(cid, &strike));
}
