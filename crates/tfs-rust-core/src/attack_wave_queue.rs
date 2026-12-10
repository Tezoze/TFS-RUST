//! 7.72 `AttackWaveQueue` (`crmain.c:37`): CipSoft's `priority_queue<unsigned long,
//! TAttackWave*>` (`containr.h:600-659`), keyed on the execution round only.
//!
//! Waves due in the same round leave in the heap's structural order, so this keeps the
//! exact `insert` sift-up and `deleteMin` sift-down rather than a tie-broken `BinaryHeap`.

/// A 1-indexed array heap; `slots[0]` is unused, as in the C++ `vector(1, ..)`.
#[derive(Debug, Clone)]
pub(crate) struct AttackWaveQueue<D> {
    slots: Vec<Option<(u32, D)>>,
    entries: usize,
}

impl<D> Default for AttackWaveQueue<D> {
    fn default() -> Self {
        Self {
            slots: vec![None],
            entries: 0,
        }
    }
}

impl<D: Clone> AttackWaveQueue<D> {
    fn key(&self, i: usize) -> u32 {
        self.slots[i].as_ref().map_or(u32::MAX, |(k, _)| *k)
    }

    /// `priority_queue::insert`: append, then swap with the father while strictly smaller.
    pub(crate) fn insert(&mut self, key: u32, data: D) {
        self.entries += 1;
        if self.slots.len() <= self.entries {
            self.slots.push(None);
        }
        self.slots[self.entries] = Some((key, data));
        let mut position = self.entries;
        while position != 1 {
            let father = position / 2;
            if self.key(position) >= self.key(father) {
                break;
            }
            self.slots.swap(position, father);
            position = father;
        }
    }

    /// `priority_queue::getMin`.
    pub(crate) fn min_key(&self) -> Option<u32> {
        (self.entries > 0).then(|| self.key(1))
    }

    /// `getMin` then `deleteMin`: the root moves out, the last entry is copied over it and
    /// sifts down over `1..=Entries` (the count before it drops), smaller son first on ties.
    pub(crate) fn pop(&mut self) -> Option<(u32, D)> {
        if self.entries == 0 {
            return None;
        }
        let root = self.slots[1].clone();
        if self.entries > 1 {
            // A copy, not a swap: the sift still reads the last slot (`containr.h`).
            let last = self.slots[self.entries].clone();
            self.slots[1] = last;
            let mut position = 1;
            loop {
                if position * 2 > self.entries {
                    break;
                }
                let mut smaller_son = position * 2;
                if smaller_son < self.entries && self.key(smaller_son + 1) < self.key(smaller_son) {
                    smaller_son += 1;
                }
                if self.key(position) <= self.key(smaller_son) {
                    break;
                }
                self.slots.swap(position, smaller_son);
                position = smaller_son;
            }
        }
        self.entries -= 1;
        root
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_rounds_leave_in_heap_order() {
        let mut q = AttackWaveQueue::default();
        for (round, name) in [(5, "a"), (5, "b"), (5, "c"), (5, "d")] {
            q.insert(round, name);
        }
        let order: Vec<&str> = std::iter::from_fn(|| q.pop().map(|(_, d)| d)).collect();
        // Root first; then the last entry copied to the root stays there on equal keys.
        assert_eq!(order, ["a", "d", "c", "b"]);
    }

    #[test]
    fn earlier_rounds_leave_first() {
        let mut q = AttackWaveQueue::default();
        q.insert(9, 1);
        q.insert(3, 2);
        q.insert(6, 3);
        assert_eq!(q.min_key(), Some(3));
        let order: Vec<i32> = std::iter::from_fn(|| q.pop().map(|(_, d)| d)).collect();
        assert_eq!(order, [2, 3, 1]);
    }
}
