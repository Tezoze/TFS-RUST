//! Simulation core: map, entities, config, scheduler hooks.

// Test code builds fixtures field by field and indexes small grids by loop counter; those
// style lints stay on for production code (`cargo clippy --all-targets` in CI).
#![cfg_attr(
    test,
    allow(
        clippy::field_reassign_with_default,
        clippy::needless_range_loop,
        clippy::explicit_counter_loop,
        clippy::type_complexity,
        clippy::drop_non_drop
    )
)]
// C++ reference: `game.cpp`, `map.cpp`, `configmanager.cpp` (see per-module comments).

mod actions;
mod aid_move_events;
mod bed;
mod blessing;
pub mod chat;
mod chat_hooks;
mod chat_talk;
mod clear_field;
pub mod combat;
mod communication_log;
pub mod condition;
mod condition_blob;
pub mod config;
mod conjure;
mod connection_logout;
mod connections;
pub mod container;
mod container_close_772;
mod container_ops;
mod container_ui;
mod create_at_creature;
pub mod creature;
mod creature_death_defer;
mod creature_lib;
mod creature_scan;
pub mod creature_store;
mod creature_think;
mod creature_todo;
pub mod cylinder;
mod damage_notify;
#[cfg(test)]
mod data_pack_lua_tests;
mod db_writer;
mod death;
mod death_record;
mod decay;
mod decay_apply;
mod delete_at_creature;
mod depot_append;
mod doors;
pub mod event_dispatcher;
mod exhaust;
mod floor_change_use;
mod food_772;
pub mod formulas;
pub mod game_loop;
mod game_map_helpers;
mod game_state;
pub mod game_world;
mod game_world_chat;
mod game_world_inventory;
mod game_world_item_cylinder;
mod game_world_item_move;
mod game_world_lifecycle;
mod game_world_lua_tools;
mod game_world_outfit;
mod game_world_player_rotate;
mod game_world_player_throw;
mod game_world_save;
mod game_world_script;
mod game_world_spectators;
mod game_world_tick;
pub mod guild;
mod hotkey_use;
pub mod house;
pub mod house_save_links;
mod idle_stimulus;
pub mod ids;
pub mod inventory;
mod io_runtime;
pub mod item;
pub mod item_attributes;
mod item_blob;
mod item_constants;
mod item_delete;
mod item_look;
mod item_regen;
mod kill_statistics;
mod known_creatures;
pub mod login;
mod login_burst_772;
mod login_out;
pub mod lua_command;
mod lua_database;
pub mod lua_event_dispatcher;
mod lua_lend;
#[cfg(test)]
mod lua_lend_tests;
pub mod lua_scope;
mod lua_script_host;
mod lua_script_talkaction;
mod magic_field;
mod mail;
mod mail_delivery;
mod mail_state;
pub mod map;
mod map_live;
mod map_point;
pub mod matrix_area;
mod monster_ai;
mod monster_appear;
mod monster_cast;
mod monster_distance_step;
mod monster_events;
mod monster_illusion;
mod monster_loot_772;
mod monster_push;
mod monster_skill_772;
mod monster_spawn_hook;
mod monster_strength;
mod monster_targets;
mod monster_visibility;
mod move_bound_772;
mod movement_event;
mod native_spell_combat;
mod net_load;
mod npc;
pub mod obs;
pub mod output_queue;
mod packet_visibility_772;
mod panic_save;
pub mod parity_trace;
pub mod party;
pub mod pathfinding;
mod player;
mod player_item_release;
mod player_list;
mod player_lua_context;
mod player_money_lib;
mod player_move_policy;
mod player_outfit_check;
mod player_relog_carry;
mod player_save_queue;
mod process_skills;
pub mod protocol_hooks;
mod raid_waves;
pub mod receive_order;
mod receiving;
pub mod return_value;
mod rule_violation;
mod run_server;
mod rune_772;
mod rune_combat_772;
mod rune_field_772;
mod rune_support_772;
pub mod scheduler;
pub mod script_env;
mod sector_refresh;
mod server_save;
pub mod sessions;
mod shop;
#[cfg(test)]
mod shop_lua_tests;
mod shop_purchase;
mod shutdown;
mod sim_glibc_rand;
mod skill_timer;
pub mod spawn;
mod spawn_lifecycle;
mod spawn_placement;
pub mod spell;
mod spell_go_strength_772;
mod spell_learn;
mod spell_mana;
pub mod stability;
mod stamina;
mod stepping_tiles;
mod subsystem_counters;
pub mod talkactions;
/// Unit-test `GameWorld` fixtures.
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod test_world;
pub mod thing;
pub mod tile;
mod tile_specials;
mod tile_stacks;
mod todo_engine;
pub mod todo_queue;
mod tool_multiuse;
mod tool_use;
mod top_move_772;
mod trade;
mod use_bound_772;
mod use_object_gate;
mod vip;
mod visibility;
mod waiting_list;
pub mod walk;
pub mod walk_action;
pub mod weapon;
pub mod wildcard;
mod world_clock;
pub mod world_light;
mod world_scratch;
pub mod world_settings;

// Phase PM — player module consolidation. The formerly flat `player_*.rs` /
// `game_world_player.rs` files moved into `player/` (see `player/mod.rs`).
// These crate-root aliases keep legacy `crate::player_flags::…` /
// `crate::player_inventory_util::…` / `crate::game_world_player::…` / etc. call
// sites resolving unchanged until they are repointed to `crate::player::…`
// opportunistically. Pure move — no logic edits (`tasks/player-combat-plan.md` PM).
// `#[allow(unused_imports)]` — not every alias has a live `crate::<old_name>::…`
// reference today; all are kept for migration stability.
#[allow(unused_imports)]
pub(crate) use player::combat as player_combat;
#[allow(unused_imports)]
pub(crate) use player::depot as player_depot;
#[allow(unused_imports)]
pub(crate) use player::flags as player_flags;
#[allow(unused_imports)]
pub(crate) use player::inventory::load as player_inventory_load;
#[allow(unused_imports)]
pub(crate) use player::inventory::notifications as player_inventory_notifications;
#[allow(unused_imports)]
pub(crate) use player::inventory::query_add as player_inventory_query_add;
#[allow(unused_imports)]
pub(crate) use player::inventory::util as player_inventory_util;
#[allow(unused_imports)]
pub(crate) use player::ping as player_ping;
#[allow(unused_imports)]
pub(crate) use player::stats as game_world_player;

pub use combat::{
    CombatDamage, CombatDenyReason, CombatListCredit, CombatParams, PlayerPvpSnapshot,
    apply_condition, can_player_attack_player, execute, execute_with_credit, is_in_pvp_zone,
    is_protected,
};
pub use condition::{
    ActiveCondition, ConditionData, DRINK_DRUNK_INTERVAL, DRINK_DRUNK_MAX_LEVEL,
    add_condition_merge, apply_drink_drunk_stack, tick_drunk_skill,
};
pub use config::ConfigManager;
pub use container::{Container, ContainerError, ContainerRegistry, ContainerType, OpenContainer};
pub use creature::{
    ChaseMode, CombatList, CombatListEntry, CreatureBase, CreatureKind, DamageMap, LightInfo,
    Monster, MonsterAiPhase, Npc, Outfit, Player, PlayerEconomy, PlayerInventory,
    PlayerPersistBaseline, PlayerSkills, PlayerSocial,
};
pub use cylinder::{
    Cylinder, CylinderFlags, CylinderLink, CylinderType, INDEX_ADD_WHEREVER, INDEX_MOVE_UP,
    INDEX_WHEREEVER, VirtualCylinder,
};
pub use event_dispatcher::{EventCylinder, EventDispatcher, NullEventDispatcher, TalkActionResult};
pub use formulas::{
    ArmorReduction, ConditionTicks, DamageFormula, DestroyableStoneTuning, DistanceKeep,
    FightModes, FishingSuccessModel, FishingTuning, FormulaHooks, LevelExpModel, Mechanics,
    MechanicsProfile, NpcTuning, PathCostModel, PathSearchModel, SpawnNearPlayer, SpellCoeff,
    TickSpec, WeakestTargetMetric, load_mechanics,
};
pub use game_loop::{ShutdownSignal, graceful_shutdown, run_game_loop, wait_for_shutdown_signal};
pub use game_world::GameWorld;
pub use guild::{Guild, GuildRank, GuildRegistry, GuildWarTracker};
pub use ids::{CreatureId, ItemId};
pub use item::Item;
pub use item_attributes::{
    AttrType, CustomAttrValue, CustomAttributeMap, DecayState, ItemAttrFlags, ItemAttributes,
};
pub use lua_command::LuaCommand;
pub use lua_event_dispatcher::LuaEventDispatcher;
pub use map::Map;
pub use matrix_area::MatrixArea;
pub use monster_ai::TShortwayFillTile;
pub use party::{Party, PartyShield, split_shared_experience};
pub use pathfinding::{
    CREATURE_ON_TILE_PATH_COST, FindPathParams, MAP_NORMAL_WALK_COST, get_path_matching,
    uses_reverse_terrain_path,
};
pub use protocol_hooks::{NullProtocolHooks, ProtocolHooks, SharedProtocolHooks};
pub use return_value::ReturnValue;
pub use run_server::run;
pub use scheduler::Scheduler;
pub use spell::{
    SpellDefinition, SpellFailReason, can_cast_instant, matrix_tile_offsets,
    register_cast_cooldowns,
};
pub use thing::{LookTarget, Thing};
pub use tile::Tile;
pub use weapon::{
    max_melee_damage_monster, max_weapon_damage_distance_core, max_weapon_damage_melee,
    roll_distance_player_damage, roll_melee_player_damage, roll_wand_damage,
};
pub use wildcard::WildcardTree;
