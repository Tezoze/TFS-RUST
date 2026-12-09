//! Lua `math.random` on the world's random stream.
//!
//! 7.72 draws every roll, moveuse.dat `Random (n)` included (`moveuse.cc:349`,
//! `random(1,100) <= n`), from one glibc `rand()` stream. Ported moveuse scripts roll with
//! `math.random`, so while a world is lent the integer forms draw from that stream; the
//! float form and calls with no world (script load) keep LuaJIT's own generator.

use mlua::{Lua, MultiValue, Value};

use crate::lua_mutation::call_world_random;

/// Replace `math.random` with the world-stream version.
pub fn register_world_random(lua: &Lua) -> Result<(), mlua::Error> {
    let math: mlua::Table = lua.globals().get("math")?;
    let original: mlua::Function = math.get("random")?;
    let random = lua.create_function(move |_, args: MultiValue| {
        let bounds = match (args.front(), args.get(1)) {
            (Some(m), None) => Some((1, as_int(m)?)),
            (Some(m), Some(n)) => Some((as_int(m)?, as_int(n)?)),
            _ => None,
        };
        if let Some((lo, hi)) = bounds {
            if lo > hi {
                return Err(mlua::Error::runtime(
                    "bad argument to 'random' (interval is empty)",
                ));
            }
            if let Some(v) = call_world_random(lo, hi) {
                return Ok(MultiValue::from_vec(vec![Value::Integer(v.into())]));
            }
        }
        original.call::<MultiValue>(args)
    })?;
    math.set("random", random)
}

fn as_int(v: &Value) -> Result<i32, mlua::Error> {
    match v {
        Value::Integer(i) => Ok(*i as i32),
        Value::Number(n) => Ok(n.floor() as i32),
        Value::String(s) => s
            .to_str()?
            .trim()
            .parse::<f64>()
            .map(|n| n.floor() as i32)
            .map_err(|_| mlua::Error::runtime("bad argument to 'random' (number expected)")),
        _ => Err(mlua::Error::runtime(
            "bad argument to 'random' (number expected)",
        )),
    }
}
