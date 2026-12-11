//! The world's creatures plus 7.72's `CreatureList` order.
//!
//! 7.72 keeps every creature in `CreatureList` (`crmain.cc:19`): `SetInCrList` appends
//! (`crmain.cc:382-385`) and `DelInCrList` swaps the last entry into the freed place
//! (`crmain.cc:387-402`). `ProcessCreatures` and `ProcessSkills` walk that list
//! (`crmain.cc:1076`, `:1131`), so the order of their side effects (deaths, timer
//! packets) depends on it. The slot map reuses freed slots, so its own order drifts
//! from the list once a creature is removed; [`CreatureStore::list_order`] keeps the list.

use std::ops::Deref;

use slotmap::SlotMap;

use crate::creature::{CreatureKind, Monster, Npc, Player};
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

    /// Mutable access to one creature. Insert and remove go through [`Self::insert`] and
    /// [`Self::remove`] so the list order stays in step; there is no mutable `Deref`.
    pub fn get_mut(&mut self, id: CreatureId) -> Option<&mut CreatureKind> {
        self.map.get_mut(id)
    }

    /// Mutable iteration in slot-map order (not `CreatureList` order).
    pub fn iter_mut(&mut self) -> slotmap::basic::IterMut<'_, CreatureId, CreatureKind> {
        self.map.iter_mut()
    }

    /// The creature as a player, or `None` if it is missing or not a player.
    pub fn player(&self, id: CreatureId) -> Option<&Player> {
        match self.map.get(id)? {
            CreatureKind::Player(p) => Some(p),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        }
    }

    /// Mutable [`Self::player`].
    pub fn player_mut(&mut self, id: CreatureId) -> Option<&mut Player> {
        match self.map.get_mut(id)? {
            CreatureKind::Player(p) => Some(p),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        }
    }

    /// The creature as a monster, or `None` if it is missing or not a monster.
    pub fn monster(&self, id: CreatureId) -> Option<&Monster> {
        match self.map.get(id)? {
            CreatureKind::Monster(m) => Some(m),
            CreatureKind::Player(_) | CreatureKind::Npc(_) => None,
        }
    }

    /// Mutable [`Self::monster`].
    pub fn monster_mut(&mut self, id: CreatureId) -> Option<&mut Monster> {
        match self.map.get_mut(id)? {
            CreatureKind::Monster(m) => Some(m),
            CreatureKind::Player(_) | CreatureKind::Npc(_) => None,
        }
    }

    /// The creature as an NPC, or `None` if it is missing or not an NPC.
    pub fn npc(&self, id: CreatureId) -> Option<&Npc> {
        match self.map.get(id)? {
            CreatureKind::Npc(n) => Some(n),
            CreatureKind::Player(_) | CreatureKind::Monster(_) => None,
        }
    }

    /// Mutable [`Self::npc`].
    pub fn npc_mut(&mut self, id: CreatureId) -> Option<&mut Npc> {
        match self.map.get_mut(id)? {
            CreatureKind::Npc(n) => Some(n),
            CreatureKind::Player(_) | CreatureKind::Monster(_) => None,
        }
    }
}

impl Deref for CreatureStore {
    type Target = SlotMap<CreatureId, CreatureKind>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::minimal_player;

    #[test]
    fn typed_accessors_match_only_their_kind() {
        let mut s = CreatureStore::new();
        let p = s.insert(CreatureKind::Player(minimal_player()));
        assert!(s.player(p).is_some());
        assert!(s.player_mut(p).is_some());
        assert!(s.monster(p).is_none());
        assert!(s.monster_mut(p).is_none());
        assert!(s.npc(p).is_none());
        assert!(s.npc_mut(p).is_none());
        s.remove(p);
        assert!(s.player(p).is_none());
        assert!(s.get_mut(p).is_none());
    }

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
