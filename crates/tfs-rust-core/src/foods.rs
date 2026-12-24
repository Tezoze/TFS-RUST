//! `defs/foods.lua`: what can be eaten and for how long it feeds.
//!
//! The base file holds the 7.72 foods. The file of a version folder lists only what that version
//! adds or changes, and is laid over the ones below it: `[id] = false` is no food there.
//!
//! What eating does is in `food_772.rs`.

use std::collections::HashMap;
use std::path::Path;

use mlua::{Lua, Value};
use tfs_rust_common::DataPaths;

const FILE: &str = "defs/foods.lua";

/// Item id -> how long it feeds, in steps of 12 seconds (7.72 `Nutrition`).
pub type Foods = HashMap<u16, u32>;

/// The foods of all layers of `paths`. A file with a mistake is left out with a warning.
pub fn load_in(paths: &DataPaths) -> Foods {
    let mut foods = Foods::new();
    let files = paths.layers(FILE);
    if files.is_empty() {
        let file = paths.root().join(FILE);
        tracing::warn!("{}: not found, so nothing can be eaten", file.display());
    }
    for file in files {
        let rows = match load_file(&file) {
            Ok(rows) => rows,
            Err(e) => {
                tracing::warn!("{}: this file is not used: {e}", file.display());
                continue;
            }
        };
        for (id, nutrition) in rows {
            match nutrition {
                Some(nutrition) => foods.insert(id, nutrition),
                None => foods.remove(&id),
            };
        }
    }
    foods
}

/// The rows of one file. `None` takes a food of the layers below away.
fn load_file(path: &Path) -> Result<Vec<(u16, Option<u32>)>, String> {
    let chunk = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let lua = Lua::new();
    let table: mlua::Table = lua
        .load(&chunk)
        .set_name(path.display().to_string())
        .eval()
        .map_err(|e| e.to_string())?;
    table
        .pairs::<Value, Value>()
        .map(|pair| {
            let (key, value) = pair.map_err(|e| e.to_string())?;
            let shown = |v: &Value| v.to_string().unwrap_or_else(|_| v.type_name().to_owned());
            let row = match (&key, &value) {
                (Value::Integer(id), Value::Boolean(false)) => Some((*id, None)),
                (Value::Integer(id), Value::Integer(n)) => {
                    u32::try_from(*n).ok().map(|n| (*id, Some(n)))
                }
                _ => None,
            };
            row.and_then(|(id, food)| Some((u16::try_from(id).ok()?, food)))
                .ok_or_else(|| {
                    format!(
                        "[{}] = {}: write [item id] = a whole number of 12 second steps, or false \
                         for no food",
                        shown(&key),
                        shown(&value)
                    )
                })
        })
        .collect()
}

#[cfg(test)]
#[path = "foods_tests.rs"]
mod tests;
