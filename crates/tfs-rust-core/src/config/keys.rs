//! Every key of `config.lua` the server knows, and what may stand there.
//!
//! [`ConfigManager::from_source`] checks a file against this list, so a value that is there is
//! always one the server can use. `config.lua.dist` has exactly these keys, which a test keeps so.

use mlua::Value;
use tfs_rust_common::names::typing_mistakes;
use tfs_rust_common::protocol_version_from_i64;

use super::{ConfigManager, parse_world_type};

/// What a key takes.
#[derive(Clone, Copy)]
enum Kind {
    /// `true` or `false`.
    Flag,
    /// Text in quotes. A bare number is refused: Lua reads the password 0012 as 12.
    Text,
    /// A whole number, from the first to the second.
    Whole(i64, i64),
    /// A number; `ConfigManager::wrong_rates` knows the limits.
    Number,
    /// A table; `ConfigManager::wrong_rates` reads it.
    Table,
    /// A version number: `protocol_version_from_i64` knows them.
    Client,
    /// Text in quotes that the function understands. It says what is right when it does not.
    Word(fn(&str) -> Result<(), String>),
}

const PORT: Kind = Kind::Whole(1, u16::MAX as i64);
/// 0 or more.
const COUNT: Kind = Kind::Whole(0, u32::MAX as i64);
/// 1 or more.
const FROM_ONE: Kind = Kind::Whole(1, u32::MAX as i64);

fn a_folder(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("write the name of a folder, such as \"backups\"".to_owned());
    }
    Ok(())
}

const KNOWN: &[(&str, Kind)] = &[
    ("clientVersion", Kind::Client),
    ("mechanicsVersion", COUNT),
    // Network.
    ("worldType", Kind::Word(|s| parse_world_type(s).map(drop))),
    ("ip", Kind::Text),
    ("bindOnlyGlobalAddress", Kind::Flag),
    ("loginProtocolPort", PORT),
    ("gameProtocolPort", PORT),
    ("statusProtocolPort", Kind::Whole(0, u16::MAX as i64)),
    ("maxPlayers", COUNT),
    ("serverName", Kind::Text),
    ("motd", Kind::Text),
    ("showPlayerLogInConsole", Kind::Flag),
    // MySQL. `MysqlPoolConfig` has tighter limits.
    ("mysqlHost", Kind::Text),
    ("mysqlUser", Kind::Text),
    ("mysqlPass", Kind::Text),
    ("mysqlDatabase", Kind::Text),
    ("mysqlPort", PORT),
    ("mysqlSock", Kind::Text),
    ("mysqlConnectionPoolSize", COUNT),
    ("mysqlConnectionMaxPoolSize", FROM_ONE),
    ("mysqlSaveConnectionPoolSize", COUNT),
    ("mysqlConnectionTimeout", COUNT),
    ("mysqlConnectionAcquireTimeout", COUNT),
    // Passwords.
    ("legacySha1Enabled", Kind::Flag),
    ("upgradeSha1OnLogin", Kind::Flag),
    ("passwordHashCost", Kind::Whole(4, 31)),
    // PvP.
    ("protectionLevel", COUNT),
    ("pzLocked", COUNT),
    ("whiteSkullTime", COUNT),
    ("redSkullDuration", COUNT),
    ("unjustDaySeconds", COUNT),
    ("unjustWeekSeconds", COUNT),
    ("unjustMonthSeconds", COUNT),
    // 0 kills would punish the first one, not switch the rule off.
    ("killsDayRedSkull", FROM_ONE),
    ("killsWeekRedSkull", FROM_ONE),
    ("killsMonthRedSkull", FROM_ONE),
    ("killsDayBanishment", FROM_ONE),
    ("killsWeekBanishment", FROM_ONE),
    ("killsMonthBanishment", FROM_ONE),
    ("banDaysLength", COUNT),
    // Rates and death.
    ("rateExp", Kind::Number),
    ("rateSkill", Kind::Number),
    ("rateLoot", Kind::Number),
    ("rateMagic", Kind::Number),
    ("rateSpawn", Kind::Number),
    ("expStages", Kind::Flag),
    ("experienceStages", Kind::Table),
    ("deathLosePercent", Kind::Whole(-1, 100)),
    // World.
    ("allowChangeOutfit", Kind::Flag),
    ("freePremium", Kind::Flag),
    ("premiumPromotion", Kind::Flag),
    ("onePlayerOnlinePerAccount", Kind::Flag),
    ("learnSpells", Kind::Flag),
    ("kickIdlePlayerAfterMinutes", COUNT),
    ("yellMinimumLevel", COUNT),
    ("yellAlwaysAllowPremium", Kind::Flag),
    ("depotFreeLimit", COUNT),
    ("depotPremiumLimit", COUNT),
    ("marketOfferDuration", FROM_ONE),
    ("premiumToCreateMarketOffer", Kind::Flag),
    ("maxMarketOffersAtATimePerPlayer", Kind::Whole(1, 100)),
    ("defaultWorldLight", Kind::Flag),
    ("deSpawnRange", Kind::Whole(0, 15)),
    // Lua. `LuaRuntime` keeps its own limits when these are left out.
    ("luaMemoryLimit", FROM_ONE),
    ("luaInstructionBudget", COUNT),
    // Saves.
    (
        "serverSaveTime",
        Kind::Word(|s| crate::persistence::server_save::parse_clock(s).map(drop)),
    ),
    ("serverSaveNotifyDuration", Kind::Whole(0, 60)),
    ("serverSaveClose", Kind::Flag),
    ("serverSaveShutdown", Kind::Flag),
    ("onlinePlayerSaveInterval", Kind::Whole(0, 60)),
    ("shutdownSaveTimeout", COUNT),
    // Copies of the database.
    ("backupEveryHours", Kind::Whole(0, 24 * 365)),
    ("backupFolder", Kind::Word(a_folder)),
    ("backupKeepRecent", FROM_ONE),
    ("backupKeepDays", COUNT),
    // Analytics.
    ("analyticsEnabled", Kind::Flag),
    ("analyticsRetentionDays", COUNT),
    ("analyticsHistoryRetentionDays", COUNT),
    ("loadTestScripts", Kind::Flag),
    // Map and houses.
    ("mapName", Kind::Text),
    ("persistMapItems", Kind::Flag),
    ("refreshedCylinders", Kind::Whole(0, 4096)),
    ("houseCommands", Kind::Flag),
    ("housesOnlyPremium", Kind::Flag),
    ("guildHallsOnlyForLeaders", Kind::Flag),
    ("useHouseAreaPrices", Kind::Flag),
    ("housePriceEachSQM", Kind::Whole(-1, u32::MAX as i64)),
    (
        "houseRentPeriod",
        Kind::Word(|s| crate::house::HouseRentPeriod::parse(s).map(drop)),
    ),
    ("houseRentGraceDays", Kind::Whole(1, 3650)),
];

/// Keys of older templates and of TFS that change nothing, with what holds instead.
const DEAD: &[(&str, &str)] = &[
    (
        "maxMessageBuffer",
        "muting for spam follows the original rules",
    ),
    (
        "deSpawnRadius",
        "how far a monster walks is set by its spawn",
    ),
    (
        "removeOnDespawn",
        "what a monster far from its spawn does is a built-in rule",
    ),
    (
        "walkToSpawnRadius",
        "how far a monster walks is set by its spawn",
    ),
    ("mapAuthor", "nothing shows it"),
    (
        "killsToRedSkull",
        "use killsDayRedSkull, killsWeekRedSkull and killsMonthRedSkull",
    ),
    (
        "killsToBlackSkull",
        "use killsDayBanishment, killsWeekBanishment and killsMonthBanishment",
    ),
    (
        "timeToDecreaseFrags",
        "use unjustDaySeconds, unjustWeekSeconds and unjustMonthSeconds",
    ),
];

pub(super) fn is_known(key: &str) -> bool {
    KNOWN.iter().any(|(known, _)| *known == key)
}

/// What is wrong with the value, or `None`. Values are shown only for keys that are no secret.
fn problem(kind: Kind, value: &Value) -> Option<String> {
    let whole = |n: f64| n.is_finite() && n.fract() == 0.0;
    let wants = match (kind, value) {
        (Kind::Flag, Value::Boolean(_))
        | (Kind::Text, Value::String(_))
        | (Kind::Number, Value::Integer(_) | Value::Number(_))
        | (Kind::Table, Value::Table(_)) => return None,
        (Kind::Whole(low, high), Value::Integer(n)) => {
            return out_of_range(low, high, i128::from(*n));
        }
        (Kind::Whole(low, high), Value::Number(n)) if whole(*n) => {
            return out_of_range(low, high, *n as i128);
        }
        (Kind::Client, Value::Integer(n)) => {
            return protocol_version_from_i64(*n)
                .err()
                .map(|right| format!("is {n}: {right}"));
        }
        (Kind::Word(read), Value::String(s)) => {
            let text = s.to_string_lossy();
            return read(&text)
                .err()
                .map(|right| format!("is \"{text}\": {right}"));
        }
        (Kind::Flag, _) => "true or false, without quotes",
        (Kind::Text | Kind::Word(_), _) => "text in quotes",
        (Kind::Whole(..) | Kind::Client, _) => "a whole number, without quotes",
        (Kind::Number, _) => "a number, without quotes",
        (Kind::Table, _) => "a table, { ... }",
    };
    let got = match value {
        Value::String(_) => "text",
        Value::Boolean(_) => "true or false",
        Value::Integer(_) | Value::Number(_) => "a number",
        other => other.type_name(),
    };
    let got = match (kind, value) {
        (Kind::Whole(..), Value::Number(n)) => n.to_string(),
        _ => got.to_string(),
    };
    Some(format!("must be {wants}, but it is {got}"))
}

fn out_of_range(low: i64, high: i64, n: i128) -> Option<String> {
    if (i128::from(low)..=i128::from(high)).contains(&n) {
        return None;
    }
    let limits = if n < i128::from(low) && high == i64::from(u32::MAX) {
        format!("{low} or more")
    } else {
        format!("from {low} to {high}")
    };
    Some(format!("is {n}: it must be {limits}"))
}

/// What to say about keys nobody knows.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct KeyNotes {
    /// Likely mistakes.
    pub(crate) warnings: Vec<String>,
    /// The rest: a script may read them.
    pub(crate) others: Vec<String>,
}

impl ConfigManager {
    /// Everything in the file with a value the server cannot use.
    pub(super) fn wrong_values(&self) -> mlua::Result<Vec<String>> {
        let globals = self.lua.globals();
        let mut out = Vec::new();
        for (key, kind) in KNOWN {
            let value: Value = globals.raw_get(*key)?;
            if !value.is_nil() {
                out.extend(problem(*kind, &value).map(|p| format!("`{key}` {p}")));
            } else if self.nothing.iter().any(|name| name == key) {
                out.push(format!(
                    "`{key}` is set to nil, or to a word Lua does not know: text needs quotes, \
                     true and false are written small. Take the line out for the default"
                ));
            }
        }
        Ok(out)
    }

    /// Notes on the keys of the file that the server does not know. Functions and what Lua itself
    /// brings do not count.
    pub(crate) fn key_notes(&self) -> mlua::Result<KeyNotes> {
        let own = mlua::Lua::new();
        let own = own.globals();
        // A misspelled key at nil leaves no global behind.
        let mut unknown: Vec<String> = self
            .nothing
            .iter()
            .filter(|key| !is_known(key) && near_miss(key).is_some())
            .cloned()
            .collect();
        for pair in self.lua.globals().pairs::<Value, Value>() {
            let (Value::String(key), value) = pair? else {
                continue;
            };
            let key = key.to_string_lossy();
            if !is_known(&key) && !value.is_function() && !own.contains_key(key.as_str())? {
                unknown.push(key);
            }
        }
        unknown.sort();
        let mut notes = KeyNotes::default();
        for key in unknown {
            if let Some((_, instead)) = DEAD.iter().find(|(dead, _)| *dead == key) {
                notes.warnings.push(format!(
                    "`{key}` does nothing: {instead}. Take the line out"
                ));
            } else if let Some(meant) = near_miss(&key) {
                notes.warnings.push(format!(
                    "`{key}` is not a key the server knows. Did you mean `{meant}`?"
                ));
            } else {
                notes.others.push(key);
            }
        }
        Ok(notes)
    }
}

/// The known key somebody most likely meant with `key`.
fn near_miss(key: &str) -> Option<&'static str> {
    let key = key.to_ascii_lowercase();
    // Short names differ by a letter or two and still mean something else.
    let allowed = match key.len() {
        0..=4 => 0,
        5..=11 => 1,
        _ => 2,
    };
    KNOWN
        .iter()
        .map(|(known, _)| (typing_mistakes(&key, &known.to_ascii_lowercase()), *known))
        .filter(|(mistakes, _)| *mistakes <= allowed)
        .min()
        .map(|(_, known)| known)
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;
