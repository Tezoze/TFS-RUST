//! MoveEvent registry — revscript StepIn/StepOut/AddItem (and optional Equip).
//!
//! Field DoT and equip abilities are native (`is_magic_field` / `ItemAbilities`),
//! not XML `function=` bindings. C++ reference: `src/movement.cpp` `MoveEvents`,
//! `MoveEvent::fireEquip` / `executeStep`, `executeAddRemItem`,
//! `MoveEvents::registerLuaEvent`, `MoveEvents::getEvent(Item*)`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use crate::runtime::{CallbackRef, LuaError, LuaRuntime, PendingMoveEvent};

/// `MoveEvent_t` — `movement.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MoveEventKind {
    Equip,
    DeEquip,
    AddItem,
    RemoveItem,
    /// `MOVE_EVENT_ADD_ITEM_ITEMTILE` — sibling tile item, not the moved item.
    AddItemItemTile,
    /// `MOVE_EVENT_REMOVE_ITEM_ITEMTILE` — sibling tile item, not the moved item.
    RemoveItemItemTile,
    StepIn,
    StepOut,
}

impl MoveEventKind {
    /// Parse `:type("stepin")` / XML `@event` names (case-insensitive).
    pub fn from_type_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "equip" => Some(Self::Equip),
            "deequip" => Some(Self::DeEquip),
            "additem" => Some(Self::AddItem),
            "removeitem" => Some(Self::RemoveItem),
            "stepin" => Some(Self::StepIn),
            "stepout" => Some(Self::StepOut),
            _ => None,
        }
    }

    /// TFS `registerLuaEvent` `:tileItem(true)` remap — `movement.cpp:243-255`.
    ///
    /// Only AddItem/RemoveItem change bucket; StepIn/Out keep their kind (TFS no-op).
    pub fn with_tile_item(self, tile_item: bool) -> Self {
        if !tile_item {
            return self;
        }
        match self {
            Self::AddItem => Self::AddItemItemTile,
            Self::RemoveItem => Self::RemoveItemItemTile,
            other => other,
        }
    }

    /// Lua callback field on the pending `MoveEvent` table (`compat.lua` `__newindex`).
    pub fn script_callback_field(self) -> &'static str {
        match self {
            Self::StepIn => "onStepIn",
            Self::StepOut => "onStepOut",
            Self::Equip => "onEquip",
            Self::DeEquip => "onDeEquip",
            Self::AddItem | Self::AddItemItemTile => "onAddItem",
            Self::RemoveItem | Self::RemoveItemItemTile => "onRemoveItem",
        }
    }
}

#[derive(Debug)]
pub struct MoveEventEntry {
    pub kind: MoveEventKind,
    pub item_id: u16,
    pub slot_mask: u32,
    pub req_level: u32,
    pub callback: CallbackRef,
}

/// Action-id keyed step/equip events (`MoveEvents::actionIdMap`).
#[derive(Debug)]
pub struct MoveEventAidEntry {
    pub kind: MoveEventKind,
    pub action_id: u16,
    pub slot_mask: u32,
    pub req_level: u32,
    pub callback: CallbackRef,
}

/// Unique-id keyed step/equip events (`MoveEvents::uniqueIdMap`).
#[derive(Debug)]
pub struct MoveEventUidEntry {
    pub kind: MoveEventKind,
    pub unique_id: u16,
    pub slot_mask: u32,
    pub req_level: u32,
    pub callback: CallbackRef,
}

/// Revscript MoveEvent definition drained from `MoveEvent():register()`.
///
/// C++ reference: `movement.h` `MoveEvent` — item/action id ranges + script callback.
#[derive(Debug)]
pub struct MoveEventDef {
    pub kind: MoveEventKind,
    pub item_ids: Vec<u16>,
    pub action_ids: Vec<u16>,
    pub unique_ids: Vec<u16>,
    pub slot_mask: u32,
    pub req_level: u32,
    pub callback: Option<Arc<mlua::RegistryKey>>,
    /// From the operator's own folder: it takes its ids from shipped scripts.
    pub own: bool,
}

impl From<PendingMoveEvent> for MoveEventDef {
    fn from(pending: PendingMoveEvent) -> Self {
        Self {
            kind: pending.kind,
            item_ids: pending.item_ids,
            action_ids: pending.action_ids,
            unique_ids: pending.unique_ids,
            slot_mask: pending.slot_mask,
            req_level: pending.req_level,
            callback: pending.callback.map(Arc::new),
            own: false,
        }
    }
}

/// Registry of move-event callbacks keyed by `(kind, item_id)` (and aid map).
#[derive(Debug, Default)]
pub struct MoveEventsRegistry {
    by_item: HashMap<(MoveEventKind, u16), MoveEventEntry>,
    by_aid: HashMap<(MoveEventKind, u16), MoveEventAidEntry>,
    by_uid: HashMap<(MoveEventKind, u16), MoveEventUidEntry>,
}

impl MoveEventsRegistry {
    pub fn get(&self, kind: MoveEventKind, item_id: u16) -> Option<&MoveEventEntry> {
        self.by_item.get(&(kind, item_id))
    }

    pub fn get_by_aid(&self, kind: MoveEventKind, action_id: u16) -> Option<&MoveEventAidEntry> {
        self.by_aid.get(&(kind, action_id))
    }

    pub fn get_by_uid(&self, kind: MoveEventKind, unique_id: u16) -> Option<&MoveEventUidEntry> {
        self.by_uid.get(&(kind, unique_id))
    }

    /// O(1) `itemIdMap` membership for this event kind.
    #[inline]
    pub fn has_item_id(&self, kind: MoveEventKind, item_type: u16) -> bool {
        self.by_item.contains_key(&(kind, item_type))
    }

    /// O(1) `actionIdMap` membership for this event kind.
    #[inline]
    pub fn has_aid(&self, kind: MoveEventKind, action_id: u16) -> bool {
        self.by_aid.contains_key(&(kind, action_id))
    }

    /// O(1) `uniqueIdMap` membership for this event kind.
    #[inline]
    pub fn has_uid(&self, kind: MoveEventKind, unique_id: u16) -> bool {
        self.by_uid.contains_key(&(kind, unique_id))
    }

    /// Whether `get_event` would return a callback — HashMap membership only.
    ///
    /// StepIn and StepOut are separate kinds; do not OR them across sides.
    #[inline]
    pub fn has_event(
        &self,
        kind: MoveEventKind,
        item_type: u16,
        action_id: u16,
        unique_id: u16,
    ) -> bool {
        (unique_id != 0 && self.has_uid(kind, unique_id))
            || (action_id != 0 && self.has_aid(kind, action_id))
            || self.has_item_id(kind, item_type)
    }

    /// TFS `MoveEvents::getEvent(Item*, MoveEvent_t)` — `movement.cpp:366-397`.
    ///
    /// Order: uniqueid → actionid → itemid. A uid/aid hit returns that event and
    /// does not consult later maps. Miss (unset, or no event of this kind) falls
    /// through — C++ does the same when that map has no list for `eventType`.
    pub fn get_event(
        &self,
        kind: MoveEventKind,
        item_type: u16,
        action_id: u16,
        unique_id: u16,
    ) -> Option<&CallbackRef> {
        if unique_id != 0
            && let Some(entry) = self.get_by_uid(kind, unique_id)
        {
            return Some(&entry.callback);
        }
        if action_id != 0
            && let Some(entry) = self.get_by_aid(kind, action_id)
        {
            return Some(&entry.callback);
        }
        self.get(kind, item_type).map(|e| &e.callback)
    }

    /// Whether [`Self::get_event`] would pick the item-id event: one is registered for
    /// `item_type` and neither the unique id nor the action id has an event of this kind.
    pub fn resolves_to_item_id(
        &self,
        kind: MoveEventKind,
        item_type: u16,
        action_id: u16,
        unique_id: u16,
    ) -> bool {
        !(unique_id != 0 && self.has_uid(kind, unique_id))
            && !(action_id != 0 && self.has_aid(kind, action_id))
            && self.has_item_id(kind, item_type)
    }

    pub fn len(&self) -> usize {
        self.by_item.len() + self.by_aid.len() + self.by_uid.len()
    }

    /// Count of action-id keyed events (`MoveEvents::actionIdMap`).
    pub fn aid_len(&self) -> usize {
        self.by_aid.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_item.is_empty() && self.by_aid.is_empty() && self.by_uid.is_empty()
    }

    /// First registered event per `(kind, item_id)` wins — C++ `addEvent` + `begin()`.
    pub fn register(&mut self, entry: MoveEventEntry) {
        let key = (entry.kind, entry.item_id);
        if let std::collections::hash_map::Entry::Vacant(slot) = self.by_item.entry(key) {
            slot.insert(entry);
        } else {
            tracing::warn!(
                kind = ?key.0,
                item_id = key.1,
                "duplicate MoveEvent item id; keeping first"
            );
        }
    }

    /// First registered event per `(kind, action_id)` wins — C++ `addEvent` + `begin()`.
    pub fn register_aid(&mut self, entry: MoveEventAidEntry) {
        let key = (entry.kind, entry.action_id);
        if let std::collections::hash_map::Entry::Vacant(slot) = self.by_aid.entry(key) {
            slot.insert(entry);
        } else {
            tracing::warn!(
                kind = ?key.0,
                action_id = key.1,
                "duplicate MoveEvent action id; keeping first"
            );
        }
    }

    /// First registered event per `(kind, unique_id)` wins — C++ `addEvent` + `begin()`.
    pub fn register_uid(&mut self, entry: MoveEventUidEntry) {
        let key = (entry.kind, entry.unique_id);
        if let std::collections::hash_map::Entry::Vacant(slot) = self.by_uid.entry(key) {
            slot.insert(entry);
        } else {
            tracing::warn!(
                kind = ?key.0,
                unique_id = key.1,
                "duplicate MoveEvent unique id; keeping first"
            );
        }
    }
}

/// Load all revscript MoveEvents from `data/scripts/movements/**/*.lua` and the version
/// overlays of that folder.
///
/// C++ reference: `MoveEvents::registerLuaEvent` (adapted to revscript scan).
pub fn load_move_event_scripts(
    runtime: &mut LuaRuntime,
    data_dir: &Path,
) -> Result<Vec<MoveEventDef>, LuaError> {
    let dir = data_dir.join("scripts/movements");
    if !dir.exists() {
        tracing::warn!("Movements directory not found: {}", dir.display());
        return Ok(Vec::new());
    }

    // Version overlays merge in (`data/versions/<v>/scripts/movements`), as for actions.
    let mut lua_files = runtime.lua_files_in(&dir, true);
    // The first registration of an id wins, so the operator's own folders go first.
    lua_files.sort_by_key(|p| std::cmp::Reverse(runtime.own_level(p)));

    let mut defs: Vec<MoveEventDef> = Vec::new();
    for path in &lua_files {
        let path_string = path.display().to_string();
        if let Err(e) = runtime.load_move_event_script(&path_string) {
            tracing::warn!("Failed to load movement script {path_string}: {e}");
        }
        let loaded = runtime.drain_pending_move_events().into_iter();
        let own = runtime.own_level(path) > 0;
        let loaded: Vec<MoveEventDef> = loaded
            .map(|event| MoveEventDef {
                own,
                ..event.into()
            })
            .collect();
        if own {
            let mut own = runtime.own_scripts_mut();
            for def in &loaded {
                for &action_id in &def.action_ids {
                    own.note_move(def.kind, action_id);
                }
            }
        }
        defs.extend(loaded);
    }
    tracing::info!(
        count = defs.len(),
        files = lua_files.len(),
        "Loaded move event scripts"
    );
    Ok(defs)
}

/// Take the ids own scripts registered out of the shipped ones, so that an own script replacing
/// a shipped one does not look like a mistake in the log.
fn leave_ids_to_own_scripts(defs: &mut [MoveEventDef]) {
    let mut items = HashSet::new();
    let mut aids = HashSet::new();
    let mut uids = HashSet::new();
    for def in defs.iter().filter(|def| def.own && def.callback.is_some()) {
        items.extend(def.item_ids.iter().map(|id| (def.kind, *id)));
        aids.extend(def.action_ids.iter().map(|id| (def.kind, *id)));
        uids.extend(def.unique_ids.iter().map(|id| (def.kind, *id)));
    }
    for def in defs.iter_mut().filter(|def| !def.own) {
        let kind = def.kind;
        def.item_ids.retain(|id| !items.contains(&(kind, *id)));
        def.action_ids.retain(|id| !aids.contains(&(kind, *id)));
        def.unique_ids.retain(|id| !uids.contains(&(kind, *id)));
    }
}

/// Apply revscript defs into an existing registry.
pub fn merge_move_event_defs(
    registry: &mut MoveEventsRegistry,
    runtime: &LuaRuntime,
    mut defs: Vec<MoveEventDef>,
) {
    leave_ids_to_own_scripts(&mut defs);
    for def in defs {
        let Some(key) = def.callback.as_ref() else {
            tracing::warn!(
                ?def.kind,
                item_ids = ?def.item_ids,
                "MoveEvent has no callback; skipping"
            );
            continue;
        };
        let Ok(func) = runtime.lua.registry_value::<mlua::Function>(key.as_ref()) else {
            tracing::warn!(?def.kind, "MoveEvent callback registry lookup failed");
            continue;
        };

        for &item_id in &def.item_ids {
            let Ok(reg_key) = runtime.lua.create_registry_value(func.clone()) else {
                continue;
            };
            registry.register(MoveEventEntry {
                kind: def.kind,
                item_id,
                slot_mask: def.slot_mask,
                req_level: def.req_level,
                callback: CallbackRef::from_registry_key(reg_key),
            });
        }
        for &action_id in &def.action_ids {
            let Ok(reg_key) = runtime.lua.create_registry_value(func.clone()) else {
                continue;
            };
            registry.register_aid(MoveEventAidEntry {
                kind: def.kind,
                action_id,
                slot_mask: def.slot_mask,
                req_level: def.req_level,
                callback: CallbackRef::from_registry_key(reg_key),
            });
        }
        for &unique_id in &def.unique_ids {
            let Ok(reg_key) = runtime.lua.create_registry_value(func.clone()) else {
                continue;
            };
            registry.register_uid(MoveEventUidEntry {
                kind: def.kind,
                unique_id,
                slot_mask: def.slot_mask,
                req_level: def.req_level,
                callback: CallbackRef::from_registry_key(reg_key),
            });
        }
    }
}

#[cfg(test)]
#[path = "move_events_tests.rs"]
mod tests;
