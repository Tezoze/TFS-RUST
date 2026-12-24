//! Runtime monster combat data converted from content XML spell nodes.
//!
//! C++ reference: `cr.hh` `TSpellData`; `crnonpl.cc:2521-2667` CASTING shape/impact switches;
//! `crcombat.cc:647` `CloseAttack`, `:660` poison-on-hit.

use crate::combat::math::{FightMode, defense_gate_ms, defense_value};
use crate::condition::{ActiveCondition, ConditionData};
use crate::creature::CreatureKind;
use crate::creature::base::CreatureBase;
use crate::formulas::{FormulaHooks, MechanicsProfile};
use tfs_rust_common::enums::{CombatType, ConditionType, ShootEffect};
use tfs_rust_content::monsters::{ElementModifiers, MonsterSpellNode, MonsterType};
use tracing::debug;

/// C++ `SHAPE_*` — `crnonpl.cc:2609`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellShape {
    Actor,
    Victim,
    Origin,
    Destination,
    Angle,
}

/// 772 `FIELD_TYPE_*` — `magic.hh:9–11` (fire/poison/energy for monster IMPACT_FIELD).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonsterFieldType {
    Fire = 1,
    Poison = 2,
    Energy = 3,
}

/// C++ `IMPACT_*` — `crnonpl.cc:2536`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpellImpact {
    Damage {
        element: CombatType,
        base: i32,
        variation: i32,
    },
    /// 772 `IMPACT_FIELD` / `TFieldImpact` — places a magic field on the tile.
    Field {
        field_type: MonsterFieldType,
    },
    Healing {
        base: i32,
        variation: i32,
    },
    Speed {
        percent: i32,
        variation: i32,
        /// XML `duration` in ms — applied as ProcessSkills rounds (`ms→rounds`).
        duration: i32,
    },
    Condition {
        condition: ConditionType,
        cycle: i32,
        min_cycle: i32,
    },
    Summon {
        race: String,
        max: i32,
        /// XML `force` — passed to place-creature (`placeCreature` extended force).
        force: bool,
    },
    /// C++ `IMPACT_DRUNKEN` — Power = drunkness/20 clamp 6 (`magic.cc:255-285`).
    Drunk {
        /// Raw XML `drunkness` / `drunkenness` (e.g. 120) — converted at apply.
        drunkness: i32,
        /// XML `duration` in ms.
        duration: i32,
    },
    /// TFS `CONDITION_OUTFIT` / 772 `IMPACT_OUTFIT` (`monsters.cpp:386-408`).
    Outfit {
        /// XML `monster="…"` — resolve look_type from monsters DB at cast.
        monster: Option<String>,
        /// XML `item="…"` → lookTypeEx.
        item: Option<u16>,
        duration: i32,
    },
    /// TFS `CONDITION_INVISIBLE` (`monsters.cpp:410-419`) — not empty Outfit.
    Invisible {
        duration: i32,
    },
    /// 772 `IMPACT_STRENGTH` / `TStrengthImpact` (`crnonpl.cc:2647-2654`, `magic.cc:289-340`):
    /// `skills` bits 1 = sword/club/axe/fist, 2 = distance, 4 = shielding; `percent` of the
    /// skill's `Act` becomes its `MDAct` for `duration` (ms, `.mon` seconds).
    Strength {
        skills: i32,
        percent: i32,
        variation: i32,
        duration: i32,
    },
}

impl SpellImpact {
    /// 772 `TImpact::isAggressive` (`magic.cc:119`) returns `true`; only
    /// `THealingImpact` overrides it (`magic.cc:210`). So haste, outfit and invisibility
    /// spells need a target too. Used by the CASTING gate (`crnonpl.cc:2696`).
    pub fn is_aggressive(&self) -> bool {
        !matches!(self, Self::Healing { .. })
    }
}

/// Runtime spell entry for idle CASTING (E4) and target-range checks.
///
/// C++ reference: `cr.hh:55` `TSpellData`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonsterSpell {
    /// Cast gate: `rand() % Delay == 0` — `crnonpl.cc:2527`.
    pub delay: i32,
    pub range: i32,
    /// Disc radius for `Origin` / `Destination` — 772 `ExecuteCircleSpell` rings `0..=R`.
    ///
    /// TFS XML `radius` uses `AreaCombat::setupArea(R)` (rings `1..=R`); that is one greater
    /// than the 772 ring index (`setupArea(R)` ≡ `disc_offsets(R-1)`). Stored value is the
    /// 772 radius after conversion at parse time.
    pub radius: i32,
    /// Forward range for `Angle` (beam) shapes — XML `length`.
    /// 772 `AngleShapeSpell` `Range` (`magic.cc:550`, `ShapeParam2`).
    pub length: i32,
    /// Cone half-angle for `Angle` shapes — XML `spread`.
    /// 772 `AngleShapeSpell` `Angle` (`magic.cc:550`, `ShapeParam1`); `Left/Right = ±Forward*Angle/90`.
    pub spread: i32,
    pub min_cycle: i32,
    pub shape: SpellShape,
    pub impact: SpellImpact,
    pub shoot_effect: Option<u8>,
    pub area_effect: Option<u8>,
}

/// Combat stats copied from [`MonsterType`] at spawn (melee + defenses + non-melee spells).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MonsterCombatSnapshot {
    pub melee_skill: i32,
    pub melee_attack: i32,
    /// `skillnextlevel` / `skillfactor`: race fist `NextLevel` and `FactorPercent`.
    pub melee_next_level: i32,
    pub melee_factor_percent: i32,
    pub poison_cycles: i32,
    pub armor: i32,
    pub defense: i32,
    pub immunity_poison: bool,
    /// `<immunity fire="1"/>` — `crmain.cc:549` `RaceData[Race].NoBurning`.
    pub immunity_fire: bool,
    /// `<immunity energy="1"/>` — `crmain.cc:550` `RaceData[Race].NoEnergy`.
    pub immunity_energy: bool,
    /// `<immunity lifedrain="1"/>` — `crmain.cc:619` `RaceData[Race].NoLifeDrain`. PC-3 (M3′).
    pub immunity_life_drain: bool,
    /// `<immunity invisible="1"/>` — `crmain.cc:1493` `RaceData[Race].SeeInvisible`.
    pub see_invisible: bool,
    /// `<immunity physical="1"/>` — `crmain.cc:615` `RaceData[Race].NoHit`.
    pub immunity_physical: bool,
    /// XML `paralyze`; 772 `NoParalyze` (`crmain.cc:1515` / `magic.cc` speed impact).
    pub immunity_paralyze: bool,
    /// XML `outfit`; TFS/TVP surface — no 772 `RaceData` twin; store for the data pack.
    pub immunity_outfit: bool,
    /// 8.1 element immunities (`immunities = { ice = true, ... }`).
    pub immunity_ice: bool,
    pub immunity_holy: bool,
    pub immunity_death: bool,
    /// 8.1 damage taken per element in percent (`elements = { ... }`); all 100 on 7.72.
    pub elements: ElementModifiers,
    pub spells: Vec<MonsterSpell>,
}

impl MonsterSpell {
    /// Converts a non-melee attack/defense XML node. Returns `None` for melee nodes and unknown names.
    pub fn try_from_node(node: &MonsterSpellNode) -> Option<Self> {
        let name = node
            .attributes
            .get("name")
            .map_or(node.element.as_str(), String::as_str);
        if name.eq_ignore_ascii_case("melee") {
            return None;
        }

        let delay = parse_attr_i32(node, "delay", 0);
        let range = parse_attr_i32(node, "range", 0);
        // Shape detection needs the raw TFS XML radius (`radius > 0` → Origin/Destination).
        // Disc execution uses 772 ring index: `setupArea(R)` ≡ rings `0..=R-1`
        // (`circles.rs` / `combat.cpp:1391`; giant spider XML `radius="1"` → `.mon` `Destination(...,0,...)`).
        let xml_radius = parse_attr_i32(node, "radius", 0);
        let length = parse_attr_i32(node, "length", 0);
        let spread = parse_attr_i32(node, "spread", 0);
        let min_cycle = parse_attr_i32(node, "mincycle", 0);
        let shape = default_shape_for_node(name, node);
        let radius = match shape {
            SpellShape::Origin | SpellShape::Destination if xml_radius > 0 => xml_radius - 1,
            _ => xml_radius,
        };
        let impact = parse_spell_impact(name, node)?;
        let shoot_effect = spell_child_attr(node, "shooteffect")
            .as_deref()
            .and_then(parse_shoot_effect_name);
        let area_effect = spell_child_attr(node, "areaeffect")
            .as_deref()
            .and_then(parse_area_effect_name);

        Some(Self {
            delay,
            range,
            radius,
            length,
            spread,
            min_cycle,
            shape,
            impact,
            shoot_effect,
            area_effect,
        })
    }
}

/// Build combat snapshot from parsed monster type (spawn path).
pub fn combat_from_monster_type(mtype: &MonsterType) -> MonsterCombatSnapshot {
    let mut snap = MonsterCombatSnapshot {
        armor: mtype.defenses.armor.unwrap_or(0),
        defense: mtype.defenses.defense.unwrap_or(0),
        immunity_poison: mtype.defenses.immunity_poison,
        immunity_fire: mtype.defenses.immunity_fire,
        immunity_energy: mtype.defenses.immunity_energy,
        immunity_life_drain: mtype.defenses.immunity_life_drain,
        see_invisible: mtype.defenses.see_invisible,
        immunity_physical: mtype.defenses.immunity_physical,
        immunity_paralyze: mtype.defenses.immunity_paralyze,
        immunity_outfit: mtype.defenses.immunity_outfit,
        immunity_ice: mtype.defenses.immunity_ice,
        immunity_holy: mtype.defenses.immunity_holy,
        immunity_death: mtype.defenses.immunity_death,
        elements: mtype.defenses.elements,
        ..MonsterCombatSnapshot::default()
    };

    for node in &mtype.attack_spells {
        let name = node
            .attributes
            .get("name")
            .map_or(node.element.as_str(), String::as_str);
        if name.eq_ignore_ascii_case("melee") {
            snap.melee_skill = parse_attr_i32(node, "skill", 0);
            snap.melee_attack = parse_attr_i32(node, "attack", 0);
            snap.melee_next_level = parse_attr_i32(node, "skillnextlevel", 0);
            snap.melee_factor_percent = parse_attr_i32(node, "skillfactor", 0);
            snap.poison_cycles = parse_attr_i32(node, "poisoncycles", 0);
        } else if let Some(spell) = MonsterSpell::try_from_node(node) {
            snap.spells.push(spell);
        }
    }

    // XML `<summons>` → 772 CASTING `IMPACT_SUMMON` spells (`crnonpl.cc:2647`).
    // Origin radius 0 so `ExecuteCircleSpell` calls `handleField` once at the actor
    // (`magic.cc:503` / `:483`). Delay modulus matches `SpellData.Delay`.
    for block in &mtype.summons {
        let max = if block.max > 0 {
            block.max as i32
        } else {
            mtype.max_summons.max(1) as i32
        };
        snap.spells.push(MonsterSpell {
            delay: block.delay.max(1),
            range: 0,
            // `Origin (radius, effect)`: `ExecuteCircleSpell` calls `handleField` on every
            // tile of the circle (`magic.cc:458-510`), each trying one more summon.
            radius: block.radius,
            length: 0,
            spread: 0,
            min_cycle: 0,
            shape: SpellShape::Origin,
            impact: SpellImpact::Summon {
                race: block.name.clone(),
                max,
                force: block.force,
            },
            shoot_effect: None,
            // Every 7.72 `.mon` summon is `Origin (0, 13)` (`EFFECT_MAGIC_BLUE`) except
            // Infernatil `Origin (0, 16)` and Pharaoh Thalas `Origin (2, 13)`; those two
            // carry `effect` / `radius` in their data-pack summon rows.
            area_effect: Some(
                block
                    .effect
                    .as_deref()
                    .and_then(parse_area_effect_name)
                    .unwrap_or(13),
            ),
        });
    }

    // 772 `RaceData.Spells` is one list (`crnonpl.cc:2590-2600`): CASTING rolls
    // `rand() % Delay` for each spell in that order, so the order decides which spell a
    // draw belongs to. TFS XML splits `<attacks>` / `<defenses>`; merge at spawn so idle
    // CASTING does not rebuild defense spells each pass (audit IDLE-1).
    for node in &mtype.defenses.spells {
        if let Some(spell) = MonsterSpell::try_from_node(node) {
            snap.spells.push(spell);
        }
    }
    snap.spells = race_spell_order(std::mem::take(&mut snap.spells));

    snap
}

/// The 7.72 `.mon` `Spells` order of a data-pack spell list laid out as attacks,
/// summons, defenses: the `.mon` files list spells by shape (Actor, Victim, Origin,
/// Destination, Angle) and, within one shape, in the reverse of the data pack's order.
/// Summons (all `Origin`) come after the other `Origin` spells (lich, murius).
/// Checked against all 59 `.mon` files that have a data-pack monster.
fn race_spell_order(mut spells: Vec<MonsterSpell>) -> Vec<MonsterSpell> {
    spells.reverse();
    // Stable: same-shape spells keep the reversed order.
    spells.sort_by_key(|s| match (s.shape, &s.impact) {
        (SpellShape::Actor, _) => 0,
        (SpellShape::Victim, _) => 1,
        (SpellShape::Origin, SpellImpact::Summon { .. }) => 3,
        (SpellShape::Origin, _) => 2,
        (SpellShape::Destination, _) => 4,
        (SpellShape::Angle, _) => 5,
    });
    spells
}

/// Whether a runtime spell can reach `distance` (Chebyshev tiles).
pub fn runtime_spell_in_attack_range(spell: &MonsterSpell, distance: u32) -> bool {
    if spell.range <= 0 {
        false
    } else {
        distance <= spell.range as u32
    }
}

/// Whether the monster has a melee strike at adjacency (`SKILL_FIST > 0`, `crnonpl.cc:2705`).
pub fn monster_has_melee_strike(melee_skill: i32, distance: u32) -> bool {
    melee_skill > 0 && distance <= 1
}

/// XML duration ms → ProcessSkills rounds (ceil). Matches `active_condition_from_apply_spec`.
#[inline]
pub fn duration_ms_to_rounds(duration_ms: i32) -> Option<i32> {
    if duration_ms <= 0 {
        None
    } else {
        Some((duration_ms.max(1) + 999) / 1000)
    }
}

/// 772 `TDrunkenImpact` Power — `drunkness/20` clamped to 6 (`magic.cc:260-263`).
#[inline]
pub fn drunk_power_from_xml(drunkness: i32) -> u32 {
    ((drunkness.max(0) / 20).min(6)) as u32
}

/// 772 `TSpeedImpact` MDAct from GoStrength Act + percent (`magic.cc:236-245`).
#[inline]
pub fn speed_mdact(go_act: i32, percent: i32) -> i32 {
    if percent < -100 {
        -go_act - 20
    } else {
        (go_act * percent) / 100
    }
}

/// `MagicGoStrength` (`magic.cc:2282-2285`).
///
/// Params at most 100 are percents of GoStrength Act (haste 30, strong haste 70,
/// paralyze −101). A larger positive stays a flat go delta (GM `alani` fastest is 200).
#[inline]
pub fn spell_speed_flat_delta(go_act: i32, param: i32) -> i32 {
    if param <= 100 {
        speed_mdact(go_act, param)
    } else {
        param
    }
}

/// Rewrite a haste/paralyze condition's stored delta to MDAct go units.
pub fn apply_spell_speed_mdact(cond: &mut ActiveCondition, go_act: i32, param: i32) {
    if !matches!(cond.ctype, ConditionType::Haste | ConditionType::Paralyze) {
        return;
    }
    if let ConditionData::Speed { flat_delta } = &mut cond.data {
        *flat_delta = spell_speed_flat_delta(go_act, param);
    }
}

/// C++ `TCombat::GetDistance` — `crcombat.cc:309`.
///
/// Monsters are Fist-only (`GetWeapon` Fist=true → distance 1). Ranged spell damage
/// comes from CASTING + per-spell `shoot_effect`, not a synthetic DistanceAttack.
pub fn monster_weapon_attack_distance(_melee_skill: i32, _has_ranged_spell: bool) -> i32 {
    1
}

/// Target defense/armor inputs for melee (`GetDefendValue` / `GetArmorStrength`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeleeDefenseSnapshot {
    pub defense_skill: i32,
    pub defense_value: i32,
    pub armor: i32,
    /// C++ `GetDefendDamage` fight-mode branch — `crcombat.cc:243-255`.
    pub defend_mode: FightMode,
    /// True when the defender has a shield equipped — gates shielding `Increase`
    /// (`crcombat.cc:259` `Shield != NONE`).
    pub has_shield: bool,
}

/// Effective defend fight mode — `crcombat.cc:245-247`.
///
/// `(Following || AttackDest == 0) && EarliestAttackTime <= ServerMilliseconds` →
/// `ATTACK_MODE_DEFENSIVE`. The time condition is in the original binary's
/// `TCombat::GetDefendDamage` (fusion32 drops it): the chosen mode still holds while the
/// last swing's cooldown runs, e.g. right after the target dies.
/// Player `Following` is `follow_target.is_some()` (set by `SetAttackDest(…, Follow=true)`).
/// Monster chase via `follow_target` is **not** `Combat.Following` — monsters stay Balanced
/// when they have an attack target (`idle_stimulus` / summon inheritance comments).
pub fn defend_fight_mode_for_target(kind: &CreatureKind, server_ms: u64) -> FightMode {
    let base = kind.base();
    let following = matches!(kind, CreatureKind::Player(_)) && base.follow_target.is_some();
    if (following || base.attack_target.is_none()) && base.earliest_attack_ms <= server_ms {
        return FightMode::Defensive;
    }
    // Player fight-mode from `0xA7` packet; monsters default to BALANCED (`crcombat.cc:13`).
    match kind {
        CreatureKind::Player(p) => p.attack_mode,
        CreatureKind::Monster(_) | CreatureKind::Npc(_) => FightMode::Balanced,
    }
}

/// Whether periodic poison may apply — `crmain.cc:548-551` `RaceData[Race].NoPoison`.
pub fn creature_immune_poison(kind: &CreatureKind) -> bool {
    match kind {
        CreatureKind::Monster(m) => m.immunity_poison,
        CreatureKind::Player(_) | CreatureKind::Npc(_) => false,
    }
}

/// Whether paralyze (negative speed impact) may apply — `crmain.cc:1515` `NoParalyze`.
pub fn creature_immune_paralyze(kind: &CreatureKind) -> bool {
    match kind {
        CreatureKind::Monster(m) => m.immunity_paralyze,
        CreatureKind::Player(_) | CreatureKind::Npc(_) => false,
    }
}

/// Read-only melee defense snapshot — call before mutating `creatures`.
pub fn melee_defense_snapshot(kind: &CreatureKind, server_ms: u64) -> MeleeDefenseSnapshot {
    let defend_mode = defend_fight_mode_for_target(kind, server_ms);
    match kind {
        CreatureKind::Monster(m) => MeleeDefenseSnapshot {
            // C++ `GetDefendValue` with no shield/weapon → `WEAPON_NONE` → `SKILL_FIST`
            // (`crcombat.cc:213,153`); `ProbeValue` uses `Skills[SKILL_FIST]->Get()` which for
            // monsters is their `FistFighting` skill (= `race_melee_skill` / `melee_skill`).
            // World-aware path: [`GameWorld::melee_defense_snapshot_for`].
            defense_skill: m.race_melee_skill + m.fist_mdact,
            defense_value: m.race_defense,
            armor: m.race_armor,
            defend_mode,
            has_shield: false,
        },
        CreatureKind::Player(p) => MeleeDefenseSnapshot {
            // C++ `GetDefendValue` without shield — `WEAPON_NONE` → `SKILL_FIST` (`crcombat.cc:191-217`).
            // World-aware path sets `has_shield` via `melee_defense_snapshot_for`.
            defense_skill: p.skills.fist,
            defense_value: p.fist_defense,
            armor: 0,
            defend_mode,
            has_shield: false,
        },
        CreatureKind::Npc(_) => MeleeDefenseSnapshot {
            defense_skill: 0,
            defense_value: 0,
            armor: 0,
            defend_mode,
            has_shield: false,
        },
    }
}

impl crate::game_world::GameWorld {
    /// World-aware target defense/armor snapshot for melee strikes — PC-2.
    ///
    /// Players: [`Self::player_get_defend_value`] + [`Self::player_get_armor_strength`].
    /// Monsters: [`Self::monster_get_defend_value`] + [`Self::monster_get_armor_strength`]
    /// (`GetDefendValue` / `GetArmorStrength`, `crcombat.cc:191`, `:286`).
    pub(crate) fn melee_defense_snapshot_for(
        &self,
        target_id: crate::ids::CreatureId,
    ) -> MeleeDefenseSnapshot {
        let now = self.server_ms();
        let Some(kind) = self.creatures.get(target_id) else {
            return MeleeDefenseSnapshot {
                defense_skill: 0,
                defense_value: 0,
                armor: 0,
                defend_mode: FightMode::Defensive,
                has_shield: false,
            };
        };
        match kind {
            crate::creature::CreatureKind::Player(p) => {
                let (def_value, skill_nr) = self.player_get_defend_value(target_id);
                let armor = self.player_get_armor_strength(target_id);
                let has_shield = self.player_get_shield(target_id).is_some();
                MeleeDefenseSnapshot {
                    defense_skill: p.skill_level(skill_nr),
                    defense_value: def_value,
                    armor,
                    defend_mode: defend_fight_mode_for_target(kind, now),
                    has_shield,
                }
            }
            crate::creature::CreatureKind::Monster(_) => {
                let (def_value, def_skill) = self.monster_get_defend_value(target_id);
                let armor = self.monster_get_armor_strength(target_id);
                let has_shield = self.monster_has_shield(target_id);
                MeleeDefenseSnapshot {
                    defense_skill: def_skill,
                    defense_value: def_value,
                    armor,
                    defend_mode: defend_fight_mode_for_target(kind, now),
                    has_shield,
                }
            }
            crate::creature::CreatureKind::Npc(_) => melee_defense_snapshot(kind, now),
        }
    }
}

/// C++ `TCombat::GetDefendDamage` — `crcombat.cc:236` (gate + probe roll).
pub fn roll_target_defense(
    target_base: &mut CreatureBase,
    server_ms: u64,
    profile: &MechanicsProfile,
    hooks: &FormulaHooks,
    snap: MeleeDefenseSnapshot,
    parity: &crate::sim_glibc_rand::GlibcRngState,
) -> i32 {
    if server_ms < target_base.earliest_defend_ms {
        return 0;
    }
    let gate_ms = defense_gate_ms(profile) as u64;
    target_base.earliest_defend_ms = target_base.last_defend_ms.saturating_add(gate_ms);
    target_base.last_defend_ms = server_ms;
    defense_value(
        profile,
        hooks,
        snap.defense_skill,
        snap.defense_value,
        snap.defend_mode,
        parity,
    )
}

/// Poison-on-hit condition after `CloseAttack` — `crcombat.cc:660`.
pub fn melee_poison_on_hit(
    poison_cycles: i32,
    attack_roll: i32,
    defense_roll: i32,
    damage_done: i32,
    parity: &crate::sim_glibc_rand::GlibcRngState,
) -> Option<ActiveCondition> {
    if poison_cycles <= 0 {
        return None;
    }
    let proc = damage_done > 0 || (attack_roll > defense_roll && parity.rand_mod(5) == 0);
    if !proc {
        return None;
    }
    let half = poison_cycles / 2;
    let poison_dmg = crate::combat::rng::uniform_random_glibc(parity, half, poison_cycles);
    if poison_dmg <= 0 {
        return None;
    }
    Some(ActiveCondition {
        id: 0,
        sub_id: 0,
        ctype: ConditionType::Poison,
        data: ConditionData::Damage {
            total_rank: poison_dmg,
            factor_percent: 50,
        },
        timer_rounds_left: None,
        skill_count: 0,
        skill_max_count: 0,
        non_lethal: false,
        full_player_damage: false,
    })
}

fn parse_spell_impact(name: &str, node: &MonsterSpellNode) -> Option<SpellImpact> {
    if name.eq_ignore_ascii_case("poisoncondition") {
        return Some(SpellImpact::Condition {
            condition: ConditionType::Poison,
            cycle: parse_attr_i32(node, "cycle", 0),
            min_cycle: parse_attr_i32(node, "mincycle", 0),
        });
    }
    if name.eq_ignore_ascii_case("firecondition") {
        return Some(SpellImpact::Condition {
            condition: ConditionType::Fire,
            cycle: parse_attr_i32(node, "cycle", 0),
            min_cycle: parse_attr_i32(node, "mincycle", 0),
        });
    }
    if name.eq_ignore_ascii_case("energycondition") {
        return Some(SpellImpact::Condition {
            condition: ConditionType::Energy,
            cycle: parse_attr_i32(node, "cycle", 0),
            min_cycle: parse_attr_i32(node, "mincycle", 0),
        });
    }
    // 8.1: `cycle` is the whole damage, as for the three above.
    for (spell, condition) in [
        ("freezecondition", ConditionType::Freezing),
        ("cursecondition", ConditionType::Cursed),
    ] {
        if name.eq_ignore_ascii_case(spell) {
            return Some(SpellImpact::Condition {
                condition,
                cycle: parse_attr_i32(node, "cycle", 0),
                min_cycle: parse_attr_i32(node, "mincycle", 0),
            });
        }
    }
    if name.eq_ignore_ascii_case("fire") {
        let (base, variation) = parse_min_max_damage(node);
        return Some(SpellImpact::Damage {
            element: CombatType::Fire,
            base,
            variation,
        });
    }
    if name.eq_ignore_ascii_case("energy") {
        let (base, variation) = parse_min_max_damage(node);
        return Some(SpellImpact::Damage {
            element: CombatType::Energy,
            base,
            variation,
        });
    }
    if name.eq_ignore_ascii_case("lifedrain") {
        let (base, variation) = parse_min_max_damage(node);
        return Some(SpellImpact::Damage {
            element: CombatType::LifeDrain,
            base,
            variation,
        });
    }
    if name.eq_ignore_ascii_case("physical") {
        let (base, variation) = parse_min_max_damage(node);
        return Some(SpellImpact::Damage {
            element: CombatType::Physical,
            base,
            variation,
        });
    }
    // TFS XML `name="poison"` → `COMBAT_EARTHDAMAGE` / 772 `DAMAGE_POISON`
    // (`monsters.cpp:308-309`). Distinct from `poisoncondition` DoT above.
    if name.eq_ignore_ascii_case("poison") {
        let (base, variation) = parse_min_max_damage(node);
        return Some(SpellImpact::Damage {
            element: CombatType::Earth,
            base,
            variation,
        });
    }
    // 8.1 elements (TFS 8.60 `name="ice"` / `"holy"` / `"death"`). No 7.72 race uses them;
    // the 8.60 creature overlays do (hydra ice strike, 8.11).
    for (spell, element) in [
        ("ice", CombatType::Ice),
        ("holy", CombatType::Holy),
        ("death", CombatType::Death),
        // Quara, water elementals and mutated bats (7.8 to 8.2).
        ("drown", CombatType::Drown),
    ] {
        if name.eq_ignore_ascii_case(spell) {
            let (base, variation) = parse_min_max_damage(node);
            return Some(SpellImpact::Damage {
                element,
                base,
                variation,
            });
        }
    }
    // TFS XML `name="manadrain"` → `COMBAT_MANADRAIN` (`monsters.cpp:324-325`).
    if name.eq_ignore_ascii_case("manadrain") {
        let (base, variation) = parse_min_max_damage(node);
        return Some(SpellImpact::Damage {
            element: CombatType::ManaDrain,
            base,
            variation,
        });
    }
    if name.eq_ignore_ascii_case("healing") {
        let (base, variation) = parse_min_max_healing(node);
        return Some(SpellImpact::Healing { base, variation });
    }
    if name.eq_ignore_ascii_case("speed") {
        return Some(SpellImpact::Speed {
            percent: parse_attr_i32(node, "speed", 0),
            variation: parse_attr_i32(node, "speedvariation", 0),
            duration: parse_attr_i32(node, "duration", 0),
        });
    }
    if name.eq_ignore_ascii_case("drunk") {
        let drunkness = node
            .attributes
            .get("drunkness")
            .or_else(|| node.attributes.get("drunkenness"))
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        return Some(SpellImpact::Drunk {
            drunkness,
            duration: parse_attr_i32(node, "duration", 0),
        });
    }
    if name.eq_ignore_ascii_case("outfit") {
        let monster = node
            .attributes
            .get("monster")
            .cloned()
            .filter(|s| !s.is_empty());
        let item = node
            .attributes
            .get("item")
            .and_then(|s| s.parse::<u16>().ok());
        return Some(SpellImpact::Outfit {
            monster,
            item,
            duration: parse_attr_i32(node, "duration", 10000),
        });
    }
    if name.eq_ignore_ascii_case("invisible") || name.eq_ignore_ascii_case("invisibility") {
        return Some(SpellImpact::Invisible {
            duration: parse_attr_i32(node, "duration", 10000),
        });
    }
    if name.eq_ignore_ascii_case("strength") {
        return Some(SpellImpact::Strength {
            skills: parse_attr_i32(node, "skills", 0),
            percent: parse_attr_i32(node, "percent", 0),
            variation: parse_attr_i32(node, "variation", 0),
            duration: parse_attr_i32(node, "duration", 0),
        });
    }
    if name.eq_ignore_ascii_case("poisonfield") {
        return Some(SpellImpact::Field {
            field_type: MonsterFieldType::Poison,
        });
    }
    if name.eq_ignore_ascii_case("firefield") {
        return Some(SpellImpact::Field {
            field_type: MonsterFieldType::Fire,
        });
    }
    if name.eq_ignore_ascii_case("energyfield") {
        return Some(SpellImpact::Field {
            field_type: MonsterFieldType::Energy,
        });
    }

    debug!(spell_name = name, "skipping unknown monster attack spell");
    None
}

/// TVP `<attack min= max=>` — store midpoint + half-span for uniform roll at cast time.
fn parse_min_max_damage(node: &MonsterSpellNode) -> (i32, i32) {
    let min = parse_attr_i32(node, "min", 0);
    let max = parse_attr_i32(node, "max", 0);
    let min_dmg = min.abs().min(max.abs());
    let max_dmg = min.abs().max(max.abs());
    let base = (min_dmg + max_dmg) / 2;
    let variation = (max_dmg - min_dmg) / 2;
    (base, variation)
}

fn parse_min_max_healing(node: &MonsterSpellNode) -> (i32, i32) {
    let min = parse_attr_i32(node, "min", 0);
    let max = parse_attr_i32(node, "max", 0);
    let min_heal = min.min(max);
    let max_heal = min.max(max);
    let base = (min_heal + max_heal) / 2;
    let variation = (max_heal - min_heal) / 2;
    (base.max(0), variation.max(0))
}

/// Shape from XML attrs — `crnonpl.cc:2609` `SHAPE_*`; TFS data-pack mapping
/// (`monsters.cpp:191` `length`+`spread` → directional area = 772 `SHAPE_ANGLE`;
/// `monsters.cpp:217` `radius` → area; `target="1"` → needs victim tile).
fn default_shape_for_node(name: &str, node: &MonsterSpellNode) -> SpellShape {
    let radius = parse_attr_i32(node, "radius", 0);
    let range = parse_attr_i32(node, "range", 0);
    let length = parse_attr_i32(node, "length", 0);
    let target = node
        .attributes
        .get("target")
        .and_then(|s| s.parse::<i32>().ok());
    // TFS `length`+`spread` → `AreaCombat::setupArea` + `needDirection` = 772 beam (`SHAPE_ANGLE`).
    // A `length = 0` row is still an `Angle` with range 0 (apocalypse `Angle (30, 0, 11)`):
    // `AngleShapeSpell` turns but hits no tile (`magic.cc:550-561`).
    if length > 0 || node.attributes.contains_key("length") {
        return SpellShape::Angle;
    }
    if radius > 0 && target == Some(0) {
        return SpellShape::Origin;
    }
    // TFS `target="1"` + `radius` → area around victim tile = 772 `SHAPE_DESTINATION`
    // (`DestinationShapeSpell` → `CircleShapeSpell` at victim pos, `magic.cc:537`).
    if target == Some(1) && radius > 0 {
        return SpellShape::Destination;
    }
    // Single-target on the victim: XML `target="1"` **or** any positive `range`
    // (including melee-range `range="1"` — ghoul lifedrain / 772 `Victim (1,0,0)`).
    // Previously `range > 1` left `range="1"` as Actor → life drain hit the caster.
    if target == Some(1) || range > 0 {
        return SpellShape::Victim;
    }
    if name.ends_with("condition") && range > 0 {
        SpellShape::Victim
    } else {
        SpellShape::Actor
    }
}

fn parse_attr_i32(node: &MonsterSpellNode, key: &str, default: i32) -> i32 {
    node.attributes
        .get(key)
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

fn spell_child_attr(node: &MonsterSpellNode, key: &str) -> Option<String> {
    node.attribute_children
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.clone())
}

/// TFS/TVP `shooteffect` name → 772 `CONST_ANI_*` wire byte (`tools.cpp` `shootTypeNames`).
///
/// `"poison"` / `"earth"` → `CONST_ANI_POISON` (15); `"poisonarrow"` → `CONST_ANI_POISONARROW` (6).
/// Do not collapse these — giant spider / cobra use poison missile, not the arrow.
fn parse_shoot_effect_name(name: &str) -> Option<u8> {
    if name.eq_ignore_ascii_case("poison") || name.eq_ignore_ascii_case("earth") {
        Some(ShootEffect::Poison as u8)
    } else if name.eq_ignore_ascii_case("poisonarrow") {
        Some(ShootEffect::PoisonArrow as u8)
    } else if name.eq_ignore_ascii_case("fire") {
        Some(ShootEffect::Fire as u8)
    } else if name.eq_ignore_ascii_case("energy") {
        Some(ShootEffect::Energy as u8)
    } else if name.eq_ignore_ascii_case("death") {
        Some(ShootEffect::Death as u8)
    } else if name.eq_ignore_ascii_case("spear") {
        Some(ShootEffect::Spear as u8)
    } else if name.eq_ignore_ascii_case("bolt") {
        Some(ShootEffect::Bolt as u8)
    } else if name.eq_ignore_ascii_case("arrow") {
        Some(ShootEffect::Arrow as u8)
    } else if name.eq_ignore_ascii_case("burstarrow") {
        Some(ShootEffect::BurstArrow as u8)
    } else if name.eq_ignore_ascii_case("throwingstar") {
        Some(ShootEffect::ThrowingStar as u8)
    } else if name.eq_ignore_ascii_case("throwingknife") {
        Some(ShootEffect::ThrowingKnife as u8)
    } else if name.eq_ignore_ascii_case("smallstone") {
        Some(ShootEffect::SmallStone as u8)
    } else if name.eq_ignore_ascii_case("largerock") || name.eq_ignore_ascii_case("rock") {
        Some(ShootEffect::LargeRock as u8)
    } else if name.eq_ignore_ascii_case("snowball") {
        Some(ShootEffect::Snowball as u8)
    } else if name.eq_ignore_ascii_case("powerbolt") {
        Some(ShootEffect::PowerBolt as u8)
    } else if name.eq_ignore_ascii_case("infernalbolt") {
        Some(ShootEffect::InfernalBolt as u8)
    } else if name.eq_ignore_ascii_case("huntingspear") {
        Some(ShootEffect::HuntingSpear as u8)
    } else if name.eq_ignore_ascii_case("enchantedspear") {
        Some(ShootEffect::EnchantedSpear as u8)
    } else if name.eq_ignore_ascii_case("redstar") {
        Some(ShootEffect::RedStar as u8)
    } else if name.eq_ignore_ascii_case("greenstar") {
        Some(ShootEffect::GreenStar as u8)
    } else if name.eq_ignore_ascii_case("royalspear") {
        Some(ShootEffect::RoyalSpear as u8)
    } else if name.eq_ignore_ascii_case("sniperarrow") {
        Some(ShootEffect::SniperArrow as u8)
    } else if name.eq_ignore_ascii_case("onyxarrow") {
        Some(ShootEffect::OnyxArrow as u8)
    } else if name.eq_ignore_ascii_case("piercingbolt") {
        Some(ShootEffect::PiercingBolt as u8)
    } else if name.eq_ignore_ascii_case("whirlwindsword") {
        Some(ShootEffect::WhirlwindSword as u8)
    } else if name.eq_ignore_ascii_case("whirlwindaxe") {
        Some(ShootEffect::WhirlwindAxe as u8)
    } else if name.eq_ignore_ascii_case("whirlwindclub")
        || name.eq_ignore_ascii_case("whirldwindclub")
    {
        Some(ShootEffect::WhirlwindClub as u8)
    } else if name.eq_ignore_ascii_case("etherealspear") {
        Some(ShootEffect::EtherealSpear as u8)
    } else if name.eq_ignore_ascii_case("smallice") {
        Some(ShootEffect::SmallIce as u8)
    } else if name.eq_ignore_ascii_case("ice") {
        Some(ShootEffect::Ice as u8)
    } else if name.eq_ignore_ascii_case("stoneearth") {
        Some(ShootEffect::Earth as u8)
    } else if name.eq_ignore_ascii_case("holy") {
        Some(ShootEffect::Holy as u8)
    } else if name.eq_ignore_ascii_case("suddendeath") {
        Some(ShootEffect::SuddenDeath as u8)
    } else if name.eq_ignore_ascii_case("energyball") {
        Some(ShootEffect::EnergyBall as u8)
    } else if name.eq_ignore_ascii_case("smallholy") {
        Some(ShootEffect::SmallHoly as u8)
    } else if name.eq_ignore_ascii_case("smallearth") {
        Some(ShootEffect::SmallEarth as u8)
    } else if name.eq_ignore_ascii_case("explosion") {
        Some(ShootEffect::Explosion as u8)
    } else {
        debug!(shooteffect = name, "unknown monster shooteffect");
        None
    }
}

/// TFS data-pack `areaeffect` name → 772 `CONST_ME_*` wire byte
/// (`tools.cpp:497` `magicEffectNames`; 772 `const.h:11-35`). Returns the raw
/// on-wire byte used by `broadcast_magic_effect` (`sendMagicEffect`). Numbers above 25 are
/// newer than 7.72; only files of a version overlay name them.
fn parse_area_effect_name(name: &str) -> Option<u8> {
    let byte = match name.to_ascii_lowercase().as_str() {
        "redspark" => 1,      // CONST_ME_DRAWBLOOD
        "bluebubble" => 2,    // CONST_ME_LOSEENERGY
        "poff" => 3,          // CONST_ME_POFF
        "yellowspark" => 4,   // CONST_ME_BLOCKHIT
        "explosionarea" => 5, // CONST_ME_EXPLOSIONAREA
        "explosion" => 6,     // CONST_ME_EXPLOSIONHIT
        "firearea" => 7,      // CONST_ME_FIREAREA
        "yellowbubble" => 8,  // CONST_ME_YELLOW_RINGS
        "greenbubble" => 9,   // CONST_ME_GREEN_RINGS
        "blackspark" => 10,   // CONST_ME_HITAREA
        "teleport" => 11,     // CONST_ME_TELEPORT
        "energy" => 12,       // CONST_ME_ENERGYHIT
        "blueshimmer" => 13,  // CONST_ME_MAGIC_BLUE
        "redshimmer" => 14,   // CONST_ME_MAGIC_RED
        "greenshimmer" => 15, // CONST_ME_MAGIC_GREEN
        "fire" => 16,         // CONST_ME_HITBYFIRE
        "greenspark" => 17,   // CONST_ME_HITBYPOISON
        "mortarea" => 18,     // CONST_ME_MORTAREA
        "greennote" => 19,    // CONST_ME_SOUND_GREEN
        "rednote" => 20,      // CONST_ME_SOUND_RED
        "poison" => 21,       // CONST_ME_POISONAREA
        "yellownote" => 22,   // CONST_ME_SOUND_YELLOW
        "purplenote" => 23,   // CONST_ME_SOUND_PURPLE
        "bluenote" => 24,     // CONST_ME_SOUND_BLUE
        "whitenote" => 25,    // CONST_ME_SOUND_WHITE
        // 7.8 to 8.60, for the monsters of those versions.
        "bubbles" => 26,
        "craps" => 27,
        "giftwraps" => 28,
        "yellowfirework" => 29,
        "redfirework" => 30,
        "bluefirework" => 31,
        "stun" => 32,
        "sleep" => 33,
        "watercreature" => 34,
        "groundshaker" => 35,
        "hearts" => 36,
        "fireattack" => 37,
        "energyarea" => 38,
        "smallclouds" => 39,
        "holydamage" => 40,
        "bigclouds" => 41,
        "icearea" => 42,
        "icetornado" => 43,
        "iceattack" => 44,
        "stones" => 45,
        "smallplants" => 46,
        "carniphila" => 47,
        "purpleenergy" => 48,
        "yellowenergy" => 49,
        "holyarea" => 50,
        "bigplants" => 51,
        "cake" => 52,
        "giantice" => 53,
        "watersplash" => 54,
        "plantattack" => 55,
        "bats" => 67,
        "smoke" => 68,
        "insects" => 69,
        _ => {
            debug!(
                areaeffect = name,
                "monster areaeffect not mapped to a 772 effect"
            );
            return None;
        }
    };
    Some(byte)
}

#[cfg(test)]
#[path = "monster_combat_tests.rs"]
mod tests;
