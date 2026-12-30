//! Rust side of the lab: run a [`Scenario`] on a headless beat-driven `GameWorld`.
//!
//! Mirrors `parity_oracle.cc` step for step:
//! - synthetic arena of grass (type 102) with radius `R`, no tiles outside (not walkable);
//! - `seed_parity_rng(seed)` before setup;
//! - players log in through `login::apply_loaded_player` (first-login defaults), monsters
//!   spawn through `GameWorld::spawn_monster`;
//! - each beat: client packets through the live packet handler, then `advance_beat`.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use tfs_rust_common::ItemTypeId;

use anyhow::{Context, Result, anyhow, bail};
use slotmap::{Key, SlotMap};
use tfs_rust_common::enums::{Direction, ZoneType};
use tfs_rust_common::game_packet::{SayPayload, ThrowPayload, UseItemExPayload, UseItemPayload};
use tfs_rust_common::{ConnId, GameCommand, GamePacket, Position, ProtocolVersion};
use tfs_rust_content::groups::GroupDatabase;
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::monsters::MonsterDatabase;
use tfs_rust_content::npcs::NpcDatabase;
use tfs_rust_content::otbm::TownData;
use tfs_rust_content::vocations::VocationRegistry;
use tfs_rust_core::config::ConfigManager;
use tfs_rust_core::creature::CreatureKind;
use tfs_rust_core::event_dispatcher::NullEventDispatcher;
use tfs_rust_core::game_world::GameWorld;
use tfs_rust_core::ids::{CreatureId, ItemId};
use tfs_rust_core::map::{Map, SparseGrid};
use tfs_rust_core::parity_trace::{self, ParityEvent};
use tfs_rust_core::spawn::SpawnManager;
use tfs_rust_core::tile::{HouseTile, Tile, TileBody};
use tfs_rust_db::DbPool;
use tfs_rust_db::items::ItemRecord;
use tfs_rust_db::player::{LoadedPlayerData, PlayerItemPayload, PlayerRecord};

use crate::scenario::{Action, ActorKind, Dir, Scenario, SendTok, SkillName, WORLD};

mod checks;
mod client;

/// What each player's connection was sent in one beat, packet by packet.
type BeatOutput = HashMap<ConnId, Vec<Arc<[u8]>>>;

/// Same type id the oracle lays (`parity_oracle.cc` `ArenaGroundType`): grass, waypoints 150.
const ARENA_GROUND_TYPE: ItemTypeId = ItemTypeId(102);
// A multiple of 16 like the oracle's [32016,32016], so both arenas cut 16×16 blocks at the same
// relative tiles (block order decides spectator order, `crmain.cc:101`).
const DEFAULT_ARENA_CENTER: (u16, u16, u8) = (32016, 32016, 7);

thread_local! {
    /// This run's arena centre: [`DEFAULT_ARENA_CENTER`] or the scenario's `origin`.
    static ARENA_CENTER: std::cell::Cell<(u16, u16, u8)> =
        const { std::cell::Cell::new(DEFAULT_ARENA_CENTER) };
}

fn arena_center() -> (u16, u16, u8) {
    ARENA_CENTER.with(std::cell::Cell::get)
}
const MAP_SIZE: u16 = 65000;

fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| tokio::runtime::Runtime::new().expect("tokio runtime"))
}

/// Lab-only group id: access, no flags.
const PARITY_ACCESS_GROUP: u16 = 99;

/// Content loaded once per process (items and the monster pack are the slow part).
pub struct Content {
    items: Arc<ItemDatabase>,
    monsters: Arc<MonsterDatabase>,
    vocations: Arc<VocationRegistry>,
    groups: Arc<GroupDatabase>,
    mechanics_dir: std::path::PathBuf,
    /// The real map's action and unique ids by field, read on first use.
    map_ids: std::sync::OnceLock<HashMap<Position, Vec<tfs_rust_core::map::MapItemIds>>>,
    /// The 8.0 and 8.60 item catalogs and monster packs, read on first use.
    v800: OnceLock<std::result::Result<VersionPack, String>>,
    v860: OnceLock<std::result::Result<VersionPack, String>>,
}

/// One version's item catalog (`ItemDatabase::load_version`) and its monster pack (with
/// the version's overlays).
#[derive(Clone)]
struct VersionPack {
    items: Arc<ItemDatabase>,
    monsters: Arc<MonsterDatabase>,
}

impl VersionPack {
    fn load(data_dir: &Path, version: ProtocolVersion) -> Result<Self> {
        let items = Arc::new(
            ItemDatabase::load_version(data_dir, version)
                .map_err(|e| anyhow!("{version} item catalog: {e}"))?,
        );
        let paths = tfs_rust_common::DataPaths::for_version(data_dir, version);
        let monsters = Arc::new(
            MonsterDatabase::load_paths(&paths, items.as_ref())
                .map_err(|e| anyhow!("{version} monster pack: {e}"))?,
        );
        Ok(Self { items, monsters })
    }
}

impl Content {
    /// What the client's data file says about each object type, for the client model.
    pub fn object_kinds(&self) -> crate::client_model::ObjectKinds {
        crate::client_model::ObjectKinds::from_items(self.items.as_ref())
    }

    pub fn load(data_dir: &Path) -> Result<Self> {
        let ron = ItemDatabase::base_path(data_dir);
        let items =
            Arc::new(ItemDatabase::load_ron(&ron).map_err(|e| anyhow!("{}: {e}", ron.display()))?);
        let monsters = Arc::new(
            MonsterDatabase::load_dir(&data_dir.join("monster"), items.as_ref())
                .map_err(|e| anyhow!("monster pack: {e}"))?,
        );
        let voc = data_dir.join("defs/vocations.lua");
        let vocations =
            Arc::new(VocationRegistry::load(&voc).map_err(|e| anyhow!("{}: {e}", voc.display()))?);
        let grp = data_dir.join("defs/groups.lua");
        let mut groups =
            GroupDatabase::load(&grp).map_err(|e| anyhow!("{}: {e}", grp.display()))?;
        // `group p1 99`: staff access and no other flag, to pair with a single 7.72
        // `right` such as SPECIAL_MOVEUSE (the gamemaster group carries many flags).
        groups.groups.insert(
            PARITY_ACCESS_GROUP,
            tfs_rust_content::groups::Group {
                id: PARITY_ACCESS_GROUP,
                name: "parity access".into(),
                access: true,
                max_depot_items: 0,
                max_vip_entries: 0,
                flags: HashMap::new(),
            },
        );
        let groups = Arc::new(groups);
        Ok(Self {
            items,
            monsters,
            vocations,
            groups,
            mechanics_dir: data_dir.to_path_buf(),
            map_ids: std::sync::OnceLock::new(),
            v800: OnceLock::new(),
            v860: OnceLock::new(),
        })
    }

    /// The item catalog and monster pack of `version`.
    fn pack(&self, version: ProtocolVersion) -> Result<VersionPack> {
        let cell = match version.raw() {
            772 => {
                return Ok(VersionPack {
                    items: Arc::clone(&self.items),
                    monsters: Arc::clone(&self.monsters),
                });
            }
            800 => &self.v800,
            860 => &self.v860,
            other => bail!("the lab runs 772, 800 and 860, not {other}"),
        };
        cell.get_or_init(|| {
            VersionPack::load(&self.mechanics_dir, version).map_err(|e| format!("{e:#}"))
        })
        .clone()
        .map_err(|e| anyhow!(e))
    }

    /// Action and unique ids of `data/world/forgotten.otbm`, so items laid at real map
    /// coordinates (`origin`) carry the ids the map editor gave them and the scripts bound
    /// to them run. Rust only: 7.72 has no action ids.
    fn map_ids(&self) -> &HashMap<Position, Vec<tfs_rust_core::map::MapItemIds>> {
        self.map_ids.get_or_init(|| {
            let path = self.mechanics_dir.join("world/forgotten.otbm");
            tfs_rust_content::otbm::OtbmLoader::open(&path)
                .and_then(|otbm| tfs_rust_core::map::map_item_ids(&otbm))
                .unwrap_or_else(|e| {
                    eprintln!("{}: map ids not loaded: {e}", path.display());
                    HashMap::new()
                })
        })
    }
}

/// Default `data/` directory of this checkout.
pub fn default_data_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn temp_config() -> Result<ConfigManager> {
    // 7.72 always checks the spellbook (`CheckSpellbook`, magic.cc); its login message
    // names "Tibia", which `login.lua` takes from `serverName`.
    ConfigManager::from_source(
        "depotFreeLimit = 2000\ndepotPremiumLimit = 10000\nfreePremium = false\nlearnSpells = true\nserverName = \"Tibia\"\n",
        "parity config",
    )
    .map_err(|e| anyhow!("config: {e}"))
}

fn center() -> Position {
    let (x, y, z) = arena_center();
    Position::new(x, y, z)
}

fn offset(dx: i32, dy: i32) -> Position {
    let (x, y, z) = arena_center();
    Position::new((i32::from(x) + dx) as u16, (i32::from(y) + dy) as u16, z)
}

/// [`offset`] on the arena floor plus `dz`.
fn offset_z(dx: i32, dy: i32, dz: i32) -> Position {
    let p = offset(dx, dy);
    Position::new(p.x, p.y, (i32::from(p.z) + dz) as u8)
}

fn build_world(content: &Content, scenario: &Scenario) -> Result<GameWorld> {
    let mut map = Map {
        width: MAP_SIZE,
        height: MAP_SIZE,
        grid: SparseGrid::new(),
        towns: HashMap::new(),
        waypoints: HashMap::new(),
        house_tiles: Vec::new(),
        refresh_positions: Default::default(),
        refresh_snapshots: HashMap::new(),
        live_dirty: Default::default(),
        live_baselines: HashMap::new(),
        loaded_container_contents: Vec::new(),
    };
    map.towns.insert(
        1,
        TownData {
            id: 1,
            name: "Parity".into(),
            temple_position: center(),
        },
    );
    // The 7.72 depot towns (`map.dat` `Depot = (N, ...)`) under the map's town ids, N + 1,
    // so mail finds its town (`GetDepotNumber`). Town 1 (Thais) stays the arena's town.
    for (id, name) in [
        (2, "Carlin"),
        (3, "Kazordoon"),
        (4, "Ab'Dendriel"),
        (5, "Edron"),
        (6, "Darashia"),
        (7, "Venore"),
        (8, "Ankrahmun"),
        (9, "Port Hope"),
    ] {
        map.towns.insert(
            id,
            TownData {
                id,
                name: name.into(),
                temple_position: center(),
            },
        );
    }
    let r = scenario.radius;
    for dy in -r..=r {
        for dx in -r..=r {
            if scenario.holes.contains(&(dx, dy)) {
                continue;
            }
            let pz = scenario
                .pz
                .iter()
                .any(|r| (r.0..=r.2).contains(&dx) && (r.1..=r.3).contains(&dy));
            // As the OTBM loader marks a protection zone: the zone and the tile flag.
            let body = TileBody {
                ground: Some(ARENA_GROUND_TYPE),
                ground_item: None,
                stacks: None,
                flags: if pz {
                    tfs_rust_core::tile::flags::PROTECTIONZONE
                } else {
                    0
                },
                zone: if pz {
                    ZoneType::Protection
                } else {
                    ZoneType::Normal
                },
            };
            let tile = if scenario.house.as_ref().is_some_and(|h| h.contains(dx, dy)) {
                Tile::House(HouseTile {
                    inner: body,
                    house_id: LAB_HOUSE_ID,
                })
            } else {
                Tile::Normal(body)
            };
            map.insert_tile(offset(dx, dy), tile);
        }
    }
    // `floor <dz>`: same-radius grass on other floors (holes are on the arena floor only).
    for &dz in &scenario.floors {
        for dy in -r..=r {
            for dx in -r..=r {
                if scenario.holes_z.contains(&(dx, dy, dz)) {
                    continue;
                }
                let body = TileBody {
                    ground: Some(ARENA_GROUND_TYPE),
                    ground_item: None,
                    stacks: None,
                    flags: 0,
                    zone: ZoneType::Normal,
                };
                map.insert_tile(offset_z(dx, dy, dz), Tile::Normal(body));
            }
        }
    }

    for &(x, y, z, pr) in &scenario.pads {
        for dy in -pr..=pr {
            for dx in -pr..=pr {
                let p = Position {
                    x: (i32::from(x) + dx) as u16,
                    y: (i32::from(y) + dy) as u16,
                    z,
                };
                map.insert_tile(
                    p,
                    Tile::Normal(TileBody {
                        ground: Some(ARENA_GROUND_TYPE),
                        ground_item: None,
                        stacks: None,
                        flags: 0,
                        zone: ZoneType::Normal,
                    }),
                );
            }
        }
    }

    let version = scenario.version;
    let pack = content.pack(version)?;
    let mechanics = tfs_rust_core::load_mechanics(&content.mechanics_dir, version);
    let mut world = GameWorld::new(
        map,
        SlotMap::default(),
        Box::new(NullEventDispatcher),
        Rc::new(temp_config()?),
        DbPool::lazy_for_tests().map_err(|e| anyhow!("db pool: {e}"))?,
        SpawnManager::from_zones(Vec::new()),
        pack.items,
        pack.monsters,
        Arc::new(NpcDatabase::new()),
        Arc::clone(&content.groups),
        Arc::clone(&content.vocations),
        tfs_rust_net::Codec::from_version(version).map_err(|e| anyhow!("{version} codec: {e}"))?,
        mechanics,
    );
    let npcs = scenario
        .actors
        .iter()
        .any(|a| matches!(a.kind, ActorKind::Npc { .. }));
    install_lua(&mut world, &content.mechanics_dir, npcs, version)?;
    // The quest log's quests (`data/XML/quests.xml`), as `run_server` loads them.
    let quests = content.mechanics_dir.join("XML/quests.xml");
    if quests.is_file() {
        world.quests = tfs_rust_content::quests::QuestCatalog::load(&quests)
            .map_err(|e| anyhow!("{}: {e}", quests.display()))?;
    }
    // Level and quest door ids, as `run_server` loads them (closing on step-off).
    world.door_ids = tfs_rust_core::load_door_ids(&content.mechanics_dir);
    world.stepping_tiles = tfs_rust_core::load_stepping_tiles(&content.mechanics_dir);
    // 7.72 checks the player record when it writes the player list every five real
    // minutes (`main.cc` `CreatePlayerList`), which the oracle skips; Rust checks it
    // at login. Keep the record out of the lab.
    world.players_record = u32::MAX;
    // Both sides label creature ids in the wire by matching every 4-byte window. The oracle's
    // first id depends on its boot map, so a Rust id of exactly 0x40000000 could match plain
    // data bytes (speed 320 after an empty light is `00 00 00 40`) that the oracle leaves
    // unlabelled. Start Rust ids where no packet field lands.
    world.next_monster_wire_id = 0x4000_1000;
    // The oracle's game clock is pinned to noon: brightness 0xFF, colour 0xD7 (`GetAmbiente`).
    parity_trace::pin_world_light(&mut world, 0xFF, 0xD7);
    // `GetTime` answers 12:00 (NPC `%T`, Lua `getWorldTime`).
    parity_trace::pin_world_time(&mut world, 12 * 60);
    Ok(world)
}

/// The data pack's Lua as `run_server` loads it, cut to what the lab exercises: the
/// `data/lib` stage, the scripts interface, action, weapon and spell scripts, and the natively compiled spells (native
/// code runs first, Lua after, as live).
fn install_lua(
    world: &mut GameWorld,
    data_dir: &Path,
    npcs: bool,
    version: ProtocolVersion,
) -> Result<()> {
    tfs_rust_core::lua::scope::register_lua_mutation_hooks();
    let mut lua = tfs_rust_lua::LuaRuntime::new().map_err(|e| anyhow!("lua: {e}"))?;
    // The version overlays (`data/versions/<v>/`), as `run_server` sets them: every
    // loader below lists its files through them. 7.72 has none.
    lua.set_data_paths(tfs_rust_common::DataPaths::for_version(data_dir, version))
        .map_err(|e| anyhow!("data paths: {e}"))?;
    tfs_rust_lua::inject_door_tables_from_global(&lua, data_dir)
        .map_err(|e| anyhow!("door tables: {e}"))?;
    tfs_rust_lua::load_data_lib(&lua, data_dir).map_err(|e| anyhow!("data lib: {e}"))?;
    tfs_rust_lua::inject_era_formulas(&lua, data_dir, version.raw())
        .map_err(|e| anyhow!("era formulas: {e}"))?;
    lua.register_data_lib_native()
        .map_err(|e| anyhow!("data lib natives: {e}"))?;
    // The oracle runtime runs on UTC (`login.lua` prints the last-login time), so the
    // lab's Lua clock reads UTC whatever the host time zone is.
    lua.exec_chunk(
        "parity_utc_clock",
        r#"local date = os.date
os.date = function(fmt, t)
    if type(fmt) == "string" and fmt:sub(1, 1) ~= "!" then
        fmt = "!" .. fmt:gsub("%%Z", "UTC")
    end
    return date(fmt, t)
end"#,
    )
    .map_err(|e| anyhow!("utc clock: {e}"))?;
    // Allowlisted creature scripts and event callbacks (`login.lua` sends the login
    // message), as `run_server` loads them before the content scripts.
    tfs_rust_lua::load_scripts_interface(&lua, data_dir)
        .map_err(|e| anyhow!("scripts interface: {e}"))?;
    // Chat channels from `data/scripts/chatchannels`, seeded as `run_server` seeds them.
    let channels = tfs_rust_lua::load_chat_channel_scripts(&mut lua, data_dir)
        .map_err(|e| anyhow!("chat channel scripts: {e}"))?;
    let chat_hooks = tfs_rust_core::chat::ChatChannelHookRegistry::from_defs(&channels);
    for def in channels {
        world
            .chat
            .add_normal_channel(tfs_rust_core::chat::ChatChannel {
                id: def.id,
                name: def.name,
                public_channel: def.public,
                users: std::collections::HashSet::new(),
            });
    }
    let action_defs = tfs_rust_lua::load_action_scripts(&mut lua, data_dir)
        .map_err(|e| anyhow!("action scripts: {e}"))?;
    let weapons = lua
        .load_weapon_scripts(data_dir)
        .map_err(|e| anyhow!("weapon scripts: {e}"))?;
    let spells = lua
        .load_spell_scripts(data_dir)
        .map_err(|e| anyhow!("spell scripts: {e}"))?;
    // `run_server` patches each rune's item type from its spell (level, magic level,
    // name, charges), as TFS `luaSpellRegister` does; the look text reads them.
    Arc::make_mut(&mut world.items_db).apply_rune_spell_defs(&spells);
    world.weapons = Arc::new(weapons);
    world.spells = Arc::new(spells);
    if npcs {
        // The imported NPC pack (`data/npc/scripts`), as `run_server` loads it.
        let db = lua
            .load_npc_definitions(data_dir, world.items_db.as_ref())
            .map_err(|e| anyhow!("npc definitions: {e}"))?;
        world.npcs_db = Arc::new(db);
    }
    // Spells the server runs natively, as `run_server` compiles them.
    parity_trace::install_native_spell_combats(world, data_dir, version);
    // Talkactions (`/i`, `alani`, ...), as `run_server` loads them.
    let talkaction_defs = tfs_rust_lua::load_all_talkaction_scripts(&mut lua, data_dir)
        .map_err(|e| anyhow!("talkaction scripts: {e}"))?;
    // Movement scripts (`data/scripts/movements/**`) and the action-id handlers compiled
    // from them, as `run_server` loads them.
    let mut move_events = tfs_rust_lua::MoveEventsRegistry::default();
    let move_defs = tfs_rust_lua::load_move_event_scripts(&mut lua, data_dir)
        .map_err(|e| anyhow!("movement scripts: {e}"))?;
    tfs_rust_lua::merge_move_event_defs(&mut move_events, &lua, move_defs);
    world.aid_move_handlers = tfs_rust_core::NativeAidMoveRegistry::from_compiled(
        tfs_rust_lua::compile_aid_move_handlers(data_dir),
        &world.map.towns,
    );
    let mut dispatcher =
        tfs_rust_core::lua::event_dispatcher::LuaEventDispatcher::new(lua, move_events);
    dispatcher.set_chat_hooks(chat_hooks);
    dispatcher.set_talkactions(tfs_rust_core::talkactions::TalkActionRegistry::from_defs(
        talkaction_defs,
    ));
    parity_trace::install_actions(world, &mut dispatcher, action_defs, data_dir);
    world.events = std::rc::Rc::new(dispatcher);
    Ok(())
}

/// First-login character, as `LoadPlayerData` leaves a slot with no saved file
/// (`crplayer.cc` `LoadPlayerData`: race 1, no profession, race default skills).
fn first_login_record(guid: u32, name: &str, pos: Position) -> PlayerRecord {
    PlayerRecord {
        id: guid as i32,
        name: name.into(),
        account_id: guid as i32,
        group_id: 1,
        sex: 1,
        vocation: 0,
        experience: 0,
        level: 1,
        maglevel: 0,
        health: 150,
        healthmax: 150,
        blessings: 0,
        mana: 0,
        manamax: 0,
        manaspent: 0,
        soul: 100,
        // What 7.72 `CheckOutfit` gives a new male character (base outfit, default
        // colours); a lab gamemaster has no `GAMEMASTER_OUTFIT` right, so it applies to
        // gamemaster accounts too.
        lookbody: 69,
        lookfeet: 76,
        lookhead: 78,
        looklegs: 58,
        looktype: 128,
        lookaddons: 0,
        posx: i32::from(pos.x),
        posy: i32::from(pos.y),
        posz: i32::from(pos.z),
        cap: 400,
        lastlogin: 1, // the oracle's `LastLoginTime = 1`: no first-login kit or outfit window
        lastlogout: 0,
        lastip: 0,
        conditions: None,
        skulltime: 0,
        murder_timestamps: String::new(),
        skull: 0,
        town_id: 1,
        balance: 0,
        offlinetraining_time: 0,
        offlinetraining_skill: 0,
        stamina: 2520,
        skill_fist: 10,
        skill_fist_tries: 0,
        skill_club: 10,
        skill_club_tries: 0,
        skill_sword: 10,
        skill_sword_tries: 0,
        skill_axe: 10,
        skill_axe_tries: 0,
        skill_dist: 10,
        skill_dist_tries: 0,
        skill_shielding: 10,
        skill_shielding_tries: 0,
        skill_fishing: 10,
        skill_fishing_tries: 0,
        direction: 2,
        save: 1,
        onlinetime: 0,
        deletion: 0,
        food_remaining: 0,
        soul_cycle: 0,
        soul_count: 0,
        soul_max_count: 0,
    }
}

/// Raw event kept until the run ends, so creatures can be labelled even when an event
/// fires before the spawn call returns their id (as the oracle does).
enum Raw {
    Event(i64, ParityEvent),
    State(i64, String, String),
    /// Watched tile: beat, offset, sorted object types.
    Tile(i64, (i32, i32), String),
    /// Wire: beat, player label, tokenized hex.
    Wire(i64, String, String),
    /// `minfo`: beat, monster label, body.
    MonsterInfo(i64, String, String),
}

struct Actor {
    label: String,
    cid: Option<CreatureId>,
    conn: Option<ConnId>,
    /// Wire id at spawn: kept after the creature is gone (a dead player's id still
    /// shows up in what others receive, e.g. a killer's stats).
    wire: u32,
    last_state: String,
    last_info: String,
}

/// `skill` lines: a saved character at that level with `progress` tries past it, as the
/// oracle loads it with `TSkill::Load(Act, ..., Exp = GetExpForLevel(Act) + progress)`.
fn apply_skills(
    record: &mut PlayerRecord,
    scenario: &Scenario,
    label: &str,
    vocations: &VocationRegistry,
) {
    if let Some((_, voc)) = scenario.vocations.iter().find(|v| v.0 == label) {
        record.vocation = *voc;
    }
    if let Some((_, level, progress)) = scenario.levels.iter().find(|v| v.0 == label) {
        record.level = i32::try_from(*level).unwrap_or(i32::MAX);
        // 772 `TSkillLevel::GetExpForLevel` with the human race's level Delta 100.
        record.experience = u64::try_from(tfs_rust_core::combat::math::experience_for_level_poly(
            i64::from(*level),
            100,
        ))
        .unwrap_or(0)
            + *progress;
        // Capacity as `TSkillLevel::Jump` adds it on the way up: the vocation's gain per
        // level (the oracle's `CarryStrength->Advance(Level - 1)`).
        let gain = vocations.get(record.vocation).map_or(0, |v| v.gain_cap);
        record.cap += (record.level - 1).max(0) * gain;
    }
    if let Some((_, cur, max)) = scenario.hps.iter().find(|v| v.0 == label) {
        record.health = *cur;
        record.healthmax = *max;
    }
    if let Some((_, cur, max)) = scenario.manas.iter().find(|v| v.0 == label) {
        record.mana = *cur;
        record.manamax = *max;
    }
    if let Some((_, minutes)) = scenario.staminas.iter().find(|v| v.0 == label) {
        record.stamina = *minutes;
    }
    if let Some((_, mask)) = scenario.blessings.iter().find(|v| v.0 == label) {
        record.blessings = *mask;
    }
    if let Some((_, secs)) = scenario.offlines.iter().find(|v| v.0 == label) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        record.lastlogout = now.saturating_sub(*secs);
    }
    for k in scenario.skills.iter().filter(|k| k.label == label) {
        if k.skill == SkillName::Magic {
            record.maglevel = k.value.into();
            record.manaspent = k.progress;
            continue;
        }
        let (level, tries) = match k.skill {
            SkillName::Magic => unreachable!("handled above"),
            SkillName::Fist => (&mut record.skill_fist, &mut record.skill_fist_tries),
            SkillName::Club => (&mut record.skill_club, &mut record.skill_club_tries),
            SkillName::Sword => (&mut record.skill_sword, &mut record.skill_sword_tries),
            SkillName::Axe => (&mut record.skill_axe, &mut record.skill_axe_tries),
            SkillName::Distance => (&mut record.skill_dist, &mut record.skill_dist_tries),
            SkillName::Shielding => (
                &mut record.skill_shielding,
                &mut record.skill_shielding_tries,
            ),
            SkillName::Fishing => (&mut record.skill_fishing, &mut record.skill_fishing_tries),
        };
        *level = k.value.into();
        *tries = k.progress;
    }
}

/// `learn` lines: the Rust spell name for each set of words, as `player_spells` stores it.
fn learned_spells(world: &GameWorld, scenario: &Scenario, label: &str) -> Result<Vec<String>> {
    scenario
        .learns
        .iter()
        .filter(|l| l.0 == label)
        .map(|(_, words)| {
            world
                .spells
                .get_instant_spell(words)
                .map(|(def, _)| def.name.clone())
                .with_context(|| format!("no spell has the words `{words}`"))
        })
        .collect()
}

/// `equip` lines as `player_items` rows: `pid` is the slot, `sid` only orders them.
/// `stow` lines follow as rows inside the bag slot's container (`pid` = its `sid`).
fn gear_rows(world: &GameWorld, scenario: &Scenario, label: &str) -> Vec<ItemRecord> {
    let count_of = |item: u16, count: u16| {
        // The oracle stores the count as the liquid type of a liquid container, so 0
        // (or no count) is an empty one there.
        if world
            .items_db
            .items
            .get(&ItemTypeId(item))
            .is_some_and(tfs_rust_content::otb::ItemType::is_fluid_container)
        {
            i16::try_from(count).unwrap_or(i16::MAX)
        } else {
            i16::try_from(count.max(1)).unwrap_or(i16::MAX)
        }
    };
    let mut rows: Vec<ItemRecord> = scenario
        .gear
        .iter()
        .filter(|g| g.label == label)
        .zip(101..)
        .map(|(g, sid)| ItemRecord {
            pid: i32::from(g.slot),
            sid,
            itemtype: g.item,
            count: count_of(g.item, g.count),
            attributes: Vec::new(),
        })
        .collect();
    if let Some(bag_sid) = rows.iter().find(|r| r.pid == 3).map(|r| r.sid) {
        let stowed: Vec<ItemRecord> = scenario
            .stows
            .iter()
            .filter(|s| s.0 == label)
            .zip(1001..)
            .map(|(&(_, item, count), sid)| ItemRecord {
                pid: bag_sid,
                sid,
                itemtype: item,
                count: count_of(item, count),
                attributes: Vec::new(),
            })
            .collect();
        rows.extend(stowed);
    }
    rows
}

fn dir_to_direction(d: Dir) -> Direction {
    match d {
        Dir::N => Direction::North,
        Dir::E => Direction::East,
        Dir::S => Direction::South,
        Dir::W => Direction::West,
        Dir::Ne => Direction::NorthEast,
        Dir::Se => Direction::SouthEast,
        Dir::Sw => Direction::SouthWest,
        Dir::Nw => Direction::NorthWest,
    }
}

fn dir_letter(d: Direction) -> &'static str {
    match d {
        Direction::North => "n",
        Direction::East => "e",
        Direction::South => "s",
        Direction::West => "w",
        Direction::SouthWest
        | Direction::SouthEast
        | Direction::NorthWest
        | Direction::NorthEast => "?",
    }
}

fn wire_id(world: &GameWorld, cid: CreatureId) -> u32 {
    match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.guid.get(),
        Some(CreatureKind::Monster(m)) => m.wire_id,
        Some(CreatureKind::Npc(n)) => n.wire_id,
        None => 0,
    }
}

/// The NPC name (`NpcType("<name>")`) of the script imported from `<file>.npc`: the
/// import names scripts after the NPC and records the source in a `-- Source:` line.
fn npc_script_name(data_dir: &Path, file: &str) -> Result<String> {
    let dir = data_dir.join("npc/scripts");
    let source = format!("-- Source: {file}.npc");
    for entry in std::fs::read_dir(&dir).with_context(|| dir.display().to_string())? {
        let path = entry?.path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if !text.lines().any(|l| l.trim_end() == source) {
            continue;
        }
        return npc_type_name(&text)
            .with_context(|| format!("{}: no NpcType name", path.display()));
    }
    bail!("no NPC script imported from {file}.npc")
}

fn npc_type_name(text: &str) -> Option<String> {
    text.split_once("NpcType(\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(name, _)| name.to_string())
}

/// [`npc_script_name`] for any version: a 7.72 `.npc` import first, then a script
/// `<file>.lua` in the version's `npc/scripts` (overlays included), else `<file>` is
/// the NPC name itself (`_` for a space).
fn npc_name_for(data_dir: &Path, file: &str, version: ProtocolVersion) -> Result<String> {
    if let Ok(name) = npc_script_name(data_dir, file) {
        return Ok(name);
    }
    if version.raw() == 772 {
        return npc_script_name(data_dir, file);
    }
    let paths = tfs_rust_common::DataPaths::for_version(data_dir, version);
    let want = format!("{file}.lua");
    for path in paths.files("npc/scripts", true) {
        if path.file_name().is_some_and(|n| *n == *want)
            && let Some(name) = std::fs::read_to_string(&path)
                .ok()
                .and_then(|t| npc_type_name(&t))
        {
            return Ok(name);
        }
    }
    Ok(file.replace('_', " "))
}

/// The lab's one house id (the oracle adds it as house 1 too).
const LAB_HOUSE_ID: u32 = 1;

/// `house`: owner and guests by guid, which follows player order from 1 on both sides.
fn install_house(world: &mut GameWorld, scenario: &Scenario) {
    let Some(house) = &scenario.house else {
        return;
    };
    let guid_of = |label: &str| -> u32 {
        scenario
            .actors
            .iter()
            .filter(|a| matches!(a.kind, ActorKind::Player))
            .position(|a| a.label == label)
            .map_or(0, |i| u32::try_from(i + 1).unwrap_or(0))
    };
    world.houses.ensure_houses([LAB_HOUSE_ID]);
    if let Some(owner) = &house.owner {
        world.houses.set_owner(
            LAB_HOUSE_ID,
            tfs_rust_common::PlayerGuid::new(guid_of(owner)),
        );
        world
            .houses
            .set_owner_name(LAB_HOUSE_ID, format!("Parity {owner}"));
    }
    // The oracle's lab house writes its guest list as one "Parity pN" line each, or the
    // rule after `=` (`_` a space); `parse_list` hands the resolver lowercase names.
    let guest_text: String = house
        .guests
        .iter()
        .map(|g| match g.strip_prefix('=') {
            Some(rule) => format!("{}\n", rule.replace('_', " ")),
            None => format!("Parity {g}\n"),
        })
        .collect();
    world.houses.apply_list_row(
        LAB_HOUSE_ID,
        tfs_rust_core::house::GUEST_LIST,
        &guest_text,
        |name| name.strip_prefix("parity ").map(guid_of),
    );
    if let Some(rec) = world.houses.records.get_mut(&LAB_HOUSE_ID) {
        rec.name = "Parity House".to_string();
        rec.entry_pos = offset(house.rect.0 - 1, house.rect.1);
    }
}

// Creatures that are not scenario actors (summons, respawns) are labelled `~1`, `~2`, ...
// by wire id, which both servers hand out in creation order. Like the oracle, the wire
// and heap lines carry `@@<id>@@` until the whole trace is known.
thread_local! {
    static EXTRAS: RefCell<(HashMap<CreatureId, u32>, BTreeSet<u32>)> =
        RefCell::new((HashMap::new(), BTreeSet::new()));
}

/// Remember the wire id of every non-actor monster and NPC alive now.
fn note_extras(world: &GameWorld, actors: &[Actor]) {
    EXTRAS.with(|e| {
        let mut e = e.borrow_mut();
        for (cid, kind) in world.creatures.iter() {
            if matches!(kind, CreatureKind::Player(_)) || actors.iter().any(|a| a.cid == Some(cid))
            {
                continue;
            }
            let id = wire_id(world, cid);
            if id != 0 {
                e.0.insert(cid, id);
                e.1.insert(id);
            }
        }
    });
}

fn label_of(actors: &[Actor], cid: CreatureId) -> String {
    if let Some(a) = actors.iter().find(|a| a.cid == Some(cid)) {
        return a.label.clone();
    }
    EXTRAS.with(|e| match e.borrow().0.get(&cid) {
        Some(id) => format!("@@{id}@@"),
        None => "?".to_string(),
    })
}

/// Replace `@@<id>@@` with `~<rank>` among all ids the trace names.
fn resolve_extras(out: &str) -> String {
    let mut ids = BTreeSet::new();
    let mut rest = out;
    while let Some(start) = rest.find("@@") {
        let tail = &rest[start + 2..];
        let end = tail.find("@@").unwrap_or(0);
        if let Ok(id) = tail[..end].parse::<u32>() {
            ids.insert(id);
        }
        rest = &tail[end + 2..];
    }
    let mut out = out.to_string();
    for (rank, id) in ids.iter().enumerate() {
        out = out.replace(&format!("@@{id}@@"), &format!("~{}", rank + 1));
    }
    out
}

fn state_body(world: &GameWorld, actors: &[Actor], cid: Option<CreatureId>) -> String {
    let Some(kind) = cid.and_then(|c| world.creatures.get(c)) else {
        return "\"gone\":true".to_string();
    };
    let base = kind.base();
    let c = center();
    // The oracle traces `TMonster::Target` for monsters and `Combat.AttackDest` otherwise.
    // Rust keeps the monster's `Target` in `follow_target` (`idle_stimulus.rs`
    // `monster_cast_target_id`) and `AttackDest` in `attack_target`.
    let target_id = match kind {
        CreatureKind::Monster(_) => base.follow_target,
        CreatureKind::Player(_) | CreatureKind::Npc(_) => base.attack_target,
    };
    let target = target_id.map_or_else(
        || "null".to_string(),
        |t| format!("\"{}\"", label_of(actors, t)),
    );
    format!(
        "\"x\":{},\"y\":{},\"z\":{},\"d\":\"{}\",\"hp\":{},\"spd\":{},\"tgt\":{}",
        i32::from(base.position.x) - i32::from(c.x),
        i32::from(base.position.y) - i32::from(c.y),
        i32::from(base.position.z) - i32::from(c.z),
        dir_letter(base.direction),
        // NPC hit points come from the 7.72 race (`SetSkills`), which the imported
        // NPC scripts do not carry; NPCs trace the health percent the wire shows.
        match kind {
            CreatureKind::Npc(_) => base.health * 100 / base.max_health.max(1),
            CreatureKind::Player(_) | CreatureKind::Monster(_) => base.health,
        },
        cid.and_then(|c| parity_trace::wire_speed(world, c))
            .unwrap_or(0),
        target,
    ) + &match kind {
        CreatureKind::Player(p) => format!(",\"mp\":{}", p.mana),
        CreatureKind::Monster(_) | CreatureKind::Npc(_) => String::new(),
    }
}

/// Objects on a tile other than its ground, with their ids (stack order).
fn loose_items(world: &GameWorld, pos: Position) -> Vec<(ItemId, u16)> {
    let Some(tile) = world.map.get_tile(pos) else {
        return Vec::new();
    };
    tile.body()
        .script_stack_item_ids()
        .filter_map(|id| world.items.get(id).map(|it| (id, it.item_type.get())))
        .collect()
}

fn emit_tiles(
    world: &GameWorld,
    watches: &mut [((i32, i32), Option<String>)],
    beat: i64,
    raw: &RefCell<Vec<Raw>>,
) {
    for (at, last) in watches.iter_mut() {
        // The oracle's `EmitTiles` skips BANK objects (grounds).
        let mut types: Vec<u16> = loose_items(world, offset(at.0, at.1))
            .into_iter()
            .map(|(_, t)| t)
            .filter(|t| !world.items_db.is_terrain_bank(ItemTypeId(*t)))
            .collect();
        types.sort_unstable();
        let list = types
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(",");
        if last.as_deref() != Some(list.as_str()) {
            *last = Some(list.clone());
            raw.borrow_mut().push(Raw::Tile(beat, *at, list));
        }
    }
}

/// `at N world ...`: map edits, run before that beat's packets.
/// A `hole` tile has no tile at all; the oracle still `Create`s objects there, so lay an
/// empty one first (stairs and holes are ground-like objects on real maps).
fn ensure_tile(world: &mut GameWorld, p: Position) {
    if world.map.get_tile(p).is_none() {
        world.map.insert_tile(
            p,
            Tile::Normal(TileBody {
                ground: None,
                ground_item: None,
                stacks: None,
                flags: 0,
                zone: ZoneType::Normal,
            }),
        );
    }
}

/// `world lua <code>`: the chunk with each `$<label>` replaced by that creature's Lua id
/// (longest labels first, so `$p10` is not read as `$p1`).
fn run_lua_line(world: &mut GameWorld, actors: &[Actor], beat: u32, code: &str) -> Result<()> {
    let mut labelled: Vec<&Actor> = actors.iter().filter(|a| a.cid.is_some()).collect();
    labelled.sort_by_key(|a| std::cmp::Reverse(a.label.len()));
    let mut chunk = code.to_string();
    for a in labelled {
        let Some(cid) = a.cid else { continue };
        let id = tfs_rust_lua::lua_creature_id::to_lua(cid.data().as_ffi());
        chunk = chunk.replace(&format!("${}", a.label), &id.to_string());
    }
    tfs_rust_core::lua::scope::run_lua_chunk(world, &format!("sim beat {beat}"), &chunk)
        .map_err(|e| anyhow!("beat {beat}: lua `{code}`: {e}"))
}

fn run_world_edit(world: &mut GameWorld, action: &Action) -> Result<()> {
    match action {
        Action::PlaceItem { item, at, value } => {
            let p = offset(at.0, at.1);
            ensure_tile(world, p);
            // The oracle lays objects with `Create(Con, Type, Value)`: Value 0 by default,
            // so an empty fluid container.
            world
                .lua_script_game_create_item(ItemTypeId(*item), *value, Some((p.x, p.y, p.z)))
                .map_err(|e| anyhow!("place {item}: {e}"))?
                .with_context(|| format!("place {item} at {at:?} failed"))?;
        }
        Action::ClearTile { at } => {
            if let Some((id, _)) = loose_items(world, offset(at.0, at.1)).first().copied() {
                world
                    .lua_script_item_remove(id.data().as_ffi(), -1)
                    .map_err(|e| anyhow!("clear {at:?}: {e}"))?;
            }
        }
        Action::Refresh => {
            // The oracle hands `RefreshSector` (operate.c) every sector holding a refresh field.
            let sectors: BTreeSet<(i32, i32)> = world
                .map
                .refresh_positions
                .iter()
                .map(|p| (i32::from(p.x) / 32, i32::from(p.y) / 32))
                .collect();
            for (sx, sy) in sectors {
                world.refresh_cylinder(sx, sy);
            }
        }
        Action::Raid {
            race,
            at,
            spread,
            count,
            lifetime,
            radius,
            message,
        } => {
            world.queue_attack_wave_now(tfs_rust_core::raid_waves::AttackWave {
                execution_round: 0,
                message: message.clone(),
                message_class: 19,
                center: offset(at.0, at.1),
                spread: *spread,
                monster_name: Some(race.replace('_', " ")),
                min_count: count.0,
                max_count: count.1,
                lifetime_rounds: *lifetime,
                radius: *radius,
                script: None,
            });
        }
        _ => bail!("not a map edit"),
    }
    Ok(())
}

/// `content` lines (an object created in a field's container, as the oracle's
/// `Create(Con, ..)`), then `refresh` rectangles: the map flag and the boot snapshot of
/// fields whose objects change in place, so the setup objects are the original map.
fn lay_contents_and_refresh(world: &mut GameWorld, scenario: &Scenario) -> Result<()> {
    for &(outer, dx, dy, inner, value) in &scenario.contents {
        let Some((con, _)) = loose_items(world, offset(dx, dy))
            .into_iter()
            .find(|(_, t)| *t == outer)
        else {
            bail!("content: no object {outer} at {dx},{dy}");
        };
        world
            .lua_script_container_add_item(
                con.data().as_ffi(),
                ItemTypeId(inner),
                u32::from(value),
                -1,
                0,
            )
            .map_err(|e| anyhow!("content {inner}: {e}"))?
            .with_context(|| format!("content {inner} in {outer} at {dx},{dy} failed"))?;
    }
    for &(x0, y0, x1, y1) in &scenario.refresh {
        for dy in y0..=y1 {
            for dx in x0..=x1 {
                let p = offset(dx, dy);
                if let Some(tile) = world.map.get_tile_mut(p) {
                    tile.body_mut().flags |= tfs_rust_core::tile::flags::REFRESH;
                    world.map.refresh_positions.insert(p);
                }
            }
        }
    }
    world.snapshot_in_place_refresh_tiles();
    Ok(())
}

/// Client stack position of the first object of `item` type on a tile. The client
/// names a disguised object by its disguise, so that matches too.
fn stack_pos_of(world: &GameWorld, pos: Position, item: u16) -> Result<u8> {
    let tile = world
        .map
        .get_tile(pos)
        .with_context(|| format!("no tile at {pos:?}"))?;
    let id = loose_items(world, pos)
        .into_iter()
        .find(|(_, t)| *t == item || world.items_db.wire_id_for_server(ItemTypeId(*t)) == item)
        .map(|(id, _)| id)
        .with_context(|| format!("no item {item} at {pos:?}"))?;
    tile.get_item_stack_pos(id)
        .with_context(|| format!("item {item} has no stack position"))
}

/// Take this beat's output (the oracle traces it at `ParitySendAll`, the end of
/// `AdvanceGame`) and trace each player's bytes, with actor ids as `<label>`. Returns
/// the output for the simulation checks.
fn emit_wire(
    world: &mut GameWorld,
    scenario: &Scenario,
    actors: &[Actor],
    beat: i64,
    raw: &RefCell<Vec<Raw>>,
) -> BeatOutput {
    note_extras(world, actors);
    let out: BeatOutput = world.flush_output_buffers().into_iter().collect();
    if !scenario.wire {
        return out;
    }
    let ids: Vec<(u32, &str)> = actors
        .iter()
        .map(|a| (a.wire, a.label.as_str()))
        .filter(|(id, _)| *id != 0)
        .collect();
    let text_ids = world.script_env.next_window_text_id;
    for a in actors {
        let Some(conn) = a.conn else {
            continue;
        };
        let bytes: Vec<u8> = out
            .get(&conn)
            .into_iter()
            .flatten()
            .flat_map(|p| p.iter().copied())
            .collect();
        if bytes.is_empty() {
            continue;
        }
        let mut hex = String::with_capacity(bytes.len() * 2);
        let mut i = 0;
        while i < bytes.len() {
            let v = bytes
                .get(i..i + 4)
                .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]));
            let hit = v.and_then(|v| ids.iter().rev().find(|(id, _)| *id == v));
            let extra = v.filter(|v| {
                hit.is_none() && *v >= 0x4000_0000 && EXTRAS.with(|e| e.borrow().1.contains(v))
            });
            // A text window (`0x96 id`) or list window (`0x97 type id`) id: the oracle's
            // is an object id, ours a counter, so both trace the window's number.
            let text = v.filter(|v| {
                (1..=text_ids).contains(v)
                    && (i >= 1 && bytes[i - 1] == 0x96 || i >= 2 && bytes[i - 2] == 0x97)
            });
            if let Some(n) = text {
                hex.push_str(&format!("<t{n}>"));
                i += 4;
            } else if let Some((_, label)) = hit {
                hex.push('<');
                hex.push_str(label);
                hex.push('>');
                i += 4;
            } else if let Some(v) = extra {
                hex.push_str(&format!("<@@{v}@@>"));
                i += 4;
            } else {
                hex.push_str(&format!("{:02x}", bytes[i]));
                i += 1;
            }
        }
        raw.borrow_mut().push(Raw::Wire(beat, a.label.clone(), hex));
    }
    out
}

fn emit_states(
    world: &GameWorld,
    actors: &mut [Actor],
    beat: i64,
    raw: &RefCell<Vec<Raw>>,
    minfo: bool,
) {
    for i in 0..actors.len() {
        let body = state_body(world, actors, actors[i].cid);
        if body != actors[i].last_state {
            actors[i].last_state.clone_from(&body);
            raw.borrow_mut()
                .push(Raw::State(beat, actors[i].label.clone(), body));
        }
        if !minfo {
            continue;
        }
        if let Some(info) = actors[i].cid.and_then(|c| monster_info(world, c))
            && info != actors[i].last_info
        {
            actors[i].last_info.clone_from(&info);
            raw.borrow_mut()
                .push(Raw::MonsterInfo(beat, actors[i].label.clone(), info));
        }
    }
}

/// `minfo` body, as the oracle's `MonsterInfoLine`: body objects by slot as
/// `[slot,type,count]`, the objects of body containers in container order, the level
/// skill's experience, the fist skill `[level,experience]` and the learning points.
fn monster_info(world: &GameWorld, cid: CreatureId) -> Option<String> {
    let m = world.creatures.monster(cid)?;
    let entry = |iid: ItemId| -> Option<(u16, u32)> {
        let item = world.items.get(iid)?;
        let stackable = world
            .items_db
            .items
            .get(&item.item_type)
            .is_some_and(tfs_rust_content::otb::ItemType::stackable);
        let count = if stackable { u32::from(item.count) } else { 1 };
        Some((item.item_type.get(), count))
    };
    let mut eq = Vec::new();
    let mut bag = Vec::new();
    for slot in 1u8..=10 {
        let Some(iid) = m.inventory.equipment[usize::from(slot - 1)] else {
            continue;
        };
        let Some((t, n)) = entry(iid) else {
            continue;
        };
        eq.push(format!("[{slot},{t},{n}]"));
        if let Some(cont) = world.container_registry.get(iid) {
            for &child in &cont.items {
                if let Some((t, n)) = entry(child) {
                    bag.push(format!("[{t},{n}]"));
                }
            }
        }
    }
    Some(format!(
        "\"eq\":[{}],\"bag\":[{}],\"lx\":{},\"fist\":[{},{}],\"lp\":{}",
        eq.join(","),
        bag.join(","),
        m.skill_level_exp,
        m.melee_skill,
        m.fist_exp,
        m.base.learning_points,
    ))
}

/// The bytes of a `send` packet (the oracle's `send` builds the same ones).
fn send_bytes(tokens: &[SendTok], world: &GameWorld, actors: &[Actor]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let push_str = |out: &mut Vec<u8>, text: &str| {
        out.extend_from_slice(&(text.len() as u16).to_le_bytes());
        out.extend_from_slice(text.as_bytes());
    };
    for tok in tokens {
        match tok {
            SendTok::U8(v) => out.push(*v),
            SendTok::U16(v) => out.extend_from_slice(&v.to_le_bytes()),
            SendTok::U32(v) => out.extend_from_slice(&v.to_le_bytes()),
            SendTok::Str(t) => push_str(&mut out, t),
            SendTok::Name(label) => push_str(&mut out, &format!("Parity {label}")),
            SendTok::Id(label) => {
                let actor = actors
                    .iter()
                    .find(|a| a.label == *label && a.cid.is_some())
                    .ok_or_else(|| anyhow!("target `{label}` was not created"))?;
                // A client still knows the number of a creature that died or left.
                let id = actor
                    .cid
                    .map(|cid| wire_id(world, cid))
                    .filter(|&id| id != 0)
                    .unwrap_or(actor.wire);
                out.extend_from_slice(&id.to_le_bytes());
            }
            SendTok::Pos(dx, dy, dz) => {
                let p = offset_z(*dx, *dy, *dz);
                out.extend_from_slice(&p.x.to_le_bytes());
                out.extend_from_slice(&p.y.to_le_bytes());
                out.push(p.z);
            }
            SendTok::Inv(slot) => {
                out.extend_from_slice(&0xFFFFu16.to_le_bytes());
                out.extend_from_slice(&slot.to_le_bytes());
                out.push(0);
            }
            SendTok::Cont(window, slot) => {
                out.extend_from_slice(&0xFFFFu16.to_le_bytes());
                out.extend_from_slice(&(0x40u16 | u16::from(*window)).to_le_bytes());
                out.push(*slot);
            }
            // Window ids count up from 1 (`script_env.next_window_text_id`).
            SendTok::Text(n) => out.extend_from_slice(&n.to_le_bytes()),
        }
    }
    Ok(out)
}

fn packet_for(action: &Action, world: &GameWorld, actors: &[Actor]) -> Result<GamePacket> {
    let target_wire = |label: &str| -> Result<u32> {
        // The id at spawn: a client can still name a creature that is gone.
        actors
            .iter()
            .find(|a| a.label == label && a.cid.is_some())
            .map(|a| a.wire)
            .ok_or_else(|| anyhow!("target `{label}` was not created"))
    };
    Ok(match action {
        Action::Go(d) => GamePacket::Move(dir_to_direction(*d)),
        Action::Turn(d) => GamePacket::Turn(dir_to_direction(*d)),
        // The 772 parser hands `AutoWalk` the steps last-first (`game_parse.rs` `parse_auto_walk`).
        Action::Path(steps) => GamePacket::AutoWalk {
            path: steps.iter().rev().map(|d| dir_to_direction(*d)).collect(),
        },
        Action::PathRaw(_) | Action::Send(_) => {
            unreachable!("raw bytes are parsed in the beat loop")
        }
        Action::Stop => GamePacket::StopAutoWalk,
        Action::Cancel => GamePacket::CancelAttackAndFollow,
        Action::Logout => GamePacket::Logout,
        Action::Attack(t) => GamePacket::Attack {
            creature_id: target_wire(t)?,
            sequence: 0,
        },
        Action::Follow(t) => GamePacket::Follow {
            creature_id: target_wire(t)?,
            sequence: 0,
        },
        Action::Tactics {
            fight,
            chase,
            secure,
        } => GamePacket::FightModes {
            raw_fight_mode: *fight,
            raw_chase_mode: *chase,
            raw_secure_mode: *secure,
            raw_pvp_mode: 0,
        },
        Action::Move {
            item,
            from,
            to,
            to_dz,
            count,
            stack,
        } => {
            let from_pos = offset(from.0, from.1);
            GamePacket::Throw(ThrowPayload {
                from_pos,
                sprite_id: *item,
                // Type 99 is a creature; the oracle always sends stack position 1.
                from_stack_pos: match stack {
                    Some(s) => *s,
                    None if *item == 99 => 1,
                    None => stack_pos_of(world, from_pos, *item)?,
                },
                to_pos: offset_z(to.0, to.1, *to_dz),
                count: *count,
            })
        }
        Action::Take {
            item,
            from,
            slot,
            count,
        } => {
            let from_pos = offset(from.0, from.1);
            GamePacket::Throw(ThrowPayload {
                from_pos,
                sprite_id: *item,
                from_stack_pos: stack_pos_of(world, from_pos, *item)?,
                to_pos: Position::new(0xFFFF, u16::from(*slot), 0),
                count: *count,
            })
        }
        Action::Drop { item, slot, to } => GamePacket::Throw(ThrowPayload {
            from_pos: Position::new(0xFFFF, slot.y, slot.z),
            sprite_id: *item,
            from_stack_pos: slot.z,
            to_pos: offset(to.0, to.1),
            count: 1,
        }),
        Action::Shift { item, from, to } => GamePacket::Throw(ThrowPayload {
            from_pos: Position::new(0xFFFF, u16::from(*from), 0),
            sprite_id: *item,
            from_stack_pos: 0,
            to_pos: Position::new(0xFFFF, u16::from(*to), 0),
            count: 1,
        }),
        Action::MoveInto { item, from, window } => {
            let from_pos = offset(from.0, from.1);
            GamePacket::Throw(ThrowPayload {
                from_pos,
                sprite_id: *item,
                from_stack_pos: stack_pos_of(world, from_pos, *item)?,
                to_pos: Position::new(0xFFFF, 0x40 + u16::from(*window), 0),
                count: 1,
            })
        }
        Action::Use { item, at } => {
            let pos = offset(at.0, at.1);
            GamePacket::UseItem(UseItemPayload {
                pos,
                sprite_id: *item,
                // The oracle always sends RNum 1 (`GetObject` finds the object by type), so
                // an object that is no longer there still goes out as a packet.
                stack_pos: stack_pos_of(world, pos, *item).unwrap_or(1),
                index: 0,
            })
        }
        Action::Look { at, stack, .. } => GamePacket::LookAt {
            pos: offset(at.0, at.1),
            stack_pos: *stack,
        },
        // Inventory objects go as the special coordinate (0xFFFF, slot, 0) with RNum 0,
        // as the 7.72 client sends them (`GetObject`, info.cc:398).
        Action::UseWith {
            item,
            slot,
            target,
            at,
        } => {
            let to_pos = offset(at.0, at.1);
            GamePacket::UseItemEx(UseItemExPayload {
                from_pos: Position::new(0xFFFF, slot.y, slot.z),
                from_sprite_id: *item,
                from_stack_pos: slot.z,
                to_pos,
                to_sprite_id: *target,
                // A target that is gone (dug, fished) still goes out, as the oracle's
                // does, with its RNum 1.
                to_stack_pos: if *target == 99 {
                    1
                } else {
                    stack_pos_of(world, to_pos, *target).unwrap_or(1)
                },
            })
        }
        Action::UseWithMap {
            item,
            from,
            target,
            at,
        } => {
            let from_pos = offset(from.0, from.1);
            let to_pos = offset(at.0, at.1);
            GamePacket::UseItemEx(UseItemExPayload {
                from_pos,
                from_sprite_id: *item,
                from_stack_pos: stack_pos_of(world, from_pos, *item).unwrap_or(1),
                to_pos,
                to_sprite_id: *target,
                to_stack_pos: if *target == 99 {
                    1
                } else {
                    stack_pos_of(world, to_pos, *target).unwrap_or(1)
                },
            })
        }
        Action::UseOn { item, slot, target } => GamePacket::UseWithCreature {
            from_pos: Position::new(0xFFFF, slot.y, slot.z),
            sprite_id: *item,
            from_stack_pos: slot.z,
            creature_id: target_wire(target)?,
        },
        Action::Trade { item, at, partner } => {
            let pos = offset(at.0, at.1);
            GamePacket::RequestTrade {
                pos,
                sprite_id: *item,
                stack_pos: stack_pos_of(world, pos, *item).unwrap_or(1),
                player_id: target_wire(partner)?,
            }
        }
        Action::AcceptTrade => GamePacket::AcceptTrade,
        Action::Say(text) => GamePacket::Say(SayPayload {
            speak_class: 1,
            channel_id: 0,
            receiver: String::new(),
            text: text.clone(),
        }),
        Action::PlaceItem { .. }
        | Action::ClearTile { .. }
        | Action::Refresh
        | Action::Raid { .. }
        | Action::Lua(_) => {
            bail!("map edit is not a packet")
        }
        _ => bail!("`{action:?}` is built by the client encoder"),
    })
}

/// Commands that came with the simulations: they go through the client encoder on
/// every version.
fn sim_only(action: &Action) -> bool {
    matches!(
        action,
        Action::UseCarried { .. }
            | Action::Talk { .. }
            | Action::OpenChannel(_)
            | Action::CloseChannel(_)
            | Action::RequestChannels
            | Action::CloseNpcChannel
            | Action::Buy { .. }
            | Action::Sell { .. }
            | Action::LookShop { .. }
            | Action::CloseShop
            | Action::Party(_)
            | Action::Report { .. }
            | Action::Violation { .. }
            | Action::BugReport(_)
            | Action::Rotate { .. }
            | Action::Outfit { .. }
            | Action::QuestLog
            | Action::QuestLine(_)
            | Action::VipAdd(_)
            | Action::VipRemove(_)
            | Action::CloseTrade
    )
}

/// Lay the scenario's monster homes as one spawn zone each (radius 1, centred on the first
/// member), the oracle's `ParityAddMonsterhome`. Returns each member's slot and home centre.
fn install_homes(
    world: &mut GameWorld,
    scenario: &Scenario,
) -> Result<std::collections::HashMap<String, (usize, Position)>> {
    use tfs_rust_content::spawns::{SpawnEntry, SpawnZone};
    let mut zones = Vec::new();
    let mut members = std::collections::HashMap::new();
    let mut maxes = Vec::new();
    let mut slot = 0usize;
    for home in &scenario.homes {
        let mut entries = Vec::new();
        let mut center = None;
        for a in &scenario.actors {
            let ActorKind::Monster {
                race,
                home: Some(h),
            } = &a.kind
            else {
                continue;
            };
            if *h != home.label {
                continue;
            }
            let pos = offset_z(a.dx, a.dy, a.dz);
            let center = *center.get_or_insert(pos);
            // Every place of a home is its centre, as in the spawn files; the first members
            // are put on their own squares.
            entries.push(SpawnEntry::Monster {
                name: race.replace('_', " "),
                position: center,
                spawntime_ms: i32::try_from(home.regen_seconds * 1000)?,
                direction: None,
            });
            members.insert(a.label.clone(), (slot, center));
            slot += 1;
        }
        let Some(center) = center else {
            bail!("home `{}` has no monsters", home.label);
        };
        maxes.push((slot - 1, home.max));
        zones.push(SpawnZone {
            center,
            radius: 1,
            entries,
        });
    }
    for a in &scenario.actors {
        if let ActorKind::Monster { home: Some(h), .. } = &a.kind
            && !scenario.homes.iter().any(|home| home.label == *h)
        {
            bail!("unknown home `{h}`");
        }
    }
    if zones.is_empty() {
        return Ok(members);
    }
    world.spawns = tfs_rust_core::spawn::SpawnManager::from_zones(zones);
    world.spawns.started = true;
    for (last_slot, max) in maxes {
        if let Some(hi) = world.spawns.slot(last_slot).and_then(|s| s.home_index)
            && let Some(home) = world.spawns.homes.get_mut(hi)
        {
            home.max_monsters = max;
        }
    }
    Ok(members)
}

/// Run `scenario` and return the JSONL trace. `expect` lines are not checked; see
/// [`run_sim`].
pub fn run(content: &Content, scenario: &Scenario) -> Result<String> {
    run_inner(content, scenario, false).map(|(trace, _)| trace)
}

/// Run `scenario`, check its `expect` lines after their beats, and return the JSONL
/// trace with the report.
pub fn run_sim(content: &Content, scenario: &Scenario) -> Result<(String, crate::sim::SimReport)> {
    let (trace, outcomes) = run_inner(content, scenario, true)?;
    Ok((
        trace,
        crate::sim::SimReport {
            scenario: scenario.name.clone(),
            outcomes,
        },
    ))
}

fn run_inner(
    content: &Content,
    scenario: &Scenario,
    check: bool,
) -> Result<(String, Vec<crate::sim::Outcome>)> {
    ARENA_CENTER.with(|c| c.set(scenario.origin.unwrap_or(DEFAULT_ARENA_CENTER)));
    let _rt = runtime().enter();
    EXTRAS.with(|e| *e.borrow_mut() = (HashMap::new(), BTreeSet::new()));
    let mut world = build_world(content, scenario)?;
    let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
    let t0 = world.server_ms();

    let raw: Rc<RefCell<Vec<Raw>>> = Rc::new(RefCell::new(Vec::new()));
    let beat = Rc::new(Cell::new(0i64));
    {
        let raw = raw.clone();
        let beat = beat.clone();
        parity_trace::install(Box::new(move |ev| {
            raw.borrow_mut().push(Raw::Event(beat.get(), ev));
        }));
    }
    let map_ids = scenario.origin.map(|_| content.map_ids());
    let mut checker = check.then(|| checks::Checker::new(&scenario.expects, scenario.version));
    let result = drive(
        &mut world,
        scenario,
        map_ids,
        &content.mechanics_dir,
        &raw,
        &beat,
        beat_ms,
        checker.as_mut(),
    );
    parity_trace::clear();
    let actors = result?;
    let outcomes = checker.map_or_default(|c| c.outcomes);

    let mut out = format!(
        "{{\"b\":0,\"k\":\"meta\",\"side\":\"rust\",\"scenario\":\"{}\",\"seed\":{},\"beat_ms\":{}}}\n",
        scenario.name, scenario.seed, beat_ms
    );
    for r in raw.borrow().iter() {
        let line = match r {
            Raw::Event(b, ParityEvent::HeapInsert { key, creature }) => format!(
                "{{\"b\":{b},\"k\":\"ins\",\"t\":{},\"c\":\"{}\"}}",
                key.wrapping_sub(t0) as i64,
                label_of(&actors, *creature)
            ),
            Raw::Event(b, ParityEvent::HeapPop { key, creature, ran }) => format!(
                "{{\"b\":{b},\"k\":\"pop\",\"t\":{},\"c\":\"{}\",\"ran\":{ran}}}",
                key.wrapping_sub(t0) as i64,
                label_of(&actors, *creature)
            ),
            Raw::Event(b, ParityEvent::Rng { value }) => {
                format!("{{\"b\":{b},\"k\":\"rng\",\"v\":{value}}}")
            }
            Raw::State(b, label, body) => {
                format!("{{\"b\":{b},\"k\":\"st\",\"c\":\"{label}\",{body}}}")
            }
            Raw::Tile(b, (x, y), items) => {
                format!("{{\"b\":{b},\"k\":\"tile\",\"x\":{x},\"y\":{y},\"items\":[{items}]}}")
            }
            Raw::Wire(b, label, hex) => {
                format!("{{\"b\":{b},\"k\":\"wire\",\"c\":\"{label}\",\"hex\":\"{hex}\"}}")
            }
            Raw::MonsterInfo(b, label, body) => {
                format!("{{\"b\":{b},\"k\":\"mi\",\"c\":\"{label}\",{body}}}")
            }
        };
        out.push_str(&line);
        out.push('\n');
    }
    Ok((resolve_extras(&out), outcomes))
}

/// Give every arena item (on `only`, else anywhere) that also lies on the same field of
/// the real map that item's action and unique ids and teleport destination.
fn copy_map_ids(
    world: &mut GameWorld,
    map_ids: &HashMap<Position, Vec<tfs_rust_core::map::MapItemIds>>,
    only: Option<Position>,
) {
    let fields: Vec<Position> = match only {
        Some(p) => map_ids.contains_key(&p).then_some(p).into_iter().collect(),
        None => map_ids.keys().copied().collect(),
    };
    let fields: Vec<Position> = fields
        .into_iter()
        .filter(|p| world.map.get_tile(*p).is_some())
        .collect();
    for pos in fields {
        let Some(tile) = world.map.get_tile(pos) else {
            continue;
        };
        let body = tile.body();
        let here: Vec<ItemId> = body
            .ground_item
            .into_iter()
            .chain(body.top_items().iter().copied())
            .chain(body.down_items().iter().copied())
            .collect();
        for ids in &map_ids[&pos] {
            let (type_id, aid, uid) = (ids.item_type, ids.action_id, ids.unique_id);
            // The same type, else one of the same name: a lever or switch may lie in its
            // other state on the map.
            let name = |t: u16| {
                world
                    .items_db
                    .items
                    .get(&ItemTypeId(t))
                    .map(|it| it.name.clone())
            };
            let free = |iid: &ItemId| {
                world
                    .items
                    .get(*iid)
                    .is_some_and(|i| i.action_id() == 0 && i.unique_id() == 0)
            };
            let found = here
                .iter()
                .copied()
                .filter(free)
                .find(|&iid| world.items.get(iid).is_some_and(|i| i.item_type == type_id))
                .or_else(|| {
                    let want = name(type_id.get()).filter(|n| !n.is_empty())?;
                    here.iter().copied().filter(free).find(|&iid| {
                        world
                            .items
                            .get(iid)
                            .is_some_and(|i| name(i.item_type.get()).as_ref() == Some(&want))
                    })
                });
            if let Some(item) = found.and_then(|iid| world.items.get_mut(iid)) {
                if aid != 0 {
                    item.set_action_id(aid);
                }
                if uid != 0 {
                    item.set_unique_id(uid);
                }
                if let Some(dest) = ids.tele_dest {
                    item.set_tele_dest(dest);
                    if let Some(tile) = world.map.get_tile_mut(pos) {
                        tile.body_mut().flags |= tfs_rust_core::tile::flags::TELEPORT;
                    }
                }
            }
        }
    }
}

/// The map editor's teleport destination on the teleport lying on `at`.
/// The `guild` line of `label` as the database row: guild ids number the scenario's
/// guild names in order of first mention, rank ids the rank names.
fn guild_row(scenario: &Scenario, label: &str) -> Option<tfs_rust_db::player::GuildMembershipRow> {
    let line = scenario.guilds.iter().find(|g| g.label == label)?;
    let mut names: Vec<&str> = Vec::new();
    for g in &scenario.guilds {
        if !names.contains(&g.guild.as_str()) {
            names.push(&g.guild);
        }
    }
    let guild_id = names.iter().position(|n| *n == line.guild).unwrap_or(0) as i32 + 1;
    Some(tfs_rust_db::player::GuildMembershipRow {
        guild_id,
        rank_id: 1,
        nick: line.title.clone(),
        guild_name: line.guild.clone(),
        rank_name: line.rank.clone(),
        rank_level: 1,
    })
}

/// The first object of `item_type` on the field at `at` (ground, top, then bottom items).
fn find_map_object(world: &GameWorld, at: Position, item_type: u16) -> Option<ItemId> {
    let body = world.map.get_tile(at)?.body();
    body.ground_item
        .into_iter()
        .chain(body.top_items().iter().copied())
        .chain(body.down_items().iter().copied())
        .find(|&iid| {
            world
                .items
                .get(iid)
                .is_some_and(|i| i.item_type.get() == item_type)
        })
}

fn set_tele_dest(world: &mut GameWorld, at: Position, dest: Position) -> Result<()> {
    let tile = world.map.get_tile(at).context("teledest: no field")?;
    let body = tile.body();
    let tele = body
        .ground_item
        .into_iter()
        .chain(body.top_items().iter().copied())
        .chain(body.down_items().iter().copied())
        .find(|&iid| {
            world.items.get(iid).is_some_and(|i| {
                world
                    .items_db
                    .items
                    .get(&i.item_type)
                    .is_some_and(tfs_rust_content::otb::ItemType::is_teleport)
            })
        })
        .context("teledest: no teleport on the field")?;
    if let Some(item) = world.items.get_mut(tele) {
        item.set_tele_dest(dest);
    }
    if let Some(tile) = world.map.get_tile_mut(at) {
        tile.body_mut().flags |= tfs_rust_core::tile::flags::TELEPORT;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn drive(
    world: &mut GameWorld,
    scenario: &Scenario,
    map_ids: Option<&HashMap<Position, Vec<tfs_rust_core::map::MapItemIds>>>,
    data_dir: &Path,
    raw: &RefCell<Vec<Raw>>,
    beat: &Cell<i64>,
    beat_ms: u64,
    mut checker: Option<&mut checks::Checker<'_>>,
) -> Result<Vec<Actor>> {
    let mut encoder = client::ClientEncoder::new(scenario.version);
    // The oracle lays these with the arena, before srand() and the logins.
    for (item, dx, dy, value) in &scenario.items {
        run_world_edit(
            world,
            &Action::PlaceItem {
                item: *item,
                at: (*dx, *dy),
                value: *value,
            },
        )?;
        // The map's ids go on each item as it is laid, so a script bound to one sees the
        // objects laid on it after (as the map loads them already in place).
        if let Some(map_ids) = map_ids {
            copy_map_ids(world, map_ids, Some(offset(*dx, *dy)));
        }
    }
    for &(item, dx, dy, dz, value) in &scenario.items_z {
        let p = offset_z(dx, dy, dz);
        ensure_tile(world, p);
        world
            .lua_script_game_create_item(ItemTypeId(item), value, Some((p.x, p.y, p.z)))
            .map_err(|e| anyhow!("place {item}: {e}"))?
            .with_context(|| format!("place {item} at {dx},{dy},{dz} failed"))?;
    }
    lay_contents_and_refresh(world, scenario)?;
    if let Some(map_ids) = map_ids {
        copy_map_ids(world, map_ids, None);
    }
    for &(dx, dy, x, y, z) in &scenario.tele_dests {
        set_tele_dest(world, offset(dx, dy), Position::new(x, y, z))?;
    }
    for &(dx, dy, nr) in &scenario.depot_ids {
        let at = offset(dx, dy);
        let tile = world.map.get_tile(at).context("depotid: no field")?;
        let body = tile.body();
        let locker = body
            .top_items()
            .iter()
            .chain(body.down_items().iter())
            .copied()
            .find(|&iid| {
                world
                    .items
                    .get(iid)
                    .is_some_and(|i| world.items_db.is_depot(i.item_type))
            })
            .context("depotid: no locker on the field")?;
        if let Some(item) = world.items.get_mut(locker) {
            item.set_depot_id(nr);
        }
    }
    for (dx, dy, item_type, text) in &scenario.item_texts {
        let target = find_map_object(world, offset(*dx, *dy), *item_type)
            .context("text: no such object on the field")?;
        if let Some(item) = world.items.get_mut(target) {
            item.set_text(text.clone());
        }
    }
    for (dx, dy, item_type, name, value) in &scenario.item_attrs {
        let at = offset(*dx, *dy);
        let tile = world.map.get_tile(at).context("attr: no field")?;
        let body = tile.body();
        let target = body
            .ground_item
            .into_iter()
            .chain(body.top_items().iter().copied())
            .chain(body.down_items().iter().copied())
            .find(|&iid| {
                world
                    .items
                    .get(iid)
                    .is_some_and(|i| i.item_type == ItemTypeId(*item_type))
            })
            .context("attr: no such object on the field")?;
        if let Some(item) = world.items.get_mut(target) {
            item.attributes
                .get_or_insert_with(|| {
                    Box::new(tfs_rust_core::item::attributes::ItemAttributes::new())
                })
                .set_custom_attribute(
                    name.as_str(),
                    tfs_rust_core::item::attributes::CustomAttrValue::Integer(*value),
                );
        }
    }
    let mut watches: Vec<((i32, i32), Option<String>)> =
        scenario.watches.iter().map(|w| (*w, None)).collect();
    install_house(world, scenario);
    for (id, name, dx, dy) in &scenario.towns {
        world.map.towns.insert(
            *id,
            tfs_rust_content::otbm::TownData {
                id: *id,
                name: name.clone(),
                temple_position: offset(*dx, *dy),
            },
        );
    }
    let home_slots = install_homes(world, scenario)?;
    world.seed_parity_rng(scenario.seed);
    parity_trace::pin_real_clock(world, scenario.clock_minutes);
    if let Some(world_type) = scenario.world {
        world.settings.pvp.world_type = world_type;
    }
    let mut actors: Vec<Actor> = Vec::new();
    let mut next_guid = 1u32;
    for a in &scenario.actors {
        let pos = offset_z(a.dx, a.dy, a.dz);
        let (cid, conn) = match &a.kind {
            ActorKind::Player => {
                let guid = next_guid;
                next_guid += 1;
                let mut record = first_login_record(guid, &format!("Parity {}", a.label), pos);
                if let Some((_, group)) = scenario.groups.iter().find(|(l, _)| *l == a.label) {
                    record.group_id = *group;
                }
                apply_skills(&mut record, scenario, &a.label, &world.vocations);
                record.murder_timestamps = murder_csv(scenario, &a.label);
                if let Some((_, sex)) = scenario.sexes.iter().find(|(l, _)| *l == a.label) {
                    record.sex = *sex;
                }
                if let Some((_, gold)) = scenario.balances.iter().find(|(l, _)| *l == a.label) {
                    record.balance = *gold;
                }
                let loaded = LoadedPlayerData {
                    player: record,
                    // `premium`: an end date no run reaches.
                    premium_ends_at: if scenario.premium.contains(&a.label) {
                        u32::MAX
                    } else {
                        0
                    },
                    account_type: scenario
                        .accounts
                        .iter()
                        .find(|(l, _)| *l == a.label)
                        .map_or(1, |(_, t)| *t),
                    spells: learned_spells(world, scenario, &a.label)?,
                    storage: scenario
                        .quests
                        .iter()
                        .filter(|(label, _, _)| *label == a.label)
                        .map(|&(_, nr, value)| (nr, value))
                        .collect(),
                    vip_list: Vec::new(),
                    guild: guild_row(scenario, &a.label),
                    items: PlayerItemPayload {
                        inventory: gear_rows(world, scenario, &a.label),
                        ..PlayerItemPayload::default()
                    },
                };
                let cid =
                    tfs_rust_core::login::apply_loaded_player(world, loaded, 0, 0, 0x0100_007f)
                        .map_err(|e| anyhow!("login of {}: {e}", a.label))?
                        .creature_id();
                let conn = ConnId(guid);
                parity_trace::complete_login(world, conn, cid);
                (cid, Some(conn))
            }
            ActorKind::Monster { race, .. } => {
                // 772 `new TMonster(Race, x, y, z, Home, 0)`, as `/m` creates one: the
                // `Game.createMonster` path, forced onto the tile. A home member then joins
                // its spawn slot, as `ActMonsters += 1` does in the oracle.
                let id = world
                    .lua_script_create_monster(
                        &race.replace('_', " "),
                        pos.x,
                        pos.y,
                        pos.z,
                        false,
                        true,
                        0,
                    )
                    .map_err(|e| anyhow!("spawn of {} ({race}): {e}", a.label))?
                    .with_context(|| format!("spawn of {} ({race}) failed", a.label))?;
                let cid = CreatureId::from(slotmap::KeyData::from_ffi(id));
                if let Some(&(slot, center)) = home_slots.get(&a.label) {
                    tfs_rust_core::parity_trace::bind_home_member(world, cid, slot, center, 1);
                }
                // `radius`: `Monster->Radius` after `new TMonster`, measured from the
                // creation tile (`startx/starty`).
                if let Some((_, r)) = scenario.radii.iter().find(|(l, _)| *l == a.label)
                    && let Some(m) = world.creatures.monster_mut(cid)
                {
                    m.radius = *r;
                    m.start_position = m.base.position;
                }
                (cid, None)
            }
            ActorKind::Npc { file } => {
                // 772 `new TNPC(FileName)` (`crnonpl.cc:1566`): placed on its home tile,
                // then `ToDoYield`. The import names the script after the `.npc` file.
                let name = npc_name_for(data_dir, file, scenario.version)?;
                let id = world
                    .lua_script_create_npc(&name, pos.x, pos.y, pos.z, true)
                    .map_err(|e| anyhow!("spawn of {} ({file}): {e}", a.label))?
                    .with_context(|| format!("spawn of {} ({file}) failed", a.label))?;
                (CreatureId::from(slotmap::KeyData::from_ffi(id)), None)
            }
        };
        actors.push(Actor {
            label: a.label.clone(),
            cid: Some(cid),
            conn,
            wire: wire_id(world, cid),
            last_state: String::new(),
            last_info: String::new(),
        });
    }
    let out = emit_wire(world, scenario, &actors, 0, raw);
    emit_tiles(world, &mut watches, 0, raw);
    emit_states(world, &mut actors, 0, raw, scenario.minfo);
    if let Some(c) = checker.as_deref_mut() {
        c.after_beat(0, world, &actors, &out);
    }

    let mut saved: HashMap<String, tfs_rust_db::player::PlayerSaveData> = HashMap::new();
    // No database: keep the saves (a dead player's, for `relog`) instead of writing them.
    world.save_capture = Some(Vec::new());
    let mut logging_out: std::collections::HashSet<String> = std::collections::HashSet::new();
    for b in 1..=scenario.beats {
        beat.set(i64::from(b));
        if let Some(c) = checker.as_deref_mut() {
            c.before_beat(b, world, &actors);
        }
        // A beat's commands wait for the game thread together: one `ReceiveData` pass,
        // in connection-slot order. Players took slots in login order, as in the oracle.
        for cmd in scenario
            .commands
            .iter()
            .filter(|c| c.beat == b && c.label == WORLD)
        {
            if let Action::Lua(code) = &cmd.action {
                run_lua_line(world, &actors, b, code)?;
                continue;
            }
            run_world_edit(world, &cmd.action)?;
            // 7.72 rules go by position, so an object laid mid-run on a field the real
            // map scripts gets that field's ids too.
            if let (Some(map_ids), Action::PlaceItem { at, .. }) = (map_ids, &cmd.action) {
                copy_map_ids(world, map_ids, Some(offset(at.0, at.1)));
            }
        }
        relog_players(world, scenario, b, &mut actors, &mut saved)?;
        let mut batch = Vec::new();
        for cmd in scenario
            .commands
            .iter()
            .filter(|c| c.beat == b && c.label != WORLD && c.action != Action::Relog)
        {
            let Some(actor) = actors.iter().find(|a| a.label == cmd.label) else {
                bail!("unknown player {}", cmd.label);
            };
            // `relog` later: keep what this logout saves, refreshed each beat until the
            // player has left the map.
            if cmd.action == Action::Logout
                && scenario
                    .commands
                    .iter()
                    .any(|c| c.label == cmd.label && c.action == Action::Relog)
            {
                logging_out.insert(cmd.label.clone());
                snapshot_saves(world, &actors, &mut logging_out, &mut saved)?;
            }
            let conn = actor
                .conn
                .ok_or_else(|| anyhow!("{} is not a player", cmd.label))?;
            let packet = match &cmd.action {
                // Raw bytes go through the live 772 parser; a packet it refuses is dropped,
                // as the connection reader drops it.
                Action::PathRaw(bytes) => {
                    let mut payload = vec![0x64, bytes.len() as u8];
                    payload.extend_from_slice(bytes);
                    let mut msg = tfs_rust_net::NetworkMessage::from_bytes(&payload);
                    match tfs_rust_net::game_parse::parse_game_packet(&mut msg, scenario.version) {
                        Ok((_, packet)) => packet,
                        Err(_) => continue,
                    }
                }
                Action::Send(tokens) => {
                    let payload = send_bytes(tokens, world, &actors)?;
                    let mut msg = tfs_rust_net::NetworkMessage::from_bytes(&payload);
                    match tfs_rust_net::game_parse::parse_game_packet(&mut msg, scenario.version) {
                        Ok((_, packet)) => packet,
                        Err(_) => continue,
                    }
                }
                // 7.72 keeps its direct packets (the parity traces); other versions send
                // what their client sends, through their parser.
                a if scenario.version == ProtocolVersion::V772 && !sim_only(a) => {
                    packet_for(a, world, &actors)?
                }
                a => encoder
                    .packet(a, world, &actors)
                    .with_context(|| format!("beat {b}, {}", cmd.label))?,
            };
            batch.push(GameCommand::Game {
                conn_id: conn,
                packet,
            });
        }
        let slot_of = |c: ConnId| {
            actors
                .iter()
                .filter(|a| a.conn.is_some())
                .position(|a| a.conn == Some(c))
                .map(|i| i as u32)
        };
        tfs_rust_core::receive_order::order_receive_batch(&mut batch, slot_of);
        for cmd in batch {
            if let GameCommand::Game { conn_id, packet } = cmd {
                tfs_rust_core::game_loop::parity_dispatch_packet(world, conn_id, packet);
            }
        }
        // Before this beat's advance (which may remove them), save the leaving players.
        snapshot_saves(world, &actors, &mut logging_out, &mut saved)?;
        // No database in the lab: a bank transfer to a name nobody online has finds no one.
        world.answer_bank_lookups_without_database();
        world.advance_beat(scenario.delay_for(b, beat_ms));
        keep_death_saves(world, &actors, &mut saved);
        let out = emit_wire(world, scenario, &actors, i64::from(b), raw);
        emit_tiles(world, &mut watches, i64::from(b), raw);
        emit_states(world, &mut actors, i64::from(b), raw, scenario.minfo);
        if let Some(c) = checker.as_deref_mut() {
            c.after_beat(b, world, &actors, &out);
        }
    }
    Ok(actors)
}

/// The save of every player in `logging_out` still on the map (`build_player_save_data`,
/// as the logout writes it); a player who has left keeps their last one.
fn snapshot_saves(
    world: &GameWorld,
    actors: &[Actor],
    logging_out: &mut std::collections::HashSet<String>,
    saved: &mut HashMap<String, tfs_rust_db::player::PlayerSaveData>,
) -> Result<()> {
    let mut gone = Vec::new();
    for label in logging_out.iter() {
        let cid = actors
            .iter()
            .find(|a| &a.label == label)
            .and_then(|a| a.cid)
            .filter(|&cid| world.creatures.player(cid).is_some());
        match cid {
            Some(cid) => {
                let save = world
                    .build_player_save_data(cid)
                    .map_err(|e| anyhow!("save of {label}: {e}"))?;
                saved.insert(label.clone(), save);
            }
            None => gone.push(label.clone()),
        }
    }
    for label in gone {
        logging_out.remove(&label);
    }
    Ok(())
}

/// The saves a death wrote this beat (`finalize_creature_death`: experience and skills
/// lost, blessings spent, temple position, respawn hit points and mana, what the corpse
/// did not take), kept for the dead player's `relog`.
fn keep_death_saves(
    world: &mut GameWorld,
    actors: &[Actor],
    saved: &mut HashMap<String, tfs_rust_db::player::PlayerSaveData>,
) {
    let Some(capture) = world.save_capture.as_mut() else {
        return;
    };
    for (reason, data) in capture.drain(..) {
        if reason != "death" {
            continue;
        }
        if let Some(a) = actors
            .iter()
            .find(|a| data.player.name == format!("Parity {}", a.label))
        {
            saved.insert(a.label.clone(), data);
        }
    }
}

/// `relog` commands of beat `b`: each player logs in again from what their last `logout`
/// saved, on a new connection, before the beat's packets (as a login joins the game loop).
fn relog_players(
    world: &mut GameWorld,
    scenario: &Scenario,
    b: u32,
    actors: &mut [Actor],
    saved: &mut HashMap<String, tfs_rust_db::player::PlayerSaveData>,
) -> Result<()> {
    for cmd in scenario
        .commands
        .iter()
        .filter(|c| c.beat == b && c.action == Action::Relog)
    {
        let actor = actors
            .iter_mut()
            .find(|a| a.label == cmd.label)
            .ok_or_else(|| anyhow!("unknown player {}", cmd.label))?;
        if actor
            .cid
            .is_some_and(|cid| world.creatures.get(cid).is_some())
        {
            bail!("beat {b}: relog of {}, who is still logged in", cmd.label);
        }
        let save = saved
            .remove(&cmd.label)
            .ok_or_else(|| anyhow!("beat {b}: relog of {} without a logout or death", cmd.label))?;
        let loaded = LoadedPlayerData {
            player: save.player,
            premium_ends_at: if scenario.premium.contains(&cmd.label) {
                u32::MAX
            } else {
                0
            },
            account_type: scenario
                .accounts
                .iter()
                .find(|(l, _)| *l == cmd.label)
                .map_or(1, |(_, t)| *t),
            spells: save.spells,
            storage: save.storage,
            vip_list: Vec::new(),
            guild: guild_row(scenario, &cmd.label),
            items: save.items,
        };
        let cid = tfs_rust_core::login::apply_loaded_player(world, loaded, 0, 0, 0x0100_007f)
            .map_err(|e| anyhow!("relog of {}: {e}", cmd.label))?
            .creature_id();
        let conn = ConnId(actor.conn.map_or(0, |c| c.0) + 1000);
        parity_trace::complete_login(world, conn, cid);
        actor.cid = Some(cid);
        actor.conn = Some(conn);
        actor.wire = wire_id(world, cid);
    }
    Ok(())
}

/// `murder` lines: the player's saved murder timestamps, each that many seconds before now
/// (the oracle writes `time(NULL) - secs` into `MurderTimestamps`).
fn murder_csv(scenario: &Scenario, label: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    scenario
        .murders
        .iter()
        .filter(|(l, _)| l == label)
        .map(|(_, ago)| (now - ago).to_string())
        .collect::<Vec<_>>()
        .join(",")
}
