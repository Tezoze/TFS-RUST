//! `config.lua` loaded via mlua (TFS-style globals).
// C++ reference: `configmanager.cpp` `ConfigManager::load`.

use mlua::{Lua, Value};
use std::path::{Path, PathBuf};
use tfs_rust_common::error::{Result, TfsRustError};
use tfs_rust_common::saturate;
use tfs_rust_common::{MechanicsVersion, ProtocolVersion, WorldType, protocol_version_from_i64};
use tracing::info;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetConfig {
    pub ip: String,
    pub bind_only_global_address: bool,
    pub login_port: u16,
    pub game_port: u16,
    pub status_port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbConfig {
    pub host: String,
    pub user: String,
    pub pass: String,
    pub database: String,
    pub port: u16,
    pub sock: String,
}

fn is_missing_config_key(err: &TfsRustError) -> bool {
    match err {
        TfsRustError::Config(msg) => msg.starts_with("missing "),
        _ => false,
    }
}

pub(crate) fn get_string_or(cfg: &ConfigManager, key: &str, default: &str) -> Result<String> {
    match cfg.get_string(key) {
        Ok(v) => Ok(v),
        Err(e) if is_missing_config_key(&e) => Ok(default.to_string()),
        Err(e) => Err(e),
    }
}

pub(crate) fn get_i64_or(cfg: &ConfigManager, key: &str, default: i64) -> Result<i64> {
    match cfg.get_i64(key) {
        Ok(v) => Ok(v),
        Err(e) if is_missing_config_key(&e) => Ok(default),
        Err(e) => Err(e),
    }
}

pub(crate) fn get_bool_or(cfg: &ConfigManager, key: &str, default: bool) -> Result<bool> {
    match cfg.get_bool(key) {
        Ok(v) => Ok(v),
        Err(e) if is_missing_config_key(&e) => Ok(default),
        Err(e) => Err(e),
    }
}

fn checked_port(value: i64, key: &str) -> Result<u16> {
    if !(1..=i64::from(u16::MAX)).contains(&value) {
        return Err(TfsRustError::Config(format!(
            "key `{key}` port out of range: {value}"
        )));
    }
    Ok(saturate(value))
}

pub struct ConfigManager {
    lua: Lua,
}

impl ConfigManager {
    pub fn load(path: &Path) -> Result<Self> {
        let chunk = std::fs::read_to_string(path)
            .map_err(|e| TfsRustError::Config(format!("read {}: {e}", path.display())))?;
        let config = Self::from_source(&chunk, &path.display().to_string())?;
        info!(file = %path.display(), "loaded config.lua");
        Ok(config)
    }

    /// A config from Lua source; `name` stands for the file in error messages.
    pub fn from_source(source: &str, name: &str) -> Result<Self> {
        let lua = Lua::new();
        lua.load(source)
            .set_name(name)
            .exec()
            .map_err(|e| TfsRustError::Lua(format!("execute {name}: {e}")))?;
        Ok(Self { lua })
    }

    pub fn get_string(&self, key: &str) -> Result<String> {
        let v: Value = self
            .lua
            .globals()
            .get(key)
            .map_err(|e| TfsRustError::Config(format!("lua get {key}: {e}")))?;
        match v {
            Value::String(s) => Ok(s.to_string_lossy()),
            Value::Integer(i) => Ok(i.to_string()),
            Value::Number(n) => Ok(n.to_string()),
            Value::Boolean(b) => Ok(b.to_string()),
            Value::Nil => Err(TfsRustError::Config(format!("missing string key `{key}`"))),
            _ => Err(TfsRustError::Config(format!(
                "key `{key}` is not convertible to string"
            ))),
        }
    }

    pub fn get_f64(&self, key: &str) -> Result<f64> {
        let v: Value = self
            .lua
            .globals()
            .get(key)
            .map_err(|e| TfsRustError::Config(format!("lua get {key}: {e}")))?;
        match v {
            Value::Number(n) => Ok(n),
            Value::Integer(i) => Ok(i as f64),
            Value::Nil => Err(TfsRustError::Config(format!("missing number key `{key}`"))),
            _ => Err(TfsRustError::Config(format!("key `{key}` is not a number"))),
        }
    }

    pub fn get_i64(&self, key: &str) -> Result<i64> {
        let v: Value = self
            .lua
            .globals()
            .get(key)
            .map_err(|e| TfsRustError::Config(format!("lua get {key}: {e}")))?;
        match v {
            Value::Integer(i) => Ok(i),
            Value::Number(n) => Ok(n as i64),
            Value::Nil => Err(TfsRustError::Config(format!("missing integer key `{key}`"))),
            _ => Err(TfsRustError::Config(format!(
                "key `{key}` is not an integer"
            ))),
        }
    }

    pub fn get_bool(&self, key: &str) -> Result<bool> {
        let v: Value = self
            .lua
            .globals()
            .get(key)
            .map_err(|e| TfsRustError::Config(format!("lua get {key}: {e}")))?;
        match v {
            Value::Boolean(b) => Ok(b),
            Value::Nil => Err(TfsRustError::Config(format!("missing bool key `{key}`"))),
            _ => Err(TfsRustError::Config(format!(
                "key `{key}` is not a boolean"
            ))),
        }
    }

    /// Fail fast at startup if any required global is absent.
    pub fn require_keys(&self, keys: &[&str]) -> Result<()> {
        for key in keys {
            let v: Value = self
                .lua
                .globals()
                .get(*key)
                .map_err(|e| TfsRustError::Config(format!("lua get {key}: {e}")))?;
            if v.is_nil() {
                return Err(TfsRustError::Config(format!(
                    "required config key `{key}` is missing"
                )));
            }
        }
        Ok(())
    }

    pub fn lua(&self) -> &Lua {
        &self.lua
    }

    /// C++ `ConfigManager::DEPOT_FREE_LIMIT` — `configmanager.cpp` (default 2000).
    pub fn depot_free_limit(&self) -> Result<u32> {
        let v = get_i64_or(self, "depotFreeLimit", 2000)?;
        Ok(saturate(v.max(0)))
    }

    /// C++ `ConfigManager::DEPOT_PREMIUM_LIMIT` — `configmanager.cpp` (default 10000).
    pub fn depot_premium_limit(&self) -> Result<u32> {
        let v = get_i64_or(self, "depotPremiumLimit", 10000)?;
        Ok(saturate(v.max(0)))
    }

    /// `useHouseAreaPrices` — corpus per-area SQM from `house-prices.ron` (default false).
    pub fn use_house_area_prices(&self) -> Result<bool> {
        get_bool_or(self, "useHouseAreaPrices", false)
    }

    /// TFS `housePriceEachSQM`. `-1` keeps XML rent when area prices are off.
    pub fn house_price_each_sqm(&self) -> Result<i64> {
        get_i64_or(self, "housePriceEachSQM", -1)
    }

    /// C++ `ConfigManager::RATE_EXPERIENCE` (`rateExp`, default 1.0).
    pub fn rate_experience(&self) -> Result<f64> {
        match self.get_f64("rateExp") {
            Ok(v) => Ok(v.max(0.0)),
            Err(e) if is_missing_config_key(&e) => Ok(1.0),
            Err(e) => Err(e),
        }
    }

    /// C++ `ConfigManager::RATE_SKILL` (`rateSkill`, default 1.0 when unset).
    /// Multiplies combat-skill tries gained (`Player:onGainSkillTries`).
    pub fn rate_skill(&self) -> Result<f64> {
        match self.get_f64("rateSkill") {
            Ok(v) => Ok(v.max(0.0)),
            Err(e) if is_missing_config_key(&e) => Ok(1.0),
            Err(e) => Err(e),
        }
    }

    /// C++ `ConfigManager::RATE_MAGIC` (`rateMagic`, default 1.0 when unset).
    /// Multiplies mana-spent / magic-level tries (`Player:onGainSkillTries` for `SKILL_MAGLEVEL`).
    pub fn rate_magic(&self) -> Result<f64> {
        match self.get_f64("rateMagic") {
            Ok(v) => Ok(v.max(0.0)),
            Err(e) if is_missing_config_key(&e) => Ok(1.0),
            Err(e) => Err(e),
        }
    }

    /// C++ `ConfigManager::RATE_LOOT` (`rateLoot`, default 1.0 when unset).
    pub fn rate_loot(&self) -> Result<f64> {
        match self.get_f64("rateLoot") {
            Ok(v) => Ok(v.max(0.0)),
            Err(e) if is_missing_config_key(&e) => Ok(1.0),
            Err(e) => Err(e),
        }
    }

    /// C++ `ConfigManager::RATE_SPAWN` (`rateSpawn`, default 1.0 when unset).
    pub fn rate_spawn(&self) -> Result<f64> {
        match self.get_f64("rateSpawn") {
            Ok(v) => Ok(v.max(0.0)),
            Err(e) if is_missing_config_key(&e) => Ok(1.0),
            Err(e) => Err(e),
        }
    }

    /// C++ `ConfigManager::DEFAULT_WORLD_LIGHT` (`defaultWorldLight`, default true).
    pub fn default_world_light(&self) -> Result<bool> {
        get_bool_or(self, "defaultWorldLight", true)
    }

    /// TVP/TFS `mapName` — stem of `data/world/{name}.otbm` (default `forgotten`).
    pub fn map_name(&self) -> Result<String> {
        let raw = get_string_or(self, "mapName", "forgotten")?;
        Ok(normalize_map_name(&raw))
    }

    /// TVP/TFS `mapAuthor` (informational; unused by mechanics).
    pub fn map_author(&self) -> Result<String> {
        get_string_or(self, "mapAuthor", "")
    }

    /// OTBM path under the data dir: `world/{mapName}.otbm`.
    pub fn map_otbm_relative(&self) -> Result<String> {
        Ok(otbm_relative_for_map_name(&self.map_name()?))
    }

    /// Associated house XML under the data dir: `world/{mapName}-houses.xml`.
    pub fn map_houses_xml_relative(&self) -> Result<String> {
        Ok(houses_xml_relative_for_map_name(&self.map_name()?))
    }

    /// `dataLayers`: the operator's own folders on top of `data/`, the last one winning. Paths
    /// count from the folder the server is started in, like `data/`. A folder that does not
    /// exist is an error: the server must not start without content somebody expects.
    pub fn data_layers(&self) -> Result<Vec<PathBuf>> {
        const KEY: &str = "dataLayers";
        let wrong = || TfsRustError::Config(format!("`{KEY}` must be a list of folder names"));
        let value: Value = self
            .lua
            .globals()
            .get(KEY)
            .map_err(|e| TfsRustError::Config(format!("lua get {KEY}: {e}")))?;
        let table = match value {
            Value::Nil => return Ok(Vec::new()),
            Value::Table(table) => table,
            _ => return Err(wrong()),
        };
        let mut layers: Vec<PathBuf> = Vec::new();
        for name in table.sequence_values::<Value>() {
            // Not `String`: Lua would turn a number into one.
            let Ok(Value::String(name)) = name else {
                return Err(wrong());
            };
            let layer = PathBuf::from(name.to_str().map_err(|_| wrong())?.to_string());
            if !layer.is_dir() {
                return Err(TfsRustError::Config(format!(
                    "`{KEY}`: there is no folder {} (paths count from {})",
                    layer.display(),
                    std::env::current_dir().unwrap_or_default().display()
                )));
            }
            let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
            let inside = |a: &Path, b: &Path| real(a).starts_with(real(b));
            if let Some(other) = layers
                .iter()
                .find(|other| inside(&layer, other) || inside(other, &layer))
            {
                return Err(TfsRustError::Config(format!(
                    "`{KEY}`: {} and {} are the same folder or lie in one another",
                    other.display(),
                    layer.display()
                )));
            }
            layers.push(layer);
        }
        // `{ name = "x" }` or a gap would otherwise be dropped without a word.
        if table.pairs::<Value, Value>().count() != layers.len() {
            return Err(wrong());
        }
        Ok(layers)
    }

    /// Live non-house tile overlay. Default false — boot stays OTBM-only.
    pub fn persist_map_items(&self) -> Result<bool> {
        get_bool_or(self, "persistMapItems", false)
    }

    /// 7.72 `map.dat` `RefreshedCylinders`: sector columns refreshed each minute
    /// (`operate.c` `RefreshCylinders`). The original file sets 8. 0 turns the job off.
    pub fn refreshed_cylinders(&self) -> Result<u32> {
        let n = get_i64_or(self, "refreshedCylinders", 8)?;
        Ok(u32::try_from(n.clamp(0, 4096)).unwrap_or(8))
    }

    /// `world/{mapName}-live.bin` under the data dir.
    pub fn live_map_relative(&self) -> Result<String> {
        Ok(live_map_relative_for_map_name(&self.map_name()?))
    }

    /// Scale try gains by a config rate — TFS `Player:onGainSkillTries`
    /// (`tries = tries * rateSkill` / `rateMagic`). Uses `floor(base * rate)`.
    #[inline]
    pub fn scale_tries(base: u64, rate: f64) -> u64 {
        if base == 0 || rate.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            return 0;
        }
        let scaled = (base as f64) * rate;
        if !scaled.is_finite() || scaled >= u64::MAX as f64 {
            u64::MAX
        } else {
            scaled.floor() as u64
        }
    }

    /// C++ `ConfigManager::DEATH_LOSE_PERCENT` (`deathLosePercent`, default -1).
    /// - `-1` => use default formula.
    /// - `0..100` => fixed percentage loss.
    pub fn death_lose_percent(&self) -> Result<i32> {
        let v = saturate(get_i64_or(self, "deathLosePercent", -1)?);
        Ok(v)
    }

    /// Whether level-based experience stages are enabled (`expStages`, default false).
    pub fn exp_stages_enabled(&self) -> Result<bool> {
        get_bool_or(self, "expStages", false)
    }

    /// Effective experience rate for `level`.
    ///
    /// - `expStages = false` → returns `rateExp`.
    /// - `expStages = true`  → uses `experienceStages` table when present; falls back to `rateExp`
    ///   if missing/invalid/no-matching-stage.
    pub fn experience_rate_for_level(&self, level: i32) -> Result<f64> {
        let base_rate = self.rate_experience()?;
        if !self.exp_stages_enabled()? {
            return Ok(base_rate);
        }
        let stages = self.parse_experience_stages()?;
        if stages.is_empty() {
            return Ok(base_rate);
        }
        let l = level.max(1);
        for stage in &stages {
            if l >= stage.min_level && stage.max_level.is_none_or(|max| l <= max) {
                return Ok(stage.multiplier.max(0.0));
            }
        }
        Ok(base_rate)
    }

    fn parse_experience_stages(&self) -> Result<Vec<ExperienceStage>> {
        let v: Value = self
            .lua
            .globals()
            .get("experienceStages")
            .map_err(|e| TfsRustError::Config(format!("lua get experienceStages: {e}")))?;
        let Value::Table(stages_tbl) = v else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for stage_val in stages_tbl.sequence_values::<Value>() {
            let stage_val = stage_val
                .map_err(|e| TfsRustError::Config(format!("experienceStages entry: {e}")))?;
            let Value::Table(stage_tbl) = stage_val else {
                continue;
            };
            let min_level = table_i32_required(&stage_tbl, "minlevel")?;
            let max_level = table_i32_optional(&stage_tbl, "maxlevel")?;
            let multiplier = table_f64_required(&stage_tbl, "multiplier")?;
            out.push(ExperienceStage {
                min_level,
                max_level,
                multiplier,
            });
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ExperienceStage {
    min_level: i32,
    max_level: Option<i32>,
    multiplier: f64,
}

fn table_i32_required(table: &mlua::Table, key: &str) -> Result<i32> {
    let v: Value = table
        .get(key)
        .map_err(|e| TfsRustError::Config(format!("experienceStages[{key}]: {e}")))?;
    match v {
        Value::Integer(i) => Ok(saturate(i)),
        Value::Number(n) => Ok(n as i32),
        Value::Nil => Err(TfsRustError::Config(format!(
            "experienceStages entry missing `{key}`"
        ))),
        _ => Err(TfsRustError::Config(format!(
            "experienceStages `{key}` must be a number"
        ))),
    }
}

fn table_i32_optional(table: &mlua::Table, key: &str) -> Result<Option<i32>> {
    let v: Value = table
        .get(key)
        .map_err(|e| TfsRustError::Config(format!("experienceStages[{key}]: {e}")))?;
    match v {
        Value::Integer(i) => Ok(Some(saturate(i))),
        Value::Number(n) => Ok(Some(n as i32)),
        Value::Nil => Ok(None),
        _ => Err(TfsRustError::Config(format!(
            "experienceStages `{key}` must be a number when present"
        ))),
    }
}

fn table_f64_required(table: &mlua::Table, key: &str) -> Result<f64> {
    let v: Value = table
        .get(key)
        .map_err(|e| TfsRustError::Config(format!("experienceStages[{key}]: {e}")))?;
    match v {
        Value::Integer(i) => Ok(i as f64),
        Value::Number(n) => Ok(n),
        Value::Nil => Err(TfsRustError::Config(format!(
            "experienceStages entry missing `{key}`"
        ))),
        _ => Err(TfsRustError::Config(format!(
            "experienceStages `{key}` must be a number"
        ))),
    }
}

/// Connection idle/timeout settings — C++ `configmanager.cpp` `KICK_AFTER_MINUTES` +
/// 772 `connections.cc` dead-connection literals.
///
/// `kick_idle_after_minutes` is config-driven (`config.lua` `kickIdlePlayerAfterMinutes`,
/// default 15). The idle warning fires at that many minutes; the forced kick fires one
/// minute later (matching the C++ "disconnected in one minute" message at
/// `connections.cc:29-33` and kick at `connections.cc:35`).
///
/// The proactive ping cadence (rounds 30/60) and the dead-connection timeout (round 90)
/// are 772 engine constants (`connections.cc:24,37`) — not config-driven in the C++
/// decompile, so they stay as fixed constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionConfig {
    /// `config.lua` `kickIdlePlayerAfterMinutes` (default 15) — idle warning fires at this
    /// many minutes; forced kick one minute later.
    pub kick_idle_after_minutes: u32,
}

impl ConnectionConfig {
    /// C++ `configmanager.cpp` `KICK_AFTER_MINUTES` default (`kickIdlePlayerAfterMinutes`, 15).
    pub fn defaults() -> Self {
        Self {
            kick_idle_after_minutes: 15,
        }
    }

    pub fn from_config(cfg: &ConfigManager) -> Result<Self> {
        Ok(Self {
            kick_idle_after_minutes: saturate(
                get_i64_or(cfg, "kickIdlePlayerAfterMinutes", 15)?.max(0),
            ),
        })
    }

    /// 772 round (1 round = 1 s) at which the idle warning fires
    /// (`connections.cc:29` — `LastAction == kick_minutes * 60`).
    pub fn idle_warn_rounds(&self) -> u32 {
        self.kick_idle_after_minutes.saturating_mul(60)
    }

    /// 772 round at which the forced idle kick fires — one minute after the warning
    /// (`connections.cc:35` — `LastAction >= (kick_minutes + 1) * 60`).
    pub fn idle_kick_rounds(&self) -> u32 {
        self.kick_idle_after_minutes
            .saturating_add(1)
            .saturating_mul(60)
    }
}

/// Chat / yell settings — C++ `configmanager.cpp` `YELL_MINIMUM_LEVEL` / `YELL_ALLOW_PREMIUM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChatConfig {
    /// C++ `yellMinimumLevel` (default 2) — `configmanager.cpp:264`.
    pub yell_minimum_level: u32,
    /// C++ `yellAlwaysAllowPremium` (default false) — `configmanager.cpp:196`.
    /// When true, premium players may yell below `yell_minimum_level`.
    pub yell_allow_premium: bool,
    /// C++ `maxMessageBuffer` (default 4) — `configmanager.cpp:255`.
    /// Flood protection: number of messages allowed before mute escalation.
    pub max_message_buffer: u32,
}

impl ChatConfig {
    /// C++ `configmanager.cpp` defaults when keys are absent.
    pub fn defaults() -> Self {
        Self {
            yell_minimum_level: 2,
            yell_allow_premium: false,
            max_message_buffer: 4,
        }
    }

    pub fn from_config(cfg: &ConfigManager) -> Result<Self> {
        Ok(Self {
            yell_minimum_level: saturate(get_i64_or(cfg, "yellMinimumLevel", 2)?.max(0)),
            yell_allow_premium: get_bool_or(cfg, "yellAlwaysAllowPremium", false)?,
            max_message_buffer: saturate(get_i64_or(cfg, "maxMessageBuffer", 4)?.max(0)),
        })
    }
}

/// PvP world settings — C++ `configmanager.cpp` `worldType` / `protectionLevel` /
/// `pzLocked` / `whiteSkullTime` + 772 unjust multi-window keys (TVP-shaped names).
///
/// `worldType` maps to the 772 decompile `WorldType` enum (`NORMAL` → [`WorldType::Pvp`],
/// `NON_PVP` → [`WorldType::NoPvp`], `PVP_ENFORCED` → [`WorldType::PvpEnforced`]).
/// `protectionLevel` is the minimum level for PvP (both players must be ≥ this level).
///
/// Logout / PZ lock duration uses `pzLocked` (ms). 772 `BlockLogout(60)` is ~60 s at
/// ~1 `RoundNr`/s (`Other` subsystem); default `pzLocked = 60000` matches that.
/// Unjustified PvP uses `whiteSkullTime` (seconds) — 772 `BlockLogout(900)` ≡ default
/// `15 * 60`.
///
/// Unjust kill ladder (`CheckPlayerkilling`) uses day/week/month windows — **not**
/// `killsToRedSkull` / `killsToBlackSkull` / `timeToDecreaseFrags` (ignored for 772).
// C++ reference: `config.cc` `WorldType` / `ProtectionLevel`, `crmain.cc` `BlockLogout`,
// `crplayer.cc` `CheckPlayerkilling`, TVP `configmanager.cpp` `killsDayRedSkull`….
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PvpConfig {
    /// `config.lua` `worldType` (default `"pvp"` → [`WorldType::Pvp`]).
    pub world_type: WorldType,
    /// `config.lua` `protectionLevel` (default 1) — both players must be ≥ this level to fight.
    pub protection_level: u32,
    /// `config.lua` `pzLocked` — combat logout / PZ-lock duration in milliseconds (default 60000).
    pub pz_locked_ms: u32,
    /// `config.lua` `whiteSkullTime` — unjustified PvP / white-skull lock in seconds (default 900).
    pub white_skull_time_secs: u32,
    /// `config.lua` `redSkullDuration` — seconds added to `PlayerkillerEnd` (default 30 days).
    pub red_skull_duration_secs: u32,
    /// `config.lua` `unjustDaySeconds` — 772 day window is 24*60*60 = 86400 s (original
    /// binary `TPlayer::CheckPlayerkilling`; the fusion32 decompile has 86000).
    pub unjust_day_secs: u32,
    /// `config.lua` `unjustWeekSeconds` (default 604800).
    pub unjust_week_secs: u32,
    /// `config.lua` `unjustMonthSeconds` (default 2592000).
    pub unjust_month_secs: u32,
    /// `config.lua` `killsDayRedSkull` (default 3).
    pub kills_day_red: u32,
    /// `config.lua` `killsWeekRedSkull` (default 5).
    pub kills_week_red: u32,
    /// `config.lua` `killsMonthRedSkull` (default 10).
    pub kills_month_red: u32,
    /// `config.lua` `killsDayBanishment` — decompile default **6** (not TVP 5).
    pub kills_day_ban: u32,
    /// `config.lua` `killsWeekBanishment` (default 10).
    pub kills_week_ban: u32,
    /// `config.lua` `killsMonthBanishment` (default 20).
    pub kills_month_ban: u32,
    /// `config.lua` `banDaysLength` — account ban expiry days on excessive kills (default 30).
    pub ban_days_length: u32,
}

impl PvpConfig {
    /// C++ `configmanager.cpp` / 772 `CheckPlayerkilling` defaults when keys are absent.
    pub fn defaults() -> Self {
        Self {
            world_type: WorldType::Pvp,
            protection_level: 1,
            pz_locked_ms: 60_000,
            white_skull_time_secs: 15 * 60,
            red_skull_duration_secs: 30 * 24 * 60 * 60,
            unjust_day_secs: 86_400,
            unjust_week_secs: 604_800,
            unjust_month_secs: 2_592_000,
            kills_day_red: 3,
            kills_week_red: 5,
            kills_month_red: 10,
            kills_day_ban: 6,
            kills_week_ban: 10,
            kills_month_ban: 20,
            ban_days_length: 30,
        }
    }

    /// 772 `BlockLogout` delay in `RoundNr` units for ordinary combat / aggressive spells.
    ///
    /// `RoundNr` advances once per `Other` subsystem fire (~1000 ms). Ceil-divide ms so
    /// `pzLocked = 60000` → 60 rounds (772 hardcoded `BlockLogout(60)`).
    pub fn pz_locked_rounds(&self) -> u32 {
        self.pz_locked_ms.saturating_add(999) / 1000
    }

    /// 772 `BlockLogout(900)` / TFS Infight extension on unjustified kill — seconds → rounds.
    pub fn white_skull_rounds(&self) -> u32 {
        self.white_skull_time_secs.max(1)
    }

    pub fn from_config(cfg: &ConfigManager) -> Result<Self> {
        let world_type = match get_string_or(cfg, "worldType", "pvp")?
            .to_ascii_lowercase()
            .as_str()
        {
            // 8.53 names (TibiaWiki `Updates/8.53` rev 267056): Optional, Open and Hardcore PvP.
            "pvp" | "open-pvp" => WorldType::Pvp,
            "no-pvp" | "nopvp" | "optional-pvp" => WorldType::NoPvp,
            "pvp-enforced" | "pvpenforced" | "hardcore-pvp" => WorldType::PvpEnforced,
            other => {
                return Err(TfsRustError::Config(format!(
                    "config.lua `worldType` has invalid value `{other}` (expected pvp|no-pvp|pvp-enforced, or open-pvp|optional-pvp|hardcore-pvp)"
                )));
            }
        };
        let d = Self::defaults();
        Ok(Self {
            world_type,
            protection_level: saturate(get_i64_or(cfg, "protectionLevel", 1)?.max(0)),
            pz_locked_ms: saturate(get_i64_or(cfg, "pzLocked", 60_000)?.max(0)),
            white_skull_time_secs: saturate(get_i64_or(cfg, "whiteSkullTime", 15 * 60)?.max(0)),
            red_skull_duration_secs: saturate(
                get_i64_or(
                    cfg,
                    "redSkullDuration",
                    i64::from(d.red_skull_duration_secs),
                )?
                .max(0),
            ),
            unjust_day_secs: saturate(
                get_i64_or(cfg, "unjustDaySeconds", i64::from(d.unjust_day_secs))?.max(0),
            ),
            unjust_week_secs: saturate(
                get_i64_or(cfg, "unjustWeekSeconds", i64::from(d.unjust_week_secs))?.max(0),
            ),
            unjust_month_secs: saturate(
                get_i64_or(cfg, "unjustMonthSeconds", i64::from(d.unjust_month_secs))?.max(0),
            ),
            kills_day_red: saturate(
                get_i64_or(cfg, "killsDayRedSkull", i64::from(d.kills_day_red))?.max(0),
            ),
            kills_week_red: saturate(
                get_i64_or(cfg, "killsWeekRedSkull", i64::from(d.kills_week_red))?.max(0),
            ),
            kills_month_red: saturate(
                get_i64_or(cfg, "killsMonthRedSkull", i64::from(d.kills_month_red))?.max(0),
            ),
            kills_day_ban: saturate(
                get_i64_or(cfg, "killsDayBanishment", i64::from(d.kills_day_ban))?.max(0),
            ),
            kills_week_ban: saturate(
                get_i64_or(cfg, "killsWeekBanishment", i64::from(d.kills_week_ban))?.max(0),
            ),
            kills_month_ban: saturate(
                get_i64_or(cfg, "killsMonthBanishment", i64::from(d.kills_month_ban))?.max(0),
            ),
            ban_days_length: saturate(
                get_i64_or(cfg, "banDaysLength", i64::from(d.ban_days_length))?.max(0),
            ),
        })
    }
}

/// Monster despawn / walk-back settings — C++ `configmanager.cpp` ~232–251.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonsterWorldConfig {
    /// C++ `deSpawnRadius` / `Monster::despawnRadius` (default 50).
    pub despawn_radius: i32,
    /// C++ `deSpawnRange` / `Monster::despawnRange` Z delta (default 2).
    pub despawn_z_range: i32,
    /// C++ `walkToSpawnRadius` / `DEFAULT_WALKTOSPAWNRADIUS` (default 15; 0 disables).
    pub walk_to_spawn_radius: i32,
    /// C++ `removeOnDespawn` — remove creature vs teleport to spawn (default true).
    pub remove_on_despawn: bool,
}

impl MonsterWorldConfig {
    /// C++ `configmanager.cpp` defaults when keys are absent.
    pub fn defaults() -> Self {
        Self {
            despawn_radius: 50,
            despawn_z_range: 2,
            walk_to_spawn_radius: 15,
            remove_on_despawn: true,
        }
    }

    pub fn from_config(cfg: &ConfigManager) -> Result<Self> {
        Ok(Self {
            despawn_radius: saturate(get_i64_or(cfg, "deSpawnRadius", 50)?),
            despawn_z_range: saturate(get_i64_or(cfg, "deSpawnRange", 2)?),
            walk_to_spawn_radius: saturate(get_i64_or(cfg, "walkToSpawnRadius", 15)?),
            remove_on_despawn: get_bool_or(cfg, "removeOnDespawn", true)?,
        })
    }
}

impl NetConfig {
    // C++ ref: src/configmanager.cpp:168-194
    pub fn from_config(cfg: &ConfigManager) -> Result<Self> {
        let ip = get_string_or(cfg, "ip", "127.0.0.1")?;
        let bind_only_global_address = get_bool_or(cfg, "bindOnlyGlobalAddress", false)?;
        let login_port = checked_port(
            get_i64_or(cfg, "loginProtocolPort", 7171)?,
            "loginProtocolPort",
        )?;
        let game_port = checked_port(
            get_i64_or(cfg, "gameProtocolPort", 7172)?,
            "gameProtocolPort",
        )?;
        let status_port = checked_port(
            get_i64_or(cfg, "statusProtocolPort", 7171)?,
            "statusProtocolPort",
        )?;

        Ok(Self {
            ip,
            bind_only_global_address,
            login_port,
            game_port,
            status_port,
        })
    }
}

impl DbConfig {
    // C++ ref: src/configmanager.cpp:178-184
    pub fn from_config(cfg: &ConfigManager) -> Result<Self> {
        let host = get_string_or(cfg, "mysqlHost", "127.0.0.1")?;
        let user = get_string_or(cfg, "mysqlUser", "forgottenserver")?;
        let pass = get_string_or(cfg, "mysqlPass", "")?;
        let database = get_string_or(cfg, "mysqlDatabase", "forgottenserver")?;
        let port = checked_port(get_i64_or(cfg, "mysqlPort", 3306)?, "mysqlPort")?;
        let sock = get_string_or(cfg, "mysqlSock", "")?;

        Ok(Self {
            host,
            user,
            pass,
            database,
            port,
            sock,
        })
    }
}

/// SQLx pool size / timeouts. C++ ref: `configmanager.cpp` `mysqlConnectionPool*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MysqlPoolConfig {
    pub min_connections: u32,
    pub max_connections: u32,
    /// Connections kept only for the ordered player and house saves, so a login rush
    /// that fills the main pool cannot delay a save. `0` = saves share the main pool.
    pub save_connections: u32,
    /// Close idle pool connections after this many seconds; `0` = no idle limit (`None` in SQLx).
    pub idle_timeout_secs: u64,
    /// Max seconds to wait for a free connection; `0` = use 30s (safe default for busy pools).
    pub acquire_timeout_secs: u64,
}

impl MysqlPoolConfig {
    pub fn from_config(cfg: &ConfigManager) -> Result<Self> {
        let min = get_i64_or(cfg, "mysqlConnectionPoolSize", 1)?;
        let max = get_i64_or(cfg, "mysqlConnectionMaxPoolSize", 16)?;
        let save = get_i64_or(cfg, "mysqlSaveConnectionPoolSize", 2)?;
        let idle = get_i64_or(cfg, "mysqlConnectionTimeout", 300)?;
        let acquire = get_i64_or(cfg, "mysqlConnectionAcquireTimeout", 10)?;
        if min < 0 {
            return Err(TfsRustError::Config(
                "mysqlConnectionPoolSize must be >= 0".into(),
            ));
        }
        if max < 1 {
            return Err(TfsRustError::Config(
                "mysqlConnectionMaxPoolSize must be >= 1".into(),
            ));
        }
        if max > 10_000 {
            return Err(TfsRustError::Config(
                "mysqlConnectionMaxPoolSize too large (max 10000)".into(),
            ));
        }
        if !(0..=64).contains(&save) {
            return Err(TfsRustError::Config(
                "mysqlSaveConnectionPoolSize must be between 0 and 64".into(),
            ));
        }
        if idle < 0 {
            return Err(TfsRustError::Config(
                "mysqlConnectionTimeout must be >= 0".into(),
            ));
        }
        if acquire < 0 {
            return Err(TfsRustError::Config(
                "mysqlConnectionAcquireTimeout must be >= 0".into(),
            ));
        }
        let min_u = saturate(min);
        let max_u = saturate(max);
        if min_u > max_u {
            return Err(TfsRustError::Config(
                "mysqlConnectionPoolSize must be <= mysqlConnectionMaxPoolSize".into(),
            ));
        }
        Ok(Self {
            min_connections: min_u,
            max_connections: max_u,
            save_connections: saturate(save),
            idle_timeout_secs: saturate(idle),
            acquire_timeout_secs: saturate(acquire),
        })
    }

    /// Options for the save pool, or `None` when saves share the main pool. One
    /// connection stays open for good, so a save never waits for a fresh connect.
    pub fn to_save_pool_options(&self) -> Option<tfs_rust_db::DbPoolConnectOptions> {
        (self.save_connections > 0).then(|| tfs_rust_db::DbPoolConnectOptions {
            min_connections: 1,
            max_connections: self.save_connections,
            idle_timeout: None,
            ..self.to_db_pool_options()
        })
    }

    /// Build options for [`tfs_rust_db::DbPool::connect`].
    pub fn to_db_pool_options(&self) -> tfs_rust_db::DbPoolConnectOptions {
        use std::time::Duration;
        tfs_rust_db::DbPoolConnectOptions {
            min_connections: self.min_connections,
            max_connections: self.max_connections,
            idle_timeout: if self.idle_timeout_secs == 0 {
                None
            } else {
                Some(Duration::from_secs(self.idle_timeout_secs))
            },
            acquire_timeout: if self.acquire_timeout_secs == 0 {
                Duration::from_secs(30)
            } else {
                Duration::from_secs(self.acquire_timeout_secs)
            },
        }
    }
}

/// Password hashing settings (`config.lua` `legacySha1Enabled`, `passwordHashCost`,
/// `upgradeSha1OnLogin`). `TFS_UPGRADE_SHA1_ON_LOGIN` overrides the upgrade key (`0`/`1`).
pub fn password_hash_config_from(cfg: &ConfigManager) -> Result<tfs_rust_db::PasswordHashConfig> {
    let legacy_sha1_enabled = get_bool_or(cfg, "legacySha1Enabled", true)?;
    let bcrypt_cost = get_i64_or(cfg, "passwordHashCost", 12)?;
    if bcrypt_cost < 0 {
        return Err(TfsRustError::Config("passwordHashCost must be >= 0".into()));
    }
    let mut upgrade_sha1_on_login = get_bool_or(cfg, "upgradeSha1OnLogin", true)?;
    if let Ok(raw) = std::env::var("TFS_UPGRADE_SHA1_ON_LOGIN") {
        upgrade_sha1_on_login = parse_upgrade_sha1_env(&raw).ok_or_else(|| {
            TfsRustError::Config(format!(
                "TFS_UPGRADE_SHA1_ON_LOGIN must be 0/1/true/false, got {raw:?}"
            ))
        })?;
    }
    Ok(tfs_rust_db::PasswordHashConfig::with_upgrade(
        legacy_sha1_enabled,
        saturate(bcrypt_cost),
        upgrade_sha1_on_login,
    )?)
}

fn parse_upgrade_sha1_env(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// `config.lua` `clientVersion` (default 1098). C++ ref: OTClient/TFS client protocol id.
pub fn protocol_version_from_config(cfg: &ConfigManager) -> Result<ProtocolVersion> {
    let raw = get_i64_or(cfg, "clientVersion", 1098)?;
    protocol_version_from_i64(raw).map_err(TfsRustError::Config)
}

/// `TFS_PROTOCOL_VERSION` env overrides `config.lua` `clientVersion`.
pub fn resolve_protocol_version(cfg: &ConfigManager) -> Result<ProtocolVersion> {
    if let Ok(env) = std::env::var("TFS_PROTOCOL_VERSION") {
        let raw: i64 = env
            .parse()
            .map_err(|_| TfsRustError::Config(format!("TFS_PROTOCOL_VERSION invalid: {env:?}")))?;
        return protocol_version_from_i64(raw).map_err(TfsRustError::Config);
    }
    protocol_version_from_config(cfg)
}

/// `config.lua` `mechanicsVersion`: whose rules and data to use. Default: the client's own.
pub fn mechanics_version_from_config(
    cfg: &ConfigManager,
    client: ProtocolVersion,
) -> Result<MechanicsVersion> {
    let raw = get_i64_or(cfg, "mechanicsVersion", i64::from(client.raw()))?;
    MechanicsVersion::for_client(raw, client).map_err(TfsRustError::Config)
}

/// `TFS_MECHANICS_VERSION` env overrides `config.lua` `mechanicsVersion`.
pub fn resolve_mechanics_version(
    cfg: &ConfigManager,
    client: ProtocolVersion,
) -> Result<MechanicsVersion> {
    if let Ok(env) = std::env::var("TFS_MECHANICS_VERSION") {
        let raw: i64 = env
            .parse()
            .map_err(|_| TfsRustError::Config(format!("TFS_MECHANICS_VERSION invalid: {env:?}")))?;
        return MechanicsVersion::for_client(raw, client).map_err(TfsRustError::Config);
    }
    mechanics_version_from_config(cfg, client)
}

/// Strip `.otbm` and empty/whitespace from `mapName`.
pub fn normalize_map_name(raw: &str) -> String {
    let t = raw.trim();
    let t = t
        .strip_suffix(".otbm")
        .or_else(|| t.strip_suffix(".OTBM"))
        .unwrap_or(t)
        .trim();
    if t.is_empty() {
        "forgotten".to_string()
    } else {
        t.to_string()
    }
}

/// `world/{mapName}.otbm` under the data dir.
pub fn otbm_relative_for_map_name(map_name: &str) -> String {
    format!("world/{}.otbm", normalize_map_name(map_name))
}

/// Associated house XML: `world/{mapName}-houses.xml`.
pub fn houses_xml_relative_for_map_name(map_name: &str) -> String {
    format!("world/{}-houses.xml", normalize_map_name(map_name))
}

/// Live tile overlay: `world/{mapName}-live.bin`.
pub fn live_map_relative_for_map_name(map_name: &str) -> String {
    format!("world/{}-live.bin", normalize_map_name(map_name))
}

/// [`live_map_relative_for_map_name`] for the map file itself (`world/forgotten.otbm`).
pub fn live_map_relative_for_map_file(map_rel: &str) -> String {
    let path = Path::new(map_rel);
    match path.strip_prefix("world") {
        Ok(name) => live_map_relative_for_map_name(&name.to_string_lossy()),
        // `TFS_MAP_OTBM` may name a file anywhere.
        Err(_) => {
            let name = path.file_stem().unwrap_or(path.as_os_str());
            live_map_relative_for_map_name(&name.to_string_lossy())
        }
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
