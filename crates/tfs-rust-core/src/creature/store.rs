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

fn insert_sorted(ids: &mut Vec<CreatureId>, id: CreatureId) {
    let at = ids.partition_point(|&n| slot_index(n) < slot_index(id));
    ids.insert(at, id);
}

fn remove_sorted(ids: &mut Vec<CreatureId>, id: CreatureId) {
    if let Ok(i) = ids.binary_search_by_key(&slot_index(id), |&n| slot_index(n)) {
        ids.remove(i);
    }
}

/// Creature slot map that also tracks 7.72 `CreatureList` order.
#[derive(Default)]
pub struct CreatureStore {
    map: SlotMap<CreatureId, CreatureKind>,
    list: Vec<CreatureId>,
    /// NPC ids in slot-map order, so the once-a-second NPC passes need not walk every
    /// monster to find them.
    npcs: Vec<CreatureId>,
    /// Player ids in slot-map order, for passes that concern players only.
    players: Vec<CreatureId>,
    /// Player ids in 7.72 `PlayerList` order.
    player_list: Vec<CreatureId>,
}

/// Slot index of an id: the order the slot map itself iterates in.
fn slot_index(id: CreatureId) -> u32 {
    use slotmap::Key;
    id.data().as_ffi() as u32
}

impl CreatureStore {
    pub fn new() -> Self {
        Self {
            map: SlotMap::with_key(),
            list: Vec::new(),
            npcs: Vec::new(),
            players: Vec::new(),
            player_list: Vec::new(),
        }
    }

    /// Add a creature at the end of the list (`SetInCrList`).
    pub fn insert(&mut self, kind: CreatureKind) -> CreatureId {
        let (is_npc, is_player) = (
            matches!(kind, CreatureKind::Npc(_)),
            matches!(kind, CreatureKind::Player(_)),
        );
        let id = self.map.insert(kind);
        self.list.push(id);
        if is_npc {
            insert_sorted(&mut self.npcs, id);
        } else if is_player {
            insert_sorted(&mut self.players, id);
            self.player_list.push(id);
        }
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
        match removed {
            Some(CreatureKind::Npc(_)) => remove_sorted(&mut self.npcs, id),
            Some(CreatureKind::Player(_)) => {
                remove_sorted(&mut self.players, id);
                if let Some(i) = self.player_list.iter().position(|&c| c == id) {
                    self.player_list.swap_remove(i);
                }
            }
            _ => {}
        }
        removed
    }

    /// Creature ids in 7.72 `CreatureList` order.
    pub fn list_order(&self) -> &[CreatureId] {
        &self.list
    }

    /// Player ids in 7.72 `PlayerList` order (`crplayer.c`): `SetInList` appends and
    /// `DelInList` moves the last player into the freed place.
    pub fn player_list_order(&self) -> &[CreatureId] {
        &self.player_list
    }

    /// NPC ids in the order [`Self::iter`] would meet them.
    pub fn npc_ids(&self) -> &[CreatureId] {
        &self.npcs
    }

    /// Player ids in the order [`Self::iter`] would meet them.
    pub fn player_ids(&self) -> &[CreatureId] {
        &self.players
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

#[cfg(test)]
mod npc_list_tests {
    use crate::creature::CreatureKind;
    use crate::test_world::support;
    use tfs_rust_common::Position;

    /// The NPC and player lists hold exactly those creatures, in the slot map's own order, through inserts,
    /// removals and reused slots.
    #[test]
    fn npc_and_player_ids_follow_the_slot_map() {
        let mut world = support::minimal_world();
        let pos = Position::new(100, 100, 7);
        let mut ids = Vec::new();
        for i in 0..12 {
            if i % 3 == 0 {
                ids.push(support::insert_monster(&mut world, "Rat", pos, 200));
            } else {
                ids.push(support::insert_npc(
                    &mut world,
                    &format!("Npc{i}"),
                    pos,
                    200,
                ));
            }
        }
        for &id in &[ids[1], ids[4], ids[3], ids[8]] {
            world.remove_creature(id);
        }
        for i in 0..3 {
            support::insert_npc(&mut world, &format!("Late{i}"), pos, 200);
        }
        let expected: Vec<_> = world
            .creatures
            .iter()
            .filter(|(_, k)| matches!(k, CreatureKind::Npc(_)))
            .map(|(id, _)| id)
            .collect();
        assert_eq!(world.creatures.npc_ids(), expected.as_slice());
        let gone = support::insert_player(&mut world, support::test_player("Gone", pos));
        support::insert_player(&mut world, support::test_player("Stays", pos));
        world.creatures.remove(gone);
        support::insert_player(&mut world, support::test_player("Late", pos));
        let players: Vec<_> = world
            .creatures
            .iter()
            .filter(|(_, k)| matches!(k, CreatureKind::Player(_)))
            .map(|(id, _)| id)
            .collect();
        assert_eq!(world.creatures.player_ids(), players.as_slice());
        assert_eq!(players.len(), 2);
        assert!(expected.len() >= 6);
    }
}
