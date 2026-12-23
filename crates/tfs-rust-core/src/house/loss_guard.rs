//! Refuse a start that would delete house items. A database started with another map, other
//! rules or without somebody's own items holds things this world has no place for. The next
//! house save writes only what is in the world, so they would be gone without a word.

use tfs_rust_db::LastWorld;

use super::HouseItemLoss;

/// Set to the number of items the message names, this accepts their loss.
pub const ACCEPT_VAR: &str = "TFS_ACCEPT_HOUSE_LOSS";

/// Longest list of houses or item types in the message.
const LISTED: usize = 12;

/// `Err` holds the message for the operator. `accepted` is the value of [`ACCEPT_VAR`]: it has
/// to be the exact number, so a value left behind does not cover a later mistake.
pub fn check(
    loss: &HouseItemLoss,
    now: &LastWorld,
    last: Option<&LastWorld>,
    accepted: Option<&str>,
) -> Result<(), String> {
    let total = loss.total();
    if total == 0 {
        return Ok(());
    }
    if accepted.and_then(|n| n.trim().parse().ok()) == Some(total) {
        tracing::warn!(total, "{ACCEPT_VAR}: the next house save drops these items");
        return Ok(());
    }
    let mut lines = vec![
        format!(
            "Saved house items that do not fit this map and these rules: {total}. The next house \
             save would delete them, so the server does not start. Nothing has been deleted."
        ),
        format!("This start: map {}, rules {}.", now.map, now.rules),
    ];
    if let Some(last) = last.filter(|last| *last != now) {
        lines.push(format!(
            "The database last ran with: map {}, rules {}.",
            last.map, last.rules
        ));
    }
    lines.push(format!("Houses: {}.", list(loss.houses.iter())));
    if !loss.items.is_empty() {
        let items = loss.items.iter().map(|(id, n)| format!("{id} ({n}x)"));
        lines.push(format!("Item types: {}.", list(items)));
    }
    if loss.unreadable_rows > 0 {
        lines.push(format!(
            "Unreadable tile_store rows, counted as one item each: {}.",
            loss.unreadable_rows
        ));
    }
    lines.push(
        "Check mapName, clientVersion, mechanicsVersion and mysqlDatabase in config.lua.".into(),
    );
    lines.push(format!(
        "To lose them on purpose: back up the database, then start once with {ACCEPT_VAR}={total}."
    ));
    Err(lines.join("\n"))
}

fn list<T: std::fmt::Display>(all: impl ExactSizeIterator<Item = T>) -> String {
    let more = all.len().saturating_sub(LISTED);
    let shown: Vec<String> = all.take(LISTED).map(|x| x.to_string()).collect();
    let shown = shown.join(", ");
    if more > 0 {
        format!("{shown} and {more} more")
    } else {
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(map: &str, rules: &str) -> LastWorld {
        LastWorld {
            map: map.into(),
            rules: rules.into(),
        }
    }

    #[test]
    fn a_start_that_loses_nothing_is_allowed_on_any_map() {
        let last = world("forgotten", "860");
        let ok = check(
            &HouseItemLoss::default(),
            &world("map750", "740"),
            Some(&last),
            None,
        );
        assert_eq!(ok, Ok(()));
    }

    #[test]
    fn a_loss_is_refused_unless_its_exact_number_is_accepted() {
        let loss = HouseItemLoss {
            items: (8000..8020).map(|id| (id, 2)).collect(),
            houses: [122, 7].into(),
            unreadable_rows: 1,
        };
        let (now, last) = (world("map750", "740"), world("forgotten", "860"));
        let message = check(&loss, &now, Some(&last), None).unwrap_err();
        for part in [
            "these rules: 41.",
            "This start: map map750, rules 740.",
            "last ran with: map forgotten, rules 860.",
            "Houses: 7, 122.",
            "8000 (2x)",
            "and 8 more",
            "TFS_ACCEPT_HOUSE_LOSS=41",
        ] {
            assert!(message.contains(part), "no {part:?} in:\n{message}");
        }
        assert_eq!(check(&loss, &now, None, Some("41")), Ok(()));
        for other in ["40", "1", "yes", ""] {
            assert!(check(&loss, &now, None, Some(other)).is_err(), "{other}");
        }
    }
}
