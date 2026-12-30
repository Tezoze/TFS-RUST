//! Magic-field place / step-in damage — TFS `MagicField` domain, 772 DoT outcomes.
//!
//! Domain: TFS `MagicField::onStepInField` / `MoveEvent::AddItemField` — `combat.cpp`,
//! `movement.cpp`.
//! Outcomes: 772 `DAMAGE_*_PERIODIC` → burning/poison/energy timers (`crmain.cc:582-612`,
//! `crskill.cc` TSkillBurning/Poison/Energy); field kind from items.xml `field` attr.

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::CombatType;
use tfs_rust_content::items::FieldDamageType;

use crate::combat::{CombatDamage, CombatParams};
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::refused::LogRefused;

impl GameWorld {
    /// TFS `MoveEvent::AddItemField` — apply a newly placed magic field to every creature
    /// already on the tile (`movement.cpp:672-680`).
    pub(crate) fn apply_magic_field_to_tile_creatures(
        &mut self,
        pos: Position,
        field_item_id: ItemId,
    ) {
        let Some(server_id) = self.items.get(field_item_id).map(|i| i.item_type) else {
            return;
        };
        if !self
            .items_db
            .items
            .get(&server_id)
            .is_some_and(|t| t.is_magic_field())
        {
            return;
        }
        let Some((under, targets, above)) = self.map.get_tile(pos).map(|t| {
            let body = t.body();
            (
                usize::from(body.ground.is_some()) + body.top_items().len(),
                body.creatures().to_vec(),
                body.down_items()
                    .iter()
                    .filter(|&&i| i != field_item_id)
                    .count(),
            )
        }) else {
            return;
        };
        // `CollisionEvent(Obj, Con)` meets every object of the square in its order: a harmless
        // field puffs on each that it does not hurt.
        let puffs = self.field_is_harmless(server_id);
        if puffs {
            self.puff_on(pos, under);
        }
        for cid in targets {
            self.apply_magic_field_to_creature(cid, server_id.get(), Some(field_item_id));
        }
        if puffs {
            self.puff_on(pos, above);
        }
    }

    fn puff_on(&mut self, pos: Position, times: usize) {
        for _ in 0..times {
            self.broadcast_magic_effect(pos, 3); // CONST_ME_POFF
        }
    }

    /// A field a peaceful creature laid on a non-PvP world: `Collision, IsType (Obj1,2131) ->
    /// Effect(Obj2,3)` after the rule that hurts wild monsters (`moveuse.dat`). Marked
    /// `field.skippeaceful` in the item data.
    fn field_is_harmless(&self, field: ItemTypeId) -> bool {
        self.items_db
            .items
            .get(&field)
            .and_then(|t| t.xml_attributes.get("field.skippeaceful"))
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
    }

    /// An object that lands on a square with harmless fields: each puffs.
    pub(crate) fn harmless_fields_puff_at(&mut self, pos: Position, arrived: ItemId) {
        let fields = self
            .tile_move_event_items(pos)
            .into_iter()
            .filter(|t| t.item_id != arrived && self.field_is_harmless(t.item_type))
            .count();
        self.puff_on(pos, fields);
    }

    /// Apply every magic field on `pos` to `cid` — TFS `StepInField` after a walk lands.
    pub(crate) fn apply_magic_fields_under_creature(&mut self, cid: CreatureId, pos: Position) {
        let field_items: Vec<(ItemTypeId, ItemId)> = {
            let Some(tile) = self.map.get_tile(pos) else {
                return;
            };
            let body = tile.body();
            body.down_items()
                .iter()
                .chain(body.top_items().iter())
                .filter_map(|&iid| {
                    let sid = self.items.get(iid)?.item_type;
                    self.items_db
                        .items
                        .get(&sid)
                        .filter(|t| t.is_magic_field())
                        .map(|_| (sid, iid))
                })
                .collect()
        };
        for (sid, iid) in field_items {
            self.apply_magic_field_to_creature(cid, sid.get(), Some(iid));
        }
    }

    /// Resolve field `RESPONSIBLE` / owner wire id → caster for kill credit (`moveuse.cc:1118-1123`).
    ///
    /// The caster counts only while the field is under 5 seconds old:
    /// `TOTALEXPIRETIME - CronInfo(Obj) < 5` (`moveuse.cc:1119-1124`).
    fn field_owner_attacker(&self, field_item_id: Option<ItemId>) -> Option<CreatureId> {
        let iid = field_item_id?;
        let item = self.items.get(iid)?;
        let owner = self.field_owner(iid)?;
        let total_s = self
            .items_db
            .items
            .get(&item.item_type)
            .map_or(0, |t| i64::from(t.decay_time));
        // `CronInfo` answers 0 for an object outside the cron table (`map.cc:328-329`).
        let cur_s = self
            .decay
            .remaining_ms(iid, self.decay_clock_now())
            .map_or(0, |r| {
                self.decay_clock_remaining_to_item_ms(r).div_ceil(1000) as i64
            });
        if total_s - cur_s >= 5 {
            return None;
        }
        Some(owner)
    }

    /// Who laid the field, while still in the game, however old the field is.
    pub(crate) fn field_owner(&self, field: ItemId) -> Option<CreatureId> {
        let owner_wire = self.items.get(field)?.attributes.as_ref()?.get_owner();
        (owner_wire != 0)
            .then(|| self.creature_by_wire_id(owner_wire))
            .flatten()
    }

    /// TFS `MagicField::onStepInField` — `combat.cpp:1443`.
    ///
    /// Instant `initdamage` (items.xml) then 772 `DAMAGE_*_PERIODIC` arm (`crmain.cc:582-613`).
    /// `field.cycles` is the 772 `Damage` argument (fire `/10`, energy `/20`, poison pool).
    pub(crate) fn apply_magic_field_to_creature(
        &mut self,
        target: CreatureId,
        field_server_id: u16,
        field_item_id: Option<ItemId>,
    ) {
        let Some(field_kind) = self.items_db.avoid_damage_type(ItemTypeId(field_server_id)) else {
            return;
        };
        // Meaning-harmless Trap Damage: `!IsPeaceful` else Effect poff (`moveuse.dat`;
        // `crmain.cc:900`, `crnonpl.cc:2295`). `field.skippeaceful` — not hardcoded IDs.
        // Check before race immunity so players/NPCs/summons get poff, not a silent skip.
        // A field of a player who may not harm `target` puffs the same way.
        if self.field_is_harmless(ItemTypeId(field_server_id)) && self.creature_is_peaceful(target)
            || self.field_blocked_by_protection_level(target, field_item_id)
        {
            if let Some(pos) = self.creatures.get(target).map(|c| c.base().position) {
                self.broadcast_magic_effect(pos, 3); // CONST_ME_POFF
            }
            return;
        }
        // `TCreature::Damage` returns 0 at once for a dead creature or an NPC
        // (`crmain.cc:487-489`): no damage effects, but the poison rule's own
        // `Effect(Obj2,9)` still runs (`moveuse.dat` "Trap Damage").
        let inert = self
            .creatures
            .get(target)
            .is_some_and(|k| k.base().is_dead || matches!(k, CreatureKind::Npc(_)));
        if inert {
            self.show_field_animation(target, field_kind);
            return;
        }
        let attrs = self
            .items_db
            .items
            .get(&ItemTypeId(field_server_id))
            .map(|t| &t.xml_attributes);
        let init_damage = attrs
            .and_then(|a| a.get("field.initdamage"))
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0)
            .abs();
        if self.creature_immune_to_field(target, field_kind) {
            // `Damage` blocks the owner's logout before it looks at the race.
            if let Some(owner) = self.field_owner_attacker(field_item_id)
                && self.creatures.contains_key(owner)
            {
                self.damage_attacker_block(owner, target);
            }
            // The "Trap Damage" actions still run on an immune race: the periodic
            // `Damage` returns 0 silently (`crmain.cc:582-613`), the poison rings
            // `Effect(Obj2,9)` still show, and the instant hit shows EFFECT_BLOCK_HIT
            // (`crmain.cc:616-621`).
            if field_kind != FieldDamageType::Poison
                && init_damage > 0
                && let Some(pos) = self.creatures.get(target).map(|c| c.base().position)
            {
                self.broadcast_magic_effect(pos, 4); // EFFECT_BLOCK_HIT
            }
            // After the spark: the client draws the later effect below the earlier one.
            self.show_field_animation(target, field_kind);
            return;
        }
        let cycles = attrs
            .and_then(|a| a.get("field.cycles"))
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0)
            .abs();

        let instant_combat = match field_kind {
            FieldDamageType::Fire => CombatType::Fire,
            FieldDamageType::Energy => CombatType::Energy,
            FieldDamageType::Poison => CombatType::Earth,
        };

        // items.xml `field.cycles` is the 772 `Damage` argument to `DAMAGE_*_PERIODIC`
        // (`crmain.cc:600,610`): fire `SetTimer(SKILL_BURNING, Damage/10)`, energy
        // `SetTimer(SKILL_ENERGY, Damage/20)`, poison `SetTimer(SKILL_POISON, Damage)`.
        // Stock pack: fire 70 → Cycle 7, energy 25 → Cycle 1, poison 100 → pool 100.
        // Do **not** multiply fire/energy by 10/20 — that treated cycles as Event count
        // and made energy tick 25 times (~4 min) instead of once.
        let (periodic, strength) = match field_kind {
            FieldDamageType::Fire => {
                let interval = self.mechanics.profile.conditions.fire.ticks.max(1);
                let damage = if cycles > 0 {
                    cycles
                } else {
                    interval.saturating_mul(10).max(10)
                };
                (CombatType::FirePeriodic, damage)
            }
            FieldDamageType::Energy => {
                let interval = self.mechanics.profile.conditions.energy.ticks.max(1);
                let damage = if cycles > 0 {
                    cycles
                } else {
                    interval.saturating_mul(20).max(20)
                };
                (CombatType::EnergyPeriodic, damage)
            }
            FieldDamageType::Poison => {
                let rank = if cycles > 0 { cycles } else { 1 };
                (CombatType::PoisonPeriodic, rank.max(1))
            }
        };
        let params = CombatParams {
            origin: crate::combat::HitOrigin::Condition,
            full_player_damage: self.mechanics.profile.fields_hit_players_in_full,
            ..Default::default()
        };
        let attacker = self.field_owner_attacker(field_item_id);
        let _ = self.combat_execute_with_stimulus(
            attacker,
            target,
            &CombatDamage {
                primary: (periodic, -strength),
                secondary: (CombatType::Undefined, 0),
            },
            &params,
        );

        // `moveuse.dat` "Trap Damage" collisions run the periodic `Damage` first
        // (timer, state, logout block), then the instant hit, e.g. fire field 2123:
        // `Damage(Obj1,Obj2,64,70), Damage(Obj1,Obj2,4,20)`.
        if self.creatures.get(target).is_none_or(|k| k.base().is_dead) {
            return;
        }
        // Poison fields 2121/2127/2134: `Damage(Obj1,Obj2,32,100), Effect(Obj2,9)`
        // (`moveuse.dat` "Trap Damage"): the green rings follow the poison pool.
        if field_kind == FieldDamageType::Poison {
            self.show_field_animation(target, field_kind);
        }
        let health = |world: &Self| world.creatures.get(target).map(|k| k.base().health);
        let before = health(self);
        if init_damage > 0 {
            let attacker = self.field_owner_attacker(field_item_id);
            let damage = CombatDamage {
                primary: (instant_combat, -(init_damage)),
                secondary: (CombatType::Undefined, 0),
            };
            self.combat_execute_with_stimulus(attacker, target, &damage, &params);
        }
        // A hit that takes health shows the animation itself (`crmain.cc:744-754`).
        if field_kind != FieldDamageType::Poison && health(self) == before {
            self.show_field_animation(target, field_kind);
        }
    }

    /// The field's animation on `target`. Poison fields show it at every step
    /// (`Effect(Obj2,9)`), fire and energy fields only up to 7.5
    /// (`MechanicsProfile::fields_always_animate`).
    fn show_field_animation(&mut self, target: CreatureId, kind: FieldDamageType) {
        let effect = match kind {
            FieldDamageType::Poison => 9,
            _ if !self.mechanics.profile.fields_always_animate => return,
            FieldDamageType::Fire => 16,
            FieldDamageType::Energy => 12,
        };
        if let Some(pos) = self.creatures.get(target).map(|c| c.base().position) {
            self.broadcast_magic_effect(pos, effect);
        }
    }

    fn creature_immune_to_field(&self, cid: CreatureId, kind: FieldDamageType) -> bool {
        match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => match kind {
                FieldDamageType::Fire => m.immunity_fire,
                FieldDamageType::Poison => m.immunity_poison,
                FieldDamageType::Energy => m.immunity_energy,
            },
            Some(CreatureKind::Npc(_)) => true,
            _ => false,
        }
    }

    /// C2 — Check if `cid` is standing on a magic field of the given damage type.
    /// 772 `TSkillPoison/Burning/Energy::Event` scans `GetFirstObject(pos)` for AVOID items
    /// with matching `AVOIDDAMAGETYPES` (`crskill.cc:1032-1044,1065-1075,1091-1101`).
    pub(crate) fn creature_standing_on_field(
        &self,
        cid: CreatureId,
        kind: FieldDamageType,
    ) -> bool {
        let Some(creature) = self.creatures.get(cid) else {
            return false;
        };
        let pos = creature.base().position;
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        body.down_items()
            .iter()
            .chain(body.top_items().iter())
            .any(|&iid| {
                let Some(sid) = self.items.get(iid).map(|i| i.item_type) else {
                    return false;
                };
                self.items_db.avoid_damage_type(sid) == Some(kind)
            })
    }

    /// Remove replaceable MAGICFIELD items on `pos` before placing another — TFS
    /// `Tile::addThing` (`tile.cpp:917-938`) / 772 `CreateField` (`magic.cc:1034-1041`).
    pub(crate) fn remove_replaceable_magic_fields_on_tile(&mut self, pos: Position) {
        let existing: Vec<_> = self.map.get_tile(pos).map_or_default(|t| {
            t.body()
                .down_items()
                .iter()
                .chain(t.body().top_items().iter())
                .copied()
                .collect::<Vec<_>>()
        });
        for iid in existing {
            let Some(sid) = self.items.get(iid).map(|i| i.item_type) else {
                continue;
            };
            let Some(t) = self.items_db.items.get(&sid) else {
                continue;
            };
            if !t.is_magic_field() {
                continue;
            }
            // Default replaceable when unset — matches TFS fire/poison/energy fields.
            let replaceable = t
                .xml_attributes
                .get("replacemagicfields")
                .is_none_or(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            if replaceable {
                self.internal_remove_item_from_tile(pos, iid, u16::MAX)
                    .log_refused();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::creature::Monster;
    use crate::cylinder::CylinderFlags;
    use crate::game_world::GameWorld;
    use crate::item::Item;
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
        insert_player, test_player,
    };
    use std::sync::Arc;
    use tfs_rust_common::enums::ConditionType;
    use tfs_rust_content::otb::ItemType;

    fn register_fire_field(
        world: &mut GameWorld,
        server_id: ItemTypeId,
        initdamage: &str,
        cycles: &str,
        skippeaceful: Option<&str>,
    ) {
        let mut db = (*world.items_db).clone();
        let mut it = ItemType {
            server_id: server_id.get(),
            type_tag: 6,
            flags: 1 << 2, // FLAG_BLOCK_PATHFIND, `Avoid` in objects.srv
            ..Default::default()
        };
        it.xml_attributes.insert("field".into(), "fire".into());
        it.xml_attributes
            .insert("field.initdamage".into(), initdamage.into());
        it.xml_attributes
            .insert("field.cycles".into(), cycles.into());
        if let Some(v) = skippeaceful {
            it.xml_attributes
                .insert("field.skippeaceful".into(), v.into());
        }
        db.items.insert(server_id, it);
        world.items_db = Arc::new(db);
    }

    fn has_fire(world: &GameWorld, cid: CreatureId) -> bool {
        world.creatures.get(cid).is_some_and(|c| {
            c.base()
                .active_conditions
                .iter()
                .any(|cond| cond.ctype == ConditionType::Fire)
        })
    }

    fn place_field(world: &mut GameWorld, pos: Position, server_id: ItemTypeId) {
        let iid = world.items.insert(Item::new_single(server_id));
        world
            .internal_add_item_to_tile(pos, iid, CylinderFlags::NONE)
            .expect("place fire field");
    }

    fn hp(world: &GameWorld, cid: CreatureId) -> i32 {
        world.creatures.get(cid).unwrap().base().health
    }

    /// Damage a player takes from another player's field: `(first hit, first tick)`.
    /// `age_s` is how long ago the field was cast.
    fn pvp_field_damage(kind: &str, init: &str, cycles: &str, age_s: u32) -> (i32, i32) {
        pvp_field_damage_in(kind, init, cycles, age_s, false).0
    }

    /// The same with the 7.4 rule on or off, and whether the caster got the credit for the tick.
    fn pvp_field_damage_in(
        kind: &str,
        init: &str,
        cycles: &str,
        age_s: u32,
        in_full: bool,
    ) -> ((i32, i32), bool) {
        use crate::item::attributes::ItemAttributes;
        use crate::login_out::creature_wire_id;

        const FIELD: ItemTypeId = ItemTypeId(1487);
        let mut world = beat_driven_test_world();
        world.mechanics.profile.fields_hit_players_in_full = in_full;
        register_fire_field(&mut world, FIELD, init, cycles, None);
        let mut db = (*world.items_db).clone();
        let it = db.items.get_mut(&FIELD).expect("field type");
        it.xml_attributes.insert("field".into(), kind.into());
        // The item below is outside the decay table, so `CronInfo` answers 0 and the
        // field's age is its whole duration.
        it.decay_time = age_s;
        world.items_db = Arc::new(db);

        let vpos = Position::new(100, 100, 7);
        let apos = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, vpos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, apos, TEST_SYNTHETIC_GROUND_WP);

        let attacker = insert_player(&mut world, test_player("Caster", apos));
        let mut victim_p = test_player("Victim", vpos);
        victim_p.base.health = 500;
        victim_p.base.max_health = 500;
        let victim = insert_player(&mut world, victim_p);

        let mut item = Item::new_single(FIELD);
        if let Some(kind) = world.creatures.get(attacker) {
            item.attributes
                .get_or_insert_with(|| Box::new(ItemAttributes::new()))
                .set_owner(creature_wire_id(attacker, kind));
        }
        let iid = world.items.insert(item);

        world.apply_magic_field_to_creature(victim, FIELD.get(), Some(iid));
        let after_hit = hp(&world, victim);
        let tick = (0..20)
            .find_map(|_| {
                world.process_skills();
                let lost = after_hit - hp(&world, victim);
                (lost > 0).then_some(lost)
            })
            .expect("the field's condition must tick");
        let credited = world.creatures.get(victim).unwrap().base().last_hit_by == Some(attacker);
        ((500 - after_hit, tick), credited)
    }

    /// A field under 5 seconds old acts for its caster (`moveuse.cc:1118-1123`), so between
    /// players the instant hit and the ticks are halved, rounded up (`crmain.cc:497-501`,
    /// `crskill.cc:1031,1064,1090`). Checked against the original 7.72 binary.
    #[test]
    fn fresh_field_damage_is_halved_between_players() {
        assert_eq!(pvp_field_damage("fire", "20", "70", 4), (10, 5));
        assert_eq!(pvp_field_damage("energy", "30", "25", 4), (15, 13));
    }

    /// From 5 seconds on the field has no attacker: full damage.
    #[test]
    fn old_field_damage_is_full_between_players() {
        assert_eq!(pvp_field_damage("fire", "20", "70", 5), (20, 10));
        assert_eq!(pvp_field_damage("energy", "30", "25", 5), (30, 25));
    }

    /// Poison has no instant hit; its ticks are halved the same way.
    #[test]
    fn poison_field_ticks_are_halved_between_players_only_while_fresh() {
        let (hit, full) = pvp_field_damage("poison", "0", "100", 5);
        assert_eq!(hit, 0);
        assert!(full > 1, "the pool of 100 must tick for more than 1");
        assert_eq!(
            pvp_field_damage("poison", "0", "100", 4),
            (0, (full + 1) / 2)
        );
    }

    /// 7.4: a fresh field hurts players in full, and so do its ticks. The caster still counts
    /// as the attacker.
    #[test]
    fn a_7_4_field_hits_players_in_full_and_credits_the_caster() {
        for (kind, init, cycles) in [
            ("fire", "20", "70"),
            ("energy", "30", "25"),
            ("poison", "0", "100"),
        ] {
            let old = pvp_field_damage(kind, init, cycles, 5);
            assert_eq!(
                pvp_field_damage_in(kind, init, cycles, 4, true),
                (old, true),
                "{kind}"
            );
        }
    }

    /// 7.4: only fields hurt in full. A burn from a player that is no field, as from the soulfire
    /// rune, stays halved, even when it replaces the burn of a field.
    #[test]
    fn a_7_4_burn_without_a_field_stays_halved() {
        let mut world = beat_driven_test_world();
        world.mechanics.profile.fields_hit_players_in_full = true;
        let vpos = Position::new(100, 100, 7);
        let apos = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, vpos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, apos, TEST_SYNTHETIC_GROUND_WP);
        let attacker = insert_player(&mut world, test_player("Caster", apos));
        let mut victim_p = test_player("Victim", vpos);
        victim_p.base.health = 500;
        victim_p.base.max_health = 500;
        let victim = insert_player(&mut world, victim_p);
        for full_player_damage in [true, false] {
            world.combat_execute_with_stimulus(
                Some(attacker),
                victim,
                &CombatDamage {
                    primary: (CombatType::FirePeriodic, -70),
                    secondary: (CombatType::Undefined, 0),
                },
                &CombatParams {
                    full_player_damage,
                    ..Default::default()
                },
            );
        }
        for _ in 0..9 {
            world.process_skills();
        }
        assert_eq!(hp(&world, victim), 495);
    }

    /// The effects a watching player sees when `victim` steps on a field of `kind`.
    fn step_effects(rule: bool, kind: &str, prepare: impl Fn(&mut Monster)) -> Vec<u8> {
        const FIELD: ItemTypeId = ItemTypeId(1487);
        let mut world = beat_driven_test_world();
        world.mechanics.profile.fields_always_animate = rule;
        register_fire_field(&mut world, FIELD, "20", "70", None);
        let mut db = (*world.items_db).clone();
        let it = db.items.get_mut(&FIELD).expect("field type");
        it.xml_attributes.insert("field".into(), kind.into());
        if kind == "poison" {
            it.xml_attributes
                .insert("field.initdamage".into(), "0".into());
        }
        world.items_db = Arc::new(db);

        let pos = Position::new(100, 100, 7);
        let watcher_pos = Position::new(102, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, watcher_pos, TEST_SYNTHETIC_GROUND_WP);
        let monster = insert_monster(&mut world, "Rat", pos, 200);
        prepare(world.creatures.monster_mut(monster).unwrap());
        world.map.register_creature_at(pos, monster);
        let conn = tfs_rust_common::ConnId(1);
        let watcher = test_player("Watcher", watcher_pos);
        crate::test_support::insert_spectator_player(&mut world, conn, watcher);
        world.sessions.outgoing.clear();

        world.apply_magic_field_to_creature(monster, FIELD.get(), None);
        world.sessions.outgoing[&conn]
            .iter()
            .filter(|p| p.len() == 7 && p[0] == 0x83)
            .map(|p| p[6])
            .collect()
    }

    /// kay: up to 7.5 fire and energy fields show their animation "on step, regardless of damage";
    /// the spark of an immune monster stays (docs/740.md).
    #[test]
    fn a_7_4_field_animates_under_an_immune_monster() {
        let immune = |m: &mut Monster| {
            m.immunity_fire = true;
            m.immunity_energy = true;
            m.immunity_poison = true;
        };
        assert_eq!(step_effects(true, "fire", immune), [4, 16]);
        assert_eq!(step_effects(true, "energy", immune), [4, 12]);
        assert_eq!(step_effects(false, "fire", immune), [4]);
        assert_eq!(step_effects(false, "energy", immune), [4]);
        for rule in [true, false] {
            assert_eq!(step_effects(rule, "poison", immune), [9]);
        }
    }

    /// A mana shield takes the damage and shows its own effect; the animation comes with it.
    #[test]
    fn a_7_4_field_animates_under_a_mana_shield() {
        use crate::condition::{ActiveCondition, ConditionData};

        const FIELD: ItemTypeId = ItemTypeId(1487);
        for (rule, animations) in [(true, 1), (false, 0)] {
            let mut world = beat_driven_test_world();
            world.mechanics.profile.fields_always_animate = rule;
            register_fire_field(&mut world, FIELD, "20", "70", None);
            let mut hero = test_player("Hero", Position::new(100, 100, 7));
            hero.mana = 100;
            hero.max_mana = 100;
            hero.base.active_conditions.push(
                ActiveCondition::new(
                    0,
                    0,
                    ConditionType::ManaShield,
                    ConditionData::Generic { ticks: 0 },
                    Some(1),
                )
                .with_skill_timer(200, 200),
            );
            let conn = tfs_rust_common::ConnId(1);
            let hero = crate::test_support::insert_spectator_player(&mut world, conn, hero);
            let before = hp(&world, hero);
            world.sessions.outgoing.clear();
            world.apply_magic_field_to_creature(hero, FIELD.get(), None);
            assert_eq!(hp(&world, hero), before, "the shield takes it");
            let shown = world.sessions.outgoing[&conn]
                .iter()
                .filter(|p| p.len() == 7 && p[0] == 0x83 && p[6] == 16)
                .count();
            assert_eq!(shown, animations);
        }
    }

    /// A hit that takes health already shows the animation: it is not shown twice.
    #[test]
    fn a_7_4_field_that_hurts_animates_once() {
        for rule in [true, false] {
            assert_eq!(step_effects(rule, "fire", |_| {}), [16]);
            assert_eq!(step_effects(rule, "energy", |_| {}), [12]);
        }
    }

    /// Opt-in skip: a 1487-style field without skippeaceful still hits a player.
    #[test]
    fn fire_field_without_skippeaceful_hits_player() {
        let mut world = beat_driven_test_world();
        register_fire_field(&mut world, ItemTypeId(1487), "20", "70", None);

        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let player = insert_player(&mut world, test_player("Hero", pos));
        world.map.register_creature_at(pos, player);
        let hp_before = hp(&world, player);

        place_field(&mut world, pos, ItemTypeId(1487));

        assert!(hp(&world, player) < hp_before, "initdamage must hit player");
        assert!(has_fire(&world, player), "fire condition must start");
    }

    /// Meaning-harmless fields skip peaceful creatures; wild monsters still take the hit.
    #[test]
    fn skippeaceful_field_skips_player_hits_wild_monster() {
        let mut world = beat_driven_test_world();
        register_fire_field(&mut world, ItemTypeId(1500), "20", "70", Some("1"));

        let ppos = Position::new(100, 100, 7);
        let mpos = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);

        let player = insert_player(&mut world, test_player("Hero", ppos));
        world.map.register_creature_at(ppos, player);
        let php_before = hp(&world, player);

        let monster = insert_monster(&mut world, "Rat", mpos, 200);
        let mhp_before = hp(&world, monster);

        place_field(&mut world, ppos, ItemTypeId(1500));
        assert_eq!(
            hp(&world, player),
            php_before,
            "peaceful skip: HP unchanged"
        );
        assert!(
            !has_fire(&world, player),
            "peaceful skip: no Fire condition"
        );

        place_field(&mut world, mpos, ItemTypeId(1500));
        assert!(
            hp(&world, monster) < mhp_before || has_fire(&world, monster),
            "wild monster must take initdamage and/or Fire condition"
        );
    }

    /// Player summons are peaceful (`crnonpl.cc:2295`) and skip skippeaceful fields.
    #[test]
    fn skippeaceful_field_skips_player_summon() {
        let mut world = beat_driven_test_world();
        register_fire_field(&mut world, ItemTypeId(1500), "20", "70", Some("1"));

        let ppos = Position::new(100, 100, 7);
        let spos = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, spos, TEST_SYNTHETIC_GROUND_WP);

        let player = insert_player(&mut world, test_player("Hero", ppos));
        world.map.register_creature_at(ppos, player);
        let summon = insert_monster(&mut world, "Rat", spos, 200);
        if let Some(m) = world.creatures.monster_mut(summon) {
            m.base.master = Some(player);
        }
        let hp_before = hp(&world, summon);

        place_field(&mut world, spos, ItemTypeId(1500));
        assert_eq!(hp(&world, summon), hp_before, "player summon: HP unchanged");
        assert!(
            !has_fire(&world, summon),
            "player summon: no Fire condition"
        );
    }

    /// Native searing path: initdamage 300 + fire cycles 10 (`moveuse.dat` Damage(4,300)+Damage(64,10)).
    #[test]
    fn searing_field_init_and_cycles_hit_monster() {
        let mut world = beat_driven_test_world();
        register_fire_field(&mut world, ItemTypeId(1506), "300", "10", None);

        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let monster = insert_monster(&mut world, "Rat", pos, 200);
        if let Some(c) = world.creatures.get_mut(monster) {
            c.base_mut().health = 500;
            c.base_mut().max_health = 500;
        }
        let hp_before = hp(&world, monster);

        place_field(&mut world, pos, ItemTypeId(1506));

        assert!(hp(&world, monster) < hp_before, "initdamage 300 must hit");
        assert!(has_fire(&world, monster), "fire cycles must start");
    }
}
