//! Monster spell casting from idle: target, spell area, impact and fields
//! (`TMonster::IdleStimulus` spell arm, `crnonpl.cc:2572`; `CreateField`).

use crate::combat::{CombatDamage, CombatParams, disc_offsets};
use crate::condition::{ActiveCondition, ConditionData};
use crate::creature::{
    CreatureBase, CreatureKind, MonsterFieldType, MonsterSpell, SpellImpact, SpellShape,
    creature_immune_paralyze, drunk_power_from_xml, duration_ms_to_rounds, speed_mdact,
};
use crate::cylinder::CylinderFlags;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::item::Item;
use crate::item::attributes::ItemAttributes;
use crate::login_out::creature_wire_id;
use slotmap::Key;
use tfs_rust_common::Position;
use tfs_rust_common::enums::{CombatType, ConditionType, Direction, WorldType};

impl GameWorld {
    /// Resolve cast target — 772 `this->Target` (`crnonpl.cc:2572`).
    /// Rust: `follow_target` = C++ Target; `attack_target` = Combat.AttackDest (melee only).
    fn monster_cast_target_id(base: &CreatureBase) -> Option<CreatureId> {
        base.follow_target
    }

    /// Tile set for a spell shape — `crnonpl.cc:2627`; shape spell bodies in `magic.cc`.
    ///
    /// - `Angle`: 772 `AngleShapeSpell` (`magic.cc:550`) — forward cone by **caster direction**
    ///   (`Forward=1..=length`, `Across = ±Forward*spread/90`), NOT a target-vector line.
    /// - `Destination`: 772 `DestinationShapeSpell` → `CircleShapeSpell` at victim tile
    ///   (`magic.cc:537`) — circle of `radius` around the target.
    /// - `Origin`: 772 `OriginShapeSpell` (`magic.cc:503`) — circle of `radius` around caster.
    pub(crate) fn monster_idle_spell_tiles(
        spell: &MonsterSpell,
        caster_pos: Position,
        caster_dir: Direction,
        target_pos: Position,
    ) -> Vec<Position> {
        let clamp = |x: i32, y: i32| {
            Position::new(
                x.clamp(0, i32::from(u16::MAX)) as u16,
                y.clamp(0, i32::from(u16::MAX)) as u16,
                caster_pos.z,
            )
        };
        match spell.shape {
            SpellShape::Actor => vec![caster_pos],
            SpellShape::Victim => vec![target_pos],
            SpellShape::Destination | SpellShape::Origin => {
                let center = match spell.shape {
                    SpellShape::Destination => target_pos,
                    SpellShape::Actor
                    | SpellShape::Victim
                    | SpellShape::Origin
                    | SpellShape::Angle => caster_pos,
                };
                // 772 `ExecuteCircleSpell` (`magic.cc:459`) iterates `Circle[0..=R]` from
                // `circles.dat` — a proper disc, NOT a Chebyshev square. Reuse the baked
                // `disc_offsets` (verified vs `circles.dat` / 1098 `setupArea`).
                disc_offsets(spell.radius.max(0) as usize)
                    .into_iter()
                    .map(|(dx, dy)| clamp(i32::from(center.x) + dx, i32::from(center.y) + dy))
                    .collect()
            }
            SpellShape::Angle => {
                // 772 `AngleShapeSpell` — `magic.cc:550-588`. Walks forward `length` steps in
                // the caster's facing direction, spreading `±Forward*Angle/90` across.
                // TFS data-pack `spread` maps to 772 `Angle` as `spread * 10`
                // (dragon.xml `spread=3` ↔ dragon.mon `Angle(30,8,7)`; demon `spread=0` ↔ `Angle(0,8,…)`).
                let mut tiles = Vec::new();
                let range = spell.length.max(0);
                let angle = spell.spread.max(0) * 10;
                let (fx, fy) = match caster_dir {
                    Direction::North => (0, -1),
                    Direction::East => (1, 0),
                    Direction::South => (0, 1),
                    Direction::West => (-1, 0),
                    // Non-cardinal facing: fall back to longest-axis step (rare for monsters).
                    Direction::NorthEast => (1, -1),
                    Direction::SouthEast => (1, 1),
                    Direction::SouthWest => (-1, 1),
                    Direction::NorthWest => (-1, -1),
                };
                // Across axis: 7.72 `AngleShapeSpell` (`magic.c`) adds `j` to x when facing
                // north or south and to y when facing east or west.
                let (ax, ay) = if fx == 0 || fy == 0 {
                    if fx == 0 { (1, 0) } else { (0, 1) }
                } else {
                    (-fy, fx)
                };
                for forward in 1..=range {
                    let half = (forward * angle) / 90;
                    for across in -half..=half {
                        let x = i32::from(caster_pos.x) + fx * forward + ax * across;
                        let y = i32::from(caster_pos.y) + fy * forward + ay * across;
                        tiles.push(clamp(x, y));
                    }
                }
                tiles
            }
        }
    }

    /// C++ CASTING block — `crnonpl.cc:2521-2667`.
    pub(super) fn monster_idle_try_casting(&mut self, cid: CreatureId) {
        let (spell_len, cast_target) = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) if !m.spells.is_empty() => {
                (m.spells.len(), Self::monster_cast_target_id(&m.base))
            }
            _ => return,
        };
        // `machineGun` falls through. `round` returns here without drawing delay rolls.
        if !self.monster_spell_round_allows_cast(cid) {
            return;
        }
        // Attack + defense spells are merged at spawn (`combat_from_monster_type`, audit IDLE-1).
        // 772 CASTING (`crnonpl.cc:2521-2667`): Target may be 0 — the loop still runs,
        // consuming delay + flee rolls for every spell. Non-aggressive spells (Healing)
        // pass the `!isAggressive()` gate and cast on self; aggressive spells skip
        // (`crnonpl.cc:2682`: `!isAggressive() || (Target != 0 && Target != Master)`).
        let target_id = cast_target;

        for spell_idx in 0..spell_len {
            let Some(spell) = self.creatures.get(cid).and_then(|k| match k {
                CreatureKind::Monster(m) => m.spells.get(spell_idx).cloned(),
                CreatureKind::Player(_) | CreatureKind::Npc(_) => None,
            }) else {
                break;
            };
            if spell.delay <= 0 || self.parity_rand_mod(spell.delay as u32) != 0 {
                continue;
            }
            // `IsFleeing()` is asked per spell: a heal earlier in this loop can end it.
            let fleeing = self
                .creatures
                .get(cid)
                .is_some_and(|k| matches!(k, CreatureKind::Monster(m) if m.is_fleeing()));
            if fleeing && self.parity_random(1, 3) != 1 {
                continue;
            }

            // 772 builds the impact (with its `ComputeDamage` roll) and casts the shape
            // (`crnonpl.cc:2603-2760`) — see `monster/cast.rs`.
            self.monster_cast_spell(cid, &spell, target_id);

            // C++ CASTING (`crnonpl.cc:2521-2667`) has **no** `break` — every spell whose delay/flee
            // gates pass is evaluated and cast in the same idle, and each spell's delay roll is drawn
            // regardless (audit Finding 2). Stopping after the first cast desyncs the glibc stream.
        }
    }

    /// 772 `TImpact::handleCreature` for one victim. `power` is the value the impact was
    /// built with (`ComputeDamage`, drawn once per cast in `monster_cast_power`).
    pub(crate) fn monster_idle_apply_spell_impact(
        &mut self,
        caster_id: CreatureId,
        target_id: CreatureId,
        spell: &MonsterSpell,
        power: i32,
    ) {
        if tracing::enabled!(target: "chase", tracing::Level::TRACE)
            && let Some(m) = self.creatures.monster(caster_id)
        {
            let spell_label = match &spell.impact {
                SpellImpact::Damage { .. } => "damage".into(),
                SpellImpact::Condition { condition, .. } => format!("condition:{condition:?}"),
                SpellImpact::Healing { .. } => "healing".into(),
                SpellImpact::Speed { .. } => "speed".into(),
                SpellImpact::Field { .. } => "field".into(),
                SpellImpact::Summon { race, .. } => format!("summon:{race}"),
                SpellImpact::Drunk { .. } => "drunk".into(),
                SpellImpact::Outfit { .. } => "outfit".into(),
                SpellImpact::Invisible { .. } => "invisible".into(),
                SpellImpact::Strength { .. } => "strength".into(),
            };
            let shape = match spell.shape {
                SpellShape::Victim => "victim",
                SpellShape::Actor => "actor",
                SpellShape::Origin => "origin",
                SpellShape::Destination => "destination",
                SpellShape::Angle => "angle",
            };
            tracing::trace!(
                target: "chase",
                event = "spell_cast",
                tick = self.chase_trace_tick(),
                id = caster_id.data().as_ffi(),
                name = m.base.name.as_str(),
                spell = spell_label.as_str(),
                target_id = target_id.data().as_ffi(),
                shape,
                range = spell.range,
            );
        }

        // A player's summon, that is: wild monsters are not peaceful.
        let harmful = match &spell.impact {
            SpellImpact::Damage { .. }
            | SpellImpact::Condition { .. }
            | SpellImpact::Drunk { .. } => true,
            SpellImpact::Speed { .. } | SpellImpact::Strength { .. } => power < 0,
            SpellImpact::Field { .. }
            | SpellImpact::Healing { .. }
            | SpellImpact::Summon { .. }
            | SpellImpact::Outfit { .. }
            | SpellImpact::Invisible { .. } => false,
        };
        if harmful && self.harm_passes_by(caster_id, target_id) {
            return;
        }

        match &spell.impact {
            SpellImpact::Condition { condition, .. } => {
                // `TDamageImpact::handleCreature` skips the actor (`magic.cc:143`).
                if caster_id == target_id {
                    return;
                }
                let strength = power;
                // 772 condition spells arm via `DAMAGE_*_PERIODIC` (`crmain.cc:582-613`).
                let periodic = match condition {
                    ConditionType::Poison => CombatType::PoisonPeriodic,
                    ConditionType::Fire => CombatType::FirePeriodic,
                    ConditionType::Energy => CombatType::EnergyPeriodic,
                    _ => {
                        // The elements and their conditions came with 8.1.
                        if strength <= 0 || !self.mechanics.profile.elemental_conditions {
                            return;
                        }
                        let cond = crate::condition::elemental_from_total(*condition, strength);
                        let params = CombatParams {
                            origin: crate::combat::HitOrigin::Spell,
                            primary_type: CombatType::Physical,
                            dispel: None,
                            apply_condition: Some(cond),
                            armor: None,
                            full_player_damage: false,
                        };
                        let _ = self.combat_execute_with_stimulus(
                            Some(caster_id),
                            target_id,
                            &CombatDamage {
                                primary: (CombatType::Physical, 0),
                                secondary: (CombatType::Physical, 0),
                            },
                            &params,
                        );
                        return;
                    }
                };
                let _ = self.combat_execute_with_stimulus(
                    Some(caster_id),
                    target_id,
                    &CombatDamage {
                        primary: (periodic, -strength),
                        secondary: (CombatType::Undefined, 0),
                    },
                    &CombatParams::default(),
                );
            }
            SpellImpact::Damage { element, .. } => {
                // `TDamageImpact::handleCreature` skips the actor (`magic.cc:143`).
                if caster_id == target_id {
                    return;
                }
                let mut dmg = power.max(0);
                // 772 CASTING `TDamageImpact(..., AllowDefense=true)` (`crnonpl.cc:2592`) —
                // physical always subtracts GetDefendDamage then armor (`magic.cc:147-151`).
                // H1 — armor is now passed via `CombatParams` for the shared path.
                let mut physical_armor: Option<i32> = None;
                if *element == CombatType::Physical
                    && dmg > 0
                    && let Some(target_pos) = self.creatures.get(target_id).map(|k| k.position())
                {
                    let (post_def, armor) =
                        self.mitigate_physical_spell_damage(target_id, target_pos, dmg, true, true);
                    dmg = post_def;
                    physical_armor = armor;
                }
                let params = CombatParams {
                    primary_type: *element,
                    armor: physical_armor,
                    ..CombatParams::default()
                };
                // `combat_execute_with_stimulus` sends what `TCreature::Damage` sends.
                self.combat_execute_with_stimulus(
                    Some(caster_id),
                    target_id,
                    &CombatDamage {
                        primary: (*element, -dmg),
                        secondary: (CombatType::Physical, 0),
                    },
                    &params,
                );
            }
            SpellImpact::Healing { .. } => {
                // 772 `THealingImpact::handleCreature` (`magic.cc:191-208`): a living victim gets
                // `SKILL_HITPOINTS->Change(Power)`. `TSkillHitpoints::Set` (`crskill.cc:679`)
                // sends player data and announces the health bar even when nothing changed
                // (full hit points). Then paralyze is removed.
                let Some((hp_before, max_hp)) = self
                    .creatures
                    .get(target_id)
                    .map(|k| (k.base().health, k.base().max_health))
                else {
                    return;
                };
                if power < 0 || hp_before <= 0 {
                    return;
                }
                let power = self.script_heal(Some(caster_id), target_id, power);
                let Some(hp_before) = self.creatures.get(target_id).map(|k| k.base().health) else {
                    return;
                };
                let hp_after = hp_before.saturating_add(power).min(max_hp);
                if let Some(kind) = self.creatures.get_mut(target_id) {
                    kind.base_mut().health = hp_after;
                }
                self.damage_announce_hitpoints(target_id);
                self.clear_paralyze_after_heal_spell(target_id, hp_before);
            }
            SpellImpact::Speed { duration, .. } => {
                // 772 `TSpeedImpact` (`magic.cc:226-250`): MDAct from Go Act. A slow needs
                // `IsAggressionValid`, which refuses the actor itself (`magic.cc:90`).
                let rolled_pct = power;
                if rolled_pct < 0 && caster_id == target_id {
                    return;
                }
                let go_act = self
                    .creatures
                    .get(target_id)
                    .map_or(0, |k| k.base().base_speed);
                let flat_delta = speed_mdact(go_act, rolled_pct);
                let ctype = if flat_delta >= 0 {
                    ConditionType::Haste
                } else {
                    ConditionType::Paralyze
                };
                // 772 `NoParalyze` — skip paralyze only; haste still applies (`crmain.cc:1515`).
                if ctype == ConditionType::Paralyze
                    && self
                        .creatures
                        .get(target_id)
                        .is_some_and(creature_immune_paralyze)
                {
                    return;
                }
                let cond = ActiveCondition {
                    id: 0,
                    sub_id: 0,
                    ctype,
                    data: ConditionData::Speed { flat_delta },
                    // `SetTimer(SKILL_GO_STRENGTH, Duration, 1, 1, -1)` (`magic.cc:249`):
                    // Cycle = duration in seconds, Count = MaxCount = 1.
                    timer_rounds_left: duration_ms_to_rounds(*duration),
                    skill_count: 1,
                    skill_max_count: 1,
                    non_lethal: false,
                    full_player_damage: false,
                };
                // `SetMDAct` replaces any haste or slow (one `SKILL_GO_STRENGTH`) and runs
                // `CheckState` (icons); then `SetTimer` (`DelTimer` + `TSkillGoStrength::
                // SetTimer`) announces the speed once (`crskill.cc:715-740`, `:1206-1216`).
                // No `Damage`, so no attacker mark or damage stimulus.
                if let Some(kind) = self.creatures.get_mut(target_id) {
                    crate::condition::del_timers(&mut kind.base_mut().active_conditions, |c| {
                        matches!(c.ctype, ConditionType::Haste | ConditionType::Paralyze)
                    });
                }
                crate::combat::apply_condition(&mut self.creatures, target_id, cond);
                if let Some(kind) = self.creatures.get_mut(target_id) {
                    Self::recompute_speed_from_conditions(kind.base_mut());
                }
                if self.creatures.player(target_id).is_some() {
                    self.send_player_icons(target_id);
                }
                self.announce_creature_speed(target_id);
            }
            SpellImpact::Drunk {
                drunkness,
                duration,
            } => {
                // `TDrunkenImpact::handleCreature` needs `IsAggressionValid` (`magic.cc:276`).
                if caster_id == target_id {
                    return;
                }
                // The race flag `NoParalyze` keeps a monster sober too (`magic.c`
                // `TDrunkenImpact`).
                if self
                    .creatures
                    .get(target_id)
                    .is_some_and(creature_immune_paralyze)
                {
                    return;
                }
                // 772 `TDrunkenImpact` (`magic.cc:255-285`): Power = drunkness/20 ≤ 6.
                let power = drunk_power_from_xml(*drunkness);
                let suppressed = match self.creatures.get(target_id) {
                    Some(CreatureKind::Player(p)) => {
                        p.condition_suppressions & tfs_rust_content::item_abilities::CONDITION_DRUNK
                            != 0
                    }
                    _ => false,
                };
                if !suppressed {
                    let current = self
                        .creatures
                        .get(target_id)
                        .map_or(0, |k| k.base().drunkenness);
                    // Refresh only when new Power ≥ current TimerValue.
                    if power >= current {
                        if let Some(kind) = self.creatures.get_mut(target_id) {
                            kind.base_mut().drunkenness = power;
                        }
                        let rounds = duration_ms_to_rounds(*duration).unwrap_or(1).max(1);
                        let cond = ActiveCondition {
                            id: 0,
                            sub_id: 0,
                            ctype: ConditionType::Drunk,
                            data: ConditionData::Generic { ticks: *duration },
                            timer_rounds_left: Some(power as i32),
                            skill_count: rounds,
                            skill_max_count: rounds,
                            non_lethal: false,
                            full_player_damage: false,
                        };
                        // 772 `SetTimer` runs `DelTimer` first (`crskill.cc:1206-1213`): a
                        // running drunk timer drops its icon before the new one sets it.
                        let running = self.creatures.get(target_id).is_some_and(|k| {
                            k.base()
                                .active_conditions
                                .iter()
                                .any(|c| c.ctype == ConditionType::Drunk && c.skill_effect_active())
                        });
                        if running && self.creatures.player(target_id).is_some() {
                            self.send_player_icons_timer_cleared(target_id, ConditionType::Drunk);
                        }
                        // `TDrunkenImpact` never asks whether the victim just died: the timer
                        // runs on the body until the round ends.
                        if self
                            .creatures
                            .get(target_id)
                            .is_some_and(|k| k.base().is_dead)
                        {
                            crate::combat::apply_condition(&mut self.creatures, target_id, cond);
                            self.on_condition_started(target_id, ConditionType::Drunk);
                            return;
                        }
                        let params = CombatParams {
                            origin: crate::combat::HitOrigin::Spell,
                            primary_type: CombatType::Physical,
                            dispel: None,
                            apply_condition: Some(cond),
                            armor: None,
                            full_player_damage: false,
                        };
                        let _ = self.combat_execute_with_stimulus(
                            Some(caster_id),
                            target_id,
                            &CombatDamage {
                                primary: (CombatType::Physical, 0),
                                secondary: (CombatType::Physical, 0),
                            },
                            &params,
                        );
                        self.on_condition_started(target_id, ConditionType::Drunk);
                    }
                }
            }
            // `TOutfitImpact::handleCreature` (`magic.cc:359-367`): no `Damage`, no checks.
            SpellImpact::Outfit {
                monster,
                item,
                duration,
            } => {
                let race = monster
                    .as_ref()
                    .and_then(|name| self.monsters_db.get_by_name(name))
                    .map(|t| t.outfit.clone());
                let look_type_ex = item.unwrap_or(0);
                let outfit = match race {
                    Some(o) if o.look_type != 0 => Some(crate::monster::illusion::IllusionOutfit {
                        look_type: o.look_type,
                        look_head: o.look_head.clamp(0, 255) as u8,
                        look_body: o.look_body.clamp(0, 255) as u8,
                        look_legs: o.look_legs.clamp(0, 255) as u8,
                        look_feet: o.look_feet.clamp(0, 255) as u8,
                        look_type_ex: 0,
                    }),
                    _ if look_type_ex != 0 => Some(crate::monster::illusion::IllusionOutfit {
                        look_type: 0,
                        look_head: 0,
                        look_body: 0,
                        look_legs: 0,
                        look_feet: 0,
                        look_type_ex,
                    }),
                    // `Outfit ((0, 0), n)` is `TOutfit::Invisible()`.
                    _ => None,
                };
                self.outfit_impact_handle_creature(target_id, outfit, *duration / 1000);
            }
            // 7.72 invisibility is `Outfit ((0, 0), n)` (`TOutfit::Invisible`).
            SpellImpact::Invisible { duration } => {
                self.outfit_impact_handle_creature(target_id, None, *duration / 1000);
            }
            SpellImpact::Strength {
                skills, duration, ..
            } => {
                self.strength_impact_handle_creature(
                    caster_id, target_id, *skills, power, *duration,
                );
            }
            SpellImpact::Field { .. } => {
                // Field is `handleField`-only (`magic.cc:167`); creature hits are no-ops.
            }
            SpellImpact::Summon { .. } => {
                // Summon is `handleField`-only (`magic.cc:385`); creature hits are no-ops.
            }
        }
    }

    /// 772 `FieldPossible` — `info.cc:728` for fire/poison/energy fields.
    pub(crate) fn monster_field_possible(&self, pos: Position) -> bool {
        self.field_possible_772(pos, false)
    }

    /// 772 `CreateField` — `magic.cc:984` (PvP/dangerous ids; NoPvP remap for peaceful casters).
    pub(crate) fn monster_create_field(
        &mut self,
        caster_id: CreatureId,
        field_pos: Position,
        field_type: MonsterFieldType,
    ) {
        if !self.monster_field_possible(field_pos) {
            return;
        }

        // TFS field item ids — same as `aoe.rs` CREATEITEM path (`combatTileEffects`).
        const ITEM_FIREFIELD_PVP: u16 = 2118;
        const ITEM_POISONFIELD_PVP: u16 = 2121;
        const ITEM_ENERGYFIELD_PVP: u16 = 2122;
        const ITEM_FIREFIELD_NOPVP: u16 = 2131;
        const ITEM_POISONFIELD_NOPVP: u16 = 2134;
        const ITEM_ENERGYFIELD_NOPVP: u16 = 2135;

        let (caster_is_player, summon_master) = match self.creatures.get(caster_id) {
            Some(CreatureKind::Player(_)) => (true, None),
            Some(CreatureKind::Monster(m)) => (false, m.base.master),
            _ => (false, None),
        };
        let peaceful = self.settings.pvp.world_type == WorldType::NoPvp
            && (caster_is_player
                || summon_master.is_some_and(|mid| self.creatures.player(mid).is_some()));

        let item_type = match (field_type, peaceful) {
            (MonsterFieldType::Fire, false) => ITEM_FIREFIELD_PVP,
            (MonsterFieldType::Poison, false) => ITEM_POISONFIELD_PVP,
            (MonsterFieldType::Energy, false) => ITEM_ENERGYFIELD_PVP,
            (MonsterFieldType::Fire, true) => ITEM_FIREFIELD_NOPVP,
            (MonsterFieldType::Poison, true) => ITEM_POISONFIELD_NOPVP,
            (MonsterFieldType::Energy, true) => ITEM_ENERGYFIELD_NOPVP,
        };

        // MAGICFIELD replace + tile flags + AddItemField damage live in
        // `internal_add_item_to_tile` (TFS `Tile::addThing` / 772 `CreateField`).

        let owner_wire = self
            .creatures
            .get(caster_id)
            .map(|kind| creature_wire_id(caster_id, kind));
        let mut item = Item::new_single(item_type);
        if let Some(owner) = owner_wire {
            item.attributes
                .get_or_insert_with(|| Box::new(ItemAttributes::new()))
                .set_owner(owner);
        }
        let iid = self.items.insert(item);
        if self
            .internal_add_item_to_tile(field_pos, iid, CylinderFlags::NONE)
            .is_err()
        {
            self.items.remove(iid);
        }
    }

    /// 772 `TImpact::handleField` path — `ExecuteCircleSpell` (`magic.cc:483`).
    ///
    /// `TSummonImpact` / `TFieldImpact` override this; damage/heal leave it as a no-op.
    pub(crate) fn monster_idle_apply_spell_field(
        &mut self,
        caster_id: CreatureId,
        field_pos: Position,
        spell: &MonsterSpell,
    ) {
        match &spell.impact {
            SpellImpact::Field { field_type } => {
                // `TFieldImpact::handleField` → `CreateField` (`magic.cc:167–172`).
                self.monster_create_field(caster_id, field_pos, *field_type);
            }
            SpellImpact::Summon { race, max, force } => {
                // `crnonpl.cc:2647` — only wild masters build `TSummonImpact`.
                if self
                    .creatures
                    .get(caster_id)
                    .is_some_and(|k| k.base().is_summon())
                {
                    return;
                }
                // `magic.cc:391` — `Actor->SummonedCreatures < Maximum`.
                let summoned = self
                    .creatures
                    .iter()
                    .filter(|(_, k)| k.base().master == Some(caster_id))
                    .count() as i32;
                if summoned >= *max {
                    return;
                }
                let _ = self.monster_create_summon(caster_id, race, *force, field_pos);
            }
            _ => {}
        }
    }
}
