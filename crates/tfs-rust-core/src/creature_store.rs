//! The world's creatures plus 7.72's `CreatureList` order.
//!
//! 7.72 keeps every creature in `CreatureList` (`crmain.cc:19`): `SetInCrList` appends
//! (`crmain.cc:382-385`) and `DelInCrList` swaps the last entry into the freed place
//! (`crmain.cc:387-402`). `ProcessCreatures` and `ProcessSkills` walk that list
//! (`crmain.cc:1076`, `:1131`), so the order of their side effects (deaths, timer
//! packets) depends on it. The slot map reuses freed slots, so its own order drifts
//! from the list once a creature is removed; [`CreatureStore::list_order`] keeps the list.

use std::ops::{Deref, DerefMut};

use slotmap::SlotMap;

use crate::creature::CreatureKind;
use crate::ids::CreatureId;

/// Creature slot map that also tracks 7.72 `CreatureList` order.
#[derive(Default)]
pub struct CreatureStore {
    map: SlotMap<CreatureId, CreatureKind>,
    list: Vec<CreatureId>,
}

impl CreatureStore {
    pub fn new() -> Self {
        Self {
            map: SlotMap::with_key(),
            list: Vec::new(),
        }
    }

    /// Add a creature at the end of the list (`SetInCrList`).
    pub fn insert(&mut self, kind: CreatureKind) -> CreatureId {
        let id = self.map.insert(kind);
        self.list.push(id);
        id
    }

    /// Remove a creature; the last list entry takes its place (`DelInCrList`).
    pub fn remove(&mut self, id: CreatureId) -> Option<CreatureKind> {
        let removed = self.map.remove(id);
        if removed.is_some()
            && let Some(i) = self.list.iter().position(|&c| c == id)
        {
            self.list.swap_remove(i);
        }
        removed
    }

    /// Creature ids in 7.72 `CreatureList` order.
    pub fn list_order(&self) -> &[CreatureId] {
        &self.list
    }
}

impl Deref for CreatureStore {
    type Target = SlotMap<CreatureId, CreatureKind>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl DerefMut for CreatureStore {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.map
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::minimal_player;

    #[test]
    fn remove_moves_last_into_place() {
        let mut s = CreatureStore::new();
        let a = s.insert(CreatureKind::Player(minimal_player()));
        let b = s.insert(CreatureKind::Player(minimal_player()));
        let c = s.insert(CreatureKind::Player(minimal_player()));
        s.remove(a);
        assert_eq!(s.list_order(), &[c, b]);
        let d = s.insert(CreatureKind::Player(minimal_player()));
        assert_eq!(s.list_order(), &[c, b, d]);
    }
}
