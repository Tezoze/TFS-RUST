//! `config.lua` values the game thread reads, parsed once when the world is built.
//!
//! C++ reference: `configmanager.cpp` (`ConfigManager::getNumber` / `getBoolean`).

/// World settings owned by [`crate::game_world::GameWorld`].
pub struct WorldSettings {
    /// Monster despawn / walk-back radii from `config.lua` (`configmanager.cpp`).
    pub monster_world: crate::config::MonsterWorldConfig,
    /// Connection idle/timeout settings from `config.lua` (`kickIdlePlayerAfterMinutes`).
    pub connection: crate::config::ConnectionConfig,
    /// Chat / yell settings from `config.lua` (`yellMinimumLevel`, `yellAlwaysAllowPremium`).
    pub chat: crate::config::ChatConfig,
    /// PvP world settings from `config.lua` (`worldType`, `protectionLevel`) — PC-4.
    pub pvp: crate::config::PvpConfig,
    /// Cached `config.lua` `itemsDecayInsideDepots` — DEC-4.
    pub(crate) items_decay_inside_depots: bool,
}
