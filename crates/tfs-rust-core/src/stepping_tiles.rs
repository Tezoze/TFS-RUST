//! Depot switch floors: step on next to a locker lights the floor and announces the depot.
//!
//!
//! 7.72 has one `Collision` and one `Separation` rule per depot switch in `moveuse.dat`
//! (`Change` + `LoadDepot` / `SaveDepot`, locker one field away). Rust does the same for
//! every switch floor of `data/defs/tiles.lua` with a locker next to it, so depots added in
//! the map editor work without a rule. Switch floors elsewhere (quest switches) are item
//! rules. Called from `moveuse/tile_events.rs` where 7.72 runs those rules.

use std::collections::HashMap;
use std::path::Path;

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use mlua::{Lua, Value};
use slotmap::Key;
use tfs_rust_common::Position;

/// Boot-time `from → to` maps for pressed / unpressed floor sprites.
#[derive(Clone, Debug, Default)]
pub struct SteppingTileMaps {
    pub step_in: HashMap<u16, u16>,
    pub step_out: HashMap<u16, u16>,
}

/// Load `data/defs/tiles.lua`. Missing/invalid → empty maps.
pub fn load_from_data_dir(data_dir: &Path) -> SteppingTileMaps {
    let path = data_dir.join("defs/tiles.lua");
    match load_from_file(&path) {
        Ok(maps) => {
            tracing::info!(
                file = %path.display(),
                step_in = maps.step_in.len(),
                step_out = maps.step_out.len(),
                "loaded stepping tile id maps"
            );
            maps
        }
        Err(e) => {
            tracing::warn!(
                file = %path.display(),
                error = %e,
                "stepping tile id maps not loaded"
            );
            SteppingTileMaps::default()
        }
    }
}

fn load_from_file(path: &Path) -> Result<SteppingTileMaps, String> {
    let chunk = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let lua = Lua::new();
    let value: Value = lua
        .load(&chunk)
        .set_name(path.display().to_string())
        .eval()
        .map_err(|e| e.to_string())?;
    let Value::Table(root) = value else {
        return Err("tiles.lua must return a table".into());
    };
    Ok(SteppingTileMaps {
        step_in: parse_id_map(&root, "stepIn")?,
        step_out: parse_id_map(&root, "stepOut")?,
    })
}

fn parse_id_map(root: &mlua::Table, key: &str) -> Result<HashMap<u16, u16>, String> {
    let value: Value = root.get(key).map_err(|e| e.to_string())?;
    let Value::Table(table) = value else {
        return Ok(HashMap::new());
    };
    let mut out = HashMap::new();
    for pair in table.pairs::<Value, Value>() {
        let (k, v) = pair.map_err(|e| e.to_string())?;
        let Some(from) = value_as_u16(&k) else {
            continue;
        };
        let Some(to) = value_as_u16(&v) else {
            continue;
        };
        out.insert(from, to);
    }
    Ok(out)
}

fn value_as_u16(v: &Value) -> Option<u16> {
    match v {
        Value::Integer(i) if *i >= 0 && *i <= i64::from(u16::MAX) => Some(*i as u16),
        Value::Number(n) if *n >= 0.0 && *n <= f64::from(u16::MAX) => Some(*n as u16),
        _ => None,
    }
}

/// 7.72 depot switch, `Collision` side (`moveuse.dat` depot rules: `Change(Obj1, ..)`,
/// `LoadDepot(..)`; `moveuse.cc` `LoadDepotBox`). A player stepping onto a switch floor next
/// to a locker lights it and hears the depot count. Returns `true` when `item_id` was such a
/// switch. Native instead of one rule per depot tile (owner's choice): the switch works
/// wherever a locker stands next to it, so new depots need no rule.
pub(crate) fn depot_switch_collision(
    world: &mut GameWorld,
    cid: CreatureId,
    item_id: ItemId,
) -> bool {
    let Some((dest, locker)) = depot_switch(world, cid, item_id, true) else {
        return false;
    };
    transform_floor(world, item_id, dest);
    world.mu_load_depot(cid, locker, 0);
    true
}

/// 7.72 depot switch, `Separation` side (`Change(Obj1, ..)`, `SaveDepot(..)`): the switch
/// goes dark as the player leaves. Rust saves depots with the player, so nothing is saved
/// here.
pub(crate) fn depot_switch_separation(
    world: &mut GameWorld,
    cid: CreatureId,
    item_id: ItemId,
) -> bool {
    let Some((dest, _)) = depot_switch(world, cid, item_id, false) else {
        return false;
    };
    transform_floor(world, item_id, dest);
    true
}

/// Whether `item_id` is a switch floor of `tiles.lua` with a locker on a neighbouring field
/// (every 7.72 depot rule names a locker one field north, south, east or west).
pub(crate) fn is_depot_switch_type(world: &GameWorld, item_type: u16) -> bool {
    world.stepping_tiles.step_in.contains_key(&item_type)
        || world.stepping_tiles.step_out.contains_key(&item_type)
}

fn depot_switch(
    world: &GameWorld,
    cid: CreatureId,
    item_id: ItemId,
    stepping_in: bool,
) -> Option<(u16, ItemId)> {
    let item = world.items.get(item_id)?;
    let map = if stepping_in {
        &world.stepping_tiles.step_in
    } else {
        &world.stepping_tiles.step_out
    };
    let dest = *map.get(&item.item_type)?;
    // `IsPlayer (Obj2)`. Ghost mode is a Rust-only staff state: ghosts leave no trace.
    if world.creatures.player(cid).is_none() || player_is_ghost(world, cid) {
        return None;
    }
    let Some(crate::cylinder::Cylinder::Tile { pos }) = item.parent else {
        return None;
    };
    let locker =
        [(0, -1), (0, 1), (1, 0), (-1, 0)]
            .into_iter()
            .find_map(|(dx, dy): (i16, i16)| {
                let at = Position::new(
                    pos.x.checked_add_signed(dx)?,
                    pos.y.checked_add_signed(dy)?,
                    pos.z,
                );
                depot_item_at(world, at)
            })?;
    Some((dest, locker))
}

fn player_is_ghost(world: &GameWorld, cid: CreatureId) -> bool {
    matches!(
        world.creatures.get(cid),
        Some(CreatureKind::Player(p)) if p.ghost_mode
    )
}

fn depot_item_at(world: &GameWorld, pos: Position) -> Option<ItemId> {
    let tile = world.map.get_tile(pos)?;
    let body = tile.body();
    body.ground_item
        .into_iter()
        .chain(body.top_items().iter().copied())
        .chain(body.down_items().iter().copied())
        .find(|&iid| {
            world
                .items
                .get(iid)
                .is_some_and(|i| world.items_db.is_depot(i.item_type))
        })
}

fn transform_floor(world: &mut GameWorld, item_id: ItemId, new_type: u16) {
    let _ = world.lua_script_item_transform(item_id.data().as_ffi(), new_type, -1);
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::cylinder::Cylinder;
    use crate::item::Item;
    use crate::test_support::{insert_player, minimal_world, pickup_item_type, test_player};
    use crate::tile::{Tile, TileBody};
    use std::sync::Arc;
    use tfs_rust_common::enums::ZoneType;
    use tfs_rust_content::items::ITEM_TYPE_DEPOT;

    fn workspace_data() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
    }

    fn register_types(world: &mut GameWorld, ids: &[u16]) {
        let db = Arc::get_mut(&mut world.items_db).expect("unique items_db");
        for &id in ids {
            db.items.entry(id).or_insert_with(|| pickup_item_type(id));
        }
    }

    fn place_ground(world: &mut GameWorld, pos: Position, type_id: u16, aid: u16) -> ItemId {
        let mut item = Item::new_single(type_id);
        if aid != 0 {
            item.set_action_id(aid);
        }
        item.parent = Some(Cylinder::Tile { pos });
        let iid = world.items.insert(item);
        world.map.insert_tile(
            pos,
            Tile::Normal(TileBody {
                ground: Some(type_id),
                ground_item: Some(iid),
                stacks: None,
                flags: 0,
                zone: ZoneType::Normal,
            }),
        );
        iid
    }

    /// A switch floor at (50,50,7), and a locker north of it when `with_locker`.
    fn depot_world(with_locker: bool) -> (GameWorld, ItemId, Position) {
        let mut world = minimal_world();
        register_types(&mut world, &[416, 417, 2589]);
        if let Some(db) = Arc::get_mut(&mut world.items_db)
            && let Some(t) = db.items.get_mut(&2589)
        {
            t.type_tag = ITEM_TYPE_DEPOT;
        }
        world.stepping_tiles.step_in.insert(416, 417);
        world.stepping_tiles.step_out.insert(417, 416);
        let pos = Position::new(50, 50, 7);
        let north = Position::new(50, 49, 7);
        let iid = place_ground(&mut world, pos, 416, 0);
        if with_locker {
            let mut locker = Item::new_single(2589);
            locker.set_unique_id(1);
            locker.set_depot_id(1);
            locker.parent = Some(Cylinder::Tile { pos: north });
            let depot_iid = world.items.insert(locker);
            world.map.insert_tile(
                north,
                Tile::Normal(TileBody {
                    ground: Some(100),
                    ground_item: None,
                    stacks: TileBody::stacks_from(vec![depot_iid], Vec::new(), Vec::new()),
                    flags: 0,
                    zone: ZoneType::Normal,
                }),
            );
        }
        (world, iid, pos)
    }

    #[test]
    fn load_stepping_tiles_from_pack_lua() {
        let maps = load_from_data_dir(&workspace_data());
        assert_eq!(maps.step_in.get(&419), Some(&420));
        assert_eq!(maps.step_in.get(&431), Some(&430));
        assert_eq!(maps.step_out.get(&420), Some(&419));
        assert_eq!(maps.step_out.get(&430), Some(&431));
    }

    #[test]
    fn depot_switch_lights_and_goes_dark_next_to_a_locker() {
        let (mut world, iid, pos) = depot_world(true);
        let cid = insert_player(&mut world, test_player("Depot", pos));
        assert!(depot_switch_collision(&mut world, cid, iid));
        assert_eq!(world.items.get(iid).unwrap().item_type, 417);
        assert!(depot_switch_separation(&mut world, cid, iid));
        assert_eq!(world.items.get(iid).unwrap().item_type, 416);
    }

    #[test]
    fn depot_switch_ignores_floors_without_a_locker() {
        let (mut world, iid, pos) = depot_world(false);
        let cid = insert_player(&mut world, test_player("Quest", pos));
        assert!(!depot_switch_collision(&mut world, cid, iid));
        assert_eq!(world.items.get(iid).unwrap().item_type, 416);
    }

    #[test]
    fn depot_switch_ignores_ghosts() {
        let (mut world, iid, pos) = depot_world(true);
        let cid = insert_player(&mut world, test_player("Ghost", pos));
        if let Some(p) = world.creatures.player_mut(cid) {
            p.ghost_mode = true;
        }
        assert!(!depot_switch_collision(&mut world, cid, iid));
        assert_eq!(world.items.get(iid).unwrap().item_type, 416);
    }
}
