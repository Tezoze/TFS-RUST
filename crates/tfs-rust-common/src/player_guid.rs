//! A character's permanent id.

use std::fmt;

/// The id of a player character, as stored in the `players` table.
///
/// It stays the same across logins. It is a different thing from the id a creature has on
/// the wire and from an account id, although all three are 32-bit numbers; this type keeps
/// them from being passed for one another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct PlayerGuid(u32);

impl PlayerGuid {
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    /// The raw number, for the database, the wire and scripts.
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for PlayerGuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl From<u32> for PlayerGuid {
    fn from(raw: u32) -> Self {
        Self(raw)
    }
}

impl From<PlayerGuid> for u32 {
    fn from(guid: PlayerGuid) -> Self {
        guid.0
    }
}
