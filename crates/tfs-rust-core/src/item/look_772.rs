//! 7.72 pieces of the look text (`operate.c` `Look`, `info.c` `GetName`, `strings.c`
//! `Plural` and `IsCountable`) and the key number a key carries.

use tfs_rust_common::remere_attr;

use super::Item;
use super::attributes::CustomAttrValue;

/// `IsCountable` (`strings.c`): a name with the article "a" or "an".
pub fn is_countable(name: &str) -> bool {
    !name.starts_with("some ") && (name.starts_with("a ") || name.starts_with("an "))
}

/// `Plural(name, count)` (`strings.c:233`). `name` carries its article, as the 7.72 object
/// names do. A name without "a" or "an" ("ham", "some mushrooms") is returned as it is
/// for any count; a countable one loses its article, takes the plural form and, for a
/// count above 0, the count in front.
pub fn plural(name: &str, count: i32) -> String {
    if count == 1 || !is_countable(name) {
        return name.to_string();
    }
    let bare = if name.as_bytes().get(1) == Some(&b'n') {
        &name[3..]
    } else {
        &name[2..]
    };
    if count < 0 {
        return bare.to_string();
    }
    let (stem, tail) = match bare.find(" of ") {
        Some(at) => bare.split_at(at),
        None => (bare, ""),
    };
    let lower = stem.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let last = bytes.last().copied().unwrap_or(0);
    let prev = if bytes.len() >= 2 {
        bytes[bytes.len() - 2]
    } else {
        0
    };
    let plural = match stem {
        "knife" => "knives".to_string(),
        "throwing knife" => "throwing knives".to_string(),
        "orc spearman" => "orc spearmen".to_string(),
        "deer" | "dead deer" | "sheep" | "black sheep" | "fish" => stem.to_string(),
        _ if stem.len() <= 1 => stem.to_string(),
        _ if last == b's' || last == b'x' || (last == b'h' && (prev == b's' || prev == b'c')) => {
            format!("{stem}es")
        }
        _ if last == b'y' && !matches!(prev, b'a' | b'e' | b'i' | b'o' | b'u') => {
            format!("{}ies", &stem[..stem.len() - 1])
        }
        _ if last == b'f' && prev == b'l' => format!("{}ves", &stem[..stem.len() - 1]),
        _ if last == b'o' => format!("{stem}es"),
        _ => format!("{stem}s"),
    };
    if count == 0 {
        format!("{plural}{tail}")
    } else {
        format!("{count} {plural}{tail}")
    }
}

/// The 7.72 `KEYNUMBER` of a key. It is the map editor's `keynumber` attribute; keys
/// made before that was the one place carry the number as their action id.
pub fn key_number(item: &Item) -> u16 {
    let custom = item
        .attributes
        .as_deref()
        .and_then(|a| a.get_custom_attribute(remere_attr::KEYNUMBER))
        .and_then(|v| match v {
            CustomAttrValue::Integer(i) => u16::try_from(*i).ok(),
            CustomAttrValue::Float(f) => Some(*f as u16),
            CustomAttrValue::None | CustomAttrValue::String(_) | CustomAttrValue::Boolean(_) => {
                None
            }
        });
    custom.unwrap_or_else(|| item.action_id())
}

/// Stamp a key's `KEYNUMBER`, as `Create` does with its value (`operate.c` `Create`).
pub fn set_key_number(item: &mut Item, number: u16) {
    item.attributes
        .get_or_insert_with(|| Box::new(super::attributes::ItemAttributes::new()))
        .set_custom_attribute(
            remere_attr::KEYNUMBER,
            CustomAttrValue::Integer(i64::from(number)),
        );
}

/// `SHOWDETAIL` on an `EXPIRE` or `EXPIRESTOP` object (`operate.c` `Look`): the time left
/// in whole minutes, rounded up, or "brand-new" when there is none.
pub fn energy_left_suffix(remaining_ms: Option<i32>) -> String {
    let seconds = remaining_ms.map_or(0, |ms| i64::from(ms.max(0)) / 1000);
    let minutes = (seconds + 59) / 60;
    if minutes > 0 {
        format!(
            " that has energy for {minutes} minute{} left",
            if minutes == 1 { "" } else { "s" }
        )
    } else {
        " that is brand-new".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plural_follows_the_772_rules() {
        assert_eq!(plural("a gold coin", 37), "37 gold coins");
        assert_eq!(plural("a gold coin", 1), "a gold coin");
        assert_eq!(plural("ham", 2), "ham");
        assert_eq!(plural("some mushrooms", 23), "some mushrooms");
        assert_eq!(plural("a fish", 5), "5 fish");
        assert_eq!(plural("a throwing knife", 3), "3 throwing knives");
        assert_eq!(plural("an arrow", 2), "2 arrows");
        assert_eq!(plural("a cherry", 4), "4 cherries");
        assert_eq!(plural("a tomato", 2), "2 tomatoes");
        assert_eq!(plural("a vial of water", 2), "2 vials of water");
        assert_eq!(plural("a torch", 2), "2 torches");
        assert_eq!(plural("a wolf", 0), "wolves");
        assert_eq!(plural("a rat", -1), "rat");
    }

    #[test]
    fn energy_left_rounds_minutes_up() {
        assert_eq!(
            energy_left_suffix(Some(450_000)),
            " that has energy for 8 minutes left"
        );
        assert_eq!(
            energy_left_suffix(Some(3_600_000)),
            " that has energy for 60 minutes left"
        );
        assert_eq!(
            energy_left_suffix(Some(1_000)),
            " that has energy for 1 minute left"
        );
        assert_eq!(energy_left_suffix(None), " that is brand-new");
        assert_eq!(energy_left_suffix(Some(0)), " that is brand-new");
    }
}
