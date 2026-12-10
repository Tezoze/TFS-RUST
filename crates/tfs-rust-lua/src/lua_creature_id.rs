//! Creature ids as Lua sees them.
//!
//! Rust keys a creature by its slotmap key, `(version << 32) | index` as a
//! `u64` (`KeyData::as_ffi`). LuaJIT keeps every number as an `f64`, which is
//! exact only below 2^53, so once a slot has been reused about a million
//! times the version no longer fits and `Creature(player:getId())` finds the
//! wrong creature or none at all.
//!
//! Lua therefore gets the same key packed as `(version << 21) | index`. A
//! `u32` version plus a 21-bit index is 53 bits, so every id is an exact Lua
//! number and maps back to the same key. Two million live creature slots is
//! far beyond any world; an index past that range is handed over unpacked
//! (as before) and logged, since it cannot round-trip.

const INDEX_BITS: u32 = 21;
const INDEX_MASK: u64 = (1 << INDEX_BITS) - 1;

/// Slotmap key bits (`as_ffi`) -> the number handed to Lua.
pub fn to_lua(key: u64) -> u64 {
    let index = key & 0xFFFF_FFFF;
    let version = key >> 32;
    if index > INDEX_MASK {
        tracing::warn!(key, "creature slot index too large to pack for Lua");
        return key;
    }
    (version << INDEX_BITS) | index
}

/// A creature id number from Lua -> slotmap key bits (`from_ffi`).
pub fn from_lua(id: u64) -> u64 {
    let index = id & INDEX_MASK;
    let version = id >> INDEX_BITS;
    (version << 32) | index
}

/// A Lua number or integer argument holding a creature id -> key bits.
pub fn from_lua_value(value: &mlua::Value) -> Option<u64> {
    match value {
        mlua::Value::Integer(n) if *n > 0 => Some(from_lua(*n as u64)),
        mlua::Value::Number(n) if *n > 0.0 => Some(from_lua(*n as u64)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_survive_a_lua_number_after_heavy_slot_reuse() {
        let lua = mlua::Lua::new();
        // Version 2^21 + 1 (odd = occupied) is where the raw key stops being exact.
        for version in [1u64, 3, (1 << 21) + 1, (1 << 31) + 7, u64::from(u32::MAX)] {
            for index in [0u64, 1, 4_000, INDEX_MASK] {
                let key = (version << 32) | index;
                let packed = to_lua(key);
                assert!(packed < 1 << 53, "id {packed} is not exact in an f64");
                let back: f64 = lua
                    .load(format!("return {packed} + 0.0"))
                    .eval()
                    .expect("eval");
                assert_eq!(from_lua(back as u64), key);
                assert_eq!(from_lua_value(&mlua::Value::Number(back)), Some(key));
            }
        }
    }

    #[test]
    fn raw_keys_lose_precision_but_packed_ids_do_not() {
        let key = (((1u64 << 21) + 1) << 32) | 5;
        assert_ne!((key as f64) as u64, key);
        assert_eq!(from_lua((to_lua(key) as f64) as u64), key);
    }
}
