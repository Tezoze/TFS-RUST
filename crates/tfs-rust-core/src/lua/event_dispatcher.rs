//! Lua-based event dispatcher implementation.
//!
//! C++ reference: `src/movement.cpp` `MoveEvents::onPlayerEquip`, `MoveEvent::fireEquip`,
//! `MoveEvents::onItemMove` / `executeAddRemItem`, `MoveEvents::getEvent(Item*)`.

use std::any::Any;
use std::path::PathBuf;
use tfs_rust_common::ItemTypeId;

use crate::actions::ActionRegistry;
use crate::chat::hooks::{ChannelSpeakResult, ChatChannelHookRegistry};
use crate::event_dispatcher::{
    EventCylinder, EventDispatcher, TalkActionResult, TileMoveEventItem,
};
use crate::ids::{CreatureId, ItemId};
use crate::return_value::ReturnValue;
use crate::talkactions::TalkActionRegistry;
use slotmap::Key;
use tfs_rust_common::Position;
use tfs_rust_lua::{
    CallbackRef, CreatureEventKind, DeathEventArgs, EVENT_CALLBACK_ONSPAWN, LuaRuntime,
    MoveEventKind, MoveEventsRegistry, MoveItemCylinder, load_all_talkaction_scripts,
    load_scripts_interface,
};

/// Lua-based event dispatcher.
pub struct LuaEventDispatcher {
    runtime: LuaRuntime,
    move_events: MoveEventsRegistry,
    /// CH-6: talkaction registry — `/i`, `/a`, … GM commands. The
    /// `mlua::RegistryKey`s are tied to `runtime`'s `Lua` instance.
    talkactions: TalkActionRegistry,
    /// Channel `canJoin` / `onJoin` / `onLeave` / `onSpeak` keys.
    chat_hooks: ChatChannelHookRegistry,
    /// Action `onUse` registry — food, doors, levers, …
    actions: ActionRegistry,
    /// Data pack root for slim `Game.reload` (talkactions / scripts-interface).
    data_dir: PathBuf,
    /// Callback ids of the NPC load a `/reload npcs` is replacing, until it finishes.
    npc_reload_old: Option<std::collections::HashSet<tfs_rust_content::npcs::NpcCallbackId>>,
}

impl LuaEventDispatcher {
    /// Run an action's `onUse`. `ids`: item type, action id and unique id; `way`: from and to.
    #[allow(clippy::too_many_arguments)]
    fn call_on_use(
        &self,
        entry: &crate::actions::ActionEntry,
        player: CreatureId,
        item: ItemId,
        ids: (ItemTypeId, u16, u16),
        way: (Position, Position),
        target_item: Option<ItemId>,
        target_creature: Option<CreatureId>,
        is_hotkey: bool,
    ) -> bool {
        let (from, to) = way;
        match self.runtime.call_action_on_use(
            &entry.on_use,
            player.data().as_ffi(),
            item.data().as_ffi(),
            (from.x, from.y, from.z),
            target_item.map(|i| i.data().as_ffi()),
            target_creature.map(|c| c.data().as_ffi()),
            (to.x, to.y, to.z),
            is_hotkey,
        ) {
            Ok(handled) => handled,
            Err(e) => {
                tracing::error!(
                    ?player,
                    item_type = %ids.0,
                    action_id = ids.1,
                    "Lua action onUse failed: {e}"
                );
                false
            }
        }
    }

    pub fn new(runtime: LuaRuntime, move_events: MoveEventsRegistry) -> Self {
        Self {
            runtime,
            move_events,
            talkactions: TalkActionRegistry::default(),
            chat_hooks: ChatChannelHookRegistry::default(),
            actions: ActionRegistry::default(),
            data_dir: PathBuf::new(),
            npc_reload_old: None,
        }
    }

    /// Pack root used by `Game.reload` (talkactions + scripts-interface).
    pub fn set_data_dir(&mut self, data_dir: PathBuf) {
        self.data_dir = data_dir;
    }

    /// CH-6: Set the talkaction registry (called after loading talkaction scripts).
    pub fn set_talkactions(&mut self, talkactions: TalkActionRegistry) {
        self.talkactions = talkactions;
    }

    /// Keep channel script keys after the plain channel list is seeded.
    pub fn set_chat_hooks(&mut self, hooks: ChatChannelHookRegistry) {
        self.chat_hooks = hooks;
    }

    /// Set the action registry (after `load_action_scripts`).
    pub fn set_actions(&mut self, actions: ActionRegistry) {
        self.actions = actions;
    }

    /// Number of registered talkactions (for startup diagnostics).
    pub fn talkactions_count(&self) -> usize {
        self.talkactions.entries.len()
    }

    /// Number of action item-id + aid mappings (startup diagnostics).
    pub fn actions_count(&self) -> usize {
        self.actions.len()
    }

    /// Get mutable access to the Lua runtime (for loading chat channels, etc.).
    pub fn runtime_mut(&mut self) -> &mut LuaRuntime {
        &mut self.runtime
    }

    /// Shared access to the Lua runtime (tests run chunks inside a lent world).
    #[cfg(test)]
    pub(crate) fn runtime(&self) -> &LuaRuntime {
        &self.runtime
    }

    fn slot_mask_for_slot(slot: u8) -> u32 {
        match slot {
            1 => 1 << 0,
            2 => 1 << 1,
            3 => 1 << 2,
            4 => 1 << 3,
            5 => 1 << 4,
            6 => 1 << 5,
            7 => 1 << 6,
            8 => 1 << 7,
            9 => 1 << 8,
            10 => 1 << 9,
            _ => 0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_move_equip(
        &self,
        kind: MoveEventKind,
        player: CreatureId,
        item: ItemId,
        item_type: ItemTypeId,
        slot: u8,
        player_level: u32,
        is_check: bool,
    ) -> Result<(), ReturnValue> {
        let Some(entry) = self.move_events.get(kind, item_type.get()) else {
            return Ok(());
        };
        if entry.req_level > 0 && player_level < entry.req_level {
            return if is_check {
                Err(ReturnValue::NotEnoughLevel)
            } else {
                Ok(())
            };
        }
        if entry.slot_mask != 0 {
            let slot_mask = Self::slot_mask_for_slot(slot);
            if entry.slot_mask & slot_mask == 0 {
                return Ok(());
            }
        }
        match self.runtime.call_move_equip(
            &entry.callback,
            player.data().as_ffi(),
            item.data().as_ffi(),
            slot,
            is_check,
        ) {
            Ok(true) => Ok(()),
            Ok(false) => {
                if is_check {
                    Err(ReturnValue::CannotBeDressed)
                } else {
                    Ok(())
                }
            }
            Err(e) => {
                tracing::error!(
                    ?player,
                    ?item,
                    %item_type,
                    slot,
                    ?kind,
                    is_check,
                    "MoveEvent equip Lua failed: {e}"
                );
                Ok(())
            }
        }
    }

    /// TFS `MoveEvents::onItemMove` — `movement.cpp:477-515`.
    ///
    /// Position-map lookup skipped (no `:position` scripts this pass). Actor is not
    /// required. Lua `false` is discarded.
    fn dispatch_item_move(
        &self,
        item: ItemId,
        item_type: ItemTypeId,
        action_id: u16,
        unique_id: u16,
        pos: Position,
        is_add: bool,
        tile_items: &[TileMoveEventItem],
    ) {
        let (kind, tile_kind) = if is_add {
            (MoveEventKind::AddItem, MoveEventKind::AddItemItemTile)
        } else {
            (MoveEventKind::RemoveItem, MoveEventKind::RemoveItemItemTile)
        };

        if let Some(callback) =
            self.move_events
                .get_event(kind, item_type.get(), action_id, unique_id)
        {
            self.fire_add_rem_item(callback, item, None, pos, kind);
        }

        for sibling in tile_items {
            if sibling.item_id == item {
                continue;
            }
            let Some(callback) = self.move_events.get_event(
                tile_kind,
                sibling.item_type.get(),
                sibling.action_id,
                sibling.unique_id,
            ) else {
                continue;
            };
            self.fire_add_rem_item(callback, item, Some(sibling.item_id), pos, tile_kind);
        }
    }

    fn fire_add_rem_item(
        &self,
        callback: &CallbackRef,
        item: ItemId,
        tile_item: Option<ItemId>,
        pos: Position,
        kind: MoveEventKind,
    ) {
        if let Err(e) = self.runtime.call_move_item(
            callback,
            item.data().as_ffi(),
            tile_item.map(|id| id.data().as_ffi()),
            pos,
        ) {
            tracing::error!(?item, ?tile_item, ?kind, "Lua move item event failed: {e}");
        }
    }

    fn dispatch_move_step(
        &self,
        kind: MoveEventKind,
        actor: Option<CreatureId>,
        item: ItemId,
        item_type: ItemTypeId,
        action_id: u16,
        unique_id: u16,
        pos: Position,
        from_pos: Position,
    ) -> bool {
        let Some(actor) = actor else {
            return true;
        };
        let Some(callback) =
            self.move_events
                .get_event(kind, item_type.get(), action_id, unique_id)
        else {
            return true;
        };
        match self.runtime.call_move_step(
            callback,
            actor.data().as_ffi(),
            item.data().as_ffi(),
            pos,
            from_pos,
        ) {
            Ok(allow) => allow,
            Err(e) => {
                tracing::error!(
                    ?actor,
                    ?item,
                    %item_type,
                    action_id,
                    ?kind,
                    "Lua move step event failed: {e}"
                );
                true
            }
        }
    }
}
impl EventDispatcher for LuaEventDispatcher {
    fn exec_chunk(&self, name: &str, chunk: &str) -> Result<(), String> {
        self.runtime
            .exec_chunk(name, chunk)
            .map_err(|e| e.to_string())
    }

    fn on_player_equip_check(
        &self,
        player: CreatureId,
        item: ItemId,
        item_type: ItemTypeId,
        slot: u8,
        player_level: u32,
    ) -> Result<(), ReturnValue> {
        self.dispatch_move_equip(
            MoveEventKind::Equip,
            player,
            item,
            item_type,
            slot,
            player_level,
            true,
        )
    }

    fn on_player_equip(
        &self,
        player: CreatureId,
        item: ItemId,
        item_type: ItemTypeId,
        slot: u8,
        player_level: u32,
    ) {
        let _ = self.dispatch_move_equip(
            MoveEventKind::Equip,
            player,
            item,
            item_type,
            slot,
            player_level,
            false,
        );
    }

    fn on_player_deequip(
        &self,
        player: CreatureId,
        item: ItemId,
        item_type: ItemTypeId,
        slot: u8,
        player_level: u32,
    ) {
        let _ = self.dispatch_move_equip(
            MoveEventKind::DeEquip,
            player,
            item,
            item_type,
            slot,
            player_level,
            false,
        );
    }

    fn on_player_inventory_update(
        &self,
        _player: CreatureId,
        _item: ItemId,
        _slot: u8,
        _equip: bool,
    ) {
        // Phase 5: events.xml / Player:onInventoryUpdate removed. No EventCallback type.
    }

    fn on_item_move(
        &self,
        item: ItemId,
        item_type: ItemTypeId,
        action_id: u16,
        unique_id: u16,
        pos: Position,
        is_add: bool,
        tile_items: &[TileMoveEventItem],
    ) {
        self.dispatch_item_move(
            item, item_type, action_id, unique_id, pos, is_add, tile_items,
        );
    }

    fn on_step_out(
        &self,
        actor: Option<CreatureId>,
        item: ItemId,
        item_type: ItemTypeId,
        action_id: u16,
        unique_id: u16,
        pos: Position,
        from_pos: Position,
    ) -> bool {
        self.dispatch_move_step(
            MoveEventKind::StepOut,
            actor,
            item,
            item_type,
            action_id,
            unique_id,
            pos,
            from_pos,
        )
    }

    fn on_step_in(
        &self,
        actor: Option<CreatureId>,
        item: ItemId,
        item_type: ItemTypeId,
        action_id: u16,
        unique_id: u16,
        pos: Position,
        from_pos: Position,
    ) -> bool {
        self.dispatch_move_step(
            MoveEventKind::StepIn,
            actor,
            item,
            item_type,
            action_id,
            unique_id,
            pos,
            from_pos,
        )
    }

    fn has_creature_move_event(
        &self,
        step_in: bool,
        item_type: ItemTypeId,
        action_id: u16,
        unique_id: u16,
    ) -> bool {
        let kind = if step_in {
            MoveEventKind::StepIn
        } else {
            MoveEventKind::StepOut
        };
        self.move_events
            .has_event(kind, item_type.get(), action_id, unique_id)
    }

    fn has_item_id_move_event(
        &self,
        is_add: bool,
        tile_item: bool,
        item_type: ItemTypeId,
        action_id: u16,
        unique_id: u16,
    ) -> bool {
        let kind = match (is_add, tile_item) {
            (true, false) => MoveEventKind::AddItem,
            (true, true) => MoveEventKind::AddItemItemTile,
            (false, false) => MoveEventKind::RemoveItem,
            (false, true) => MoveEventKind::RemoveItemItemTile,
        };
        self.move_events
            .resolves_to_item_id(kind, item_type.get(), action_id, unique_id)
    }

    fn move_event_registration_count(&self) -> usize {
        self.move_events.len()
    }

    fn event_callback_registered_type_count(&self) -> usize {
        self.runtime.event_callback_registered_type_count()
    }

    fn on_login(&self, creature: CreatureId) -> bool {
        // C++: `g_creatureEvents->playerLogin(player)` — false kicks the player.
        match self
            .runtime
            .fire_creature_events_of_kind(CreatureEventKind::Login, creature.data().as_ffi())
        {
            Ok(allow) => allow,
            Err(e) => {
                tracing::error!("Lua CreatureEvent onLogin failed for {:?}: {}", creature, e);
                true
            }
        }
    }

    fn on_logout(&self, creature: CreatureId) -> bool {
        // C++: `g_creatureEvents->playerLogout(player)` — false cancels logout.
        let mut allow = true;
        match self
            .runtime
            .fire_creature_events_of_kind(CreatureEventKind::Logout, creature.data().as_ffi())
        {
            Ok(true) => {}
            Ok(false) => {
                tracing::warn!(
                    "Lua CreatureEvent onLogout returned false for {:?}",
                    creature
                );
                allow = false;
            }
            Err(e) => {
                tracing::error!(
                    "Lua CreatureEvent onLogout failed for {:?}: {}",
                    creature,
                    e
                );
            }
        }

        allow
    }

    fn on_startup(&self) {
        if let Err(e) = self.runtime.fire_global_startup() {
            tracing::error!("Lua GlobalEvent onStartup failed: {e}");
        }
    }

    fn on_shutdown(&self) {
        if let Err(e) = self.runtime.fire_global_shutdown() {
            tracing::error!("Lua GlobalEvent onShutdown failed: {e}");
        }
    }

    fn on_record(&self, current: u32, old: u32) {
        if let Err(e) = self.runtime.fire_global_record(current, old) {
            tracing::error!("Lua GlobalEvent onRecord failed: {e}");
        }
    }

    fn on_death(
        &self,
        creature: CreatureId,
        killer: Option<CreatureId>,
        death: crate::death::DeathEventInfo,
        registered_events: &[String],
    ) {
        let args = DeathEventArgs {
            corpse: death.corpse.map(|c| c.data().as_ffi()),
            last_hit_unjustified: death.unjustified.last_hit,
            most_damage_unjustified: death.unjustified.most_damage,
        };
        if let Err(e) = self.runtime.fire_registered_creature_events(
            CreatureEventKind::Death,
            creature.data().as_ffi(),
            killer.map(|k| k.data().as_ffi()),
            registered_events,
            Some(args),
        ) {
            tracing::error!("Lua CreatureEvent onDeath failed for {:?}: {}", creature, e);
        }
    }

    fn on_kill(&self, killer: CreatureId, target: CreatureId, registered_events: &[String]) {
        if let Err(e) = self.runtime.fire_registered_creature_events(
            CreatureEventKind::Kill,
            killer.data().as_ffi(),
            Some(target.data().as_ffi()),
            registered_events,
            None,
        ) {
            tracing::error!("Lua CreatureEvent onKill failed for {:?}: {}", killer, e);
        }
    }

    fn execute_timer_event(&self, event_id: u64) -> bool {
        // C++ reference: `LuaEnvironment::executeTimerEvent` (`luascript.cpp:18238`).
        match self.runtime.execute_timer_event(event_id) {
            Ok(found) => found,
            Err(e) => {
                tracing::error!(event_id, "Lua addEvent callback failed: {e}");
                false
            }
        }
    }

    fn dispatch_talkaction(&self, text: &str, creature: CreatureId) -> TalkActionResult {
        // C++ reference: `talkaction.cpp:84-134` `TalkActions::playerSaySpell`.
        let Some((entry, param)) = self.talkactions.find_match(text) else {
            return TalkActionResult::NotMatched;
        };
        // TFS `playerSaySpell`: Lua `access` / `accountType` fail → TALKACTION_CONTINUE
        // (fall through to spells / chat; do not run onSay).
        if !self.runtime.talkaction_permission_ok(
            creature.data().as_ffi(),
            entry.need_access,
            entry.min_account_type,
        ) {
            return TalkActionResult::Continue;
        }
        match self.runtime.call_talkaction_on_say(
            &entry.on_say,
            creature.data().as_ffi(),
            &entry.words,
            &param,
        ) {
            Ok(true) => TalkActionResult::Continue,
            Ok(false) => TalkActionResult::Break,
            Err(e) => {
                tracing::error!(
                    ?creature,
                    words = %entry.words,
                    "Lua talkaction onSay failed: {e}"
                );
                TalkActionResult::Break
            }
        }
    }

    fn dispatch_on_cast_spell(
        &self,
        spell_words: &str,
        creature: CreatureId,
        need_direction: bool,
        has_param: bool,
        param: &str,
    ) -> bool {
        // PC-3a: C++ reference: `InstantSpell::castSpell` →
        // `LuaEnvironment::callLuaFunction` (`spells.cpp`).
        match self.runtime.call_on_cast_spell(
            spell_words,
            creature.data().as_ffi(),
            need_direction,
            has_param,
            param,
        ) {
            Ok(success) => success,
            Err(e) => {
                tracing::error!(
                    ?creature,
                    spell_words,
                    "Lua onCastSpell callback failed: {e}"
                );
                false
            }
        }
    }

    fn dispatch_on_cast_spell_at(
        &self,
        spell_words: &str,
        creature: CreatureId,
        target: CreatureId,
    ) -> bool {
        match self.runtime.call_on_cast_spell_keyed(
            &spell_words.to_lowercase(),
            creature.data().as_ffi(),
            Some(target.data().as_ffi()),
            None,
        ) {
            Ok(success) => success,
            Err(e) => {
                tracing::error!(
                    ?creature,
                    spell_words,
                    "Lua onCastSpell (target) callback failed: {e}"
                );
                false
            }
        }
    }

    fn dispatch_on_cast_rune(
        &self,
        rune_id: u16,
        creature: CreatureId,
        target_creature: Option<CreatureId>,
        target_pos: Option<(u16, u16, u8)>,
    ) -> bool {
        let rune_id = ItemTypeId(rune_id);
        let key = format!("rune:{rune_id}");
        let target_num = target_creature.map(|c| c.data().as_ffi());
        match self.runtime.call_on_cast_spell_keyed(
            &key,
            creature.data().as_ffi(),
            target_num,
            target_pos,
        ) {
            Ok(success) => success,
            Err(e) => {
                tracing::error!(?creature, %rune_id, "Lua rune onCastSpell failed: {e}");
                false
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_on_use_action(
        &self,
        player: CreatureId,
        item: ItemId,
        item_type: ItemTypeId,
        action_id: u16,
        unique_id: u16,
        from: Position,
        target_item: Option<ItemId>,
        target_creature: Option<CreatureId>,
        to: Position,
        is_hotkey: bool,
    ) -> bool {
        self.actions
            .get(item_type, action_id, unique_id)
            .is_some_and(|entry| {
                self.call_on_use(
                    entry,
                    player,
                    item,
                    (item_type, action_id, unique_id),
                    (from, to),
                    target_item,
                    target_creature,
                    is_hotkey,
                )
            })
    }

    fn has_use_action(&self, item_type: ItemTypeId, action_id: u16, unique_id: u16) -> bool {
        self.actions.has_event(item_type, action_id, unique_id)
    }

    fn has_own_use_action(&self, item_type: ItemTypeId, action_id: u16, unique_id: u16) -> bool {
        self.actions
            .get_own(item_type, action_id, unique_id)
            .is_some()
    }

    fn dispatch_own_use_action(
        &self,
        player: CreatureId,
        item: ItemId,
        ids: (ItemTypeId, u16, u16),
        from: Position,
        target_item: Option<ItemId>,
        target_creature: Option<CreatureId>,
        to: Position,
        is_hotkey: bool,
    ) -> bool {
        self.actions
            .get_own(ids.0, ids.1, ids.2)
            .is_some_and(|entry| {
                self.call_on_use(
                    entry,
                    player,
                    item,
                    ids,
                    (from, to),
                    target_item,
                    target_creature,
                    is_hotkey,
                )
            })
    }

    fn action_allows_far_use(&self, item_type: ItemTypeId, action_id: u16) -> bool {
        self.actions
            .get(item_type, action_id, 0)
            .into_iter()
            .chain(self.actions.get_own(item_type, action_id, 0))
            .any(|e| e.allow_far_use)
    }

    fn dispatch_on_use_weapon(
        &self,
        item_id: ItemTypeId,
        creature: CreatureId,
        target_creature: Option<CreatureId>,
        target_pos: Option<(u16, u16, u8)>,
        hit: bool,
    ) -> bool {
        let target_num = target_creature.map(|c| c.data().as_ffi());
        match self.runtime.call_on_use_weapon(
            item_id.get(),
            creature.data().as_ffi(),
            target_num,
            target_pos,
            hit,
        ) {
            Ok(success) => success,
            Err(e) => {
                tracing::error!(?creature, %item_id, "Lua onUseWeapon callback failed: {e}");
                false
            }
        }
    }

    fn has_weapon_on_use(&self, item_id: ItemTypeId) -> bool {
        self.runtime.has_weapon_callback(item_id.get())
    }

    fn on_npc_appear(&self, npc: CreatureId, callback: tfs_rust_content::npcs::NpcCallbackId) {
        if let Err(e) = self
            .runtime
            .call_npc_callback_npc_only(callback, npc.data().as_ffi())
        {
            tracing::error!(?npc, "Lua onNpcAppear failed: {e}");
        }
    }

    fn on_npc_disappear(&self, npc: CreatureId, callback: tfs_rust_content::npcs::NpcCallbackId) {
        if let Err(e) = self
            .runtime
            .call_npc_callback_npc_only(callback, npc.data().as_ffi())
        {
            tracing::error!(?npc, "Lua onNpcDisappear failed: {e}");
        }
    }

    fn on_npc_creature_event(
        &self,
        npc: CreatureId,
        callback: tfs_rust_content::npcs::NpcCallbackId,
        creature: CreatureId,
        positions: Option<(tfs_rust_common::Position, tfs_rust_common::Position)>,
    ) {
        let positions = positions.map(|(a, b)| ((a.x, a.y, a.z), (b.x, b.y, b.z)));
        if let Err(e) = self.runtime.call_npc_callback_creature(
            callback,
            npc.data().as_ffi(),
            creature.data().as_ffi(),
            positions,
        ) {
            tracing::error!(?npc, ?creature, "Lua NPC creature callback failed: {e}");
        }
    }

    fn on_npc_move(
        &self,
        npc: CreatureId,
        callback: tfs_rust_content::npcs::NpcCallbackId,
        from: tfs_rust_common::Position,
        to: tfs_rust_common::Position,
    ) {
        if let Err(e) = self.runtime.call_npc_callback_move(
            callback,
            npc.data().as_ffi(),
            (from.x, from.y, from.z),
            (to.x, to.y, to.z),
        ) {
            tracing::error!(?npc, "Lua onNpcMove failed: {e}");
        }
    }

    fn on_npc_say(
        &self,
        npc: CreatureId,
        callback: tfs_rust_content::npcs::NpcCallbackId,
        speaker: CreatureId,
        text: &str,
    ) {
        if let Err(e) = self.runtime.call_npc_callback_say(
            callback,
            npc.data().as_ffi(),
            speaker.data().as_ffi(),
            text,
        ) {
            tracing::error!(?npc, "Lua onNpcSay failed: {e}");
        }
    }

    fn on_npc_think(
        &self,
        npc: CreatureId,
        callback: tfs_rust_content::npcs::NpcCallbackId,
        interval_ms: u32,
    ) {
        if let Err(e) =
            self.runtime
                .call_npc_callback_think(callback, npc.data().as_ffi(), interval_ms)
        {
            tracing::error!(?npc, "Lua onNpcThink failed: {e}");
        }
    }

    fn on_npc_custom_predicate(
        &self,
        npc: CreatureId,
        player: CreatureId,
        callback: tfs_rust_content::npcs::NpcCallbackId,
    ) -> bool {
        match self.runtime.call_npc_callback_with_player(
            callback,
            npc.data().as_ffi(),
            player.data().as_ffi(),
        ) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!(?npc, ?player, "Lua custom predicate failed: {e}");
                false
            }
        }
    }

    fn on_npc_custom_action(
        &self,
        npc: CreatureId,
        player: CreatureId,
        callback: tfs_rust_content::npcs::NpcCallbackId,
        vars: &mut tfs_rust_content::npcs::NpcCustomVars,
    ) -> bool {
        match self.runtime.call_npc_custom_action(
            callback,
            npc.data().as_ffi(),
            player.data().as_ffi(),
            vars,
        ) {
            // A `false` return is the script's own choice, not a failure.
            Ok(_) => true,
            Err(e) => {
                tracing::error!(?npc, ?player, "Lua custom action failed: {e}");
                false
            }
        }
    }

    fn on_npc_shop_buy(
        &self,
        _npc: CreatureId,
        player: CreatureId,
        item_id: ItemTypeId,
        sub_type: u8,
        amount: u8,
        ignore_cap: bool,
        in_backpacks: bool,
    ) -> bool {
        let (has_buy, _) = self.runtime.has_shop_callbacks(player.data().as_ffi());
        if !has_buy {
            return false;
        }
        match self.runtime.call_shop_buy(
            player.data().as_ffi(),
            item_id.get(),
            sub_type,
            amount,
            ignore_cap,
            in_backpacks,
        ) {
            Ok(()) => true,
            Err(e) => {
                tracing::error!(?player, ?item_id, "Lua shop buy failed: {e}");
                true
            }
        }
    }

    fn on_npc_shop_sell(
        &self,
        _npc: CreatureId,
        player: CreatureId,
        item_id: ItemTypeId,
        sub_type: u8,
        amount: u8,
        ignore_equipped: bool,
    ) -> bool {
        let (_, has_sell) = self.runtime.has_shop_callbacks(player.data().as_ffi());
        if !has_sell {
            return false;
        }
        match self.runtime.call_shop_sell(
            player.data().as_ffi(),
            item_id.get(),
            sub_type,
            amount,
            ignore_equipped,
        ) {
            Ok(()) => true,
            Err(e) => {
                tracing::error!(?player, ?item_id, "Lua shop sell failed: {e}");
                true
            }
        }
    }

    fn on_npc_shop_close(&self, _npc: CreatureId, _player: CreatureId) {}

    fn clear_player_shop_lua_callbacks(&self, player: CreatureId) {
        self.runtime.clear_shop_callbacks(player.data().as_ffi());
    }

    fn on_monster_spawned(
        &self,
        creature: CreatureId,
        pos: Position,
        startup: bool,
        artificial: bool,
    ) {
        if let Err(e) = self.runtime.call_monster_on_spawned(
            creature.data().as_ffi(),
            pos.x,
            pos.y,
            pos.z,
            startup,
            artificial,
        ) {
            tracing::error!(
                ?creature,
                "Lua Monster:onSpawn / EventCallback onSpawn failed: {e}"
            );
        }
    }

    fn has_monster_spawned_callback(&self) -> bool {
        self.runtime.has_event_callback(EVENT_CALLBACK_ONSPAWN)
    }

    fn on_player_move_item(
        &self,
        player: CreatureId,
        item: ItemId,
        count: u16,
        from_pos: Position,
        to_pos: Position,
        from_cylinder: EventCylinder,
        to_cylinder: EventCylinder,
    ) -> Result<(), ReturnValue> {
        let mut rv = Ok(());
        match self.runtime.call_player_on_move_item(
            player.data().as_ffi(),
            item.data().as_ffi(),
            count,
            from_pos.x,
            from_pos.y,
            from_pos.z,
            to_pos.x,
            to_pos.y,
            to_pos.z,
            event_cyl_to_lua(from_cylinder),
            event_cyl_to_lua(to_cylinder),
        ) {
            Ok(n) => rv = ReturnValue::from_script_int(n).into_result(),
            Err(e) => {
                tracing::error!(?player, ?item, "Lua EventCallback onMoveItem failed: {e}");
            }
        }

        rv
    }

    fn on_player_item_moved(
        &self,
        player: CreatureId,
        item: ItemId,
        count: u16,
        from_pos: Position,
        to_pos: Position,
        from_cylinder: EventCylinder,
        to_cylinder: EventCylinder,
    ) {
        if let Err(e) = self.runtime.call_player_on_item_moved(
            player.data().as_ffi(),
            item.data().as_ffi(),
            count,
            from_pos.x,
            from_pos.y,
            from_pos.z,
            to_pos.x,
            to_pos.y,
            to_pos.z,
            event_cyl_to_lua(from_cylinder),
            event_cyl_to_lua(to_cylinder),
        ) {
            tracing::error!(?player, ?item, "Lua EventCallback onItemMoved failed: {e}");
        }
    }

    fn on_player_report_bug(&self, player: CreatureId, message: &str, pos: Position, category: u8) {
        if let Err(e) = self.runtime.call_player_on_report_bug(
            player.data().as_ffi(),
            message,
            pos.x,
            pos.y,
            pos.z,
            category,
        ) {
            tracing::error!(?player, "Lua EventCallback onReportBug failed: {e}");
        }
    }

    fn reload_npcs(
        &mut self,
        items: &tfs_rust_content::items::ItemDatabase,
    ) -> Option<Result<tfs_rust_content::npcs::NpcDatabase, String>> {
        if self.data_dir.as_os_str().is_empty() {
            return None;
        }
        let (result, old) = self.runtime.reload_npc_definitions(&self.data_dir, items);
        self.npc_reload_old = Some(old);
        Some(result)
    }

    fn finish_npc_reload(&mut self, commit: bool) {
        if let Some(old) = self.npc_reload_old.take() {
            self.runtime.finish_npc_reload(&old, commit);
        }
    }

    fn reload_scripts(&mut self, reload_type: i32) {
        const ALL: i32 = 0;
        const SCRIPTS: i32 = 13;
        const TALKACTIONS: i32 = 15;
        if self.data_dir.as_os_str().is_empty() {
            tracing::info!(reload_type, "Game.reload: no data dir; log-only");
            return;
        }
        if reload_type == TALKACTIONS || reload_type == ALL {
            match load_all_talkaction_scripts(&mut self.runtime, &self.data_dir) {
                Ok(defs) => {
                    self.talkactions = TalkActionRegistry::from_defs(defs);
                    tracing::info!(
                        count = self.talkactions.entries.len(),
                        "Game.reload: talkactions rescanned"
                    );
                }
                Err(e) => tracing::warn!(error = %e, "Game.reload: talkactions failed"),
            }
        }
        if (reload_type == SCRIPTS || reload_type == ALL)
            && let Err(e) = load_scripts_interface(&self.runtime, &self.data_dir)
        {
            tracing::warn!(error = %e, "Game.reload: scripts-interface failed");
        }
        if reload_type != ALL && reload_type != SCRIPTS && reload_type != TALKACTIONS {
            tracing::info!(reload_type, "Game.reload: type not implemented (ok)");
        }
    }

    fn channel_can_join(&self, channel_id: u16, player: CreatureId) -> bool {
        let Some(hook) = self
            .chat_hooks
            .get(channel_id)
            .and_then(|set| set.can_join.as_ref())
        else {
            return true;
        };
        match self
            .runtime
            .call_channel_can_join(hook, player.data().as_ffi())
        {
            Ok(allowed) => allowed,
            Err(e) => {
                tracing::error!(channel_id, ?player, "channel canJoin failed: {e}");
                false
            }
        }
    }

    fn channel_on_join(&self, channel_id: u16, player: CreatureId) {
        let Some(hook) = self
            .chat_hooks
            .get(channel_id)
            .and_then(|set| set.on_join.as_ref())
        else {
            return;
        };
        if let Err(e) = self
            .runtime
            .call_channel_on_join(hook, player.data().as_ffi())
        {
            tracing::error!(channel_id, ?player, "channel onJoin failed: {e}");
        }
    }

    fn channel_on_leave(&self, channel_id: u16, player: CreatureId) {
        let Some(hook) = self
            .chat_hooks
            .get(channel_id)
            .and_then(|set| set.on_leave.as_ref())
        else {
            return;
        };
        if let Err(e) = self
            .runtime
            .call_channel_on_leave(hook, player.data().as_ffi())
        {
            tracing::error!(channel_id, ?player, "channel onLeave failed: {e}");
        }
    }

    fn channel_on_speak(
        &self,
        channel_id: u16,
        player: CreatureId,
        speak_type: u8,
        message: &str,
    ) -> ChannelSpeakResult {
        let Some(hook) = self
            .chat_hooks
            .get(channel_id)
            .and_then(|set| set.on_speak.as_ref())
        else {
            return ChannelSpeakResult::Keep;
        };
        match self.runtime.call_channel_on_speak(
            hook,
            player.data().as_ffi(),
            i32::from(speak_type),
            message,
        ) {
            Ok(value) => interpret_channel_speak(value),
            Err(e) => {
                tracing::error!(channel_id, ?player, "channel onSpeak failed: {e}");
                ChannelSpeakResult::Cancel
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn interpret_channel_speak(value: mlua::Value) -> ChannelSpeakResult {
    match value {
        mlua::Value::Boolean(false) => ChannelSpeakResult::Cancel,
        mlua::Value::Integer(n) => {
            u8::try_from(n).map_or(ChannelSpeakResult::Keep, ChannelSpeakResult::Retype)
        }
        mlua::Value::Number(n) if n.is_finite() && (0.0..=f64::from(u8::MAX)).contains(&n) => {
            ChannelSpeakResult::Retype(n as u8)
        }
        _ => ChannelSpeakResult::Keep,
    }
}

fn event_cyl_to_lua(cyl: EventCylinder) -> MoveItemCylinder {
    match cyl {
        EventCylinder::Tile(pos) => MoveItemCylinder::Tile {
            x: pos.x,
            y: pos.y,
            z: pos.z,
        },
        EventCylinder::Container(id) => MoveItemCylinder::Container {
            item: id.data().as_ffi(),
        },
        EventCylinder::Inventory(id) => MoveItemCylinder::Inventory {
            player: id.data().as_ffi(),
        },
    }
}
