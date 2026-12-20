//! Era-tunable game-mechanics profile (`MechanicsProfile`) + Lua formula engine.
//!
//! Parallel to the wire `ProtocolCaps`: one struct selected by `clientVersion`. Shared 772 corpus
//! for pathing, spawn, and weakest-target (not formula knobs). Later-era extras are gated.
//! No `if version` checks scatter through `tfs-rust-core` — the game thread reads this profile.
//!
//! **Two tiers** (design `docs/PROTOCOL_VERSIONING.md` §12.11, §12.13):
//! - **Tier 1** — scalars/tables loaded once into [`MechanicsProfile`] (Copy, zero per-call cost).
//! - **Tier 2** — optional Lua override functions in [`FormulaHooks`]; native fast path when absent.
//!
//! **C++ reference (behavior / outcomes — 772, clean-room R12):**
//! - Beat 200 ms — `tibia-game-master/src/config.cc` `Beat = 200`.
//! - Speed `GoStrength*2 + 80` — `crmain.cc:445` `TCreature::GetSpeed`.
//! - Step delay `ceil((wp*1000/speed)/Beat)*Beat` — `cract.cc:1462` `TCreature::NotifyGo`.
//! - Path cost terrain-weighted, diagonal 3× — `cract.cc:136–183` `TShortway`.
//! - Attack 2000 ms / defense 2000 ms gate — `crcombat.cc:145,241` `TCombat::DelayAttack`/`GetDefendDamage`.
//! - Melee `max(0, Atk−Def)` then randomized armor `(A/2)+rand(A/2)` — `crcombat.cc:285,649`.
//! - Weapon damage `((rand%100+rand%100)/2)*(skill*5+50)*max/10000` — `crskill.cc:535` `TSkillProbe::ProbeValue`.
//! - Fight modes off `+20%` atk / `−40%` def, def `−40%` atk / `+80%` def — `crcombat.cc:222,250`.
//! - Fire 10 dmg / 8 ticks, energy 25 dmg / 10 ticks — `crskill.cc:1064,1090`.
//! - Spell mult `2*level + 3*magicLevel`, flag clamps — `magic.cc:784` `ComputeDamage`.
//! - Level exp `(((L-6)*L+17)*L-12)/6 * Delta` — `crskill.cc:352` `TSkillLevel::GetExpForLevel`.
//!
//! **C++ reference (structure — TFS pack / 1098 gated extras):** repo-root `src/creature.cpp`
//! (`getStepDuration`), `weapons.cpp`, `condition.cpp`, `vocation.cpp`. Pathing is decompile
//! `TShortway`, not TFS `getPathMatching`.

use std::path::Path;
use tfs_rust_common::saturate;

use mlua::{Lua, Value};
use tfs_rust_common::ProtocolVersion;

use crate::skill_timer::SkillTimers;

/// A* edge-cost model (`pathfinding.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathCostModel {
    /// TFS 1.4.2 — `MAP_NORMALWALKCOST = 10`, `MAP_DIAGONALWALKCOST = 25` (`map.cpp`).
    Fixed,
    /// 772 — terrain-speed-weighted waypoints, diagonal costs 3× the tile (`cract.cc` `TShortway`).
    TerrainWeighted,
}

/// A* expansion direction — always 772 reverse `TShortway`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathSearchModel {
    /// Reverse search destination → origin (`cract.cc:7` `TShortway`).
    Reverse,
}

/// Armor mitigation model (combat).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmorReduction {
    /// TFS classic — subtract full armor value (`creature.cpp` ~532).
    Full,
    /// 772 — `(Armor/2) + rand()%(Armor/2)` when `Armor >= 2` (`crcombat.cc:303`).
    Randomized,
}

/// Monster "weakest target" comparison metric (`monster/ai.rs` target strategy).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeakestTargetMetric {
    /// 772 — current HP (`crnonpl.cc` `Strategy`).
    CurrentHp,
    /// TFS — max HP (`monsters.cpp` `<targetstrategy>`).
    MaxHp,
}

/// Monster distance-keeping range (`monster/distance_step.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistanceKeep {
    /// TFS — per-`MonsterType` `targetDistance`.
    PerType,
    /// Fixed override range for all monsters.
    Fixed(i32),
}

/// Player death-loss model (`formulas.deathPenalty`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeathPenaltyModel {
    /// 772 flat percent with counted quest blessings — `TPlayer::Death` (`crplayer.cc:344-360`).
    Flat,
    /// Level-scaled loss curve with blessing bits (`death_loss_fraction`).
    Curve,
}

/// 772 flat death-penalty percent — `TPlayer::Death` (`crplayer.cc:344-360`).
///
/// `LossPercent = (promoted ? promoted_percent : base_percent) - blessing_count * per_blessing`,
/// applied as `DecreasePercent(LossPercent)` to exp + all 8 skills (`crskill.cc:73-77`).
/// Used when `death_penalty_model == Flat`; 1098 uses the curve (`death_loss_fraction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeathPenalty {
    /// Base loss percent when not promoted (772: 10).
    pub base_percent: i32,
    /// Loss percent when promoted (772: 7).
    pub promoted_percent: i32,
    /// Reduction per blessing (772: 1, max 5 blessings).
    pub per_blessing: i32,
}

impl DeathPenalty {
    /// Compute the flat loss fraction for the 772 model.
    /// Returns `loss_percent / 100.0`, clamped to `[0, 1]`.
    pub fn loss_fraction(&self, promoted: bool, blessings: i32) -> f64 {
        let base = if promoted {
            self.promoted_percent
        } else {
            self.base_percent
        };
        let percent = (base - blessings * self.per_blessing).max(0);
        f64::from(percent) / 100.0
    }
}

/// Walk/step timing speed model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepSpeedModel {
    /// TFS — per-tile duration from `floor(A*log((stepSpeed/2)+B)+C)` (`creature.cpp` `getStepDuration`).
    TfsLog,
    /// 772 linear — `GetSpeed = 2*GoStrength+80`, delay `(ground*1000)/speed` (`crmain.cc:445`, `cract.cc:1462`).
    LinearGo,
}

/// Damage text format — K10 (`game_world/spectators.rs` combat damage notify).
/// 772 attributes the attacker; 1098 uses a simpler "You lose N hitpoints." form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageTextFormat {
    /// 772 — "You lose N hitpoints due to an attack by X." / "You lose N hitpoints."
    AttackerAttribution,
    /// 1098 — "You lose N hitpoints." (no attacker attribution)
    SimpleLoss,
}

/// Container window cid allocation model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerWindowAlloc {
    /// 772 `UseContainer` — client supplies `NextContainerNr` verbatim (`moveuse.cc:1536`).
    ClientChooses,
    /// TFS 1.4.2 — server searches for a free window slot (`player.cpp` `addContainer`).
    ServerAllocates,
}

/// Startup-selected player speed scaling policy (loaded once from `formulas.playerSpeed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerSpeedModel {
    /// Keep era-native behavior (`StepSpeedModel` default for the active protocol version).
    EraDefault,
    /// Classic 772 linear (`GetSpeed = 2*go + 80`).
    Classic772,
    /// TFS 10.x logarithmic speed curve (`A*ln((go/2)+B)+C`).
    Retail1098,
    /// Logarithmic diminishing-returns curve anchored to classic progression.
    BalancedLog,
}

/// Probe-based physical damage tuning constants (startup-loaded Tier-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamageProbeTuning {
    /// Multiplier in `attack * (skill * skill_mult + skill_base)`.
    pub skill_mult: i32,
    /// Base term in `attack * (skill * skill_mult + skill_base)`.
    pub skill_base: i32,
    /// Random upper bound (inclusive) for each roll term.
    pub random_max: i32,
}

/// Player weapon-attack roll constants (`formulas.attackTuning`).
///
/// `max = attack * (skill * skill_mult + skill_base) / divisor + level / level_div`, rolled with
/// the `ProbeValue` dice (`crskill.c` `TSkillProbe::ProbeValue`). 772 is `5 / 50 / 100` with no
/// level term, which is the decompile's `GetAttackDamage`. 800 is the owner-approved post-8.0
/// theory `attack * (skill + 4) / 14 + level / 5` (no CipSoft source). Monsters and the defense
/// roll stay on [`DamageProbeTuning`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttackTuning {
    /// Multiplier on the skill.
    pub skill_mult: i32,
    /// Flat term added to the scaled skill.
    pub skill_base: i32,
    /// Divisor of `attack * (skill * skill_mult + skill_base)`.
    pub divisor: i32,
    /// Adds `level / level_div` to the maximum. 0 turns the level term off.
    pub level_div: i32,
    /// Distance attacks roll from `level / distance_min_level_div`. 0 rolls from 0.
    pub distance_min_level_div: i32,
}

/// Berserk (`exori`) formula.
///
/// 7.72 ([`BerserkModel::Classic`]) is `magic.cc:3557-3561`: `ComputeDamage(80, 20)` then
/// `level * scaled / 25`, costing `level * 4` mana. The 8.0 summer update made it a flat-cost
/// weapon spell (`BerserkModel::Weapon`): a uniform roll between
/// `level / level_div + skill * attack * min_mult + min_base` and the same with `max_*`.
/// The 8.0 numbers are a theory (TibiaWiki's post-8.0 shape); there is no CipSoft source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BerserkTuning {
    /// Which formula runs.
    pub model: BerserkModel,
    /// Flat mana cost in weapon mode.
    pub mana: u32,
    /// Adds `level / level_div` to both ends. 0 turns the level term off.
    pub level_div: i32,
    /// `skill * attack` multiplier for the minimum.
    pub min_mult: f64,
    /// Flat term added to the minimum.
    pub min_base: i32,
    /// `skill * attack` multiplier for the maximum.
    pub max_mult: f64,
    /// Flat term added to the maximum.
    pub max_base: i32,
}

/// Berserk formula family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BerserkModel {
    /// 7.72 magic-level berserk with `level * 4` mana.
    Classic,
    /// Post-8.0 weapon-skill berserk with a flat mana cost.
    Weapon,
}

impl BerserkTuning {
    /// 7.72 berserk. The weapon fields are unused.
    pub const CLASSIC_772: Self = Self {
        model: BerserkModel::Classic,
        mana: 0,
        level_div: 0,
        min_mult: 0.0,
        min_base: 0,
        max_mult: 0.0,
        max_base: 0,
    };
    /// Theorized post-8.0 berserk: 115 mana, `level / 5 + skill * attack * 0.03 + 7` to
    /// `level / 5 + skill * attack * 0.05 + 11`.
    pub const WEAPON_800: Self = Self {
        model: BerserkModel::Weapon,
        mana: 115,
        level_div: 5,
        min_mult: 0.03,
        min_base: 7,
        max_mult: 0.05,
        max_base: 11,
    };
}

impl AttackTuning {
    /// 772 `ProbeValue` constants taken from the shared probe tuning.
    pub const fn classic(probe: DamageProbeTuning) -> Self {
        Self {
            skill_mult: probe.skill_mult,
            skill_base: probe.skill_base,
            divisor: 100,
            level_div: 0,
            distance_min_level_div: 0,
        }
    }
}

/// Randomized armor tuning constants (startup-loaded Tier-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArmorRandomTuning {
    /// Minimum armor to use randomized mode.
    pub min_armor_for_random: i32,
    /// Divisor for randomized range (`armor/divisor`).
    pub divisor: i32,
}

/// How combat skill tries are scaled per probe (`TSkillProbe::Increase(1)` vs TFS `rateSkill`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillTryScaling {
    /// 772 — flat `Increase(1)` (`crskill.cc:535-538`).
    Flat,
    /// 1098 / TFS — `1 * rateSkill` via `ConfigManager::scale_tries`.
    Rated,
}

/// Per-skill tries curve constants for `req_skill_tries` (PC-5).
///
/// Distinct from [`DamageProbeTuning::skill_base`] (probe formula always 50).
/// Indices 0..6 = fist, club, sword, axe, dist, shielding, fishing — `human.mon` Delta/Min
/// (`crskill.cc:472-496`); magic uses separate `magic_*` fields (TFS `getReqMana`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkillTriesTuning {
    /// Per-skill `Delta` / TFS `skillBase` — `{50,50,50,50,30,100,20}`.
    pub skill_base: [u64; 7],
    /// Per-skill minimum trainable level — combat skills 10.
    pub min_level: [i32; 7],
    /// Magic-level `skill_base` (TFS `1600 * manaMultiplier^(magLevel-1)`).
    pub magic_skill_base: u64,
    /// Magic-level `min_level` (0 — not `MINIMUM_SKILL_LEVEL`).
    pub magic_min_level: i32,
}

impl SkillTriesTuning {
    /// `human.mon` / TFS 1098 `skillBase` defaults (same for both eras).
    pub const fn classic() -> Self {
        Self {
            skill_base: [50, 50, 50, 50, 30, 100, 20],
            min_level: [10, 10, 10, 10, 10, 10, 10],
            magic_skill_base: 1600,
            magic_min_level: 0,
        }
    }
}

/// Linear go strength speed — `gameserver/src/creature.h` `getSpeed()` (`2*go + 80`).
#[inline]
pub fn linear_go_effective_speed(go_strength: i32) -> i32 {
    go_strength.saturating_mul(2).saturating_add(80).max(1)
}

/// Spawn behavior when a player is near the spawn point (`spawn/lifecycle.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnNearPlayer {
    /// TFS — block the spawn while a player occupies the block tile (`spawn.cpp`).
    Block,
    /// 772 — shrink the spawn radius, still spawn further out (`crnonpl.cc:1414`).
    RadiusShrink,
}

/// Tile search used when placing spawn slots (`spawn/lifecycle.rs` / `spawn/placement.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnPlacement {
    /// TFS `Map::placeCreature` offset shuffle (`map.cpp`, `spawn.cpp`).
    TfsShuffle,
    /// 772 `SearchSpawnField` BFS + `LoadMonsterhomes` slot rules (`info.cc`, `crnonpl.cc`).
    Classic772Bfs,
}

/// Respawn timer model — audit Finding 18 (`crnonpl.cc:1296` `StartMonsterhomeTimer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RespawnModel {
    /// TFS 1098 — fixed per-slot `spawntime_ms` (`spawn.cpp` `Spawn::checkSpawn`).
    Fixed,
    /// 772 `StartMonsterhomeTimer` — `random(regen/2, regen)` via glibc, scaled by online player
    /// count: `>800 → *2/5`, `>200 → *200/(n/2+100)`. Faster respawns under load.
    Monsterhome772,
}

/// Per-level experience curve (`skills` module).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelExpModel {
    /// TFS `Player::getExpForLevel` (`player.h:171`) — `(((L-6)*L+17)*L-12)/6 * 100`. Identical
    /// polynomial to 772 with `Delta = 100`.
    Tfs,
    /// 772 `(((L-6)*L+17)*L-12)/6 * delta` (`crskill.cc:352`) — same shape, era `Delta`.
    DeltaPoly,
}

/// Attack/defense fight-mode multipliers (offensive / balanced / defensive).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FightModes {
    /// Attack multiplier when in offensive mode (772 `1.20`, TFS `1.20`).
    pub offensive_atk: f64,
    /// Attack multiplier when in defensive mode (772 `0.60`, TFS `0.80`).
    pub defensive_atk: f64,
    /// Defense multiplier when in offensive mode (772 `0.60`, TFS `0.80`).
    pub offensive_def: f64,
    /// Defense multiplier when in defensive mode (772 `1.80`, TFS `1.20`).
    pub defensive_def: f64,
}

/// Per-Event DoT damage and ProcessSkills interval (`condition.rs` / `crskill.cc`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickSpec {
    /// Damage dealt each Event (`TSkillBurning::Event` = 10, energy = 25).
    pub dmg: i32,
    /// ProcessSkills rounds between Events — 772 `TSkill::MaxCount` (fire=8, energy=10).
    /// Not total duration; Cycle (Events remaining) is set separately from damage/XML.
    pub ticks: i32,
}

/// DoT condition constants by element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConditionTicks {
    /// 772 fire Event dmg=10, MaxCount=8 (`crskill.cc:1064`, `crmain.cc:600`).
    pub fire: TickSpec,
    /// 772 energy Event dmg=25, MaxCount=10 (`crskill.cc:1090`, `crmain.cc:610`).
    pub energy: TickSpec,
    /// Poison initial damage decays by `FactorPercent` per tick — start damage anchor (`crskill.cc:969`).
    pub poison_start: i32,
}

/// Which spell expression `player:computeSpell` uses.
///
/// `Scale` is 772 `ComputeDamage` (`magic.cc:784`).
/// `Additive` is the post-8.0 range `floor(level / levelDiv) + magicLevel * c + y`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellFormulaMode {
    Scale,
    Additive,
}

/// Spell damage coefficients.
///
/// Scale: `damage * (level_mult*level + magic_mult*magicLevel + magic_base) / 100
/// + level / level_add_div`. 772 is `2 / 3 / 0 / off` (`magic.cc:784`). 800 is `0 / 4 / 25 / 5`,
/// measured from real 8.0 footage (85 energy wave hits at level 204, magic level 83 and 84).
/// Additive: per-spell `c` / `y` live on the spell; `level_div` is shared (`1098.lua`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellCoeff {
    pub mode: SpellFormulaMode,
    pub level_mult: i32,
    pub magic_mult: i32,
    /// `floor(level / level_div)` in additive mode. `5` → +1 per 5 levels.
    pub level_div: i32,
    /// Scale mode: flat percent added to the multiplier. 0 for 772.
    pub magic_base: i32,
    /// Scale mode: adds `floor(level / level_add_div)` after scaling. 0 turns it off.
    pub level_add_div: i32,
}

impl SpellCoeff {
    /// 772 `ComputeDamage` (`magic.cc:784`): `damage * (2*level + 3*magicLevel) / 100`.
    pub const CLASSIC_772: Self = Self {
        mode: SpellFormulaMode::Scale,
        level_mult: 2,
        magic_mult: 3,
        level_div: 5,
        magic_base: 0,
        level_add_div: 0,
    };
    /// Post-8.1 `floor(level / 5) + magicLevel * x + y`, with `x` and `y` from each spell.
    pub const ADDITIVE: Self = Self {
        mode: SpellFormulaMode::Additive,
        level_mult: 2,
        magic_mult: 3,
        level_div: 5,
        magic_base: 0,
        level_add_div: 0,
    };
}

/// Classic NPC dialogue / stimulus knobs (772 `TalkStimulus` / `IdleStimulus` / `react`).
///
/// Domain: TFS NPC runtime; outcomes from `crnonpl.cc` / `operate.cc` / `strings.cc`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NpcTuning {
    /// `TFindCreatures(speech_range_x, speech_range_y, …)` half-extent (`operate.cc:2452`).
    pub speech_range_x: u16,
    pub speech_range_y: u16,
    /// Focus / queue keep range: `|dx| < focus_range_x` and `|dy| < focus_range_y` (`crnonpl.cc:1821`).
    pub focus_range_x: i32,
    pub focus_range_y: i32,
    /// Conversation timeout rounds after `LastTalk` (`crnonpl.cc:1720`).
    pub conversation_timeout_rounds: u32,
    /// Cap for `%1` / `%2` numeric captures (`crnonpl.cc:1041`).
    pub numeric_capture_cap: i32,
    /// Initial `TalkDelay` before first reply (`crnonpl.cc:1087`).
    pub reply_initial_delay_ms: u32,
    /// Added after each reply before length factor (`crnonpl.cc:1113`).
    pub reply_base_delay_ms: u32,
    /// `(byte_len / 2) * reply_byte_factor_ms` (`crnonpl.cc:1113`).
    pub reply_byte_factor_ms: u32,
    /// Keepalive `ToDoWait` while talking and within timeout (`crnonpl.cc:1721`).
    pub talking_keepalive_ms: u32,
    /// Max cardinal roam attempts per idle beat (`crnonpl.cc:1770`).
    pub idle_roam_attempts: u32,
    /// Post-roam (or failed roam) `ToDoWait` (`crnonpl.cc:1798` / `:1804`).
    pub idle_roam_delay_ms: u32,
    /// Sleep proximity search half-extent X (`TFindCreatures(10,10,…)` `crnonpl.cc:1762`).
    pub sleep_search_range_x: u16,
    /// Sleep proximity search half-extent Y.
    pub sleep_search_range_y: u16,
}

impl NpcTuning {
    /// 772 defaults from `tibia-game-master`.
    pub const fn classic_772() -> Self {
        Self {
            speech_range_x: 3,
            speech_range_y: 3,
            focus_range_x: 5,
            focus_range_y: 4,
            conversation_timeout_rounds: 30,
            numeric_capture_cap: 500,
            reply_initial_delay_ms: 1000,
            reply_base_delay_ms: 3100,
            reply_byte_factor_ms: 100,
            talking_keepalive_ms: 2000,
            idle_roam_attempts: 10,
            idle_roam_delay_ms: 2000,
            sleep_search_range_x: 10,
            sleep_search_range_y: 10,
        }
    }
}

/// How often a monster gets a spell-roll pass.
///
/// `machineGun` is 772 `TMonster::IdleStimulus` CASTING (`crnonpl.cc:2587`): every idle
/// rolls every spell, and several may fire. `round` is the later measured cadence: one
/// pass per interval, interval chosen from flee / melee / chase / range. The pass still
/// rolls every spell. There is no per-spell cooldown in either mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonsterSpellCadence {
    /// 772: a roll on every idle.
    MachineGun,
    /// One roll-pass per shared interval.
    Round,
}

/// Cadence for monster spell rolls. The round lengths are fixed.
///
/// Adjacent 2000 ms, at range or with no path 1000 ms, fleeing 1000 ms, a melee
/// monster still chasing 4000 ms. Those match the measured 7.7 round clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonsterSpellTuning {
    pub cadence: MonsterSpellCadence,
}

impl MonsterSpellTuning {
    const MELEE_MS: u32 = 2000;
    const RANGED_MS: u32 = 1000;
    const FLEE_MS: u32 = 1000;
    const CHASE_MS: u32 = 4000;

    /// 772 default: a roll on every idle.
    pub const fn classic_772() -> Self {
        Self {
            cadence: MonsterSpellCadence::MachineGun,
        }
    }

    /// Shared round length. `distance` is Chebyshev to the cast target; `None` is no target.
    pub fn round_interval_ms(
        self,
        fleeing: bool,
        distance: Option<i32>,
        has_follow_path: bool,
        target_distance: i32,
    ) -> u32 {
        if fleeing {
            return Self::FLEE_MS;
        }
        match distance {
            Some(d) if d <= 1 => Self::MELEE_MS,
            Some(_) if !has_follow_path => Self::RANGED_MS,
            Some(_) if target_distance <= 1 => Self::CHASE_MS,
            _ => Self::RANGED_MS,
        }
    }
}

/// Era-tuned mechanics knobs (Tier-1). `Copy` — read freely on the game thread, no per-call cost.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MechanicsProfile {
    /// Scheduler beat in ms. Fixed at 50; formula files cannot override it.
    pub beat_ms: u32,
    /// Walk-delay quantization in ms. Fixed at 50; formula files cannot override it.
    pub step_beat_ms: u32,
    /// Per-tile walk duration curve (TFS log vs 772 linear speed).
    pub step_speed: StepSpeedModel,
    /// Player speed scaling model loaded once from formulas.
    pub player_speed_model: PlayerSpeedModel,
    /// A* edge-cost model — corpus-locked terrain waypoints (`TShortway`).
    pub path_cost: PathCostModel,
    /// A* expansion direction — corpus-locked reverse dest→origin (`TShortway`).
    pub path_search: PathSearchModel,
    /// Flat attack interval in ms; `0` = use vocation/weapon `getAttackSpeed`.
    pub attack_speed_ms: u32,
    /// Defense re-roll gate in ms (CipSoft 2000).
    pub defense_gate_ms: u32,
    /// Armor mitigation model.
    pub armor: ArmorReduction,
    /// Fight-mode attack/defense multipliers.
    pub fight_modes: FightModes,
    /// Monster weakest-target metric — corpus-locked current HP.
    pub weakest_target_metric: WeakestTargetMetric,
    /// Monster distance-keeping range.
    pub distance_keep: DistanceKeep,
    /// Player death-loss model.
    pub death_penalty_model: DeathPenaltyModel,
    /// Whether vocation `meleeDamage` / `distDamage` multipliers scale the player attack roll.
    pub vocation_damage_multipliers: bool,
    /// Probe-value damage constants.
    pub damage_probe: DamageProbeTuning,
    /// Player weapon-attack roll constants.
    pub attack_tuning: AttackTuning,
    /// Randomized armor constants.
    pub armor_random: ArmorRandomTuning,
    /// DoT condition constants.
    pub conditions: ConditionTicks,
    /// Spawn-near-player policy — corpus-locked radius shrink.
    pub spawn_near_player: SpawnNearPlayer,
    /// Startup / respawn tile search — corpus-locked SearchSpawnField BFS.
    pub spawn_placement: SpawnPlacement,
    /// Respawn timer model — corpus-locked `StartMonsterhomeTimer` (`crnonpl.cc:1296`).
    pub respawn_model: RespawnModel,
    /// Exp attribution window in combat rounds (772 `GetMostDangerousAttacker` filter = 60).
    pub exp_attribution_rounds: u32,
    /// 772 `CombatList` capacity (`cr.hh:417` = 20).
    pub combat_list_slots: u32,
    /// PvP kill MaxLevel ratio numerator/denominator (`MaxLevel = (L * num) / den`, 772 `11/10`).
    /// Used by [`crate::combat::pvp_kill_experience_amount`] — not a pool cap.
    pub pvp_exp_cap_num: u32,
    pub pvp_exp_cap_den: u32,
    /// Spell damage coefficients.
    pub spell_coeff: SpellCoeff,
    /// Healing spell and rune coefficients (`formulas.heal`). 772 and 800 use the 772
    /// `ComputeDamage` scale; 10.98 uses the additive `level / 5 + magicLevel * x + y`.
    pub heal_coeff: SpellCoeff,
    /// Berserk (`exori`) formula and mana (`formulas.berserk`).
    pub berserk: BerserkTuning,
    /// Per-level experience curve.
    pub level_exp: LevelExpModel,
    /// 772 level-exp `Delta` multiplier (TFS uses the same polynomial with `Delta = 100`).
    pub level_exp_delta: i64,
    /// Corpus-locked: chase replan is 772 idle drain / `CreatureMoveStimulus`, not TFS `hasFollowPath`.
    pub follow_repath_without_path: bool,
    /// K2 — generic corpse decay offset in ms (772 30 000, 1098 600).
    pub corpse_decay_offset_ms: u64,
    /// K3 — underground viewers can see surface within ±2 floors (772 true, 1098 false).
    pub underground_sees_surface: bool,
    /// K10 — combat damage text format (772 attacker attribution, 1098 simple loss).
    pub damage_text_format: DamageTextFormat,
    /// Whether hand/ammo slots accept any item (true) or enforce 1098 restrictions (false).
    /// 772/TVP `CheckInventoryDestination` lets any pickupable item occupy a hand slot; TFS 1.4.2
    /// gated this behind `classicEquipmentSlots` (`player.cpp` ~2516–2552).
    pub classic_equipment_slots: bool,
    /// Pack `Player:conjureItem`: true = only left/right hand reagents (772 Lua default).
    /// false = `getItemById` anywhere (backpack transform / inventory add).
    pub conjure_from_hands_only: bool,
    /// Per-skill tries curve (`skillTuning` in formulas Lua) — PC-5.
    pub skill_tries: SkillTriesTuning,
    /// Combat probe try scaling — Flat (772) vs Rated/`rateSkill` (1098). Audit B5.
    pub skill_try_scaling: SkillTryScaling,
    /// Item decay / cron deadline clock — 772 `RoundNr`, 1098 movement `server_ms` (DEC-3).
    pub decay_clock: DecayClockModel,
    /// When true, dropping a stackable into a container may merge into *any* partial stack
    /// (TFS 1.x autostack). 772 only merges into the explicitly targeted slot.
    pub container_autostack_any_slot: bool,
    /// 8.1 elemental weapons: a melee weapon's element damage (`elementFire` ...) is a
    /// second hit of that element, rolled like the physical one and not blocked by
    /// shield or armor. Off before 8.1, where no weapon has an element.
    pub weapon_element_damage: bool,
    /// "Def: 20 +1": the wielded weapon's extra defense adds to the defend value (to the
    /// shield's when one is used). From 8.0: news 536 gives some one-handed weapons a defense
    /// modifier that raises or lowers the shield's defense. The 8.0 catalog carries no
    /// modifiers, so only the 8.60 items have one.
    pub weapon_extra_defense: bool,
    /// 8.1 separate exhaustion (`formulas.spellGroups`): attack spells and runes
    /// exhaust each other for 2 s, healing and support spells and runes each other
    /// for 1 s, and neither blocks the other (TibiaWiki "Exhaust" rev 200405,
    /// 2008-11-30). Off: the one shared 7.72 spell clock.
    pub spell_groups: bool,
    /// The 7.72 damage runes (magic missiles, sudden death, soulfire, envenom,
    /// fireball, great fireball, explosion) run their native `ComputeDamage` arms
    /// (`formulas.classicDamageRunes`). Off from 8.1, where the rune scripts carry the
    /// 8.1 formulas and item 3179 is the stalagmite rune, not envenom.
    pub classic_damage_runes: bool,
    /// 8.1 Heal Friend (`formulas.healFriend`): heals `level / 5 + magicLevel * x`,
    /// `x` rolled between the two multipliers (TibiaWiki "Formulae" rev 322095,
    /// 2010-08-22: c = 10, d = 14). `None` is the 7.72 `ComputeDamage(120, 40)`.
    pub heal_friend_additive: Option<(f64, f64)>,
    /// 8.1 elements on creatures: a monster's `elements` modifiers (damage taken per
    /// element in percent) and its ice / holy / death immunities apply to the damage it
    /// takes. Off before 8.1, whose races have neither.
    pub monster_element_modifiers: bool,
    /// 8.4 buff spells (Blood Rage, Protector, Sharpshooter, Swift Foot and the party
    /// buffs) and timed skill and magic-level conditions from scripts (the 8.0 skill
    /// potions) (`formulas.buffSpells`). Off before 8.4 and on 10.98.
    pub buff_spells: bool,
    /// 8.0 timed skill and magic-level conditions from scripts (`formulas.skillConditions`):
    /// the Ice Islands skill potions ("Updates/8.00", "Berserk Potion" rev 122775). Off
    /// before 8.0 and on 10.98; [`Self::buff_spells`] turns them on as well.
    pub skill_conditions: bool,
    /// 8.60 haste speed `BaseSpeed * 1.3 - a` and `BaseSpeed * 1.7 - b`
    /// (`formulas.hasteOffsets`, TibiaWiki "Formulae" rev 322095, 2010-08-22: 24 and 56).
    /// `None` is the 7.72 30 % and 70 %.
    pub haste_speed_offsets: Option<(i32, i32)>,
    /// 8.4 (news 890): with `spell_groups`, attack spells and runes hold the next weapon
    /// swing for their exhaust; healing and support spells no longer do
    /// (`formulas.attackSpellsDelaySwing`). Off: no spell holds the swing in group mode.
    pub attack_spells_delay_swing: bool,
    /// 8.6 unified spell text: a cast shows the spell's own words (and its quoted
    /// parameter), not what the player typed (`formulas.unifiedSpellText`).
    pub unified_spell_text: bool,
    /// Summer 2007 (8.0) spell rules (`formulas.spellRules2007`): Find Person costs its mana
    /// even when the name is offline, unknown or ambiguous, and Heal Friend no longer heals
    /// through walls (TibiaWiki "Find Person" rev 111694 and "Heal Friend" rev 120147, 2007;
    /// rev 257871 and 277544, 2010). On from 8.0.
    pub spell_rules_2007: bool,
    /// 8.6 "no loot bags" (`formulas.corpseLootLoose`): a dead monster's loot lies loose in
    /// its corpse instead of in a bag (TibiaWiki Updates/8.6). Off: the 7.72 spawn bag.
    pub corpse_loot_loose: bool,
    /// 8.1 conditions freezing, dazzled and cursed (TibiaWiki "Freezing" rev 217330,
    /// "Dazzled" rev 199165, "Cursed" rev 218853): ice, holy and death damage over time,
    /// each with its own icon. Off before 8.1, which has neither the conditions nor the
    /// elements.
    pub elemental_conditions: bool,
    /// 8.0 weapon level requirements (news 536): below the level a weapon or its ammunition
    /// still hits, at reduced damage: the percent of the damage kept. 0 is the 7.72 rule,
    /// where a weapon below its level is not used at all. TibiaWiki as of 8.60 gives no figure; 50 is TFS
    /// 8.60 `Weapon::playerWeaponCheck` (`damageModifier / 2` for `unproperly` weapons).
    pub weapon_under_level_percent: u8,
    /// 8.0: a thrown weapon (spear, star, knife) that does not break stays in the hand
    /// instead of landing on the target's square (news 536; TibiaWiki "Spear").
    pub thrown_weapons_stay: bool,
    /// 8.2 vocation- and level-limited equipment (news 772): an armor, shield, spellbook,
    /// amulet or ring with a level or vocation requirement cannot be dressed by a player who
    /// does not meet it. Weapons keep the 8.0 rule above. TibiaWiki as of 8.60 does not say;
    /// this is TFS 8.60 `MoveEvent::EquipItem`.
    pub equipment_requirements: bool,
    /// 8.0: a player can no longer hold two shields at once (TibiaWiki BR "Updates/8.0").
    /// 7.72 lets each hand take a shield.
    pub one_shield_only: bool,
    /// Whether the client-supplied container window index is honoured (772) or server-allocated (1098).
    pub container_window_alloc: ContainerWindowAlloc,
    /// NPC speech stimulus, focus keep, timeout, capture, and reply timing.
    pub npc: NpcTuning,
    /// 772 flat death-penalty percent (used when `death_penalty_model == Flat`).
    pub death_penalty: DeathPenalty,
    /// Depot locker child layout — 772: single depot chest; 1098: market + inbox + unified.
    pub depot_locker_structure: DepotLockerStructure,
    /// Fishing catch roll — 772 `TestSkill` Probe vs TFS linear clamp.
    pub fishing: FishingTuning,
    /// TVP `pick.lua` destroyable-stone aid (not a generic 772 `moveuse.dat` rule).
    pub destroyable_stone: DestroyableStoneTuning,
    /// Creatures-arm item regen HP grant (`crmain.cc:1087-1095`). Corpus +1.
    pub item_regen_hp: i32,
    /// Creatures-arm item regen mana grant (`crmain.cc:1087-1095`). Corpus +4.
    pub item_regen_mana: i32,
    /// 772 `SetTimer` triples for haste / light / invis / manashield (`magic.cc`).
    pub skill_timers: SkillTimers,
    /// `ProcessMonsterRaids` per-wave spawn cap (`crmain.cc:2046-2048` `NARRAY(Spawned)`).
    pub raid_wave_max_count: u32,
    /// Max stamina minutes. `0` turns the system off (772). From 780 the pool is
    /// `stamina.hours` in `data/formulas/<era>.lua`. 800 default is 56 hours
    /// (`800src/player.h` `staminaMinutes = 3360`).
    pub stamina_max_minutes: u16,
    /// Real seconds at rest to recover 1 stamina minute. `0` disables regen.
    pub stamina_regen_seconds: u32,
    /// Real seconds in combat to spend 1 stamina minute. `0` disables drain.
    pub stamina_drain_seconds: u32,
    /// The 8.41 and 8.55 stamina rules (happy hours, offline regen steps, no loot).
    pub stamina_rules: StaminaRules,
    /// 8.5: house yards and balconies are protected from trash thrown in from outside
    /// (TibiaWiki `Updates/8.50` rev 320162): only a player invited to the house may
    /// move an item onto its tiles. 7.72 only stops uninvited players from walking in.
    pub house_items_need_invite: bool,
    /// 8.1 party shared experience and the 8.4 bonus (`formulas.sharedExperience`).
    pub shared_exp: SharedExpRules,
    /// 8.40 junior bank accounts and the 8.60 capacity check (`formulas.bank`).
    pub bank: BankRules,
    /// How the NPC trade window is paid and packs a purchase (`formulas.shop`).
    pub shop: ShopRules,
    /// "Loot of a rat: nothing" to the corpse owner, or to their whole party, as a green
    /// server message (8.4 party loot, Server Log from 8.5; `formulas.lootMessage`).
    pub loot_message: bool,
    /// The 7.8-8.60 PvP, death and protection-zone rules (`formulas.pvp`).
    pub pvp_rules: PvpRules,
    /// Monster CASTING cadence. `machineGun` is 772 (every idle). `round` is the
    /// shared distance clock measured on the 7.7 leak and live servers.
    pub monster_spells: MonsterSpellTuning,
}

/// Stamina rules added after the 7.8 pool (`data/formulas/<era>.lua` `stamina`).
///
/// TibiaWiki `Updates/8.41` and `Stamina` (revision 2010-08-20): regeneration only while
/// logged off, starting after 10 minutes, 1 minute per 3 minutes, but 1 per 12 (8.41) or
/// 1 per 10 (8.55) minutes in the happy-hour band; premium players get +50% experience,
/// rounded down, while their stamina is in that band (hour 42 in 8.41, hours 42 and 41
/// from 8.55). `Updates/8.55`: the loot is destroyed when the top damage dealer has
/// 14 hours of stamina or less.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaminaRules {
    /// Real seconds offline before regeneration starts. `0` = at once.
    pub offline_delay_seconds: u32,
    /// Regenerate while logged in and out of combat (the 7.8 and 8.0 profile here).
    pub regen_online: bool,
    /// Top minutes of the pool that form the happy-hour band. `0` = no band.
    pub happy_minutes: u16,
    /// Real seconds offline per minute regenerated inside the band.
    pub happy_regen_seconds: u32,
    /// Experience bonus in percent inside the band, premium players only.
    pub happy_exp_percent: u16,
    /// The loot is destroyed when the top damage dealer has this many minutes or fewer.
    /// `0` = never.
    pub no_loot_minutes: u16,
    /// Creature kills give half experience at this many minutes or fewer, none at 0.
    /// `0` = no half band. TibiaWiki `Stamina` (rev 196009, 2008; rev 321565, 2010-08-20):
    /// "the last 14 hours of hunting will only yield half the experience"; the 8.60 client
    /// says "You have %d hours and %d minutes left and receive 50% less experience and no
    /// loot". 7.8 had it (`Stamina` rev 48409, 2006-08-11), so it is on from 780.
    pub half_exp_minutes: u16,
    /// Stamina is spent only on creature kills that give experience, at least this many
    /// minutes per kill; `0` = spent while in combat (`drainSeconds`). TibiaWiki `Stamina`
    /// rev 321565 (2010-08-20): "Stamina is only drained when you are gaining experience
    /// after killing a monster ... The minimum stamina you can lose is two minutes". The
    /// 2006 page (rev 48409) already says stamina is "only drained when you are gaining
    /// experience after killing a monster" but names no minimum: 1 from 7.8, 2 from 8.41.
    pub kill_minutes: u16,
}

/// 8.1 party shared experience (TibiaWiki `Updates/8.10` rev 282785, `Party` rev 230370):
/// the leader turns it on; it is active while the lowest level is at least 2/3 of the
/// highest, every member is within 30 squares of the leader (one floor up or down) and
/// every member attacked an aggressive monster or healed a member in the last 2 minutes.
/// The monster's experience is then split evenly, rounded up. 8.4 (`Updates/8.40`
/// rev 257153): 5% more for creatures that give more than 20 experience.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharedExpRules {
    pub enabled: bool,
    /// Bonus in percent on the pooled experience. `0` = none.
    pub bonus_percent: u16,
    /// The bonus needs a creature worth more than this.
    pub bonus_above_exp: u32,
}

impl SharedExpRules {
    pub const OFF: Self = Self {
        enabled: false,
        bonus_percent: 0,
        bonus_above_exp: 0,
    };

    pub fn for_version(raw: u16) -> Self {
        if raw < 810 {
            return Self::OFF;
        }
        Self {
            enabled: true,
            bonus_percent: if raw >= 840 { 5 } else { 0 },
            bonus_above_exp: 20,
        }
    }
}

/// Bank account rules of the banker NPCs (`formulas.bank`, docs/860/BANK_860.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BankRules {
    /// Most gold a character without a vocation (Rookgaard, Island of Destiny) may keep
    /// in the bank; `0` = no limit. 8.40 (Christmas 2008): 1000 (TibiaWiki "Bank" rev
    /// 318280, "Bank Account" rev 211905).
    pub junior_limit: u64,
    /// 8.60: the banker pays out a withdrawal only if the coins fit the player's
    /// capacity and backpack (TibiaWiki BR "Updates/8.6" rev 395032).
    pub withdraw_needs_capacity: bool,
}

impl BankRules {
    pub const CLASSIC: Self = Self {
        junior_limit: 0,
        withdraw_needs_capacity: false,
    };

    pub fn for_version(raw: u16) -> Self {
        Self {
            junior_limit: if raw >= 840 { 1000 } else { 0 },
            withdraw_needs_capacity: raw >= 860,
        }
    }
}

/// NPC trade window rules (`formulas.shop`). The window is 8.2; 7.72 and 8.0 have none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShopRules {
    /// The NPC also takes gold from the bank account. Not 8.60: the window shows and
    /// spends "the money you have in your inventory" (TibiaWiki "NPC Trade" rev 289772).
    /// The 10.98 shard keeps the TFS behaviour.
    pub pays_from_bank: bool,
    /// The container and price of each bag when buying "in backpacks": 8.3, "If you buy
    /// with backpacks each backpack costs 20 gp" (TibiaWiki "Updates/8.30" rev 267944).
    /// `None` keeps the TFS shopping bag of the shop definition (10.98).
    pub backpack: Option<(u16, u32)>,
}

impl ShopRules {
    pub const TFS_1098: Self = Self {
        pays_from_bank: true,
        backpack: None,
    };
    /// 8.2-8.60 (and 7.72 / 8.0, which have no window): inventory gold, backpacks at 20 gp.
    pub const CLASSIC: Self = Self {
        pays_from_bank: false,
        backpack: Some((2854, 20)),
    };
}

/// PvP, death and protection-zone rules added between 7.8 and 8.60 (`data/formulas/<era>.lua`
/// `pvp`). Each field names the update TibiaWiki dates it to; see `docs/860/README.md`.
///
/// The 7.72 and 10.98 shards keep [`PvpRules::CLASSIC`]; the 8.0 shard gets the 7.8 rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PvpRules {
    /// 7.8 (tibia.com news 394 and 399; TibiaWiki `Updates/7.8` has no revision before
    /// 2010-08-23): for this many ms after a kill only the top damage dealer and the
    /// members of their party may open or move the corpse. `0` = off.
    pub loot_protection_ms: u32,
    /// 7.8 (same sources): a player blocks a spawn only on the spawn's own floor.
    pub spawn_block_same_floor: bool,
    /// 8.41 (`Death` rev 315355, `Blessings` rev 317823): death loss is the curve times
    /// 0.7 when promoted and 0.92 per blessing, and each blessing cuts the chance to drop
    /// equipment (10%) and containers (100%) to 70/45/25/10/0 percent of it.
    pub blessing_death_rules: bool,
    /// 8.41 (`Updates/8.41` rev 231312): no attacks or aggressive spells or runes for this
    /// many ms after changing floor or being teleported. `0` = off.
    pub move_attack_delay_ms: u32,
    /// 8.5 (`Skull System` rev 297293): twice the red-skull frags give a black skull for
    /// `black_skull_days` instead of a banishment.
    pub black_skull_days: u32,
    /// 8.5 (`Updates/8.50` rev 320162): every player who damaged the victim in the last
    /// `exp_attribution_rounds` counts as a killer, not only the last hit and top damage.
    pub kill_credit_all_damage_dealers: bool,
    /// 8.5 (`Updates/8.50`, `Protection Zone Block` rev 253143, `Skull System`): fighting
    /// back against an attacker or attacking a party member gives no protection-zone
    /// block on Open PvP (the logout block stays).
    pub self_defence_without_pz_block: bool,
    /// 8.53 (`Hardcore PvP` rev 286592): on Hardcore PvP no experience from player kills,
    /// and blessings and the amulet of loss are sold (the NPC `pvpenforced` property).
    pub hardcore_pvp_rules: bool,
    /// 8.53 (tibia.com news 1107, `Stacking` rev 278999): on Optional PvP a second step into
    /// a square with characters within this many ms walks through them. `0` = off. The news
    /// says 1 s; the fan-written `Stacking` page says 5 s; the news wins.
    pub optional_pvp_walk_through_ms: u32,
    /// 8.53 (`Stacking`): only the first character on a square may attack, cast aggressive
    /// spells or runes, loot or heal others; Magic Wall and Wild Growth of characters on
    /// Optional PvP do not block characters (`Wild Growth` rev 319249).
    pub stacking_rules: bool,
}

impl PvpRules {
    /// The 7.72 rules.
    pub const CLASSIC: Self = Self {
        loot_protection_ms: 0,
        spawn_block_same_floor: false,
        blessing_death_rules: false,
        move_attack_delay_ms: 0,
        black_skull_days: 0,
        kill_credit_all_damage_dealers: false,
        self_defence_without_pz_block: false,
        hardcore_pvp_rules: false,
        optional_pvp_walk_through_ms: 0,
        stacking_rules: false,
    };

    /// Rules for a client version: each rule from the update the wiki dates it to.
    pub fn for_version(raw: u16) -> Self {
        if raw < 780 {
            return Self::CLASSIC;
        }
        Self {
            loot_protection_ms: if raw >= 780 { 10_000 } else { 0 },
            spawn_block_same_floor: raw >= 780,
            blessing_death_rules: raw >= 841,
            move_attack_delay_ms: if raw >= 841 { 2_000 } else { 0 },
            black_skull_days: if raw >= 850 { 45 } else { 0 },
            kill_credit_all_damage_dealers: raw >= 850,
            self_defence_without_pz_block: raw >= 850,
            hardcore_pvp_rules: raw >= 853,
            optional_pvp_walk_through_ms: if raw >= 853 { 1_000 } else { 0 },
            stacking_rules: raw >= 853,
        }
    }
}

impl StaminaRules {
    /// No band, online rest regeneration, drained in combat: the profile before 7.8 and the
    /// 10.98 shard.
    pub const CLASSIC: Self = Self {
        offline_delay_seconds: 0,
        regen_online: true,
        happy_minutes: 0,
        happy_regen_seconds: 0,
        happy_exp_percent: 0,
        no_loot_minutes: 0,
        half_exp_minutes: 0,
        kill_minutes: 0,
    };

    /// The 7.8 rules (TibiaWiki `Stamina` rev 48409, 2006-08-11, the last revision before
    /// 8.1): half experience in the last 14 hours, regeneration only while logged off (one
    /// minute per two, `stamina_regen_seconds`), spent only on creature kills that give
    /// experience. The page gives no minimum per kill, so a kill pays one minute.
    pub const V780: Self = Self {
        offline_delay_seconds: 0,
        regen_online: false,
        happy_minutes: 0,
        happy_regen_seconds: 0,
        happy_exp_percent: 0,
        no_loot_minutes: 0,
        half_exp_minutes: 14 * 60,
        kill_minutes: 1,
    };

    /// Rules for a client version: 7.8 as [`Self::V780`]; 8.41 adds the offline-only regen
    /// steps and the premium hour 42, 8.55 doubles the band, regenerates it at 1 per 10
    /// minutes and takes the loot at 14 hours or less.
    pub fn for_version(raw: u16) -> Self {
        if raw < 780 {
            return Self::CLASSIC;
        }
        if raw < 841 {
            return Self::V780;
        }
        let v855 = raw >= 855;
        Self {
            offline_delay_seconds: 10 * 60,
            regen_online: false,
            happy_minutes: if v855 { 120 } else { 60 },
            happy_regen_seconds: if v855 { 10 * 60 } else { 12 * 60 },
            happy_exp_percent: 50,
            no_loot_minutes: if v855 { 14 * 60 } else { 0 },
            half_exp_minutes: 14 * 60,
            kill_minutes: 2,
        }
    }
}

/// Fishing catch-success model (`data/scripts/actions/tools/fishing_rod.lua`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FishingSuccessModel {
    /// 772 `TSkillProbe::Probe(diff, prob)` (`crskill.cc:546`).
    /// `moveuse.dat` `TestSkill (User,Fishing,80,50)`.
    Probe,
    /// TFS linear: `min(max(minChance + (skill - skillBase) * skillCoeff, minChance), maxChance)`.
    LinearClamp,
}

/// Era fishing catch knobs (`formulas.fishing` in `data/formulas/<era>.lua`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FishingTuning {
    pub model: FishingSuccessModel,
    /// Probe difficulty (`rand() % diff`); 772 fishing = 80.
    pub probe_diff: i32,
    /// Probe probability (`rand() % 100 <= prob`); 772 fishing = 50.
    pub probe_prob: i32,
    /// TFS linear floor percent.
    pub min_chance: f64,
    /// TFS linear cap percent.
    pub max_chance: f64,
    /// TFS linear skill offset (minimum fishing skill).
    pub skill_base: i32,
    /// TFS linear slope (`0.597` ≈ `(50-10)/(77-10)`).
    pub skill_coeff: f64,
}

impl FishingTuning {
    /// 772 `moveuse.dat` `BEGIN "Fishing"` / `TestSkill (User,Fishing,80,50)`.
    pub const fn classic_772() -> Self {
        Self {
            model: FishingSuccessModel::Probe,
            probe_diff: 80,
            probe_prob: 50,
            min_chance: 10.0,
            max_chance: 50.0,
            skill_base: 10,
            skill_coeff: 0.597,
        }
    }

    /// TFS `fishing_rod.lua` clamp curve (1098 data-pack numbers).
    pub const fn tfs_linear() -> Self {
        Self {
            model: FishingSuccessModel::LinearClamp,
            probe_diff: 80,
            probe_prob: 50,
            min_chance: 10.0,
            max_chance: 50.0,
            skill_base: 10,
            skill_coeff: 0.597,
        }
    }
}

/// TVP `pick.lua` destroyable-stone roll (`actionIds.destroyableStone`).
///
/// Not in 772 `moveuse.dat` `BEGIN "Picking"` (that file is pick-hole transform +
/// two position-locked quest rocks). Frozen as TVP/TFS data-pack knobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DestroyableStoneTuning {
    /// `random(1, 100) <= chance` (`moveuse.cc` `MOVEUSE_CONDITION_RANDOM`).
    pub chance_percent: i32,
    /// Environment physical self-hit on fail (`doTargetCombatHealth` min=max).
    pub self_damage: i32,
}

impl DestroyableStoneTuning {
    /// TVP `data/scripts/actions/tools/pick.lua` (40% / −50).
    pub const fn tvp_pick() -> Self {
        Self {
            chance_percent: 40,
            self_damage: -50,
        }
    }
}

/// Depot locker child container layout — era domain shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepotLockerStructure {
    /// 772 — locker contains a single `DEPOT_CHEST` (`crplayer.cc:2004` `LoadDepot`).
    /// No market or inbox; `getItemHoldingCount` counts only the chest + its items.
    ClassicDepotChest,
    /// 1098 / TFS — locker contains market + inbox + unified depot with per-town chests.
    TfsMarketInbox,
}

/// Which logical clock drives item decay deadlines for the active era.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecayClockModel {
    /// TFS 1098 — deadlines on movement `server_ms` (`game.cpp` decay check).
    ServerMilliseconds,
    /// 772 cron — `RoundNr + duration_seconds` (`map.cc` `CronSet` / `CronCheck`).
    RoundNumber,
}

impl MechanicsProfile {
    /// Tries granted by one combat `ProbeValue` Increase — Flat `1` (772) or `rateSkill` (1098).
    #[inline]
    pub fn combat_skill_tries(&self, rate_skill: f64) -> u64 {
        match self.skill_try_scaling {
            SkillTryScaling::Flat => 1,
            SkillTryScaling::Rated => crate::config::ConfigManager::scale_tries(1, rate_skill),
        }
    }

    /// Path, chase replan, current-HP targeting, and spawn — 772 corpus, not formula knobs.
    fn pin_corpus_path_spawn_target(&mut self) {
        self.path_cost = PathCostModel::TerrainWeighted;
        self.path_search = PathSearchModel::Reverse;
        self.follow_repath_without_path = true;
        self.weakest_target_metric = WeakestTargetMetric::CurrentHp;
        self.spawn_near_player = SpawnNearPlayer::RadiusShrink;
        self.spawn_placement = SpawnPlacement::Classic772Bfs;
        self.respawn_model = RespawnModel::Monsterhome772;
    }

    /// Built-in defaults per era — fallback when `data/formulas/<v>.lua` is absent.
    pub fn for_version(version: ProtocolVersion) -> Self {
        let mut p = match version.raw() {
            // 800 and 860 share this profile; each later mechanic is gated on the client
            // version the wiki dates it to (`docs/860/README.md`). Data files override.
            772 | 800 | 860 => Self {
                beat_ms: 50,
                // 772 `.tibia` config sets Beat=50 (config.cc:187 overrides default 200);
                // `NotifyGo` quantizes step delay to `Beat` (cract.cc:1534).
                step_beat_ms: 50,
                step_speed: StepSpeedModel::LinearGo,
                // 8.60 ran the linear Tibia speed formula; `BalancedLog` is a shard curve.
                player_speed_model: if version.raw() >= 860 {
                    PlayerSpeedModel::Classic772
                } else {
                    PlayerSpeedModel::BalancedLog
                },
                path_cost: PathCostModel::TerrainWeighted,
                path_search: PathSearchModel::Reverse,
                // Use vocation/weapon attack speed from `vocations.xml` like 1098.
                attack_speed_ms: 0,
                defense_gate_ms: 2000,
                armor: ArmorReduction::Randomized,
                fight_modes: FightModes {
                    offensive_atk: 1.20,
                    defensive_atk: 0.60,
                    offensive_def: 0.60,
                    defensive_def: 1.80,
                },
                weakest_target_metric: WeakestTargetMetric::CurrentHp,
                distance_keep: DistanceKeep::PerType,
                // 8.41: level-scaled death loss replaces the flat percent.
                death_penalty_model: if version.raw() >= 841 {
                    DeathPenaltyModel::Curve
                } else {
                    DeathPenaltyModel::Flat
                },
                vocation_damage_multipliers: false,
                damage_probe: DamageProbeTuning {
                    skill_mult: 5,
                    skill_base: 50,
                    random_max: 99,
                },
                attack_tuning: if version.raw() >= 800 {
                    AttackTuning {
                        skill_mult: 1,
                        skill_base: 4,
                        divisor: 14,
                        level_div: 5,
                        distance_min_level_div: 5,
                    }
                } else {
                    AttackTuning {
                        skill_mult: 5,
                        skill_base: 50,
                        divisor: 100,
                        level_div: 0,
                        distance_min_level_div: 0,
                    }
                },
                armor_random: ArmorRandomTuning {
                    min_armor_for_random: 2,
                    divisor: 2,
                },
                conditions: ConditionTicks {
                    fire: TickSpec { dmg: 10, ticks: 8 },
                    energy: TickSpec { dmg: 25, ticks: 10 },
                    poison_start: 50,
                },
                spawn_near_player: SpawnNearPlayer::RadiusShrink,
                spawn_placement: SpawnPlacement::Classic772Bfs,
                respawn_model: RespawnModel::Monsterhome772,
                exp_attribution_rounds: 60,
                combat_list_slots: 20,
                pvp_exp_cap_num: 11,
                pvp_exp_cap_den: 10,
                // 8.1: every spell is `level / 5 + magicLevel * x + y` (TibiaWiki
                // "Formulae" rev 322095, 2010-08-22).
                spell_coeff: if version.raw() >= 810 {
                    SpellCoeff::ADDITIVE
                } else if version.raw() >= 800 {
                    SpellCoeff {
                        mode: SpellFormulaMode::Scale,
                        level_mult: 0,
                        magic_mult: 4,
                        level_div: 5,
                        magic_base: 25,
                        level_add_div: 5,
                    }
                } else {
                    SpellCoeff::CLASSIC_772
                },
                // 8.1: heals move to `level / 5 + magicLevel * x + y`.
                heal_coeff: if version.raw() >= 810 {
                    SpellCoeff::ADDITIVE
                } else {
                    SpellCoeff::CLASSIC_772
                },
                // Berserk costs 120 mana in 8.0 (TibiaWiki "Berserk" rev 120110, 2007-08-29)
                // and 115 by 8.60 (rev 277963).
                berserk: if version.raw() >= 810 {
                    BerserkTuning::WEAPON_800
                } else if version.raw() >= 800 {
                    BerserkTuning {
                        mana: 120,
                        ..BerserkTuning::WEAPON_800
                    }
                } else {
                    BerserkTuning::CLASSIC_772
                },
                level_exp: LevelExpModel::DeltaPoly,
                level_exp_delta: 100,
                follow_repath_without_path: true,
                corpse_decay_offset_ms: 30_000,
                underground_sees_surface: true,
                damage_text_format: DamageTextFormat::AttackerAttribution,
                classic_equipment_slots: true,
                conjure_from_hands_only: true,
                skill_tries: SkillTriesTuning::classic(),
                skill_try_scaling: SkillTryScaling::Flat,
                decay_clock: DecayClockModel::RoundNumber,
                // 8.6: items auto-stack into an existing stack anywhere in the container.
                container_autostack_any_slot: version.raw() >= 860,
                weapon_element_damage: version.raw() >= 810,
                // 8.0 weapon rules (news 536).
                weapon_extra_defense: version.raw() >= 800,
                spell_groups: version.raw() >= 810,
                classic_damage_runes: version.raw() < 810,
                heal_friend_additive: (version.raw() >= 810).then_some((10.0, 14.0)),
                monster_element_modifiers: version.raw() >= 810,
                buff_spells: version.raw() >= 840,
                skill_conditions: version.raw() >= 800,
                haste_speed_offsets: (version.raw() >= 860).then_some((24, 56)),
                attack_spells_delay_swing: version.raw() >= 840,
                unified_spell_text: version.raw() >= 860,
                spell_rules_2007: version.raw() >= 800,
                corpse_loot_loose: version.raw() >= 860,
                elemental_conditions: version.raw() >= 810,
                weapon_under_level_percent: if version.raw() >= 800 { 50 } else { 0 },
                thrown_weapons_stay: version.raw() >= 800,
                equipment_requirements: version.raw() >= 820,
                one_shield_only: version.raw() >= 800,
                container_window_alloc: ContainerWindowAlloc::ClientChooses,
                npc: NpcTuning::classic_772(),
                death_penalty: DeathPenalty {
                    base_percent: 10,
                    promoted_percent: 7,
                    per_blessing: 1,
                },
                depot_locker_structure: DepotLockerStructure::ClassicDepotChest,
                fishing: FishingTuning::classic_772(),
                destroyable_stone: DestroyableStoneTuning::tvp_pick(),
                item_regen_hp: 1,
                item_regen_mana: 4,
                skill_timers: SkillTimers::classic_772(),
                raid_wave_max_count: 64,
                // 7.8 adds a 56 h pool; 8.41 cuts it to 42 h.
                stamina_max_minutes: match version.raw() {
                    841.. => 42 * 60,
                    780.. => 56 * 60,
                    _ => 0,
                },
                // 7.8: one minute per two minutes logged off (`Stamina` rev 48409); 8.41: one
                // per three.
                stamina_regen_seconds: if (780..841).contains(&version.raw()) {
                    120
                } else {
                    180
                },
                stamina_drain_seconds: 60,
                stamina_rules: StaminaRules::for_version(version.raw()),
                house_items_need_invite: version.raw() >= 850,
                shared_exp: SharedExpRules::for_version(version.raw()),
                bank: BankRules::for_version(version.raw()),
                shop: ShopRules::CLASSIC,
                loot_message: version.raw() >= 840,
                pvp_rules: PvpRules::for_version(version.raw()),
                monster_spells: MonsterSpellTuning::classic_772(),
            },
            // 10.98 keeps the 7.72 values wherever the TFS number has no CipSoft source:
            // armor roll (`crcombat.cc:303`), fight modes, decay on `RoundNr`, flat tries,
            // client-chosen container windows (`moveuse.cc:1536`), `IsVisible` floors
            // (`connections.cc:357`), probe fishing. Real later changes (damage formula 8.0,
            // death penalty 8.41, autostack 8.6, depot inbox, stamina 7.8) stay.
            1098 => Self {
                beat_ms: 50,
                step_beat_ms: 50,
                step_speed: StepSpeedModel::TfsLog,
                player_speed_model: PlayerSpeedModel::Retail1098,
                path_cost: PathCostModel::TerrainWeighted,
                path_search: PathSearchModel::Reverse,
                attack_speed_ms: 0,
                defense_gate_ms: 2000,
                armor: ArmorReduction::Randomized,
                fight_modes: FightModes {
                    offensive_atk: 1.20,
                    defensive_atk: 0.60,
                    offensive_def: 0.60,
                    defensive_def: 1.80,
                },
                weakest_target_metric: WeakestTargetMetric::CurrentHp,
                distance_keep: DistanceKeep::PerType,
                death_penalty_model: DeathPenaltyModel::Curve,
                vocation_damage_multipliers: true,
                damage_probe: DamageProbeTuning {
                    skill_mult: 5,
                    skill_base: 50,
                    random_max: 99,
                },
                // Same post-8.0 player formula as 800; see [`AttackTuning`].
                attack_tuning: AttackTuning {
                    skill_mult: 1,
                    skill_base: 4,
                    divisor: 14,
                    level_div: 5,
                    distance_min_level_div: 5,
                },
                armor_random: ArmorRandomTuning {
                    min_armor_for_random: 2,
                    divisor: 2,
                },
                conditions: ConditionTicks {
                    fire: TickSpec { dmg: 10, ticks: 8 },
                    energy: TickSpec { dmg: 25, ticks: 10 },
                    poison_start: 50,
                },
                spawn_near_player: SpawnNearPlayer::RadiusShrink,
                spawn_placement: SpawnPlacement::Classic772Bfs,
                respawn_model: RespawnModel::Monsterhome772,
                exp_attribution_rounds: 60,
                combat_list_slots: 20,
                pvp_exp_cap_num: 11,
                pvp_exp_cap_den: 10,
                spell_coeff: SpellCoeff::ADDITIVE,
                heal_coeff: SpellCoeff::ADDITIVE,
                berserk: BerserkTuning::WEAPON_800,
                level_exp: LevelExpModel::Tfs,
                level_exp_delta: 100,
                follow_repath_without_path: true,
                corpse_decay_offset_ms: 30_000,
                underground_sees_surface: true,
                damage_text_format: DamageTextFormat::AttackerAttribution,
                classic_equipment_slots: false,
                conjure_from_hands_only: true,
                skill_tries: SkillTriesTuning::classic(),
                skill_try_scaling: SkillTryScaling::Flat,
                decay_clock: DecayClockModel::RoundNumber,
                container_autostack_any_slot: true,
                weapon_element_damage: true,
                weapon_extra_defense: true,
                spell_groups: false,
                classic_damage_runes: true,
                heal_friend_additive: None,
                monster_element_modifiers: true,
                buff_spells: false,
                skill_conditions: false,
                haste_speed_offsets: None,
                attack_spells_delay_swing: false,
                unified_spell_text: false,
                spell_rules_2007: false,
                // 1098 drops monster loot through the TFS path, not the 7.72 spawn bag.
                corpse_loot_loose: false,
                // The 10.98 path keeps its earlier behaviour for these.
                elemental_conditions: false,
                weapon_under_level_percent: 0,
                thrown_weapons_stay: false,
                equipment_requirements: false,
                one_shield_only: false,
                container_window_alloc: ContainerWindowAlloc::ClientChooses,
                // Same classic stimulus/timeout numbers until a TFS-specific audit lands (NPC-6).
                npc: NpcTuning::classic_772(),
                death_penalty: DeathPenalty {
                    base_percent: 0,
                    promoted_percent: 0,
                    per_blessing: 0,
                },
                depot_locker_structure: DepotLockerStructure::TfsMarketInbox,
                fishing: FishingTuning::classic_772(),
                destroyable_stone: DestroyableStoneTuning::tvp_pick(),
                item_regen_hp: 1,
                item_regen_mana: 4,
                skill_timers: SkillTimers::classic_772(),
                raid_wave_max_count: 64,
                stamina_max_minutes: 56 * 60,
                stamina_regen_seconds: 180,
                stamina_drain_seconds: 60,
                stamina_rules: StaminaRules::CLASSIC,
                house_items_need_invite: false,
                shared_exp: SharedExpRules::OFF,
                bank: BankRules::CLASSIC,
                shop: ShopRules::TFS_1098,
                loot_message: false,
                pvp_rules: PvpRules::CLASSIC,
                monster_spells: MonsterSpellTuning::classic_772(),
            },
            other => unreachable!("unsupported protocol version {other}"),
        };
        p.pin_corpus_path_spawn_target();
        p
    }
}

/// Both tiers, threaded onto the game thread. Built by [`load_mechanics`].
pub struct Mechanics {
    /// Tier-1 scalars/tables (Copy).
    pub profile: MechanicsProfile,
    /// Tier-2 optional Lua override functions.
    pub hooks: FormulaHooks,
}

impl Mechanics {
    /// Built-in defaults for `version`, no Tier-2 overrides (used by tests / missing-file fallback).
    pub fn for_version(version: ProtocolVersion) -> Self {
        Self {
            profile: MechanicsProfile::for_version(version),
            hooks: FormulaHooks::default(),
        }
    }
}

/// Tier-2 Lua formula overrides. Each `Option` is `Some` only if the script registered that function.
/// Owns its own `Lua` VM (game-thread only, `!Send`) loaded from `data/formulas/<v>.lua`.
#[derive(Default)]
pub struct FormulaHooks {
    /// Kept alive so the stored [`mlua::Function`]s remain valid.
    _lua: Option<Lua>,
    get_weapon_damage: Option<mlua::Function>,
    get_armor_reduction: Option<mlua::Function>,
    get_defense: Option<mlua::Function>,
    get_attack_speed: Option<mlua::Function>,
    get_step_duration: Option<mlua::Function>,
    get_creature_speed: Option<mlua::Function>,
    get_experience_for_level: Option<mlua::Function>,
    get_req_skill_tries: Option<mlua::Function>,
    get_spell_damage: Option<mlua::Function>,
    get_condition_tick: Option<mlua::Function>,
}

impl std::fmt::Debug for FormulaHooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormulaHooks")
            .field("get_weapon_damage", &self.get_weapon_damage.is_some())
            .field("get_armor_reduction", &self.get_armor_reduction.is_some())
            .field("get_defense", &self.get_defense.is_some())
            .field("get_attack_speed", &self.get_attack_speed.is_some())
            .field("get_step_duration", &self.get_step_duration.is_some())
            .field("get_creature_speed", &self.get_creature_speed.is_some())
            .field(
                "get_experience_for_level",
                &self.get_experience_for_level.is_some(),
            )
            .field("get_req_skill_tries", &self.get_req_skill_tries.is_some())
            .field("get_spell_damage", &self.get_spell_damage.is_some())
            .field("get_condition_tick", &self.get_condition_tick.is_some())
            .finish()
    }
}

impl FormulaHooks {
    fn from_lua(lua: Lua) -> Self {
        let f = |name: &str| -> Option<mlua::Function> {
            match lua.globals().get::<Value>(name) {
                Ok(Value::Function(func)) => Some(func),
                _ => None,
            }
        };
        Self {
            get_weapon_damage: f("getWeaponDamage"),
            get_armor_reduction: f("getArmorReduction"),
            get_defense: f("getDefense"),
            get_attack_speed: f("getAttackSpeed"),
            get_step_duration: f("getStepDuration"),
            get_creature_speed: f("getCreatureSpeed"),
            get_experience_for_level: f("getExperienceForLevel"),
            get_req_skill_tries: f("getReqSkillTries"),
            get_spell_damage: f("getSpellDamage"),
            get_condition_tick: f("getConditionTick"),
            _lua: Some(lua),
        }
    }

    /// Test-only: build hooks from an already-loaded VM (mirrors [`Self::from_lua`]).
    #[cfg(test)]
    pub(crate) fn from_lua_for_test(lua: Lua) -> Self {
        Self::from_lua(lua)
    }

    /// Tier-2 `getWeaponDamage(skill, attack, mode, level)` — `None` if unregistered (use native).
    pub fn weapon_damage(&self, skill: i32, attack: i32, mode: i32, level: i32) -> Option<i32> {
        let func = self.get_weapon_damage.as_ref()?;
        func.call::<i32>((skill, attack, mode, level)).ok()
    }

    /// Tier-2 `getArmorReduction(armor)`.
    pub fn armor_reduction(&self, armor: i32) -> Option<i32> {
        let func = self.get_armor_reduction.as_ref()?;
        func.call::<i32>(armor).ok()
    }

    /// Tier-2 `getDefense(skill, defense, mode)`.
    pub fn defense(&self, skill: i32, defense: i32, mode: i32) -> Option<i32> {
        let func = self.get_defense.as_ref()?;
        func.call::<i32>((skill, defense, mode)).ok()
    }

    /// Tier-2 `getAttackSpeed(attacker_speed)` — ms.
    pub fn attack_speed(&self, attacker_speed: i32) -> Option<i32> {
        let func = self.get_attack_speed.as_ref()?;
        func.call::<i32>(attacker_speed).ok()
    }

    /// Tier-2 `getStepDuration(speed, ground, diagonal)` — ms.
    pub fn step_duration(&self, speed: i32, ground: i32, diagonal: bool) -> Option<i64> {
        let func = self.get_step_duration.as_ref()?;
        func.call::<i64>((speed, ground, diagonal)).ok()
    }

    /// Tier-2 `getCreatureSpeed(base, var)`.
    pub fn creature_speed(&self, base: i32, var: i32) -> Option<i32> {
        let func = self.get_creature_speed.as_ref()?;
        func.call::<i32>((base, var)).ok()
    }

    /// Tier-2 `getExperienceForLevel(level)`.
    pub fn experience_for_level(&self, level: i32) -> Option<i64> {
        let func = self.get_experience_for_level.as_ref()?;
        func.call::<i64>(level).ok()
    }

    /// Tier-2 `getReqSkillTries(skill, level)`.
    pub fn req_skill_tries(&self, skill: i32, level: i32) -> Option<i64> {
        let func = self.get_req_skill_tries.as_ref()?;
        func.call::<i64>((skill, level)).ok()
    }

    /// Tier-2 `getSpellDamage(level, magicLevel, base)`.
    pub fn spell_damage(&self, level: i32, magic_level: i32, base: i32) -> Option<i32> {
        let func = self.get_spell_damage.as_ref()?;
        func.call::<i32>((level, magic_level, base)).ok()
    }

    /// Tier-2 `getConditionTick(type, round)` → `(dmg, ticks)`.
    pub fn condition_tick(&self, ctype: i32, round: i32) -> Option<(i32, i32)> {
        let func = self.get_condition_tick.as_ref()?;
        func.call::<(i32, i32)>((ctype, round)).ok()
    }
}

/// Read `formulas.<key>` (a number) from the loaded VM, falling back to `default`.
/// `formulas.berserk = { mode = "classic"|"weapon", mana, levelDiv, minMult, minBase, maxMult, maxBase }`.
fn read_berserk(lua: &Lua, t: &mlua::Table, current: BerserkTuning) -> BerserkTuning {
    let model = match str_or(t, "mode", "").as_str() {
        "classic" => BerserkModel::Classic,
        "weapon" => BerserkModel::Weapon,
        _ => current.model,
    };
    BerserkTuning {
        model,
        mana: u32::try_from(num_or(lua, t, "mana", i64::from(current.mana)).max(0))
            .unwrap_or(u32::MAX),
        level_div: saturate(num_or(lua, t, "levelDiv", i64::from(current.level_div)).max(0)),
        min_mult: float_or(t, "minMult", current.min_mult).max(0.0),
        min_base: saturate(num_or(lua, t, "minBase", i64::from(current.min_base))),
        max_mult: float_or(t, "maxMult", current.max_mult).max(0.0),
        max_base: saturate(num_or(lua, t, "maxBase", i64::from(current.max_base))),
    }
}

fn num_or(lua: &Lua, table: &mlua::Table, key: &str, default: i64) -> i64 {
    let _ = lua;
    match table.get::<Value>(key) {
        Ok(Value::Integer(i)) => i,
        Ok(Value::Number(n)) => n as i64,
        _ => default,
    }
}

fn float_or(table: &mlua::Table, key: &str, default: f64) -> f64 {
    match table.get::<Value>(key) {
        Ok(Value::Number(n)) => n,
        Ok(Value::Integer(i)) => i as f64,
        _ => default,
    }
}

fn str_or(table: &mlua::Table, key: &str, default: &str) -> String {
    match table.get::<Value>(key) {
        Ok(Value::String(s)) => s.to_string_lossy(),
        _ => default.to_string(),
    }
}

fn bool_or(table: &mlua::Table, key: &str, default: bool) -> bool {
    match table.get::<Value>(key) {
        Ok(Value::Boolean(b)) => b,
        _ => default,
    }
}

/// Load `data/formulas/<clientVersion>.lua` into [`Mechanics`]. Missing file → built-in
/// [`MechanicsProfile::for_version`] defaults with no Tier-2 hooks.
///
/// Tier-1 constants come from the global `formulas = { … }` table; Tier-2 overrides are global
/// functions (`getWeaponDamage`, …). All values default to the era profile when absent, so a
/// partial script only overrides what it sets — never a magic number buried in Rust (R11).
pub fn load_mechanics(data_dir: &Path, version: ProtocolVersion) -> Mechanics {
    let path = data_dir
        .join("formulas")
        .join(format!("{}.lua", version.raw()));
    if !path.is_file() {
        tracing::info!(
            file = %path.display(),
            version = %version,
            "no formulas file; using built-in MechanicsProfile defaults"
        );
        return Mechanics::for_version(version);
    }

    let chunk = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(file = %path.display(), error = %e, "read formulas failed; using defaults");
            return Mechanics::for_version(version);
        }
    };

    let lua = Lua::new();
    if let Err(e) = lua.load(&chunk).set_name(path.display().to_string()).exec() {
        tracing::warn!(file = %path.display(), error = %e, "exec formulas failed; using defaults");
        return Mechanics::for_version(version);
    }

    let defaults = MechanicsProfile::for_version(version);
    let profile = parse_profile(&lua, defaults);
    tracing::info!(file = %path.display(), version = %version, "loaded mechanics formulas");
    Mechanics {
        profile,
        hooks: FormulaHooks::from_lua(lua),
    }
}

/// `formulas.spell` / `formulas.heal`: missing keys keep `current`.
fn read_spell_coeff(lua: &Lua, t: &mlua::Table, current: SpellCoeff) -> SpellCoeff {
    let mode = match str_or(t, "mode", "").as_str() {
        "additive" => SpellFormulaMode::Additive,
        "scale" => SpellFormulaMode::Scale,
        _ => current.mode,
    };
    SpellCoeff {
        mode,
        level_mult: saturate(num_or(lua, t, "levelMult", i64::from(current.level_mult))),
        magic_mult: saturate(num_or(lua, t, "magicMult", i64::from(current.magic_mult))),
        level_div: saturate(num_or(lua, t, "levelDiv", i64::from(current.level_div)).max(1)),
        magic_base: saturate(num_or(lua, t, "magicBase", i64::from(current.magic_base))),
        level_add_div: saturate(
            num_or(lua, t, "levelAddDiv", i64::from(current.level_add_div)).max(0),
        ),
    }
}

/// Overlay the `formulas` global table onto `defaults`. Any field not present keeps its era default.
fn parse_profile(lua: &Lua, defaults: MechanicsProfile) -> MechanicsProfile {
    let Ok(Value::Table(formulas)) = lua.globals().get::<Value>("formulas") else {
        return defaults;
    };

    let mut p = defaults;
    // Scheduler beat and walk quantization stay at the era default (50 ms). Not formula knobs.
    p.attack_speed_ms = saturate(
        num_or(
            lua,
            &formulas,
            "attackSpeedMs",
            i64::from(p.attack_speed_ms),
        )
        .max(0),
    );
    p.defense_gate_ms = saturate(
        num_or(
            lua,
            &formulas,
            "defenseGateMs",
            i64::from(p.defense_gate_ms),
        )
        .max(0),
    );
    p.exp_attribution_rounds = saturate(
        num_or(
            lua,
            &formulas,
            "expAttributionRounds",
            i64::from(p.exp_attribution_rounds),
        )
        .max(1),
    );
    p.combat_list_slots = saturate(
        num_or(
            lua,
            &formulas,
            "combatListSlots",
            i64::from(p.combat_list_slots),
        )
        .max(1),
    );

    p.armor = match str_or(&formulas, "armor", "").as_str() {
        "randomized" => ArmorReduction::Randomized,
        "full" => ArmorReduction::Full,
        _ => p.armor,
    };
    p.step_speed = match str_or(&formulas, "stepSpeedModel", "").as_str() {
        "linearGo" | "linear_go" => StepSpeedModel::LinearGo,
        "cipsoft" | "cip" => StepSpeedModel::LinearGo, // deprecated shard alias
        "tfs" | "tfsLog" => StepSpeedModel::TfsLog,
        _ => p.step_speed,
    };
    p.player_speed_model = match str_or(&formulas, "playerSpeed", "").as_str() {
        "classic" | "772" => PlayerSpeedModel::Classic772,
        "retail" | "1098" => PlayerSpeedModel::Retail1098,
        "balanced" => PlayerSpeedModel::BalancedLog,
        _ => p.player_speed_model,
    };
    p.death_penalty_model = match str_or(&formulas, "deathPenalty", "").as_str() {
        "flat" => DeathPenaltyModel::Flat,
        "curve" => DeathPenaltyModel::Curve,
        _ => p.death_penalty_model,
    };
    p.vocation_damage_multipliers = bool_or(
        &formulas,
        "vocationDamageMultipliers",
        p.vocation_damage_multipliers,
    );
    p.level_exp = match str_or(&formulas, "levelExp", "").as_str() {
        "delta" | "poly" => LevelExpModel::DeltaPoly,
        "cipsoft" => LevelExpModel::DeltaPoly, // deprecated shard alias
        "tfs" => LevelExpModel::Tfs,
        _ => p.level_exp,
    };
    p.level_exp_delta = num_or(lua, &formulas, "levelExpDelta", p.level_exp_delta).max(1);
    p.corpse_decay_offset_ms = saturate(
        num_or(
            lua,
            &formulas,
            "corpseDecayOffsetMs",
            p.corpse_decay_offset_ms as i64,
        )
        .max(0),
    );
    p.decay_clock = match str_or(&formulas, "decayClock", "").as_str() {
        "round" | "roundNumber" | "roundNr" => DecayClockModel::RoundNumber,
        "serverMs" | "serverMilliseconds" | "movement" => DecayClockModel::ServerMilliseconds,
        _ => p.decay_clock,
    };
    p.spell_groups = bool_or(&formulas, "spellGroups", p.spell_groups);
    p.classic_damage_runes = bool_or(&formulas, "classicDamageRunes", p.classic_damage_runes);
    p.buff_spells = bool_or(&formulas, "buffSpells", p.buff_spells);
    p.skill_conditions = bool_or(&formulas, "skillConditions", p.skill_conditions);
    p.attack_spells_delay_swing = bool_or(
        &formulas,
        "attackSpellsDelaySwing",
        p.attack_spells_delay_swing,
    );
    p.unified_spell_text = bool_or(&formulas, "unifiedSpellText", p.unified_spell_text);
    p.spell_rules_2007 = bool_or(&formulas, "spellRules2007", p.spell_rules_2007);
    match formulas.get::<Value>("hasteOffsets") {
        Ok(Value::Table(h)) => {
            let (haste, strong) = p.haste_speed_offsets.unwrap_or((0, 0));
            p.haste_speed_offsets = Some((
                saturate(num_or(lua, &h, "haste", i64::from(haste))),
                saturate(num_or(lua, &h, "strongHaste", i64::from(strong))),
            ));
        }
        Ok(Value::Boolean(false)) => p.haste_speed_offsets = None,
        _ => {}
    }
    p.corpse_loot_loose = bool_or(&formulas, "corpseLootLoose", p.corpse_loot_loose);
    match formulas.get::<Value>("healFriend") {
        Ok(Value::Table(hf)) => {
            let (min, max) = p.heal_friend_additive.unwrap_or((10.0, 14.0));
            p.heal_friend_additive = Some((
                float_or(&hf, "magicMin", min),
                float_or(&hf, "magicMax", max),
            ));
        }
        Ok(Value::Boolean(false)) => p.heal_friend_additive = None,
        _ => {}
    }
    p.underground_sees_surface = bool_or(
        &formulas,
        "undergroundSeesSurface",
        p.underground_sees_surface,
    );
    p.damage_text_format = match str_or(&formulas, "damageTextFormat", "").as_str() {
        "attackerAttribution" | "772" => DamageTextFormat::AttackerAttribution,
        "simpleLoss" | "1098" => DamageTextFormat::SimpleLoss,
        _ => p.damage_text_format,
    };
    p.classic_equipment_slots = bool_or(
        &formulas,
        "classicEquipmentSlots",
        p.classic_equipment_slots,
    );
    p.conjure_from_hands_only =
        bool_or(&formulas, "conjureFromHandsOnly", p.conjure_from_hands_only);

    // distanceKeep: integer = Fixed(n); "perType" string keeps per-type.
    match formulas.get::<Value>("distanceKeep") {
        Ok(Value::Integer(i)) => p.distance_keep = DistanceKeep::Fixed(saturate(i)),
        Ok(Value::Number(n)) => p.distance_keep = DistanceKeep::Fixed(n as i32),
        Ok(Value::String(s)) if s.to_string_lossy() == "perType" => {
            p.distance_keep = DistanceKeep::PerType;
        }
        _ => {}
    }

    if let Ok(Value::Table(fm)) = formulas.get::<Value>("fightModes") {
        p.fight_modes = FightModes {
            offensive_atk: float_or(&fm, "offensiveAtk", p.fight_modes.offensive_atk),
            defensive_atk: float_or(&fm, "defensiveAtk", p.fight_modes.defensive_atk),
            offensive_def: float_or(&fm, "offensiveDef", p.fight_modes.offensive_def),
            defensive_def: float_or(&fm, "defensiveDef", p.fight_modes.defensive_def),
        };
    }

    if let Ok(Value::Table(conds)) = formulas.get::<Value>("conditions") {
        if let Ok(Value::Table(fire)) = conds.get::<Value>("fire") {
            p.conditions.fire = TickSpec {
                dmg: saturate(num_or(lua, &fire, "dmg", i64::from(p.conditions.fire.dmg))),
                ticks: saturate(num_or(
                    lua,
                    &fire,
                    "ticks",
                    i64::from(p.conditions.fire.ticks),
                )),
            };
        }
        if let Ok(Value::Table(energy)) = conds.get::<Value>("energy") {
            p.conditions.energy = TickSpec {
                dmg: saturate(num_or(
                    lua,
                    &energy,
                    "dmg",
                    i64::from(p.conditions.energy.dmg),
                )),
                ticks: saturate(num_or(
                    lua,
                    &energy,
                    "ticks",
                    i64::from(p.conditions.energy.ticks),
                )),
            };
        }
        p.conditions.poison_start = saturate(num_or(
            lua,
            &conds,
            "poisonStart",
            i64::from(p.conditions.poison_start),
        ));
    }

    if let Ok(Value::Table(sp)) = formulas.get::<Value>("spell") {
        p.spell_coeff = read_spell_coeff(lua, &sp, p.spell_coeff);
    }
    if let Ok(Value::Table(heal)) = formulas.get::<Value>("heal") {
        p.heal_coeff = read_spell_coeff(lua, &heal, p.heal_coeff);
    }
    if let Ok(Value::Table(b)) = formulas.get::<Value>("berserk") {
        p.berserk = read_berserk(lua, &b, p.berserk);
    }

    if let Ok(Value::Table(dmg)) = formulas.get::<Value>("damageTuning") {
        p.damage_probe = DamageProbeTuning {
            skill_mult: saturate(
                num_or(lua, &dmg, "skillMult", i64::from(p.damage_probe.skill_mult)).max(0),
            ),
            skill_base: saturate(
                num_or(lua, &dmg, "skillBase", i64::from(p.damage_probe.skill_base)).max(0),
            ),
            random_max: saturate(
                num_or(lua, &dmg, "randomMax", i64::from(p.damage_probe.random_max))
                    .clamp(1, i64::from(i32::MAX)),
            ),
        };
    }
    if let Ok(Value::Table(atk)) = formulas.get::<Value>("attackTuning") {
        let field = |key: &str, current: i32, min: i64| -> i32 {
            saturate(num_or(lua, &atk, key, i64::from(current)).clamp(min, i64::from(i32::MAX)))
        };
        let t = p.attack_tuning;
        p.attack_tuning = AttackTuning {
            skill_mult: field("skillMult", t.skill_mult, 0),
            skill_base: field("skillBase", t.skill_base, 0),
            divisor: field("divisor", t.divisor, 1),
            level_div: field("levelDiv", t.level_div, 0),
            distance_min_level_div: field("distanceMinLevelDiv", t.distance_min_level_div, 0),
        };
    } else if p.attack_tuning.divisor == 100 && p.attack_tuning.level_div == 0 {
        // No `attackTuning` on a classic profile: the player attack roll keeps following
        // `damageTuning`, as it did before the two were split.
        p.attack_tuning = AttackTuning::classic(p.damage_probe);
    }
    if let Ok(Value::Table(ar)) = formulas.get::<Value>("armorTuning") {
        p.armor_random = ArmorRandomTuning {
            min_armor_for_random: saturate(
                num_or(
                    lua,
                    &ar,
                    "minArmorForRandom",
                    i64::from(p.armor_random.min_armor_for_random),
                )
                .max(0),
            ),
            divisor: saturate(
                num_or(lua, &ar, "divisor", i64::from(p.armor_random.divisor)).max(1),
            ),
        };
    }

    if let Ok(Value::Table(st)) = formulas.get::<Value>("skillTuning") {
        if let Ok(Value::Table(bases)) = st.get::<Value>("skillBase") {
            for (i, slot) in p.skill_tries.skill_base.iter_mut().enumerate().take(7) {
                if let Ok(Value::Integer(v)) = bases.get::<Value>(i + 1) {
                    *slot = (v as u64).max(1);
                } else if let Ok(Value::Number(v)) = bases.get::<Value>(i + 1) {
                    *slot = (v as u64).max(1);
                }
            }
        }
        if let Ok(Value::Table(mins)) = st.get::<Value>("minLevel") {
            for (i, slot) in p.skill_tries.min_level.iter_mut().enumerate().take(7) {
                if let Ok(Value::Integer(v)) = mins.get::<Value>(i + 1) {
                    *slot = saturate(v);
                } else if let Ok(Value::Number(v)) = mins.get::<Value>(i + 1) {
                    *slot = v as i32;
                }
            }
        }
        p.skill_tries.magic_skill_base = saturate(
            num_or(
                lua,
                &st,
                "magicSkillBase",
                p.skill_tries.magic_skill_base as i64,
            )
            .max(1),
        );
        p.skill_tries.magic_min_level = saturate(
            num_or(
                lua,
                &st,
                "magicMinLevel",
                i64::from(p.skill_tries.magic_min_level),
            )
            .max(0),
        );
    }

    if let Ok(Value::Table(pvp)) = formulas.get::<Value>("pvpExpCap") {
        p.pvp_exp_cap_num = saturate(num_or(lua, &pvp, "num", i64::from(p.pvp_exp_cap_num)).max(0));
        p.pvp_exp_cap_den = saturate(num_or(lua, &pvp, "den", i64::from(p.pvp_exp_cap_den)).max(1));
    }

    if let Ok(Value::Table(npc)) = formulas.get::<Value>("npc") {
        p.npc.speech_range_x =
            saturate(num_or(lua, &npc, "speechRangeX", i64::from(p.npc.speech_range_x)).max(0));
        p.npc.speech_range_y =
            saturate(num_or(lua, &npc, "speechRangeY", i64::from(p.npc.speech_range_y)).max(0));
        p.npc.focus_range_x =
            saturate(num_or(lua, &npc, "focusRangeX", i64::from(p.npc.focus_range_x)).max(1));
        p.npc.focus_range_y =
            saturate(num_or(lua, &npc, "focusRangeY", i64::from(p.npc.focus_range_y)).max(1));
        p.npc.conversation_timeout_rounds = saturate(
            num_or(
                lua,
                &npc,
                "conversationTimeoutRounds",
                i64::from(p.npc.conversation_timeout_rounds),
            )
            .max(1),
        );
        p.npc.numeric_capture_cap = saturate(
            num_or(
                lua,
                &npc,
                "numericCaptureCap",
                i64::from(p.npc.numeric_capture_cap),
            )
            .max(0),
        );
        p.npc.reply_initial_delay_ms = saturate(
            num_or(
                lua,
                &npc,
                "replyInitialDelayMs",
                i64::from(p.npc.reply_initial_delay_ms),
            )
            .max(0),
        );
        p.npc.reply_base_delay_ms = saturate(
            num_or(
                lua,
                &npc,
                "replyBaseDelayMs",
                i64::from(p.npc.reply_base_delay_ms),
            )
            .max(0),
        );
        p.npc.reply_byte_factor_ms = saturate(
            num_or(
                lua,
                &npc,
                "replyByteFactorMs",
                i64::from(p.npc.reply_byte_factor_ms),
            )
            .max(0),
        );
        p.npc.talking_keepalive_ms = saturate(
            num_or(
                lua,
                &npc,
                "talkingKeepaliveMs",
                i64::from(p.npc.talking_keepalive_ms),
            )
            .max(0),
        );
        p.npc.idle_roam_attempts = saturate(
            num_or(
                lua,
                &npc,
                "idleRoamAttempts",
                i64::from(p.npc.idle_roam_attempts),
            )
            .max(0),
        );
        p.npc.idle_roam_delay_ms = saturate(
            num_or(
                lua,
                &npc,
                "idleRoamDelayMs",
                i64::from(p.npc.idle_roam_delay_ms),
            )
            .max(0),
        );
        p.npc.sleep_search_range_x = saturate(
            num_or(
                lua,
                &npc,
                "sleepSearchRangeX",
                i64::from(p.npc.sleep_search_range_x),
            )
            .max(0),
        );
        p.npc.sleep_search_range_y = saturate(
            num_or(
                lua,
                &npc,
                "sleepSearchRangeY",
                i64::from(p.npc.sleep_search_range_y),
            )
            .max(0),
        );
    }

    if let Ok(Value::Table(dp)) = formulas.get::<Value>("deathLossPercent") {
        p.death_penalty = DeathPenalty {
            base_percent: saturate(num_or(
                lua,
                &dp,
                "base",
                i64::from(p.death_penalty.base_percent),
            )),
            promoted_percent: saturate(num_or(
                lua,
                &dp,
                "promoted",
                i64::from(p.death_penalty.promoted_percent),
            )),
            per_blessing: saturate(num_or(
                lua,
                &dp,
                "perBlessing",
                i64::from(p.death_penalty.per_blessing),
            )),
        };
    }

    if let Ok(Value::Table(fish)) = formulas.get::<Value>("fishing") {
        p.fishing.model = match str_or(&fish, "model", "").as_str() {
            "probe" => FishingSuccessModel::Probe,
            "linear" | "linearClamp" => FishingSuccessModel::LinearClamp,
            _ => p.fishing.model,
        };
        p.fishing.probe_diff =
            saturate(num_or(lua, &fish, "diff", i64::from(p.fishing.probe_diff)).max(0));
        p.fishing.probe_prob =
            saturate(num_or(lua, &fish, "prob", i64::from(p.fishing.probe_prob)));
        p.fishing.min_chance = float_or(&fish, "minChance", p.fishing.min_chance);
        p.fishing.max_chance = float_or(&fish, "maxChance", p.fishing.max_chance);
        p.fishing.skill_base = saturate(num_or(
            lua,
            &fish,
            "skillBase",
            i64::from(p.fishing.skill_base),
        ));
        p.fishing.skill_coeff = float_or(&fish, "skillCoeff", p.fishing.skill_coeff);
    }

    if let Ok(Value::Table(stone)) = formulas.get::<Value>("destroyableStone") {
        p.destroyable_stone.chance_percent = num_or(
            lua,
            &stone,
            "chance",
            i64::from(p.destroyable_stone.chance_percent),
        )
        .clamp(0, 100) as i32;
        p.destroyable_stone.self_damage = saturate(num_or(
            lua,
            &stone,
            "selfDamage",
            i64::from(p.destroyable_stone.self_damage),
        ));
    }

    if let Ok(Value::Table(stamina)) = formulas.get::<Value>("stamina") {
        let hours = num_or(
            lua,
            &stamina,
            "hours",
            i64::from(p.stamina_max_minutes) / 60,
        )
        .max(0);
        p.stamina_max_minutes = saturate(hours.saturating_mul(60).min(i64::from(u16::MAX)));
        p.stamina_regen_seconds = saturate(
            num_or(
                lua,
                &stamina,
                "regenSeconds",
                i64::from(p.stamina_regen_seconds),
            )
            .max(0),
        );
        p.stamina_drain_seconds = saturate(
            num_or(
                lua,
                &stamina,
                "drainSeconds",
                i64::from(p.stamina_drain_seconds),
            )
            .max(0),
        );
        let r = &mut p.stamina_rules;
        r.offline_delay_seconds = saturate(
            num_or(
                lua,
                &stamina,
                "offlineDelaySeconds",
                i64::from(r.offline_delay_seconds),
            )
            .max(0),
        );
        r.regen_online = bool_or(&stamina, "regenOnline", r.regen_online);
        r.no_loot_minutes =
            saturate(num_or(lua, &stamina, "noLootMinutes", i64::from(r.no_loot_minutes)).max(0));
        r.half_exp_minutes = saturate(
            num_or(
                lua,
                &stamina,
                "halfExpMinutes",
                i64::from(r.half_exp_minutes),
            )
            .max(0),
        );
        r.kill_minutes =
            saturate(num_or(lua, &stamina, "killMinutes", i64::from(r.kill_minutes)).max(0));
        if let Ok(Value::Table(happy)) = stamina.get::<Value>("happyHour") {
            r.happy_minutes =
                saturate(num_or(lua, &happy, "minutes", i64::from(r.happy_minutes)).max(0));
            r.happy_regen_seconds = saturate(
                num_or(
                    lua,
                    &happy,
                    "regenSeconds",
                    i64::from(r.happy_regen_seconds),
                )
                .max(0),
            );
            r.happy_exp_percent =
                saturate(num_or(lua, &happy, "expPercent", i64::from(r.happy_exp_percent)).max(0));
        }
    }

    if let Ok(Value::Table(shared)) = formulas.get::<Value>("sharedExperience") {
        let r = &mut p.shared_exp;
        r.enabled = bool_or(&shared, "enabled", r.enabled);
        r.bonus_percent =
            saturate(num_or(lua, &shared, "bonusPercent", i64::from(r.bonus_percent)).max(0));
        r.bonus_above_exp = u32::try_from(
            num_or(lua, &shared, "bonusAboveExp", i64::from(r.bonus_above_exp)).max(0),
        )
        .unwrap_or(u32::MAX);
    }
    p.loot_message = bool_or(&formulas, "lootMessage", p.loot_message);
    if let Ok(Value::Table(bank)) = formulas.get::<Value>("bank") {
        let r = &mut p.bank;
        r.junior_limit = u64::try_from(
            num_or(
                lua,
                &bank,
                "juniorLimit",
                i64::try_from(r.junior_limit).unwrap_or(i64::MAX),
            )
            .max(0),
        )
        .unwrap_or(0);
        r.withdraw_needs_capacity =
            bool_or(&bank, "withdrawNeedsCapacity", r.withdraw_needs_capacity);
    }
    if let Ok(Value::Table(shop)) = formulas.get::<Value>("shop") {
        let r = &mut p.shop;
        r.pays_from_bank = bool_or(&shop, "paysFromBank", r.pays_from_bank);
        let (bag, price) = r.backpack.unwrap_or((0, 0));
        let bag = num_or(lua, &shop, "backpack", i64::from(bag));
        let price = num_or(lua, &shop, "backpackPrice", i64::from(price));
        r.backpack = u16::try_from(bag)
            .ok()
            .filter(|b| *b > 0)
            .map(|b| (b, u32::try_from(price.max(0)).unwrap_or(u32::MAX)));
    }

    if let Ok(Value::Table(creatures)) = formulas.get::<Value>("creatures") {
        p.item_regen_hp = saturate(num_or(
            lua,
            &creatures,
            "itemRegenHp",
            i64::from(p.item_regen_hp),
        ));
        p.item_regen_mana = saturate(num_or(
            lua,
            &creatures,
            "itemRegenMana",
            i64::from(p.item_regen_mana),
        ));
    }

    if let Ok(Value::Table(pvp)) = formulas.get::<Value>("pvp") {
        let r = &mut p.pvp_rules;
        let ms = |key: &str, d: u32| saturate(num_or(lua, &pvp, key, i64::from(d)).max(0));
        r.loot_protection_ms = ms("lootProtectionMs", r.loot_protection_ms);
        r.move_attack_delay_ms = ms("moveAttackDelayMs", r.move_attack_delay_ms);
        r.black_skull_days = ms("blackSkullDays", r.black_skull_days);
        r.optional_pvp_walk_through_ms =
            ms("optionalPvpWalkThroughMs", r.optional_pvp_walk_through_ms);
        r.spawn_block_same_floor = bool_or(&pvp, "spawnBlockSameFloor", r.spawn_block_same_floor);
        r.blessing_death_rules = bool_or(&pvp, "blessingDeathRules", r.blessing_death_rules);
        r.kill_credit_all_damage_dealers = bool_or(
            &pvp,
            "killCreditAllDamageDealers",
            r.kill_credit_all_damage_dealers,
        );
        r.self_defence_without_pz_block = bool_or(
            &pvp,
            "selfDefenceWithoutPzBlock",
            r.self_defence_without_pz_block,
        );
        r.hardcore_pvp_rules = bool_or(&pvp, "hardcorePvpRules", r.hardcore_pvp_rules);
        r.stacking_rules = bool_or(&pvp, "stackingRules", r.stacking_rules);
    }

    if let Ok(Value::Table(spells)) = formulas.get::<Value>("monsterSpells") {
        p.monster_spells.cadence = match str_or(&spells, "cadence", "").as_str() {
            "machineGun" | "machine_gun" => MonsterSpellCadence::MachineGun,
            "round" => MonsterSpellCadence::Round,
            _ => p.monster_spells.cadence,
        };
    }

    p.raid_wave_max_count = saturate(
        num_or(
            lua,
            &formulas,
            "raidWaveMaxCount",
            i64::from(p.raid_wave_max_count),
        )
        .clamp(1, 256),
    );

    p.pin_corpus_path_spawn_target();
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_1098_match_today_constants() {
        let p = MechanicsProfile::for_version(ProtocolVersion::V1098);
        assert_eq!(p.beat_ms, 50);
        assert_eq!(p.path_cost, PathCostModel::TerrainWeighted);
        assert_eq!(p.path_search, PathSearchModel::Reverse);
        assert_eq!(p.attack_speed_ms, 0);
        assert_eq!(p.armor, ArmorReduction::Randomized);
        assert_eq!(p.weakest_target_metric, WeakestTargetMetric::CurrentHp);
        assert_eq!(p.distance_keep, DistanceKeep::PerType);
        assert_eq!(p.spawn_near_player, SpawnNearPlayer::RadiusShrink);
        assert_eq!(p.spawn_placement, SpawnPlacement::Classic772Bfs);
        assert_eq!(p.respawn_model, RespawnModel::Monsterhome772);
        assert_eq!(p.level_exp, LevelExpModel::Tfs);
        assert_eq!(p.step_speed, StepSpeedModel::TfsLog);
        assert!(p.follow_repath_without_path);
        assert_eq!(p.corpse_decay_offset_ms, 30_000);
        assert!(p.underground_sees_surface);
        assert_eq!(p.damage_text_format, DamageTextFormat::AttackerAttribution);
        assert_eq!(p.decay_clock, DecayClockModel::RoundNumber);
        assert_eq!(p.skill_try_scaling, SkillTryScaling::Flat);
        assert_eq!(
            p.container_window_alloc,
            ContainerWindowAlloc::ClientChooses
        );
        assert_eq!(p.fishing, FishingTuning::classic_772());
        assert_eq!(p.fight_modes.defensive_def, 1.80);
        assert!(!p.classic_equipment_slots);
        assert!(p.conjure_from_hands_only);
    }

    #[test]
    fn linear_go_effective_speed_matches_gameserver() {
        assert_eq!(linear_go_effective_speed(42), 164);
        assert_eq!(linear_go_effective_speed(0), 80);
    }

    #[test]
    fn defaults_800_are_772_plus_the_7_8_to_8_0_changes() {
        let mut era_800 = MechanicsProfile::for_version(ProtocolVersion::V800);
        let era_772 = MechanicsProfile::for_version(ProtocolVersion::V772);
        // 7.8 stamina (`Stamina` rev 48409): 56 h, half experience in the last 14 h,
        // regenerated only offline at one minute per two, spent on kills.
        assert_eq!(era_800.stamina_max_minutes, 56 * 60);
        assert_eq!(era_800.stamina_regen_seconds, 120);
        assert_eq!(era_800.stamina_drain_seconds, 60);
        assert_eq!(era_800.stamina_rules, StaminaRules::V780);
        assert_eq!(era_772.stamina_max_minutes, 0);
        assert_eq!(era_772.stamina_rules, StaminaRules::CLASSIC);
        era_800.stamina_regen_seconds = era_772.stamina_regen_seconds;
        era_800.stamina_rules = era_772.stamina_rules;
        // 7.8 loot protection and same-floor spawn blocking; nothing later.
        assert_eq!(
            era_800.pvp_rules,
            PvpRules {
                loot_protection_ms: 10_000,
                spawn_block_same_floor: true,
                ..PvpRules::CLASSIC
            }
        );
        assert_eq!(era_772.pvp_rules, PvpRules::CLASSIC);
        era_800.pvp_rules = era_772.pvp_rules;
        // 8.0 weapons (news 536), the 2007 spell rules and the skill potions.
        assert_eq!(era_800.weapon_under_level_percent, 50);
        assert!(era_800.thrown_weapons_stay && era_800.one_shield_only);
        assert!(era_800.weapon_extra_defense && era_800.spell_rules_2007);
        assert!(era_800.skill_conditions);
        assert!(!era_772.skill_conditions && !era_772.one_shield_only);
        era_800.weapon_under_level_percent = era_772.weapon_under_level_percent;
        era_800.thrown_weapons_stay = era_772.thrown_weapons_stay;
        era_800.one_shield_only = era_772.one_shield_only;
        era_800.weapon_extra_defense = era_772.weapon_extra_defense;
        era_800.spell_rules_2007 = era_772.spell_rules_2007;
        era_800.skill_conditions = era_772.skill_conditions;
        // Nothing from 8.1 on.
        assert!(!era_800.spell_groups && era_800.classic_damage_runes);
        assert!(!era_800.weapon_element_damage && !era_800.monster_element_modifiers);
        assert!(!era_800.buff_spells && !era_800.elemental_conditions);
        assert_eq!(era_800.heal_coeff, era_772.heal_coeff);
        assert_eq!(era_800.shared_exp, SharedExpRules::OFF);
        assert_eq!(era_800.bank, BankRules::CLASSIC);
        assert_eq!(era_800.spell_coeff.mode, SpellFormulaMode::Scale);
        assert_eq!(era_800.spell_coeff.magic_mult, 4);
        assert_eq!(era_800.spell_coeff.magic_base, 25);
        assert_eq!(era_800.spell_coeff.level_add_div, 5);
        assert_eq!(era_772.spell_coeff.mode, SpellFormulaMode::Scale);
        era_800.stamina_max_minutes = 0;
        era_800.spell_coeff = era_772.spell_coeff;
        assert_eq!(
            era_800.attack_tuning,
            AttackTuning {
                skill_mult: 1,
                skill_base: 4,
                divisor: 14,
                level_div: 5,
                distance_min_level_div: 5,
            }
        );
        assert_eq!(
            era_772.attack_tuning,
            AttackTuning::classic(era_772.damage_probe)
        );
        era_800.attack_tuning = era_772.attack_tuning;
        // Berserk costs 120 mana in 8.0 (`Berserk` rev 120110).
        assert_eq!(
            era_800.berserk,
            BerserkTuning {
                mana: 120,
                ..BerserkTuning::WEAPON_800
            }
        );
        assert_eq!(era_772.berserk, BerserkTuning::CLASSIC_772);
        era_800.berserk = era_772.berserk;
        assert_eq!(era_800, era_772);
    }

    #[test]
    fn defaults_860_are_800_plus_the_dated_changes() {
        let mut era_860 = MechanicsProfile::for_version(ProtocolVersion::V860);
        let era_800 = MechanicsProfile::for_version(ProtocolVersion::V800);
        assert_eq!(era_860.heal_coeff, SpellCoeff::ADDITIVE); // 8.1
        assert_eq!(era_860.spell_coeff, SpellCoeff::ADDITIVE); // 8.1
        assert!(era_860.spell_groups && !era_800.spell_groups); // 8.1
        assert!(!era_860.classic_damage_runes && era_800.classic_damage_runes); // 8.1
        assert_eq!(era_860.heal_friend_additive, Some((10.0, 14.0))); // 8.1
        assert_eq!(era_860.death_penalty_model, DeathPenaltyModel::Curve); // 8.41
        assert_eq!(era_860.stamina_max_minutes, 42 * 60); // 8.41
        assert!(era_860.container_autostack_any_slot); // 8.6
        assert!(era_860.weapon_element_damage && era_860.weapon_extra_defense); // 8.1, 8.0
        assert_eq!(era_860.pvp_rules, PvpRules::for_version(860)); // 7.8-8.53
        assert_eq!(era_800.pvp_rules, PvpRules::for_version(800)); // 7.8
        assert!(!era_800.weapon_element_damage && era_800.weapon_extra_defense); // 8.0
        assert!(era_860.monster_element_modifiers && !era_800.monster_element_modifiers); // 8.1
        assert!(era_860.house_items_need_invite && !era_800.house_items_need_invite); // 8.5
        assert!(era_860.buff_spells && !era_800.buff_spells); // 8.4
        assert!(era_860.attack_spells_delay_swing && !era_800.attack_spells_delay_swing); // 8.4
        assert_eq!(era_860.haste_speed_offsets, Some((24, 56))); // 8.60 wiki
        assert_eq!(era_800.haste_speed_offsets, None);
        assert!(era_860.unified_spell_text && !era_800.unified_spell_text); // 8.6
        assert!(era_860.spell_rules_2007 && era_800.spell_rules_2007); // 8.0
        assert!(era_860.skill_conditions && era_800.skill_conditions); // 8.0
        assert!(era_860.corpse_loot_loose && !era_800.corpse_loot_loose); // 8.6
        assert!(era_860.elemental_conditions && !era_800.elemental_conditions); // 8.1
        // 8.0 weapons (news 536).
        assert_eq!(era_860.weapon_under_level_percent, 50);
        assert_eq!(era_800.weapon_under_level_percent, 50);
        assert!(era_860.thrown_weapons_stay && era_800.thrown_weapons_stay);
        assert!(era_860.one_shield_only && era_800.one_shield_only);
        assert!(era_860.equipment_requirements && !era_800.equipment_requirements); // 8.2
        // 8.41 regen steps and premium band, 8.55 two-hour band, 1 per 10 min, no loot.
        assert_eq!(
            era_860.stamina_rules,
            StaminaRules {
                offline_delay_seconds: 600,
                regen_online: false,
                happy_minutes: 120,
                happy_regen_seconds: 600,
                happy_exp_percent: 50,
                no_loot_minutes: 840,
                half_exp_minutes: 840,
                kill_minutes: 2,
            }
        );
        assert_eq!(era_800.stamina_rules, StaminaRules::V780);
        era_860.stamina_rules = era_800.stamina_rules;
        // 8.41: one minute per three minutes offline (7.8: per two).
        assert_eq!(era_860.stamina_regen_seconds, 180);
        era_860.stamina_regen_seconds = era_800.stamina_regen_seconds;
        // 8.60's Berserk costs 115 (rev 277963), 8.0's 120.
        assert_eq!(era_860.berserk, BerserkTuning::WEAPON_800);
        era_860.berserk = era_800.berserk;
        // 8.1 shared experience, 8.4 bonus and party loot messages.
        assert_eq!(
            era_860.shared_exp,
            SharedExpRules {
                enabled: true,
                bonus_percent: 5,
                bonus_above_exp: 20,
            }
        );
        assert_eq!(era_800.shared_exp, SharedExpRules::OFF);
        assert!(era_860.loot_message && !era_800.loot_message);
        era_860.shared_exp = era_800.shared_exp;
        // 8.40 junior accounts, 8.60 capacity check.
        assert_eq!(
            era_860.bank,
            BankRules {
                junior_limit: 1000,
                withdraw_needs_capacity: true,
            }
        );
        assert_eq!(era_800.bank, BankRules::CLASSIC);
        era_860.bank = era_800.bank;
        era_860.loot_message = era_800.loot_message;
        era_860.heal_coeff = era_800.heal_coeff;
        era_860.spell_coeff = era_800.spell_coeff;
        era_860.spell_groups = era_800.spell_groups;
        era_860.classic_damage_runes = era_800.classic_damage_runes;
        era_860.heal_friend_additive = era_800.heal_friend_additive;
        era_860.death_penalty_model = era_800.death_penalty_model;
        era_860.stamina_max_minutes = era_800.stamina_max_minutes;
        era_860.container_autostack_any_slot = era_800.container_autostack_any_slot;
        era_860.weapon_element_damage = era_800.weapon_element_damage;
        era_860.weapon_extra_defense = era_800.weapon_extra_defense;
        era_860.monster_element_modifiers = era_800.monster_element_modifiers;
        era_860.house_items_need_invite = era_800.house_items_need_invite;
        era_860.buff_spells = era_800.buff_spells;
        era_860.attack_spells_delay_swing = era_800.attack_spells_delay_swing;
        era_860.haste_speed_offsets = era_800.haste_speed_offsets;
        era_860.unified_spell_text = era_800.unified_spell_text;
        era_860.spell_rules_2007 = era_800.spell_rules_2007;
        era_860.corpse_loot_loose = era_800.corpse_loot_loose;
        era_860.elemental_conditions = era_800.elemental_conditions;
        era_860.weapon_under_level_percent = era_800.weapon_under_level_percent;
        era_860.thrown_weapons_stay = era_800.thrown_weapons_stay;
        era_860.one_shield_only = era_800.one_shield_only;
        era_860.equipment_requirements = era_800.equipment_requirements;
        era_860.pvp_rules = era_800.pvp_rules;
        assert_eq!(era_860.player_speed_model, PlayerSpeedModel::Classic772);
        era_860.player_speed_model = era_800.player_speed_model;
        assert_eq!(era_860, era_800);
    }

    #[test]
    fn data_formulas_800_lua_matches_the_built_in_profile() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let loaded = load_mechanics(&data, ProtocolVersion::V800).profile;
        let mut built_in = MechanicsProfile::for_version(ProtocolVersion::V800);
        // `800.lua` runs the linear speed formula; the built-in fallback keeps its curve.
        assert_eq!(loaded.player_speed_model, PlayerSpeedModel::Classic772);
        built_in.player_speed_model = loaded.player_speed_model;
        assert_eq!(loaded.stamina_rules, StaminaRules::V780);
        assert_eq!(loaded.stamina_regen_seconds, 120);
        assert_eq!(loaded.pvp_rules.loot_protection_ms, 10_000);
        assert!(loaded.spell_rules_2007 && loaded.skill_conditions);
        assert_eq!(loaded.berserk.mana, 120);
        assert_eq!(loaded, built_in);
    }

    #[test]
    fn data_formulas_860_lua_matches_the_built_in_profile() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let loaded = load_mechanics(&data, ProtocolVersion::V860).profile;
        let mut built_in = MechanicsProfile::for_version(ProtocolVersion::V860);
        // The script's heal levelMult/magicMult only matter in scale mode.
        built_in.heal_coeff = loaded.heal_coeff;
        built_in.spell_coeff = loaded.spell_coeff;
        assert_eq!(loaded.heal_coeff.mode, SpellFormulaMode::Additive);
        assert_eq!(loaded.spell_coeff.mode, SpellFormulaMode::Additive);
        assert_eq!(loaded.spell_coeff.level_div, 5);
        assert_eq!(loaded, built_in);
    }

    #[test]
    fn defaults_772_match_linear_go_profile() {
        let p = MechanicsProfile::for_version(ProtocolVersion::V772);
        assert_eq!(p.beat_ms, 50);
        assert_eq!(p.path_cost, PathCostModel::TerrainWeighted);
        assert_eq!(p.path_search, PathSearchModel::Reverse);
        assert_eq!(p.attack_speed_ms, 0);
        assert_eq!(p.armor, ArmorReduction::Randomized);
        assert_eq!(p.weakest_target_metric, WeakestTargetMetric::CurrentHp);
        assert_eq!(p.distance_keep, DistanceKeep::PerType);
        assert_eq!(p.spawn_near_player, SpawnNearPlayer::RadiusShrink);
        assert_eq!(p.spawn_placement, SpawnPlacement::Classic772Bfs);
        assert_eq!(p.respawn_model, RespawnModel::Monsterhome772);
        assert_eq!(p.level_exp, LevelExpModel::DeltaPoly);
        assert_eq!(p.step_speed, StepSpeedModel::LinearGo);
        assert_eq!(p.step_beat_ms, 50);
        assert_eq!(p.conditions.fire, TickSpec { dmg: 10, ticks: 8 });
        assert_eq!(p.conditions.energy, TickSpec { dmg: 25, ticks: 10 });
        assert_eq!(p.fight_modes.defensive_def, 1.80);
        assert_eq!(p.fishing, FishingTuning::classic_772());
        assert_eq!(p.destroyable_stone, DestroyableStoneTuning::tvp_pick());
        assert!(p.follow_repath_without_path);
        assert_eq!(p.corpse_decay_offset_ms, 30_000);
        assert!(p.underground_sees_surface);
        assert_eq!(p.damage_text_format, DamageTextFormat::AttackerAttribution);
        assert!(p.classic_equipment_slots);
        assert!(p.conjure_from_hands_only);
        assert_eq!(p.fishing.model, FishingSuccessModel::Probe);
        assert_eq!(p.fishing.probe_diff, 80);
        assert_eq!(p.fishing.probe_prob, 50);
        assert_eq!(p.destroyable_stone.chance_percent, 40);
        assert_eq!(p.destroyable_stone.self_damage, -50);
        assert_eq!(p.item_regen_hp, 1);
        assert_eq!(p.item_regen_mana, 4);
        assert_eq!(p.raid_wave_max_count, 64);
        assert_eq!(
            p.skill_timers,
            crate::skill_timer::SkillTimers::classic_772()
        );
    }

    #[test]
    fn missing_file_falls_back_to_defaults() {
        let dir = std::env::temp_dir().join("tfs_formulas_missing_test");
        let m = load_mechanics(&dir, ProtocolVersion::V1098);
        assert_eq!(
            m.profile,
            MechanicsProfile::for_version(ProtocolVersion::V1098)
        );
        assert!(m.hooks.weapon_damage(10, 50, 0, 8).is_none());
    }

    #[test]
    fn partial_table_overlays_onto_defaults() {
        let lua = Lua::new();
        lua.load(r#"formulas = { beatMs = 100, stepBeatMs = 100, armor = "randomized" }"#)
            .exec()
            .unwrap();
        let p = parse_profile(&lua, MechanicsProfile::for_version(ProtocolVersion::V1098));
        assert_eq!(p.beat_ms, 50);
        assert_eq!(p.step_beat_ms, 50);
        assert_eq!(p.armor, ArmorReduction::Randomized);
        // Untouched fields keep their 1098 default; corpus path/spawn/target stay locked.
        assert_eq!(p.path_cost, PathCostModel::TerrainWeighted);
        assert_eq!(p.distance_keep, DistanceKeep::PerType);
    }

    #[test]
    fn lua_cannot_override_corpus_path_spawn_target() {
        let lua = Lua::new();
        lua.load(
            r#"
            formulas = {
              pathCost = "fixed",
              pathSearch = "forward",
              weakestTargetMetric = "maxHp",
              spawnNearPlayer = "block",
              spawnPlacement = "shuffle",
              respawnModel = "fixed",
              pathForwardFallback = true,
              followRepathWithoutPath = false,
            }
            "#,
        )
        .exec()
        .unwrap();
        let p = parse_profile(&lua, MechanicsProfile::for_version(ProtocolVersion::V1098));
        assert_eq!(p.path_cost, PathCostModel::TerrainWeighted);
        assert_eq!(p.path_search, PathSearchModel::Reverse);
        assert_eq!(p.weakest_target_metric, WeakestTargetMetric::CurrentHp);
        assert_eq!(p.spawn_near_player, SpawnNearPlayer::RadiusShrink);
        assert_eq!(p.spawn_placement, SpawnPlacement::Classic772Bfs);
        assert_eq!(p.respawn_model, RespawnModel::Monsterhome772);
        assert!(p.follow_repath_without_path);
    }

    #[test]
    fn fishing_overlay_switches_to_linear_clamp() {
        let lua = Lua::new();
        lua.load(
            r#"
            formulas = {
              fishing = { model = "linear", minChance = 12, maxChance = 40, skillBase = 10, skillCoeff = 0.5 },
              destroyableStone = { chance = 25, selfDamage = -30 },
            }
            "#,
        )
        .exec()
        .unwrap();
        let p = parse_profile(&lua, MechanicsProfile::for_version(ProtocolVersion::V772));
        assert_eq!(p.fishing.model, FishingSuccessModel::LinearClamp);
        assert_eq!(p.fishing.min_chance, 12.0);
        assert_eq!(p.fishing.max_chance, 40.0);
        assert_eq!(p.fishing.skill_coeff, 0.5);
        assert_eq!(p.destroyable_stone.chance_percent, 25);
        assert_eq!(p.destroyable_stone.self_damage, -30);
    }

    #[test]
    fn stamina_rules_load_from_formulas() {
        let lua = Lua::new();
        lua.load(
            r"formulas = { stamina = { hours = 42, offlineDelaySeconds = 60, regenOnline = true,
              noLootMinutes = 100, halfExpMinutes = 200, killMinutes = 3,
              happyHour = { minutes = 30, regenSeconds = 900, expPercent = 25 } } }",
        )
        .exec()
        .unwrap();
        let p = parse_profile(&lua, MechanicsProfile::for_version(ProtocolVersion::V800));
        assert_eq!(
            p.stamina_rules,
            StaminaRules {
                offline_delay_seconds: 60,
                regen_online: true,
                happy_minutes: 30,
                happy_regen_seconds: 900,
                happy_exp_percent: 25,
                no_loot_minutes: 100,
                half_exp_minutes: 200,
                kill_minutes: 3,
            }
        );
        // 8.41 alone: hour 42 at 1 per 12 minutes, loot kept.
        let r = StaminaRules::for_version(841);
        assert_eq!(
            (r.happy_minutes, r.happy_regen_seconds, r.no_loot_minutes),
            (60, 720, 0)
        );
    }

    #[test]
    fn classic_equipment_slots_can_be_overridden_by_formulas() {
        let lua = Lua::new();
        lua.load(r"formulas = { classicEquipmentSlots = false }")
            .exec()
            .unwrap();
        let p = parse_profile(&lua, MechanicsProfile::for_version(ProtocolVersion::V772));
        assert!(!p.classic_equipment_slots);
    }

    #[test]
    fn conjure_from_hands_only_can_be_overridden_by_formulas() {
        let lua = Lua::new();
        lua.load(r"formulas = { conjureFromHandsOnly = false }")
            .exec()
            .unwrap();
        let p = parse_profile(&lua, MechanicsProfile::for_version(ProtocolVersion::V772));
        assert!(!p.conjure_from_hands_only);
    }

    #[test]
    fn tier2_hook_used_when_registered() {
        let lua = Lua::new();
        lua.load(
            r"
            function getWeaponDamage(skill, attack, mode, level)
                return skill + attack + mode + level
            end
            ",
        )
        .exec()
        .unwrap();
        let hooks = FormulaHooks::from_lua(lua);
        assert_eq!(hooks.weapon_damage(1, 2, 3, 4), Some(10));
        // Unregistered hook stays native (None).
        assert_eq!(hooks.spell_damage(1, 2, 3), None);
    }

    #[test]
    fn monster_spell_cadence_defaults_to_machine_gun() {
        let p = MechanicsProfile::for_version(ProtocolVersion::V772);
        assert_eq!(p.monster_spells.cadence, MonsterSpellCadence::MachineGun);
        assert_eq!(
            p.monster_spells.round_interval_ms(false, Some(1), true, 1),
            2000
        );
    }

    #[test]
    fn monster_spell_round_interval_follows_distance() {
        let t = MonsterSpellTuning::classic_772();
        assert_eq!(t.round_interval_ms(true, Some(4), true, 4), 1000);
        assert_eq!(t.round_interval_ms(false, Some(1), true, 1), 2000);
        assert_eq!(t.round_interval_ms(false, Some(3), false, 4), 1000);
        assert_eq!(t.round_interval_ms(false, Some(3), true, 1), 4000);
        assert_eq!(t.round_interval_ms(false, Some(4), true, 4), 1000);
        assert_eq!(t.round_interval_ms(false, None, true, 1), 1000);
    }

    #[test]
    fn monster_spell_cadence_overlay() {
        let lua = Lua::new();
        lua.load(r#"formulas = { monsterSpells = { cadence = "round" } }"#)
            .exec()
            .unwrap();
        let p = parse_profile(&lua, MechanicsProfile::for_version(ProtocolVersion::V772));
        assert_eq!(p.monster_spells.cadence, MonsterSpellCadence::Round);
        assert_eq!(
            p.monster_spells.round_interval_ms(false, Some(1), true, 1),
            2000
        );
        assert_eq!(
            p.monster_spells.round_interval_ms(false, Some(3), true, 1),
            4000
        );
    }

    #[test]
    fn nested_condition_table_parses() {
        let lua = Lua::new();
        lua.load(
            r"formulas = { conditions = { fire = {dmg=12, ticks=9}, energy = {dmg=30, ticks=12} } }",
        )
        .exec()
        .unwrap();
        let p = parse_profile(&lua, MechanicsProfile::for_version(ProtocolVersion::V772));
        assert_eq!(p.conditions.fire, TickSpec { dmg: 12, ticks: 9 });
        assert_eq!(p.conditions.energy, TickSpec { dmg: 30, ticks: 12 });
    }
}
