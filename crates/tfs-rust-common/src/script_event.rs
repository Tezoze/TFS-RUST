//! Script events the server fires: their ids, arguments and answers. The game (`tfs-rust-core`)
//! names an event and its arguments here; the Lua side turns them into script values.

use crate::Position;

/// `EventCallback` kinds the server calls. The numbers are those of
/// `data/scripts/lib/event_callbacks.lua`; kinds of that file missing here never run, and the
/// server warns when a script registers one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum CallbackKind {
    ChangeOutfit = 1,
    Hear = 4,
    PartyJoin = 5,
    PartyLeave = 6,
    PartyDisband = 7,
    ShareExperience = 8,
    Look = 9,
    LookInTrade = 11,
    TradeRequest = 12,
    TradeAccept = 13,
    TradeCompleted = 14,
    MoveItem = 16,
    ItemMoved = 17,
    MoveCreature = 18,
    ReportBug = 19,
    Turn = 20,
    GainExperience = 21,
    LoseExperience = 22,
    GainSkillTries = 23,
    DropLoot = 24,
    Spawn = 25,
}

impl CallbackKind {
    pub const ALL: &'static [Self] = &[
        Self::ChangeOutfit,
        Self::Hear,
        Self::PartyJoin,
        Self::PartyLeave,
        Self::PartyDisband,
        Self::ShareExperience,
        Self::Look,
        Self::LookInTrade,
        Self::TradeRequest,
        Self::TradeAccept,
        Self::TradeCompleted,
        Self::MoveItem,
        Self::ItemMoved,
        Self::MoveCreature,
        Self::ReportBug,
        Self::Turn,
        Self::GainExperience,
        Self::LoseExperience,
        Self::GainSkillTries,
        Self::DropLoot,
        Self::Spawn,
    ];

    pub fn id(self) -> i32 {
        self as i32
    }

    /// The argument (counted from 0) that the answer of one callback replaces for the next.
    pub fn chained_arg(self) -> Option<usize> {
        match self {
            Self::Look | Self::LookInTrade => Some(4),
            Self::GainExperience | Self::GainSkillTries => Some(2),
            Self::LoseExperience | Self::ShareExperience => Some(1),
            _ => None,
        }
    }
}

/// `CreatureEvent` kinds that go through [`EventArg`]s. Login, logout, death and kill have
/// calls of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CreatureHook {
    /// Every registered script runs, for every player.
    Advance,
    Think,
    PrepareDeath,
    TextEdit,
    HealthChange,
    ExtendedOpcode,
    /// The answer to a `ModalWindow`.
    ModalWindow,
}

/// One argument of a script event. Creatures and items are script ids.
#[derive(Debug, Clone, PartialEq)]
pub enum EventArg {
    Nil,
    Bool(bool),
    Number(f64),
    Text(String),
    Bytes(Vec<u8>),
    Creature(u64),
    /// A `Container` when the item is one.
    Item(u64),
    Party(u32),
    Position(Position),
    Tile(Position),
    /// `lookType` and the other fields of an outfit table.
    Outfit(Vec<(&'static str, i32)>),
}

impl EventArg {
    pub fn int(n: impl Into<i64>) -> Self {
        Self::Number(n.into() as f64)
    }
}

/// What a script event answered.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum EventReply {
    /// No script ran, it returned nothing, or it failed (the error is in the log).
    #[default]
    None,
    Bool(bool),
    Number(f64),
    Text(String),
}

impl EventReply {
    /// Only an explicit `false` refuses. A script that forgets its `return`, or fails, must not
    /// stop trades or turns for everybody.
    pub fn refuses(&self) -> bool {
        *self == Self::Bool(false)
    }

    /// The amount the script decided on, or `before` when it did not answer with a number.
    pub fn amount_or(&self, before: u64) -> u64 {
        match self {
            Self::Number(n) if !n.is_nan() => n.max(0.0) as u64,
            _ => before,
        }
    }
}

/// Damage or healing on its way to a creature, as `onHealthChange` sees it: the `COMBAT_*` type
/// and an amount, below 0 for damage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptDamage {
    pub primary: (i32, i32),
    pub secondary: (i32, i32),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_false_refuses() {
        assert!(EventReply::Bool(false).refuses());
        assert!(!EventReply::Bool(true).refuses());
        assert!(!EventReply::None.refuses());
        assert!(!EventReply::Number(0.0).refuses());
    }

    #[test]
    fn an_amount_is_a_number_of_zero_or_more() {
        assert_eq!(EventReply::Number(12.9).amount_or(5), 12);
        assert_eq!(EventReply::Number(-3.0).amount_or(5), 0);
        assert_eq!(EventReply::Number(f64::NAN).amount_or(5), 5);
        assert_eq!(EventReply::None.amount_or(5), 5);
        assert_eq!(EventReply::Bool(false).amount_or(5), 5);
    }
}
