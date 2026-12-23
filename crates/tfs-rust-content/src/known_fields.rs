//! Reports fields in the Lua data files that the server does not know. The loaders skip such a
//! field, so a typo would change nothing without a word.

use mlua::{Table, Value};
use serde::Deserialize;
use serde::de::{Deserializer, Error as _, Visitor};
use tfs_rust_common::names::closest_name;

/// Collects the problems of one file.
#[derive(Debug, Default)]
pub struct FieldCheck {
    problems: Vec<String>,
    /// Fields that go by another name in one place: `(place.field, its name there)`.
    other_names: &'static [(&'static str, &'static str)],
}

impl FieldCheck {
    pub(crate) fn with_other_names(other_names: &'static [(&'static str, &'static str)]) -> Self {
        Self {
            other_names,
            ..Self::default()
        }
    }

    /// Check a table with named fields. `place` is where it sits in the file, empty for the
    /// outer table.
    pub fn record(&mut self, table: &Table, place: &str, known: &[&str]) {
        let mut found = Vec::new();
        for (key, _) in table.pairs::<Value, Value>().flatten() {
            let Value::String(key) = key else {
                let place = if place.is_empty() { "the file" } else { place };
                found.push(format!(
                    "{place} has a value without a name, so it does nothing (write name = value)"
                ));
                continue;
            };
            let key = key.to_string_lossy();
            if known.contains(&key.as_str()) {
                continue;
            }
            let shown = if place.is_empty() {
                key.clone()
            } else {
                format!("{place}.{key}")
            };
            let other = self.other_names.iter().find(|(field, _)| *field == shown);
            let hint = other
                .map(|(_, name)| *name)
                .or_else(|| closest_name(&key, known.iter().copied()))
                .map_or_else(String::new, |name| format!(" (did you mean {name}?)"));
            found.push(format!(
                "{shown} is not a field the server knows, so it does nothing{hint}"
            ));
        }
        found.sort();
        found.dedup();
        self.problems.append(&mut found);
    }

    /// Check the rows of the list `parent.name` as [`Self::record`] does. A named field between
    /// the rows is a problem too, except one of `beside`. Returns the rows and their places.
    pub fn rows(
        &mut self,
        parent: &Table,
        place: &str,
        name: &str,
        known: &[&str],
        beside: &[&str],
    ) -> Vec<(String, Table)> {
        match child(parent, place, name) {
            Some((place, list)) => self.list(&list, &place, known, beside),
            None => Vec::new(),
        }
    }

    /// [`Self::rows`] of a list at hand.
    pub fn list(
        &mut self,
        list: &Table,
        place: &str,
        known: &[&str],
        beside: &[&str],
    ) -> Vec<(String, Table)> {
        let named = list.pairs::<Value, Value>().flatten().filter_map(|(k, _)| {
            let Value::String(key) = k else { return None };
            let key = key.to_string_lossy();
            (!beside.contains(&key.as_str())).then_some(key)
        });
        let mut found: Vec<String> = named
            .map(|key| {
                let hint = match closest_name(&key, beside.iter().copied()) {
                    Some(name) => format!("did you mean {name}?"),
                    None => format!("{place} is a list: put it inside the {{ }} of an entry"),
                };
                format!(
                    "{place}.{key} is not a field the server knows, so it does nothing ({hint})"
                )
            })
            .collect();
        found.sort();
        self.problems.append(&mut found);

        let rows = list.sequence_values::<Value>().flatten().enumerate();
        let rows: Vec<(String, Table)> = rows
            .filter_map(|(i, row)| match row {
                Value::Table(row) => Some((format!("{place}[{}]", i + 1), row)),
                _ => None,
            })
            .collect();
        for (place, row) in &rows {
            self.record(row, place, known);
        }
        rows
    }

    /// Check the table `parent.name`, when there is one, as [`Self::record`] does.
    pub fn child(&mut self, parent: &Table, place: &str, name: &str, known: &[&str]) {
        if let Some((place, table)) = child(parent, place, name) {
            self.record(&table, &place, known);
        }
    }

    pub fn problems(self) -> Vec<String> {
        self.problems
    }

    /// Log every problem as a warning. `file`: the path to show.
    pub fn warn(self, file: &str) {
        for problem in self.problems {
            tracing::warn!("{file}: {problem}");
        }
    }
}

fn child(parent: &Table, place: &str, name: &str) -> Option<(String, Table)> {
    let place = if place.is_empty() {
        name.to_string()
    } else {
        format!("{place}.{name}")
    };
    match parent.get::<Value>(name) {
        Ok(Value::Table(table)) => Some((place, table)),
        _ => None,
    }
}

/// The fields a `#[derive(Deserialize)]` struct reads. Empty for one with a flattened field.
pub fn field_names<T: for<'de> Deserialize<'de>>() -> &'static [&'static str] {
    let mut names: &'static [&'static str] = &[];
    // The probe always ends in an error, once it has seen the names.
    let _ = T::deserialize(Probe(&mut names));
    names
}

struct Probe<'a>(&'a mut &'static [&'static str]);

impl<'de> Deserializer<'de> for Probe<'_> {
    type Error = serde::de::value::Error;

    fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(Self::Error::custom("probe"))
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        fields: &'static [&'static str],
        _: V,
    ) -> Result<V::Value, Self::Error> {
        *self.0 = fields;
        Err(Self::Error::custom("probe"))
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf
        option unit unit_struct newtype_struct seq tuple tuple_struct map enum identifier
        ignored_any
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    #[allow(dead_code)]
    struct Sword {
        attack: i32,
        #[serde(default)]
        extra_defense: Option<i32>,
    }

    fn check(source: &str, f: impl FnOnce(&mut FieldCheck, &Table)) -> Vec<String> {
        let lua = mlua::Lua::new();
        let table: Table = lua.load(source).eval().expect("table");
        let mut check = FieldCheck::default();
        f(&mut check, &table);
        check.problems()
    }

    #[test]
    fn a_struct_gives_its_fields() {
        assert_eq!(field_names::<Sword>(), ["attack", "extra_defense"]);
    }

    #[test]
    fn unknown_fields_are_found_at_every_level() {
        let source = "{ attack = 1, atack = 2, colour = 3, 7,
                        parts = { { size = 1 }, { sise = 1 }, size = 4, max = 5 },
                        look = { heat = 1 } }";
        let problems = check(source, |check, t| {
            check.record(t, "", &["attack", "parts", "look"]);
            check.rows(t, "", "parts", &["size"], &["max"]);
            check.child(t, "", "look", &["head"]);
            check.child(t, "", "missing", &[]);
        });
        let nothing = "is not a field the server knows, so it does nothing";
        assert_eq!(
            problems,
            [
                format!("atack {nothing} (did you mean attack?)"),
                format!("colour {nothing}"),
                "the file has a value without a name, so it does nothing (write name = value)"
                    .to_string(),
                format!(
                    "parts.size {nothing} (parts is a list: put it inside the {{ }} of an entry)"
                ),
                format!("parts[2].sise {nothing} (did you mean size?)"),
                format!("look.heat {nothing} (did you mean head?)"),
            ]
        );
    }
}
