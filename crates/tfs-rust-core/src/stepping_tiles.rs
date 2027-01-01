//! Switch floors (`data/defs/tiles.lua`). A player stepping on lights one only next to a
//! locker, and hears the depot count, as the 7.72 depot rules do (`moveuse.dat`: `Change` and
//! `LoadDepot`). Other switches light only where a script lights them, as in 7.72, where
//! the floors themselves do nothing (`objects.srv`: only `CollisionEvent` /
//! `SeparationEvent`). Stepping off turns a depot switch dark again; other switches go dark
//! only where a script does it, since some are lit on the map for good.

use std::collections::HashMap;
use std::path::Path;
use tfs_rust_common::ItemTypeId;

use crate::creature::CreatureKind;
use crate::event_dispatcher::TileMoveEventItem;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::refused::LogRefused;
use mlua::{Lua, Value};
use tfs_rust_common::Position;
use tfs_rust_content::known_fields::FieldCheck;
use tfs_rust_lua::ScriptResult;

/// `MESSAGE_STATUS_DEFAULT` / `MESSAGE_INFO_DESCR` text classes.
const MESSAGE_STATUS_DEFAULT: u8 = 0x15;
const MESSAGE_INFO_DESCR: u8 = 0x16;

/// Boot-time `from → to` maps for pressed / unpressed floor sprites.
#[derive(Clone, Debug, Default)]
pub struct SteppingTileMaps {
    pub step_in: HashMap<u16, u16>,
    pub step_out: HashMap<u16, u16>,
    /// Depot each player has loaded by standing on a depot switch (7.72 `pl->DepotNr` while
    /// `pl->Depot != NONE`: set by `LoadDepotBox`, cleared by `SaveDepotBox` on step-off,
    /// `moveuse.cc:509-575`). Mail goes straight in, with "New mail has arrived.", only then.
    pub open_depot: HashMap<CreatureId, u32>,
}

/// Load `data/defs/tiles.lua`. Missing/invalid → empty maps.
pub fn load_from_data_dir(data_dir: &Path) -> SteppingTileMaps {
    load_table(&data_dir.join("defs/tiles.lua"))
}

/// As [`load_from_data_dir`], from one file (a layer may replace the shipped one).
pub fn load_table(path: &Path) -> SteppingTileMaps {
    match load_from_file(path) {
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

fn load_from_file(path: &Path) -> ScriptResult<SteppingTileMaps> {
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
    let mut check = FieldCheck::default();
    check.record(&root, "", &["schema", "stepIn", "stepOut"]);
    check.warn(&path.display().to_string());
    Ok(SteppingTileMaps {
        step_in: parse_id_map(&root, "stepIn")?,
        step_out: parse_id_map(&root, "stepOut")?,
        open_depot: HashMap::new(),
    })
}

fn parse_id_map(root: &mlua::Table, key: &str) -> ScriptResult<HashMap<u16, u16>> {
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

/// 7.72 `SeparationEvent` (`moveuse.cc:2289`) for a creature about to leave `from`: a lit
/// depot switch there goes dark before the move is sent. Ghosts leave no trace.
pub(crate) fn on_creature_leave(world: &mut GameWorld, cid: CreatureId, from: Position) {
    if player_is_ghost(world, cid) {
        return;
    }
    for item in world.tile_move_event_items(from) {
        if let Some(&dest) = world.stepping_tiles.step_out.get(&item.item_type.get())
            && locker_next_to(world, item.item_id).is_some()
        {
            transform_floor(world, item.item_id, ItemTypeId(dest));
            world.unload_depot_box(cid);
        }
    }
}

/// Depot switches under a player that has just stepped on: the floor lights and the player
/// hears the depot count (7.72 `LoadDepotBox`, `moveuse.cc:620-656`), without facing the
/// locker. Ghosts leave no trace.
pub fn on_creature_step(
    world: &mut GameWorld,
    cid: CreatureId,
    step_in_items: &[TileMoveEventItem],
) {
    if world.creatures.player(cid).is_none() || player_is_ghost(world, cid) {
        return;
    }
    for item in step_in_items {
        let Some(&dest) = world.stepping_tiles.step_in.get(&item.item_type.get()) else {
            continue;
        };
        let Some(locker) = locker_next_to(world, item.item_id) else {
            continue;
        };
        transform_floor(world, item.item_id, ItemTypeId(dest));
        announce_depot(world, cid, locker);
    }
}

/// A locker one field north, south, east or west of the floor `item_id` (every 7.72 depot
/// rule names a locker one field away).
fn locker_next_to(world: &GameWorld, item_id: ItemId) -> Option<ItemId> {
    let Some(crate::cylinder::Cylinder::Tile { pos }) = world.items.get(item_id)?.parent else {
        return None;
    };
    [(0, -1), (0, 1), (1, 0), (-1, 0)]
        .into_iter()
        .find_map(|(dx, dy): (i16, i16)| {
            let at = Position::new(
                pos.x.checked_add_signed(dx)?,
                pos.y.checked_add_signed(dy)?,
                pos.z,
            );
            depot_item_at(world, at)
        })
}

/// `LoadDepotBox` (`moveuse.cc:620-656`) for `locker`: the depot count and, when it is
/// full, the full notice. Rust's depot is the player's own locker for the locker's town:
/// loading it resumes the decay of everything inside ([`GameWorld::load_depot_box`]).
fn announce_depot(world: &mut GameWorld, cid: CreatureId, locker: ItemId) {
    let uid = world.items.get(locker).map_or(0, |i| i.unique_id());
    let depot_id = world.depot_id_from_locker_item(locker, i32::from(uid));
    if depot_id == 0 {
        tracing::warn!(?locker, "depot switch: the locker has no depot id");
        return;
    }
    let Some(depot) = world.player_get_depot_locker(cid, depot_id) else {
        return;
    };
    world.load_depot_box(cid, depot_id, depot);
    // `CountObjects(Con) - 1` (`moveuse.cc:640`, `info.cc:525`): every object inside the
    // locker, nested ones too, so the depot chest counts (an empty depot holds 1 item).
    let objects = world
        .container_registry
        .get(depot)
        .map_or(0, |c| c.total_item_count);
    let plural = if objects != 1 { "s" } else { "" };
    world
        .send_text_message_to(
            cid,
            MESSAGE_STATUS_DEFAULT,
            format!("Your depot contains {objects} item{plural}."),
        )
        .log_refused();
    if objects >= world.player_get_max_depot_items(cid) {
        world
            .send_text_message_to(
                cid,
                MESSAGE_INFO_DESCR,
                "Your depot is full. Remove surplus items before storing new ones.".into(),
            )
            .log_refused();
    }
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

fn transform_floor(world: &mut GameWorld, item_id: ItemId, new_type: ItemTypeId) {
    world.transform_item(item_id, new_type, -1).log_refused();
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
            db.items
                .entry(ItemTypeId(id))
                .or_insert_with(|| pickup_item_type(ItemTypeId(id)));
        }
    }

    fn place_ground(world: &mut GameWorld, pos: Position, type_id: ItemTypeId, aid: u16) -> ItemId {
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
            && let Some(t) = db.items.get_mut(&ItemTypeId(2589))
        {
            t.type_tag = ITEM_TYPE_DEPOT;
        }
        world.stepping_tiles.step_in.insert(416, 417);
        world.stepping_tiles.step_out.insert(417, 416);
        let pos = Position::new(50, 50, 7);
        let north = Position::new(50, 49, 7);
        let iid = place_ground(&mut world, pos, ItemTypeId(416), 0);
        if with_locker {
            let mut locker = Item::new_single(2589);
            locker.set_unique_id(1);
            locker.set_depot_id(1);
            locker.parent = Some(Cylinder::Tile { pos: north });
            let depot_iid = world.items.insert(locker);
            world.map.insert_tile(
                north,
                Tile::Normal(TileBody {
                    ground: Some(ItemTypeId(100)),
                    ground_item: None,
                    stacks: TileBody::stacks_from(vec![depot_iid], Vec::new(), Vec::new()),
                    flags: 0,
                    zone: ZoneType::Normal,
                }),
            );
        }
        (world, iid, pos)
    }

    /// A player whom the server moves far onto a depot switch gets the new map before the
    /// switch lights: the client stops at a change outside the map it has.
    #[test]
    fn a_far_move_onto_a_switch_is_told_before_it_lights() {
        const CONN: tfs_rust_common::ConnId = tfs_rust_common::ConnId(7);
        let (mut world, floor, pos) = depot_world(true);
        let from = Position::new(90, 90, 7);
        place_ground(&mut world, from, ItemTypeId(1), 0);
        let cid = insert_player(&mut world, test_player("Jumper", from));
        world.map.register_creature_at(from, cid);
        world.register_conn_mapping(CONN, cid);
        world.sessions.outgoing.clear();
        world.move_creature_772(cid, pos);
        assert_eq!(world.items.get(floor).unwrap().item_type, ItemTypeId(417));
        let sent = &world.sessions.outgoing[&CONN];
        let first = |op: u8| sent.iter().position(|p| p.as_ref()[0] == op);
        let (map, lit) = (first(0x64), first(0x6B));
        assert!(map.is_some() && map < lit, "{map:?} {lit:?}");
    }

    #[test]
    fn load_stepping_tiles_from_pack_lua() {
        let maps = load_from_data_dir(&workspace_data());
        assert_eq!(maps.step_in.get(&419), Some(&420));
        assert_eq!(maps.step_in.get(&431), Some(&430));
        assert_eq!(maps.step_out.get(&420), Some(&419));
        assert_eq!(maps.step_out.get(&430), Some(&431));
        // 8.60's glowing switch.
        assert_eq!(maps.step_in.get(&10145), Some(&10146));
        assert_eq!(maps.step_out.get(&10146), Some(&10145));
    }

    fn floor(world: &GameWorld, pos: Position) -> Vec<TileMoveEventItem> {
        world.tile_move_event_items(pos)
    }

    #[test]
    fn switch_lights_and_goes_dark_next_to_a_locker() {
        let (mut world, iid, pos) = depot_world(true);
        let cid = insert_player(&mut world, test_player("Depot", pos));
        let here = floor(&world, pos);
        on_creature_step(&mut world, cid, &here);
        assert_eq!(world.items.get(iid).unwrap().item_type, ItemTypeId(417));
        on_creature_leave(&mut world, cid, pos);
        assert_eq!(world.items.get(iid).unwrap().item_type, ItemTypeId(416));
    }

    /// `LoadDepotBox` on step-in, `SaveDepotBox` on step-off (`moveuse.c:1067` / `:1076`):
    /// a lit torch in the depot burns only while its owner stands on the switch.
    #[test]
    fn depot_torch_burns_while_standing_on_the_switch() {
        let (mut world, _iid, pos) = depot_world(true);
        world.mechanics.profile.decay_clock = crate::formulas::DecayClockModel::ServerMilliseconds;
        world.clock.server_ms = 1_000;
        register_types(&mut world, &[2051]);
        if let Some(db) = Arc::get_mut(&mut world.items_db)
            && let Some(t) = db.items.get_mut(&ItemTypeId(2051))
        {
            t.decay_time = 100;
            t.decay_to = 0;
        }
        let cid = insert_player(&mut world, test_player("Depot", pos));
        let chest = world.player_get_depot_chest(cid, 1, true).expect("chest");
        let torch = world.items.insert(Item::new_single(2051));
        world.container_add_thing(chest, 0, torch).expect("torch");
        let left = |w: &GameWorld| w.decay.remaining_ms(torch, w.clock.server_ms);
        assert_eq!(left(&world), None);

        let here = floor(&world, pos);
        on_creature_step(&mut world, cid, &here);
        assert_eq!(left(&world), Some(100_000));

        world.clock.server_ms += 25_000;
        on_creature_leave(&mut world, cid, pos);
        assert_eq!(left(&world), None);
        assert_eq!(
            world.items.get(torch).map(|i| i.duration()),
            Some(75_000),
            "time left stays on the torch"
        );
    }

    #[test]
    fn switch_without_a_locker_stays_dark() {
        let (mut world, iid, pos) = depot_world(false);
        let cid = insert_player(&mut world, test_player("Quest", pos));
        let here = floor(&world, pos);
        on_creature_step(&mut world, cid, &here);
        assert_eq!(world.items.get(iid).unwrap().item_type, ItemTypeId(416));
    }

    #[test]
    fn switch_ignores_ghosts() {
        let (mut world, iid, pos) = depot_world(true);
        let cid = insert_player(&mut world, test_player("Ghost", pos));
        if let Some(p) = world.creatures.player_mut(cid) {
            p.ghost_mode = true;
        }
        let here = floor(&world, pos);
        on_creature_step(&mut world, cid, &here);
        assert_eq!(world.items.get(iid).unwrap().item_type, ItemTypeId(416));
    }
}
