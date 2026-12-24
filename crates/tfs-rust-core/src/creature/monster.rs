//! Monster AI (native Rust; Lua `onThink` only if registered).
// C++ reference: `monster.cpp` `Monster::onThink`, `searchTarget`, `getDistanceStep`.

use std::sync::Arc;
use tfs_rust_common::ItemTypeId;

use crate::creature::base::CreatureBase;
use crate::creature::monster_combat::{MonsterSpell, combat_from_monster_type};
use crate::creature::monster_inventory::MonsterInventory;
use crate::creature::script_event_names::ScriptEventNames;
use crate::ids::CreatureId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::BloodType;
use tfs_rust_content::monsters::{ElementModifiers, MonsterType, MonsterTypeFlags};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonsterAiPhase {
    Idle,
    Chase,
    Flee,
    ReturnToSpawn,
}

/// 772 reference `STATE` — `enums.hh`; used by both eras (Phase 3: 1098 now runs 772 monster AI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MonsterState {
    /// Spawn default — `crnonpl.cc:1516` `TNonplayer` constructor.
    #[default]
    Sleeping,
    /// Awake non-combat — `crnonpl.cc:2388`.
    Idle,
    /// Hit while not in combat posture — E5 sets; `crnonpl.cc:2278`.
    UnderAttack,
    /// Melee posture — `crnonpl.cc:2706`.
    Attacking,
    /// Flee posture after damage — E5 sets; `crnonpl.cc:2282`.
    Panic,
}

/// AI flags and combat data copied from [`MonsterType`] at spawn.
#[derive(Debug, Clone)]
pub struct MonsterAiConfig {
    pub target_distance: i32,
    pub run_away_health: i32,
    pub static_attack_chance: u32,
    pub can_push_creatures: bool,
    pub can_push_items: bool,
    pub pushable: bool,
    pub is_hostile: bool,
    /// C++ `MonsterType::changeTargetSpeed` — `monsters.h`.
    pub change_target_speed: u32,
    /// C++ `MonsterType::changeTargetChance` — `monsters.h`.
    pub change_target_chance: i32,
    /// 772 `RaceData[].LoseTarget` — random target drop per idle (`crnonpl.cc:2381`).
    pub lose_target_percent: u8,
    /// 772 cumulative `Strategy[]` thresholds (`crnonpl.cc:2424`); default nearest-only.
    pub strategy_nearest: u8,
    pub strategy_health: u8,
    pub strategy_damage: u8,
    /// 772 `RaceData[].Talks` — idle talk RNG gate (`crnonpl.cc:2392`).
    pub talks: u8,
    /// TVP-772 `<attack name="melee" skill= attack=>` — feeds `probe_value` / `max_melee_damage_monster`.
    pub melee_skill: i32,
    pub melee_attack: i32,
    /// Race fist `NextLevel` (= `Delta`) and `FactorPercent` (`TSkillBase::SetSkills`,
    /// crskill.cc:1162-1184); `<attack name="melee" skill_next_level= skill_factor=>`.
    pub melee_next_level: i32,
    pub melee_factor_percent: i32,
    /// Race `CarryStrength` in oz (`.mon` `Skills`); `None` = no weight limit.
    pub carry_strength: Option<u32>,
    /// Melee poison tail cycles — `crcombat.cc:660`, `<attack poisoncycles=`.
    pub poison_cycles: i32,
    /// `<defenses armor= defense=>` — `crcombat.cc:285`, `GetDefendDamage`.
    pub armor: i32,
    pub defense: i32,
    /// `<immunity poison="1"/>` at spawn — `crmain.cc:548` `NoPoison`.
    pub immunity_poison: bool,
    /// `<immunity fire="1"/>` — `crmain.cc:549` `NoBurning`.
    pub immunity_fire: bool,
    /// `<immunity energy="1"/>` — `crmain.cc:550` `NoEnergy`.
    pub immunity_energy: bool,
    /// `<immunity lifedrain="1"/>` — `crmain.cc:619` `NoLifeDrain`. PC-3 (M3′).
    pub immunity_life_drain: bool,
    /// `<immunity invisible="1"/>` — `crmain.cc:1493` `SeeInvisible`.
    pub see_invisible: bool,
    /// `<immunity physical="1"/>` — `crmain.cc:615` `RaceData[Race].NoHit`. Physical damage
    /// immunity: `Damage(PHYSICAL)` emits `EFFECT_BLOCK_HIT` (4) and returns 0.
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
    /// Non-melee attacks from `<attacks>` — idle CASTING (E4).
    pub spells: Vec<MonsterSpell>,
    /// 772 `RaceData[].Talk` text list — `<voices><voice sentence="…"/></voices>`
    /// (`crnonpl.cc:2442`, `crmain.cc:1551`). Empty = no broadcast (gate still draws for RNG parity).
    pub talk_texts: Arc<[String]>,
    /// `CreatureEvent` names of the monster file (`events`).
    pub events: Arc<[String]>,
}

impl Default for MonsterAiConfig {
    fn default() -> Self {
        let d = MonsterTypeFlags::default();
        Self {
            target_distance: d.target_distance,
            run_away_health: d.run_away_health,
            static_attack_chance: d.static_attack_chance,
            can_push_creatures: d.can_push_creatures,
            can_push_items: d.can_push_items,
            pushable: d.pushable,
            is_hostile: d.is_hostile,
            change_target_speed: d.change_target_speed,
            change_target_chance: d.change_target_chance,
            lose_target_percent: d.lose_target_percent,
            strategy_nearest: d.strategy_nearest,
            strategy_health: d.strategy_health,
            strategy_damage: d.strategy_damage,
            talks: 0,
            melee_skill: 0,
            melee_attack: 0,
            melee_next_level: 0,
            melee_factor_percent: 0,
            carry_strength: None,
            poison_cycles: 0,
            armor: 0,
            defense: 0,
            immunity_poison: false,
            immunity_fire: false,
            immunity_energy: false,
            immunity_life_drain: false,
            see_invisible: false,
            immunity_physical: false,
            immunity_paralyze: false,
            immunity_outfit: false,
            immunity_ice: false,
            immunity_holy: false,
            immunity_death: false,
            elements: ElementModifiers::default(),
            spells: Vec::new(),
            talk_texts: Arc::from([]),
            events: Arc::from([]),
        }
    }
}

impl From<MonsterTypeFlags> for MonsterAiConfig {
    fn from(f: MonsterTypeFlags) -> Self {
        Self {
            target_distance: f.target_distance,
            run_away_health: f.run_away_health,
            static_attack_chance: f.static_attack_chance,
            can_push_creatures: f.can_push_creatures,
            can_push_items: f.can_push_items,
            pushable: f.pushable,
            is_hostile: f.is_hostile,
            change_target_speed: f.change_target_speed,
            change_target_chance: f.change_target_chance,
            lose_target_percent: f.lose_target_percent,
            strategy_nearest: f.strategy_nearest,
            strategy_health: f.strategy_health,
            strategy_damage: f.strategy_damage,
            talks: 0,
            melee_skill: 0,
            melee_attack: 0,
            melee_next_level: 0,
            melee_factor_percent: 0,
            carry_strength: None,
            poison_cycles: 0,
            armor: 0,
            defense: 0,
            immunity_poison: false,
            immunity_fire: false,
            immunity_energy: false,
            immunity_life_drain: false,
            see_invisible: false,
            immunity_physical: false,
            immunity_paralyze: false,
            immunity_outfit: false,
            immunity_ice: false,
            immunity_holy: false,
            immunity_death: false,
            elements: ElementModifiers::default(),
            spells: Vec::new(),
            talk_texts: Arc::from([]),
            events: Arc::from([]),
        }
    }
}

impl MonsterAiConfig {
    /// Full spawn config: movement flags + combat snapshot from parsed monster type.
    pub fn from_monster_type(mtype: &MonsterType) -> Self {
        let mut cfg = Self::from(mtype.flags);
        let combat = combat_from_monster_type(mtype);
        cfg.melee_skill = combat.melee_skill;
        cfg.melee_attack = combat.melee_attack;
        cfg.melee_next_level = combat.melee_next_level;
        cfg.melee_factor_percent = combat.melee_factor_percent;
        cfg.carry_strength = mtype.carry_strength;
        cfg.poison_cycles = combat.poison_cycles;
        cfg.armor = combat.armor;
        cfg.defense = combat.defense;
        cfg.immunity_poison = combat.immunity_poison;
        cfg.immunity_fire = combat.immunity_fire;
        cfg.immunity_energy = combat.immunity_energy;
        cfg.immunity_life_drain = combat.immunity_life_drain;
        cfg.see_invisible = combat.see_invisible;
        cfg.immunity_physical = combat.immunity_physical;
        cfg.immunity_paralyze = combat.immunity_paralyze;
        cfg.immunity_outfit = combat.immunity_outfit;
        cfg.immunity_ice = combat.immunity_ice;
        cfg.immunity_holy = combat.immunity_holy;
        cfg.immunity_death = combat.immunity_death;
        cfg.elements = combat.elements;
        cfg.spells = combat.spells;
        cfg.talk_texts = Arc::from(mtype.talk_texts.clone());
        cfg.events = Arc::from(mtype.events.clone());
        // 772 `RaceData[].Talks` is the count of `Talk` entries (`crmain.cc:1552`).
        cfg.talks = cfg.talk_texts.len().min(u8::MAX as usize) as u8;
        cfg
    }
}

#[derive(Debug, Clone)]
pub struct Monster {
    pub base: CreatureBase,
    pub spawn_position: Position,
    /// CipSoft `TMonsterhome::Radius` — per-home roam radius (axis box) used by the non-attacking
    /// `MovePossible` leash (`crnonpl.cc:2148-2157`, `MonsterhomeInRange`). `<= 0` is `Home == 0`
    /// — never leashed. Set from the spawn zone `radius` at spawn time.
    pub home_radius: i32,
    /// CipSoft `TCreature::Radius` — per-creature max Chebyshev distance from `start_position`
    /// (`crmain.cc:174`, default `INT_MAX`; raid `Wave->Radius` at `crmain.cc:2061`).
    /// Distinct from `home_radius`. `i32::MAX` never rejects. Attacking and Panic skip it.
    pub radius: i32,
    /// CipSoft `TCreature::startx/starty/startz` — the tile the monster was created on
    /// (`TMonster::TMonster`, `crnonpl.cc:2002`). The original binary measures `Radius` from
    /// here in `TMonster::MovePossible` (fusion32 measures from `posx/posy`).
    pub start_position: Position,
    pub ai_phase: MonsterAiPhase,
    pub think_interval_ms: u32,
    /// Script event names. Native idle still runs when `onThink` is registered.
    pub registered_creature_events: ScriptEventNames,
    pub target_distance: i32,
    pub run_away_health: i32,
    pub static_attack_chance: u32,
    pub can_push_creatures: bool,
    pub can_push_items: bool,
    pub pushable: bool,
    pub is_hostile: bool,
    pub is_idle: bool,
    /// 772 combat/lifecycle posture — `enums.hh` `STATE`; 1098 ignores.
    pub state: MonsterState,
    /// Last `(state, chase_mode)` emitted to chase JSONL — harness dedupe only.
    /// `chase_mode` lives on [`CreatureBase`] (shared with players); this dedupe key reads it.
    pub(crate) last_combat_trace: Option<(MonsterState, crate::creature::ChaseMode)>,
    /// True while `IdleStimulus` is on the stack. Blocks a yield from re-entering
    /// the same pass (`monster_set_follow_creature` → `request_idle_stimulus`).
    pub(crate) in_idle_stimulus: bool,
    /// 8.0 / 10.98: this body was removed from other clients' tiles for invisibility.
    /// A second cast must not send another `0x6C` (that deletes the next object).
    pub(crate) invis_removed_from_clients: bool,
    pub walking_to_spawn: bool,
    pub change_target_speed: u32,
    pub change_target_chance: i32,
    pub lose_target_percent: u8,
    pub strategy_nearest: u8,
    pub strategy_health: u8,
    pub strategy_damage: u8,
    pub talks: u8,
    /// 772 `RaceData[].Talk` text list — `<voices>` (`crnonpl.cc:2442`). Empty = no broadcast.
    pub talk_texts: Arc<[String]>,
    pub melee_skill: i32,
    /// 772 `Skills[SKILL_FIST]->MDAct` — set by `TStrengthImpact` (`magic.cc:302-340`) and
    /// zeroed when its timer runs out (`TSkillProbe::Event`, `crskill.cc:641-658`).
    pub fist_mdact: i32,
    /// The name 7.72 puts on the wire: `TMonster::Name` (article + race name) after its
    /// first space (`sending.cc:229-238`). `None` sends `base.name`.
    pub wire_name: Option<String>,
    /// 772 fist skill progress (`TSkillProbe`, crskill.cc:383-501): `Exp` counts up from
    /// 0 and the skill rises each time it reaches `NextLevel`.
    pub fist_exp: i64,
    pub fist_next_level: i64,
    /// Race fist `Min` (= `Actual`), `Delta` and `FactorPercent` for `GetExpForLevel`.
    pub fist_min: i32,
    pub fist_delta: i64,
    pub fist_factor_percent: i32,
    /// Race `CarryStrength` in oz; `None` = no weight limit.
    pub carry_strength: Option<u32>,
    pub melee_attack: i32,
    pub poison_cycles: i32,
    /// Effective armor after `CheckCombatValues` (race + equipped). Prefer
    /// [`GameWorld::monster_get_armor_strength`] for strike snapshots.
    pub armor: i32,
    /// Race/fist defense when no shield/weapon; overwritten only by race spawn.
    /// Strike snapshots use [`GameWorld::monster_get_defend_value`].
    pub defense: i32,
    /// Immutable race armor from `<defenses armor=>` / `RaceData.Armor` — `GetArmorStrength` base.
    pub race_armor: i32,
    /// Immutable race defense from `<defenses defense=>` / `RaceData.Defend`.
    pub race_defense: i32,
    /// Immutable race melee attack — `CheckCombatValues` weapon override base.
    pub race_melee_attack: i32,
    /// Immutable race fist skill — `ProbeValue` skill for unequipped defend.
    pub race_melee_skill: i32,
    pub immunity_poison: bool,
    /// `<immunity fire="1"/>` — `crmain.cc:549` `NoBurning`.
    pub immunity_fire: bool,
    /// `<immunity energy="1"/>` — `crmain.cc:550` `NoEnergy`.
    pub immunity_energy: bool,
    /// `<immunity lifedrain="1"/>` — `crmain.cc:619` `NoLifeDrain`. PC-3 (M3′).
    pub immunity_life_drain: bool,
    /// `<immunity invisible="1"/>` — `crmain.cc:1493` `SeeInvisible`.
    pub see_invisible: bool,
    /// `<immunity physical="1"/>` — `crmain.cc:615` `RaceData[Race].NoHit`. Physical damage
    /// immunity: `Damage(PHYSICAL)` emits `EFFECT_BLOCK_HIT` (4) and returns 0.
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
    /// Race XP grant on death — `MonsterType.experience` / `crcombat.cc:908`.
    pub experience: u32,
    /// 772 `Skills[SKILL_LEVEL]->Exp` — `TSkillLevel::Increase` (`crskill.cc:249`,
    /// `crcombat.cc:957`). Race `SetSkills` rarely overwrites `SKILL_LEVEL`, so
    /// `NextLevel` stays unreachable (`TSkill::Reset`); this only accumulates Exp.
    pub skill_level_exp: u64,
    /// `<look corpse=…>` item id for death drop — `crmain.cc:204`.
    pub corpse_id: ItemTypeId,
    /// Blood family — on-hit effect + death/hit splash liquid. Set at spawn from `MonsterType.race`
    /// (`crmain.cc:706-776` on-hit, `crmain.cc:207-226` death pool).
    pub blood: BloodType,
    /// Spawn-rolled bag + equip — `crnonpl.cc:2050`.
    pub inventory: MonsterInventory,
    /// C++ `Monster::targetChangeTicks` — `monster.cpp` `onThinkTarget`.
    pub target_change_ticks: u32,
    /// C++ `Monster::targetChangeCooldown`.
    pub target_change_cooldown: u32,
    /// C++ `Monster::targetList` — live hostile creature ids in view.
    pub opponent_ids: Vec<CreatureId>,
    /// C++ `Monster::friendList`.
    pub friend_ids: Vec<CreatureId>,
    /// C++ `Monster::setID` — auto-incrementing wire id starting at `0x40000000`
    /// (`monster.h:43-46`, `monster.cpp:18`). Never reused across spawns, preventing
    /// wire-id collisions when SlotMap slots are recycled (dead dragon → new skeleton
    /// at the same slot would share a wire-id without this, making the client show the
    /// stale dragon sprite with no name/HP bar).
    pub wire_id: u32,
    /// 772 `LifeEndRound` — timed despawn drained by `IdleStimulus` (`crnonpl.cc:2352`).
    /// Set at raid spawn (`crmain.cc` ProcessMonsterRaids). `None` ≡ 0 (no timed despawn).
    pub life_end_round: Option<u32>,
    /// Next `server_ms` a spell round may roll. Used only when
    /// [`crate::formulas::MonsterSpellCadence::Round`] is selected. `0` means ready.
    pub spell_round_ready_ms: u64,
}

impl Monster {
    pub fn new(base: CreatureBase, spawn: Position) -> Self {
        Self::with_config(base, spawn, MonsterAiConfig::default())
    }

    pub fn with_config(mut base: CreatureBase, spawn: Position, config: MonsterAiConfig) -> Self {
        base.damage_map.clear();
        let start_position = base.position;
        Self {
            base,
            spawn_position: spawn,
            home_radius: 0,
            radius: i32::MAX,
            start_position,
            ai_phase: MonsterAiPhase::Idle,
            think_interval_ms: 1000,
            registered_creature_events: ScriptEventNames::from_names(&config.events),
            target_distance: config.target_distance,
            run_away_health: config.run_away_health,
            static_attack_chance: config.static_attack_chance,
            can_push_creatures: config.can_push_creatures,
            can_push_items: config.can_push_items,
            pushable: config.pushable,
            is_hostile: config.is_hostile,
            is_idle: true,
            state: MonsterState::Sleeping,
            last_combat_trace: None,
            in_idle_stimulus: false,
            invis_removed_from_clients: false,
            walking_to_spawn: false,
            change_target_speed: config.change_target_speed,
            change_target_chance: config.change_target_chance,
            lose_target_percent: config.lose_target_percent,
            strategy_nearest: config.strategy_nearest,
            strategy_health: config.strategy_health,
            strategy_damage: config.strategy_damage,
            talks: config.talks,
            talk_texts: config.talk_texts,
            melee_skill: config.melee_skill,
            fist_mdact: 0,
            wire_name: None,
            fist_exp: 0,
            fist_next_level: i64::from(config.melee_next_level),
            fist_min: config.melee_skill,
            fist_delta: i64::from(config.melee_next_level),
            fist_factor_percent: config.melee_factor_percent,
            carry_strength: config.carry_strength,
            melee_attack: config.melee_attack,
            poison_cycles: config.poison_cycles,
            armor: config.armor,
            defense: config.defense,
            race_armor: config.armor,
            race_defense: config.defense,
            race_melee_attack: config.melee_attack,
            race_melee_skill: config.melee_skill,
            immunity_poison: config.immunity_poison,
            immunity_fire: config.immunity_fire,
            immunity_energy: config.immunity_energy,
            immunity_life_drain: config.immunity_life_drain,
            see_invisible: config.see_invisible,
            immunity_physical: config.immunity_physical,
            immunity_paralyze: config.immunity_paralyze,
            immunity_outfit: config.immunity_outfit,
            immunity_ice: config.immunity_ice,
            immunity_holy: config.immunity_holy,
            immunity_death: config.immunity_death,
            elements: config.elements,
            spells: config.spells,
            experience: 0,
            skill_level_exp: 0,
            corpse_id: ItemTypeId(0),
            blood: BloodType::Blood,
            inventory: MonsterInventory::default(),
            target_change_ticks: 0,
            target_change_cooldown: 0,
            opponent_ids: Vec::new(),
            friend_ids: Vec::new(),
            wire_id: 0,
            life_end_round: None,
            spell_round_ready_ms: 0,
        }
    }

    /// TFS `Monster::isPushable` — `monster.h` (`pushable && baseSpeed != 0`).
    /// Used by TFS-style monster-AI kick gates; **not** the 772 player-push gate
    /// (see [`GameWorld::player_push_creature`] / P-A).
    pub fn is_pushable(&self) -> bool {
        self.pushable && self.base.speed != 0
    }

    /// 772 `GetRaceUnpushable(Race)` — `crmain.cc:1356`, set by the `unpushable` race flag
    /// (`crmain.cc:1495`). This is the **race flag** only (Gate A of `CheckMoveObject`,
    /// `operate.cc:439`); the NON_PVP peaceful exception and Gate B/C are applied by the
    /// caller. Distinct from [`Monster::is_pushable`] (TFS `pushable && speed != 0`): 772
    /// Gate A does **not** consult `speed`, and a `speed == 0` monster is still pushable
    /// here unless its race is `unpushable`.
    pub fn race_unpushable(&self) -> bool {
        !self.pushable
    }

    /// 772 `TMonster::IsFleeing` — `crnonpl.cc:3152` (no master, HP at or below the threshold).
    pub fn is_fleeing(&self) -> bool {
        if self.base.is_summon() {
            return false;
        }
        self.run_away_health > 0 && self.base.health <= self.run_away_health
    }
}
