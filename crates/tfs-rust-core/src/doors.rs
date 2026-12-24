//! Door and key use + quest/level door step — pack `doors.lua` / `closing_doors.lua` / `level_doors.lua`.
//!
//! ID tables: `data/defs/doors.lua`. Mechanics stay native.
//!
//! C++ reference: TFS `doors.lua` onUse; 772 `UseKeyDoor` / `UseChangeObject` /
//! `ClearField` (`moveuse.cc`); `SeparationEvent` on open quest/level doors.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use tfs_rust_common::ItemTypeId;

use mlua::{Lua, Value};
use tfs_rust_common::Position;
use tfs_rust_common::remere_attr;
use tfs_rust_common::{ScriptContext, ScriptThing};
use tfs_rust_content::known_fields::FieldCheck;

use crate::creature::CreatureKind;
use crate::event_dispatcher::TileMoveEventItem;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::attributes::CustomAttrValue;
use crate::refused::LogRefused;
use tfs_rust_lua::ScriptResult;

const MESSAGE_INFO_DESCR: u8 = 0x16;
const MESSAGE_STATUS_SMALL: u8 = 0x17;
const MESSAGE_EVENT_ADVANCE: u8 = 0x13;

/// Every field of `data/defs/doors.lua`.
const FIELDS: &[&str] = &[
    "schema",
    "keys",
    "open",
    "closed",
    "locked",
    "openExtra",
    "closedExtra",
    "nameDoor",
    "openQuest",
    "closedQuest",
    "openLevel",
    "closedLevel",
    "changeTarget",
    "keyTarget",
];

/// Boot-time door/key sprite sets from `data/defs/doors.lua`.
#[derive(Clone, Debug, Default)]
pub struct DoorIdTables {
    pub keys: HashSet<u16>,
    pub open: HashSet<u16>,
    pub closed: HashSet<u16>,
    pub locked: HashSet<u16>,
    pub open_extra: HashSet<u16>,
    pub closed_extra: HashSet<u16>,
    /// 7.72 `NameDoor` types (`objects.srv`) → `NamedoorTarget`.
    pub name_door: HashMap<u16, u16>,
    pub open_quest: HashSet<u16>,
    pub closed_quest: HashSet<u16>,
    pub open_level: HashSet<u16>,
    pub closed_level: HashSet<u16>,
    /// 7.72 `ChangeTarget` where it is not `id ± 1`.
    pub change_target: HashMap<u16, u16>,
    /// 7.72 `KeydoorTarget` where it is not the usual `+2` / `-1` / `-2`.
    pub key_target: HashMap<u16, u16>,
}

impl DoorIdTables {
    fn is_open_toggle(&self, id: u16) -> bool {
        self.open.contains(&id) || self.open_extra.contains(&id)
    }

    fn is_closed_toggle(&self, id: u16) -> bool {
        self.closed.contains(&id) || self.closed_extra.contains(&id)
    }

    pub(crate) fn is_name_door(&self, id: u16) -> bool {
        self.name_door.contains_key(&id)
    }

    /// 7.72 `KeyDoor` flag (`objects.srv`): exactly the types with a `KeydoorTarget`,
    /// kept in the `open` / `closed` / `locked` tables (passthroughs sit in the extras).
    fn is_key_door(&self, id: u16) -> bool {
        self.open.contains(&id) || self.closed.contains(&id) || self.locked.contains(&id)
    }
}

/// Load `data/defs/doors.lua`. Missing/invalid → empty sets.
pub fn load_from_data_dir(data_dir: &Path) -> DoorIdTables {
    load_table(&data_dir.join("defs/doors.lua"))
}

/// As [`load_from_data_dir`], from one file (a layer may replace the shipped one).
pub fn load_table(path: &Path) -> DoorIdTables {
    match load_from_file(path) {
        Ok(tables) => {
            tracing::info!(
                file = %path.display(),
                keys = tables.keys.len(),
                "loaded door id tables"
            );
            tables
        }
        Err(e) => {
            tracing::warn!(file = %path.display(), error = %e, "door id tables not loaded");
            DoorIdTables::default()
        }
    }
}

fn load_from_file(path: &Path) -> ScriptResult<DoorIdTables> {
    let chunk = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let lua = Lua::new();
    let value: Value = lua
        .load(&chunk)
        .set_name(path.display().to_string())
        .eval()
        .map_err(|e| e.to_string())?;
    let Value::Table(root) = value else {
        return Err("doors.lua must return a table".into());
    };
    let mut check = FieldCheck::default();
    check.record(&root, "", FIELDS);
    check.warn(&path.display().to_string());
    Ok(DoorIdTables {
        keys: parse_id_set(&root, "keys")?,
        open: parse_id_set(&root, "open")?,
        closed: parse_id_set(&root, "closed")?,
        locked: parse_id_set(&root, "locked")?,
        open_extra: parse_id_set(&root, "openExtra")?,
        closed_extra: parse_id_set(&root, "closedExtra")?,
        name_door: parse_id_map(&root, "nameDoor")?,
        open_quest: parse_id_set(&root, "openQuest")?,
        closed_quest: parse_id_set(&root, "closedQuest")?,
        open_level: parse_id_set(&root, "openLevel")?,
        closed_level: parse_id_set(&root, "closedLevel")?,
        change_target: parse_id_map(&root, "changeTarget")?,
        key_target: parse_id_map(&root, "keyTarget")?,
    })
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
        if let (Some(from), Some(to)) = (value_as_u16(&k), value_as_u16(&v)) {
            out.insert(from, to);
        }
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

/// Pack `doors.lua` onUse. Returns `true` when the use is consumed.
pub fn try_use(world: &mut GameWorld, cid: CreatureId, item_id: ItemId, to: Position) -> bool {
    let Some(item_type) = world.items.get(item_id).map(|i| i.item_type) else {
        return false;
    };
    use_door(world, cid, item_id, item_type, to)
}

fn use_door(
    world: &mut GameWorld,
    cid: CreatureId,
    item_id: ItemId,
    item_type: ItemTypeId,
    to: Position,
) -> bool {
    // 7.72 `Use` tries `NAMEDOOR` before level and quest doors (`operate.c:1695`).
    if let Some(&target) = world.door_ids.name_door.get(&item_type.get()) {
        return use_name_door(world, cid, item_id, ItemTypeId(target));
    }
    if world.door_ids.closed_quest.contains(&item_type.get()) {
        return use_quest_door(world, cid, item_id, item_type, to);
    }
    if world.door_ids.closed_level.contains(&item_type.get()) {
        return use_level_door(world, cid, item_id, item_type, to);
    }
    if world.door_ids.locked.contains(&item_type.get()) {
        send_text(world, cid, MESSAGE_INFO_DESCR, "It is locked.");
        return true;
    }
    let usual = if world.door_ids.is_open_toggle(item_type.get()) {
        item_type.saturating_sub(1)
    } else if world.door_ids.is_closed_toggle(item_type.get()) {
        item_type.saturating_add(1)
    } else {
        return false;
    };
    let to_type = ItemTypeId(change_target(world, item_type, usual.get()));
    use_change_object(world, item_id, item_type, to_type);
    true
}

/// 7.72 `UseChangeObject` (`moveuse.c:1603-1621`): an object turning from passable into
/// `UNPASS` clears its field first; the `UNLAY` arm runs in `transform_item`.
fn use_change_object(
    world: &mut GameWorld,
    item_id: ItemId,
    item_type: ItemTypeId,
    to_type: ItemTypeId,
) {
    if !world.items_db.is_unpassable(item_type) && world.items_db.is_unpassable(to_type) {
        world.clear_field(item_id, None);
    }
    transform(world, item_id, to_type);
}

/// 7.72 `ChangeTarget` of a door used by hand (`objects.srv`); `usual` is `id ± 1`.
fn change_target(world: &GameWorld, item_type: ItemTypeId, usual: u16) -> u16 {
    world
        .door_ids
        .change_target
        .get(&item_type.get())
        .copied()
        .unwrap_or(usual)
}

/// 7.72 `UseNameDoor` (`moveuse.c:1470-1506`): refuse with `NOTACCESSIBLE` unless the
/// player may open it, clear the field when the target is `UNPASS`, then change the door.
fn use_name_door(
    world: &mut GameWorld,
    cid: CreatureId,
    item_id: ItemId,
    target: ItemTypeId,
) -> bool {
    if !name_door_allowed(world, cid, item_id) {
        send_text(world, cid, MESSAGE_STATUS_SMALL, "Sorry, not possible.");
        return true;
    }
    if world.items_db.is_unpassable(target) {
        world.clear_field(item_id, None);
    }
    transform(world, item_id, target);
    true
}

/// `UseNameDoor` (`moveuse.cc:2034`): owner, `OPEN_NAMEDOORS`, or `MayOpenDoor`.
///
/// `OPEN_NAMEDOORS` is the pack `canedithouses` flag.
pub(crate) fn name_door_allowed(world: &GameWorld, cid: CreatureId, item_id: ItemId) -> bool {
    let Some(pos) = item_tile(world, item_id) else {
        return false;
    };
    let Some(house_id) = house_id_at(world, pos) else {
        return false;
    };
    let Some(player) = world.creatures.player(cid) else {
        return false;
    };
    if world
        .houses
        .houses
        .get(&house_id)
        .and_then(|a| a.owner_guid)
        == Some(player.guid)
    {
        return true;
    }
    if world.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_CAN_EDIT_HOUSES) {
        return true;
    }
    let guild = (!player.social.guild_name.is_empty()).then_some((
        player.social.guild_rank.as_str(),
        player.social.guild_name.as_str(),
    ));
    let text = world.items.get(item_id).map_or("", |i| i.text());
    crate::house::door_text_allows(text, &player.base.name, guild)
}

fn item_tile(world: &GameWorld, item_id: ItemId) -> Option<Position> {
    match world.items.get(item_id)?.parent {
        Some(crate::cylinder::Cylinder::Tile { pos }) => Some(pos),
        _ => None,
    }
}

fn house_id_at(world: &GameWorld, pos: Position) -> Option<u32> {
    match world.map.get_tile(pos)? {
        crate::tile::Tile::House(h) if h.house_id != 0 => Some(h.house_id),
        crate::tile::Tile::Normal(_) | crate::tile::Tile::House(_) => None,
    }
}

fn use_quest_door(
    world: &mut GameWorld,
    cid: CreatureId,
    item_id: ItemId,
    item_type: ItemTypeId,
    to: Position,
) -> bool {
    // 772 `UseQuestDoor` (`moveuse.cc:2108-2113`): refuse when
    // `GetQuestValue(DoorQuestNumber) != DoorQuestValue`. Quest values the player never
    // set read 0 (zeroed array), so read them through the 772 reader, not Lua's -1.
    let quest_value = custom_i32(world, item_id, remere_attr::DOORQUESTVALUE).unwrap_or(0);
    let quest_number = custom_i32(world, item_id, remere_attr::DOORQUESTNUMBER).unwrap_or(0);
    let stored = world.player_quest_value_772(cid, quest_number as u32);
    // No rights bypass: gamemasters are refused too (`moveuse.c:1554`).
    if stored == quest_value {
        transform(world, item_id, item_type.saturating_add(1));
        teleport(world, cid, to, true);
    } else {
        let text = door_denial_text(
            world,
            item_type.get(),
            "The door seems to be sealed against unwanted intruders",
        );
        send_text(world, cid, MESSAGE_INFO_DESCR, &text);
    }
    true
}

/// 772 `UseQuestDoor` / `UseLevelDoor` deny with `"%s.", GetInfo(Door)`
/// (`moveuse.cc:2075`, `:2111`), and `GetInfo` is the door type's description
/// (`info.cc:95-101`). Stock types carry the texts used as fallback here
/// (`objects.srv` 1642/1644 and 1646/1648). Audit P5.
fn door_denial_text(world: &GameWorld, door_type: u16, fallback: &str) -> String {
    let desc = world
        .items_db
        .items
        .get(&ItemTypeId(door_type))
        .map(|t| t.description.trim())
        .filter(|d| !d.is_empty())
        .unwrap_or(fallback);
    format!("{}.", desc.trim_end_matches('.'))
}

fn use_level_door(
    world: &mut GameWorld,
    cid: CreatureId,
    item_id: ItemId,
    item_type: ItemTypeId,
    to: Position,
) -> bool {
    // 772 `UseLevelDoor` (`moveuse.c:1524`): level only, no rights bypass for gamemasters.
    let door_level = custom_i32(world, item_id, remere_attr::DOORLEVEL);
    let ok = door_level.is_some_and(|lvl| player_level(world, cid) as i32 >= lvl);
    if ok {
        transform(world, item_id, item_type.saturating_add(1));
        teleport(world, cid, to, true);
    } else {
        let text = door_denial_text(world, item_type.get(), "Only the worthy may pass");
        send_text(world, cid, MESSAGE_INFO_DESCR, &text);
    }
    true
}

/// 7.72 `UseKeyDoor` (`moveuse.c:1450`, reached for every key use-with, `operate.c:1694`).
/// `None` when `key_id` is no key. A target without the `KeyDoor` flag throws `NOTUSABLE`
/// ("You cannot use this object."); a missing or different number throws `NOKEYMATCH`
/// ("The key does not match."). The use's `RESULT` catch answers both.
pub(crate) fn use_key_772(
    world: &mut GameWorld,
    key_id: ItemId,
    target_item: Option<ItemId>,
    to: Position,
) -> Option<Result<(), crate::return_value::ReturnValue>> {
    let key_type = world.items.get(key_id).map(|i| i.item_type)?;
    if !world.door_ids.keys.contains(&key_type.get()) {
        return None;
    }
    let door = target_item
        .or_else(|| top_item_at(world, to))
        .and_then(|id| {
            let ty = world.items.get(id)?.item_type;
            world.door_ids.is_key_door(ty.get()).then_some((id, ty))
        });
    let Some((door_id, door_type)) = door else {
        return Some(Err(crate::return_value::ReturnValue::CannotUseThisObject));
    };
    let hole = custom_i32(world, door_id, remere_attr::KEYHOLENUMBER).unwrap_or(0);
    let key_n = world
        .items
        .get(key_id)
        .map_or(0, |k| i32::from(crate::item::look_772::key_number(k)));
    if hole == 0 || key_n == 0 || key_n != hole {
        return Some(Err(crate::return_value::ReturnValue::KeyDoesNotMatch));
    }
    let mut transform_to = door_type.saturating_add(2);
    if world.door_ids.open.contains(&door_type.get()) {
        transform_to = door_type.saturating_sub(2);
        world.clear_field(door_id, None);
    } else if world.door_ids.closed.contains(&door_type.get()) {
        transform_to = door_type.saturating_sub(1);
    }
    if let Some(&to) = world.door_ids.key_target.get(&door_type.get()) {
        transform_to = ItemTypeId(to);
    }
    transform(world, door_id, transform_to);
    Some(Ok(()))
}

/// 772 `SeparationEvent` (`moveuse.cc:2327`): a creature leaving a field with an open level
/// or quest door clears the field and closes the door while the creature still stands on it.
/// Returns `true` when `item_id` was such a door; the caller then runs no further
/// separation rules on that field.
pub(crate) fn close_on_separation(world: &mut GameWorld, cid: CreatureId, item_id: ItemId) -> bool {
    let Some(item_type) = world.items.get(item_id).map(|i| i.item_type) else {
        return false;
    };
    if !world.door_ids.open_level.contains(&item_type.get())
        && !world.door_ids.open_quest.contains(&item_type.get())
    {
        return false;
    }
    world.clear_field(item_id, Some(cid));
    transform(world, item_id, item_type.saturating_sub(1));
    true
}

/// 7.72 `SeparationEvent` (`moveuse.cc:2327`) for a creature about to leave `from`: the
/// first open level or quest door on the field closes behind it.
pub(crate) fn close_doors_on_separation(world: &mut GameWorld, cid: CreatureId, from: Position) {
    for item in world.tile_move_event_items(from) {
        if close_on_separation(world, cid, item.item_id) {
            break;
        }
    }
}

/// 7.72 `Delete` of a creature (`operate.c:1157`, via `~TCreature` → `DelOnMap`) runs the
/// same `SeparationEvent` as a step: logout, death or script removal on an open level or
/// quest door closes it and pushes the rest of the field (a death corpse) aside.
pub(crate) fn close_doors_on_removal(world: &mut GameWorld, cid: CreatureId, at: Position) {
    let on_field = world
        .map
        .get_tile(at)
        .is_some_and(|t| t.body().creatures().contains(&cid));
    if on_field {
        close_doors_on_separation(world, cid, at);
    }
}

/// Bounce under-level players on StepIn (open level doors close in `close_on_separation`).
pub fn on_creature_step(
    world: &mut GameWorld,
    cid: CreatureId,
    from: Position,
    step_in_items: &[TileMoveEventItem],
) {
    for item in step_in_items {
        if !world.door_ids.open_level.contains(&item.item_type.get()) {
            continue;
        }
        if !world.creatures.player(cid).is_some() {
            continue;
        }
        let door_level = custom_i32(world, item.item_id, remere_attr::DOORLEVEL).unwrap_or(0);
        if (player_level(world, cid) as i32) < door_level {
            send_text(
                world,
                cid,
                MESSAGE_EVENT_ADVANCE,
                "Only the worthy may pass.",
            );
            teleport(world, cid, from, true);
        }
    }
}

fn top_item_at(world: &GameWorld, pos: Position) -> Option<ItemId> {
    match world.tile_get_top_visible_thing(pos.x, pos.y, pos.z, None) {
        Some(ScriptThing::Item(sid)) => world.resolve_item_u64(sid),
        _ => None,
    }
}

fn custom_i32(world: &GameWorld, item_id: ItemId, key: &str) -> Option<i32> {
    let item = world.items.get(item_id)?;
    let val = item.attributes.as_deref()?.get_custom_attribute(key)?;
    match val {
        CustomAttrValue::Integer(i) => i32::try_from(*i).ok(),
        CustomAttrValue::Float(f) => Some(*f as i32),
        CustomAttrValue::None | CustomAttrValue::String(_) | CustomAttrValue::Boolean(_) => None,
    }
}

fn player_level(world: &GameWorld, cid: CreatureId) -> u32 {
    match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.level.max(0) as u32,
        _ => 0,
    }
}

fn transform(world: &mut GameWorld, item_id: ItemId, new_type: ItemTypeId) {
    world.transform_item(item_id, new_type, -1).log_refused();
}

fn teleport(world: &mut GameWorld, cid: CreatureId, dest: Position, push: bool) {
    world
        .teleport_creature(cid, dest.x, dest.y, dest.z, push)
        .log_refused();
}

fn send_text(world: &mut GameWorld, cid: CreatureId, class: u8, text: &str) {
    world
        .send_text_message_to(cid, class, text.into())
        .log_refused();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;
    use crate::test_support::{insert_player, minimal_world, pickup_item_type, test_player};
    use std::sync::Arc;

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

    #[test]
    fn denial_text_is_the_door_type_description() {
        let mut world = minimal_world();
        register_types(&mut world, &[1642]);
        if let Some(t) = Arc::get_mut(&mut world.items_db)
            .expect("unique items_db")
            .items
            .get_mut(&ItemTypeId(1642))
        {
            t.description = "This door is barred".into();
        }
        assert_eq!(
            door_denial_text(&world, 1642, "fallback"),
            "This door is barred."
        );
        assert_eq!(
            door_denial_text(&world, 9999, "Only the worthy may pass"),
            "Only the worthy may pass."
        );
    }

    #[test]
    fn load_door_ids_from_defs() {
        let tables = load_from_data_dir(&workspace_data());
        assert!(tables.keys.contains(&2972));
        assert!(tables.locked.contains(&1631));
        assert!(tables.closed.contains(&1629));
        assert!(tables.open.contains(&1630));
        assert!(tables.closed_quest.contains(&1642));
        assert!(tables.open_level.contains(&1647));
    }

    /// Every row of the 8.60 table: a closed door blocks, what it opens to does not, and no 7.72
    /// row is lost (the file replaces `data/defs/doors.lua`).
    #[test]
    fn doors_860_match_the_item_catalog() {
        use tfs_rust_common::ProtocolVersion;
        let data = workspace_data();
        let base = load_from_data_dir(&data);
        let doors = load_table(&data.join("versions/860/defs/doors.lua"));
        let db = tfs_rust_content::items::ItemDatabase::load_version(&data, ProtocolVersion::V860)
            .expect("items");
        let blocks = |id: u16| {
            assert!(db.items.contains_key(&ItemTypeId(id)), "{id} is no item");
            db.is_unpassable(ItemTypeId(id))
        };
        for (all, old) in [
            (&doors.keys, &base.keys),
            (&doors.open, &base.open),
            (&doors.closed, &base.closed),
            (&doors.locked, &base.locked),
            (&doors.open_extra, &base.open_extra),
            (&doors.closed_extra, &base.closed_extra),
            (&doors.open_quest, &base.open_quest),
            (&doors.closed_quest, &base.closed_quest),
            (&doors.open_level, &base.open_level),
            (&doors.closed_level, &base.closed_level),
        ] {
            assert!(old.is_subset(all));
        }
        let new = |all: &HashSet<u16>, old: &HashSet<u16>| -> Vec<u16> {
            all.difference(old).copied().collect()
        };
        for id in new(&doors.closed, &base.closed) {
            let open = doors.change_target.get(&id).copied().unwrap_or(id + 1);
            assert!(blocks(id) && !blocks(open), "{id}");
            assert!(doors.open.contains(&open), "{id}");
        }
        for id in new(&doors.locked, &base.locked) {
            let open = doors.key_target.get(&id).copied().unwrap_or(id + 2);
            assert!(blocks(id) && doors.open.contains(&open), "{id}");
        }
        for (closed, old, open) in [
            (&doors.closed_extra, &base.closed_extra, &doors.open_extra),
            (&doors.closed_quest, &base.closed_quest, &doors.open_quest),
            (&doors.closed_level, &base.closed_level, &doors.open_level),
        ] {
            for id in new(closed, old) {
                assert!(blocks(id) && !blocks(id + 1), "{id}");
                assert!(open.contains(&(id + 1)), "{id}");
            }
        }
        for (id, to) in &doors.name_door {
            if !base.name_door.contains_key(id) {
                assert_eq!(doors.name_door.get(to), Some(id));
                assert_ne!(blocks(*id), blocks(*to), "{id}");
            }
        }
    }

    #[test]
    fn doors_860_open_and_close_by_hand() {
        let mut world = minimal_world();
        world.door_ids = load_table(&workspace_data().join("versions/860/defs/doors.lua"));
        let at = Position::new(50, 50, 7);
        let cid = insert_player(&mut world, test_player("Door", at));
        for (closed, open) in [(5098, 5099), (6249, 6250), (7043, 27044), (9352, 9353)] {
            register_types(&mut world, &[closed, open]);
            let door = world.items.insert(Item::new_single(closed));
            for expected in [open, closed] {
                assert!(try_use(&mut world, cid, door, at));
                assert_eq!(world.items[door].item_type, ItemTypeId(expected));
            }
        }
    }

    #[test]
    fn locked_door_use_is_consumed() {
        let mut world = minimal_world();
        register_types(&mut world, &[1212]);
        world.door_ids.locked.insert(1212);
        let iid = world.items.insert(Item::new_single(1212));
        let cid = insert_player(&mut world, test_player("Lock", Position::new(50, 50, 7)));
        assert!(try_use(&mut world, cid, iid, Position::new(50, 50, 7)));
        assert_eq!(world.items.get(iid).unwrap().item_type, ItemTypeId(1212));
    }

    #[test]
    fn closed_door_transforms_open() {
        let mut world = minimal_world();
        register_types(&mut world, &[1210, 1211]);
        world.door_ids.closed.insert(1210);
        world.door_ids.open.insert(1211);
        let iid = world.items.insert(Item::new_single(1210));
        let cid = insert_player(&mut world, test_player("Open", Position::new(50, 50, 7)));
        assert!(try_use(&mut world, cid, iid, Position::new(50, 50, 7)));
        assert_eq!(world.items.get(iid).unwrap().item_type, ItemTypeId(1211));
    }

    #[test]
    fn matching_key_unlocks_locked_door() {
        let mut world = minimal_world();
        register_types(&mut world, &[2091, 1212, 1214]);
        world.door_ids.keys.insert(2091);
        world.door_ids.locked.insert(1212);
        world.door_ids.open.insert(1214);
        let mut key = Item::new_single(2091);
        key.attributes
            .get_or_insert_with(|| Box::new(crate::item::attributes::ItemAttributes::new()))
            .set_custom_attribute(remere_attr::KEYNUMBER, CustomAttrValue::Integer(42));
        let key_id = world.items.insert(key);
        let mut door = Item::new_single(1212);
        door.attributes
            .get_or_insert_with(|| Box::new(crate::item::attributes::ItemAttributes::new()))
            .set_custom_attribute(remere_attr::KEYHOLENUMBER, CustomAttrValue::Integer(42));
        let door_id = world.items.insert(door);
        let to = Position::new(50, 51, 7);
        assert_eq!(
            use_key_772(&mut world, key_id, Some(door_id), to),
            Some(Ok(()))
        );
        assert_eq!(
            world.items.get(door_id).unwrap().item_type,
            ItemTypeId(1214)
        );
    }

    fn house_door(world: &mut GameWorld, owner: Option<u32>, text: &str) -> (ItemId, CreatureId) {
        world.door_ids.name_door.insert(1210, 1211);
        world.door_ids.name_door.insert(1211, 1210);
        register_types(world, &[1210, 1211]);
        name_door_in_house(world, 1210, owner, text)
    }

    const GROUND: ItemTypeId = ItemTypeId(100);

    fn register_ground(world: &mut GameWorld) {
        Arc::get_mut(&mut world.items_db)
            .expect("unique items_db")
            .items
            .insert(
                GROUND,
                crate::test_support::synthetic_ground_item_type(GROUND, 100),
            );
    }

    /// House tile at (10,10,7) holding `door_type`, with player Alice (guid 1) on (10,11,7).
    fn name_door_in_house(
        world: &mut GameWorld,
        door_type: u16,
        owner: Option<u32>,
        text: &str,
    ) -> (ItemId, CreatureId) {
        use crate::cylinder::Cylinder;
        use crate::tile::{HouseTile, Tile, TileBody};
        use tfs_rust_common::enums::ZoneType;
        let pos = Position::new(10, 10, 7);
        register_ground(world);
        world.map.insert_tile(
            pos,
            Tile::House(HouseTile {
                inner: TileBody {
                    ground: Some(GROUND),
                    ground_item: None,
                    stacks: None,
                    flags: 0,
                    zone: ZoneType::Normal,
                },
                house_id: 7,
            }),
        );
        if let Some(guid) = owner {
            world
                .houses
                .set_owner(7, tfs_rust_common::PlayerGuid::new(guid));
        }
        let mut door = Item::new_single(door_type);
        door.parent = Some(Cylinder::Tile { pos });
        if !text.is_empty() {
            door.set_text(text);
        }
        let door_id = world.items.insert(door);
        world
            .internal_add_item_to_tile(pos, door_id, crate::cylinder::CylinderFlags::NO_LIMIT)
            .expect("door");
        let cid = insert_player(world, test_player("Alice", Position::new(10, 11, 7)));
        (door_id, cid)
    }

    /// Give `ids` 772 field priority `order` (always-on-top: 2 = Bottom, 3 = Top).
    fn set_on_top(world: &mut GameWorld, ids: &[u16], order: u8) {
        let db = Arc::get_mut(&mut world.items_db).expect("unique items_db");
        for &id in ids {
            if let Some(t) = db.items.get_mut(&ItemTypeId(id)) {
                t.flags |= 1 << 13; // FLAG_ALWAYSONTOP
                t.always_on_top_order = order;
            }
        }
    }

    fn data_door_world() -> GameWorld {
        let mut world = minimal_world();
        world.door_ids = load_from_data_dir(&workspace_data());
        world
    }

    /// `UseNameDoor` (`moveuse.c:1470-1506`): the owner opens 5082 to its `NamedoorTarget`.
    #[test]
    fn name_door_5082_owner_opens_to_1639() {
        let mut world = data_door_world();
        register_types(&mut world, &[5082, 1639]);
        let (door_id, cid) = name_door_in_house(&mut world, 5082, Some(1), "");
        assert!(world.house_door_can_use_or_deny(cid, door_id).is_ok());
        assert!(try_use(&mut world, cid, door_id, Position::new(10, 10, 7)));
        assert_eq!(
            world.items.get(door_id).unwrap().item_type,
            ItemTypeId(1639)
        );
    }

    /// `UseNameDoor` throws `NOTACCESSIBLE` for a player who is neither owner nor listed.
    #[test]
    fn name_door_5082_stranger_is_refused() {
        let mut world = data_door_world();
        register_types(&mut world, &[5082, 1639]);
        if let Some(t) = Arc::get_mut(&mut world.items_db)
            .expect("unique items_db")
            .items
            .get_mut(&ItemTypeId(5082))
        {
            t.type_tag = tfs_rust_content::items::ITEM_TYPE_DOOR;
        }
        let (door_id, cid) = name_door_in_house(&mut world, 5082, Some(99), "bob\n");
        let refusal = world.house_door_can_use_or_deny(cid, door_id);
        assert_eq!(refusal, Err(crate::return_value::ReturnValue::NotPossible));
        assert_eq!(
            crate::return_value::ReturnValue::NotPossible.description(),
            "Sorry, not possible."
        );
        assert!(try_use(&mut world, cid, door_id, Position::new(10, 10, 7)));
        assert_eq!(
            world.items.get(door_id).unwrap().item_type,
            ItemTypeId(5082)
        );
    }

    /// Closing 2339 to the `UNPASS` 2338 runs `ClearField` first (`moveuse.c:1504`).
    #[test]
    fn closing_name_door_2339_clears_the_field() {
        let mut world = data_door_world();
        register_types(&mut world, &[2338, 2339]);
        set_on_top(&mut world, &[2338, 2339], 2);
        if let Some(t) = Arc::get_mut(&mut world.items_db)
            .expect("unique items_db")
            .items
            .get_mut(&ItemTypeId(2338))
        {
            t.block_solid_override = Some(true);
        }
        let (door_id, cid) = name_door_in_house(&mut world, 2339, Some(1), "");
        let door_pos = Position::new(10, 10, 7);
        let east = Position::new(11, 10, 7);
        crate::test_support::ensure_walkable_tile(&mut world.map, east, GROUND);
        let guest = insert_player(&mut world, test_player("Guest", door_pos));
        world.map.register_creature_at(door_pos, guest);

        assert!(try_use(&mut world, cid, door_id, door_pos));
        assert_eq!(
            world.items.get(door_id).unwrap().item_type,
            ItemTypeId(2338)
        );
        assert_eq!(world.creatures.get(guest).unwrap().position(), east);
    }

    /// `UseChangeObject` (`moveuse.c:1615`): closing the passable 2337 into the `UNPASS`
    /// 2336 clears the field first, so a player standing on it is pushed east.
    #[test]
    fn closing_passthrough_2337_pushes_the_player_off() {
        use crate::cylinder::CylinderFlags;
        let mut world = data_door_world();
        register_ground(&mut world);
        register_types(&mut world, &[2336, 2337]);
        set_on_top(&mut world, &[2336, 2337], 2);
        if let Some(t) = Arc::get_mut(&mut world.items_db)
            .expect("unique items_db")
            .items
            .get_mut(&ItemTypeId(2336))
        {
            t.block_solid_override = Some(true);
        }
        let pos = Position::new(30, 30, 7);
        let east = Position::new(31, 30, 7);
        for p in [pos, east] {
            crate::test_support::ensure_walkable_tile(&mut world.map, p, GROUND);
        }
        let table = world.items.insert(Item::new_single(2337));
        world
            .internal_add_item_to_tile(pos, table, CylinderFlags::NO_LIMIT)
            .expect("passthrough");
        let stander = insert_player(&mut world, test_player("Stander", pos));
        world.map.register_creature_at(pos, stander);
        let user = insert_player(&mut world, test_player("User", Position::new(30, 31, 7)));

        assert!(try_use(&mut world, user, table, pos));
        assert_eq!(world.items.get(table).unwrap().item_type, ItemTypeId(2336));
        assert_eq!(world.creatures.get(stander).unwrap().position(), east);
    }

    /// Open quest door 1643 at (20,20,7) with the player standing in it; east is free.
    fn player_in_open_quest_door(world: &mut GameWorld) -> (ItemId, CreatureId) {
        use crate::cylinder::CylinderFlags;
        register_ground(world);
        register_types(world, &[1642, 1643, 4240]);
        set_on_top(world, &[1642, 1643], 3);
        let door_pos = Position::new(20, 20, 7);
        for p in [door_pos, Position::new(21, 20, 7)] {
            crate::test_support::ensure_walkable_tile(&mut world.map, p, GROUND);
        }
        let door_id = world.items.insert(Item::new_single(1643));
        world
            .internal_add_item_to_tile(door_pos, door_id, CylinderFlags::NO_LIMIT)
            .expect("door");
        let cid = insert_player(world, {
            let mut p = test_player("Leaver", door_pos);
            p.exact_lethal_blow = false;
            p
        });
        world.map.register_creature_at(door_pos, cid);
        (door_id, cid)
    }

    /// `~TCreature` → `Delete` → `SeparationEvent` (`operate.c:1157`): logging out in an
    /// open quest door closes it.
    #[test]
    fn logout_in_open_quest_door_closes_it() {
        let mut world = data_door_world();
        let (door_id, cid) = player_in_open_quest_door(&mut world);
        world.remove_creature(cid);
        assert_eq!(
            world.items.get(door_id).unwrap().item_type,
            ItemTypeId(1642)
        );
    }

    /// Death lays the corpse first (`crmain.c:449`); the removal then closes the door and
    /// `ClearField` pushes the corpse east.
    #[test]
    fn death_in_open_quest_door_closes_it_and_pushes_the_corpse() {
        let mut world = data_door_world();
        let (door_id, cid) = player_in_open_quest_door(&mut world);
        world.apply_creature_death(cid);
        assert_eq!(
            world.items.get(door_id).unwrap().item_type,
            ItemTypeId(1642)
        );
        let corpse = world
            .items
            .iter()
            .find(|(_, i)| i.item_type == ItemTypeId(4240))
            .map(|(_, i)| i.parent);
        assert_eq!(
            corpse,
            Some(Some(crate::cylinder::Cylinder::Tile {
                pos: Position::new(21, 20, 7)
            }))
        );
    }

    #[test]
    fn house_door_stranger_cannot_toggle() {
        let mut world = minimal_world();
        let (door_id, cid) = house_door(&mut world, Some(99), "");
        assert!(try_use(&mut world, cid, door_id, Position::new(10, 10, 7)));
        assert_eq!(
            world.items.get(door_id).unwrap().item_type,
            ItemTypeId(1210)
        );
    }

    #[test]
    fn house_door_owner_and_named_guest_can_toggle() {
        let mut world = minimal_world();
        let (door_id, cid) = house_door(&mut world, Some(1), "");
        assert!(try_use(&mut world, cid, door_id, Position::new(10, 10, 7)));
        assert_eq!(
            world.items.get(door_id).unwrap().item_type,
            ItemTypeId(1211)
        );

        let mut world = minimal_world();
        let (door_id, cid) = house_door(&mut world, Some(99), "alice");
        assert!(try_use(&mut world, cid, door_id, Position::new(10, 10, 7)));
        assert_eq!(
            world.items.get(door_id).unwrap().item_type,
            ItemTypeId(1211)
        );
    }

    fn got_text(world: &GameWorld, conn: tfs_rust_common::ConnId, text: &str) -> bool {
        world.sessions.outgoing.get(&conn).is_some_and(|pkts| {
            pkts.iter()
                .any(|p| p.windows(text.len()).any(|w| w == text.as_bytes()))
        })
    }

    /// Account type 4 gamemaster (group with access) at level 1 in front of `door_type`.
    fn gm_before_door(
        world: &mut GameWorld,
        door_type: u16,
        attr: &str,
        value: i64,
    ) -> (ItemId, CreatureId) {
        const GM_GROUP: u16 = 6;
        std::sync::Arc::make_mut(&mut world.groups).groups.insert(
            GM_GROUP,
            tfs_rust_content::groups::Group {
                id: GM_GROUP,
                name: "gamemaster".into(),
                access: true,
                max_depot_items: 0,
                max_vip_entries: 0,
                flags: HashMap::new(),
            },
        );
        register_types(world, &[door_type, door_type + 1]);
        if let Some(t) = Arc::get_mut(&mut world.items_db)
            .expect("unique items_db")
            .items
            .get_mut(&ItemTypeId(door_type))
        {
            t.description = "Only the worthy may pass".into();
        }
        let mut door = Item::new_single(door_type);
        door.attributes
            .get_or_insert_with(|| Box::new(crate::item::attributes::ItemAttributes::new()))
            .set_custom_attribute(attr, CustomAttrValue::Integer(value));
        let door_id = world.items.insert(door);
        let mut gm = test_player("Gm", Position::new(50, 50, 7));
        gm.group_id = GM_GROUP;
        gm.account_type = 4;
        gm.level = 1;
        let cid =
            crate::test_support::insert_spectator_player(world, tfs_rust_common::ConnId(1), gm);
        world.sessions.outgoing.clear();
        (door_id, cid)
    }

    /// `UseLevelDoor` (`moveuse.c:1524`) has no rights check: a gamemaster below the
    /// level gets the door description.
    #[test]
    fn gamemaster_below_level_is_refused_by_level_door() {
        let mut world = data_door_world();
        let (door_id, cid) = gm_before_door(&mut world, 1646, remere_attr::DOORLEVEL, 50);
        assert!(try_use(&mut world, cid, door_id, Position::new(50, 51, 7)));
        assert_eq!(
            world.items.get(door_id).unwrap().item_type,
            ItemTypeId(1646)
        );
        assert!(got_text(
            &world,
            tfs_rust_common::ConnId(1),
            "Only the worthy may pass."
        ));
    }

    /// `UseQuestDoor` (`moveuse.c:1554`) has no rights check either.
    #[test]
    fn gamemaster_without_quest_value_is_refused_by_quest_door() {
        let mut world = data_door_world();
        let (door_id, cid) = gm_before_door(&mut world, 1642, remere_attr::DOORQUESTVALUE, 1);
        assert!(try_use(&mut world, cid, door_id, Position::new(50, 51, 7)));
        assert_eq!(
            world.items.get(door_id).unwrap().item_type,
            ItemTypeId(1642)
        );
        assert!(got_text(
            &world,
            tfs_rust_common::ConnId(1),
            "Only the worthy may pass."
        ));
    }

    fn numbered(type_id: u16, attr: &str, n: i64) -> Item {
        let mut item = Item::new_single(type_id);
        item.attributes
            .get_or_insert_with(|| Box::new(crate::item::attributes::ItemAttributes::new()))
            .set_custom_attribute(attr, CustomAttrValue::Integer(n));
        item
    }

    /// `UseKeyDoor` (`moveuse.c:1450`) throws `NOTUSABLE` on anything without the
    /// `KeyDoor` flag: a wall, a quest door, the 2335 passthrough.
    #[test]
    fn key_on_non_key_door_cannot_be_used() {
        use crate::return_value::ReturnValue;
        let mut world = data_door_world();
        register_types(&mut world, &[2967, 1100, 1642, 2335, 1629]);
        let key = world
            .items
            .insert(numbered(2967, remere_attr::KEYNUMBER, 42));
        let to = Position::new(50, 51, 7);
        for target in [1100, 1642, 2335] {
            let target = world.items.insert(Item::new_single(target));
            assert_eq!(
                use_key_772(&mut world, key, Some(target), to),
                Some(Err(ReturnValue::CannotUseThisObject))
            );
        }
        assert_eq!(
            ReturnValue::CannotUseThisObject.description(),
            "You cannot use this object."
        );
        let door = world
            .items
            .insert(numbered(1629, remere_attr::KEYHOLENUMBER, 7));
        assert_eq!(
            use_key_772(&mut world, key, Some(door), to),
            Some(Err(ReturnValue::KeyDoesNotMatch))
        );
        assert_eq!(world.items.get(door).unwrap().item_type, ItemTypeId(1629));
    }
}
