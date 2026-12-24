//! `config.lua` values the game thread reads, parsed once when the world is built.
//!
//! C++ reference: `configmanager.cpp` (`ConfigManager::getNumber` / `getBoolean`).

use tfs_rust_common::error::Result;

use crate::config::{ChatConfig, ConfigManager, ConnectionConfig, MonsterWorldConfig, PvpConfig};

/// World settings owned by [`crate::game_world::GameWorld`].
pub struct WorldSettings {
    /// How far monsters roam, from `config.lua` (`deSpawnRange`).
    pub monster_world: MonsterWorldConfig,
    /// Connection idle/timeout settings from `config.lua` (`kickIdlePlayerAfterMinutes`).
    pub connection: ConnectionConfig,
    /// Chat / yell settings from `config.lua` (`yellMinimumLevel`, `yellAlwaysAllowPremium`).
    pub chat: ChatConfig,
    /// PvP world settings from `config.lua` (`worldType`, `protectionLevel`) — PC-4.
    pub pvp: PvpConfig,
}

impl WorldSettings {
    /// Keys that are left out get their defaults.
    pub fn from_config(config: &ConfigManager) -> Result<Self> {
        Ok(Self {
            monster_world: MonsterWorldConfig::from_config(config)?,
            connection: ConnectionConfig::from_config(config)?,
            chat: ChatConfig::from_config(config)?,
            pvp: PvpConfig::from_config(config)?,
        })
    }
}
