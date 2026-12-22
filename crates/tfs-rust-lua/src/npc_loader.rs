//! Load `data/npc/scripts/**/*.lua` into an immutable [`NpcDatabase`].
//!
//! Domain: TFS-style Lua `NpcType` / `NpcDialogue` registrations.
//! 772: definitions come from offline import of `.npc`/`.ndb` (NPC-2); this loader
//! only executes declarative Lua and freezes typed content.
//!
//! Callbacks: opaque [`NpcCallbackId`] on definitions; `RegistryKey`s on
//! [`LuaRuntime::npc_callbacks`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use mlua::RegistryKey;

use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::npcs::{
    DialogueAction, DialoguePredicate, NpcCallbackId, NpcCallbackSlot, NpcDatabase,
    PendingNpcDefinition, validate_pending_definitions,
};

use crate::context::CreatureRef;

/// A map position as `(x, y, z)`.
pub type XyzPos = (u16, u16, u8);
use crate::npc_type::PendingNpc;
use crate::runtime::{LuaError, LuaRuntime};

impl LuaRuntime {
    /// Load NPC definition scripts from `data_dir/npc/scripts/**/*.lua`.
    ///
    /// Hard-fails on script exec errors and on validation errors after drain.
    /// Does not require `GameWorld`.
    pub fn load_npc_definitions(
        &mut self,
        data_dir: &Path,
        items: &ItemDatabase,
    ) -> Result<NpcDatabase, String> {
        let defs_dir = data_dir.join("npc/scripts");
        let catalogs_dir = data_dir.join("npc/catalogs");
        self.load_npc_lib(&data_dir.join("npc/lib"))?;
        let mut db = self.load_npc_definitions_dir(&defs_dir, Some(&catalogs_dir), items)?;
        let moved = db.move_destinations(&self.npc_travel());
        if moved > 0 {
            tracing::info!(moved, "NPC destinations moved for this map");
        }
        Ok(db)
    }

    /// Run `npc/lib/*.lua` (through the version overlays) with fresh `NpcSharedActions` and
    /// `NpcSharedPredicates` tables: callbacks any NPC's rules may name without registering
    /// them itself (`NpcSharedAction(name, fn)`, `NpcSharedPredicate(name, fn)`).
    pub fn load_npc_lib(&mut self, lib_dir: &Path) -> Result<(), String> {
        for table in ["NpcSharedActions", "NpcSharedPredicates"] {
            self.lua
                .globals()
                .set(table, self.lua.create_table().map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        }
        self.lua
            .load(
                "function NpcSharedAction(name, fn) NpcSharedActions[name] = fn end\n\
                 function NpcSharedPredicate(name, fn) NpcSharedPredicates[name] = fn end\n",
            )
            .set_name("npc_lib_shared")
            .exec()
            .map_err(|e| e.to_string())?;
        if !lib_dir.is_dir() {
            return Ok(());
        }
        let mut files: Vec<PathBuf> = self
            .files_in(lib_dir, false)
            .into_iter()
            .filter(|p| p.extension().is_some_and(|e| e == "lua"))
            .collect();
        files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        for path in files {
            let path_str = path.display().to_string();
            let source = std::fs::read_to_string(&path)
                .map_err(|e| format!("failed to read NPC lib {path_str}: {e}"))?;
            self.exec_chunk(&path_str, &source)
                .map_err(|e| format!("failed to load NPC lib {path_str}: {e}"))?;
        }
        Ok(())
    }

    /// `/reload npcs`, step 1: load `data_dir/npc/scripts` again next to the running set.
    /// The callbacks of both loads stay registered until [`Self::finish_npc_reload`].
    /// Returns the new database and the ids of the previous load's callbacks.
    pub fn reload_npc_definitions(
        &mut self,
        data_dir: &Path,
        items: &ItemDatabase,
    ) -> (
        Result<NpcDatabase, String>,
        std::collections::HashSet<NpcCallbackId>,
    ) {
        let old = self.npc_callbacks.keys().copied().collect();
        (self.load_npc_definitions(data_dir, items), old)
    }

    /// `/reload npcs`, step 2: keep the new load's callbacks (`commit`) and drop the old
    /// ones, or drop the new ones and keep the old load working.
    pub fn finish_npc_reload(
        &mut self,
        old: &std::collections::HashSet<NpcCallbackId>,
        commit: bool,
    ) {
        self.npc_callbacks
            .retain(|id, _| old.contains(id) != commit);
    }

    /// Load NPC definition scripts from an explicit scripts directory.
    ///
    /// `catalogs_dir` is `data/npc/catalogs` (or a staging copy). Catalog
    /// modules are stored on `NpcCatalogs` before scripts run. Used by the
    /// offline `import-npcs` CLI to validate a temp tree before atomically
    /// replacing `data/npc/scripts`.
    pub fn load_npc_definitions_dir(
        &mut self,
        defs_dir: &Path,
        catalogs_dir: Option<&Path>,
        items: &ItemDatabase,
    ) -> Result<NpcDatabase, String> {
        if !defs_dir.exists() {
            tracing::warn!("NPC definitions dir not found: {}", defs_dir.display());
            return Ok(NpcDatabase::new());
        }

        self.lua
            .globals()
            .set(
                "_pending_npcs",
                self.lua.create_table().map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        self.lua
            .globals()
            .set(
                "_pending_npc_action_callbacks",
                self.lua.create_table().map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        self.lua
            .globals()
            .set(
                "_pending_npc_predicate_callbacks",
                self.lua.create_table().map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        self.lua
            .globals()
            .set(
                "_pending_npc_lifecycle_callbacks",
                self.lua.create_table().map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        if let Some(dir) = catalogs_dir {
            self.load_npc_catalogs(dir)?;
        } else {
            self.lua
                .globals()
                .set(
                    "NpcCatalogs",
                    self.lua.create_table().map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
        }

        let mut lua_files: Vec<PathBuf> = self.files_in(defs_dir, true);
        lua_files.retain(|p| {
            p.extension().is_some_and(|ext| ext == "lua")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| !n.starts_with('#'))
        });

        for path in &lua_files {
            let path_str = path.display().to_string();
            let source = std::fs::read_to_string(path)
                .map_err(|e| format!("failed to read NPC definition {path_str}: {e}"))?;
            self.exec_chunk(&path_str, &source)
                .map_err(|e| format!("failed to load NPC definition {path_str}: {e}"))?;
        }

        let db = self.drain_pending_npcs(Some(items))?;

        tracing::info!(
            "Loaded {} NPC definition scripts → {} types",
            lua_files.len(),
            db.len()
        );

        Ok(db)
    }

    /// Drain `_pending_npcs` (+ callback tables) into a validated [`NpcDatabase`].
    ///
    /// Used by the directory loader and by unit tests that register inline.
    pub fn drain_pending_npcs(
        &mut self,
        items: Option<&ItemDatabase>,
    ) -> Result<NpcDatabase, String> {
        let pending = self
            .lua
            .globals()
            .get::<mlua::Table>("_pending_npcs")
            .map_err(|e| e.to_string())?;
        let action_cbs = self
            .lua
            .globals()
            .get::<mlua::Table>("_pending_npc_action_callbacks")
            .map_err(|e| e.to_string())?;
        let pred_cbs = self
            .lua
            .globals()
            .get::<mlua::Table>("_pending_npc_predicate_callbacks")
            .map_err(|e| e.to_string())?;
        let life_cbs = self
            .lua
            .globals()
            .get::<mlua::Table>("_pending_npc_lifecycle_callbacks")
            .map_err(|e| e.to_string())?;

        // Ids continue after the ones in use, so a reload that fails part-way never
        // overwrites a callback that live NPCs still point at.
        let mut next_callback_id = self.npc_callbacks.keys().map(|k| k.0).max().unwrap_or(0) + 1;
        let mut defs: Vec<PendingNpcDefinition> = Vec::new();
        // Shared callbacks (`NpcSharedAction` / `NpcSharedPredicate` from `npc/lib`): one id
        // per name for every NPC whose rules use it without registering its own.
        let mut shared_ids: HashMap<(bool, String), NpcCallbackId> = HashMap::new();

        for pair in pending.pairs::<i64, mlua::AnyUserData>() {
            let (idx, ud) = pair.map_err(|e| e.to_string())?;
            let pending_npc = ud.borrow::<PendingNpc>().map_err(|e| e.to_string())?;
            let mut def = pending_npc.def.clone();

            // Resolve custom action callbacks.
            let mut action_name_to_id: HashMap<String, NpcCallbackId> = HashMap::new();
            if let Ok(map) = action_cbs.get::<mlua::Table>(idx) {
                for pair in map.pairs::<String, mlua::Function>() {
                    let (name, func) = pair.map_err(|e| e.to_string())?;
                    let id = NpcCallbackId(next_callback_id);
                    next_callback_id += 1;
                    let reg_key = self
                        .lua
                        .create_registry_value(func)
                        .map_err(|e| e.to_string())?;
                    self.register_npc_callback(id, reg_key);
                    action_name_to_id.insert(name.clone(), id);
                    def.custom_actions.push(NpcCallbackSlot { name, id });
                }
            }

            // Resolve custom predicate callbacks.
            let mut pred_name_to_id: HashMap<String, NpcCallbackId> = HashMap::new();
            if let Ok(map) = pred_cbs.get::<mlua::Table>(idx) {
                for pair in map.pairs::<String, mlua::Function>() {
                    let (name, func) = pair.map_err(|e| e.to_string())?;
                    let id = NpcCallbackId(next_callback_id);
                    next_callback_id += 1;
                    let reg_key = self
                        .lua
                        .create_registry_value(func)
                        .map_err(|e| e.to_string())?;
                    self.register_npc_callback(id, reg_key);
                    pred_name_to_id.insert(name.clone(), id);
                    def.custom_predicates.push(NpcCallbackSlot { name, id });
                }
            }

            // Resolve lifecycle callbacks.
            if let Ok(map) = life_cbs.get::<mlua::Table>(idx) {
                for pair in map.pairs::<String, mlua::Function>() {
                    let (name, func) = pair.map_err(|e| e.to_string())?;
                    let id = NpcCallbackId(next_callback_id);
                    next_callback_id += 1;
                    let reg_key = self
                        .lua
                        .create_registry_value(func)
                        .map_err(|e| e.to_string())?;
                    self.register_npc_callback(id, reg_key);
                    match name.as_str() {
                        "think" => def.on_think = Some(id),
                        "appear" => def.on_appear = Some(id),
                        "disappear" => def.on_disappear = Some(id),
                        "move" => def.on_move = Some(id),
                        "say" => def.on_say = Some(id),
                        "creatureAppear" => def.on_creature_appear = Some(id),
                        "creatureDisappear" => def.on_creature_disappear = Some(id),
                        "creatureMove" => def.on_creature_move = Some(id),
                        other => {
                            return Err(format!(
                                "NPC {:?}: unknown lifecycle callback {other:?}",
                                def.name
                            ));
                        }
                    }
                }
            }

            // Names this NPC uses but does not register come from the shared callbacks.
            let mut shared_wanted: Vec<(bool, String)> = Vec::new();
            if let Some(dialogue) = def.dialogue.as_ref() {
                for rule in &dialogue.rules {
                    for pred in &rule.predicates {
                        if let DialoguePredicate::Custom { name, .. } = pred
                            && !pred_name_to_id.contains_key(name)
                        {
                            shared_wanted.push((false, name.clone()));
                        }
                    }
                    for action in &rule.actions {
                        if let DialogueAction::Custom { name, .. } = action
                            && !action_name_to_id.contains_key(name)
                        {
                            shared_wanted.push((true, name.clone()));
                        }
                    }
                }
            }
            for key in shared_wanted {
                let (is_action, name) = key.clone();
                let known = if is_action {
                    action_name_to_id.contains_key(&name)
                } else {
                    pred_name_to_id.contains_key(&name)
                };
                if known {
                    continue;
                }
                let id = match shared_ids.get(&key) {
                    Some(&id) => id,
                    None => {
                        let table = if is_action {
                            "NpcSharedActions"
                        } else {
                            "NpcSharedPredicates"
                        };
                        let Ok(mlua::Value::Table(shared)) =
                            self.lua.globals().get::<mlua::Value>(table)
                        else {
                            continue;
                        };
                        let Ok(func) = shared.get::<mlua::Function>(name.as_str()) else {
                            continue;
                        };
                        let id = NpcCallbackId(next_callback_id);
                        next_callback_id += 1;
                        let reg_key = self
                            .lua
                            .create_registry_value(func)
                            .map_err(|e| e.to_string())?;
                        self.register_npc_callback(id, reg_key);
                        shared_ids.insert(key, id);
                        id
                    }
                };
                let slot = NpcCallbackSlot {
                    name: name.clone(),
                    id,
                };
                if is_action {
                    action_name_to_id.insert(name, id);
                    def.custom_actions.push(slot);
                } else {
                    pred_name_to_id.insert(name, id);
                    def.custom_predicates.push(slot);
                }
            }

            // Patch Custom predicate/action placeholders with resolved ids.
            if let Some(ref mut dialogue) = def.dialogue {
                for rule in &mut dialogue.rules {
                    for pred in &mut rule.predicates {
                        if let DialoguePredicate::Custom {
                            callback_id, name, ..
                        } = pred
                        {
                            let id = pred_name_to_id.get(name).copied().ok_or_else(|| {
                                format!(
                                    "NPC {:?}: custom predicate {name:?} referenced but not registered via onCustomPredicate",
                                    def.name
                                )
                            })?;
                            *callback_id = id;
                        }
                    }
                    for action in &mut rule.actions {
                        if let DialogueAction::Custom {
                            callback_id, name, ..
                        } = action
                        {
                            let id = action_name_to_id.get(name).copied().ok_or_else(|| {
                                format!(
                                    "NPC {:?}: custom action {name:?} referenced but not registered via onCustomAction",
                                    def.name
                                )
                            })?;
                            *callback_id = id;
                        }
                    }
                }
            }

            defs.push(def);
        }

        // Clear pending buffers.
        let _ = self
            .lua
            .globals()
            .set("_pending_npcs", self.lua.create_table().unwrap());
        let _ = self.lua.globals().set(
            "_pending_npc_action_callbacks",
            self.lua.create_table().unwrap(),
        );
        let _ = self.lua.globals().set(
            "_pending_npc_predicate_callbacks",
            self.lua.create_table().unwrap(),
        );
        let _ = self.lua.globals().set(
            "_pending_npc_lifecycle_callbacks",
            self.lua.create_table().unwrap(),
        );

        validate_pending_definitions(defs, items).map_err(|e| e.to_string())
    }

    /// Store an NPC custom callback RegistryKey (game-thread only).
    pub fn register_npc_callback(&mut self, id: NpcCallbackId, key: RegistryKey) {
        self.npc_callbacks.insert(id, key);
    }

    /// Lookup an NPC custom callback by opaque id.
    pub fn npc_callback(&self, id: NpcCallbackId) -> Option<&RegistryKey> {
        self.npc_callbacks.get(&id)
    }

    /// Invoke an NPC lifecycle/custom callback with `(NpcRef[, PlayerRef[, ...]])`.
    ///
    /// Returns `Ok(true)` if the callback returned true or nil (treated as success for
    /// actions); `Ok(false)` if it returned false. Errors are mapped to `Err`.
    pub fn call_npc_callback_npc_only(
        &self,
        id: tfs_rust_content::npcs::NpcCallbackId,
        npc: crate::context::CreatureId,
    ) -> Result<bool, LuaError> {
        let Some(key) = self.npc_callbacks.get(&id) else {
            return Ok(false);
        };
        let function: mlua::Function = self.lua.registry_value(key).map_err(LuaError::Init)?;
        let npc_ud = self
            .lua
            .create_userdata(crate::userdata::NpcRef(npc))
            .map_err(LuaError::Init)?;
        match self.call_lua(&function, npc_ud) {
            Ok(mlua::Value::Boolean(b)) => Ok(b),
            Ok(mlua::Value::Nil) => Ok(true),
            Ok(_) => Ok(true),
            Err(e) => Err(e),
        }
    }

    pub fn call_npc_callback_with_player(
        &self,
        id: tfs_rust_content::npcs::NpcCallbackId,
        npc: crate::context::CreatureId,
        player: crate::context::CreatureId,
    ) -> Result<bool, LuaError> {
        let Some(key) = self.npc_callbacks.get(&id) else {
            return Ok(false);
        };
        let function: mlua::Function = self.lua.registry_value(key).map_err(LuaError::Init)?;
        let npc_ud = self
            .lua
            .create_userdata(crate::userdata::NpcRef(npc))
            .map_err(LuaError::Init)?;
        let player_ud = self
            .lua
            .create_userdata(CreatureRef(player))
            .map_err(LuaError::Init)?;
        match self.call_lua(&function, (npc_ud, player_ud)) {
            Ok(mlua::Value::Boolean(b)) => Ok(b),
            Ok(mlua::Value::Nil) => Ok(true),
            Ok(_) => Ok(true),
            Err(e) => Err(e),
        }
    }

    /// Run a custom dialogue action with the conversation registers as a third argument,
    /// a table `{ topic, price, amount, type, data, number, number2, text }`. Whatever
    /// the callback writes to the five registers is copied back into `vars`.
    pub fn call_npc_custom_action(
        &self,
        id: tfs_rust_content::npcs::NpcCallbackId,
        npc: crate::context::CreatureId,
        player: crate::context::CreatureId,
        vars: &mut tfs_rust_content::npcs::NpcCustomVars,
    ) -> Result<bool, LuaError> {
        let Some(key) = self.npc_callbacks.get(&id) else {
            return Ok(false);
        };
        let function: mlua::Function = self.lua.registry_value(key).map_err(LuaError::Init)?;
        let npc_ud = self
            .lua
            .create_userdata(crate::userdata::NpcRef(npc))
            .map_err(LuaError::Init)?;
        let player_ud = self
            .lua
            .create_userdata(CreatureRef(player))
            .map_err(LuaError::Init)?;
        let table = self.lua.create_table().map_err(LuaError::Init)?;
        let fields: [(&str, i32); 7] = [
            ("topic", vars.topic),
            ("price", vars.price),
            ("amount", vars.amount),
            ("type", vars.item_type),
            ("data", vars.data),
            ("number", vars.numbers[0]),
            ("number2", vars.numbers[1]),
        ];
        for (name, value) in fields {
            table.set(name, value).map_err(LuaError::Init)?;
        }
        table
            .set("text", vars.text.as_str())
            .map_err(LuaError::Init)?;
        table
            .set("message", vars.message.as_str())
            .map_err(LuaError::Init)?;
        let result = self.call_lua(&function, (npc_ud, player_ud, table.clone()));
        let read = |name: &str, old: i32| -> i32 {
            match table.get::<mlua::Value>(name) {
                Ok(mlua::Value::Integer(v)) => i32::try_from(v).unwrap_or(old),
                Ok(mlua::Value::Number(v)) if v.is_finite() => v as i32,
                _ => old,
            }
        };
        vars.topic = read("topic", vars.topic);
        vars.price = read("price", vars.price);
        vars.amount = read("amount", vars.amount);
        vars.item_type = read("type", vars.item_type);
        vars.data = read("data", vars.data);
        if let Ok(mlua::Value::String(s)) = table.get::<mlua::Value>("text") {
            vars.text = s.to_string_lossy();
        }
        match result {
            Ok(mlua::Value::Boolean(b)) => Ok(b),
            Ok(_) => Ok(true),
            Err(e) => Err(e),
        }
    }

    pub fn call_npc_callback_say(
        &self,
        id: tfs_rust_content::npcs::NpcCallbackId,
        npc: crate::context::CreatureId,
        speaker: crate::context::CreatureId,
        text: &str,
    ) -> Result<bool, LuaError> {
        let Some(key) = self.npc_callbacks.get(&id) else {
            return Ok(false);
        };
        let function: mlua::Function = self.lua.registry_value(key).map_err(LuaError::Init)?;
        let npc_ud = self
            .lua
            .create_userdata(crate::userdata::NpcRef(npc))
            .map_err(LuaError::Init)?;
        let speaker_ud = self
            .lua
            .create_userdata(CreatureRef(speaker))
            .map_err(LuaError::Init)?;
        match self.call_lua(&function, (npc_ud, speaker_ud, text)) {
            Ok(mlua::Value::Boolean(b)) => Ok(b),
            Ok(mlua::Value::Nil) => Ok(true),
            Ok(_) => Ok(true),
            Err(e) => Err(e),
        }
    }

    pub fn call_npc_callback_think(
        &self,
        id: tfs_rust_content::npcs::NpcCallbackId,
        npc: crate::context::CreatureId,
        interval_ms: u32,
    ) -> Result<bool, LuaError> {
        let Some(key) = self.npc_callbacks.get(&id) else {
            return Ok(false);
        };
        let function: mlua::Function = self.lua.registry_value(key).map_err(LuaError::Init)?;
        let npc_ud = self
            .lua
            .create_userdata(crate::userdata::NpcRef(npc))
            .map_err(LuaError::Init)?;
        match self.call_lua(&function, (npc_ud, interval_ms)) {
            Ok(mlua::Value::Boolean(b)) => Ok(b),
            Ok(mlua::Value::Nil) => Ok(true),
            Ok(_) => Ok(true),
            Err(e) => Err(e),
        }
    }

    /// TFS `onCreatureAppear(npc, creature)` / `onCreatureDisappear(npc, creature)`, or
    /// with `positions`, `onCreatureMove(npc, creature, fromPos, toPos)`.
    pub fn call_npc_callback_creature(
        &self,
        id: tfs_rust_content::npcs::NpcCallbackId,
        npc: crate::context::CreatureId,
        creature: crate::context::CreatureId,
        positions: Option<(XyzPos, XyzPos)>,
    ) -> Result<(), LuaError> {
        let Some(key) = self.npc_callbacks.get(&id) else {
            return Ok(());
        };
        let function: mlua::Function = self.lua.registry_value(key).map_err(LuaError::Init)?;
        let npc_ud = self
            .lua
            .create_userdata(crate::userdata::NpcRef(npc))
            .map_err(LuaError::Init)?;
        let creature_ud = self
            .lua
            .create_userdata(CreatureRef(creature))
            .map_err(LuaError::Init)?;
        match positions {
            None => {
                let _: mlua::Value = self.call_lua(&function, (npc_ud, creature_ud))?;
            }
            Some((from, to)) => {
                let pos = |p: XyzPos| {
                    self.lua.create_userdata(crate::userdata::PositionRef {
                        x: p.0,
                        y: p.1,
                        z: p.2,
                    })
                };
                let from_ud = pos(from).map_err(LuaError::Init)?;
                let to_ud = pos(to).map_err(LuaError::Init)?;
                let _: mlua::Value =
                    self.call_lua(&function, (npc_ud, creature_ud, from_ud, to_ud))?;
            }
        }
        Ok(())
    }

    pub fn call_npc_callback_move(
        &self,
        id: tfs_rust_content::npcs::NpcCallbackId,
        npc: crate::context::CreatureId,
        from: (u16, u16, u8),
        to: (u16, u16, u8),
    ) -> Result<bool, LuaError> {
        let Some(key) = self.npc_callbacks.get(&id) else {
            return Ok(false);
        };
        let function: mlua::Function = self.lua.registry_value(key).map_err(LuaError::Init)?;
        let npc_ud = self
            .lua
            .create_userdata(crate::userdata::NpcRef(npc))
            .map_err(LuaError::Init)?;
        let from_ud = self
            .lua
            .create_userdata(crate::userdata::PositionRef {
                x: from.0,
                y: from.1,
                z: from.2,
            })
            .map_err(LuaError::Init)?;
        let to_ud = self
            .lua
            .create_userdata(crate::userdata::PositionRef {
                x: to.0,
                y: to.1,
                z: to.2,
            })
            .map_err(LuaError::Init)?;
        match self.call_lua(&function, (npc_ud, from_ud, to_ud)) {
            Ok(mlua::Value::Boolean(b)) => Ok(b),
            Ok(mlua::Value::Nil) => Ok(true),
            Ok(_) => Ok(true),
            Err(e) => Err(e),
        }
    }

    /// Load `catalogs/*.lua` onto the `NpcCatalogs` global.
    ///
    /// Each file returns a rules array. The table key is the filename stem with
    /// underscores turned back into hyphens (`gen_t_runes_prem_s.lua` →
    /// `gen-t-runes-prem-s`), matching the `.ndb` stem.
    fn load_npc_catalogs(&mut self, dir: &Path) -> Result<(), String> {
        let catalogs = self.lua.create_table().map_err(|e| e.to_string())?;
        if dir.is_dir() {
            let files: Vec<PathBuf> = self
                .files_in(dir, false)
                .into_iter()
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("lua"))
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| !n.starts_with('#'))
                })
                .collect();
            for path in files {
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .ok_or_else(|| format!("catalog filename is not utf-8: {}", path.display()))?;
                let key = stem.replace('_', "-");
                let path_str = path.display().to_string();
                let source = std::fs::read_to_string(&path)
                    .map_err(|e| format!("failed to read NPC catalog {path_str}: {e}"))?;
                let value: mlua::Value = self
                    .lua
                    .load(&source)
                    .set_name(&path_str)
                    .eval()
                    .map_err(|e| format!("failed to load NPC catalog {path_str}: {e}"))?;
                let mlua::Value::Table(table) = value else {
                    return Err(format!("NPC catalog {path_str} must return a rules table"));
                };
                catalogs
                    .set(key, table)
                    .map_err(|e| format!("store NPC catalog {path_str}: {e}"))?;
            }
        }
        self.lua
            .globals()
            .set("NpcCatalogs", catalogs)
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tfs_rust_common::ItemTypeId;

    fn workspace_data_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
    }

    /// NPC-2 gate: imported Quentin definition loads without GameWorld.
    #[test]
    fn quentin_definition_loads_stable_snapshot() {
        let data_root = workspace_data_root();
        let quentin = data_root.join("npc/scripts/quentin.lua");
        if !quentin.exists() {
            panic!("missing imported definition: {}", quentin.display());
        }

        let mut runtime = LuaRuntime::new().expect("runtime");
        runtime
            .lua
            .globals()
            .set("_pending_npcs", runtime.lua.create_table().unwrap())
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_action_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_predicate_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_lifecycle_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();

        let source = std::fs::read_to_string(&quentin).expect("read quentin");
        runtime
            .lua
            .load(&source)
            .set_name(quentin.to_str().unwrap_or("quentin.lua"))
            .exec()
            .expect("exec quentin");

        let db = runtime.drain_pending_npcs(None).expect("drain");
        let def = db.get_by_name("Quentin").expect("Quentin registered");
        assert_eq!(def.name, "Quentin");
        assert_eq!(def.appearance.look_type, 57);
        assert_eq!(def.movement.radius, 4);

        let dialogue = def.dialogue.as_ref().expect("dialogue");
        assert_eq!(
            dialogue.policy,
            tfs_rust_content::npcs::DialoguePolicy::QueuedSingleFocus
        );
        assert!(!dialogue.rules.is_empty());

        assert!(matches!(
            &dialogue.rules[0].predicates[0],
            DialoguePredicate::Situation {
                kind: tfs_rust_content::npcs::DialogueSituation::Address,
                ..
            }
        ));
        match &dialogue.rules[0].actions[0] {
            DialogueAction::Say { text, .. } => {
                assert!(
                    text.to_ascii_lowercase().contains("welcome"),
                    "unexpected say: {text}"
                );
            }
            other => panic!("expected Say, got {other:?}"),
        }
    }

    #[test]
    fn duplicate_name_fails_validation() {
        let items = ItemDatabase {
            items: Default::default(),
            client_to_server: Default::default(),
        };
        let mut runtime = LuaRuntime::new().expect("runtime");
        runtime
            .lua
            .globals()
            .set("_pending_npcs", runtime.lua.create_table().unwrap())
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_action_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_predicate_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_lifecycle_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();

        runtime
            .lua
            .load(
                r#"
                NpcType("Dup"):register()
                NpcType("dup"):register()
                "#,
            )
            .exec()
            .expect("register");

        let err = runtime
            .drain_pending_npcs(Some(&items))
            .expect_err("duplicate");
        assert!(err.contains("duplicate"), "{err}");
    }

    #[test]
    fn unknown_item_id_in_create_fails() {
        let items = ItemDatabase {
            items: Default::default(),
            client_to_server: Default::default(),
        };
        let mut runtime = LuaRuntime::new().expect("runtime");
        runtime
            .lua
            .globals()
            .set("_pending_npcs", runtime.lua.create_table().unwrap())
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_action_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_predicate_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_lifecycle_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();

        runtime
            .lua
            .load(
                r#"
                local npc = NpcType("Shopper")
                npc:dialogue(NpcDialogue({
                    rules = {
                        {
                            when = { { situation = "address" } },
                            actions = { { create = { item = 1, count = 1 } } }
                        }
                    }
                }))
                npc:register()
                "#,
            )
            .exec()
            .expect("register");

        let err = runtime
            .drain_pending_npcs(Some(&items))
            .expect_err("bad item");
        assert!(err.contains("unknown item"), "{err}");
    }

    #[test]
    fn import_emit_roundtrip_albert_via_lua() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../reference/cipsoft-772/runtime/npc");
        if !root.exists() {
            return;
        }
        let file = tfs_rust_content::npc_import::parse_npc_file(&root, &root.join("albert.npc"))
            .expect("parse");
        let pending = tfs_rust_content::npc_import::lower_npc(file, None).expect("lower");
        let rule_count = pending.dialogue.as_ref().map_or(0, |d| d.rules.len());
        let lua_src = tfs_rust_content::npc_import::emit_npc_lua(&pending);

        let mut runtime = LuaRuntime::new().expect("rt");
        runtime
            .lua
            .globals()
            .set("_pending_npcs", runtime.lua.create_table().unwrap())
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_action_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_predicate_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_lifecycle_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        runtime
            .lua
            .load(&lua_src)
            .set_name("albert_import.lua")
            .exec()
            .expect("exec emitted lua");
        let db = runtime.drain_pending_npcs(None).expect("drain");
        let def = db.get_by_name("Albert").expect("albert");
        assert_eq!(
            def.dialogue.as_ref().map(|d| d.rules.len()),
            Some(rule_count)
        );
    }

    #[test]
    fn loads_custom_smoke_with_callbacks() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/npc/examples/custom_smoke.lua");
        let mut runtime = LuaRuntime::new().expect("rt");
        runtime
            .lua
            .globals()
            .set("_pending_npcs", runtime.lua.create_table().unwrap())
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_action_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_predicate_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_lifecycle_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        let src = std::fs::read_to_string(&path).expect("read");
        runtime
            .lua
            .load(&src)
            .set_name("custom_smoke.lua")
            .exec()
            .expect("exec");
        let db = runtime.drain_pending_npcs(None).expect("drain");
        let def = db.get_by_name("CustomSmoke").expect("CustomSmoke");
        assert!(!def.custom_actions.is_empty());
        assert!(!def.custom_predicates.is_empty());
        assert!(runtime.npc_callbacks.len() >= 3);
    }

    #[test]
    fn loads_migrated_captain_and_banker() {
        for stem in ["captain.lua", "banker.lua"] {
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../data/npc/examples")
                .join(stem);
            let mut runtime = LuaRuntime::new().expect("rt");
            runtime
                .lua
                .globals()
                .set("_pending_npcs", runtime.lua.create_table().unwrap())
                .unwrap();
            runtime
                .lua
                .globals()
                .set(
                    "_pending_npc_action_callbacks",
                    runtime.lua.create_table().unwrap(),
                )
                .unwrap();
            runtime
                .lua
                .globals()
                .set(
                    "_pending_npc_predicate_callbacks",
                    runtime.lua.create_table().unwrap(),
                )
                .unwrap();
            runtime
                .lua
                .globals()
                .set(
                    "_pending_npc_lifecycle_callbacks",
                    runtime.lua.create_table().unwrap(),
                )
                .unwrap();
            let src = std::fs::read_to_string(&path).expect("read");
            runtime
                .lua
                .load(&src)
                .set_name(stem)
                .exec()
                .unwrap_or_else(|e| panic!("exec {stem}: {e}"));
            let db = runtime
                .drain_pending_npcs(None)
                .unwrap_or_else(|e| panic!("drain {stem}: {e}"));
            assert!(!db.is_empty(), "{stem} registered no NPC");
        }
    }

    #[test]
    fn catalog_splice_loads_and_missing_catalog_fails() {
        let root = std::env::temp_dir().join(format!("npc-cat-{}", std::process::id()));
        let scripts = root.join("scripts");
        let catalogs = root.join("catalogs");
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::create_dir_all(&catalogs).unwrap();
        let items = ItemDatabase {
            items: Default::default(),
            client_to_server: Default::default(),
        };
        std::fs::write(
            scripts.join("needs.lua"),
            r#"
local npc = NpcType("NeedsCat")
local rules = {}
NpcAppendRules(rules, NpcCatalogs["missing-cat"])
npc:dialogue(NpcDialogue({ policy = "queued_single_focus", rules = rules }))
npc:register()
"#,
        )
        .unwrap();
        let mut runtime = LuaRuntime::new().expect("runtime");
        let err = runtime
            .load_npc_definitions_dir(&scripts, Some(&catalogs), &items)
            .expect_err("missing catalog");
        assert!(
            err.contains("NpcAppendRules"),
            "missing catalog should fail the load: {err}"
        );

        std::fs::write(
            catalogs.join("gen_bank.lua"),
            r#"
return {
  { when = { { words = { "balance" } } }, actions = { { say = "bank" } } },
}
"#,
        )
        .unwrap();
        std::fs::write(
            scripts.join("needs.lua"),
            r#"
local npc = NpcType("NeedsCat")
local rules = {}
NpcAppendRules(rules, {
  { when = { { words = { "hi" } } }, actions = { { say = "hello" } } },
})
NpcAppendRules(rules, NpcCatalogs["gen-bank"])
npc:dialogue(NpcDialogue({ policy = "queued_single_focus", rules = rules }))
npc:register()
"#,
        )
        .unwrap();
        let mut runtime = LuaRuntime::new().expect("runtime");
        let db = runtime
            .load_npc_definitions_dir(&scripts, Some(&catalogs), &items)
            .expect("splice");
        let def = db.get_by_name("NeedsCat").expect("NeedsCat");
        let dialogue = def.dialogue.as_ref().expect("dialogue");
        assert_eq!(dialogue.rules.len(), 2);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn custom_action_reads_and_writes_conversation_registers() {
        let root = std::env::temp_dir().join(format!("npc-vars-{}", std::process::id()));
        let scripts = root.join("scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(
            scripts.join("vars.lua"),
            r#"
local npc = NpcType("Vars")
npc:onCustomAction("w", function(npcRef, player, vars)
  vars.topic = vars.number + 1
  vars.price = vars.price * 2
end)
npc:dialogue(NpcDialogue({ policy = "queued_single_focus", rules = {
  { when = { { words = { "hi" } } }, actions = { { custom = "w" } } },
} }))
npc:register()
"#,
        )
        .unwrap();
        let items = ItemDatabase {
            items: Default::default(),
            client_to_server: Default::default(),
        };
        let mut runtime = LuaRuntime::new().expect("runtime");
        let db = runtime
            .load_npc_definitions_dir(&scripts, None, &items)
            .expect("load");
        let def = db.get_by_name("Vars").expect("Vars");
        let id = def.custom_actions[0].id;
        let mut vars = tfs_rust_content::npcs::NpcCustomVars {
            price: 50,
            numbers: [500, -1],
            ..Default::default()
        };
        assert!(runtime.call_npc_custom_action(id, 1, 2, &mut vars).unwrap());
        assert_eq!(vars.topic, 501);
        assert_eq!(vars.price, 100);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn npc_lib_does_not_require_npcsystem() {
        let lib = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/npc/lib/npc.lua");
        let src = std::fs::read_to_string(&lib).expect("npc.lua");
        assert!(!src.contains("npcsystem"));
        assert!(!src.contains("doNpcSellItem"));
        assert!(!src.contains("msgcontains"));
        let system = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/npc/lib/npcsystem");
        assert!(!system.exists(), "KeywordHandler library should be removed");
    }

    #[test]
    fn loads_shop_catalog_and_open_shop_action() {
        let mut runtime = LuaRuntime::new().expect("rt");
        runtime
            .lua
            .globals()
            .set("_pending_npcs", runtime.lua.create_table().unwrap())
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_action_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_predicate_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        runtime
            .lua
            .globals()
            .set(
                "_pending_npc_lifecycle_callbacks",
                runtime.lua.create_table().unwrap(),
            )
            .unwrap();
        runtime
            .lua
            .load(
                r#"
                local npc = NpcType("Trader")
                npc:shop({
                  items = { { id = 2148, buy = 1, sell = 1, name = "gold coin" } },
                  bag = 1988,
                  bagPrice = 5,
                })
                npc:dialogue(NpcDialogue({
                  policy = "queued_single_focus",
                  rules = {
                    { when = { { words = { "trade" } } }, actions = { { openShop = true } } },
                  },
                }))
                npc:register()
                "#,
            )
            .exec()
            .expect("shop npc");
        let mut items = ItemDatabase {
            items: HashMap::new(),
            client_to_server: HashMap::new(),
        };
        let mut gold = tfs_rust_content::otb::ItemType::default();
        gold.id = 2148;
        gold.server_id = 2148;
        items.items.insert(ItemTypeId(2148), gold);
        let mut bag = tfs_rust_content::otb::ItemType::default();
        bag.id = 1988;
        bag.server_id = 1988;
        items.items.insert(ItemTypeId(1988), bag);
        let db = runtime.drain_pending_npcs(Some(&items)).expect("drain");
        let def = db.get_by_name("Trader").expect("Trader");
        let shop = def.shop.as_ref().expect("shop");
        assert_eq!(shop.items.len(), 1);
        assert_eq!(shop.items[0].buy_price, 1);
        assert_eq!(shop.bag_item_id, 1988);
        assert_eq!(shop.bag_price, 5);
        let dialogue = def.dialogue.as_ref().expect("dialogue");
        assert!(matches!(
            dialogue.rules[0].actions[0],
            DialogueAction::OpenShop { .. }
        ));
    }
}
