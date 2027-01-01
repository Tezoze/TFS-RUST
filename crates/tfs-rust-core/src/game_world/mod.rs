//! Central simulation state: entities, map, managers, DB handle.
//!
//! - `Game` / `Map` ownership — `game.cpp`.
//!   Tick: [`crate::game_world::tick`]. Lifecycle: [`crate::game_world::lifecycle`].
//!   Spectators: [`crate::game_world::spectators`]. Items: [`crate::game_world::item_cylinder`], [`crate::game_world::item_move`].
pub(crate) mod chat;
#[cfg(test)]
mod covered_tile_tests;
#[cfg(test)]
mod double_push_tests;
pub(crate) mod inventory;
pub(crate) mod item_cylinder;
pub(crate) mod item_move;
pub(crate) mod lifecycle;
pub(crate) mod lua_tools;
pub(crate) mod outfit;
pub(crate) mod player_rotate;
pub(crate) mod player_throw;
pub(crate) mod save;
pub(crate) mod script;
pub(crate) mod spectators;
pub(crate) mod tick;

// C++ reference: `Game` / `Map` ownership in `game.cpp`.

pub use crate::game_world::spectators::{creature_can_see, monster_can_see, protocol_can_see};

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use slotmap::SlotMap;
use tfs_rust_content::groups::GroupDatabase;
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::monsters::MonsterDatabase;
use tfs_rust_content::npcs::NpcDatabase;
use tfs_rust_content::vocations::VocationRegistry;

use tfs_rust_common::GamePacket;
use tfs_rust_common::Position;
use tfs_rust_db::DbPool;
use tfs_rust_net::Codec;

use crate::chat::ChatRegistry;
use crate::config::ConfigManager;
use crate::container::ContainerRegistry;
use crate::creature::CreatureKind;
use crate::decay::DecayManager;
use crate::event_dispatcher::EventDispatcher;
use crate::guild::GuildRegistry;
use crate::house::HouseManager;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::map::Map;
use crate::party::Party;
use crate::protocol_hooks::{NullProtocolHooks, SharedProtocolHooks};
use crate::spawn::SpawnManager;
use crate::stability::StabilityManager;
use crate::wildcard::WildcardTree;
use tfs_rust_common::PlayerGuid;

pub(crate) use crate::event_dispatcher::TileMoveEventItem;

/// Queued `MoveEvents` StepOut/StepIn until after move packets.
///
/// C++ `Map::moveCreature` sends `sendCreatureMove` **then** `postRemoveNotification` /
/// StepOut (`map.cpp` ~309–327). Firing StepOut earlier lets `closing_doors.lua`
/// `item:transform` emit `0x6B` while the client still has the creature on that tile
/// — stock 772 asserts / debugs.
#[derive(Clone)]
pub(crate) struct PendingCreatureStepEvent {
    pub cid: CreatureId,
    pub from: Position,
    pub to: Position,
    pub step_out_items: Vec<TileMoveEventItem>,
    pub step_in_items: Vec<TileMoveEventItem>,
    /// Run magic-field collisions on `to` first (set on the step's last segment).
    pub land_fields: bool,
    /// `NotifyAllCreatures(OBJECT_MOVED)` for NPCs, which 7.72 runs last in `Move`.
    pub npc_stimulus: bool,
}

/// One queued payload. Viewers that receive the same bytes share this allocation.
pub type OutgoingPacket = Arc<[u8]>;

pub struct GameWorld {
    pub creatures: crate::creature::store::CreatureStore,
    pub items: SlotMap<ItemId, Item>,
    pub map: Map,
    /// `persistMapItems` overlay path. `None` skips load and save.
    pub live_map_path: Option<std::path::PathBuf>,
    /// Shared so a script call can hold the dispatcher while the world is lent to Lua
    /// (`lua/lend.rs`). Game-thread-only.
    pub events: Rc<dyn EventDispatcher>,
    /// Game-thread-only: holds an `mlua::Lua` (`!Send`), so `Rc` not `Arc`.
    pub config: Rc<ConfigManager>,
    pub db: DbPool,
    /// Pool for the ordered player and house saves (`player_save_queue`). Its own few
    /// connections, so logins and Lua queries on `db` cannot delay a save.
    pub save_db: DbPool,
    /// GAME THREAD ONLY — insert/remove from IO threads must not be added without review.
    pub player_by_name: HashMap<String, CreatureId>,
    /// GAME THREAD ONLY — paired with `player_by_name`.
    pub player_by_guid: rustc_hash::FxHashMap<PlayerGuid, CreatureId>,
    /// GAME THREAD ONLY — monster/NPC wire id → `CreatureId` (`GetCreature` hash).
    pub(crate) creature_by_wire: rustc_hash::FxHashMap<u32, CreatureId>,
    /// TFS `GAME_STATE_*` — Closed blocks new logins; Shutdown ends the loop after save.
    pub game_state: crate::game_state::GameState,
    /// Wall-clock unix seconds when this world was constructed (`getWorldUpTime`).
    pub started_at_unix: i64,
    /// Persisted `server_config.players_record` (TFS `Game::playersRecord`).
    pub players_record: u32,
    pub(crate) server_save: crate::persistence::server_save::ServerSaveController,
    pub guilds: GuildRegistry,
    pub parties: HashMap<u32, Party>,
    pub next_party_id: u32,
    pub trades: crate::trade::TradeRegistry,
    pub kill_stats: crate::persistence::kill_statistics::KillStatistics,
    /// TFS `Chat` (`chat.h:105`) — static + private channel registry. Game-thread only.
    /// CH-1: skeleton only (SAY does not touch channels); CH-4 seeds static channels
    /// from `data/scripts/chatchannels/*.lua` and adds membership/lookup methods.
    pub chat: ChatRegistry,
    /// 772 gamemaster-request queue (`TPlayer::Request` / `RequestProcessingGamemaster`).
    pub(crate) rule_requests: crate::rule_request_772::RuleRequests,
    /// `800src/waitlist.cpp` — premium and normal queues when `maxPlayers` is set.
    pub(crate) waiting_list: crate::waiting_list::WaitingList,
    /// C++ `Player::muteCountMap` — flood protection escalation (player guid → mute count).
    /// Game-thread only; static in C++ (`player.cpp:112`), per-world here for test isolation.
    pub mute_count_map: HashMap<u32, u32>,
    pub decay: DecayManager,
    pub spawns: SpawnManager,
    pub houses: HouseManager,
    pub wildcards: WildcardTree,
    pub stability: StabilityManager,
    /// Extended opcode + async Lua result hooks (Phase 8: Lua `PacketHandler`).
    pub protocol_hooks: SharedProtocolHooks,
    /// Wire encoder for `clientVersion` (GAME THREAD ONLY — Phase A1 codec seam).
    pub codec: Codec,
    /// Era-tuned mechanics knobs + Tier-2 Lua formula hooks (GAME THREAD ONLY — Track B §12.11/§12.13).
    pub mechanics: crate::formulas::Mechanics,
    /// Depot switch floor `from → to` maps from `data/defs/tiles.lua`.
    pub stepping_tiles: crate::stepping_tiles::SteppingTileMaps,
    /// Native AID move handlers (3000–3123) compiled at boot from movement scripts.
    pub aid_move_handlers: crate::aid_move_events::NativeAidMoveRegistry,
    /// Native spell/rune combat for pure `combat:execute` scripts.
    pub native_spell_combats: crate::native_spell_combat::NativeSpellCombatRegistry,
    /// Door/key sprite sets from `data/defs/doors.lua`.
    pub door_ids: crate::doors::DoorIdTables,
    /// State of the 7.8-8.60 PvP rules (loot owners, attack delay, walk-through bumps).
    pub(crate) pvp_state: crate::pvp_rules::PvpState,
    /// Tool / rope / scarab id tables from `data/defs/tools.lua`.
    pub tool_ids: crate::tool_use::ToolIdTables,
    /// StepOut/StepIn deferred until after move packets — see [`PendingCreatureStepEvent`].
    pub(crate) pending_creature_step_events: Vec<PendingCreatureStepEvent>,
    /// Mover whose deferred StepIn/Out is running — skip nested spectator `0x6D`
    /// (`doRelocate` / `teleportTo`); the walk still broadcasts walk-origin → live.
    pub(crate) flushing_step_creature: Option<CreatureId>,
    /// OTB + `items.xml` — server item id → client id for map / `addItem` (`src/items.cpp`).
    pub items_db: Arc<ItemDatabase>,
    /// `data/monster/` — spawn instantiation (`monsters.cpp`).
    pub monsters_db: Arc<MonsterDatabase>,
    /// `data/npc/scripts/` — NPC type definitions (`NpcType` Lua / NPC-1).
    pub npcs_db: Arc<NpcDatabase>,
    /// `data/XML/groups.xml` — player GM flags (`src/groups.cpp`).
    pub groups: Arc<GroupDatabase>,
    /// `data/XML/outfits.xml` — change-outfit window / canWear (`src/outfit.cpp`).
    pub outfits_db: Arc<tfs_rust_content::outfits::OutfitDatabase>,
    /// `data/XML/quests.xml` — 7.9+ questlog toast (`800src/quests.cpp`).
    pub quests: tfs_rust_content::quests::QuestCatalog,
    /// `XML/mounts.xml` of the version; empty before 10.98 (`player/mounts.rs`).
    pub mounts_db: Arc<tfs_rust_content::mounts::MountDatabase>,
    /// Open "Browse Field" windows (`container/browse_field.rs`).
    pub(crate) browse_windows: Vec<crate::container::browse_field::BrowseWindow>,
    /// `spell_cooldowns.ron` of the version; empty before 10.98 (`spell/cooldowns_1098.rs`).
    pub spell_cooldowns: Arc<tfs_rust_content::spell_cooldowns::SpellCooldowns>,
    /// Dialogs of scripts still open (`modal_windows.rs`).
    pub(crate) modal_windows: Vec<crate::modal_windows::OpenWindow>,
    /// The Market of 10.98 (`market/mod.rs`).
    pub(crate) market: crate::market::Market,
    /// The Store of 10.98 (`store/mod.rs`).
    pub(crate) store: crate::store::Store,
    /// Round on which this player already got the questlog toast (`Player::lastQuestlogUpdate`).
    pub(crate) questlog_toasted_round: HashMap<CreatureId, u32>,
    pub vocations: Arc<VocationRegistry>,
    /// PC-2b: spell definitions loaded from `data/scripts/spells/**/*.lua` via the
    /// TFS Lua `Spell(SPELL_INSTANT|SPELL_RUNE)` API. Used by `player_say_spell`
    /// for spellword dispatch (`Say` → `onCastSpell`).
    pub spells: Arc<tfs_rust_content::spells::SpellRegistry>,
    /// PC-2b: weapon definitions loaded from `data/scripts/weapons/*.lua` via the
    /// TFS Lua `Weapon(WEAPON_*)` API. Used by PC-3 (wand/distance strikes).
    pub weapons: Arc<tfs_rust_content::weapons::WeaponRegistry>,
    /// C++ `ProtocolGame::sendCreatureSay` static `statementId` (`src/protocolgame.cpp` ~2432).
    pub next_statement_id: u32,
    /// C++ `Monster::monsterAutoID` — auto-incrementing wire id for monsters/npcs
    /// (`monster.h:43-46`, `monster.cpp:18`). Starts at `0x40000000`, never reused.
    /// Prevents wire-id collisions when SlotMap slots are recycled.
    pub next_monster_wire_id: u32,
    /// 772 global action scheduler (`crmain.cc` `MoveCreatures`).
    pub(crate) todo_queue: crate::todo_queue::ToDoQueue,
    /// 7.4 pushes whose sender walked on (`kept_push_740`). Always empty from 7.5.
    pub(crate) kept_pushes: Vec<crate::kept_push_740::KeptPush>,
    /// Items that have just landed on a 7.4 rope spot, and when (`rope_spot_740`).
    pub(crate) rope_spot_landings: Vec<(ItemId, u64)>,
    /// TFS `Game::ReleaseCreature` → `ToReleaseCreatures` (`src/game.cpp` ~4766–4768), drained in [`Self::cleanup`].
    pub(crate) creatures_pending_release: Vec<CreatureId>,
    /// TFS `Game::ReleaseItem` → `ToReleaseItems` (`src/game.cpp` ~4771–4773).
    pub(crate) items_pending_release: Vec<ItemId>,
    /// Open bags / loaded `player_items` containers — `container.h` / `player.cpp`.
    pub container_registry: ContainerRegistry,
    /// Reverse link spawn slot ↔ creature for respawn scheduling.
    pub(crate) spawn_slot_by_creature: HashMap<CreatureId, usize>,
    /// 772 `AdvanceGame` staggered ~1000 ms subsystem counters (772 loop only).
    pub(crate) subsystem_counters: crate::subsystem_counters::SubsystemCounters,
    /// Nesting depth for [`crate::monster::events::GameWorld::monster_notify_creature_enter_viewport`]
    /// (login fan-out). Suppresses synchronous chase acquire on idle-wake while > 0.
    pub(crate) monster_viewport_notify_depth: u32,
    /// Monsters that stay `Sleeping` until first `DamageStimulus`. Empty in production.
    /// Set via [`Self::preserve_monster_sleep_until_damage`] (appear path), not a `Monster` field.
    pub(crate) sleep_until_damage: HashSet<CreatureId>,
    /// Per-world glibc `rand()` stream — sole production RNG for combat / AI / spawn.
    pub(crate) parity_rng: crate::sim_glibc_rand::GlibcRngState,
    /// `RefreshCylinders` raster (`operate.cc:2964`) — one ORIGMAP 32×32 XY per minute.
    pub(crate) refresh_cylinder_state: crate::sector_refresh::RefreshCylinderState,
    /// Speech statements and GM listeners — `operate.cc` `ProcessCommunicationControl`.
    pub(crate) communication_log: crate::communication_log::CommunicationLog,
    /// RoundNr AttackWaveQueue — `crmain.cc` ProcessMonsterRaids.
    pub(crate) raids: crate::raid_waves::RaidScheduler,
    /// Last broadcast ambiente brightness — `AdvanceGame` `OldAmbiente` (`main.cc:323`).
    /// Uses `i16` so `0xFF` (255) does not collide with the `-1` sentinel.
    pub(crate) last_ambiente_brightness: i16,
    /// Manual `setWorldLight(level, color)` override when `defaultWorldLight` is false.
    /// TFS `Game::setWorldLightInfo` (`gameserver/src/luascript.cpp:3132-3145`).
    pub(crate) world_light_override: Option<(u8, u8)>,
    /// Pinned game clock in game minutes (parity lab: noon); `None` follows the real clock.
    pub(crate) world_time_override: Option<i16>,
    /// Corpus recv-bandwidth lag (`communication.cc:141-229`) — not beat-stall.
    pub(crate) net_load: crate::net_load::NetLoad,
    /// What server lists are told; `None` when they are not answered.
    pub(crate) server_status: Option<Arc<tfs_rust_net::status::StatusService>>,
    /// `addEvent` / `stopEvent` scheduler — `None` in tests / when Lua is unavailable.
    /// Game-thread only (`Rc` → `!Send`); used by the game loop to `forget` fired timers.
    pub(crate) scheduler: Option<std::rc::Rc<crate::scheduler::Scheduler>>,
    /// OBS-1: aggregated window histograms / counters (Phase 0).
    pub(crate) obs: crate::obs::GameObs,
    /// Operator analytics queue; disabled unless `run_server` wires a writer.
    pub analytics: crate::analytics::Analytics,
    /// Ordered, acknowledged player saves and the relog gate (audit H1/H2).
    pub(crate) player_saves: crate::persistence::player_save_queue::PlayerSaveQueue,
    /// The simulator (no database): when `Some`, player saves are kept here with their
    /// reason (`"death"`, ...) instead of being written.
    pub save_capture: Option<Vec<(&'static str, tfs_rust_db::player::PlayerSaveData)>>,
    /// Exhaust and mute timers kept from logout to the next login (`player_relog_carry`).
    pub(crate) relog_carry: crate::player::relog_carry::RelogCarry,
    /// Reusable game-thread buffers (`world/scratch.rs`). Never hold game state between calls.
    pub(crate) scratch: crate::world::scratch::WorldScratch,
    /// Beat clock, `RoundNr` and lag flag (`world/clock.rs`).
    pub(crate) clock: crate::world::clock::WorldClock,
    /// `config.lua` values read once at startup (`world/settings.rs`).
    pub settings: crate::world::settings::WorldSettings,
    /// Mail waiting for a DB ack, a login or a lookup (`mail/state.rs`).
    pub(crate) mail: crate::mail::state::MailState,
    /// Bank transfers waiting for a name lookup, offline credits waiting for a write (`bank.rs`).
    pub(crate) bank: crate::bank::BankState,
    /// Per-connection state: login, wire caches, outgoing queues, logout and death (`sessions.rs`).
    pub sessions: crate::sessions::Sessions,
    /// Lua script environment: generated UIDs, global storage, text windows (`script_env.rs`).
    pub script_env: crate::script_env::ScriptEnv,
}

impl GameWorld {
    /// Logical millisecond clock for subsystem scheduling — always `server_ms` (the beat clock).
    /// Phase 6: the `beat_driven_loop` fork is collapsed; both eras run on the unified beat engine.
    pub(crate) fn now_ms(&self) -> u64 {
        self.clock.server_ms
    }

    /// Active decay/cron clock — `MechanicsProfile::decay_clock` (DEC-3).
    ///
    /// 772: `RoundNr` (`map.cc` `CronCheck`); 1098: movement `server_ms`.
    pub(crate) fn decay_clock_now(&self) -> u64 {
        match self.mechanics.profile.decay_clock {
            crate::formulas::DecayClockModel::ServerMilliseconds => self.clock.server_ms,
            crate::formulas::DecayClockModel::RoundNumber => u64::from(self.clock.round_nr),
        }
    }

    /// Schedule deadline in the active decay clock's units.
    pub(crate) fn decay_schedule_deadline(&self, duration_ms: i32) -> u64 {
        match self.mechanics.profile.decay_clock {
            crate::formulas::DecayClockModel::ServerMilliseconds => self
                .clock
                .server_ms
                .saturating_add(duration_ms.max(0) as u64),
            crate::formulas::DecayClockModel::RoundNumber => {
                let sec = duration_ms.max(0) as u64 / 1000;
                let sec = sec.max(1);
                u64::from(self.clock.round_nr).saturating_add(sec)
            }
        }
    }

    /// Convert remaining decay clock units to item `duration` milliseconds.
    pub(crate) fn decay_clock_remaining_to_item_ms(&self, remaining: u64) -> u64 {
        match self.mechanics.profile.decay_clock {
            crate::formulas::DecayClockModel::ServerMilliseconds => remaining,
            crate::formulas::DecayClockModel::RoundNumber => remaining.saturating_mul(1000),
        }
    }

    /// Live remaining decay duration in **item milliseconds** (look / save / UI).
    ///
    /// Uses [`Self::decay_clock_now`] — never pass `server_ms` into the heap on 772
    /// (`RoundNumber` deadlines are rounds, not wall-clock ms).
    pub(crate) fn item_decay_remaining_ms(&self, item_id: ItemId) -> Option<u64> {
        let rem = self.decay.remaining_ms(item_id, self.decay_clock_now())?;
        Some(self.decay_clock_remaining_to_item_ms(rem))
    }

    pub fn player_timed_action_ready(&self, cid: CreatureId) -> bool {
        let now_ms = self.now_ms();
        match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.timed_action_ready(now_ms),
            _ => true,
        }
    }

    /// Per-packet action gate — 772 `Earliest*Time` (Phase 4: both eras).
    /// C++ ref: `cract.cc:906–940` `CalculateDelay`; `crmain.cc:924` combat gates.
    pub fn player_packet_action_ready(&self, cid: CreatureId, packet: &GamePacket) -> bool {
        let now_ms = self.now_ms();
        let Some(p) = self.creatures.player(cid) else {
            return true;
        };
        // Phase 4: 1098 `nextAction` gate deleted — both eras use `Earliest*Time`.
        let base = &p.base;
        match packet {
            GamePacket::Attack { .. } => base.attack_ready_at(now_ms),
            // F8 S6 — `Throw`/`UseItem`/`UseItemEx`/`RotateItem` no longer reach this gate
            // (excluded from `game_packet_requires_timed_action`); their timing is owned by
            // the ToDo engine (`Wait{100}` + `CalculateDelay`). The `_` arm covers any
            // remaining gated opcode (e.g. future combat-adjacent packets).
            _ => base.attack_ready_at(now_ms),
        }
    }

    /// C++ `Use` two-object exhaustion — `cract.cc:765`.
    /// Not gated by `HasNoExhaustion` (772 Use path has no that right).
    pub(crate) fn player_apply_multiuse_exhaust(&mut self, cid: CreatureId) {
        // Phase 4: 1098 defer deleted — both eras apply multiuse exhaust.
        let now_ms = self.now_ms();
        if let Some(p) = self.creatures.player_mut(cid) {
            p.base
                .delay_multiuse_ms(now_ms, crate::walk_action::MULTIUSE_EXHAUST_MS);
        }
    }

    /// Apply `EarliestSpellTime` delay (`magic.cc:770–772` `CheckMana`).
    /// Skipped when the player has `HasNoExhaustion` / `NO_EXHAUSTION`.
    /// With 8.1 spell groups the shared clock is not used: casts set their group clock.
    pub(crate) fn player_apply_spell_exhaust_ms(&mut self, cid: CreatureId, delay_ms: u64) {
        if delay_ms == 0 || self.mechanics.profile.spell_groups {
            return;
        }
        if self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_HAS_NO_EXHAUSTION) {
            return;
        }
        let now_ms = self.now_ms();
        if let Some(p) = self.creatures.player_mut(cid) {
            p.base.delay_spell_ms(now_ms, delay_ms);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        map: Map,
        items: SlotMap<ItemId, Item>,
        events: Box<dyn EventDispatcher>,
        config: Rc<ConfigManager>,
        db: DbPool,
        spawns: SpawnManager,
        items_db: Arc<ItemDatabase>,
        monsters_db: Arc<MonsterDatabase>,
        npcs_db: Arc<NpcDatabase>,
        groups: Arc<GroupDatabase>,
        vocations: Arc<VocationRegistry>,
        codec: Codec,
        mechanics: crate::formulas::Mechanics,
    ) -> Self {
        // `ConfigManager` refuses a file with a wrong value, so there is no default to fall back
        // on: a mistake must never open PvP or move the daily save.
        let checked = "ConfigManager checked every value of config.lua";
        let settings =
            crate::world::settings::WorldSettings::from_config(config.as_ref()).expect(checked);
        let mut world = Self {
            creatures: crate::creature::store::CreatureStore::new(),
            items,
            map,
            live_map_path: None,
            events: Rc::from(events),
            config: config.clone(),
            save_db: db.clone(),
            db,
            player_by_name: HashMap::new(),
            player_by_guid: Default::default(),
            creature_by_wire: Default::default(),
            game_state: crate::game_state::GameState::Normal,
            started_at_unix: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64),
            players_record: 0,
            server_save: crate::persistence::server_save::ServerSaveController::from_world_config(
                config.as_ref(),
            )
            .expect(checked),
            guilds: GuildRegistry::default(),
            parties: HashMap::new(),
            next_party_id: 1,
            trades: crate::trade::TradeRegistry::default(),
            kill_stats: crate::persistence::kill_statistics::KillStatistics::default(),
            decay: DecayManager::default(),
            chat: ChatRegistry::new(),
            rule_requests: crate::rule_request_772::RuleRequests::default(),
            waiting_list: crate::waiting_list::WaitingList::default(),
            mute_count_map: HashMap::new(),
            spawns,
            houses: HouseManager::default(),
            wildcards: WildcardTree::default(),
            stability: StabilityManager::default(),
            protocol_hooks: Arc::new(NullProtocolHooks),
            codec,
            mechanics,
            stepping_tiles: crate::stepping_tiles::SteppingTileMaps::default(),
            aid_move_handlers: crate::aid_move_events::NativeAidMoveRegistry::default(),
            native_spell_combats: crate::native_spell_combat::NativeSpellCombatRegistry::default(),
            door_ids: crate::doors::DoorIdTables::default(),
            pvp_state: crate::pvp_rules::PvpState::default(),
            tool_ids: crate::tool_use::ToolIdTables::default(),
            pending_creature_step_events: Vec::new(),
            flushing_step_creature: None,
            items_db,
            monsters_db,
            npcs_db,
            groups,
            outfits_db: Arc::new(tfs_rust_content::outfits::OutfitDatabase::default()),
            mounts_db: Arc::default(),
            browse_windows: Vec::new(),
            spell_cooldowns: Arc::default(),
            modal_windows: Vec::new(),
            market: crate::market::Market::default(),
            store: crate::store::Store::default(),
            quests: tfs_rust_content::quests::QuestCatalog::default(),
            questlog_toasted_round: HashMap::new(),
            vocations,
            spells: Arc::new(tfs_rust_content::spells::SpellRegistry::default()),
            weapons: Arc::new(tfs_rust_content::weapons::WeaponRegistry::default()),
            next_statement_id: 0,
            next_monster_wire_id: 0x4000_0000,
            todo_queue: crate::todo_queue::ToDoQueue::default(),
            kept_pushes: Vec::new(),
            rope_spot_landings: Vec::new(),
            creatures_pending_release: Vec::new(),
            items_pending_release: Vec::new(),
            container_registry: ContainerRegistry::new(),
            spawn_slot_by_creature: HashMap::new(),
            subsystem_counters: crate::subsystem_counters::SubsystemCounters::default(),
            monster_viewport_notify_depth: 0,
            sleep_until_damage: HashSet::new(),
            parity_rng: crate::sim_glibc_rand::GlibcRngState::default(),
            refresh_cylinder_state: crate::sector_refresh::RefreshCylinderState::default(),
            communication_log: crate::communication_log::CommunicationLog::default(),
            raids: crate::raid_waves::RaidScheduler::default(),
            last_ambiente_brightness: -1,
            world_light_override: None,
            world_time_override: None,
            net_load: crate::net_load::NetLoad::default(),
            server_status: None,
            scheduler: None,
            obs: crate::obs::GameObs::new(),
            analytics: crate::analytics::Analytics::disabled(),
            script_env: crate::script_env::ScriptEnv::default(),
            sessions: crate::sessions::Sessions::default(),
            mail: crate::mail::state::MailState::default(),
            bank: crate::bank::BankState::default(),
            settings,
            clock: crate::world::clock::WorldClock::default(),
            scratch: crate::world::scratch::WorldScratch::default(),
            player_saves: Default::default(),
            save_capture: None,
            relog_carry: Default::default(),
        };
        world.register_loaded_map_containers();
        world.snapshot_in_place_refresh_tiles();
        world.start_map_decay();
        world
    }

    /// IDLE-3: bump spectator-seen generation; clear map on wrap to avoid stale hits.
    pub(crate) fn bump_spectator_gen(&mut self) -> u32 {
        self.scratch.spectator_gen = self.scratch.spectator_gen.wrapping_add(1);
        if self.scratch.spectator_gen == 0 {
            self.scratch.spectator_seen.clear();
            self.scratch.spectator_gen = 1;
        }
        self.scratch.spectator_gen
    }

    /// Put a taken scratch list back when it holds at least as much capacity as `slot`.
    ///
    /// A nested collect may already have restored a larger buffer. That one stays.
    pub(crate) fn restore_larger_scratch<T>(slot: &mut Vec<T>, mut taken: Vec<T>) {
        taken.clear();
        if taken.capacity() >= slot.capacity() {
            *slot = taken;
        }
    }

    /// IDLE-3: mark `id` seen for `spectator_gen`; returns `true` on first sight this generation.
    pub(crate) fn spectator_mark_new(&mut self, id: CreatureId, spectator_gen: u32) -> bool {
        let entry = self.scratch.spectator_seen.entry(id).or_insert(0);
        if *entry == spectator_gen {
            false
        } else {
            *entry = spectator_gen;
            true
        }
    }

    /// OBS-1: record game-lane commands processed in one loop turn.
    pub(crate) fn obs_record_commands(&mut self, count: usize) {
        self.obs.record_commands_processed(count);
    }

    /// OBS-1: emit summary if the aggregation window elapsed.
    pub(crate) fn obs_maybe_emit(&mut self) {
        let now = std::time::Instant::now();
        if self.obs.window_elapsed(now) {
            crate::analytics::record_window(self, now);
        }
        self.obs.maybe_emit(now);
    }

    /// Millisecond clock for chase JSONL — matches C++ `ServerMilliseconds` in `chase_path_debug.cc`.
    #[inline]
    pub fn chase_trace_tick(&self) -> u64 {
        self.server_ms()
    }

    /// Deterministic parity stream for unit tests, live production, and the headless harness.
    /// Callers (sim bin / test fixture) pass the seed; this method never reads `TFS_SIM_SEED`.
    pub fn seed_parity_rng(&mut self, seed: u32) {
        self.parity_rng = crate::sim_glibc_rand::GlibcRngState::seed(seed);
        tracing::trace!(target: "chase", event = "rng_resync", seed = u64::from(seed));
    }

    /// Inclusive random on the per-world glibc stream.
    pub(crate) fn parity_random(&self, min: i32, max: i32) -> i32 {
        self.parity_rng.random(min, max)
    }

    /// Modulo roll on the per-world glibc stream.
    pub(crate) fn parity_rand_mod(&self, modulus: u32) -> u32 {
        self.parity_rng.rand_mod(modulus)
    }

    /// Forward Fisher-Yates shuffle on the per-world glibc stream.
    pub(crate) fn parity_random_shuffle<T>(&self, buf: &mut [T]) {
        self.parity_rng.random_shuffle(buf);
    }

    /// Dance sidestep roll — `%5` on the unified glibc stream.
    pub(crate) fn dance_choice(&mut self) -> u32 {
        let value = self.parity_rand_mod(5);
        if tracing::enabled!(target: "chase", tracing::Level::TRACE) {
            tracing::trace!(
                target: "chase",
                event = "rng_trace",
                site = "dance",
                value,
                call_index = self.parity_rng.draw_count(),
            );
        }
        value
    }

    pub(crate) fn tile_ground_speed(&self, body: &crate::tile::TileBody) -> u32 {
        match body.ground {
            Some(gid) => self.items_db.ground_speed_for_item(gid),
            None => 150,
        }
    }
    pub fn set_protocol_hooks(&mut self, hooks: SharedProtocolHooks) {
        self.protocol_hooks = hooks;
    }
}
