//! Character login: DB load → `Player` → world + indices (or 772 TakeOver).
//!
//! - Domain: `Game::placeCreature`, `IOLoginData::loadPlayer`.
//! - Pack: `Player::onPlacedCreature` → `playerLogin`; `lastLoginSaved` stamped after
//!   `placeCreature` (`protocolgame.cpp`).
//! - 772 outcomes: `connections.cc:224-253` (existing body / reject / TakeOver),
//!   `TPlayer::TakeOver` — `crplayer.cc:721-775`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

use tfs_rust_common::ConnId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::{CombatType, Direction, SkullType};
use tfs_rust_common::error::{Result, TfsRustError};
use tfs_rust_db::player::{LoadedPlayerData, PlayerStore};

use crate::creature::CreatureKind;
use crate::creature::vocation::{VocationProfile, base_walk_speed};
use crate::creature::{
    CreatureBase, Outfit, Player, PlayerEconomy, PlayerInventory, PlayerPersistBaseline,
    PlayerSkills, PlayerSocial, take_outfits_from_storage,
};
use crate::formulas::StepSpeedModel;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::lua::scope::{after_player_online, fire_on_login};
use crate::player_flags::{PLAYER_FLAG_SET_MAX_SPEED, flags_for_group, has_player_flag};
use tfs_rust_common::PlayerGuid;
use tfs_rust_content::groups::GroupDatabase;
use tfs_rust_content::vocations::VocationRegistry;

fn direction_from_u8(d: u8) -> Direction {
    match d {
        0 => Direction::North,
        1 => Direction::East,
        2 => Direction::South,
        3 => Direction::West,
        _ => Direction::South,
    }
}

fn skull_from_i32(s: i32) -> SkullType {
    match s {
        1 => SkullType::Yellow,
        2 => SkullType::Green,
        3 => SkullType::White,
        4 => SkullType::Red,
        5 => SkullType::Black,
        6 => SkullType::Orange,
        _ => SkullType::None,
    }
}

/// Build runtime `Player` from SQL load result.
pub fn player_from_loaded(
    mut data: LoadedPlayerData,
    step_speed_model: StepSpeedModel,
    vocations: &VocationRegistry,
    groups: &GroupDatabase,
) -> Player {
    let mut storage = std::mem::take(&mut data.storage);
    let outfits = take_outfits_from_storage(&mut storage);
    let blessing_bits = crate::blessing::fold_quest_blessings(data.player.blessings, &storage);
    let persist = PlayerPersistBaseline {
        player_row: data.player.clone(),
        spells: std::mem::take(&mut data.spells),
        storage,
        depot: std::mem::take(&mut data.items.depot),
        inbox: std::mem::take(&mut data.items.inbox),
        last_depot_id: -1,
    };
    let p = &data.player;
    let pos = Position::new(
        p.posx.clamp(0, i32::from(u16::MAX)) as u16,
        p.posy.clamp(0, i32::from(u16::MAX)) as u16,
        p.posz.clamp(0, i32::from(u8::MAX)) as u8,
    );
    // C++ `IOLoginData::loadPlayer` uses raw DB values — no formula override.
    // `recalculate_vitals` is only used on level-up/down (`Player::add_experience` /
    // `remove_experience`); capacity there is centi-oz via `VocationProfile`.
    let max_hp = p.healthmax;
    let max_mana = p.manamax;
    // C++ `iologindata.cpp` ~275: `player->capacity = result->getNumber("cap") * 100;`
    // TFS stores capacity internally in 1/100 oz; the DB column is in oz.
    let cap = p.cap * 100;
    // Build the vocation hot-path snapshot from the registry. Falls back to the
    // "None" vocation profile when the id is absent (matches C++ race defaults).
    let vocation_profile = vocations
        .get(p.vocation)
        .map_or_else(VocationProfile::none_vocation, VocationProfile::from_def);
    let group_id = u16::try_from(p.group_id.max(0)).unwrap_or(1);
    let group_flags = flags_for_group(groups, group_id);
    let set_max_speed = has_player_flag(group_flags, PLAYER_FLAG_SET_MAX_SPEED);
    let walk_speed = base_walk_speed(step_speed_model, &vocation_profile, p.level, set_max_speed);
    let outfit = Outfit {
        look_type: p.looktype,
        look_head: p.lookhead,
        look_body: p.lookbody,
        look_legs: p.looklegs,
        look_feet: p.lookfeet,
        look_addons: p.lookaddons,
        look_type_ex: 0,
        look_mount: 0,
    };
    let base = CreatureBase {
        name: p.name.clone(),
        position: pos,
        direction: direction_from_u8(p.direction),
        health: p.health.min(max_hp).max(1),
        max_health: max_hp,
        outfit,
        speed: walk_speed,
        base_speed: walk_speed,
        var_speed: 0,
        skull: skull_from_i32(i32::from(p.skull)),
        drunkenness: 0,
        active_conditions: p
            .conditions
            .as_deref()
            .map_or_default(crate::condition_blob::deserialize_conditions),
        walk_queue: Default::default(),
        walk_destinations: Default::default(),
        last_step: None,
        last_step_cost: 1,
        last_step_ground_speed: 150,
        next_wakeup: None,
        last_step_server_ms: None,
        earliest_walk_server_ms: 0,
        earliest_spell_server_ms: 0,
        earliest_multiuse_server_ms: 0,
        cancel_next_walk: false,
        force_update_follow_path: false,
        walk_update_ticks: 0,
        is_updating_path: false,
        has_follow_path: false,
        movement_blocked: false,
        stairhop_blocked_until: None,
        follow_target: None,
        attack_target: None,
        attack_target_wire: 0,
        master: None,
        master_is_player: false,
        summoned_creatures: 0,
        damage_map: Default::default(),
        last_hit_by: None,
        last_damage_type: CombatType::Physical,
        poison_damage_origin: None,
        fire_damage_origin: None,
        energy_damage_origin: None,
        earliest_attack_ms: 0,
        latest_attack_round: 0,
        earliest_defend_ms: 0,
        last_defend_ms: 0,
        learning_points: 0,
        todo: Default::default(),
        chase_mode: Default::default(),
        last_auto_walk_armed_ms: u64::MAX,
        drop_loot: true,
        skill_loss: true,
        is_dead: false,
        logging_out: false,
        logout_allowed: false,
    };

    let account_id =
        u32::try_from(p.account_id).expect("players.account_id must fit u32 for runtime Player");
    let guid = u32::try_from(p.id).expect("players.id must fit u32 for runtime Player");

    // C++ `Player::sex` — `PLAYERSEX_FEMALE` (0) / `PLAYERSEX_MALE` (1) (`enums.h:379-380`).
    // DB column `players.sex` is `i32`; treat any non-1 value as female (matches C++ default).
    let sex = if p.sex == 1 {
        tfs_rust_common::PlayerSex::Male
    } else {
        tfs_rust_common::PlayerSex::Female
    };

    // The first stats packet goes out before `refresh_player_active_vocation_profile`, so the
    // soul points must already fit the vocation (7.4 has none).
    let soul = (p.soul as i32).min(vocation_profile.soul_max.max(0));

    Player {
        base,
        account_id,
        guid: PlayerGuid::new(guid),
        account_type: data.account_type,
        group_id,
        set_max_speed,
        sex,
        vocation_id: p.vocation,
        vocation_profile,
        level: p.level,
        experience: p.experience,
        mana: p.mana,
        max_mana,
        capacity: cap,
        inventory: PlayerInventory { capacity_slots: 10 },
        skills: PlayerSkills {
            fist: p.skill_fist as i32,
            club: p.skill_club as i32,
            sword: p.skill_sword as i32,
            axe: p.skill_axe as i32,
            dist: p.skill_dist as i32,
            shielding: p.skill_shielding as i32,
            fishing: p.skill_fishing as i32,
            maglevel: p.maglevel,
            fist_tries: p.skill_fist_tries,
            club_tries: p.skill_club_tries,
            sword_tries: p.skill_sword_tries,
            axe_tries: p.skill_axe_tries,
            dist_tries: p.skill_dist_tries,
            shielding_tries: p.skill_shielding_tries,
            fishing_tries: p.skill_fishing_tries,
            manaspent: p.manaspent,
        },
        economy: PlayerEconomy {
            balance: p.balance,
            soul,
        },
        social: PlayerSocial {
            party_id: None,
            guild_id: data
                .guild
                .as_ref()
                .and_then(|g| u32::try_from(g.guild_id).ok()),
            guild_name: data.guild.as_ref().map_or_default(|g| g.guild_name.clone()),
            guild_rank: data.guild.as_ref().map_or_default(|g| g.rank_name.clone()),
            guild_nick: data.guild.as_ref().map_or_default(|g| g.nick.clone()),
            guild_level: data
                .guild
                .as_ref()
                .map_or(0, |g| u8::try_from(g.rank_level).unwrap_or(1)),
            party_leaving_round: 0,
            former_party_id: None,
            party_leader: None,
            party_activity_round: 0,
        },
        town_id: p.town_id,
        premium_ends_at: data.premium_ends_at,
        stamina_minutes: p.stamina,
        stamina_rest_ms: 0,
        stamina_hunt_ms: 0,
        // C++ `iologindata.cpp` ~345: `offlineTrainingTime = result->getNumber("offlinetraining_time") * 1000;`
        // DB column is in seconds; TFS internal representation is milliseconds.
        offline_training_ms: u32::from(p.offlinetraining_time) * 1000,
        riding: Default::default(),
        spell_cooldown_end: HashMap::new(),
        spell_group_cooldown_end: HashMap::new(),
        operating_system: 0,
        otclient_v8: 0,
        ghost_mode: false,
        lastip: 0,
        equipment_slots: std::array::from_fn(|_| None),
        inventory_weight: 0,
        items_light: crate::creature::LightMix::default(),
        internal_light: crate::creature::LightInfo::default(),
        inventory_abilities: [false; 11],
        dact_skills: [0; 7],
        mdact_skills: [0; 7],
        last_combat_weapons: Default::default(),
        var_stats: [0; 4],
        condition_suppressions: 0,
        shop_owner: None,
        shop_items: Vec::new(),
        shop_messages: tfs_rust_content::npcs::NpcShopMessages::default(),
        shop_bag_item_id: 1988,
        shop_bag_price: 0,
        shop_told: None,
        vip_list: data.vip_list.clone(),
        outfits,
        health_hidden: false,
        last_activity: std::time::Instant::now(),
        last_command_round: 0,
        last_action_round: 0,
        // Food stays intact until `apply_named_bed_login_regen` — only a named bed
        // consumes it (`crplayer.cc:1404` `TPlayer::Regenerate`).
        food_remaining: p.food_remaining.max(0) as u32,
        item_regen_interval: 0,
        soul_cycle: p.soul_cycle,
        soul_count: p.soul_count,
        soul_max_count: p.soul_max_count,
        earliest_logout_round: 0,
        attacked_players: Vec::new(),
        former_attacked_players: Vec::new(),
        aggressor: false,
        former_aggressor: false,
        former_logout_round: 0,
        playerkiller_end: playerkiller_end_from_skulltime(p.skulltime),
        murder_timestamps: crate::player::combat::skulls::decode_murder_timestamps(
            &p.murder_timestamps,
        ),
        last_ping_sent: std::time::Instant::now(),
        last_pong_at: std::time::Instant::now(),
        next_action_until: None,
        walk_action: None,
        depot_chests: HashMap::new(),
        depot_lockers: HashMap::new(),
        inbox_root: None,
        store_inbox_root: None,
        last_depot_id: -1,
        persist: Some(persist),
        // Race-data fist fallback — `human.mon` Defend=5 / Attack=7 (`crcombat.cc:183`).
        fist_defense: 5,
        fist_attack: 7,
        attack_mode: Default::default(),
        // TCombat::TCombat starts with SECURE_MODE_ENABLED (`crcombat.cc:16`).
        secure_mode: true,
        earliest_protection_zone_round: 0,
        client_icons: 0,
        client_skills: None,
        talk_guard: Default::default(),
        blessings: blessing_bits,
        exact_lethal_blow: false,
        amulet_of_loss_saved: false,
        death_unjustified: Default::default(),
        registered_creature_events: Default::default(),
        skill_rate_carry: Default::default(),
    }
}

/// 772 `PlayerData::PlayerkillerEnd` from DB `skulltime` — `crplayer.cc:120-122`.
/// Expired timestamps clear to 0 at login.
fn playerkiller_end_from_skulltime(skulltime: i64) -> i64 {
    if skulltime <= 0 {
        return 0;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    if skulltime < now { 0 } else { skulltime }
}

/// 772 `TPlayer::Regenerate` numbers — `crplayer.cc:1404-1414`.
///
/// `Regen = min(FoodTime / 3, OfflineTime / 15)`. HP `+= Regen/4`, mana `+= Regen`,
/// food `-= Regen * 3`. Soul `+= OfflineTime / 900` when offline at least 900s (original
/// binary `cmp $0x383; jg`, i.e. `>= 900`; fusion32 tests `> 900`).
/// Caps are the caller's max HP, max mana, and max soul.
pub(crate) fn named_bed_offline_regen(
    food_remaining: u32,
    offline_secs: u64,
    health: i32,
    max_health: i32,
    mana: i32,
    max_mana: i32,
    soul: i32,
    soul_max: i32,
) -> (u32, i32, i32, i32) {
    let regen = (food_remaining / 3).min((offline_secs / 15) as u32);
    let mut food = food_remaining;
    let mut health = health;
    let mut mana = mana;
    let mut soul = soul;
    if regen > 0 {
        health = (health + (regen / 4) as i32).min(max_health);
        mana = (mana + regen as i32).min(max_mana);
        food = food.saturating_sub(regen.saturating_mul(3));
    }
    if offline_secs >= 900 {
        soul = (soul + (offline_secs / 900) as i32).min(soul_max.max(0));
    }
    (food, health, mana, soul)
}

/// Max concurrent `load_player_full` tasks (Tokio spawn + game-thread apply).
/// Overflow `PlayerLogin` waits with TCP held; only a full wait queue rejects.
pub const MAX_CONCURRENT_LOGIN_LOADS: usize = 8;

/// Ceiling on queued game-logins waiting for an in-flight slot. DoS backstop —
/// 1000-bot A/B fits; excess still `PlayerLoadFailed` (TVP has no cap-reject).
pub const MAX_QUEUED_LOGIN_LOADS: usize = 2048;

/// One game-port login waiting for an in-flight DB/apply slot.
#[derive(Debug)]
pub struct QueuedLoginLoad {
    pub conn_id: ConnId,
    pub name: String,
    pub operating_system: u16,
    pub otclient_v8: u16,
    pub peer_ip: u32,
}

/// In-flight login loads plus FIFO waiters. `len()` is the concurrent cap
/// (in-flight only); `contains` is in-flight or queued.
#[derive(Debug, Default)]
pub struct LoginIngest {
    in_flight: HashSet<ConnId>,
    wait: VecDeque<QueuedLoginLoad>,
}

impl LoginIngest {
    pub fn new() -> Self {
        Self::default()
    }

    /// In-flight DB/apply count — the concurrent cap.
    pub fn len(&self) -> usize {
        self.in_flight.len()
    }

    pub fn is_empty(&self) -> bool {
        self.in_flight.is_empty() && self.wait.is_empty()
    }

    pub fn wait_len(&self) -> usize {
        self.wait.len()
    }

    pub fn contains(&self, id: &ConnId) -> bool {
        self.in_flight.contains(id) || self.wait.iter().any(|q| q.conn_id == *id)
    }

    /// Track a newly spawned load. Returns whether `id` was not already in-flight.
    pub fn insert(&mut self, id: ConnId) -> bool {
        self.in_flight.insert(id)
    }

    /// Drop in-flight and/or wait entry for this connection.
    pub fn remove(&mut self, id: &ConnId) -> bool {
        let in_flight = self.in_flight.remove(id);
        let before = self.wait.len();
        self.wait.retain(|q| q.conn_id != *id);
        in_flight || self.wait.len() != before
    }

    /// FIFO wait. False when the wait ceiling is full (caller may reject).
    pub fn try_enqueue(&mut self, q: QueuedLoginLoad) -> bool {
        if self.wait.len() >= MAX_QUEUED_LOGIN_LOADS {
            return false;
        }
        self.wait.push_back(q);
        true
    }

    pub fn pop_wait(&mut self) -> Option<QueuedLoginLoad> {
        self.wait.pop_front()
    }
}

/// I/O-thread (or Tokio task) load — never call while holding the game loop.
pub async fn load_player_data(db: &tfs_rust_db::DbPool, name: &str) -> Result<LoadedPlayerData> {
    let store = PlayerStore::new(db);
    let Some(loaded) = store.load_player_full(name).await? else {
        return Err(TfsRustError::Database(format!(
            "character `{name}` not found"
        )));
    };
    Ok(loaded)
}

/// Result of applying a DB-loaded character on the game thread.
#[derive(Debug)]
pub enum ApplyPlayerOutcome {
    /// Fresh spawn — creature inserted and placed on the map.
    Spawned(CreatureId),
    /// 772 `TakeOver` — existing body kept. Caller must close `old_conn` TCP **without**
    /// `StartLogout` (772 zeroes `CharacterID` before connection `Logout`).
    TakenOver {
        cid: CreatureId,
        old_conn: Option<ConnId>,
    },
}

impl ApplyPlayerOutcome {
    pub fn creature_id(&self) -> CreatureId {
        match *self {
            Self::Spawned(cid) | Self::TakenOver { cid, .. } => cid,
        }
    }
}

/// Closed / Shutdown reject new spawns; TakeOver of an already-online body still works.
pub(crate) fn permits_new_login(state: crate::game_state::GameState) -> bool {
    state == crate::game_state::GameState::Normal
}

/// Game-thread apply of a completed DB load — spawn or TakeOver.
pub fn apply_loaded_player(
    world: &mut GameWorld,
    loaded: LoadedPlayerData,
    operating_system: u16,
    otclient_v8: u16,
    peer_ip: u32,
) -> Result<ApplyPlayerOutcome> {
    let name = loaded.player.name.clone();
    let inventory_rows = loaded.items.inventory.clone();
    let store_inbox_rows = loaded.items.store_inbox.clone();
    let depot_rows = loaded.items.depot.clone();
    let inbox_rows = loaded.items.inbox.clone();

    let key = loaded.player.name.clone();
    let guid = u32::try_from(loaded.player.id).map_err(|_| {
        TfsRustError::Database(format!("player id out of u32 range: {}", loaded.player.id))
    })?;

    if let Some((cid, old_conn)) = world.player_try_takeover_for_login(
        PlayerGuid::new(guid),
        &name,
        operating_system,
        otclient_v8,
    )? {
        if let Some(p) = world.creatures.player_mut(cid) {
            p.lastip = peer_ip;
            if let Some(persist) = p.persist.as_mut() {
                persist.player_row.lastip = peer_ip;
            }
        }
        // `lastlogin` stamp + `onLogin` run in `finalize_player_login` after the
        // login packet burst (`login.lua` welcome text).
        world
            .houses
            .name_to_guid
            .insert(name.to_ascii_lowercase(), guid);
        world
            .houses
            .set_owner_name_for_guid(PlayerGuid::new(guid), &name);
        world.deliver_pending_mail_live(cid, PlayerGuid::new(guid));
        return Ok(ApplyPlayerOutcome::TakenOver { cid, old_conn });
    }

    if !permits_new_login(world.game_state) {
        return Err(TfsRustError::Protocol(
            "The game is currently closed.".into(),
        ));
    }

    let pos = {
        let p = &loaded.player;
        Position::new(
            p.posx.clamp(0, i32::from(u16::MAX)) as u16,
            p.posy.clamp(0, i32::from(u16::MAX)) as u16,
            p.posz.clamp(0, i32::from(u8::MAX)) as u8,
        )
    };

    let mut player = player_from_loaded(
        loaded,
        world.mechanics.profile.step_speed,
        &world.vocations,
        &world.groups,
    );
    let lastlogout = player
        .persist
        .as_ref()
        .map_or(0, |b| b.player_row.lastlogout);
    player.stamina_minutes = crate::stamina::stamina_after_login(
        player.stamina_minutes,
        lastlogout,
        world.mechanics.profile.stamina_max_minutes,
        world.mechanics.profile.stamina_regen_seconds,
        &world.mechanics.profile.stamina_rules,
    );
    // 772 `TPlayer::TPlayer` calls `CheckOutfit` (`crplayer.cc:124`); later
    // clients have more outfits, so this stays a 7.72 rule.
    if world.codec.version().raw() == 772 {
        let (sex, account_type) = (player.sex, player.account_type);
        crate::player::outfit_check::check_outfit(&mut player.base.outfit, sex, account_type);
    }
    crate::condition_blob::rebase_loaded_buffs(
        &mut player.base.active_conditions,
        world.clock.server_ms,
    );
    // 772 `TPlayer::LoadData` restores the exhaust and mute timers (`crplayer.cc:504-510`).
    world.restore_relog_timers(PlayerGuid::new(guid), &mut player);
    player.operating_system = operating_system;
    player.otclient_v8 = otclient_v8;
    player.lastip = peer_ip;
    if let Some(persist) = player.persist.as_mut() {
        persist.player_row.lastip = peer_ip;
    }
    let cid = world.creatures.insert(CreatureKind::Player(player));

    world.hydrate_player_inventory_from_db(
        cid,
        &inventory_rows,
        &store_inbox_rows,
        &depot_rows,
        &inbox_rows,
    );

    // GAME THREAD ONLY
    world.player_by_name.insert(key.clone(), cid);
    world.player_by_guid.insert(PlayerGuid::new(guid), cid);
    world.restore_party_invites_of(cid, guid);

    // 772 `TCreature::SetOnMap` (`cract.cc:314-358`): saved pos, then hometown temple Create.
    let town_id = world.creatures.get(cid).map_or(0, |k| match k {
        CreatureKind::Player(p) => p.town_id,
        CreatureKind::Monster(_) | CreatureKind::Npc(_) => 0,
    });
    let Some(placed_pos) = world.place_player_on_login(cid, pos, town_id) else {
        // Temple map container missing / no BANK — disconnect, don't crash.
        // 772 `SetOnMap` `GetMapContainer == NONE`; TFS copy is "Temple position is wrong".
        world.creatures.remove(cid);
        world.player_by_name.remove(&key);
        world.player_by_guid.remove(&PlayerGuid::new(guid));
        return Err(TfsRustError::Database(format!(
            "could not place player `{name}` at login position {pos:?} or town {town_id} temple"
        )));
    };
    // 772 `TPlayer::TPlayer` calls `NotifyChangeInventory` (`crplayer.cc:204`), which runs
    // `Combat.CheckCombatValues()` (`cract.cc:1675`) on a fresh `TCombat` (`Fist = false`,
    // `crcombat.cc:25`). The weapon check always sees a change and calls `DelayAttack(2000)`
    // (`crcombat.cc:146`), so a fresh login cannot swing for 2 seconds. TakeOver keeps the
    // existing body and its combat state, so it is not delayed.
    let server_ms = world.clock.server_ms;
    if let Some(k) = world.creatures.get_mut(cid) {
        k.base_mut().delay_attack_ms(server_ms, 2000);
    }
    world.monster_notify_creature_enter_viewport(cid, placed_pos);
    world
        .houses
        .name_to_guid
        .insert(name.to_ascii_lowercase(), guid);
    world
        .houses
        .set_owner_name_for_guid(PlayerGuid::new(guid), &name);
    world.house_relocate_if_uninvited(cid);
    world.apply_named_bed_login_regen(cid);

    if let Some(bed) = world
        .houses
        .bed_sleepers
        .get(&tfs_rust_common::PlayerGuid::new(guid))
        .copied()
    {
        world.bed_wake_up(bed);
    }

    let guild_opt = world.creatures.get(cid).and_then(|k| match k {
        CreatureKind::Player(p) => p.social.guild_id,
        CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
    });
    if let Some(gid) = guild_opt {
        world.guilds.register_online(cid, gid);
    }

    // `onLogin` / stamp / online record run in `finalize_player_login` after
    // `register_conn_mapping` and the login packet burst (`login.lua`).
    Ok(ApplyPlayerOutcome::Spawned(cid))
}

/// After `register_conn_mapping` + `enqueue_initial_login_packets` — TFS
/// `sendAddCreature` / map / stats first, then `playerLogin` scripts, then
/// `lastLoginSaved = max(now, lastLoginSaved + 1)` (`protocolgame.cpp`).
pub(crate) fn finalize_player_login(world: &mut GameWorld, cid: CreatureId) {
    let session = world.creatures.get(cid).and_then(|k| match k {
        CreatureKind::Player(p) => Some((p.guid, p.base.name.clone())),
        CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
    });
    if let Some((_, name)) = session.as_ref() {
        world.console_player_session(name, true);
    }
    let guid = session.map(|(guid, _)| guid);
    world.refresh_player_active_vocation_profile(cid);
    if !fire_on_login(world, cid) {
        kick_refused_login(world, cid);
        return;
    }
    stamp_last_login_saved(world, cid);
    if let Some(guid) = guid {
        after_player_online(world, guid);
    }
    world.broadcast_vip_status(cid, true);
}

/// TFS `Player::onPlacedCreature`: an `onLogin` script returned false, so
/// `kickPlayer(true)` runs `playerLogout` (result ignored), saves, and removes the body
/// with the poff effect before the connection closes. The player never counts as online
/// (no `lastlogin` stamp, `players_online` row or VIP announcement).
fn kick_refused_login(world: &mut GameWorld, cid: CreatureId) {
    tracing::info!(?cid, "onLogin script refused the login");
    crate::lua::lend::with_script_world(world, |events| events.on_logout(cid));
    let script_id = GameWorld::creature_to_script_id(cid);
    if let Err(e) = world.lua_script_creature_remove(script_id) {
        tracing::warn!(?e, ?cid, "refused login: removing the player failed");
    }
}

/// TFS `protocolgame.cpp` after `placeCreature` / `connect`:
/// `player->lastLoginSaved = std::max<time_t>(time(nullptr), player->lastLoginSaved + 1);`
///
/// Must run **after** `onLogin` so `getLastLoginSaved() == 0` still means first login
/// (`firstlogin.lua` / `login.lua` outfit window). Save then writes `players.lastlogin`.
fn stamp_last_login_saved(world: &mut GameWorld, cid: CreatureId) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if let Some(p) = world.creatures.player_mut(cid)
        && let Some(persist) = p.persist.as_mut()
    {
        persist.player_row.lastlogin = now.max(persist.player_row.lastlogin.saturating_add(1));
    }
}

/// Load + apply in one call (tests / tools). Production game loop must not await this.
pub async fn login_player(
    world: &mut GameWorld,
    name: &str,
    operating_system: u16,
    otclient_v8: u16,
) -> Result<CreatureId> {
    let loaded = load_player_data(&world.db, name).await?;
    Ok(apply_loaded_player(world, loaded, operating_system, otclient_v8, 0)?.creature_id())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_state::GameState;
    use crate::test_support::{insert_player, minimal_world, test_player};
    use slotmap::Key;
    use tfs_rust_common::{Position, ScriptContext};

    #[test]
    fn permits_new_login_only_when_normal() {
        assert!(permits_new_login(GameState::Normal));
        assert!(!permits_new_login(GameState::Closed));
        assert!(!permits_new_login(GameState::Shutdown));
    }

    fn lastlogin(world: &GameWorld, cid: CreatureId) -> u64 {
        match world.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => {
                p.persist.as_ref().map_or(0, |b| b.player_row.lastlogin)
            }
            _ => 0,
        }
    }

    #[test]
    fn lastlogin_stays_zero_until_stamp_after_on_login() {
        let mut world = minimal_world();
        let cid = insert_player(&mut world, test_player("Newbie", Position::new(50, 50, 7)));
        assert_eq!(lastlogin(&world, cid), 0);
        assert_eq!(
            world.get_player_last_login_saved(cid.data().as_ffi()),
            Some(0),
            "firstlogin.lua / login.lua must still see 0 during onLogin"
        );
        stamp_last_login_saved(&mut world, cid);
        let stamped = lastlogin(&world, cid);
        assert!(stamped > 0, "stamp must write current unix seconds");
        assert_eq!(
            world.get_player_last_login_saved(cid.data().as_ffi()),
            Some(stamped as i64)
        );
        let save = world.build_player_save_data(cid).expect("save");
        assert_eq!(save.player.lastlogin, stamped);
    }

    #[test]
    fn lastlogin_stamp_is_strictly_increasing() {
        let mut world = minimal_world();
        let cid = insert_player(&mut world, test_player("Hero", Position::new(50, 50, 7)));
        stamp_last_login_saved(&mut world, cid);
        let first = lastlogin(&world, cid);
        stamp_last_login_saved(&mut world, cid);
        let second = lastlogin(&world, cid);
        assert!(second > first, "TFS max(now, lastLoginSaved + 1)");
    }

    fn queued(id: u32, name: &str) -> QueuedLoginLoad {
        QueuedLoginLoad {
            conn_id: ConnId(id),
            name: name.to_string(),
            operating_system: 0,
            otclient_v8: 0,
            peer_ip: 0,
        }
    }

    #[test]
    fn login_ingest_queues_when_cap_full() {
        let mut q = LoginIngest::new();
        for i in 0..MAX_CONCURRENT_LOGIN_LOADS {
            assert!(q.insert(ConnId(i as u32)));
        }
        assert_eq!(q.len(), MAX_CONCURRENT_LOGIN_LOADS);
        assert!(q.try_enqueue(queued(99, "Overflow")));
        assert_eq!(q.wait_len(), 1);
        assert!(q.contains(&ConnId(99)));
        assert!(q.remove(&ConnId(0)));
        assert_eq!(q.len(), MAX_CONCURRENT_LOGIN_LOADS - 1);
        let next = q.pop_wait().expect("waiter");
        assert_eq!(next.conn_id, ConnId(99));
        assert_eq!(q.wait_len(), 0);
    }

    #[test]
    fn login_ingest_queue_full_rejects() {
        let mut q = LoginIngest::new();
        for i in 0..MAX_QUEUED_LOGIN_LOADS {
            assert!(q.try_enqueue(queued(i as u32, "Wait")));
        }
        assert!(!q.try_enqueue(queued(u32::MAX, "Rejected")));
        assert_eq!(q.wait_len(), MAX_QUEUED_LOGIN_LOADS);
    }

    #[test]
    fn login_ingest_remove_drops_waiter() {
        let mut q = LoginIngest::new();
        assert!(q.try_enqueue(queued(7, "Queued")));
        assert!(q.remove(&ConnId(7)));
        assert!(q.pop_wait().is_none());
        assert!(!q.contains(&ConnId(7)));
    }

    /// Soul `+= OfflineTime / 900` from exactly 900 seconds offline (original binary
    /// `TPlayer::Regenerate`: `cmp $0x383; jg`).
    #[test]
    fn named_bed_soul_counts_exactly_900_seconds() {
        let (_, _, _, soul) = named_bed_offline_regen(0, 900, 100, 100, 50, 50, 10, 100);
        assert_eq!(soul, 11);
        let (_, _, _, soul) = named_bed_offline_regen(0, 899, 100, 100, 50, 50, 10, 100);
        assert_eq!(soul, 10);
    }
}
