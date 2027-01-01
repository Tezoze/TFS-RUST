//! The 8.4 buff spells on the 8.60 profile, cast through `player_say_spell`.

use tfs_rust_common::{Position, ProtocolVersion};
use tfs_rust_content::spell_rule::SpellRule;
use tfs_rust_content::spells::InstantSpellDef;

use super::*;
use crate::condition::BUFF_NO_ATTACK;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
    test_player,
};

fn support(words: &str) -> InstantSpellDef {
    InstantSpellDef {
        name: words.into(),
        words: words.into(),
        level: 1,
        mana: 100,
        range: -1,
        is_self_target: true,
        ..Default::default()
    }
}

fn attack(words: &str) -> InstantSpellDef {
    InstantSpellDef {
        is_aggressive: true,
        is_self_target: false,
        ..support(words)
    }
}

const WORDS: [&str; 8] = [
    "ut,ito, tempo",
    "ut,amo, tempo",
    "ut,ito, tempo, san",
    "ut,amo, tempo, san",
    "ut,ito, mas, sio",
    "ut,amo, mas, sio",
    "ut,ori, mas, sio",
    "ut,ura, mas, sio",
];

fn setup(version: ProtocolVersion) -> (GameWorld, CreatureId) {
    let mut world = beat_driven_test_world();
    world.mechanics = crate::formulas::Mechanics::for_version(version);
    world.clock.server_ms = 10_000;
    for x in 95..=106 {
        for y in 95..=106 {
            ensure_walkable_tile(
                &mut world.map,
                Position::new(x, y, 7),
                TEST_SYNTHETIC_GROUND_WP,
            );
        }
    }
    let registry = std::sync::Arc::make_mut(&mut world.spells);
    let shipped = crate::test_pack::spells(version);
    let mut spells: Vec<InstantSpellDef> = WORDS
        .iter()
        .map(|w| InstantSpellDef {
            rule: shipped
                .get_instant_by_words(w)
                .and_then(|spell| spell.rule.clone()),
            ..support(w)
        })
        .collect();
    spells.push(support("ex,ura"));
    spells.push(attack("ex,ori, vis"));
    for s in spells {
        registry
            .instant_by_words
            .insert(s.words.to_ascii_lowercase(), s);
    }
    let cid = add_player(&mut world, "Caster", Position::new(100, 100, 7));
    (world, cid)
}

fn add_player(world: &mut GameWorld, name: &str, pos: Position) -> CreatureId {
    let mut player = test_player(name, pos);
    player.level = 100;
    player.mana = 2000;
    player.max_mana = 2000;
    player.base.health = 100;
    player.base.max_health = 1000;
    player.food_remaining = 600;
    player.skills.fist = 40;
    player.skills.dist = 80;
    player.skills.shielding = 60;
    let cid = insert_player(world, player);
    world.map.register_creature_at(pos, cid);
    cid
}

fn mana(world: &GameWorld, cid: CreatureId) -> i32 {
    world.creatures.player(cid).unwrap().mana
}

fn skill(world: &GameWorld, cid: CreatureId, s: SkillNr) -> i32 {
    world.creatures.player(cid).unwrap().skill_level(s)
}

fn party(world: &mut GameWorld, members: &[CreatureId]) {
    let mut party = crate::party::Party::new(1, members[0]);
    for &m in &members[1..] {
        party.add_member(m);
    }
    world.parties.insert(1, party);
    for &m in members {
        world.creatures.player_mut(m).unwrap().social.party_id = Some(1);
    }
}

/// Heal Party page (rev 317222): 216, 350, 394, 426, 447, 460, 465, 465 mana for 2 and
/// 4 to 10 members (its 291 for 3 is the one row the rounded-up formula gives as 292).
#[test]
fn party_mana_matches_the_wiki_table() {
    let want = [
        (2, 216),
        (4, 350),
        (5, 394),
        (6, 426),
        (7, 447),
        (8, 460),
        (9, 465),
        (10, 465),
    ];
    for (members, mana) in want {
        assert_eq!(party_spell_mana(120, members), mana, "{members} members");
    }
}

#[test]
fn party_area_is_37_squares() {
    let c = Position::new(100, 100, 7);
    let mut n = 0;
    for x in 90..=110 {
        for y in 90..=110 {
            n += usize::from(in_party_area(c, Position::new(x, y, 7)));
        }
    }
    assert_eq!(n, 37);
    assert!(!in_party_area(c, Position::new(100, 100, 6)));
}

#[test]
fn blood_rage_raises_fist_without_a_weapon_for_ten_seconds() {
    let (mut world, cid) = setup(ProtocolVersion::V860);
    assert!(world.player_say_spell(cid, 1, "utito tempo"));
    assert_eq!(mana(&world, cid), 1900);
    assert_eq!(skill(&world, cid, SkillNr::Fist), 40 + 14);
    for _ in 0..9 {
        world.process_skills();
    }
    assert_eq!(skill(&world, cid, SkillNr::Fist), 54, "still on after 9 s");
    world.process_skills();
    assert_eq!(skill(&world, cid, SkillNr::Fist), 40, "gone after 10 s");
}

#[test]
fn protector_replaces_blood_rage_and_stops_attacks_and_spells() {
    let (mut world, cid) = setup(ProtocolVersion::V860);
    assert!(world.player_say_spell(cid, 1, "utito tempo"));
    world.clock.server_ms += 1000;
    assert!(world.player_say_spell(cid, 1, "utamo tempo"));
    assert_eq!(
        skill(&world, cid, SkillNr::Fist),
        40,
        "one stance at a time"
    );
    assert_eq!(skill(&world, cid, SkillNr::Shielding), 60 + 72);
    assert!(world.todo_attack_delay_ms(cid) >= 9_000, "no weapon swings");
    world.clock.server_ms += 1000;
    let before = mana(&world, cid);
    assert!(world.player_say_spell(cid, 1, "exura"));
    assert!(world.player_say_spell(cid, 1, "exori vis"));
    assert_eq!(mana(&world, cid), before, "no spells during Protector");
}

#[test]
fn sharpshooter_ends_swift_foot_and_blocks_support_spells() {
    let (mut world, cid) = setup(ProtocolVersion::V860);
    let go = world.creatures.get(cid).unwrap().base().base_speed;
    assert!(world.player_say_spell(cid, 1, "utamo tempo san"));
    let has_haste = |w: &GameWorld| {
        w.creatures
            .get(cid)
            .unwrap()
            .base()
            .active_conditions
            .iter()
            .any(|c| c.ctype == ConditionType::Haste)
    };
    assert!(has_haste(&world));
    assert!(
        world.spell_buff_blocks(cid, true),
        "Swift Foot: no attack spells"
    );
    assert!(!world.spell_buff_blocks(cid, false));
    assert!(world.todo_attack_delay_ms(cid) > 0);

    world.clock.server_ms += 1000;
    assert!(world.player_say_spell(cid, 1, "utito tempo san"));
    assert!(!has_haste(&world), "Sharpshooter ends Swift Foot");
    assert_eq!(skill(&world, cid, SkillNr::Distance), 120);
    assert_eq!(skill(&world, cid, SkillNr::Shielding), 0, "no blocking");
    let p = world.creatures.player(cid).unwrap();
    assert_eq!(p.buff_flags(world.clock.server_ms) & BUFF_NO_ATTACK, 0);
    let slow: i32 = p
        .base
        .active_conditions
        .iter()
        .filter_map(|c| match &c.data {
            ConditionData::SpellBuff(b) => Some(b.speed),
            _ => None,
        })
        .sum();
    assert_eq!(slow, -(go * 70 / 100));
    assert!(world.spell_buff_blocks(cid, false), "no healing or support");
    assert!(!world.spell_buff_blocks(cid, true));
    assert_eq!(world.todo_attack_delay_ms(cid), 0);
}

#[test]
fn party_spells_need_a_member_in_range_and_cost_per_member() {
    let (mut world, cid) = setup(ProtocolVersion::V860);
    // Not in a party: refused, nothing spent.
    assert!(world.player_say_spell(cid, 1, "utura mas sio"));
    assert_eq!(mana(&world, cid), 2000);

    let near = add_player(&mut world, "Near", Position::new(102, 101, 7));
    let far = add_player(&mut world, "Far", Position::new(104, 100, 7));
    party(&mut world, &[cid, near, far]);
    assert!(world.player_say_spell(cid, 1, "utura mas sio"));
    assert_eq!(mana(&world, cid), 2000 - 216, "two members in range");

    let hp = |w: &GameWorld, c| w.creatures.get(c).unwrap().base().health;
    world.process_skills();
    assert_eq!(hp(&world, near), 100);
    world.process_skills();
    assert_eq!(hp(&world, near), 120, "20 hit points every 2 seconds");
    assert_eq!(hp(&world, far), 100, "out of range");

    world.clock.server_ms += 1000;
    assert!(world.player_say_spell(cid, 1, "utito mas sio"));
    assert_eq!(skill(&world, near, SkillNr::Distance), 83);
    assert_eq!(skill(&world, cid, SkillNr::Fist), 43);
    world.clock.server_ms += 1000;
    assert!(world.player_say_spell(cid, 1, "utori mas sio"));
    let p = world.creatures.player(near).unwrap();
    assert_eq!(p.buff_magic(), 1);
    assert_eq!(p.buff_skill(SkillNr::Distance.try_index()), 0, "same slot");
}

#[test]
fn attack_spells_hold_the_swing_support_spells_do_not() {
    let (mut world, cid) = setup(ProtocolVersion::V860);
    assert!(world.player_say_spell(cid, 1, "exura"));
    assert_eq!(world.todo_attack_delay_ms(cid), 0);
    assert!(world.player_say_spell(cid, 1, "exori vis"));
    assert_eq!(world.todo_attack_delay_ms(cid), 2000);
}

#[test]
fn no_buff_spells_before_8_4() {
    for v in [ProtocolVersion::V772, ProtocolVersion::V800] {
        let (world, _) = setup(v);
        let shipped = crate::test_pack::spells(v);
        for w in WORDS {
            assert!(shipped.get_instant_by_words(w).is_none(), "{v:?} {w}");
        }
        assert!(!world.mechanics.profile.buff_spells);
    }
    let (mut world, cid) = setup(ProtocolVersion::V772);
    assert!(world.player_say_spell(cid, 1, "exori vis"));
    world.clock.server_ms += 10_000;
    assert!(world.player_say_spell(cid, 1, "exura"));
    assert_eq!(
        world.todo_attack_delay_ms(cid),
        2000,
        "7.72: every spell holds it"
    );
}

/// The players of 10.98 hold their finished speed instead of the GoStrength.
#[test]
fn haste_and_paralysis_on_10_98_change_the_finished_speed() {
    let (mut world, cid) = setup(ProtocolVersion::V1098);
    let speed = world.creatures.get(cid).unwrap().base().base_speed;
    let shipped = crate::test_pack::spells(ProtocolVersion::V1098);
    let Some(Some(SpellRule::Haste(haste))) =
        shipped.get_instant_by_words("ut,ani, hur").map(|s| &s.rule)
    else {
        panic!("no haste");
    };
    let hasted = |w: &GameWorld| {
        w.creatures
            .get(cid)
            .unwrap()
            .base()
            .active_conditions
            .iter()
            .find_map(|c| match c.data {
                crate::condition::ConditionData::Speed { flat_delta } => Some(speed + flat_delta),
                _ => None,
            })
    };
    assert!(world.cast_haste_772(cid, haste));
    let got = hasted(&world).unwrap();
    assert!(
        (got - (speed * 13 / 10 - 24)).abs() <= 2,
        "{speed} -> {got}"
    );
    // Paralysed to a speed of 40, as in 7.72.
    assert_eq!(speed + world.speed_change(cid, -101), 40 + speed % 2);
}

#[test]
fn haste_uses_the_8_60_offsets() {
    let (mut world, cid) = setup(ProtocolVersion::V860);
    let shipped = crate::test_pack::spells(ProtocolVersion::V860);
    let haste = |words: &str| match shipped.get_instant_by_words(words).map(|s| &s.rule) {
        Some(Some(SpellRule::Haste(haste))) => *haste,
        other => panic!("{words}: {other:?}"),
    };
    let go = world.creatures.get(cid).unwrap().base().base_speed;
    assert!(world.cast_haste_772(cid, &haste("ut,ani, hur")));
    let delta = |w: &GameWorld| {
        w.creatures
            .get(cid)
            .unwrap()
            .base()
            .active_conditions
            .iter()
            .find_map(|c| match c.data {
                ConditionData::Speed { flat_delta } => Some(flat_delta),
                _ => None,
            })
    };
    // In the client's speed units (`2 * go + 80`): 1.3 times it less 24, halved back.
    assert_eq!(delta(&world), Some(((2 * go + 80) * 30 / 100 - 24) / 2));
    assert!(world.cast_haste_772(cid, &haste("ut,ani, gran, hur")));
    assert_eq!(delta(&world), Some(((2 * go + 80) * 70 / 100 - 56) / 2));

    let (mut world, cid) = setup(ProtocolVersion::V772);
    assert!(world.cast_haste_772(cid, &haste("ut,ani, hur")));
    assert_eq!(delta(&world), Some(go * 30 / 100), "7.72 keeps the percent");
}

/// Summer 2007 rules on the 8.60 profile: Find Person always reaches `CheckMana`, Heal
/// Friend needs a clear line.
#[test]
fn find_person_and_heal_friend_follow_the_2007_rules() {
    use crate::tile::{Tile, TileBody, flags as tilestate};
    use tfs_rust_common::enums::ZoneType;
    for (v, on) in [
        (ProtocolVersion::V860, true),
        (ProtocolVersion::V772, false),
    ] {
        let (mut world, cid) = setup(v);
        assert_eq!(
            world
                .spoken_rule_precheck(&SpellRule::FindPerson, cid, "\"Nobody")
                .is_ok(),
            on
        );
        let friend = add_player(&mut world, "Friend", Position::new(104, 100, 7));
        world.map.insert_tile(
            Position::new(102, 100, 7),
            Tile::Normal(TileBody {
                ground: Some(TEST_SYNTHETIC_GROUND_WP),
                ground_item: None,
                stacks: None,
                flags: tilestate::BLOCKSOLID | tilestate::BLOCKPATH | tilestate::UNTHROW,
                zone: ZoneType::Normal,
            }),
        );
        let got = world.heal_friend_check_772(cid, "Friend");
        if on {
            assert_eq!(got, Err(ReturnValue::CreatureIsNotReachable));
        } else {
            assert_eq!(got, Ok(friend));
        }
    }
}

/// 8.6: only the spell's words show (TibiaWiki "Updates/8.6" rev 320953).
#[test]
fn unified_spell_text_keeps_only_the_words_and_parameter() {
    use crate::game_world::chat::unified_spell_text;
    let exura = support("ex,ura");
    assert_eq!(
        unified_spell_text(&exura, "\"im the best sorcerer"),
        "exura"
    );
    let sio = InstantSpellDef {
        has_player_name_param: true,
        ..support("ex,ura, sio")
    };
    assert_eq!(unified_spell_text(&sio, "\"Bob"), "exura sio \"Bob\"");
    assert_eq!(unified_spell_text(&sio, ""), "exura sio");
}
