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
pub mod analytics;
mod attack_wave_queue;
mod backup;
mod bank;
mod bed;
mod bed_use_772;
mod blessing;
mod carry_and_walk_772;
pub mod chat;
mod check_data;
mod clear_field;
#[cfg(test)]
mod client_limits_tests;
pub mod combat;
mod communication_log;
pub mod condition;
mod condition_blob;
pub mod config;
mod conjure;
mod connection_logout;
mod connections;
pub mod container;
mod create_at_creature;
pub mod creature;
mod creature_collision_772;
mod creature_move_772;
#[cfg(test)]
mod creature_tools_860_tests;
pub mod cylinder;
mod damage_notify;
#[cfg(test)]
mod data_pack_lua_tests;
mod database_target;
mod death;
mod decay;
#[cfg(test)]
mod def_fields_tests;
mod delete_at_creature;
mod depot_append;
mod doors;
#[cfg(test)]
mod edited_pack_tests;
pub mod event_dispatcher;
mod exhaust;
mod food_772;
mod foods;
pub mod formulas;
pub mod game_loop;
mod game_map_helpers;
mod game_state;
pub mod game_world;
pub mod guild;
#[cfg(test)]
mod hotkey_fluid_860_tests;
mod hotkey_use;
pub mod house;
mod house_trade_check;
#[cfg(test)]
mod houses_860_tests;
mod idle_stimulus;
pub mod ids;
pub mod inventory;
mod io_runtime;
pub mod item;
mod item_collision_772;
mod kept_push_740;
mod known_creatures;
pub mod login;
mod login_burst_772;
mod login_out;
pub mod lua;
mod magic_field;
mod mail;
pub mod map;
mod map_containers;
mod map_live;
mod map_point;
mod market;
pub mod matrix_area;
mod modal_windows;
mod monster;
#[cfg(test)]
mod monsters_860_tests;
mod move_bound_772;
mod movement_event;
mod moveuse_damage_772;
mod native_spell_combat;
mod net_load;
mod npc;
#[cfg(test)]
mod npc_creature_events_lua_tests;
#[cfg(test)]
mod npc_reload_tests;
pub mod obs;
mod one_account_772;
pub mod output_queue;
mod overspawn_740;
mod packet_visibility_772;
pub mod parity_trace;
pub mod party;
pub mod pathfinding;
pub mod persistence;
mod player;
mod player_reach_after_move;
#[cfg(test)]
mod potions_860_tests;
mod process_skills;
mod protection_level;
pub mod protocol_hooks;
mod pvp_rules;
#[cfg(test)]
mod quest_chest_tests;
mod quest_log;
pub mod raid_waves;
pub mod receive_order;
mod receiving;
mod refused;
pub mod return_value;
mod rope_spot_740;
mod rule_request_772;
mod rule_violation;
mod run_server;
mod rune;
pub mod scheduler;
pub mod script_env;
mod script_events;
mod sector_refresh;
mod server_status;
pub mod sessions;
mod shop;
#[cfg(test)]
mod shop_lua_tests;
mod shop_purchase;
#[cfg(test)]
mod shrines_swimming_860_tests;
mod shutdown;
mod sim_glibc_rand;
mod skill_timer;
pub mod spawn;
pub mod spell;
pub mod stability;
mod stack_move_772;
#[cfg(test)]
mod stack_order_tests;
mod stamina;
mod stepping_tiles;
mod store;
mod subsystem_counters;
pub mod talkactions;
#[cfg(test)]
pub(crate) mod test_pack;
/// Unit-test `GameWorld` fixtures.
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod test_world;
mod text_effect_772;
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
mod trade_notify_772;
mod use_bound_772;
mod use_object_gate;
mod vip;
mod visibility;
mod waiting_list;
pub mod walk;
pub mod walk_action;
pub mod weapon;
pub mod wildcard;
pub mod world;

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

pub use aid_move_events::NativeAidMoveRegistry;
pub use backup::{backup_now, restore_backup};
pub use check_data::check_data;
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
    LightMix, Monster, MonsterAiPhase, Npc, Outfit, Player, PlayerEconomy, PlayerInventory,
    PlayerPersistBaseline, PlayerSkills, PlayerSocial,
};
pub use cylinder::{
    Cylinder, CylinderFlags, CylinderLink, CylinderType, INDEX_ADD_WHEREVER, INDEX_MOVE_UP,
    INDEX_WHEREEVER, VirtualCylinder,
};
pub use doors::load_from_data_dir as load_door_ids;
pub use event_dispatcher::{EventDispatcher, NullEventDispatcher, TalkActionResult};
pub use formulas::{
    ArmorReduction, ConditionTicks, DeathPenaltyModel, DistanceKeep, FightModes, FormulaHooks,
    LevelExpModel, Mechanics, MechanicsProfile, NpcTuning, PathCostModel, PathSearchModel,
    SpawnNearPlayer, SpellCoeff, TickSpec, WeakestTargetMetric, load_mechanics,
};
pub use game_loop::{ShutdownSignal, graceful_shutdown, run_game_loop, wait_for_shutdown_signal};
pub use game_world::GameWorld;
pub use guild::{Guild, GuildRank, GuildRegistry, GuildWarTracker};
pub use ids::{CreatureId, ItemId};
pub use item::Item;
pub use item::attributes::{
    AttrType, CustomAttrValue, CustomAttributeMap, DecayState, ItemAttrFlags, ItemAttributes,
};
pub use lua::command::LuaCommand;
pub use lua::event_dispatcher::LuaEventDispatcher;
pub use map::Map;
pub use matrix_area::MatrixArea;
pub use monster::ai::TShortwayFillTile;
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
pub use stepping_tiles::load_from_data_dir as load_stepping_tiles;
pub use thing::{LookTarget, Thing};
pub use tile::Tile;
pub use weapon::{max_melee_damage_monster, roll_wand_damage};
pub use wildcard::WildcardTree;
