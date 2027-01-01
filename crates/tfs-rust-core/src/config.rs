//! `config.lua` loaded via mlua (TFS-style globals).
// C++ reference: `configmanager.cpp` `ConfigManager::load`.

use mlua::{Lua, Value};
use std::path::Path;
use tfs_rust_common::error::{Result, TfsRustError};
use tfs_rust_common::saturate;
use tfs_rust_common::{MechanicsVersion, ProtocolVersion, WorldType, protocol_version_from_i64};
use tracing::info;

mod keys;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetConfig {
    pub ip: String,
    pub bind_only_global_address: bool,
    pub login_port: u16,
    pub game_port: u16,
    /// Where server lists ask; `None` = nowhere.
    pub status_port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbConfig {
    pub host: String,
    pub user: String,
    pub pass: String,
    pub database: String,
    pub port: u16,
    /// Path of a socket file to use in place of host and port.
    pub socket: Option<String>,
}

fn is_missing_config_key(err: &TfsRustError) -> bool {
    match err {
        TfsRustError::Config(msg) => msg.starts_with("missing "),
        _ => false,
    }
}

pub(crate) fn get_string_or(cfg: &ConfigManager, key: &str, default: &str) -> Result<String> {
    debug_assert!(keys::is_known(key), "`{key}` is not in config/keys.rs");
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
    /// Keys the file leaves at nil, by `= nil` or by a word Lua does not know.
    nothing: Vec<String>,
}

impl ConfigManager {
    pub fn load(path: &Path) -> Result<Self> {
        let chunk = std::fs::read_to_string(path)
            .map_err(|e| TfsRustError::Config(format!("read {}: {e}", path.display())))?;
        let config = Self::from_source(&chunk, &path.display().to_string())?;
        info!(file = %path.display(), "loaded config.lua");
        Ok(config)
    }

    /// A config from Lua source; `name` stands for the file in error messages. Every known key
    /// that is there has a value the server can use: anything else is an error here, so readers
    /// only meet keys that are left out.
    pub fn from_source(source: &str, name: &str) -> Result<Self> {
        let mut config = Self {
            lua: Lua::new(),
            nothing: Vec::new(),
        };
        let mut wrong = config
            .run(source, name)
            .and_then(|()| config.wrong_values())
            .map_err(|e| TfsRustError::Lua(format!("execute {name}: {e}")))?;
        wrong.extend(config.wrong_rates());
        if wrong.is_empty() {
            return Ok(config);
        }
        Err(TfsRustError::Config(format!(
            "{name}: {}",
            wrong.join("\n  ")
        )))
    }

    /// Run the file and note the keys it leaves at nil, which Lua itself does not keep.
    fn run(&mut self, source: &str, name: &str) -> mlua::Result<()> {
        let globals = self.lua.globals();
        // Lua asks the hooks only about globals that are not there. So the keys stay in a table
        // of their own until the file is done, and a second assignment is seen as well.
        let keys = self.lua.create_table()?;
        let nothing = self.lua.create_table()?;
        let hooks = self.lua.create_table()?;
        hooks.raw_set("__index", keys.clone())?;
        let (to, empty) = (keys.clone(), nothing.clone());
        hooks.raw_set(
            "__newindex",
            self.lua
                .create_function(move |_, (_, key, value): (mlua::Table, Value, Value)| {
                    empty.raw_set(key.clone(), value.is_nil().then_some(true))?;
                    to.raw_set(key, value)
                })?,
        )?;
        globals.set_metatable(Some(hooks))?;
        self.lua.load(source).set_name(name).exec()?;
        globals.set_metatable(None)?;
        for pair in keys.pairs::<Value, Value>() {
            let (key, value) = pair?;
            globals.raw_set(key, value)?;
        }
        for pair in nothing.pairs::<Value, Value>() {
            if let Value::String(key) = pair?.0 {
                self.nothing.push(key.to_string_lossy());
            }
        }
        Ok(())
    }

    fn value(&self, key: &str) -> Result<Value> {
        self.lua
            .globals()
            .get(key)
            .map_err(|e| TfsRustError::Config(format!("lua get {key}: {e}")))
    }

    /// [`Self::value`] of a key the server reads, so it must be in the list of known keys.
    fn known_value(&self, key: &str) -> Result<Value> {
        debug_assert!(keys::is_known(key), "`{key}` is not in config/keys.rs");
        self.value(key)
    }

    /// Scripts may ask for any key of the file.
    pub fn get_string(&self, key: &str) -> Result<String> {
        match self.value(key)? {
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
        match self.known_value(key)? {
            Value::Number(n) => Ok(n),
            Value::Integer(i) => Ok(i as f64),
            Value::Nil => Err(TfsRustError::Config(format!("missing number key `{key}`"))),
            _ => Err(TfsRustError::Config(format!("key `{key}` is not a number"))),
        }
    }

    pub fn get_i64(&self, key: &str) -> Result<i64> {
        match self.known_value(key)? {
            Value::Integer(i) => Ok(i),
            Value::Number(n) => Ok(n as i64),
            Value::Nil => Err(TfsRustError::Config(format!("missing integer key `{key}`"))),
            _ => Err(TfsRustError::Config(format!(
                "key `{key}` is not an integer"
            ))),
        }
    }

    pub fn get_bool(&self, key: &str) -> Result<bool> {
        match self.known_value(key)? {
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

    /// TFS `marketOfferDuration`: seconds an offer stays (default 30 days).
    pub fn market_offer_duration(&self) -> Result<u64> {
        let v = get_i64_or(self, "marketOfferDuration", 30 * 24 * 60 * 60)?;
        Ok(u64::try_from(v).unwrap_or(0))
    }

    /// TFS `premiumToCreateMarketOffer` (default true).
    pub fn market_needs_premium(&self) -> Result<bool> {
        get_bool_or(self, "premiumToCreateMarketOffer", true)
    }

    /// TFS `maxMarketOffersAtATimePerPlayer` (default 100, which is also the most).
    pub fn market_offer_limit(&self) -> Result<usize> {
        let v = get_i64_or(self, "maxMarketOffersAtATimePerPlayer", 100)?;
        Ok(usize::try_from(v).unwrap_or(0))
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

    /// `rateSkill`: how fast weapon skills, shielding and fishing train by use.
    pub fn rate_skill(&self) -> Result<f64> {
        self.rate("rateSkill")
    }

    /// `rateMagic`: how fast spent mana trains the magic level.
    pub fn rate_magic(&self) -> Result<f64> {
        self.rate("rateMagic")
    }

    /// `rateLoot`: multiplies the chance of each loot entry, not its amount.
    pub fn rate_loot(&self) -> Result<f64> {
        self.rate("rateLoot")
    }

    /// `rateSpawn`: 2 brings killed monsters back twice as fast.
    pub fn rate_spawn(&self) -> Result<f64> {
        self.rate("rateSpawn")
    }

    /// A rate is 1 when the key is left out.
    fn rate(&self, key: &str) -> Result<f64> {
        match self.get_f64(key) {
            Ok(v) => Ok(v.max(0.0)),
            Err(e) if is_missing_config_key(&e) => Ok(1.0),
            Err(e) => Err(e),
        }
    }

    /// Every rate that is negative or absurdly high, so a typing mistake stops the start instead
    /// of the server running on 1. A wrong type is [`Self::wrong_values`]' to tell.
    fn wrong_rates(&self) -> Vec<String> {
        let mut wrong = Vec::new();
        let stages = self.lua.globals().raw_get::<Value>("experienceStages");
        if self.exp_stages_enabled().unwrap_or(false)
            && matches!(stages, Ok(Value::Table(_) | Value::Nil))
        {
            match self.check_experience_stages() {
                Ok(()) => {}
                Err(TfsRustError::Config(e)) => wrong.push(e),
                Err(e) => wrong.push(e.to_string()),
            }
        }
        for key in ["rateExp", "rateSkill", "rateMagic", "rateLoot", "rateSpawn"] {
            let Ok(rate) = self.get_f64(key) else {
                continue;
            };
            if !(0.0..=HIGHEST_RATE).contains(&rate) {
                wrong.push(format!(
                    "`{key}` is {rate}: it must be from 0 to {HIGHEST_RATE}"
                ));
            } else if key == "rateSpawn" && rate == 0.0 {
                wrong.push("`rateSpawn` is 0: it must be above 0 (0.5 is half as fast)".into());
            }
        }
        wrong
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

    /// OTBM path under the data dir: `world/{mapName}.otbm`.
    pub fn map_otbm_relative(&self) -> Result<String> {
        Ok(otbm_relative_for_map_name(&self.map_name()?))
    }

    /// Associated house XML under the data dir: `world/{mapName}-houses.xml`.
    pub fn map_houses_xml_relative(&self) -> Result<String> {
        Ok(houses_xml_relative_for_map_name(&self.map_name()?))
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

    /// With `expStages = true`, every stage must be readable.
    fn check_experience_stages(&self) -> Result<()> {
        let stages = self.parse_experience_stages()?;
        let wrong = |what: String| Err(TfsRustError::Config(format!("experienceStages: {what}")));
        if stages.is_empty() {
            return wrong("`expStages` is true, but there is no stage".into());
        }
        for (n, stage) in (1..).zip(&stages) {
            if !(0.0..=HIGHEST_RATE).contains(&stage.multiplier) {
                return wrong(format!(
                    "stage {n}: `multiplier` is {}: it must be from 0 to {HIGHEST_RATE}",
                    stage.multiplier
                ));
            }
            if stage.max_level.is_some_and(|max| max < stage.min_level) {
                return wrong(format!("stage {n}: `maxlevel` is below `minlevel`"));
            }
        }
        Ok(())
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
        for (n, stage_val) in (1..).zip(stages_tbl.sequence_values::<Value>()) {
            let stage_val = stage_val
                .map_err(|e| TfsRustError::Config(format!("experienceStages entry: {e}")))?;
            let Value::Table(stage_tbl) = stage_val else {
                return Err(TfsRustError::Config(format!(
                    "experienceStages: stage {n} is not a table"
                )));
            };
            let place = |e| TfsRustError::Config(format!("stage {n}: {e}"));
            let min_level = table_i32_required(&stage_tbl, "minlevel").map_err(place)?;
            let max_level = table_i32_optional(&stage_tbl, "maxlevel").map_err(place)?;
            let multiplier = table_f64_required(&stage_tbl, "multiplier").map_err(place)?;
            out.push(ExperienceStage {
                min_level,
                max_level,
                multiplier,
            });
        }
        Ok(out)
    }
}

const HIGHEST_RATE: f64 = 10_000.0;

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
}

impl ChatConfig {
    pub fn from_config(cfg: &ConfigManager) -> Result<Self> {
        Ok(Self {
            yell_minimum_level: saturate(get_i64_or(cfg, "yellMinimumLevel", 2)?.max(0)),
            yell_allow_premium: get_bool_or(cfg, "yellAlwaysAllowPremium", false)?,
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

/// The error lists the names that work.
fn parse_world_type(name: &str) -> std::result::Result<WorldType, String> {
    match name.to_ascii_lowercase().as_str() {
        // 8.53 names (TibiaWiki `Updates/8.53` rev 267056): Optional, Open and Hardcore PvP.
        "pvp" | "open-pvp" => Ok(WorldType::Pvp),
        "no-pvp" | "nopvp" | "optional-pvp" => Ok(WorldType::NoPvp),
        "pvp-enforced" | "pvpenforced" | "hardcore-pvp" => Ok(WorldType::PvpEnforced),
        _ => Err(
            "write \"pvp\", \"no-pvp\" or \"pvp-enforced\" (or their 8.60 names \"open-pvp\", \
             \"optional-pvp\" and \"hardcore-pvp\")"
                .into(),
        ),
    }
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
        let world_type = parse_world_type(&get_string_or(cfg, "worldType", "pvp")?)
            .map_err(|e| TfsRustError::Config(format!("`worldType`: {e}")))?;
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

/// `config.lua` `deSpawnRange`: how many floors a monster may leave its spawn's floor
/// (default 2; 0 is no limit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonsterWorldConfig {
    pub despawn_z_range: i32,
}

impl MonsterWorldConfig {
    pub fn from_config(cfg: &ConfigManager) -> Result<Self> {
        Ok(Self {
            despawn_z_range: saturate(get_i64_or(cfg, "deSpawnRange", 2)?),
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
        let status_port = match get_i64_or(cfg, "statusProtocolPort", i64::from(login_port))? {
            0 => None,
            port => Some(checked_port(port, "statusProtocolPort")?),
        };
        if status_port == Some(game_port) {
            return Err(TfsRustError::Config(
                "`statusProtocolPort` cannot be the same as `gameProtocolPort`. Use the login \
                 port, a port of its own, or 0 for none"
                    .into(),
            ));
        }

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
        let socket = get_string_or(cfg, "mysqlSock", "")?;

        Ok(Self {
            host,
            user,
            pass,
            database,
            port,
            socket: (!socket.is_empty()).then_some(socket),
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
