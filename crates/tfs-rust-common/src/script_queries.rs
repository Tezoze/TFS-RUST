//! Argument and result types of the creature, player and world reads scripts make
//! through [`ScriptContext`](crate::ScriptContext).

use crate::Position;
use crate::script_context::ScriptCreatureId;

/// One attacker of `creature:getDamageMap()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptDamageEntry {
    /// May be offline or dead by now.
    pub attacker: ScriptCreatureId,
    pub total: u64,
    /// Milliseconds since this attacker's last hit, in whole game rounds.
    pub age_ms: u64,
}

/// The box `Game.getSpectators` looks in: squares left, right, up and down of the centre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptSpectatorQuery {
    pub center: Position,
    pub multifloor: bool,
    pub only_players: bool,
    pub min_x: u16,
    pub max_x: u16,
    pub min_y: u16,
    pub max_y: u16,
}

/// A number of a player that needs no argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptPlayerStat {
    /// Equipment included.
    MaxMana,
    ManaSpent,
    MaxSoul,
    /// 1 offensive, 2 balanced, 3 defensive.
    FightMode,
    /// 1 when the player chases the target.
    ChaseMode,
    /// 1 when the player cannot attack unmarked players.
    SecureMode,
}

/// How many creatures of each kind are in the world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScriptCreatureCounts {
    pub players: usize,
    pub monsters: usize,
    pub npcs: usize,
}
