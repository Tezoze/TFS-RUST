//! Lua / script event surface injected into `GameWorld`.
//!
//! `EventDispatcher` uses [`tfs_rust_common::ScriptContext`] — not `tfs-rust-lua` — so
//! core's event trait stays lua-crate-agnostic (one-way: core → lua at wiring time only).
// C++ reference: `CreatureEvent::dispatch`, `LuaScriptInterface` hooks.

use crate::ids::{CreatureId, ItemId};
use crate::return_value::ReturnValue;
use std::any::Any;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_content::npcs::NpcCallbackId;

/// Snapshot of a tile item for MoveEvent lookup (`getEvent(Item*)`).
///
/// C++ `MoveEvents::onItemMove` / `onCreatureMove` iterate tile things and pass
/// each item's type + actionid — `movement.cpp:366-397`, `477-515`.
#[derive(Clone, Copy, Debug)]
pub struct TileMoveEventItem {
    pub item_id: ItemId,
    pub item_type: ItemTypeId,
    pub action_id: u16,
    pub unique_id: u16,
}

/// Cylinder identity for player move-item EventCallbacks.
#[derive(Clone, Copy, Debug)]
pub enum EventCylinder {
    Tile(Position),
    Container(ItemId),
    Inventory(CreatureId),
}

/// Talkaction dispatch result — mirrors C++ `TalkActionResult_t`
/// (`talkaction.h:13-17`).
///
/// - `NotMatched` — no talkaction matched the text; continue to spell check.
/// - `Continue` — talkaction matched, `onSay` returned `true` (C++
///   `TALKACTION_CONTINUE`); fall through to spell check / normal chat.
/// - `Break` — talkaction matched, `onSay` returned `false` (C++
///   `TALKACTION_BREAK`); text is consumed, do not broadcast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TalkActionResult {
    NotMatched,
    Continue,
    Break,
}

/// Script and engine events. Default bodies are no-ops until `tfs-rust-lua` implements dispatch.
pub trait EventDispatcher {
    /// Run a Lua chunk in the scripts' runtime (the parity simulator's `world lua` line).
    fn exec_chunk(&self, _name: &str, _chunk: &str) -> Result<(), String> {
        Err("no Lua runtime".into())
    }
    /// Returns `false` to refuse the login (TFS `Player::onPlacedCreature` → `kickPlayer`).
    fn on_login(&self, _creature: CreatureId) -> bool {
        true
    }
    /// Returns `false` to cancel logout (772/TFS `playerLogout` / `onLogout`).
    fn on_logout(&self, _creature: CreatureId) -> bool {
        true
    }
    fn on_think(&self, _creature: CreatureId, _interval_ms: u32) {}
    fn on_prepare_death(&self, _creature: CreatureId) {}
    /// `registered_events` are the victim's `player:registerEvent` names (TFS `eventsList`).
    /// `death` carries the corpse and unjustified marks (TFS `executeOnDeath`).
    fn on_death(
        &self,
        _creature: CreatureId,
        _killer: Option<CreatureId>,
        _death: crate::death::DeathEventInfo,
        _registered_events: &[String],
    ) {
    }
    /// `registered_events` are the killer's registered names.
    fn on_kill(&self, _killer: CreatureId, _target: CreatureId, _registered_events: &[String]) {}
    /// TFS `Creature::onWalkComplete` — walk queue empty after `getNextStep` false (`src/creature.cpp` ~215–219).
    fn on_walk_complete(&self, _creature: CreatureId) {}
    fn on_advance(&self, _creature: CreatureId, _skill: u8, _old_level: u32, _new_level: u32) {}
    fn on_startup(&self) {}
    fn on_shutdown(&self) {}
    /// TFS `Game::checkPlayersRecord` → `GLOBALEVENT_RECORD` (`game.cpp`).
    fn on_record(&self, _current: u32, _old: u32) {}
    /// C++ `Events::eventMonsterOnSpawn` — default allow (`events.cpp`).
    fn on_monster_spawn(&self, _name: &str, _pos: Position, _startup: bool) -> bool {
        true
    }
    /// After native spawn loot + first combat recompute. Mutate-only (rarity).
    /// Never conflated with [`Self::on_monster_spawn`] so a script cannot cancel
    /// the spawn by falling off the end of `onSpawn`.
    ///
    /// `EVENT_CALLBACK_ONDROPLOOT` is intentionally not dispatched from here
    /// or from death — loot is spawn-rolled natively (Phase 4.4).
    fn on_monster_spawned(
        &self,
        _creature: CreatureId,
        _pos: Position,
        _startup: bool,
        _artificial: bool,
    ) {
    }

    /// True when a mutate callback may change spawn inventory / equipment.
    /// Default false so tests and Null skip a second combat recompute.
    fn has_monster_spawned_callback(&self) -> bool {
        false
    }

    /// TFS `Events::eventPlayerOnMoveItem` — after native `queryAdd`, before transfer.
    fn on_player_move_item(
        &self,
        _player: CreatureId,
        _item: ItemId,
        _count: u16,
        _from_pos: Position,
        _to_pos: Position,
        _from_cylinder: EventCylinder,
        _to_cylinder: EventCylinder,
    ) -> Result<(), ReturnValue> {
        Ok(())
    }

    /// TFS `Events::eventPlayerOnItemMoved` — after a successful transfer.
    fn on_player_item_moved(
        &self,
        _player: CreatureId,
        _item: ItemId,
        _count: u16,
        _from_pos: Position,
        _to_pos: Position,
        _from_cylinder: EventCylinder,
        _to_cylinder: EventCylinder,
    ) {
    }

    /// TFS `Events::eventPlayerOnReportBug` — `GamePacket::BugReport`.
    fn on_player_report_bug(
        &self,
        _player: CreatureId,
        _message: &str,
        _pos: Position,
        _category: u8,
    ) {
    }
    /// TFS `MoveEvents::onPlayerEquip` with `isCheck == true` — `player.cpp` `queryAdd`.
    fn on_player_equip_check(
        &self,
        _player: CreatureId,
        _item: ItemId,
        _item_type: ItemTypeId,
        _slot: u8,
        _player_level: u32,
    ) -> Result<(), ReturnValue> {
        Ok(())
    }
    /// TFS `MoveEvent::onPlayerEquip` — `player.cpp` `postAddNotification` (`g_moveEvents->onPlayerEquip`).
    fn on_player_equip(
        &self,
        _player: CreatureId,
        _item: ItemId,
        _item_type: ItemTypeId,
        _slot: u8,
        _player_level: u32,
    ) {
    }
    /// TFS `MoveEvent::onPlayerDeEquip` — `postRemoveNotification` (`g_moveEvents->onPlayerDeEquip`).
    fn on_player_deequip(
        &self,
        _player: CreatureId,
        _item: ItemId,
        _item_type: ItemTypeId,
        _slot: u8,
        _player_level: u32,
    ) {
    }
    /// TFS `Events::eventPlayerOnInventoryUpdate` — `player.cpp` `postAddNotification` / `postRemoveNotification`.
    fn on_player_inventory_update(
        &self,
        _player: CreatureId,
        _item: ItemId,
        _slot: u8,
        _equip: bool,
    ) {
    }

    /// TFS `MoveEvents::onItemMove` — `movement.cpp:477-515`.
    ///
    /// Fired from tile post-add / post-remove **after** the cylinder change. Lua
    /// `false` is discarded (does not undo). Actor is not passed.
    fn on_item_move(
        &self,
        _item: ItemId,
        _item_type: ItemTypeId,
        _action_id: u16,
        _unique_id: u16,
        _pos: Position,
        _is_add: bool,
        _tile_items: &[TileMoveEventItem],
    ) {
    }

    /// TFS `MoveEvent::onStepOut` — creature/item leaving a tile.
    ///
    /// `pos` = tile being left; `from_pos` = creature last position (Lua 4th arg).
    /// `action_id` / `unique_id` feed `MoveEvents::getEvent` (uid → aid → itemid).
    fn on_step_out(
        &self,
        _actor: Option<CreatureId>,
        _item: ItemId,
        _item_type: ItemTypeId,
        _action_id: u16,
        _unique_id: u16,
        _pos: Position,
        _from_pos: Position,
    ) -> bool {
        true
    }

    /// TFS `MoveEvent::onStepIn` — creature/item entering a tile.
    ///
    /// `pos` = tile entered; `from_pos` = creature last position (Lua 4th arg).
    /// `action_id` / `unique_id` feed `MoveEvents::getEvent` (uid → aid → itemid).
    fn on_step_in(
        &self,
        _actor: Option<CreatureId>,
        _item: ItemId,
        _item_type: ItemTypeId,
        _action_id: u16,
        _unique_id: u16,
        _pos: Position,
        _from_pos: Position,
    ) -> bool {
        true
    }

    /// HashMap membership for StepIn (`true`) / StepOut (`false`) — no Lua.
    fn has_creature_move_event(
        &self,
        _step_in: bool,
        _item_type: ItemTypeId,
        _action_id: u16,
        _unique_id: u16,
    ) -> bool {
        false
    }

    /// Whether an AddItem / RemoveItem event for this item resolves to an item-id registration
    /// (not a unique-id or action-id one). `tile_item` selects the tile-item variant
    /// (`AddItemItemTile` / `RemoveItemItemTile`). Membership only, no Lua.
    fn has_item_id_move_event(
        &self,
        _is_add: bool,
        _tile_item: bool,
        _item_type: ItemTypeId,
        _action_id: u16,
        _unique_id: u16,
    ) -> bool {
        false
    }

    /// Total MoveEvent registrations in the Lua registry (boot metrics).
    fn move_event_registration_count(&self) -> usize {
        0
    }

    /// EventCallback types with at least one registered handler (boot metrics).
    fn event_callback_registered_type_count(&self) -> usize {
        0
    }

    /// TFS `Creature::onCreatureSay` — per-creature hear callback (e.g. NPC dialog,
    /// creaturescript). C++ fires this for **every** spectator including the speaker
    /// (`game.cpp:3540`). Default no-op until the NPC/creaturescript Lua runtime lands.
    // C++ reference: `Creature::onCreatureSay` — `creature.cpp`; `Game::internalCreatureSay`
    // event-method loop — `gameserver/src/game.cpp:3538-3544`.
    fn on_creature_say(
        &self,
        _hearer: CreatureId,
        _speaker: CreatureId,
        _speak_type: u8,
        _text: &str,
    ) {
    }

    /// TFS `Events::eventCreatureOnHear` — script-side hear hook, **excludes self**
    /// (`creature != spectator`, `game.cpp:3541-3543`). Default no-op; the Lua
    /// creaturescript body is out of scope for the chat plan (§1 non-goals) but the
    /// call site is wired now so it doesn't need revisiting later.
    // C++ reference: `Events::eventCreatureOnHear` — `gameserver/src/game.cpp:3542`.
    fn on_hear(&self, _hearer: CreatureId, _speaker: CreatureId, _text: &str, _speak_type: u8) {}

    /// Execute a fired `addEvent` timer callback.
    ///
    /// C++ reference: `LuaEnvironment::executeTimerEvent` (`luascript.cpp:18238`).
    /// Called from the game loop when `GameCommand::LuaCallback { event_id }` arrives.
    /// Returns `true` if the event was found and executed.
    fn execute_timer_event(&self, _event_id: u64) -> bool {
        false
    }

    /// CH-6: Dispatch a talkaction (`/i`, `/a`, …) — `talkaction.cpp:84-134`
    /// `TalkActions::playerSaySpell`. Looks up `text` in the talkaction
    /// registry, and if matched, calls the `onSay` Lua callback. Returns
    /// [`TalkActionResult::NotMatched`] if no talkaction matched,
    /// [`TalkActionResult::Continue`] if `onSay` returned `true` (C++
    /// `TALKACTION_CONTINUE` — fall through to spells), or
    /// [`TalkActionResult::Break`] if `onSay` returned `false` (C++
    /// `TALKACTION_BREAK` — consumed).
    fn dispatch_talkaction(&self, _text: &str, _creature: CreatureId) -> TalkActionResult {
        TalkActionResult::NotMatched
    }

    /// PC-3a: Dispatch a spell's `onCastSpell` Lua callback.
    ///
    /// C++ reference: `InstantSpell::castSpell` → `LuaEnvironment::callLuaFunction`
    /// (`spells.cpp` / `luascript.cpp:363` `getEvent`). The callback receives
    /// `(creature, variant)` and returns `true` on success.
    ///
    /// Returns `true` if the callback was found and executed successfully,
    /// `false` if no callback is registered for `spell_words` or the callback
    /// returned `false`.
    fn dispatch_on_cast_spell(
        &self,
        _spell_words: &str,
        _creature: CreatureId,
        _need_direction: bool,
        _has_param: bool,
        _param: &str,
    ) -> bool {
        false
    }

    /// An instant spell's `onCastSpell` with the caster's target as the variant
    /// (`VARIANT_NUMBER`): 8.1 `needTarget` spells and strikes aimed at the target.
    fn dispatch_on_cast_spell_at(
        &self,
        _spell_words: &str,
        _creature: CreatureId,
        _target: CreatureId,
    ) -> bool {
        false
    }

    /// PC-3a Gap 6: Dispatch a rune `onCastSpell` callback keyed by `rune:{id}`.
    ///
    /// `target_creature` is `Some` for `needTarget` runes (`VARIANT_NUMBER`);
    /// otherwise `target_pos` is used (`VARIANT_POSITION`).
    fn dispatch_on_cast_rune(
        &self,
        _rune_id: u16,
        _creature: CreatureId,
        _target_creature: Option<CreatureId>,
        _target_pos: Option<(u16, u16, u8)>,
    ) -> bool {
        false
    }

    /// Action `onUse` — `actions.cpp` `Action::executeUse`.
    ///
    /// Returns `true` if a script handled the use (skip native fallthrough).
    /// `item_type` / `action_id` / `unique_id` drive `Actions::getAction`.
    /// `is_hotkey` is the 6th Lua arg (`callFunction(6)`).
    #[allow(clippy::too_many_arguments)]
    fn dispatch_on_use_action(
        &self,
        _player: CreatureId,
        _item: ItemId,
        _item_type: ItemTypeId,
        _action_id: u16,
        _unique_id: u16,
        _from: Position,
        _target_item: Option<ItemId>,
        _target_creature: Option<CreatureId>,
        _to: Position,
        _is_hotkey: bool,
    ) -> bool {
        false
    }

    /// HashMap membership for `onUse` — skip the Lua mutation scope on miss.
    fn has_use_action(&self, _item_type: ItemTypeId, _action_id: u16, _unique_id: u16) -> bool {
        false
    }

    /// Whether the action that takes this item comes from the operator's own folder. It runs
    /// before the server's native rules for the item (food, keys, doors, tools).
    fn has_own_use_action(&self, _item_type: ItemTypeId, _action_id: u16, _unique_id: u16) -> bool {
        false
    }

    /// Run it. `ids`: item type, action id and unique id.
    #[allow(clippy::too_many_arguments)]
    fn dispatch_own_use_action(
        &self,
        _player: CreatureId,
        _item: ItemId,
        _ids: (ItemTypeId, u16, u16),
        _from: Position,
        _target_item: Option<ItemId>,
        _target_creature: Option<CreatureId>,
        _to: Position,
        _is_hotkey: bool,
    ) -> bool {
        false
    }

    /// TFS `Action::getAllowFarUse` — `actions.h`. ToDo Use Obj2 arm
    /// (`Actions::canExecuteAction` → `canUseFar`).
    fn action_allows_far_use(&self, _item_type: ItemTypeId, _action_id: u16) -> bool {
        false
    }

    /// TFS `Weapon::executeUseWeapon` — `weapons.cpp:485`.
    /// Hit → `VARIANT_NUMBER`; miss → `VARIANT_POSITION` at drop tile.
    fn dispatch_on_use_weapon(
        &self,
        _item_id: ItemTypeId,
        _creature: CreatureId,
        _target_creature: Option<CreatureId>,
        _target_pos: Option<(u16, u16, u8)>,
        _hit: bool,
    ) -> bool {
        false
    }

    /// Whether an `onUseWeapon` callback is registered for this item id.
    fn has_weapon_on_use(&self, _item_id: ItemTypeId) -> bool {
        false
    }

    /// NPC-7: lifecycle / custom dialogue callbacks (opaque [`NpcCallbackId`]).
    fn on_npc_appear(&self, _npc: CreatureId, _callback: NpcCallbackId) {}
    fn on_npc_disappear(&self, _npc: CreatureId, _callback: NpcCallbackId) {}
    /// TFS `onCreatureAppear` / `onCreatureDisappear` (no positions) or `onCreatureMove`
    /// (with positions) for another creature near the NPC.
    fn on_npc_creature_event(
        &self,
        _npc: CreatureId,
        _callback: NpcCallbackId,
        _creature: CreatureId,
        _positions: Option<(Position, Position)>,
    ) {
    }
    fn on_npc_move(
        &self,
        _npc: CreatureId,
        _callback: NpcCallbackId,
        _from: Position,
        _to: Position,
    ) {
    }
    fn on_npc_say(
        &self,
        _npc: CreatureId,
        _callback: NpcCallbackId,
        _speaker: CreatureId,
        _text: &str,
    ) {
    }
    fn on_npc_think(&self, _npc: CreatureId, _callback: NpcCallbackId, _interval_ms: u32) {}
    /// Custom dialogue predicate — `true` to keep the rule candidate.
    fn on_npc_custom_predicate(
        &self,
        _npc: CreatureId,
        _player: CreatureId,
        _callback: NpcCallbackId,
    ) -> bool {
        false
    }
    /// Custom dialogue action — `true` if the callback ran without a Lua error (whatever it
    /// returned). The callback may
    /// change the conversation registers in `vars`.
    fn on_npc_custom_action(
        &self,
        _npc: CreatureId,
        _player: CreatureId,
        _callback: NpcCallbackId,
        _vars: &mut tfs_rust_content::npcs::NpcCustomVars,
    ) -> bool {
        false
    }
    /// NPC shop buy callback — returns `true` when a per-player Lua callback ran.
    fn on_npc_shop_buy(
        &self,
        _npc: CreatureId,
        _player: CreatureId,
        _item_id: ItemTypeId,
        _sub_type: u8,
        _amount: u8,
        _ignore_cap: bool,
        _in_backpacks: bool,
    ) -> bool {
        false
    }
    /// NPC shop sell callback — returns `true` when a per-player Lua callback ran.
    fn on_npc_shop_sell(
        &self,
        _npc: CreatureId,
        _player: CreatureId,
        _item_id: ItemTypeId,
        _sub_type: u8,
        _amount: u8,
        _ignore_equipped: bool,
    ) -> bool {
        false
    }
    fn on_npc_shop_close(&self, _npc: CreatureId, _player: CreatureId) {}
    /// Drop per-player shop Lua callback refs on close/logout.
    fn clear_player_shop_lua_callbacks(&self, _player: CreatureId) {}

    /// `Game.reload(type)` — TFS `luaGameReload`. Default no-op (Null dispatcher).
    fn reload_scripts(&mut self, _reload_type: i32) {}

    /// `/reload npcs`, step 1: load the NPC scripts again. `None` when this dispatcher
    /// cannot. The new callbacks and the old ones both stay valid until
    /// [`Self::finish_npc_reload`].
    fn reload_npcs(
        &mut self,
        _items: &tfs_rust_content::items::ItemDatabase,
    ) -> Option<Result<tfs_rust_content::npcs::NpcDatabase, String>> {
        None
    }

    /// `/reload npcs`, step 2: `commit` keeps the new callbacks, otherwise the old ones.
    fn finish_npc_reload(&mut self, _commit: bool) {}

    /// Pack `Channel.canJoin`. No hook means the native check already decided.
    fn channel_can_join(&self, _channel_id: u16, _player: CreatureId) -> bool {
        true
    }

    /// Pack `Channel.onJoin`. No-op when the channel has no hook.
    fn channel_on_join(&self, _channel_id: u16, _player: CreatureId) {}

    /// Pack `Channel.onLeave`. No-op when the channel has no hook.
    fn channel_on_leave(&self, _channel_id: u16, _player: CreatureId) {}

    /// Pack `Channel.onSpeak`. [`ChannelSpeakResult::Keep`] when there is no hook.
    fn channel_on_speak(
        &self,
        _channel_id: u16,
        _player: CreatureId,
        _speak_type: u8,
        _message: &str,
    ) -> crate::chat::hooks::ChannelSpeakResult {
        crate::chat::hooks::ChannelSpeakResult::Keep
    }

    /// Downcast to `Any` for runtime type checking (e.g., to access Lua runtime).
    fn as_any(&self) -> &dyn Any
    where
        Self: Sized;

    /// Downcast to `Any` for mutable runtime type checking (e.g., to inject
    /// the talkaction registry into `LuaEventDispatcher` after construction).
    fn as_any_mut(&mut self) -> &mut dyn Any
    where
        Self: Sized;
}

/// Default no-op dispatcher for tests and early wiring.
#[derive(Debug, Default)]
pub struct NullEventDispatcher;

impl EventDispatcher for NullEventDispatcher {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
