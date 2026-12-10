//! Rent decision — 772 `CollectRent` (`houses.cc` ~1239).
//!
//! Monthly cycle (`PaidUntil += 30d`), 7-day grace with one warning letter,
//! payment from depot cash. TFS `Houses::payHouses` uses bank + 7 warnings;
//! corpus wins.

/// Seconds in the 772 house month (`houses.cc` `30 * 24 * 60 * 60`).
pub const HOUSE_MONTH_SECS: u32 = 30 * 24 * 60 * 60;
/// Default grace after `paid_until` (`houses.cc` `7 * 24 * 60 * 60`).
pub const HOUSE_GRACE_SECS: u32 = 7 * 24 * 60 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RentAction {
    Skip,
    Paid { new_paid_until: u32 },
    Warn { days_left: u32 },
    Evict,
}

/// Decide the rent action for one owned house.
///
/// 7.72 `CollectRents` (`houses.c:1050-1090`) writes a warning letter on every run
/// while `TimeStamp < Deadline`, so each daily start inside the grace week sends one.
/// `warnings` (letters sent so far) does not gate it.
pub fn decide_rent(
    now: u32,
    paid_until: u32,
    _warnings: u32,
    rent: u32,
    depot_cash: u64,
    grace_secs: u32,
) -> RentAction {
    if rent == 0 || paid_until > now {
        return RentAction::Skip;
    }
    if depot_cash >= u64::from(rent) {
        return RentAction::Paid {
            new_paid_until: paid_until.saturating_add(HOUSE_MONTH_SECS),
        };
    }
    let deadline = paid_until.saturating_add(grace_secs);
    if now < deadline {
        let days_left = 1 + deadline.saturating_sub(now).saturating_sub(3600) / 86_400;
        RentAction::Warn { days_left }
    } else {
        RentAction::Evict
    }
}

/// The 7.72 rent warning letter (`houses.c:1069-1076`).
pub fn rent_warning_letter(rent: u32, house_name: &str, days: u32) -> String {
    let plural = if days == 1 { "" } else { "s" };
    format!(
        "Warning!\n\nThe monthly rent of {rent} gold\nfor your house \"{house_name}\"\nis payable. Have it available\nwithin {days} day{plural}, or you will\nlose this house."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_when_not_due() {
        assert_eq!(
            decide_rent(100, 200, 0, 50, 0, HOUSE_GRACE_SECS),
            RentAction::Skip
        );
    }

    #[test]
    fn skip_unowned_rent_zero() {
        assert_eq!(
            decide_rent(100, 0, 0, 0, 0, HOUSE_GRACE_SECS),
            RentAction::Skip
        );
    }

    #[test]
    fn pays_when_due_and_funded() {
        assert_eq!(
            decide_rent(100, 50, 0, 10, 10, HOUSE_GRACE_SECS),
            RentAction::Paid {
                new_paid_until: 50 + HOUSE_MONTH_SECS
            }
        );
    }

    #[test]
    fn warns_on_every_run_inside_grace() {
        let paid = 1_000_000;
        // Due a day ago: 6 days and 23 hours to the deadline, the letter says 7 days.
        let now = paid + 86_400;
        for warnings in [0, 1, 5] {
            assert_eq!(
                decide_rent(now, paid, warnings, 50, 0, HOUSE_GRACE_SECS),
                RentAction::Warn { days_left: 6 }
            );
        }
        assert_eq!(
            decide_rent(paid, paid, 0, 50, 0, HOUSE_GRACE_SECS),
            RentAction::Warn { days_left: 7 }
        );
    }

    #[test]
    fn warning_letter_is_the_772_text() {
        assert_eq!(
            rent_warning_letter(1000, "Beach Home", 1),
            "Warning!\n\nThe monthly rent of 1000 gold\nfor your house \"Beach Home\"\nis payable. Have it available\nwithin 1 day, or you will\nlose this house."
        );
        assert!(rent_warning_letter(10, "X", 3).contains("within 3 days, or"));
    }

    #[test]
    fn evicts_after_grace() {
        let paid = 10;
        let now = paid + HOUSE_GRACE_SECS;
        assert_eq!(
            decide_rent(now, paid, 1, 50, 0, HOUSE_GRACE_SECS),
            RentAction::Evict
        );
    }
}
