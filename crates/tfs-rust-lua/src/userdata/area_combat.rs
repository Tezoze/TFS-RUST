//! `doAreaCombat(cid, type, pos, area, min, max, effect)` — TFS `luaDoAreaCombat`.

use mlua::{Lua, Value};

use crate::context::current_ctx;
use crate::lua_mutation::{CombatExecuteRequest, call_area_combat};
use crate::userdata::combat::AreaRef;
use crate::userdata::position::parse_position_arg;

const COMBAT_HEALING: i32 = 1 << 7;
const TILESTATE_PROTECTIONZONE: i32 = 1 << 7;
/// Bound for one hit, so the damage maths cannot overflow.
const MAX_HIT: i32 = 1_000_000;

/// Hits every creature in `area` around `pos`, on each tile a throw from `pos` can reach.
///
/// `cid` nil or 0 is a blast without attacker. `area` comes from `createCombatArea`; nil or 0
/// is the one tile. Damage may be given negative, as TFS packs do. Healing does not count as
/// an attack, so it also works in a protection zone and reaches the caster.
pub(crate) fn register(lua: &Lua) -> mlua::Result<()> {
    let f = lua.create_function(
        |_,
         (cid, combat_type, pos, area, min, max, effect): (
            Value,
            i32,
            Value,
            Value,
            i32,
            i32,
            Option<i32>,
        )| {
            let caster_id = match &cid {
                Value::Nil | Value::Integer(0) => 0,
                Value::Number(n) if *n == 0.0 => 0,
                Value::UserData(ud) => match crate::monster_npc_ctors::creature_handle(ud) {
                    Some(id) => id,
                    None => return Ok(false),
                },
                v => match crate::lua_creature_id::from_lua_value(v) {
                    Some(id) => id,
                    None => return Ok(false),
                },
            };
            if caster_id != 0
                && current_ctx(|ctx| ctx.get_creature(caster_id))
                    .flatten()
                    .is_none()
            {
                return Ok(false);
            }
            let area_offsets = match &area {
                Value::Nil | Value::Integer(0) => vec![(0, 0)],
                Value::UserData(ud) => ud.borrow::<AreaRef>()?.0.borrow().affected_offsets(),
                _ => {
                    return Err(mlua::Error::runtime(
                        "doAreaCombat: area must come from createCombatArea",
                    ));
                }
            };
            let (x, y, z) = parse_position_arg(&pos)?;
            let healing = combat_type == COMBAT_HEALING;
            // Nobody attacks out of a protection zone.
            let protected = current_ctx(|ctx| {
                ctx.get_player_position(caster_id)
                    .is_some_and(|p| ctx.tile_has_flag(p.x, p.y, p.z, TILESTATE_PROTECTIONZONE))
            });
            if !healing && caster_id != 0 && protected == Some(true) {
                return Ok(false);
            }
            let hit = |v: i32| {
                if healing {
                    v.clamp(0, MAX_HIT)
                } else {
                    v.clamp(-MAX_HIT, MAX_HIT).abs()
                }
            };
            let (a, b) = (hit(min), hit(max));
            Ok(call_area_combat(CombatExecuteRequest {
                caster_id,
                center_x: x,
                center_y: y,
                center_z: z,
                // The line of sight starts at the centre, not at the caster.
                caster_x: x,
                caster_y: y,
                caster_z: z,
                combat_type,
                effect: effect.unwrap_or(0).clamp(0, i32::from(u8::MAX)),
                aggressive: !healing,
                block_armor: false,
                block_shield: false,
                area_offsets,
                damage_min: a.min(b),
                damage_max: a.max(b),
                conditions: Vec::new(),
                dispel_type: None,
                create_item: 0,
                no_damage: false,
                distance_effect: 0,
                target_caster_or_topmost: false,
            })
            .is_ok())
        },
    )?;
    lua.globals().set("doAreaCombat", f)
}
