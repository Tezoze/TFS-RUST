//! Spacing between a client's packets of one kind, for the dashboard's bot signals.
//!
//! A person's clicks and spell casts are irregular; a macro's are evenly spaced. The game
//! thread only keeps a running count, sum and sum of squares of the gaps (a few integer
//! operations per item-use or talk packet); the dashboard works out mean and spread.
//! Nothing here judges or punishes anyone.

use std::time::{Duration, Instant};

use tfs_rust_db::analytics::GapSummary;

/// A longer pause than this is a break, not a rhythm, and is not counted as a gap.
pub(crate) const MAX_GAP: Duration = Duration::from_secs(600);

/// Running gap statistics for one kind of packet from one client.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct GapStats {
    last: Option<Instant>,
    summary: GapSummary,
}

impl GapStats {
    /// Note a packet seen at `now`.
    pub(crate) fn note(&mut self, now: Instant) {
        if let Some(last) = self.last {
            let gap = now.saturating_duration_since(last);
            if gap <= MAX_GAP {
                let ms = u64::try_from(gap.as_millis()).unwrap_or(u64::MAX);
                let ms32 = u32::try_from(ms).unwrap_or(u32::MAX);
                let s = &mut self.summary;
                s.min_ms = if s.count == 0 {
                    ms32
                } else {
                    s.min_ms.min(ms32)
                };
                s.count = s.count.saturating_add(1);
                s.sum_ms = s.sum_ms.saturating_add(ms);
                s.sumsq_ms = s.sumsq_ms.saturating_add(ms.saturating_mul(ms));
            }
        }
        self.last = Some(now);
    }

    /// The gaps since the last call. The time of the last packet is kept, so a gap that
    /// spans two minutes is still counted.
    pub(crate) fn take(&mut self) -> GapSummary {
        std::mem::take(&mut self.summary)
    }

    /// Whether the last packet is too old for the next one to form a gap.
    pub(crate) fn is_stale(&self, now: Instant) -> bool {
        self.last
            .is_none_or(|last| now.saturating_duration_since(last) > MAX_GAP)
    }
}

/// Item-use and talk timing of one character.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ActionTiming {
    pub(crate) use_: GapStats,
    pub(crate) talk: GapStats,
}

impl ActionTiming {
    pub(crate) fn is_stale(&self, now: Instant) -> bool {
        self.use_.is_stale(now) && self.talk.is_stale(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_are_counted_summed_and_squared_and_the_first_packet_has_none() {
        let t0 = Instant::now();
        let mut stats = GapStats::default();
        stats.note(t0);
        assert_eq!(stats.take(), GapSummary::default());
        stats.note(t0 + Duration::from_millis(2_000));
        stats.note(t0 + Duration::from_millis(2_500));
        assert_eq!(
            stats.take(),
            GapSummary {
                count: 2,
                sum_ms: 2_500,
                sumsq_ms: 2_000 * 2_000 + 500 * 500,
                min_ms: 500,
            }
        );
    }

    #[test]
    fn a_gap_across_a_flush_is_still_counted() {
        let t0 = Instant::now();
        let mut stats = GapStats::default();
        stats.note(t0);
        let _ = stats.take();
        stats.note(t0 + Duration::from_secs(90));
        assert_eq!(stats.take().count, 1);
    }

    #[test]
    fn a_long_break_is_not_a_gap_and_makes_the_entry_stale() {
        let t0 = Instant::now();
        let mut stats = GapStats::default();
        stats.note(t0);
        let later = t0 + MAX_GAP + Duration::from_secs(1);
        assert!(stats.is_stale(later));
        assert!(!stats.is_stale(t0 + Duration::from_secs(5)));
        stats.note(later);
        assert_eq!(stats.take().count, 0);
    }
}
