//! Rules that turn recorded signals into a ranked list of accounts to look at.
//!
//! Nothing here acts on an account. A score is a reading order for a person, and every
//! signal carries the numbers it was built from so that person can judge it.

use std::collections::BTreeMap;

/// Packets in one minute at or above this are flagged.
pub const PACKET_PEAK_MIN: i64 = 600;
/// Cancel messages per active minute at or above this are flagged...
pub const REFUSALS_PER_MINUTE_MIN: i64 = 20;
/// ...once the character has at least this many active minutes in the range.
pub const REFUSALS_MIN_MINUTES: i64 = 30;
/// Active hours per day (averaged over the range) at or above this are flagged.
pub const ACTIVE_HOURS_PER_DAY_MIN: i64 = 18;
/// One session at or above this many seconds is flagged.
pub const LONG_SESSION_SECS: i64 = 16 * 3_600;
/// Gold handed one way between two accounts at or above this is flagged...
pub const ONE_WAY_GOLD_MIN: i64 = 100_000;
/// ...when the gold that came back is at most this share of it, in percent.
pub const ONE_WAY_BACK_PERCENT_MAX: i64 = 10;
/// A login from an address with at least this many failed tries on that account in the
/// 24 hours before it is flagged.
pub const FAILURES_BEFORE_LOGIN_MIN: i64 = 10;

/// Gaps whose spread is at most this share of their mean count as evenly spaced, in percent.
pub const EVEN_SPREAD_PERCENT_MAX: f64 = 5.0;
/// A minute needs at least this many item-use gaps to be judged...
pub const EVEN_USE_GAPS_PER_MINUTE_MIN: i64 = 15;
/// ...and this many evenly spaced minutes in the range are flagged.
pub const EVEN_USE_MINUTES_MIN: i64 = 10;
/// Talk gaps over the range needed before their spread is judged.
pub const EVEN_TALK_GAPS_MIN: i64 = 50;

/// Spread of a set of gaps as a percentage of their mean (the coefficient of variation),
/// from their count, sum and sum of squares. `None` without at least two gaps or with a
/// zero mean.
pub fn spread_percent(count: i64, sum: f64, sumsq: f64) -> Option<f64> {
    if count < 2 || sum <= 0.0 {
        return None;
    }
    #[expect(clippy::cast_precision_loss, reason = "gap counts are far below 2^52")]
    let n = count as f64;
    let mean = sum / n;
    let variance = (sumsq / n - mean * mean).max(0.0);
    Some(variance.sqrt() / mean * 100.0)
}

/// Whether talk gaps over a range are numerous and even enough to flag.
pub fn is_even_talk(count: i64, sum: f64, sumsq: f64) -> bool {
    count >= EVEN_TALK_GAPS_MIN
        && spread_percent(count, sum, sumsq).is_some_and(|p| p <= EVEN_SPREAD_PERCENT_MAX)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SignalKind {
    HotkeyWithoutHotkeys,
    LoginAfterFailures,
    EvenUseTiming,
    EvenTalkTiming,
    PacketRate,
    ActiveTime,
    OneWayGoldSent,
    OneWayGoldReceived,
    SameAddressTrade,
    LongSession,
    Refusals,
}

impl SignalKind {
    pub const ALL: [Self; 11] = [
        Self::HotkeyWithoutHotkeys,
        Self::LoginAfterFailures,
        Self::EvenUseTiming,
        Self::EvenTalkTiming,
        Self::PacketRate,
        Self::ActiveTime,
        Self::OneWayGoldSent,
        Self::OneWayGoldReceived,
        Self::SameAddressTrade,
        Self::LongSession,
        Self::Refusals,
    ];

    /// Points this signal adds to an account's score.
    pub fn weight(self) -> u32 {
        match self {
            Self::HotkeyWithoutHotkeys => 50,
            Self::LoginAfterFailures => 40,
            Self::EvenUseTiming | Self::EvenTalkTiming => 30,
            Self::PacketRate
            | Self::ActiveTime
            | Self::OneWayGoldSent
            | Self::OneWayGoldReceived => 20,
            Self::SameAddressTrade | Self::LongSession => 15,
            Self::Refusals => 10,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::HotkeyWithoutHotkeys => "Hotkey item use on a client without hotkeys",
            Self::LoginAfterFailures => "Login after many failed tries from the same address",
            Self::EvenUseTiming => "Item uses spaced like a machine",
            Self::EvenTalkTiming => "Spells or talk spaced like a machine",
            Self::SameAddressTrade => "Traded with an account on the same address",
            Self::PacketRate => "Very busy client",
            Self::ActiveTime => "Active almost around the clock",
            Self::LongSession => "Very long session",
            Self::OneWayGoldSent => "Gave gold one way",
            Self::OneWayGoldReceived => "Received gold one way",
            Self::Refusals => "Many refused requests",
        }
    }

    /// What the rule looks for, for the explanation under the table.
    pub fn rule(self) -> String {
        match self {
            Self::HotkeyWithoutHotkeys => {
                "A 7.72 client sent a hotkey-style item use, which that client cannot do.".into()
            }
            Self::LoginAfterFailures => format!(
                "A login from an address that had {FAILURES_BEFORE_LOGIN_MIN} or more failed tries on that account in the 24 hours before. A guessed password looks like this; so does an owner who forgot theirs."
            ),
            Self::EvenUseTiming => format!(
                "{EVEN_USE_MINUTES_MIN} or more minutes in which {EVEN_USE_GAPS_PER_MINUTE_MIN} or more item uses were spaced within {EVEN_SPREAD_PERCENT_MAX}% of each other. A hand is far less even; a held 8.0 hotkey is this even too."
            ),
            Self::EvenTalkTiming => format!(
                "{EVEN_TALK_GAPS_MIN} or more gaps between talk packets (spells are talk) in the range, spaced within {EVEN_SPREAD_PERCENT_MAX}% of each other. A rune-making macro looks like this."
            ),
            Self::SameAddressTrade => {
                "Two accounts that logged in from the same address traded with each other. Mule accounts look like this; so do two people in one household.".into()
            }
            Self::PacketRate => {
                format!("{PACKET_PEAK_MIN} or more packets in a single minute.")
            }
            Self::ActiveTime => format!(
                "Sending packets for {ACTIVE_HOURS_PER_DAY_MIN} or more hours a day on average over the range."
            ),
            Self::LongSession => format!(
                "One session of {} hours or longer.",
                LONG_SESSION_SECS / 3_600
            ),
            Self::OneWayGoldSent | Self::OneWayGoldReceived => format!(
                "{ONE_WAY_GOLD_MIN} gold or more traded from one account to another with at most {ONE_WAY_BACK_PERCENT_MAX}% coming back as gold. Selling an expensive item looks the same, so check what went the other way."
            ),
            Self::Refusals => format!(
                "{REFUSALS_PER_MINUTE_MIN} or more cancel messages per active minute over at least {REFUSALS_MIN_MINUTES} minutes."
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signal {
    pub account_id: i64,
    pub kind: SignalKind,
    /// The numbers behind it, as plain text.
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suspect {
    pub account_id: i64,
    pub score: u32,
    /// Strongest first.
    pub signals: Vec<Signal>,
}

/// Group signals by account and order accounts by score, highest first. A kind counts
/// once per account however many signals of it there are.
pub fn rank(signals: Vec<Signal>) -> Vec<Suspect> {
    let mut by_account: BTreeMap<i64, Vec<Signal>> = BTreeMap::new();
    for signal in signals {
        by_account
            .entry(signal.account_id)
            .or_default()
            .push(signal);
    }
    let mut suspects: Vec<Suspect> = by_account
        .into_iter()
        .map(|(account_id, mut signals)| {
            signals.sort_by(|a, b| {
                b.kind
                    .weight()
                    .cmp(&a.kind.weight())
                    .then(a.kind.cmp(&b.kind))
            });
            let mut score = 0;
            let mut last = None;
            for s in &signals {
                if last != Some(s.kind) {
                    score += s.kind.weight();
                    last = Some(s.kind);
                }
            }
            Suspect {
                account_id,
                score,
                signals,
            }
        })
        .collect();
    suspects.sort_by(|a, b| b.score.cmp(&a.score).then(a.account_id.cmp(&b.account_id)));
    suspects
}

/// Whether gold sent one way is lopsided enough to flag.
pub fn is_one_way(sent: i64, back: i64) -> bool {
    sent >= ONE_WAY_GOLD_MIN
        && back.saturating_mul(100) <= sent.saturating_mul(ONE_WAY_BACK_PERCENT_MAX)
}

/// Active minutes that count as "around the clock" for a range of `range_secs`.
pub fn active_minutes_threshold(range_secs: i64) -> i64 {
    ACTIVE_HOURS_PER_DAY_MIN * 60 * (range_secs / 86_400).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal(account_id: i64, kind: SignalKind) -> Signal {
        Signal {
            account_id,
            kind,
            detail: String::new(),
        }
    }

    #[test]
    fn accounts_are_ordered_by_score_and_a_kind_counts_once() {
        let ranked = rank(vec![
            signal(5, SignalKind::Refusals),
            signal(9, SignalKind::OneWayGoldSent),
            signal(9, SignalKind::OneWayGoldSent),
            signal(9, SignalKind::HotkeyWithoutHotkeys),
            signal(2, SignalKind::PacketRate),
        ]);
        let order: Vec<(i64, u32)> = ranked.iter().map(|s| (s.account_id, s.score)).collect();
        assert_eq!(order, vec![(9, 70), (2, 20), (5, 10)]);
        assert_eq!(ranked[0].signals[0].kind, SignalKind::HotkeyWithoutHotkeys);
        assert_eq!(ranked[0].signals.len(), 3);
    }

    #[test]
    fn equal_scores_keep_the_lower_account_first() {
        let ranked = rank(vec![
            signal(8, SignalKind::PacketRate),
            signal(3, SignalKind::ActiveTime),
        ]);
        assert_eq!(ranked[0].account_id, 3);
    }

    #[test]
    fn one_way_gold_needs_the_minimum_and_little_coming_back() {
        assert!(is_one_way(100_000, 0));
        assert!(is_one_way(100_000, 10_000));
        assert!(!is_one_way(100_000, 10_001));
        assert!(!is_one_way(99_999, 0));
    }

    #[test]
    fn the_active_time_bar_grows_with_the_range() {
        assert_eq!(active_minutes_threshold(86_400), 18 * 60);
        assert_eq!(active_minutes_threshold(7 * 86_400), 7 * 18 * 60);
        assert_eq!(active_minutes_threshold(3_600), 18 * 60);
    }

    #[test]
    fn spread_is_zero_for_equal_gaps_and_large_for_a_hand() {
        // Five gaps of exactly 2,000 ms.
        let even = spread_percent(5, 10_000.0, 5.0 * 2_000.0 * 2_000.0);
        assert!(even.is_some_and(|p| p < 0.001));
        // Gaps of 1,000 and 3,000 ms: mean 2,000, deviation 1,000, so 50%.
        let hand = spread_percent(2, 4_000.0, 1_000.0 * 1_000.0 + 3_000.0 * 3_000.0);
        assert!(hand.is_some_and(|p| (p - 50.0).abs() < 0.001));
        assert_eq!(spread_percent(1, 2_000.0, 4_000_000.0), None);
        assert_eq!(spread_percent(5, 0.0, 0.0), None);
    }

    #[test]
    fn even_talk_needs_enough_gaps() {
        let (sum, sumsq) = (60.0 * 20_000.0, 60.0 * 20_000.0 * 20_000.0);
        assert!(is_even_talk(60, sum, sumsq));
        assert!(!is_even_talk(
            49,
            49.0 * 20_000.0,
            49.0 * 20_000.0 * 20_000.0
        ));
        assert!(!is_even_talk(60, sum, sumsq * 1.5));
    }

    #[test]
    fn every_kind_has_a_weight_a_label_and_a_rule() {
        for kind in SignalKind::ALL {
            assert!(kind.weight() > 0);
            assert!(!kind.label().is_empty());
            assert!(!kind.rule().is_empty());
        }
    }
}
