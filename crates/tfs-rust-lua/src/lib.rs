//! Lua scripting infrastructure for Australis.
//!
//! This crate provides the Lua VM, script loading, and userdata bindings
//! for game scripts. It maintains TFS compatibility while using idiomatic Rust.

// Test fixtures build item types field by field; production code keeps the lint.
#![cfg_attr(test, allow(clippy::field_reassign_with_default))]

pub mod actions;
mod aid_move_compile;
pub mod chat_channels;
mod class_registry;
pub mod combat_enums;
pub mod combat_scripts;
pub mod constants;
pub mod context;
mod creature_events;
mod data_lib_native;
mod event_callback;
mod global_events;
mod instruction_budget;
pub mod lua_creature_id;
pub mod lua_database;
pub mod lua_defs;
pub mod lua_game;
pub mod lua_mutation;
mod monster_spawn;
pub mod move_events;
pub mod npc_dialogue;
pub mod npc_loader;
mod npc_shop;
pub mod npc_type;
pub mod own_scripts;
mod player_move_item;
mod player_report_bug;
pub mod runtime;
mod script_depth;
pub mod script_error;
pub mod script_host;
mod scripts_interface;
mod spell_combat_compile;
mod stdlib_allowlist;
pub mod talkactions;
pub mod timer_events;
pub mod tool_use;
pub mod userdata;
mod world_random;
pub mod world_scope;

// Re-export commonly used types
pub use actions::{
    ActionDef, assert_required_data_globals, exec_era_formulas, exec_era_formulas_in,
    inject_door_tables_from_global, inject_era_formulas, load_action_scripts, load_data_lib,
};
pub use aid_move_compile::{
    AidMoveEffectSpec, AidMoveGate, AidMoveRelocSpec, CompiledAidMoveEntry, EffectPosition,
    RelocFrom, RelocTo, compile_aid_move_handlers, compile_aid_move_handlers_in,
};
pub use chat_channels::{ChatChannelDef, load_chat_channel_scripts};
pub use constants::register_constants;
pub use context::{
    CreatureData, CreatureId, ItemData, ItemId, ItemRef, LuaContext, with_lua_context,
};
pub use creature_events::{CreatureEventKind, DeathEventArgs, is_blocked_creature_event_name};
pub use data_lib_native::register_data_lib_native;
pub use event_callback::{
    EVENT_CALLBACK_ONITEMMOVED, EVENT_CALLBACK_ONMOVEITEM, EVENT_CALLBACK_ONREPORTBUG,
    EVENT_CALLBACK_ONSPAWN,
};
pub use instruction_budget::DEFAULT_LUA_INSTRUCTION_BUDGET;
pub use lua_database::{
    LuaDbBridge, LuaDbOutcome, LuaDbRequest, register_lua_database, register_lua_db_bridge,
};
pub use lua_mutation::{
    CombatExecuteRequest, ConditionApplySpec, ConjureRequest, LuaMoveDestination, QuestChestSpec,
    QuestRewardSpec, ToolUseKind, ToolUseRequest, call_combat_execute, call_create_npc,
    call_do_challenge_creature, call_do_target_combat_health, call_game_reload,
    call_lua_add_condition, call_lua_add_health, call_lua_add_item, call_lua_add_item_ex,
    call_lua_add_item_full, call_lua_add_mana, call_lua_add_mana_spent, call_lua_add_skill_tries,
    call_lua_bank_deposit, call_lua_bank_withdraw, call_lua_conjure_item,
    call_lua_container_add_item, call_lua_game_create_item, call_lua_game_create_tile,
    call_lua_get_depot_chest, call_lua_get_inbox, call_lua_item_decay, call_lua_item_move_to,
    call_lua_item_remove, call_lua_item_set_decay, call_lua_item_transform, call_lua_npc_say,
    call_lua_npc_set_focus, call_lua_remove_condition, call_lua_remove_item,
    call_lua_send_cancel_message, call_lua_send_channel_message, call_lua_send_magic_effect,
    call_lua_set_action_id, call_lua_set_in_fight, call_lua_set_store_item, call_lua_set_unique_id,
    call_lua_tile_add_item, call_npc_set_master_pos, call_party_set_shared_experience,
    call_set_game_state, call_start_raid,
};
pub use move_events::{
    MoveEventDef, MoveEventEntry, MoveEventKind, MoveEventsRegistry, load_move_event_scripts,
    merge_move_event_defs,
};
pub use npc_dialogue::{NpcDialogueProgram, register_npc_dialogue};
pub use npc_type::{NpcTypeBuilder, PendingNpc, register_npc_type};
pub use own_scripts::OwnScripts;
pub use player_move_item::MoveItemCylinder;
pub use runtime::{
    CallbackRef, DEFAULT_LUA_MEMORY_LIMIT_BYTES, LuaError, LuaRuntime, PendingAction,
    PendingChatChannel, PendingMoveEvent, PendingTalkAction, RegisterLuaFunctions,
};
pub use script_depth::{MAX_SCRIPT_DEPTH, SCRIPT_DEPTH_EXCEEDED};
pub use script_error::{ScriptError, ScriptResult};
pub use script_host::{BankRequest, ScriptHost};
pub use scripts_interface::load_scripts_interface;
pub use spell_combat_compile::{
    AdditiveSpell, CompiledNativeSpellCombat, CompiledSpellDamage, compile_native_spell_combats,
    compile_native_spell_combats_in,
};
pub use talkactions::{TalkActionDef, load_all_talkaction_scripts, load_talkaction_scripts};
pub use timer_events::{
    TimerEventDesc, TimerEvents, TimerScheduler, execute_timer_event,
    register_add_event_stop_event, set_timer_scheduler,
};
pub use userdata::combat::{AreaCombat, oriented_area_offsets};
pub use userdata::{
    ConditionBuilder, ContainerRef, NpcRef, VocationRef, register_condition_metatable,
    register_container_metatable, register_creature_metatable, register_item_metatable,
    register_monster_metatable, register_npc_metatable, register_vocation_metatable,
};
pub use world_scope::{
    current_ctx, lua_context_active, lua_mutation_scope_active, with_lua_mutation_scope,
    with_lua_world,
};
