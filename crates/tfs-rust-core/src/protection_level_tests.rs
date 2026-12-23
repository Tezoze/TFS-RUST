//! Every way a player harms a player, with `protectionLevel` above, at and below the levels
//! of the two, with the data pack's own spells, runes and fields.

use super::*;
use crate::combat::HitOrigin;
use crate::condition::ActiveCondition;
use crate::creature::todo::ActionObjectRef;
use crate::creature::{CreatureKind, MonsterSpell, SpellImpact, SpellShape};
use crate::inventory::{InventorySlot, WEAPON_WAND, slot_to_array_index};
use crate::item::Item;
use crate::login_out::creature_wire_id;
use crate::player::combat::CombatResult;
use crate::return_value::ReturnValue;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
    test_player,
};
use slotmap::Key;
use tfs_rust_common::enums::CombatType;
use tfs_rust_common::{ConnId, ItemTypeId, PlayerGuid, Position, ProtocolVersion};
use tfs_rust_content::weapons::{WandDef, WeaponRegistry};

const LEVEL: u32 = 50;
const HEALTH: i32 = 4000;
const CONN: ConnId = ConnId(1);
const FROM: Position = Position {
    x: 100,
    y: 100,
    z: 7,
};
const TO: Position = Position {
    x: 101,
    y: 100,
    z: 7,
};
const SUDDEN_DEATH: u16 = 3155;
const GREAT_FIREBALL: u16 = 3191;
const FIRE_FIELD: u16 = 3188;
const PARALYZE: u16 = 3165;

/// `(protectionLevel, attacker's level, target's level, may attack)`.
const CASES: [(u32, i32, i32, bool); 6] = [
    (LEVEL, 49, 50, false),
    (LEVEL, 50, 49, false),
    (LEVEL, 49, 49, false),
    (LEVEL, 50, 50, true),
    (1, 1, 1, true),
    (1, 8, 200, true),
];

struct Duel {
    world: GameWorld,
    attacker: CreatureId,
    target: CreatureId,
}

fn add_player(world: &mut GameWorld, name: &str, guid: u32, pos: Position) -> CreatureId {
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let mut p = test_player(name, pos);
    p.guid = PlayerGuid::new(guid);
    p.vocation_profile.allow_pvp = true;
    p.vocation_id = 2;
    p.skills.maglevel = 50;
    p.mana = 3000;
    p.max_mana = 3000;
    p.economy.soul = 100;
    p.base.health = HEALTH;
    p.base.max_health = HEALTH;
    let cid = world.creatures.insert(CreatureKind::Player(p));
    world.map.register_creature_at(pos, cid);
    world.player_by_guid.insert(PlayerGuid::new(guid), cid);
    cid
}

impl Duel {
    fn new((protection_level, attacker_level, target_level, _): (u32, i32, i32, bool)) -> Self {
        Self::on(
            beat_driven_test_world(),
            protection_level,
            attacker_level,
            target_level,
        )
    }

    /// The same with the spells, runes and items of the shipped pack.
    fn with_pack(
        (protection_level, attacker_level, target_level, _): (u32, i32, i32, bool),
        version: ProtocolVersion,
    ) -> Self {
        let mut world = beat_driven_test_world();
        crate::test_pack::load_scripts(&mut world, &crate::test_pack::shipped(), version.into());
        let mut duel = Self::on(world, protection_level, attacker_level, target_level);
        duel.world.clock.server_ms = 10_000;
        duel
    }

    fn on(mut world: GameWorld, protection_level: u32, a_level: i32, t_level: i32) -> Self {
        world.settings.pvp.protection_level = protection_level;
        let attacker = add_player(&mut world, "Attacker", 1001, FROM);
        let target = add_player(&mut world, "Target", 1002, TO);
        for (cid, level) in [(attacker, a_level), (target, t_level)] {
            world.creatures.player_mut(cid).expect("player").level = level;
        }
        world.register_conn_mapping(CONN, attacker);
        Self {
            world,
            attacker,
            target,
        }
    }

    fn lost(&self) -> i32 {
        HEALTH
            - self
                .world
                .creatures
                .get(self.target)
                .expect("t")
                .base()
                .health
    }

    fn has(&self, ctype: ConditionType) -> bool {
        let base = self.world.creatures.get(self.target).expect("t").base();
        base.active_conditions.iter().any(|c| c.ctype == ctype)
    }

    /// Neither damage nor a mark: the attacker is not in a fight and has no protection-zone
    /// block.
    fn assert_untouched(&self, what: &str) {
        assert_eq!(self.lost(), 0, "{what}");
        let base = self.world.creatures.get(self.target).expect("t").base();
        assert!(base.active_conditions.is_empty(), "{what}");
        let attacker = self.world.creatures.player(self.attacker).expect("a");
        assert_eq!(attacker.earliest_protection_zone_round, 0, "{what}");
    }

    fn said(&self, text: &str) -> bool {
        self.world
            .sessions
            .outgoing
            .get(&CONN)
            .is_some_and(|packets| {
                packets
                    .iter()
                    .any(|p| p.windows(text.len()).any(|w| w == text.as_bytes()))
            })
    }

    fn use_rune(&mut self, rune: u16) -> Result<(), ReturnValue> {
        let item = self.world.items.insert(Item::new(rune, 5));
        let p = self.world.creatures.player_mut(self.attacker).expect("a");
        p.equipment_slots[9] = Some(item);
        let target = ActionObjectRef {
            pos: TO,
            stack_pos: 1,
            sprite_id: 99,
            creature_id: None,
        };
        let from = Position::new(0xFFFF, 10, 0);
        let used =
            self.world
                .player_use_item_ex_core(CONN, self.attacker, item, target, from, None);
        let left = self.world.items.get(item).map_or(0, |i| i.count);
        assert_eq!(left, if used.is_ok() { 4 } else { 5 }, "charges");
        used
    }

    /// A summon of the attacker, next to the target.
    fn summon(&mut self) -> CreatureId {
        let pos = Position::new(102, 100, 7);
        ensure_walkable_tile(&mut self.world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let summon = insert_monster(&mut self.world, "Rat", pos, 100);
        self.world.map.register_creature_at(pos, summon);
        let m = self.world.creatures.monster_mut(summon).expect("summon");
        m.base.bind_master(self.attacker, true);
        m.melee_skill = 100;
        m.melee_attack = 10;
        m.base.attack_target = Some(self.target);
        summon
    }

    fn hit(&mut self, attacker: CreatureId, kind: CombatType, value: i32) -> i32 {
        self.world.combat_execute_with_stimulus(
            Some(attacker),
            self.target,
            &CombatDamage {
                primary: (kind, value),
                secondary: (CombatType::Undefined, 0),
            },
            &CombatParams {
                primary_type: kind,
                ..CombatParams::default()
            },
        )
    }
}

#[test]
fn choosing_a_target_is_refused_with_the_client_message() {
    for case in CASES {
        let mut duel = Duel::new(case);
        // Secure mode is on after a login; its message would send the player the wrong way.
        let p = duel.world.creatures.player_mut(duel.attacker).expect("a");
        p.secure_mode = !case.3;
        let wire = creature_wire_id(duel.target, duel.world.creatures.get(duel.target).unwrap());
        let result = duel
            .world
            .player_set_attack_dest(CONN, duel.attacker, wire, false);
        let chosen = duel.world.creatures.get(duel.attacker).unwrap().base();
        if case.3 {
            assert_eq!(result, CombatResult::NoError, "{case:?}");
            assert_eq!(chosen.attack_target, Some(duel.target), "{case:?}");
        } else {
            assert_eq!(result, CombatResult::AttackNotAllowed, "{case:?}");
            assert_eq!(chosen.attack_target, None, "{case:?}");
            assert!(duel.said("You may not attack this person."), "{case:?}");
        }
        // Following is no attack.
        let follow = duel
            .world
            .player_set_attack_dest(CONN, duel.attacker, wire, true);
        assert_eq!(follow, CombatResult::NoError, "{case:?}");
    }
}

/// Fist and wand, with the target already chosen: a player may lose the level in the fight.
#[test]
fn a_running_attack_stops() {
    const WAND: ItemTypeId = ItemTypeId(2190);
    for case in CASES {
        for wand in [false, true] {
            let mut duel = Duel::new(case);
            let world = &mut duel.world;
            if wand {
                let mut db = (*world.items_db).clone();
                db.items.insert(
                    WAND,
                    tfs_rust_content::otb::ItemType {
                        server_id: WAND.get(),
                        weapon_type: WEAPON_WAND,
                        shoot_range: 3,
                        ..Default::default()
                    },
                );
                world.items_db = std::sync::Arc::new(db);
                let mut weapons = WeaponRegistry::clone(&world.weapons);
                weapons.wands.insert(
                    WAND.get(),
                    WandDef {
                        item_id: WAND.get(),
                        element: CombatType::Energy,
                        damage_min: 20,
                        damage_max: 30,
                        ..Default::default()
                    },
                );
                world.weapons = std::sync::Arc::new(weapons);
                let item = world.items.insert(Item::new_single(WAND));
                let slot = slot_to_array_index(InventorySlot::Left as u8).expect("slot");
                let p = world.creatures.player_mut(duel.attacker).expect("a");
                p.equipment_slots[slot] = Some(item);
            }
            let p = world.creatures.player_mut(duel.attacker).expect("a");
            p.skills.fist = 100;
            p.fist_attack = 10;
            p.base.attack_target = Some(duel.target);
            for round in 0..20 {
                duel.world.clock.server_ms = 10_000 + round * 3_000;
                let _ = duel.world.player_execute_attack(duel.attacker);
            }
            let attacker = duel.world.creatures.get(duel.attacker).unwrap().base();
            if case.3 {
                assert!(duel.lost() > 0, "{case:?} wand {wand}");
                assert_eq!(attacker.attack_target, Some(duel.target), "{case:?}");
            } else {
                assert_eq!(attacker.attack_target, None, "{case:?} wand {wand}");
                assert!(duel.said("You may not attack this person."), "{case:?}");
                duel.assert_untouched("attack");
            }
        }
    }
}

#[test]
fn a_rune_at_a_person_is_refused_and_keeps_its_charge() {
    for version in [ProtocolVersion::V772, ProtocolVersion::V860] {
        for case in CASES {
            for rune in [SUDDEN_DEATH, PARALYZE] {
                let mut duel = Duel::with_pack(case, version);
                // The runes' own level is not the subject.
                let def = std::sync::Arc::make_mut(&mut duel.world.spells);
                let def = def.runes_by_id.get_mut(&rune).expect("rune");
                def.level = 0;
                let used = duel.use_rune(rune);
                if case.3 {
                    assert_eq!(used, Ok(()), "{version:?} {case:?} {rune}");
                    let harmed = duel.lost() > 0 || duel.has(ConditionType::Paralyze);
                    assert!(harmed, "{version:?} {case:?} {rune}");
                } else {
                    assert_eq!(used, Err(ReturnValue::YouMayNotAttackThisPlayer));
                    duel.assert_untouched("rune");
                }
            }
        }
    }
}

/// An area goes off, passes the protected player by and hits the others.
#[test]
fn an_area_rune_passes_protected_players_by() {
    for version in [ProtocolVersion::V772, ProtocolVersion::V860] {
        for case in CASES {
            let mut duel = Duel::with_pack(case, version);
            let def = std::sync::Arc::make_mut(&mut duel.world.spells);
            def.runes_by_id
                .get_mut(&GREAT_FIREBALL)
                .expect("rune")
                .level = 0;
            let beside = Position::new(102, 100, 7);
            ensure_walkable_tile(&mut duel.world.map, beside, TEST_SYNTHETIC_GROUND_WP);
            let rat = insert_monster(&mut duel.world, "Rat", beside, 100);
            duel.world.map.register_creature_at(beside, rat);
            let before = duel.world.creatures.get(rat).unwrap().base().health;
            // Someone the spell passes by needs no secure mode off.
            let p = duel.world.creatures.player_mut(duel.attacker).expect("a");
            p.secure_mode = !case.3;
            assert_eq!(
                duel.use_rune(GREAT_FIREBALL),
                Ok(()),
                "{version:?} {case:?}"
            );
            let rat = duel.world.creatures.get(rat).map(|k| k.base().health);
            assert!(rat.is_none_or(|h| h < before), "{version:?} {case:?}");
            if case.3 {
                assert!(duel.lost() > 0, "{version:?} {case:?}");
            } else {
                duel.assert_untouched("area");
            }
        }
    }
}

/// 8.60 `exori vis` at the attack target, and `exevo gran mas vis` around the caster.
#[test]
fn spoken_spells() {
    for case in CASES {
        let mut duel = Duel::with_pack(case, ProtocolVersion::V860);
        let spells = std::sync::Arc::make_mut(&mut duel.world.spells);
        for spell in spells.instant_by_words.values_mut() {
            spell.level = 0;
            spell.magic_level = 0;
            spell.vocations.clear();
            spell.is_premium = false;
        }
        let p = duel.world.creatures.player_mut(duel.attacker).expect("a");
        p.base.attack_target = Some(duel.target);
        let say = |duel: &mut Duel, words: &str| {
            let mana = |d: &Duel| d.world.creatures.player(d.attacker).expect("a").mana;
            let before = mana(duel);
            assert!(duel.world.player_say_spell(duel.attacker, 1, words));
            before - mana(duel)
        };
        let spent = say(&mut duel, "exori vis");
        if case.3 {
            assert!(spent > 0 && duel.lost() > 0, "{case:?}");
        } else {
            assert_eq!(spent, 0, "{case:?}");
            assert!(duel.said("You may not attack this person."), "{case:?}");
        }
        let lost = duel.lost();
        duel.world.clock.server_ms += 60_000;
        assert!(say(&mut duel, "exevo gran mas vis") > 0, "{case:?}");
        if case.3 {
            assert!(duel.lost() > lost, "{case:?}");
        } else {
            duel.assert_untouched("spell");
        }
    }
}

/// A fire field laid under the target, fresh and old.
#[test]
fn a_field_of_a_player() {
    for case in CASES {
        let mut duel = Duel::with_pack(case, ProtocolVersion::V772);
        assert_eq!(duel.use_rune(FIRE_FIELD), Ok(()), "{case:?}");
        if case.3 {
            assert!(duel.lost() > 0 && duel.has(ConditionType::Fire), "{case:?}");
        } else {
            assert_eq!(duel.lost(), 0, "{case:?}");
            assert!(!duel.has(ConditionType::Fire), "{case:?}");
        }
        let lost = duel.lost();
        // From 5 seconds on the field has no attacker (7.72), yet it stays the player's.
        duel.world.clock.server_ms += 20_000;
        duel.world.clock.round_nr += 20;
        duel.world
            .apply_magic_fields_under_creature(duel.target, TO);
        assert_eq!(duel.lost() > lost, case.3, "{case:?}");
        // His own field burns the one who laid it, whatever his level.
        duel.world
            .apply_magic_fields_under_creature(duel.attacker, TO);
        let own = duel.world.creatures.get(duel.attacker).unwrap().base();
        assert!(own.health < HEALTH, "{case:?}");
    }
}

/// A burn from a player stops hurting when one of the two is below the level.
#[test]
fn ticks_of_a_condition() {
    for case in CASES {
        let mut duel = Duel::new((1, case.1, case.2, true));
        let attacker = duel.attacker;
        duel.hit(attacker, CombatType::FirePeriodic, -70);
        assert!(duel.has(ConditionType::Fire));
        duel.world.settings.pvp.protection_level = case.0;
        for _ in 0..30 {
            duel.world.process_skills();
        }
        assert_eq!(duel.lost() > 0, case.3, "{case:?}");
    }
}

#[test]
fn summons_of_a_player() {
    let spell = |impact| MonsterSpell {
        delay: 1,
        range: 7,
        radius: 0,
        length: 0,
        spread: 0,
        min_cycle: 0,
        shape: SpellShape::Victim,
        impact,
        shoot_effect: None,
        area_effect: None,
    };
    for case in CASES {
        let mut melee = Duel::new(case);
        let summon = melee.summon();
        for round in 0..20 {
            melee.world.clock.server_ms = 10_000 + round * 3_000;
            melee.world.monster_do_attacking(summon, 2_000);
        }
        assert_eq!(melee.lost() > 0, case.3, "{case:?}");
        let target = melee.world.creatures.get(summon).unwrap().base();
        assert_eq!(target.attack_target.is_some(), case.3, "{case:?}");

        for (impact, power, ctype) in [
            (
                SpellImpact::Damage {
                    element: CombatType::Fire,
                    base: 10,
                    variation: 0,
                },
                10,
                None,
            ),
            (
                SpellImpact::Condition {
                    condition: ConditionType::Poison,
                    cycle: 20,
                    min_cycle: 6,
                },
                20,
                Some(ConditionType::Poison),
            ),
            (
                SpellImpact::Speed {
                    percent: -50,
                    variation: 0,
                    duration: 5_000,
                },
                -50,
                Some(ConditionType::Paralyze),
            ),
            (
                SpellImpact::Drunk {
                    drunkness: 120,
                    duration: 5_000,
                },
                0,
                Some(ConditionType::Drunk),
            ),
        ] {
            let mut duel = Duel::new(case);
            let summon = duel.summon();
            let spell = spell(impact);
            duel.world
                .monster_idle_apply_spell_impact(summon, duel.target, &spell, power);
            let harmed = duel.lost() > 0 || ctype.is_some_and(|c| duel.has(c));
            assert_eq!(harmed, case.3, "{case:?} {ctype:?}");
        }
    }
}

/// `doTargetCombat`, `addDamageCondition` and a condition with an owner, from any script.
#[test]
fn scripts_cannot_get_around_it() {
    let poison = |owner_guid| tfs_rust_lua::ConditionApplySpec {
        ctype: 1, // CONDITION_POISON
        cycle: 50,
        count: 3,
        max_count: 3,
        owner_guid,
        ..Default::default()
    };
    for case in CASES {
        let mut duel = Duel::new(case);
        let (a, t) = (duel.attacker.data().as_ffi(), duel.target.data().as_ffi());
        let hit = duel
            .world
            .lua_script_target_combat_health(Some(a), t, 8, -50, -50, 0);
        assert_eq!(hit.ok(), Some(case.3), "{case:?}");
        assert_eq!(duel.lost() > 0, case.3, "{case:?}");
        duel.world
            .lua_script_player_add_condition(t, poison(1001))
            .expect("addCondition");
        assert_eq!(duel.has(ConditionType::Poison), case.3, "{case:?}");
        let burn = duel
            .world
            .lua_script_add_damage_condition(a, t, 2, 1, 50, 2, 5);
        assert_eq!(burn.ok(), Some(case.3), "{case:?}");
        // Without an owner it is no attack of a player.
        duel.world
            .lua_script_player_add_condition(t, poison(0))
            .expect("addCondition");
        assert!(duel.has(ConditionType::Poison), "{case:?}");
    }
}

/// Heals, friendly conditions, monsters, own damage, attacks on a summon and gamemasters.
#[test]
fn what_stays_as_it_was() {
    let mut duel = Duel::new((LEVEL, 1, 1, false));
    let (attacker, target) = (duel.attacker, duel.target);
    let wound = |duel: &mut Duel| {
        let k = duel.world.creatures.get_mut(target).expect("t");
        k.base_mut().health = HEALTH - 100;
    };
    wound(&mut duel);
    duel.hit(attacker, CombatType::Healing, 40);
    assert_eq!(duel.lost(), 60, "a heal");

    let haste = CombatParams {
        apply_condition: Some(ActiveCondition::new(
            0,
            0,
            ConditionType::Haste,
            crate::condition::ConditionData::Speed { flat_delta: 20 },
            Some(10),
        )),
        ..CombatParams::default()
    };
    let nothing = CombatDamage {
        primary: (CombatType::Undefined, 0),
        secondary: (CombatType::Undefined, 0),
    };
    duel.world
        .combat_execute_with_stimulus(Some(attacker), target, &nothing, &haste);
    assert!(duel.has(ConditionType::Haste), "a friendly condition");

    let rat_pos = Position::new(100, 101, 7);
    ensure_walkable_tile(&mut duel.world.map, rat_pos, TEST_SYNTHETIC_GROUND_WP);
    let rat = insert_monster(&mut duel.world, "Rat", rat_pos, 100);
    assert!(duel.hit(rat, CombatType::Fire, -10) > 0, "a wild monster");
    assert!(duel.hit(target, CombatType::Fire, -10) > 0, "his own spell");

    let summon = duel.summon();
    assert!(!duel.world.protection_level_blocks(target, summon));
    assert!(!duel.world.protection_level_blocks(summon, attacker));
    assert!(duel.world.protection_level_blocks(attacker, target));

    let flags = std::collections::HashMap::from([("ignoreprotectionzone".to_string(), true)]);
    duel.world.groups = std::sync::Arc::new(tfs_rust_content::groups::GroupDatabase {
        groups: std::collections::HashMap::from([(
            6u16,
            tfs_rust_content::groups::Group {
                id: 6,
                name: "god".into(),
                access: true,
                max_depot_items: 0,
                max_vip_entries: 0,
                flags,
            },
        )]),
    });
    let gm = duel.world.creatures.player_mut(attacker).expect("gm");
    gm.group_id = 6;
    assert!(
        duel.hit(attacker, CombatType::Fire, -10) > 0,
        "a gamemaster"
    );
}

/// A refused hit does not count as an attack: the attacker may still log out and enter a
/// protection zone.
#[test]
fn refused_hits_give_no_logout_or_protection_zone_block() {
    let mut duel = Duel::new((LEVEL, 50, 49, false));
    let attacker = duel.attacker;
    for origin in [HitOrigin::Melee, HitOrigin::Ranged, HitOrigin::Condition] {
        let done = duel.world.combat_execute_with_stimulus(
            Some(attacker),
            duel.target,
            &CombatDamage {
                primary: (CombatType::Physical, 0),
                secondary: (CombatType::Physical, 0),
            },
            &CombatParams {
                origin,
                ..CombatParams::default()
            },
        );
        assert_eq!(done, 0);
        duel.assert_untouched("blow");
        let p = duel.world.creatures.player(attacker).expect("a");
        assert_eq!(p.earliest_logout_round, 0, "{origin:?}");
    }
}
