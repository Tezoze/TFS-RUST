//! The id of a kind of item.

use std::fmt;

/// The server id of an item type: the key of the item database and the `itemtype` a saved
/// item carries.
///
/// It is not the id the client draws (the sprite or client id), although both are 16-bit
/// numbers. Keeping the server id in its own type stops one being passed for the other, or
/// for a count, an action id or a map coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct ItemTypeId(pub u16);

impl ItemTypeId {
    /// The raw number, for the database, the item files and scripts.
    pub const fn get(self) -> u16 {
        self.0
    }

    /// The item type `n` ids above this one (an open door is its closed type plus one).
    #[must_use]
    pub const fn saturating_add(self, n: u16) -> Self {
        Self(self.0.saturating_add(n))
    }

    /// The item type `n` ids below this one.
    #[must_use]
    pub const fn saturating_sub(self, n: u16) -> Self {
        Self(self.0.saturating_sub(n))
    }
}

impl fmt::Display for ItemTypeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl From<u16> for ItemTypeId {
    fn from(raw: u16) -> Self {
        Self(raw)
    }
}

impl From<ItemTypeId> for u16 {
    fn from(id: ItemTypeId) -> Self {
        id.0
    }
}

impl From<ItemTypeId> for u32 {
    fn from(id: ItemTypeId) -> Self {
        Self::from(id.0)
    }
}
