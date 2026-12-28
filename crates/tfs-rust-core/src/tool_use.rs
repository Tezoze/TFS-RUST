//! Native pack tool helpers — `onUseQuest` / `destroyItem` / `onUse*` / `checkScarabTile`.
//!
//! Pack: `data/scripts/functions.lua`. ID tables: `data/defs/tools.lua` /
//! `data/defs/scarab_tiles.lua`.
//!
//! C++ reference: TFS pack `functions.lua`; corpus `moveuse.cc` `UseWeapon` /
//! `UseChest` / `moveuse.dat` Digging/Cutting/Roping/Fun.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use tfs_rust_common::{DataPaths, ItemTypeId, MechanicsVersion};

use mlua::{Lua, Value};
use slotmap::Key;
use tfs_rust_common::Position;
use tfs_rust_common::ScriptContext;
use tfs_rust_common::remere_attr;
use tfs_rust_content::known_fields::FieldCheck;
use tfs_rust_lua::{LuaMoveDestination, QuestRewardSpec, ToolUseKind, ToolUseRequest};

use crate::game_world::GameWorld;
use crate::ids::ItemId;
use crate::item::attributes::CustomAttrValue;
use crate::player_flags::PLAYER_FLAG_HAS_INFINITE_CAPACITY;
use crate::refused::LogRefused;
use crate::return_value::ReturnValue;
use tfs_rust_lua::ScriptResult;

const CONTAINER_POSITION: u16 = 0xFFFF; // TFS CONTAINER_POSITION
const CONST_ME_POFF: u8 = 3; // const.h CONST_ME_POFF
const MESSAGE_INFO_DESCR: u8 = 0x16;
const TILESTATE_PROTECTIONZONE: i32 = 1 << 7;

/// Boot-time tool / field / rope id tables from `data/defs/tools.lua`.
#[derive(Clone, Debug, Default)]
pub struct ToolIdTables {
    pub action_ids: HashMap<String, u16>,
    /// Named single ids (`ids.pumpkin`, `ids.wheatMature`, …).
    pub named_ids: HashMap<String, u16>,
    pub jungle_grass: HashMap<u16, u16>,
    pub pick_grounds: HashSet<u16>,
    /// Grounds a pick opens with no action id: 7.72 `MultiUse 3456 on 372` (`moveuse.dat`).
    pub pick_hole_grounds: HashSet<u16>,
    pub sand_ids: HashSet<u16>,
    pub holes: HashSet<u16>,
    pub hole_id: HashSet<u16>,
    pub rope_spots: HashSet<u16>,
    pub fields: HashSet<u16>,
    pub corpse_ids: HashSet<u16>,
    pub scarab_tiles: HashSet<(u16, u16, u8)>,
    pub scarab_monster: String,
    pub scarab_timer_secs: i64,
    pub scarab_spawn_chance: u32,
    pub sand_hole_chance: u32,
    pub fishing: FishingTables,
    /// `defs/foods.lua`.
    pub foods: crate::foods::Foods,
    /// TVP moveitem EventCallback policy — `moveItemPolicy` in `tools.lua`.
    pub move_item_policy: MoveItemPolicyTables,
}

/// `fishing` in `tools.lua`.
#[derive(Clone, Debug, Default)]
pub struct FishingTables {
    /// 7.72 `TestSkill (User, Fishing, 80, 50)`: the skill must beat a roll below `skill_roll`,
    /// then `chance` percent.
    pub skill_roll: i32,
    pub chance: i32,
    /// Every catch uses one up; without one nothing bites. `None`: no bait needed.
    pub worm: Option<u16>,
    pub fish: u16,
    /// Water with fish -> the water after a catch.
    pub water: HashMap<u16, u16>,
    pub empty_water: HashSet<u16>,
}

/// Pack tables for native player item-move policy (`player/move_policy.rs`).
#[derive(Clone, Debug, Default)]
pub struct MoveItemPolicyTables {
    pub quest_object_aid_min: Option<u16>,
    pub quest_object_aid_max: Option<u16>,
    pub pre_move_transforms: HashMap<u16, u16>,
    pub post_move_transforms: HashMap<u16, u16>,
    pub post_move_effect_id: Option<u8>,
}

impl MoveItemPolicyTables {
    pub(crate) fn is_quest_object_aid(&self, aid: u16) -> bool {
        match (self.quest_object_aid_min, self.quest_object_aid_max) {
            (Some(min), Some(max)) => (min..=max).contains(&aid),
            _ => false,
        }
    }
}

impl ToolIdTables {
    fn named(&self, key: &str) -> Option<u16> {
        self.named_ids.get(key).copied()
    }

    fn pick_hole_aid(&self) -> Option<u16> {
        self.action_ids.get("pickHole").copied()
    }

    fn sand_hole_aid(&self) -> Option<u16> {
        self.action_ids.get("sandHole").copied()
    }
}

/// [`load_in`] without layers, for tests and traces.
#[cfg(any(test, feature = "parity-trace"))]
pub fn load_from_data_dir(data_dir: &Path) -> ToolIdTables {
    let base = DataPaths::base(data_dir, tfs_rust_common::ProtocolVersion::V772);
    load_in(&base)
}

/// Load `data/defs/tools.lua`, `foods.lua` and `scarab_tiles.lua`. Missing/invalid → empty. The scarab tiles are positions on the Tibia
/// map, so a layer with another map may remove them.
pub fn load_in(paths: &DataPaths) -> ToolIdTables {
    let path = paths.file("defs/tools.lua");
    let mut tables = match load_tools_file(&path, paths.version()) {
        Ok(t) => {
            tracing::info!(
                file = %path.display(),
                rope = t.rope_spots.len(),
                move_pre = t.move_item_policy.pre_move_transforms.len(),
                move_post = t.move_item_policy.post_move_transforms.len(),
                "loaded tool id tables"
            );
            t
        }
        Err(e) => {
            tracing::warn!(file = %path.display(), error = %e, "tool id tables not loaded");
            ToolIdTables::default()
        }
    };
    tables.foods = crate::foods::load_in(paths);
    let Some(scarab_path) = paths.optional_file("defs/scarab_tiles.lua") else {
        tracing::info!("no scarab tiles");
        return tables;
    };
    match load_scarab_file(&scarab_path) {
        Ok(set) => {
            tracing::info!(file = %scarab_path.display(), n = set.len(), "loaded scarab tiles");
            tables.scarab_tiles = set;
        }
        Err(e) => {
            tracing::warn!(file = %scarab_path.display(), error = %e, "scarab tiles not loaded");
        }
    }
    tables
}

/// Fields of `tools.lua` the server does not know. `actionIds` is free: scripts read it too.
fn check_fields(root: &mlua::Table) -> FieldCheck {
    let mut check = FieldCheck::default();
    check.record(
        root,
        "",
        &[
            "schema",
            "actionIds",
            "jungleGrass",
            "pickGrounds",
            "pickHoleGrounds",
            "sandIds",
            "holes",
            "holeId",
            "ropeSpots",
            "ids",
            "scarab",
            "chances",
            "fishing",
            "corpseIds",
            "moveItemPolicy",
            "Fields",
        ],
    );
    let mut child = |name, known| check.child(root, "", name, known);
    child(
        "ids",
        &[
            "rushWood",
            "pumpkin",
            "pumpkinhead",
            "pickHoleOpen",
            "sandHoleOpen",
            "wheatMature",
            "wheatGrowing",
            "wheatCut",
            "wheatBunch",
            "scarabCoin",
        ],
    );
    child("scarab", &["monster", "timerSecs", "spawnChance"]);
    child("chances", &["sandHole"]);
    child(
        "fishing",
        &["skillRoll", "chance", "worm", "fish", "water", "emptyWater"],
    );
    child(
        "moveItemPolicy",
        &[
            "questObjectAidMin",
            "questObjectAidMax",
            "preMoveTransforms",
            "postMoveTransforms",
            "postMoveEffectId",
        ],
    );
    check
}

fn load_tools_file(path: &Path, version: MechanicsVersion) -> ScriptResult<ToolIdTables> {
    let chunk = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let lua = Lua::new();
    lua.globals()
        .set("MECHANICS_VERSION", i64::from(version.raw()))
        .map_err(|e| e.to_string())?;
    let value: Value = lua
        .load(&chunk)
        .set_name(path.display().to_string())
        .eval()
        .map_err(|e| e.to_string())?;
    let Value::Table(root) = value else {
        return Err("tools.lua must return a table".into());
    };
    check_fields(&root).warn(&path.display().to_string());
    let scarab: Value = root.get("scarab").unwrap_or(Value::Nil);
    let chances: Value = root.get("chances").unwrap_or(Value::Nil);
    let move_item_policy = parse_move_item_policy(&root)?;
    Ok(ToolIdTables {
        action_ids: parse_named_u16(&root, "actionIds")?,
        named_ids: parse_named_u16(&root, "ids")?,
        jungle_grass: parse_id_map(&root, "jungleGrass")?,
        pick_grounds: parse_id_set(&root, "pickGrounds")?,
        pick_hole_grounds: parse_id_set(&root, "pickHoleGrounds")?,
        sand_ids: parse_id_set(&root, "sandIds")?,
        holes: parse_id_set(&root, "holes")?,
        hole_id: parse_id_set(&root, "holeId")?,
        rope_spots: parse_id_set(&root, "ropeSpots")?,
        fields: parse_id_set(&root, "Fields")?,
        corpse_ids: parse_id_set(&root, "corpseIds")?,
        scarab_tiles: HashSet::new(),
        scarab_monster: table_string(&scarab, "monster").unwrap_or_default(),
        scarab_timer_secs: table_i64(&scarab, "timerSecs").unwrap_or(0),
        scarab_spawn_chance: table_u32(&scarab, "spawnChance").unwrap_or(0),
        sand_hole_chance: table_u32(&chances, "sandHole").unwrap_or(0),
        fishing: parse_fishing(&root)?,
        foods: crate::foods::Foods::new(),
        move_item_policy,
    })
}

fn parse_move_item_policy(root: &mlua::Table) -> ScriptResult<MoveItemPolicyTables> {
    let value: Value = root.get("moveItemPolicy").unwrap_or(Value::Nil);
    let Value::Table(table) = value else {
        return Ok(MoveItemPolicyTables::default());
    };
    Ok(MoveItemPolicyTables {
        quest_object_aid_min: table_optional_u16(&table, "questObjectAidMin"),
        quest_object_aid_max: table_optional_u16(&table, "questObjectAidMax"),
        pre_move_transforms: parse_u16_map_field(&table, "preMoveTransforms")?,
        post_move_transforms: parse_u16_map_field(&table, "postMoveTransforms")?,
        post_move_effect_id: table_optional_u16(&table, "postMoveEffectId").map(|v| v as u8),
    })
}

fn parse_fishing(root: &mlua::Table) -> ScriptResult<FishingTables> {
    let value: Value = root.get("fishing").unwrap_or(Value::Nil);
    let Value::Table(table) = &value else {
        return Ok(FishingTables::default());
    };
    let number = |key: &str| table_i64(&value, key).unwrap_or(0) as i32;
    Ok(FishingTables {
        skill_roll: number("skillRoll"),
        chance: number("chance"),
        worm: table_optional_u16(table, "worm"),
        fish: table_optional_u16(table, "fish").unwrap_or(0),
        water: parse_u16_map_field(table, "water")?,
        empty_water: parse_id_set(table, "emptyWater")?,
    })
}

fn table_optional_u16(table: &mlua::Table, key: &str) -> Option<u16> {
    table.get(key).ok().and_then(|v| value_as_u16(&v))
}

fn parse_u16_map_field(table: &mlua::Table, key: &str) -> ScriptResult<HashMap<u16, u16>> {
    let value: Value = table.get(key).map_err(|e| e.to_string())?;
    let Value::Table(map) = value else {
        return Ok(HashMap::new());
    };
    let mut out = HashMap::new();
    for pair in map.pairs::<Value, Value>() {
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

fn load_scarab_file(path: &Path) -> ScriptResult<HashSet<(u16, u16, u8)>> {
    let chunk = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let lua = Lua::new();
    let value: Value = lua
        .load(&chunk)
        .set_name(path.display().to_string())
        .eval()
        .map_err(|e| e.to_string())?;
    let Value::Table(root) = value else {
        return Err("scarab_tiles.lua must return a table".into());
    };
    let mut check = FieldCheck::default();
    check.record(&root, "", &["schema", "positions"]);
    check.rows(&root, "", "positions", &["x", "y", "z"], &[]);
    check.warn(&path.display().to_string());
    let list: Value = root.get("positions").map_err(|e| e.to_string())?;
    let Value::Table(table) = list else {
        return Ok(HashSet::new());
    };
    let mut out = HashSet::new();
    for pair in table.pairs::<Value, Value>() {
        let (_, v) = pair.map_err(|e| e.to_string())?;
        let Value::Table(row) = v else {
            continue;
        };
        let Some(x) = value_as_u16(&row.get("x").unwrap_or(Value::Nil)) else {
            continue;
        };
        let Some(y) = value_as_u16(&row.get("y").unwrap_or(Value::Nil)) else {
            continue;
        };
        let Some(z) = value_as_u16(&row.get("z").unwrap_or(Value::Nil)) else {
            continue;
        };
        out.insert((x, y, z as u8));
    }
    Ok(out)
}

fn parse_named_u16(root: &mlua::Table, key: &str) -> ScriptResult<HashMap<String, u16>> {
    let value: Value = root.get(key).map_err(|e| e.to_string())?;
    let Value::Table(table) = value else {
        return Ok(HashMap::new());
    };
    let mut out = HashMap::new();
    for pair in table.pairs::<Value, Value>() {
        let (k, v) = pair.map_err(|e| e.to_string())?;
        let name = match k {
            Value::String(s) => s.to_str().map_err(|e| e.to_string())?.to_string(),
            _ => continue,
        };
        if let Some(id) = value_as_u16(&v) {
            out.insert(name, id);
        }
    }
    Ok(out)
}

fn parse_id_set(root: &mlua::Table, key: &str) -> ScriptResult<HashSet<u16>> {
    let value: Value = root.get(key).map_err(|e| e.to_string())?;
    let Value::Table(table) = value else {
        return Ok(HashSet::new());
    };
    let mut out = HashSet::new();
    for pair in table.pairs::<Value, Value>() {
        let (_, v) = pair.map_err(|e| e.to_string())?;
        if let Some(id) = value_as_u16(&v) {
            out.insert(id);
        }
    }
    Ok(out)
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

fn table_string(v: &Value, key: &str) -> Option<String> {
    let Value::Table(t) = v else {
        return None;
    };
    match t.get(key).ok()? {
        Value::String(s) => s.to_str().ok().map(|s| s.to_string()),
        _ => None,
    }
}

fn table_i64(v: &Value, key: &str) -> Option<i64> {
    let Value::Table(t) = v else {
        return None;
    };
    match t.get(key).ok()? {
        Value::Integer(i) => Some(i),
        Value::Number(n) => Some(n as i64),
        _ => None,
    }
}

fn table_u32(v: &Value, key: &str) -> Option<u32> {
    table_i64(v, key).and_then(|i| u32::try_from(i).ok())
}

/// Pack `math.random(1, 3)`, drawn from the world's glibc stream (`utils.cc:78` `random`).
fn dice_1_to_3(world: &GameWorld) -> u32 {
    #[cfg(test)]
    if let Some(v) = world.scratch.force_dice_1_3 {
        return v;
    }
    world.parity_random(1, 3) as u32
}

/// `random(1, 100)` on the world's glibc stream, like the moveuse.dat `Random` condition
/// (`moveuse.cc:349`).
fn dice_1_to_100(world: &GameWorld) -> u32 {
    world.parity_random(1, 100) as u32
}

fn unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Apply a native tool-use helper. Returns the Lua boolean.
pub fn apply(world: &mut GameWorld, req: &ToolUseRequest) -> bool {
    match req.kind {
        ToolUseKind::DestroyItem => destroy_item(world, req),
        ToolUseKind::Machete => on_use_machete(world, req),
        ToolUseKind::Pick => corpus_rule(world, req) || on_use_pick(world, req),
        ToolUseKind::FishingRod => corpus_rule(world, req),
        ToolUseKind::Knife => on_use_knife(world, req),
        ToolUseKind::Rope => on_use_rope(world, req),
        ToolUseKind::Shovel => corpus_rule(world, req) || on_use_shovel(world, req),
        ToolUseKind::Scythe => on_use_scythe(world, req),
        ToolUseKind::Quest => on_use_quest(world, req),
        ToolUseKind::CheckScarab => {
            check_scarab_tile(world, Position::new(req.to.0, req.to.1, req.to.2));
            true
        }
    }
}

/// The 7.72 rule for this tool and target (`tool_multiuse.rs`), whatever item the script is for.
fn corpus_rule(world: &mut GameWorld, req: &ToolUseRequest) -> bool {
    let target = req
        .target_item
        .filter(|_| req.target_is_item_userdata)
        .and_then(|id| world.resolve_item_u64(id));
    match req.kind {
        ToolUseKind::Pick => world.pick_rule_772(target),
        ToolUseKind::Shovel => world.shovel_rule_772(target),
        ToolUseKind::FishingRod => {
            let user = world.resolve_creature_u64(req.player);
            let rod = req.item.and_then(|id| world.resolve_item_u64(id));
            match (user, rod) {
                (Some(user), Some(rod)) => world.fishing_rule_772(user, rod, target),
                _ => false,
            }
        }
        _ => false,
    }
}

fn to_pos(req: &ToolUseRequest) -> Position {
    Position::new(req.to.0, req.to.1, req.to.2)
}

fn destroy_item(world: &mut GameWorld, req: &ToolUseRequest) -> bool {
    if !req.target_is_item_userdata {
        return false;
    }
    let Some(tid) = req.target_item else {
        return false;
    };
    let Some(iid) = world.resolve_item_u64(tid) else {
        return false;
    };
    let Some(item) = world.items.get(iid) else {
        return false;
    };
    if item.unique_id() != 0 || item.action_id() != 0 {
        return false;
    }
    if req.to.0 == CONTAINER_POSITION {
        world
            .lua_script_player_send_cancel_message(
                req.player,
                ReturnValue::NotPossible.description().to_string(),
            )
            .log_refused();
        return true;
    }
    let item_type = item.item_type;
    let destroy_id = world
        .items_db
        .items
        .get(&item_type)
        .map_or(0, |t| t.destroy_to);
    if destroy_id == 0 {
        return false;
    }
    world.broadcast_magic_effect(to_pos(req), CONST_ME_POFF);
    if dice_1_to_3(world) == 1 {
        dump_container_to_tile(world, iid, to_pos(req));
        world
            .lua_script_item_transform(tid, ItemTypeId(destroy_id), -1)
            .log_refused();
    }
    true
}

fn dump_container_to_tile(world: &mut GameWorld, iid: ItemId, dest: Position) {
    if !world
        .items
        .get(iid)
        .is_some_and(|i| world.items_db.is_container(i.item_type))
    {
        return;
    }
    world.hydrate_container_if_needed(iid);
    let kids: Vec<u64> = world.container_registry.get(iid).map_or_default(|c| {
        (0..c.size())
            .rev()
            .filter_map(|i| c.get_item(i).map(|id| id.data().as_ffi()))
            .collect()
    });
    for child in kids {
        world
            .lua_script_item_move_to(
                child,
                LuaMoveDestination::Tile {
                    x: dest.x,
                    y: dest.y,
                    z: dest.z,
                },
                0,
            )
            .log_refused();
    }
}

fn on_use_machete(world: &mut GameWorld, req: &ToolUseRequest) -> bool {
    let Some(target_id) = req.target_itemid else {
        return true;
    };
    if world.tool_ids.named("rushWood") == Some(target_id) {
        world.broadcast_magic_effect(to_pos(req), CONST_ME_POFF);
        if let Some(tid) = req.target_item {
            world.lua_script_item_remove(tid, -1).log_refused();
        }
        return true;
    }
    if let Some(&grass) = world.tool_ids.jungle_grass.get(&target_id)
        && let Some(tid) = req.target_item
    {
        world
            .lua_script_item_transform(tid, ItemTypeId(grass), -1)
            .log_refused();
        if let Some(iid) = world.resolve_item_u64(tid) {
            world.start_decay(iid);
        }
        return true;
    }
    destroy_item(world, req)
}

fn on_use_pick(world: &mut GameWorld, req: &ToolUseRequest) -> bool {
    let pos = to_pos(req);
    let Some(tile) = world.map.get_tile(pos) else {
        return false;
    };
    let Some(ground_id) = tile.body().ground_item else {
        return false;
    };
    let Some(ground) = world.items.get(ground_id) else {
        return false;
    };
    let gtype = ground.item_type;
    let aid = ground.action_id();
    if (world.tool_ids.pick_hole_grounds.contains(&gtype.get())
        || (world.tool_ids.pick_grounds.contains(&gtype.get())
            && world.tool_ids.pick_hole_aid() == Some(aid)))
        && let Some(open_id) = world.tool_ids.named("pickHoleOpen")
    {
        world
            .transform_item(ground_id, ItemTypeId(open_id), -1)
            .log_refused();
        world.start_decay(ground_id);
        let dest = Position::new(pos.x, pos.y, pos.z.saturating_add(1));
        let _ = world.tile_relocate_to(pos, dest);
        return true;
    }
    false
}

fn on_use_knife(world: &mut GameWorld, req: &ToolUseRequest) -> bool {
    if !req.target_is_item_userdata {
        return false;
    }
    let Some(tid) = req.target_item else {
        return false;
    };
    let pumpkin = world.tool_ids.named("pumpkin");
    let head = world.tool_ids.named("pumpkinhead");
    if pumpkin.is_none() || req.target_itemid != pumpkin {
        return false;
    }
    let Some(head) = head else {
        return false;
    };
    world
        .lua_script_item_transform(tid, ItemTypeId(head), 1)
        .log_refused();
    if let Some(iid) = world.resolve_item_u64(tid) {
        world.start_decay(iid);
    }
    true
}

/// Climb only when the clicked object is the rope-spot ground (`moveuse.dat` Roping).
/// A creature or another item does not take that target. Bare ground (`itemid` nil) does.
fn rope_target_is_spot(req: &ToolUseRequest, ground: u16) -> bool {
    if req.target_creature.is_some() {
        return false;
    }
    match req.target_itemid {
        Some(id) => id == ground,
        None => true,
    }
}

fn on_use_rope(world: &mut GameWorld, req: &ToolUseRequest) -> bool {
    let pos = to_pos(req);
    let Some(tile) = world.map.get_tile(pos) else {
        return false;
    };
    let ground_type = tile.body().ground;
    if let Some(gt) = ground_type
        && world.tool_ids.rope_spots.contains(&gt.get())
        && rope_target_is_spot(req, gt.get())
    {
        let dest = move_upstairs(world, pos);
        if world.map.get_tile(dest).is_none() {
            return false;
        }
        if world.tile_has_flag(dest.x, dest.y, dest.z, TILESTATE_PROTECTIONZONE)
            && world.player_is_pz_locked(req.player) == Some(true)
        {
            world
                .lua_script_player_send_cancel_message(
                    req.player,
                    ReturnValue::PlayerIsPzLocked.description().to_string(),
                )
                .log_refused();
            return true;
        }
        world
            .lua_script_creature_teleport(req.player, dest.x, dest.y, dest.z, false)
            .log_refused();
        return true;
    }
    let Some(target_id) = req.target_itemid else {
        return false;
    };
    if !world.tool_ids.hole_id.contains(&target_id) {
        return false;
    }
    let below = Position::new(pos.x, pos.y, pos.z.saturating_add(1));
    let Some(_) = world.map.get_tile(below) else {
        return false;
    };
    let thing_creature = world.tile_get_bottom_creature(below.x, below.y, below.z);
    let thing_item = world.tile_get_top_down_item(below.x, below.y, below.z);
    if thing_creature.is_none() && thing_item.is_none() {
        return true;
    }
    let up = move_upstairs(world, below);
    if let Some(cid) = thing_creature {
        world
            .lua_script_creature_teleport(cid, up.x, up.y, up.z, false)
            .log_refused();
        return true;
    }
    if let Some(iid) = thing_item {
        let movable = world
            .resolve_item_u64(iid)
            .and_then(|id| world.items.get(id))
            .and_then(|i| world.items_db.items.get(&i.item_type))
            .is_some_and(|t| t.moveable());
        if movable {
            world
                .lua_script_item_move_to(
                    iid,
                    LuaMoveDestination::Tile {
                        x: up.x,
                        y: up.y,
                        z: up.z,
                    },
                    0,
                )
                .log_refused();
        }
    }
    true
}

fn on_use_shovel(world: &mut GameWorld, req: &ToolUseRequest) -> bool {
    let pos = to_pos(req);
    let Some(tile) = world.map.get_tile(pos) else {
        return false;
    };
    let Some(ground_id) = tile.body().ground_item else {
        return false;
    };
    let Some(ground) = world.items.get(ground_id) else {
        return false;
    };
    let ground_type = ground.item_type;
    if world.tool_ids.holes.contains(&ground_type.get()) {
        world
            .transform_item(ground_id, ground_type.saturating_add(1), -1)
            .log_refused();
        world.start_decay(ground_id);
        let dest = Position::new(pos.x, pos.y, pos.z.saturating_add(1));
        let _ = world.tile_relocate_to(pos, dest);
        return true;
    }
    if world.tool_ids.sand_ids.contains(&ground_type.get()) {
        let roll = dice_1_to_100(world);
        if world.tool_ids.sand_hole_aid() == Some(req.target_actionid)
            && roll <= world.tool_ids.sand_hole_chance
            && let Some(open_id) = world.tool_ids.named("sandHoleOpen")
        {
            world
                .transform_item(ground_id, ItemTypeId(open_id), -1)
                .log_refused();
            world.start_decay(ground_id);
        } else {
            check_scarab_tile(world, pos);
        }
        world.broadcast_magic_effect(pos, CONST_ME_POFF);
        return true;
    }
    false
}

fn on_use_scythe(world: &mut GameWorld, req: &ToolUseRequest) -> bool {
    let mature = world.tool_ids.named("wheatMature");
    let cut = world.tool_ids.named("wheatCut");
    let bunch = world.tool_ids.named("wheatBunch");
    let growing = world.tool_ids.named("wheatGrowing");
    if mature.is_some() && req.target_itemid == mature {
        if let Some(tid) = req.target_item
            && let Some(cut) = cut
        {
            world
                .lua_script_item_transform(tid, ItemTypeId(cut), -1)
                .log_refused();
            if let Some(iid) = world.resolve_item_u64(tid) {
                world.start_decay(iid);
            }
        }
        if let Some(bunch) = bunch {
            let pos = to_pos(req);
            world
                .lua_script_game_create_item(ItemTypeId(bunch), 1, Some((pos.x, pos.y, pos.z)))
                .log_refused();
        }
        return true;
    }
    if growing.is_some() && req.target_itemid == growing {
        world
            .lua_script_player_send_cancel_message(req.player, "It's not mature yet.".to_string())
            .log_refused();
        return true;
    }
    destroy_item(world, req)
}

fn check_scarab_tile(world: &mut GameWorld, pos: Position) {
    if !world.tool_ids.scarab_tiles.contains(&(pos.x, pos.y, pos.z)) {
        return;
    }
    let Some(tile) = world.map.get_tile(pos) else {
        return;
    };
    let Some(ground_id) = tile.body().ground_item else {
        return;
    };
    let timer = world
        .items
        .get(ground_id)
        .and_then(|i| i.attributes.as_ref())
        .and_then(|a| a.get_custom_attribute("scarabtiletimer"))
        .and_then(|v| match v {
            CustomAttrValue::Integer(n) => Some(*n),
            CustomAttrValue::None
            | CustomAttrValue::String(_)
            | CustomAttrValue::Float(_)
            | CustomAttrValue::Boolean(_) => None,
        })
        .unwrap_or(0);
    let now = unix_secs();
    if now <= timer {
        return;
    }
    if dice_1_to_100(world) <= world.tool_ids.scarab_spawn_chance {
        let name = world.tool_ids.scarab_monster.clone();
        if !name.is_empty() {
            world
                .lua_script_create_monster(&name, pos.x, pos.y, pos.z, false, false, 0)
                .log_refused();
        }
    } else if let Some(coin) = world.tool_ids.named("scarabCoin") {
        world
            .lua_script_game_create_item(ItemTypeId(coin), 1, Some((pos.x, pos.y, pos.z)))
            .log_refused();
    }
    let timer_secs = world.tool_ids.scarab_timer_secs;
    if let Some(item) = world.items.get_mut(ground_id) {
        item.attributes
            .get_or_insert_with(|| Box::new(crate::item::attributes::ItemAttributes::new()))
            .set_custom_attribute(
                "scarabtiletimer",
                CustomAttrValue::Integer(now + timer_secs),
            );
    }
}

fn on_use_quest(world: &mut GameWorld, req: &ToolUseRequest) -> bool {
    let Some(chest) = req.quest.as_ref() else {
        return false;
    };
    let Some(cid) = world.resolve_creature_u64(req.player) else {
        return false;
    };
    // `UseChest`: `GetQuestValue(QuestNr) != 0` is empty. An NPC sets 0 when a quest item got lost.
    if world.player_quest_value_772(cid, chest.storage_value) != 0 {
        let name = chest_item_name(world, req.item);
        world
            .lua_script_player_send_text_message(
                req.player,
                MESSAGE_INFO_DESCR,
                format!("The {name} is empty."),
            )
            .log_refused();
        return true;
    }
    let main_id = chest.item.id;
    let Some(main_ty) = world.items_db.items.get(&ItemTypeId(main_id)).cloned() else {
        return false;
    };
    let count_for_name = chest.item.count.unwrap_or(0);
    let mut reward_name = if main_ty.stackable() && count_for_name > 1 {
        format!("{count_for_name} {}", main_ty.get_plural_name())
    } else {
        main_ty.name.clone()
    };
    if !main_ty.article.is_empty() && count_for_name.max(1) <= 1 {
        reward_name = format!("{} {reward_name}", main_ty.article);
    }
    let mut reward_weight = type_weight(&main_ty, chest.item.count);
    for extra in &chest.content {
        if let Some(ty) = world.items_db.items.get(&ItemTypeId(extra.id)) {
            reward_weight = reward_weight.saturating_add(type_weight(ty, extra.count));
        }
    }
    let term = if main_ty.stackable() && count_for_name > 1 {
        "they are"
    } else {
        "it is"
    };
    let no_cap = format!(
        "You have found {reward_name}. Weighing {} oz {term} too heavy.",
        crate::item::look::format_weight_oz(reward_weight, world.mechanics.profile.old_item_text)
    );
    let infinite = world.player_has_flag(cid, PLAYER_FLAG_HAS_INFINITE_CAPACITY);
    let free = world.player_free_capacity_u32(cid).unwrap_or(0);
    if reward_weight > free && !infinite {
        world
            .lua_script_player_send_text_message(req.player, MESSAGE_INFO_DESCR, no_cap)
            .log_refused();
        return true;
    }
    let create_count = chest
        .item
        .count
        .or(chest.item.subtype)
        .or(chest.item.charges)
        .unwrap_or(1);
    let Some(reward_u64) = world
        .lua_script_game_create_item(ItemTypeId(main_id), create_count, None)
        .ok()
        .flatten()
    else {
        return false;
    };
    apply_reward_attrs(world, reward_u64, &chest.item);
    if !chest.content.is_empty() && main_ty.is_container() {
        for extra in &chest.content {
            let n = extra.count.or(extra.subtype).or(extra.charges).unwrap_or(1);
            if let Ok(Some(child)) = world.lua_script_container_add_item(
                reward_u64,
                ItemTypeId(extra.id),
                u32::from(n),
                -1,
                0,
            ) {
                apply_reward_attrs(world, child, extra);
            }
        }
    }
    let actual_weight = world
        .resolve_item_u64(reward_u64)
        .and_then(|id| {
            world.items.get(id).map(|item| {
                let tw = world
                    .items_db
                    .items
                    .get(&item.item_type)
                    .map_or(0, |t| t.weight);
                let stack = world
                    .items_db
                    .items
                    .get(&item.item_type)
                    .is_some_and(|t| t.stackable());
                item.total_weight_oz(tw, stack)
            })
        })
        .unwrap_or(reward_weight);
    let free2 = world.player_free_capacity_u32(cid).unwrap_or(0);
    if free2 >= actual_weight {
        let rv = world
            .lua_script_add_item_ex(
                reward_u64,
                LuaMoveDestination::Player {
                    creature_id: req.player,
                },
                false,
                -1,
                0,
            )
            .unwrap_or(ReturnValue::NotPossible as i32);
        if rv == ReturnValue::NoError as i32 {
            world
                .lua_script_player_send_text_message(
                    req.player,
                    MESSAGE_INFO_DESCR,
                    format!("You have found {reward_name}."),
                )
                .log_refused();
            world
                .player_set_storage(cid, chest.storage_value, 1)
                .log_refused();
        } else {
            world
                .lua_script_player_send_text_message(
                    req.player,
                    MESSAGE_INFO_DESCR,
                    format!("You have found {reward_name}, but you have no room to take it."),
                )
                .log_refused();
            remove_item_any(world, reward_u64);
        }
    } else {
        world
            .lua_script_player_send_text_message(req.player, MESSAGE_INFO_DESCR, no_cap)
            .log_refused();
        remove_item_any(world, reward_u64);
    }
    true
}

fn type_weight(ty: &tfs_rust_content::otb::ItemType, count: Option<u16>) -> u32 {
    let n = u32::from(count.unwrap_or(1).max(1));
    ty.weight.saturating_mul(n)
}

fn remove_item_any(world: &mut GameWorld, item_u64: u64) {
    if let Some(iid) = world.resolve_item_u64(item_u64)
        && world.items.get(iid).and_then(|i| i.parent).is_none()
    {
        world.items.remove(iid);
        return;
    }
    world.lua_script_item_remove(item_u64, -1).log_refused();
}

fn chest_item_name(world: &GameWorld, item: Option<u64>) -> String {
    item.and_then(|u| world.resolve_item_u64(u))
        .and_then(|id| world.items.get(id))
        .and_then(|i| {
            world
                .items_db
                .items
                .get(&i.item_type)
                .map(|t| t.name.clone())
        })
        .unwrap_or_default()
}

fn apply_reward_attrs(world: &mut GameWorld, item_u64: u64, spec: &QuestRewardSpec) {
    if let Some(iid) = world.resolve_item_u64(item_u64)
        && let Some(item) = world.items.get_mut(iid)
        && let Some(kind) = world.items_db.items.get(&item.item_type)
    {
        if kind.is_fluid_container() {
            // The row's count is how many, not what is in it: a cup without a liquid is empty.
            let liquid = spec.subtype.unwrap_or(0);
            item.set_fluid_type(liquid);
            item.count = liquid;
        }
        if let Some(charges) = spec.charges {
            item.set_charges(charges);
            if kind.is_rune() {
                item.count = charges.max(1);
            }
        }
    }
    if let Some(text) = &spec.text
        && let Some(iid) = world.resolve_item_u64(item_u64)
        && let Some(item) = world.items.get_mut(iid)
    {
        item.set_text(text.clone());
    }
    if let Some(key) = spec.keynumber {
        world
            .lua_script_set_custom_attribute(item_u64, remere_attr::KEYNUMBER.to_string(), key)
            .log_refused();
    }
}

/// `Position:moveUpstairs` — `data/lib/core/position.lua`.
fn move_upstairs(world: &GameWorld, pos: Position) -> Position {
    if pos.z == 0 {
        return pos;
    }
    let z = pos.z - 1;
    let south = offset(pos.x, pos.y, 0, 1);
    if tile_walkable_lua(world, south.0, south.1, z) {
        return Position::new(south.0, south.1, z);
    }
    // NORTH..NORTHEAST; SOUTH iteration tries WEST (pack loop).
    const DIRS: [(i32, i32); 8] = [
        (0, -1),
        (1, 0),
        (-1, 0), // SOUTH → WEST
        (-1, 0),
        (-1, 1),
        (1, 1),
        (-1, -1),
        (1, -1),
    ];
    for (dx, dy) in DIRS {
        let (x, y) = offset(pos.x, pos.y, dx, dy);
        if tile_walkable_lua(world, x, y, z) {
            return Position::new(x, y, z);
        }
    }
    Position::new(south.0, south.1, z)
}

fn offset(x: u16, y: u16, dx: i32, dy: i32) -> (u16, u16) {
    ((i32::from(x) + dx) as u16, (i32::from(y) + dy) as u16)
}

/// `Tile.isWalkable` — `data/lib/core/tile.lua`.
fn tile_walkable_lua(world: &GameWorld, x: u16, y: u16, z: u8) -> bool {
    let pos = Position { x, y, z };
    let Some(tile) = world.map.get_tile(pos) else {
        return false;
    };
    let body = tile.body();
    let Some(gt) = body.ground else {
        return false;
    };
    if world
        .items_db
        .items
        .get(&gt)
        .is_some_and(|t| t.block_solid())
    {
        return false;
    }
    for &iid in body.top_items().iter().chain(body.down_items().iter()) {
        let Some(item) = world.items.get(iid) else {
            continue;
        };
        let Some(ty) = world.items_db.items.get(&item.item_type) else {
            continue;
        };
        if ty.is_magic_field() {
            continue;
        }
        if ty.moveable() {
            continue;
        }
        if ty.block_solid() {
            return false;
        }
    }
    true
}

#[cfg(test)]
#[path = "tool_use_tests.rs"]
mod tests;
