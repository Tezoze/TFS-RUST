//! Integrated TCP login + game + `GameWorld` + `run_game_loop` (OTBM + DB + outbound flush).
// C++ reference: `src/otserv.cpp` startup — load map, start game thread, accept connections.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Context;
use tfs_rust_common::{DataPaths, GameCommand};
use tokio::net::TcpListener;
use tokio::task::LocalSet;
use tracing::{Instrument, debug, info};

use tfs_rust_net::{
    Codec, GameWireConfig, LoginWireConfig, OutRegistry, Server, open_game_command_channels,
};

use crate::config::{
    ConfigManager, DbConfig, MysqlPoolConfig, NetConfig, password_hash_config_from,
    resolve_mechanics_version, resolve_protocol_version,
};
use crate::event_dispatcher::NullEventDispatcher;
use crate::game_loop::{ShutdownSignal, run_game_loop, wait_for_shutdown_signal};
use crate::game_world::GameWorld;
use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::lua::scope::register_lua_mutation_hooks;
use crate::map::Map;
use crate::spawn::SpawnManager;
use tfs_rust_common::PlayerGuid;
use tfs_rust_lua::{
    LuaRuntime, assert_required_data_globals, inject_door_tables_from_global, inject_era_formulas,
    load_action_scripts, load_all_talkaction_scripts, load_chat_channel_scripts, load_data_lib,
    load_scripts_interface,
};

/// Resolve PEM: `TFS_RSA_PEM` if set, else workspace-root `key.pem`, else `./key.pem`.
fn resolve_pem_path() -> anyhow::Result<PathBuf> {
    if let Ok(p) = std::env::var("TFS_RSA_PEM") {
        return Ok(PathBuf::from(p));
    }
    let workspace_root_key = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("key.pem");
    if workspace_root_key.is_file() {
        return Ok(workspace_root_key);
    }
    let cwd_key = PathBuf::from("key.pem");
    if cwd_key.is_file() {
        return Ok(cwd_key);
    }
    anyhow::bail!(
        "no RSA PEM found. Add key.pem at the workspace root, run from a directory containing key.pem, \
         or set TFS_RSA_PEM to a PKCS#1 private key path"
    )
}

/// Full server: load `config.lua`, data dir (OTBM + items XML, …), MariaDB, RSA, then
/// **login** (`TFS_LOGIN_ADDR`) + **game** (`TFS_GAME_ADDR`) with `run_game_loop` + `out_registry`.
///
/// Env: `DATABASE_URL` (if set, wins over `config.lua` MySQL keys), else URL is built from `config.lua` via `DbConfig`.
/// `TFS_DATA_DIR` (default `data` — use repo `data/` from project root),
/// `config.lua` `mapName` (default `forgotten` → `world/forgotten.otbm` + `world/forgotten-houses.xml`),
/// `TFS_MAP_OTBM` (overrides `mapName`),
/// `TFS_CONFIG` (default `config.lua`),
/// `TFS_LOGIN_ADDR` / `TFS_GAME_ADDR` / `TFS_PUBLIC_IP` / `TFS_GAME_PORT` / `TFS_SERVER_NAME` / `TFS_MOTD` / `TFS_MOTD_NUM`.
pub async fn run() -> anyhow::Result<()> {
    let io_handle = tokio::runtime::Handle::current();
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("game".into())
        .spawn(move || {
            let result = (|| -> anyhow::Result<()> {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .context("game-thread tokio runtime")?;
                let local = LocalSet::new();
                rt.block_on(local.run_until(run_on_game_thread(io_handle)))
            })();
            let _ = tx.send(result);
        })
        .context("spawn named game thread")?;
    rx.await.context("game thread channel")?
}

/// `config.lua` and what a start reads from it before anything else.
pub(crate) struct StartConfig {
    pub(crate) config: Rc<ConfigManager>,
    net_cfg: NetConfig,
    password_hash: tfs_rust_db::PasswordHashConfig,
    pub(crate) protocol_version: tfs_rust_common::ProtocolVersion,
    pub(crate) mechanics_version: tfs_rust_common::MechanicsVersion,
}

/// Read `config.lua` (or the file `TFS_CONFIG` names). A value the server cannot use is an error.
pub(crate) fn load_config() -> anyhow::Result<StartConfig> {
    let config_path = std::env::var("TFS_CONFIG").unwrap_or_else(|_| "config.lua".to_string());
    let config = Rc::new(ConfigManager::load(Path::new(&config_path))?);
    warn_about_unknown_keys(config.as_ref(), &config_path)?;
    let net_cfg = NetConfig::from_config(config.as_ref())
        .map_err(|e| anyhow::anyhow!("config network settings: {e}"))?;
    let password_hash = password_hash_config_from(config.as_ref())
        .map_err(|e| anyhow::anyhow!("config password hash settings: {e}"))?;
    let protocol_version = resolve_protocol_version(config.as_ref())
        .map_err(|e| anyhow::anyhow!("config protocol version: {e}"))?;
    let mechanics_version = resolve_mechanics_version(config.as_ref(), protocol_version)
        .map_err(|e| anyhow::anyhow!("config mechanics version: {e}"))?;
    Ok(StartConfig {
        config,
        net_cfg,
        password_hash,
        protocol_version,
        mechanics_version,
    })
}

/// Keys of `config.lua` that change nothing: misspelled, left over from older files, or a script's.
fn warn_about_unknown_keys(config: &ConfigManager, file: &str) -> anyhow::Result<()> {
    let notes = config
        .key_notes()
        .map_err(|e| anyhow::anyhow!("read the keys of {file}: {e}"))?;
    for warning in &notes.warnings {
        tracing::warn!("{file}: {warning}");
    }
    if !notes.others.is_empty() {
        info!(
            "{file}: the server does not know these keys, a script may: {}",
            notes.others.join(", ")
        );
    }
    Ok(())
}

/// The id tables of `defs/`: stepping tiles, doors, tools.
pub(crate) fn load_tables(
    paths: &DataPaths,
) -> (
    crate::stepping_tiles::SteppingTileMaps,
    crate::doors::DoorIdTables,
    crate::tool_use::ToolIdTables,
) {
    (
        crate::stepping_tiles::load_table(&paths.file("defs/tiles.lua")),
        crate::doors::load_table(&paths.file("defs/doors.lua")),
        crate::tool_use::load_in(paths),
    )
}

async fn run_on_game_thread(io_handle: tokio::runtime::Handle) -> anyhow::Result<()> {
    // All DB work spawned from `GameWorld` runs on the I/O pool, not this thread (audit H5).
    crate::io_runtime::bind_io_handle(io_handle.clone());
    register_lua_mutation_hooks();
    let pem_path = resolve_pem_path()?;
    info!(path = %pem_path.display(), "RSA PEM");

    let pem = std::fs::read_to_string(&pem_path).with_context(|| {
        format!(
            "cannot read RSA PEM at {pem_path:?}\n\
             Set TFS_RSA_PEM, or place key.pem at the workspace root."
        )
    })?;
    let rsa_private_key = tfs_rust_net::rsa::private_key_from_pkcs1_pem(&pem)
        .context("load PKCS#1 RSA private key (BEGIN RSA PRIVATE KEY)")?;

    let StartConfig {
        config,
        net_cfg,
        password_hash,
        protocol_version,
        mechanics_version,
    } = load_config()?;
    let codec =
        Codec::from_version(protocol_version).map_err(|e| anyhow::anyhow!("wire codec: {e}"))?;
    let protocol_caps = protocol_version.caps();
    // TFS `config.lua` `freePremium` — `ConfigManager::FREE_PREMIUM` (`configmanager.cpp`).
    // Default false: premium comes from `accounts.premium_ends_at` (or always-premium flag).
    let free_premium = config.get_bool("freePremium").unwrap_or(false);
    info!(
        version = %protocol_version,
        mechanics = %mechanics_version,
        ?protocol_caps,
        free_premium,
        "protocol version"
    );

    let data_paths = data_paths(mechanics_version);

    // `_database_lock`: held until the last save is written, at the end of this function.
    let (db, save_db, analytics_db, _database_lock) =
        connect_database(config.as_ref(), &io_handle).await?;

    let map_rel = resolve_map_relative_path(config.as_ref(), &data_paths)?;
    let mut content = tfs_rust_content::pipeline::load_paths(data_paths.clone(), &map_rel)
        .await
        .map_err(|e| anyhow::anyhow!("content load: {e}"))?;

    let spawn_zones = std::mem::take(&mut content.map.spawn_zones);
    let houses_xml = std::mem::take(&mut content.houses);
    let house_prices = content.house_prices.take();
    let travel = std::mem::take(&mut content.travel);
    let raid_catalog = std::mem::take(&mut content.raids);
    let rent_policy = house_rent_policy(config.as_ref(), house_prices)?;
    let mut items_db = content.items;
    let monsters_db = std::sync::Arc::new(content.monsters);
    let groups = std::sync::Arc::new(content.groups);

    // Create items SlotMap first - needed for map loading to create Item instances
    let mut items = slotmap::SlotMap::with_key();
    let t_otbm = std::time::Instant::now();
    let map = Map::from_otbm(content.otbm, items_db.as_ref(), &mut items)
        .map_err(|e| anyhow::anyhow!("OTBM tile load: {e}"))?;
    info!(
        elapsed_ms = t_otbm.elapsed().as_millis(),
        map_tiles = map.grid.populated_tile_count(),
        map_chunks = map.grid.chunk_count(),
        items_slotmap = items.len(),
        "OTBM tiles streamed into SparseGrid"
    );
    let map_house_ids: Vec<u32> = map.house_tiles.iter().map(|(id, _, _)| *id).collect();
    let spawns = SpawnManager::from_zones(spawn_zones);
    let vocations = std::sync::Arc::new(content.vocations);
    let outfits_db = std::sync::Arc::new(content.outfits);

    // Dual-lane game command bus (GL-2): bounded game packets + control lane.
    let (cmd_tx, game_rx, ctrl_rx) = open_game_command_channels();
    let net_recv_bytes = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let net_send_bytes = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    // `addEvent` / `stopEvent` scheduler — game-thread only (`Rc` → `!Send`).
    // C++ reference: `g_scheduler` (`scheduler.cpp`).
    let scheduler = std::rc::Rc::new(crate::scheduler::Scheduler::new(
        cmd_tx.clone(),
        tokio::runtime::Handle::current(),
    ));
    // Bind the scheduler to the thread-local so `addEvent`/`stopEvent` Lua closures
    // can reach it. Set once for the game thread's lifetime.
    tfs_rust_lua::set_timer_scheduler(scheduler.clone());

    let LuaBoot {
        events,
        chat_channels,
        weapon_registry,
        spell_registry,
        npc_database,
        script_files,
    } = boot_lua(&config, &data_paths, &mut items_db, travel)?;
    let mechanics = crate::formulas::load_mechanics(data_paths.root(), mechanics_version);
    debug!(profile = ?mechanics.profile, hooks = ?mechanics.hooks, "mechanics profile");
    // Phase 7: both eras run on the single unified beat loop (`run_game_loop`).
    // The 1098 reactive loop (`run_game_loop_1098`) + `walk_wake_tx`/`sleep_until` walk
    // scheduling are deleted. The `beat_driven_loop` flag is collapsed — era differences
    // live in `MechanicsProfile` / `ProtocolCodec` only.
    let mut world = GameWorld::new(
        map,
        items,
        events,
        Rc::clone(&config),
        db.clone(),
        spawns,
        items_db,
        monsters_db,
        std::sync::Arc::new(npc_database),
        groups,
        vocations,
        codec,
        mechanics,
    );
    world.save_db = save_db;
    world.net_load = crate::net_load::NetLoad::new(net_recv_bytes.clone(), net_send_bytes.clone());
    let (analytics, analytics_writer) = start_analytics(
        analytics_db,
        &io_handle,
        crate::analytics::retention::Retention::from_config(&config),
    );
    world.analytics = analytics;
    world.outfits_db = outfits_db;
    world.quests = content.quests;
    world.scheduler = Some(scheduler.clone());
    (world.stepping_tiles, world.door_ids, world.tool_ids) = load_tables(&data_paths);
    {
        let compiled = tfs_rust_lua::compile_aid_move_handlers_in(&data_paths, &script_files);
        let native_count = compiled.len();
        world.aid_move_handlers = crate::aid_move_events::NativeAidMoveRegistry::from_compiled(
            compiled,
            &world.map.towns,
        );
        let lua_move_fallback = world
            .events
            .move_event_registration_count()
            .saturating_sub(native_count);
        tracing::info!(
            native_aid_handlers = native_count,
            lua_move_fallback,
            event_callback_types = world.events.event_callback_registered_type_count(),
            "aid move handler registry"
        );
    }

    // PC-2b/PC-3: Inject the weapon + spell registries drained from Lua scripts.
    // `GameWorld::new` initializes these as empty `Arc<WeaponRegistry::default()>` /
    // `Arc<SpellRegistry::default()>`; replace them with the populated registries so
    // `player_wand_attack` (`get_wand`) and spell dispatch (`instant_by_words`) resolve.
    world.weapons = Arc::new(weapon_registry);
    world.spells = Arc::new(spell_registry);
    {
        let compiled = tfs_rust_lua::compile_native_spell_combats_in(&data_paths, &script_files);
        world.native_spell_combats =
            crate::native_spell_combat::NativeSpellCombatRegistry::from_compiled(compiled);
        let runs = crate::native_spell_combat::SpellRuns::of(
            &world.spells,
            &world.native_spell_combats,
            &script_files,
        );
        tracing::info!(
            rule = runs.rule.len(),
            simple_combat = runs.combat.len(),
            lua = runs.lua.len(),
            "what runs the spells and runes"
        );
    }
    world.raids = crate::raid_waves::RaidScheduler::from_catalog(raid_catalog);
    world.schedule_interval_raids_at_boot();

    // House XML + map tiles, then DB owner/lists/`tile_store` (`IOMapSerialize::loadHouseInfo`).
    world.houses.apply_xml_entries(&houses_xml);
    world.houses.apply_sqm_rents(&rent_policy);
    world.houses.ensure_houses(map_house_ids.iter().copied());
    tracing::info_span!("house_scan").in_scope(|| {
        world.house_scan_map();
    });
    let this_world = tfs_rust_db::LastWorld {
        map: Path::new(&map_rel)
            .file_stem()
            .map_or_else(|| map_rel.clone(), |s| s.to_string_lossy().into_owned()),
        rules: mechanics_version.to_string(),
    };
    load_houses_from_db(&mut world, &db, data_paths.root(), &map_rel, &this_world).await?;
    warn_about_unknown_character_items(&world, &db).await;

    // Seed chat channels from Lua scripts (CH-4)
    for channel_def in chat_channels {
        use crate::chat::ChatChannel;
        let channel = ChatChannel {
            id: channel_def.id,
            name: channel_def.name,
            public_channel: channel_def.public,
            users: std::collections::HashSet::new(),
        };
        world.chat.add_normal_channel(channel);
    }

    world.startup_spawns();
    let towns: Vec<tfs_rust_db::TownInsert> = world
        .map
        .towns
        .values()
        .map(|t| tfs_rust_db::TownInsert {
            id: t.id,
            name: t.name.clone(),
            posx: i32::from(t.temple_position.x),
            posy: i32::from(t.temple_position.y),
            posz: i32::from(t.temple_position.z),
        })
        .collect();
    let now = chrono::Local::now().timestamp();
    if let Err(e) = tfs_rust_db::run_startup_ops(&world.db, &towns, now).await {
        tracing::error!(error = %e, "startup ops failed");
    }
    match tfs_rust_db::load_players_record(&world.db).await {
        Ok(r) => world.players_record = r,
        Err(e) => tracing::warn!(error = %e, "load players_record failed"),
    }
    crate::lua::scope::fire_on_startup(&mut world);
    info!(
        map_chunks = world.map.grid.chunk_count(),
        map_tiles = world.map.grid.populated_tile_count(),
        tile_stack_item_refs = world.map.grid.tile_stack_item_refs(),
        map_chunk_slots_per_chunk = crate::map::CHUNK_AREA,
        items_slotmap = world.items.len(),
        refresh_snapshot_count = world.map.refresh_snapshots.len(),
        refresh_position_count = world.map.refresh_positions.len(),
        creatures_slotmap = world.creatures.len(),
        spawn_slots = world.spawns.slots.len(),
        "GameWorld ready — steady-state entity counts (RSS diagnostic; compare to `ps` after load)"
    );

    let out_registry: OutRegistry = Arc::new(Mutex::new(HashMap::new()));
    let shutdown_cmd_tx = cmd_tx.clone();
    let out_for_loop = out_registry.clone();

    // C++ ref: src/otserv.cpp:298-305 (`bindOnlyGlobalAddress` + ip/ports binding behavior)
    let bind_host = if net_cfg.bind_only_global_address {
        net_cfg.ip.as_str()
    } else {
        "0.0.0.0"
    };
    let login_addr = std::env::var("TFS_LOGIN_ADDR")
        .unwrap_or_else(|_| format!("{bind_host}:{}", net_cfg.login_port));
    let game_addr = std::env::var("TFS_GAME_ADDR")
        .unwrap_or_else(|_| format!("{bind_host}:{}", net_cfg.game_port));
    let game_port: u16 = std::env::var("TFS_GAME_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(net_cfg.game_port);

    let login_listener = TcpListener::bind(&login_addr)
        .await
        .with_context(|| format!("bind login server {login_addr}"))?;
    let game_listener = TcpListener::bind(&game_addr)
        .await
        .with_context(|| format!("bind game server {game_addr}"))?;
    // Server lists ask on the login port, or on a port of their own.
    let status_listener = match net_cfg.status_port {
        Some(port) if port != net_cfg.login_port => {
            let addr = format!("{bind_host}:{port}");
            let bound = TcpListener::bind(&addr).await;
            Some(bound.with_context(|| format!("bind status port {addr} (statusProtocolPort)"))?)
        }
        _ => None,
    };

    let server_name = std::env::var("TFS_SERVER_NAME").unwrap_or_else(|_| {
        config
            .get_string("serverName")
            .unwrap_or_else(|_| "Australis".to_string())
    });
    info!("{server_name} is now online!");
    let public_ip = std::env::var("TFS_PUBLIC_IP").unwrap_or_else(|_| net_cfg.ip.clone());
    let motd =
        std::env::var("TFS_MOTD").unwrap_or_else(|_| config.get_string("motd").unwrap_or_default());
    let motd_num: u32 = std::env::var("TFS_MOTD_NUM")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    if net_cfg.status_port.is_some() {
        world.server_status = Some(crate::server_status::service(
            &config,
            &world,
            protocol_version,
            net_cfg.login_port,
            [&server_name, &public_ip, &motd],
        )?);
        world.tick_server_status();
    }
    let status = world.server_status.clone();

    let login_cfg = LoginWireConfig {
        rsa_private_key: rsa_private_key.clone(),
        db: db.clone(),
        password_hash,
        motd_num,
        motd: motd.clone(),
        server_name: server_name.clone(),
        public_ip: public_ip.clone(),
        game_port,
        free_premium,
        protocol_version,
        protocol_caps,
        status: status.clone().filter(|_| status_listener.is_none()),
    };

    let game_cfg = GameWireConfig {
        cmd_tx: cmd_tx.clone(),
        rsa_private_key,
        db,
        password_hash,
        out_registry,
        motd_num,
        motd,
        server_name,
        public_ip,
        game_port,
        free_premium,
        protocol_version,
        protocol_caps,
        recv_bytes: net_recv_bytes,
        send_bytes: net_send_bytes,
    };

    // `GameWorld` holds `ConfigManager` → mlua `Lua` (not `Send`); this future
    // already runs on the named `game` OS thread's `LocalSet`.
    // SIGINT → `GameCommand::Shutdown`; SIGTERM → `ScheduleClose { minutes: 6 }` (`main.cc:90-94`).
    // The flush writes the live map, every house and every online character. It must be
    // allowed to finish: killing it rolls everyone online back to their last save. The
    // limit only guards a wedged game thread; a second Ctrl+C still exits at once.
    let graceful_shutdown_timeout = shutdown_save_timeout(config.as_ref());
    let force_exit = io_handle.spawn(async move {
        match wait_for_shutdown_signal().await {
            Ok(ShutdownSignal::Interrupt) => {
                if shutdown_cmd_tx.send(GameCommand::Shutdown).is_err() {
                    tracing::warn!("could not send Shutdown — game command channel closed");
                } else {
                    tracing::info!(
                        "shutdown signal: requested graceful exit (flush runs on game thread)"
                    );
                }
            }
            Ok(ShutdownSignal::Terminate) => {
                if shutdown_cmd_tx
                    .send(GameCommand::ScheduleClose { minutes: 6 })
                    .is_err()
                {
                    tracing::warn!("could not send ScheduleClose — game command channel closed");
                } else {
                    tracing::info!("SIGTERM: CloseGame + reboot in 6 minutes (`main.cc:90-94`)");
                }
                return;
            }
            Err(e) => {
                tracing::error!(?e, "wait_for_shutdown_signal");
                return;
            }
        }
        tokio::select! {
            second = wait_for_shutdown_signal() => {
                match second {
                    Ok(_) => tracing::error!(
                        "second Ctrl+C — forcing process exit (game thread may be wedged)"
                    ),
                    Err(e) => tracing::error!(?e, "second wait_for_shutdown_signal"),
                }
                std::process::exit(1);
            }
            () = tokio::time::sleep(graceful_shutdown_timeout) => {
                tracing::error!(
                    timeout_secs = graceful_shutdown_timeout.as_secs(),
                    "graceful shutdown timed out — forcing process exit"
                );
                std::process::exit(1);
            }
        }
    });
    let game_jh = tokio::task::spawn_local(async move {
        // Phase 7: both eras run on the single unified beat loop.
        let loop_result = run_game_loop(world, game_rx, ctrl_rx, cmd_tx, Some(out_for_loop)).await;
        if let Err(e) = loop_result {
            tracing::error!(?e, "game loop exited with error");
        } else {
            tracing::info!("game loop finished");
        }
    });
    let mut login_server = Server::from_listener(login_listener);
    let login_jh = io_handle.spawn(async move {
        login_server.accept_loop_with_login(login_cfg).await;
    });
    let status_jh = status_listener.zip(status).map(|(listener, status)| {
        io_handle.spawn(async move {
            Server::from_listener(listener)
                .accept_loop_with_status(status)
                .await;
        })
    });
    let mut game_server = Server::from_listener(game_listener);
    let game_accept_jh = io_handle.spawn(async move {
        game_server.accept_loop_with_game(game_cfg).await;
    });
    if let Err(e) = game_jh.await {
        tracing::error!(?e, "game loop task join error");
    }
    // The game loop dropped the world, which closed the analytics queue: let the writer
    // store what is still queued.
    if let Some(writer) = analytics_writer
        && tokio::time::timeout(ANALYTICS_DRAIN_TIMEOUT, writer)
            .await
            .is_err()
    {
        tracing::warn!("analytics writer did not finish in time; queued rows are lost");
    }
    force_exit.abort();
    login_jh.abort();
    game_accept_jh.abort();
    if let Some(jh) = status_jh {
        jh.abort();
    }

    Ok(())
}

/// Default for `shutdownSaveTimeout`, in seconds.
const DEFAULT_SHUTDOWN_SAVE_TIMEOUT_SECS: i64 = 120;

/// How long Ctrl+C waits for the shutdown save before forcing the process to exit
/// (`config.lua` `shutdownSaveTimeout`, seconds, at least 10).
fn shutdown_save_timeout(config: &ConfigManager) -> Duration {
    let secs = crate::config::get_i64_or(
        config,
        "shutdownSaveTimeout",
        DEFAULT_SHUTDOWN_SAVE_TIMEOUT_SECS,
    )
    .unwrap_or(DEFAULT_SHUTDOWN_SAVE_TIMEOUT_SECS);
    Duration::from_secs(shutdown_save_timeout_secs(secs))
}

fn shutdown_save_timeout_secs(configured: i64) -> u64 {
    u64::try_from(configured).unwrap_or(0).max(10)
}

/// Connect the MySQL pool (`DATABASE_URL` or `config.lua` `mysql*` keys), lend it to Lua
/// and run the migrations.
/// Connect the main pool and the save pool (the same pool twice when
/// `mysqlSaveConnectionPoolSize` is 0).
///
/// The database is locked before the migrations run, so a second server on it changes nothing.
async fn connect_database(
    config: &ConfigManager,
    io_handle: &tokio::runtime::Handle,
) -> anyhow::Result<(
    tfs_rust_db::DbPool,
    tfs_rust_db::DbPool,
    Option<tfs_rust_db::DbPool>,
    tfs_rust_db::DatabaseLock,
)> {
    // C++ ref: src/configmanager.cpp:178-184 (MySQL defaults and keys)
    let pool_cfg = MysqlPoolConfig::from_config(config)
        .map_err(|e| anyhow::anyhow!("config MySQL pool settings: {e}"))?;
    info!(
        min = pool_cfg.min_connections,
        max = pool_cfg.max_connections,
        idle_secs = pool_cfg.idle_timeout_secs,
        acquire_secs = pool_cfg.acquire_timeout_secs,
        "database pool: mysqlConnection* from config.lua"
    );
    let pool_options = pool_cfg.to_db_pool_options();
    enum Target {
        Url(String),
        Keys(DbConfig),
    }
    let target = match std::env::var("DATABASE_URL") {
        Ok(url) => {
            info!(
                "database: using DATABASE_URL from environment (overrides config.lua mysql* keys)"
            );
            Target::Url(url)
        }
        Err(_) => {
            let db_cfg = DbConfig::from_config(config)
                .map_err(|e| anyhow::anyhow!("config database settings: {e}"))?;
            info!(
                host = %db_cfg.host,
                port = db_cfg.port,
                socket = db_cfg.socket.as_deref().unwrap_or("none"),
                user = %db_cfg.user,
                database = %db_cfg.database,
                "database: using mysql* keys from config.lua (set DATABASE_URL to override)"
            );
            Target::Keys(db_cfg)
        }
    };
    let connect = async |options: &tfs_rust_db::DbPoolConnectOptions| match &target {
        Target::Url(url) => tfs_rust_db::DbPool::connect(url, options).await,
        Target::Keys(db_cfg) => {
            // Passed as separate values, never spliced into a URL: a password may hold
            // `@`, `:`, `/`, `#`, `%` or `?`.
            let parts = tfs_rust_db::DbConnectParts {
                host: &db_cfg.host,
                port: db_cfg.port,
                user: &db_cfg.user,
                password: &db_cfg.pass,
                database: &db_cfg.database,
                socket: db_cfg.socket.as_deref(),
            };
            tfs_rust_db::DbPool::connect_parts(&parts, options).await
        }
    };
    let through = match &target {
        Target::Keys(DbConfig {
            socket: Some(path), ..
        }) => format!(" through mysqlSock {path}"),
        _ => String::new(),
    };
    let db = connect(&pool_options)
        .await
        .map_err(|e| anyhow::anyhow!("database connect{through}: {e}"))?;
    let to_lock = db.clone();
    let lock = io_handle
        .spawn(
            async move { tfs_rust_db::DatabaseLock::acquire(&to_lock, DATABASE_LOCK_WAIT).await },
        )
        .await
        .context("database lock task")?
        .map_err(|e| anyhow::anyhow!("database lock: {e}"))?;
    // Saves get their own few connections so logins and Lua queries cannot starve them.
    let save_db = match pool_cfg.to_save_pool_options() {
        Some(save_options) => connect(&save_options)
            .await
            .map_err(|e| anyhow::anyhow!("database connect (save pool): {e}"))?,
        None => db.clone(),
    };
    // Analytics gets its own two connections so it never competes with logins or saves.
    // A failure here only turns analytics off.
    let analytics_db = if config.get_bool("analyticsEnabled").unwrap_or(true) {
        let analytics_options = tfs_rust_db::DbPoolConnectOptions {
            min_connections: 0,
            max_connections: 2,
            ..tfs_rust_db::DbPoolConnectOptions::default()
        };
        match connect(&analytics_options).await {
            Ok(pool) => Some(pool),
            Err(e) => {
                tracing::warn!(error = %e, "analytics: off (could not open its database pool)");
                None
            }
        }
    } else {
        info!("analytics: off (analyticsEnabled = false)");
        None
    };
    crate::lua::database::bind_lua_db_pool(db.clone());
    let migrations_dir =
        tfs_rust_db::resolve_migrations_dir().map_err(|e| anyhow::anyhow!("{e}"))?;
    tfs_rust_db::run_migrations(&db, &migrations_dir)
        .await
        .map_err(|e| anyhow::anyhow!("database migrations: {e}"))?;
    Ok((db, save_db, analytics_db, lock))
}

/// How long a start waits for the server before it to let go of the database.
const DATABASE_LOCK_WAIT: Duration = Duration::from_secs(15);

/// Things on characters that this item list does not have. They are kept, but a client of
/// another version may not be able to show them.
async fn warn_about_unknown_character_items(world: &GameWorld, db: &tfs_rust_db::DbPool) {
    let counts = match tfs_rust_db::ItemStore::new(db).count_by_type().await {
        Ok(counts) => counts,
        Err(e) => {
            tracing::warn!(error = %e, "character items not checked");
            return;
        }
    };
    let unknown: Vec<(u16, i64)> = counts
        .into_iter()
        .filter(|(id, _)| {
            let id = tfs_rust_common::ItemTypeId(*id);
            !world.items_db.items.contains_key(&id)
        })
        .collect();
    if !unknown.is_empty() {
        tracing::warn!(
            items = unknown.iter().map(|(_, n)| n).sum::<i64>(),
            types = ?unknown.iter().map(|(id, _)| id).take(12).collect::<Vec<_>>(),
            "characters own items these rules do not have. They are kept. Is this the right \
             database for this clientVersion and mechanicsVersion?"
        );
    }
}

/// How long the analytics writer may take to write what is still queued at exit.
const ANALYTICS_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

/// Start operator analytics when its pool was opened: a queue for the game thread, a
/// writer task and a retention task on the I/O pool.
fn start_analytics(
    pool: Option<tfs_rust_db::DbPool>,
    io_handle: &tokio::runtime::Handle,
    retention: crate::analytics::retention::Retention,
) -> (
    crate::analytics::Analytics,
    Option<tokio::task::JoinHandle<()>>,
) {
    let Some(pool) = pool else {
        return (crate::analytics::Analytics::disabled(), None);
    };
    let (analytics, rx) = crate::analytics::Analytics::channel(crate::analytics::QUEUE_CAPACITY);
    let login_failures = tfs_rust_net::login_failure_log::start();
    // Old rows are deleted here, so the tables stay bounded without the dashboard.
    io_handle.spawn(crate::analytics::retention::run_retention(
        pool.clone(),
        retention,
    ));
    let writer = io_handle.spawn(crate::analytics::writer::run_writer(
        rx,
        login_failures,
        pool,
    ));
    info!("analytics: on");
    (analytics, Some(writer))
}

/// The data folder with its version overlays, mistakes in them logged.
pub(crate) fn data_paths(version: tfs_rust_common::MechanicsVersion) -> DataPaths {
    let root = std::env::var("TFS_DATA_DIR").unwrap_or_else(|_| "data".to_string());
    let paths = DataPaths::for_version(root, version);
    info!(root = %paths.root().display(), overlays = ?paths.overlays(), "data folder");
    for problem in paths.problems() {
        tracing::warn!("{problem}");
    }
    paths
}

/// Resolve the OTBM path under the data dir (`TFS_MAP_OTBM` or `config.lua` `mapName`) and
/// fail early when the file is missing.
pub(crate) fn resolve_map_relative_path(
    config: &ConfigManager,
    data_paths: &DataPaths,
) -> anyhow::Result<String> {
    let map_name = config
        .map_name()
        .map_err(|e| anyhow::anyhow!("config mapName: {e}"))?;
    let map_rel = match std::env::var("TFS_MAP_OTBM") {
        Ok(p) if !p.is_empty() => {
            info!(otbm = %p, "map: TFS_MAP_OTBM overrides config.lua mapName");
            p
        }
        _ => config
            .map_otbm_relative()
            .map_err(|e| anyhow::anyhow!("config mapName: {e}"))?,
    };
    let map_file = data_paths.file(&map_rel);
    if !map_file.is_file() {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        anyhow::bail!(
            "map not found: {}\n\
             Set config.lua mapName (e.g. mapName = \"forgotten\" → data/world/forgotten.otbm) \
             or TFS_MAP_OTBM under TFS_DATA_DIR. Data folder {}, cwd {}.",
            map_file.display(),
            data_paths.root().display(),
            cwd.display()
        );
    }
    info!(
        file = %map_file.display(),
        map_name = %map_name,
        otbm = %map_rel,
        "loading content (OTBM, items, …)"
    );
    Ok(map_rel)
}

/// House rent from `useHouseAreaPrices` (house-prices.ron) or `housePriceEachSQM`.
pub(crate) fn house_rent_policy(
    config: &ConfigManager,
    house_prices: Option<tfs_rust_content::house_prices::HousePrices>,
) -> anyhow::Result<tfs_rust_content::house_prices::HouseRentPolicy> {
    let rent_policy = if config
        .use_house_area_prices()
        .map_err(|e| anyhow::anyhow!("config useHouseAreaPrices: {e}"))?
    {
        let prices = house_prices.ok_or_else(|| {
            anyhow::anyhow!(
                "useHouseAreaPrices is true but house-prices.ron was not found next to the OTBM"
            )
        })?;
        tfs_rust_content::house_prices::HouseRentPolicy::AreaPrices(prices)
    } else {
        let each = config
            .house_price_each_sqm()
            .map_err(|e| anyhow::anyhow!("config housePriceEachSQM: {e}"))?;
        if each < 0 {
            tfs_rust_content::house_prices::HouseRentPolicy::KeepXml
        } else {
            tfs_rust_content::house_prices::HouseRentPolicy::BlanketSqm(each as u32)
        }
    };
    Ok(rent_policy)
}

/// What the Lua data pack contributes at boot.
pub(crate) struct LuaBoot {
    events: Box<dyn crate::event_dispatcher::EventDispatcher>,
    chat_channels: Vec<tfs_rust_lua::ChatChannelDef>,
    weapon_registry: tfs_rust_content::weapons::WeaponRegistry,
    pub(crate) spell_registry: tfs_rust_content::spells::SpellRegistry,
    pub(crate) npc_database: tfs_rust_content::npcs::NpcDatabase,
    /// The file each spell and step script came from.
    pub(crate) script_files: tfs_rust_lua::ScriptFiles,
}

/// Start the Lua VM and load the data pack (libs, talkactions, actions, movements, weapons,
/// spells, NPCs). Falls back to the null dispatcher when the VM cannot start.
pub(crate) fn boot_lua(
    config: &Rc<ConfigManager>,
    data_paths: &DataPaths,
    items_db: &mut Arc<tfs_rust_content::items::ItemDatabase>,
    travel: tfs_rust_content::npcs::TravelMoves,
) -> anyhow::Result<LuaBoot> {
    let data_path = data_paths.root();
    let mechanics_version = data_paths.version();
    let (events, chat_channels, weapon_registry, spell_registry, npc_database, script_files): (
        Box<dyn crate::event_dispatcher::EventDispatcher>,
        Vec<tfs_rust_lua::ChatChannelDef>,
        tfs_rust_content::weapons::WeaponRegistry,
        tfs_rust_content::spells::SpellRegistry,
        tfs_rust_content::npcs::NpcDatabase,
        tfs_rust_lua::ScriptFiles,
    ) = match LuaRuntime::new() {
        Ok(mut lua_runtime) => {
            // VM hardening pillar 4 — override the default Lua memory limit
            // from `config.lua` (`luaMemoryLimit`, in MB). The default
            // (512 MiB) is already applied in `LuaRuntime::new`; this lets
            // operators tune it per shard. tasks/tools-actions/vm-hardening.md pillar 4.
            if let Ok(mb) = config.get_i64("luaMemoryLimit")
                && mb > 0
            {
                let bytes = (mb as usize).saturating_mul(1024).saturating_mul(1024);
                match lua_runtime.set_memory_limit(bytes) {
                    Ok(prev) => tracing::info!(
                        lua_memory_limit_mb = mb,
                        previous_limit_bytes = prev,
                        "Lua VM memory limit overridden from config.lua"
                    ),
                    Err(e) => {
                        tracing::warn!("luaMemoryLimit override failed (keeping default): {e}");
                    }
                }
            }

            // VM hardening pillar 4 — per-invocation instruction budget.
            // `0` disables the count hook and keeps LuaJIT. Abort does not roll
            // back mutations already applied in the callback.
            if let Ok(n) = config.get_i64("luaInstructionBudget") {
                if n < 0 {
                    tracing::warn!("luaInstructionBudget < 0 ignored (keeping default)");
                } else {
                    let budget = u32::try_from(n).unwrap_or(u32::MAX);
                    let prev = lua_runtime.set_instruction_budget(budget);
                    tracing::info!(
                        lua_instruction_budget = budget,
                        previous_budget = prev,
                        "Lua VM instruction budget overridden from config.lua"
                    );
                }
            }

            // Version overlays (`data/versions/<v>/`): weapons, spells, actions and NPCs
            // list their files through them; `CLIENT_VERSION` and `MECHANICS_VERSION` are
            // set for scripts.
            if let Err(e) = lua_runtime.set_data_paths(data_paths.clone()) {
                tracing::warn!("version globals not set: {e}");
            }

            // Load chat channels from Lua scripts (CH-4)
            let chat_channels = match load_chat_channel_scripts(&mut lua_runtime, data_path) {
                Ok(channels) => {
                    tracing::info!("Loaded {} chat channels from Lua scripts", channels.len());
                    channels
                }
                Err(e) => {
                    tracing::warn!("Chat channel loading failed: {}", e);
                    Vec::new()
                }
            };

            let mut move_events = tfs_rust_lua::MoveEventsRegistry::default();

            // Load `data/scripts/talkactions/**` (`TalkAction(words):register()`).
            let talkaction_defs = match load_all_talkaction_scripts(&mut lua_runtime, data_path) {
                Ok(defs) => {
                    tracing::info!("Loaded {} talkaction definitions", defs.len());
                    defs
                }
                Err(e) => {
                    tracing::warn!("Talkaction loading failed: {}", e);
                    Vec::new()
                }
            };
            let talkactions = crate::talkactions::TalkActionRegistry::from_defs(talkaction_defs);

            // Phase 1 doors/actions: inject tool ID tables (`defs/tools.lua`), load
            // `data/lib/core/*.lua` + remaining `functions.lua` helpers, then load
            // `data/scripts/actions/**`.
            if let Err(e) = inject_door_tables_from_global(&lua_runtime, data_path) {
                tracing::warn!("defs/tools.lua not loaded for scripts: {}", e);
            }
            // Gap 5a: lib-stage failures are boot-blocking (aggregated list of
            // every broken file). Content-stage loaders below stay warn-and-continue.
            if let Err(e) = load_data_lib(&lua_runtime, data_path) {
                tracing::error!(
                    "Lib-stage load failed: {e}. \
                     Aborting startup — fix the data pack before continuing."
                );
                anyhow::bail!("lib-stage load failed: {e}");
            }
            // Gap 6: the era's `formulas` and `rules` tables for scripts, from
            // `data/formulas/<mechanicsVersion>.lua` — same file `load_mechanics` parses.
            if let Err(e) = inject_era_formulas(&lua_runtime, data_path, mechanics_version.raw()) {
                tracing::error!("Era formulas inject failed: {e}. Aborting startup.");
                anyhow::bail!("era formulas inject failed: {e}");
            }
            // Gap 5: hard-fail at boot if the data-pack load contract regressed —
            // a missing global here would otherwise surface as a `nil` inside a
            // rope/shovel click hours later. `actionIds` comes from
            // `inject_door_tables_from_global` above; the rest from `load_data_lib`.
            if let Err(e) = assert_required_data_globals(&lua_runtime) {
                tracing::error!(
                    "Required data globals missing after load_data_lib: {e}. \
                     Aborting startup — fix the data-pack load order before continuing."
                );
                anyhow::bail!("required data globals missing: {e}");
            }
            if let Err(e) = lua_runtime.register_data_lib_native() {
                tracing::error!("Native data/lib registration failed: {e}");
                anyhow::bail!("native data/lib registration failed: {e}");
            }
            // Scripts-interface: EventCallback + CreatureEvent revscripts.
            // After lib load (`event_callbacks.lua` replaced the stubs) and before
            // content loaders. `load_spell_scripts` also calls `load_data_lib`; that
            // second call is a no-op so it cannot `EventCallback:clear()` this bus.
            // Load-test scripts (hunt pressure) only when `loadTestScripts = true`.
            let load_test = crate::config::get_bool_or(config.as_ref(), "loadTestScripts", false)
                .unwrap_or(false);
            if load_test {
                tracing::warn!("loadTestScripts = true: load-test scripts are enabled");
            }
            lua_runtime.set_load_test_scripts(load_test);
            if let Err(e) = load_scripts_interface(&lua_runtime, data_path) {
                tracing::error!(
                    "Scripts-interface load failed: {e}. \
                     Aborting startup — fix the scripts before continuing."
                );
                anyhow::bail!("scripts-interface load failed: {e}");
            }
            let action_defs = match load_action_scripts(&mut lua_runtime, data_path) {
                Ok(defs) => {
                    tracing::info!("Loaded {} action definitions", defs.len());
                    defs
                }
                Err(e) => {
                    tracing::warn!("Action script loading failed: {}", e);
                    Vec::new()
                }
            };
            let actions = crate::actions::ActionRegistry::from_defs(action_defs);

            // Phase 6: load `data/scripts/movements/**` after door tables so
            // closing_doors / level_doors see openLevelDoors / openQuestDoors.
            match tfs_rust_lua::load_move_event_scripts(&mut lua_runtime, data_path) {
                Ok(defs) => {
                    tracing::info!(count = defs.len(), "Loaded move event script definitions");
                    tfs_rust_lua::merge_move_event_defs(&mut move_events, &lua_runtime, defs);
                }
                Err(e) => {
                    tracing::warn!("Move event script loading failed: {}", e);
                }
            }

            // PC-2b/PC-3: Load weapon + spell scripts from `data/scripts/weapons/*.lua`
            // and `data/scripts/spells/**/*.lua`. These drain `_pending_weapons` /
            // `_pending_spells` into `WeaponRegistry` / `SpellRegistry`. Without this,
            // `world.weapons` stays empty and `player_wand_attack` silently no-ops on
            // every wand (the `get_wand()` lookup returns `None` → re-arm without
            // striking). Must run before the runtime is moved into `LuaEventDispatcher`.
            let weapon_registry = match lua_runtime.load_weapon_scripts(data_path) {
                Ok(reg) => {
                    tracing::info!(
                        wands = reg.wands.len(),
                        distance = reg.distance.len(),
                        melee = reg.melee.len(),
                        "Loaded weapon scripts"
                    );
                    reg
                }
                Err(e) => {
                    tracing::warn!("Weapon script loading failed: {}", e);
                    tfs_rust_content::weapons::WeaponRegistry::default()
                }
            };
            let spell_registry = match lua_runtime.load_spell_scripts(data_path) {
                Ok(reg) => {
                    tracing::info!(
                        instant = reg.instant_by_words.len(),
                        runes = reg.runes_by_id.len(),
                        "Loaded spell scripts"
                    );
                    // C++ `luaSpellRegister` patches ItemType rune levels/charges/name
                    // (`luascript.cpp:15889–15895`) so look text shows spell words + reqs.
                    if let Some(db) = std::sync::Arc::get_mut(items_db) {
                        db.apply_rune_spell_defs(&reg);
                    } else {
                        tracing::warn!(
                            "Could not patch ItemType for runes (items_db Arc shared); look text may omit rune requirements"
                        );
                    }
                    reg
                }
                Err(e) => {
                    tracing::warn!("Spell script loading failed: {}", e);
                    tfs_rust_content::spells::SpellRegistry::default()
                }
            };

            lua_runtime.set_npc_travel(travel);
            // NPC-3: Load declarative NpcType definitions before dispatcher wrap.
            // Hard-fail: unknown spawn names would otherwise place broken NPCs.
            let npc_database = match lua_runtime.load_npc_definitions(data_path, items_db.as_ref())
            {
                Ok(db) => {
                    tracing::info!(types = db.len(), "Loaded NPC definitions");
                    db
                }
                Err(e) => {
                    return Err(anyhow::anyhow!("NPC definition loading failed: {e}"));
                }
            };

            tracing::info!(move_events = move_events.len(), "Lua move events loaded");
            let script_files = lua_runtime.script_files();
            let mut dispatcher = Box::new(LuaEventDispatcher::new(lua_runtime, move_events));
            // CH-6: Inject talkaction registry into the dispatcher.
            // Must be done after `LuaEventDispatcher::new` since the
            // registry holds `mlua::RegistryKey`s tied to the runtime.
            dispatcher.set_talkactions(talkactions);
            dispatcher.set_actions(actions);
            dispatcher.set_chat_hooks(crate::chat::hooks::ChatChannelHookRegistry::from_defs(
                &chat_channels,
            ));
            dispatcher.set_data_dir(data_path.to_path_buf());
            tracing::info!(
                actions = dispatcher.actions_count(),
                "Action registry attached"
            );
            (
                dispatcher,
                chat_channels,
                weapon_registry,
                spell_registry,
                npc_database,
                script_files,
            )
        }
        Err(e) => {
            tracing::warn!("Lua runtime init failed, using NullEventDispatcher: {}", e);
            (
                Box::new(NullEventDispatcher),
                Vec::new(),
                tfs_rust_content::weapons::WeaponRegistry::default(),
                tfs_rust_content::spells::SpellRegistry::default(),
                tfs_rust_content::npcs::NpcDatabase::new(),
                tfs_rust_lua::ScriptFiles::default(),
            )
        }
    };
    Ok(LuaBoot {
        events,
        chat_channels,
        weapon_registry,
        spell_registry,
        npc_database,
        script_files,
    })
}

/// Load house owners, access lists, the live map and `tile_store` items from the DB, then
/// run the boot house pass (`IOMapSerialize::loadHouseInfo`).
///
/// Stops the start, with nothing written yet, when a house table cannot be read (the next save
/// would store "no owner, no items" for every house) or when saved items have no place in this
/// world ([`crate::house::loss_guard`]).
async fn load_houses_from_db(
    world: &mut GameWorld,
    db: &tfs_rust_db::DbPool,
    data_path: &Path,
    map_rel: &str,
    this_world: &tfs_rust_db::LastWorld,
) -> anyhow::Result<()> {
    let house_store = tfs_rust_db::HouseStore::new(db);
    match house_store
        .load_house_owners()
        .instrument(tracing::info_span!("house_owners"))
        .await
    {
        Ok(owners) => {
            let mut owner_names: HashMap<PlayerGuid, String> = HashMap::new();
            for row in &owners {
                world.houses.apply_owner_row(row);
                if row.owner_u32() != 0
                    && let Some(name) = row.owner_player_name.as_ref()
                    && !name.is_empty()
                {
                    owner_names.insert(PlayerGuid::new(row.owner_u32()), name.clone());
                }
            }
            world.houses.apply_owner_names(&owner_names);
            info!(count = owners.len(), "loaded house owners");
        }
        Err(e) => anyhow::bail!("house owners cannot be read: {e}"),
    }
    match house_store.load_house_lists().await {
        Ok(lists) => {
            let mut unique = std::collections::HashSet::new();
            for row in &lists {
                for name in crate::house::AccessList::candidate_names(&row.list) {
                    unique.insert(name);
                }
            }
            let names: Vec<String> = unique.into_iter().collect();
            let resolved = match house_store.guid_by_names(&names).await {
                Ok(m) => m,
                Err(e) => {
                    tracing::warn!(error = %e, "house list name bulk resolve failed");
                    HashMap::new()
                }
            };
            for (name, guid) in &resolved {
                world.houses.name_to_guid.insert(name.clone(), *guid);
            }
            for row in &lists {
                world
                    .houses
                    .apply_list_row(row.house_id_u32(), row.listid_u32(), &row.list, |n| {
                        resolved.get(n).copied()
                    });
            }
            info!(count = lists.len(), "loaded house access lists");
        }
        Err(e) => anyhow::bail!("house guest lists cannot be read: {e}"),
    }
    if world.config.persist_map_items().unwrap_or(false) {
        // Named after the map that is loaded, which `TFS_MAP_OTBM` may have picked.
        let folder = std::env::var("TFS_LIVE_MAP_DIR").ok();
        let file = |rel: &str| crate::map_live::live_map_file(data_path, rel, folder.as_deref());
        let live = file(&crate::config::live_map_relative_for_map_file(map_rel));
        // It used to be named after `mapName` always.
        let old = world.config.live_map_relative().ok().map(|rel| file(&rel));
        if let Some(old) = old.filter(|old| old.is_file() && !live.is_file()) {
            tracing::warn!(
                found = %old.display(),
                wanted = %live.display(),
                "no saved map items for this map yet, but there is a file under mapName. Stop the \
                 server and rename it if it belongs to this map"
            );
        }
        world.live_map_path = Some(live);
        world.load_live_map();
    }
    let rows = house_store
        .load_tile_store()
        .instrument(tracing::info_span!("tile_store_load"))
        .await
        .map_err(|e| anyhow::anyhow!("house items cannot be read: {e}"))?;
    let count = rows.len();
    let decoded =
        tokio::task::spawn_blocking(move || crate::house::decode_all_tile_store_rows(&rows))
            .await
            .context("house tile_store decode")?;
    let loss = tracing::info_span!("tile_store_overlay")
        .in_scope(|| crate::house::apply_decoded_house_items(world, decoded));
    info!(count, "loaded house tile_store");
    let last = tfs_rust_db::load_last_world(db)
        .await
        .map_err(|e| anyhow::anyhow!("server_config cannot be read: {e}"))?;
    let accepted = std::env::var(crate::house::loss_guard::ACCEPT_VAR).ok();
    crate::house::loss_guard::check(&loss, this_world, last.as_ref(), accepted.as_deref())
        .map_err(anyhow::Error::msg)?;
    if let Some(last) = last.filter(|last| last != this_world) {
        tracing::warn!(?last, now = ?this_world, "this database last ran another world");
    }
    if let Err(e) = tfs_rust_db::save_last_world(db, this_world).await {
        tracing::warn!(error = %e, "map and rules not noted in the database");
    }
    if let Err(e) = house_store
        .upsert_house_info(&world.houses.house_info_upserts())
        .await
    {
        tracing::warn!(error = %e, "house XML metadata upsert failed");
    }
    if let Err(e) = world
        .process_houses_at_boot()
        .instrument(tracing::info_span!("house_boot_save"))
        .await
    {
        tracing::warn!(error = %e, "boot house process failed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_save_timeout_defaults_to_two_minutes_and_never_drops_below_ten_seconds() {
        assert_eq!(
            shutdown_save_timeout_secs(DEFAULT_SHUTDOWN_SAVE_TIMEOUT_SECS),
            120
        );
        assert_eq!(shutdown_save_timeout_secs(600), 600);
        assert_eq!(shutdown_save_timeout_secs(3), 10);
        assert_eq!(shutdown_save_timeout_secs(-1), 10);
    }
}
