//! Per-connection known-creature slots — decompile `TConnection::KnownCreatureTable`.
//!
//! - 772: `connections.hh` `KnownCreatureTable[150]`; `connections.cc` `KnownCreature` /
//!   `NewKnownCreature`.
//! - 1098 domain: repo-root TFS `protocolgame.cpp` (`size() > 1300`).

use crate::creature_encode::AddCreatureWire;

/// One `TKnownCreature` entry: the creature id and its `KNOWNCREATURESTATE`: free (not
/// `used`), outdated, or up to date.
///
/// A freed slot keeps its old id (`crmain.cc:308-315` sets only `State`), so the next
/// `NewKnownCreature` that takes it tells the client to drop that id (`connections.cc:411-418`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct KnownSlot {
    id: u32,
    used: bool,
    outdated: bool,
}

/// 150-slot (772) / 1300-slot (1098) table. A slot is free until it is used.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownCreatureTable {
    slots: Vec<KnownSlot>,
}

impl KnownCreatureTable {
    pub fn with_limit(limit: usize) -> Self {
        Self {
            slots: vec![KnownSlot::default(); limit],
        }
    }

    fn ensure_len(&mut self, limit: usize) {
        if self.slots.len() < limit {
            self.slots.resize(limit, KnownSlot::default());
        }
    }

    /// `KnownCreature(id) != KNOWNCREATURE_FREE`: the first slot holding `id` is in use.
    pub fn contains(&self, id: u32) -> bool {
        id != 0
            && self
                .slots
                .iter()
                .find(|s| s.id == id)
                .is_some_and(|s| s.used)
    }

    pub fn occupied_len(&self) -> usize {
        self.slots.iter().filter(|s| s.used).count()
    }

    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.slots.iter().filter(|s| s.used).map(|s| s.id)
    }

    /// Free the used slots that fail `keep`, keeping their ids (`KNOWNCREATURE_FREE`).
    pub fn retain(&mut self, mut keep: impl FnMut(u32) -> bool) {
        for slot in &mut self.slots {
            if slot.used && !keep(slot.id) {
                slot.used = false;
            }
        }
    }

    /// `TCreature::~TCreature` (`crmain.cc:308-315`): every slot that knows `id` turns free.
    pub fn mark_free(&mut self, id: u32) {
        for slot in &mut self.slots {
            if slot.used && slot.id == id {
                slot.used = false;
            }
        }
    }

    /// `AnnounceChangedCreature` for a creature this client knows but does not see: the state
    /// turns `KNOWNCREATURE_OUTDATED` (`operate.c`).
    pub fn mark_outdated(&mut self, id: u32) {
        if let Some(slot) = self.slots.iter_mut().find(|s| s.id == id && s.used) {
            slot.outdated = true;
        }
    }

    /// `KnownCreature(id, true)`: whether `id` was outdated; it is up to date from here on
    /// (`connections.c`).
    fn take_outdated(&mut self, id: u32) -> bool {
        self.slots
            .iter_mut()
            .find(|s| s.id == id && s.used)
            .is_some_and(|s| std::mem::take(&mut s.outdated))
    }

    /// Occupy the first free slot, growing if every slot is filled. Tests / empty-table seeds.
    pub fn insert(&mut self, id: u32) -> bool {
        if id == 0 || self.contains(id) {
            return false;
        }
        if let Some(slot) = self.slots.iter_mut().find(|s| !s.used) {
            *slot = KnownSlot {
                id,
                used: true,
                outdated: false,
            };
            return true;
        }
        self.slots.push(KnownSlot {
            id,
            used: true,
            outdated: false,
        });
        true
    }
}

/// `TConnection::KnownCreature` then `NewKnownCreature` (`connections.cc:380-454`).
///
/// Returns `(known, remove_id)`. `NewKnownCreature` takes, in order: the slot that already
/// holds `id` (even a free one, which answers `id` itself), the first free slot (answering
/// the id it last held), then the first slot whose creature is gone or out of view.
/// A full table of visible creatures is not mutated (`KnownCreatureTable ausgelastet`).
pub fn check_creature_known<F: FnMut(u32) -> bool>(
    id: u32,
    known: &mut KnownCreatureTable,
    can_see_creature: &mut F,
    limit: usize,
) -> (bool, u32) {
    if id == 0 {
        return (false, 0);
    }
    known.ensure_len(limit);
    let n = known.slots.len().min(limit);
    let slots = &mut known.slots[..n];

    if let Some(slot) = slots.iter_mut().find(|s| s.id == id) {
        if slot.used {
            return (true, 0);
        }
        slot.used = true;
        slot.outdated = false;
        return (false, id);
    }

    if let Some(slot) = slots.iter_mut().find(|s| !s.used) {
        let old = slot.id;
        *slot = KnownSlot {
            id,
            used: true,
            outdated: false,
        };
        return (false, old);
    }

    for slot in slots.iter_mut() {
        let old = slot.id;
        if !can_see_creature(old) {
            *slot = KnownSlot {
                id,
                used: true,
                outdated: false,
            };
            return (false, old);
        }
    }

    (false, 0)
}

impl AddCreatureWire {
    /// `SendMapObject` for a creature (`sending.c`): looks it up in the client's table and
    /// picks the full, the changed or the short form.
    pub fn check_known<F: FnMut(u32) -> bool>(
        &mut self,
        known: &mut KnownCreatureTable,
        can_see_creature: &mut F,
        limit: usize,
    ) {
        let (already, remove) = check_creature_known(self.id, known, can_see_creature, limit);
        self.known = already;
        self.remove_known = remove;
        self.uptodate = already && !known.take_outdated(self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freed_slot_of_returning_creature_removes_itself() {
        let mut known = KnownCreatureTable::with_limit(150);
        known.insert(5);
        known.insert(6);
        known.mark_free(5);
        assert!(!known.contains(5));
        let mut see = |_| true;
        let (known_flag, remove) = check_creature_known(5, &mut known, &mut see, 150);
        assert!(!known_flag);
        assert_eq!(remove, 5);
        assert!(known.contains(5));
    }

    #[test]
    fn a_creature_changed_out_of_sight_is_sent_in_the_changed_form_once() {
        let mut known = KnownCreatureTable::with_limit(150);
        known.insert(5);
        known.mark_outdated(5);
        let mut wire = AddCreatureWire {
            id: 5,
            ..AddCreatureWire::default()
        };
        wire.check_known(&mut known, &mut |_| true, 150);
        assert!(wire.known && !wire.uptodate, "0x62");
        wire.check_known(&mut known, &mut |_| true, 150);
        assert!(wire.known && wire.uptodate, "0x63");
    }

    #[test]
    fn under_limit_no_remove() {
        let mut known = KnownCreatureTable::default();
        let mut see_calls = 0u32;
        let mut see = |_| {
            see_calls += 1;
            true
        };
        let (known_flag, remove) = check_creature_known(1, &mut known, &mut see, 150);
        assert!(!known_flag);
        assert_eq!(remove, 0);
        assert_eq!(known.occupied_len(), 1);
        assert_eq!(see_calls, 0);
        assert!(known.contains(1));
    }

    #[test]
    fn already_known_returns_known() {
        let mut known = KnownCreatureTable::default();
        known.insert(42);
        let mut see_calls = 0u32;
        let mut see = |_| {
            see_calls += 1;
            true
        };
        let (known_flag, remove) = check_creature_known(42, &mut known, &mut see, 150);
        assert!(known_flag);
        assert_eq!(remove, 0);
        assert_eq!(known.occupied_len(), 1);
        assert_eq!(see_calls, 0);
    }

    #[test]
    fn over_limit_evicts_first_unseen() {
        let mut known = KnownCreatureTable::with_limit(150);
        known.insert(10);
        known.insert(7);
        for id in 11..=158 {
            known.insert(id);
        }
        assert_eq!(known.occupied_len(), 150);
        let mut see_calls = 0u32;
        let mut see = |id: u32| {
            see_calls += 1;
            id != 7
        };
        let (known_flag, remove) = check_creature_known(999, &mut known, &mut see, 150);
        assert!(!known_flag);
        assert_eq!(remove, 7);
        assert_eq!(see_calls, 2);
        assert_eq!(known.occupied_len(), 150);
        assert!(known.contains(999));
        assert!(!known.contains(7));
        assert!(known.contains(10));
    }

    #[test]
    fn full_visible_table_does_not_insert() {
        let mut known = KnownCreatureTable::with_limit(150);
        for id in 1..=150 {
            known.insert(id);
        }
        let mut see_calls = 0u32;
        let mut see = |_| {
            see_calls += 1;
            true
        };
        let (known_flag, remove) = check_creature_known(999, &mut known, &mut see, 150);
        assert!(!known_flag);
        assert_eq!(remove, 0);
        assert_eq!(see_calls, 150);
        assert_eq!(known.occupied_len(), 150);
        assert!(!known.contains(999));
        assert!(known.contains(1));
    }

    #[test]
    fn retain_frees_slot_next_insert_removes_old_id() {
        let mut known = KnownCreatureTable::with_limit(150);
        known.insert(1);
        known.insert(2);
        known.retain(|id| id == 2);
        let mut see_calls = 0u32;
        let mut see = |_| {
            see_calls += 1;
            true
        };
        let (known_flag, remove) = check_creature_known(3, &mut known, &mut see, 150);
        assert!(!known_flag);
        assert_eq!(remove, 1, "the freed slot still names creature 1");
        assert_eq!(see_calls, 0);
        assert!(known.contains(2));
        assert!(known.contains(3));
        assert!(!known.contains(1));
    }
}
