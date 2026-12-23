//! The scripts of a data pack in a test world: the shipped ones, or a pack with some files changed.

use std::path::Path;
use std::sync::Arc;

use tfs_rust_common::{DataPaths, MechanicsVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::spells::SpellRegistry;
use tfs_rust_content::vocations::VocationRegistry;
use tfs_rust_lua::{
    LuaRuntime, MoveEventsRegistry, load_action_scripts, load_data_lib, load_move_event_scripts,
    merge_move_event_defs,
};

use crate::formulas::MechanicsProfile;
use crate::game_world::GameWorld;
use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::lua::scope::register_lua_mutation_hooks;

pub fn shipped() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

/// The shipped spells of `version`.
pub fn spells(version: impl Into<MechanicsVersion>) -> SpellRegistry {
    let paths = DataPaths::for_version(shipped(), version);
    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime.set_data_paths(paths.clone()).expect("data paths");
    runtime.load_spell_scripts(paths.root()).expect("spells")
}

/// The mechanics, spells and vocations of `version`. Every spell can be cast without learning it.
pub fn load_spells(world: &mut GameWorld, version: MechanicsVersion) {
    let paths = DataPaths::for_version(shipped(), version);
    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime.set_data_paths(paths.clone()).expect("data paths");
    spells_of(world, &mut runtime, &paths);
}

fn spells_of(world: &mut GameWorld, runtime: &mut LuaRuntime, paths: &DataPaths) {
    world.mechanics.profile = MechanicsProfile::for_version(paths.version());
    world.spells = Arc::new(runtime.load_spell_scripts(paths.root()).expect("spells"));
    world.native_spell_combats =
        crate::native_spell_combat::NativeSpellCombatRegistry::from_compiled(
            tfs_rust_lua::compile_native_spell_combats_in(paths, &runtime.script_files()),
        );
    let vocations = VocationRegistry::load(&paths.file("defs/vocations.lua")).expect("vocations");
    world.vocations = Arc::new(vocations);
    let globals = world.config.lua().globals();
    globals.set("learnSpells", false).expect("learnSpells");
}

/// The items, actions and spells of the pack in `data`.
pub fn load_scripts(world: &mut GameWorld, data: &Path, version: MechanicsVersion) {
    register_lua_mutation_hooks();
    let paths = DataPaths::for_version(data, version);
    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime.set_data_paths(paths.clone()).expect("data paths");
    load_data_lib(&runtime, data).expect("data lib");
    runtime.register_data_lib_native().expect("native lib");
    let actions = load_action_scripts(&mut runtime, data).expect("actions");
    spells_of(world, &mut runtime, &paths);
    let mut items = ItemDatabase::load_paths(&paths).expect("items");
    items.apply_rune_spell_defs(&world.spells);
    world.items_db = Arc::new(items);
    world.tool_ids = crate::tool_use::load_in(&paths);
    let mut steps = MoveEventsRegistry::default();
    let step_scripts = load_move_event_scripts(&mut runtime, data).expect("movements");
    merge_move_event_defs(&mut steps, &runtime, step_scripts);
    let mut dispatcher = LuaEventDispatcher::new(runtime, steps);
    dispatcher.set_data_dir(data.to_path_buf());
    dispatcher.set_actions(crate::actions::ActionRegistry::from_defs(actions));
    world.events = std::rc::Rc::new(dispatcher);
}
