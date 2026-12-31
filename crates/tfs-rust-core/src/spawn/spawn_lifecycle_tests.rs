use super::*;
use crate::spawn::SpawnManager;
use crate::test_world::support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
    insert_spectator_player, minimal_world, test_player,
};
use std::collections::HashMap;
use std::sync::Arc;
use tfs_rust_common::ConnId;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::ProtocolVersion;
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::monsters::{
    LootBlock, MAX_LOOTCHANCE, MonsterDatabase, MonsterDefenses, MonsterOutfit, MonsterSpellNode,
    MonsterType, MonsterTypeFlags,
};
use tfs_rust_content::otb::ItemType;
use tfs_rust_content::spawns::{SpawnEntry, SpawnZone};
use tfs_rust_net::Codec;
use tfs_rust_net::creature_known::KnownCreatureTable;

fn rat_type() -> MonsterType {
    let mut melee_attrs = HashMap::new();
    melee_attrs.insert("name".into(), "melee".into());
    melee_attrs.insert("skill".into(), "15".into());
    melee_attrs.insert("attack".into(), "7".into());
    MonsterType {
        name: "Rat".into(),
        filename: "rat.xml".into(),
        name_description: "a rat".into(),
        race: "blood".into(),
        experience: 5,
        carry_strength: None,
        speed: 200,
        health_now: 20,
        health_max: 20,
        outfit: MonsterOutfit::default(),
        flags: MonsterTypeFlags::default(),
        mana_cost: 0,
        loot: Vec::new(),
        attack_spells: vec![MonsterSpellNode {
            element: "attack".into(),
            attributes: melee_attrs,
            attribute_children: Vec::new(),
        }],
        defenses: MonsterDefenses {
            armor: Some(1),
            defense: Some(3),
            spells: Vec::new(),
            immunity_poison: false,
            immunity_fire: false,
            immunity_energy: false,
            immunity_life_drain: false,
            see_invisible: false,
            immunity_physical: false,
            immunity_paralyze: false,
            immunity_outfit: false,
            ..MonsterDefenses::default()
        },
        max_summons: 0,
        summons: Vec::new(),
        talk_texts: Vec::new(),
        events: Vec::new(),
    }
}

fn world_with_spawn() -> GameWorld {
    let mut world = minimal_world();
    let mut monsters = HashMap::new();
    monsters.insert("rat".into(), rat_type());
    world.monsters_db = Arc::new(MonsterDatabase { monsters });

    let home = Position::new(100, 100, 7);
    let zone = SpawnZone {
        center: home,
        radius: 3,
        entries: vec![SpawnEntry::Monster {
            name: "Rat".into(),
            position: home,
            spawntime_ms: 5_000,
            direction: Some(2),
        }],
    };
    world.spawns = SpawnManager::from_zones(vec![zone]);
    ensure_walkable_tile(&mut world.map, home, ItemTypeId(100));
    for dx in -1..=1 {
        for dy in -1..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            ensure_walkable_tile(
                &mut world.map,
                Position::new(
                    (i32::from(home.x) + dx).max(0) as u16,
                    (i32::from(home.y) + dy).max(0) as u16,
                    home.z,
                ),
                ItemTypeId(100),
            );
        }
    }
    world
}

fn gold_loot_rat() -> MonsterType {
    let mut t = rat_type();
    t.loot = vec![LootBlock {
        id: 2148,
        countmax: 4,
        chance: MAX_LOOTCHANCE,
        sub_type: 0,
        action_id: 0,
        text: String::new(),
        child_loot: Vec::new(),
    }];
    t
}

fn stackable_gold_type() -> ItemType {
    let mut it = crate::test_support::pickup_item_type(ItemTypeId(2148));
    it.flags |= 1 << 7;
    it
}

/// `/m` → `Game.createMonster` must roll the same spawn inventory as map `spawn_monster`.
/// Pack: `data/scripts/talkactions/god/place_monster.lua` (force = place, not summon).
#[test]
fn lua_create_monster_rolls_spawn_loot_like_map_spawn() {
    let mut world = world_with_spawn();
    let mut monsters = HashMap::new();
    monsters.insert("rat".into(), gold_loot_rat());
    world.monsters_db = Arc::new(MonsterDatabase { monsters });
    let mut items = HashMap::new();
    items.insert(
        2853u16,
        crate::test_support::bag_item_type(ItemTypeId(2853)),
    );
    items.insert(2148u16, stackable_gold_type());
    world.items_db = Arc::new(ItemDatabase {
        items: tfs_rust_content::items::key_by_item_type_id(items),
        client_to_server: HashMap::new(),
    });
    world.seed_parity_rng(42);

    let home = Position::new(100, 100, 7);
    let id = world
        .lua_script_create_monster("Rat", home.x, home.y, home.z, false, true, 0)
        .expect("createMonster")
        .expect("placed");
    let cid = world.resolve_creature_u64(id).expect("created creature");
    let Some(m) = world.creatures.monster(cid) else {
        panic!("expected monster");
    };
    assert!(m.base.master.is_none(), "/m must not attach a master");
    let has_loot = m.inventory.equipment.iter().any(|s| s.is_some());
    assert!(
        has_loot,
        "Game.createMonster must roll spawn loot like map spawn"
    );
}

#[test]
fn test_e0_spawn_monster_carries_combat() {
    let mut world = world_with_spawn();
    world.startup_spawns();
    assert_eq!(world.creatures.len(), 1);
    let (_, kind) = world.creatures.iter().next().unwrap();
    let crate::creature::CreatureKind::Monster(m) = kind else {
        panic!("expected monster");
    };
    assert_eq!(m.melee_skill, 15);
    assert_eq!(m.melee_attack, 7);
    assert_eq!(m.defense, 3);
    assert_eq!(m.armor, 1);
    assert_eq!(m.poison_cycles, 0);
    assert!(m.spells.is_empty());
}

#[test]
fn startup_spawns_skips_appear_self_idle_yield() {
    let mut world = world_with_spawn();
    world.startup_spawns();
    let (_, kind) = world.creatures.iter().next().unwrap();
    let crate::creature::CreatureKind::Monster(m) = kind else {
        panic!("expected monster");
    };
    assert!(m.is_idle);
    assert_eq!(m.state, crate::creature::MonsterState::Sleeping);
    assert!(
        m.base.todo.is_empty(),
        "TVP internalPlaceCreature does not ToDoYield at boot"
    );
}

#[test]
fn spawn_monster_respawn_still_appear_self_yields() {
    let mut world = world_with_spawn();
    let home = Position::new(100, 100, 7);
    let cid = world
        .spawn_monster("Rat", home, Direction::South, home, 0, 3, false, false)
        .expect("respawn spawn");
    assert!(
        !world
            .creatures
            .get(cid)
            .expect("monster")
            .base()
            .todo
            .is_empty(),
        "respawn placeCreature still appear-self / ToDoYield"
    );
}

#[test]
fn startup_spawns_places_monster_without_appear_packet() {
    let mut world = world_with_spawn();
    world.startup_spawns();
    assert_eq!(world.creatures.len(), 1);
    assert!(world.sessions.outgoing.is_empty());
}

#[test]
fn respawn_skips_when_slot_still_occupied() {
    let mut world = world_with_spawn();
    world.startup_spawns();
    assert_eq!(world.creatures.len(), 1);

    let req = world.spawns.startup_requests(&world.parity_rng);
    assert!(req.is_empty(), "slot should be occupied after startup");

    // Force a respawn request while the live monster still holds the slot.
    let forced = crate::spawn::SpawnRequest {
        slot_index: 0,
        monster_name: Some("Rat".into()),
        startup: false,
    };
    world.process_spawn_request(forced);
    assert_eq!(
        world.creatures.len(),
        1,
        "must not spawn duplicate while slot.current is set"
    );
}

#[test]
fn respawn_queues_appear_packet() {
    let mut world = world_with_spawn();
    world.mechanics.profile.spawn_near_player = crate::formulas::SpawnNearPlayer::Block;
    world.startup_spawns();
    let (monster_cid, _) = world.creatures.iter().next().unwrap();
    let conn = ConnId(1);
    let _viewer = insert_spectator_player(
        &mut world,
        conn,
        test_player("Spec", Position::new(101, 100, 7)),
    );
    world
        .sessions
        .known_creatures
        .insert(conn, KnownCreatureTable::default());

    world.remove_creature(monster_cid);
    world.sessions.outgoing.clear();

    world.clock.round_nr = 0;
    // 5s XML delay → 5 Other fires (`ms_to_rounds`). 30 × 200 ms = 6 Other ticks.
    for _ in 0..30 {
        world.advance_beat(200);
    }

    let packets = world.sessions.outgoing.get(&conn);
    assert!(packets.is_some_and(|p| p.iter().any(|b| !b.is_empty() && b[0] == 0x6A)));
}

/// OTCv8 772 `parseTileAddThing`: position then `getThing()` — no stackpos byte (`GameTileAddThingWithStackpos` is 841+).
#[test]
fn respawn_appear_772_creature_marker_follows_position() {
    let mut world = world_with_spawn();
    world.codec = Codec::from_version(ProtocolVersion::V772).expect("772 codec");
    world.mechanics = crate::formulas::Mechanics::for_version(ProtocolVersion::V772);
    // Spectator must see the spawn tile but stay off the home coord; radius-shrink
    // suppresses respawns when any player is within the C++ search window.
    world.mechanics.profile.spawn_near_player = crate::formulas::SpawnNearPlayer::Block;
    world.startup_spawns();
    let (monster_cid, _) = world.creatures.iter().next().unwrap();
    let conn = ConnId(3);
    let _viewer = insert_spectator_player(
        &mut world,
        conn,
        test_player("Spec", Position::new(101, 100, 7)),
    );
    world
        .sessions
        .known_creatures
        .insert(conn, KnownCreatureTable::default());

    world.remove_creature(monster_cid);
    world.sessions.outgoing.clear();

    world.clock.round_nr = 0;
    for _ in 0..30 {
        world.advance_beat(200);
    }
    let monsters = world
        .creatures
        .iter()
        .filter(|(_, k)| matches!(k, CreatureKind::Monster(_)))
        .count();
    assert_eq!(monsters, 1, "772 classic respawn should place one monster");

    let packets = world.sessions.outgoing.get(&conn);
    let appear = packets
        .and_then(|packets| packets.iter().find(|b| !b.is_empty() && b[0] == 0x6A))
        .expect("0x6A appear packet");
    assert_eq!(
        appear[6], 0x61,
        "creature marker low byte must follow position"
    );
    assert_eq!(appear[7], 0x00, "unknown creature marker is 0x0061");
}

#[test]
fn lag_skip_still_decrements_monsterhome_timer() {
    let mut world = world_with_spawn();
    world.startup_spawns();
    let (monster_cid, _) = world.creatures.iter().next().unwrap();
    world.remove_creature(monster_cid);
    world.clock.server_ms = 50;
    world.clock.round_nr = 0;
    for _ in 0..8 {
        world.advance_beat(2000);
    }
    assert_eq!(
        world.clock.server_ms, 50,
        "lag skip must freeze movement clock"
    );
    assert!(world.clock.lag);
    let monsters = world
        .creatures
        .iter()
        .filter(|(_, k)| matches!(k, CreatureKind::Monster(_)))
        .count();
    assert_eq!(
        monsters, 1,
        "RoundNr Other must still expire monsterhome Timer while server_ms is frozen"
    );
}

#[test]
fn classic772_first_slot_spawns_within_one_tile_of_home() {
    let mut world = minimal_world();
    world.mechanics = crate::formulas::Mechanics::for_version(ProtocolVersion::V772);
    let mut monsters = HashMap::new();
    monsters.insert("rat".into(), rat_type());
    world.monsters_db = Arc::new(MonsterDatabase { monsters });

    let home = Position::new(100, 100, 7);
    for dx in -2..=2 {
        for dy in -2..=2 {
            ensure_walkable_tile(
                &mut world.map,
                Position::new(
                    (i32::from(home.x) + dx).max(0) as u16,
                    (i32::from(home.y) + dy).max(0) as u16,
                    home.z,
                ),
                ItemTypeId(100),
            );
        }
    }

    let zone = SpawnZone {
        center: home,
        radius: 10,
        entries: vec![
            SpawnEntry::Monster {
                name: "Rat".into(),
                position: home,
                spawntime_ms: 5_000,
                direction: Some(2),
            },
            SpawnEntry::Monster {
                name: "Rat".into(),
                position: home,
                spawntime_ms: 5_000,
                direction: Some(2),
            },
        ],
    };
    world.spawns = SpawnManager::from_zones(vec![zone]);
    world.startup_spawns();
    assert_eq!(world.creatures.len(), 2);

    let mut positions = Vec::new();
    for (cid, kind) in world.creatures.iter() {
        let CreatureKind::Monster(_) = kind else {
            continue;
        };
        positions.push(kind.position());
        let _ = cid;
    }
    let cheb = |p: Position| {
        (i32::from(p.x) - i32::from(home.x))
            .abs()
            .max((i32::from(p.y) - i32::from(home.y)).abs())
    };
    assert!(
        positions.iter().any(|p| cheb(*p) <= 1),
        "first slot should land within radius-1 search of home, got {positions:?}"
    );
}

#[test]
fn disappear_on_death_broadcasts_remove() {
    let mut world = world_with_spawn();
    world.startup_spawns();
    let (monster_cid, _) = world.creatures.iter().next().unwrap();
    let conn = ConnId(2);
    let viewer = insert_spectator_player(
        &mut world,
        conn,
        test_player("Spec", Position::new(101, 100, 7)),
    );
    world
        .sessions
        .known_creatures
        .insert(conn, KnownCreatureTable::default());

    world.remove_creature(monster_cid);

    let packets = world.sessions.outgoing.get(&conn);
    assert!(packets.is_some_and(|p| p.iter().any(|b| !b.is_empty() && b[0] == 0x6C)));
    let _ = viewer;
}

/// Player remove must emit `0x6C` to spectators **and** the dying player's own conn
/// (TVP `Game::removeCreature`; OTClient keeps local player as a tile creature).
#[test]
fn player_death_broadcasts_remove_including_self() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let conn = ConnId(1);
    let victim = insert_spectator_player(&mut world, conn, test_player("Victim", pos));
    world
        .sessions
        .known_creatures
        .insert(conn, KnownCreatureTable::default());

    // Spec watches the death.
    let spec_conn = ConnId(2);
    let _spec = insert_spectator_player(
        &mut world,
        spec_conn,
        test_player("Spec", Position::new(101, 100, 7)),
    );
    world
        .sessions
        .known_creatures
        .insert(spec_conn, KnownCreatureTable::default());

    // Lethal HP → full death path (message + CONNECTION_DEAD + remove).
    if let Some(p) = world.creatures.player_mut(victim) {
        p.base.health = 0;
    }
    world.apply_creature_death(victim);

    let logout_round = world.clock.round_nr.saturating_add(30);
    assert!(
        !world.sessions.dead.contains(&conn),
        "destructor Logout(30) is CONNECTION_LOGOUT, not DEAD"
    );
    assert_eq!(
        world.sessions.logout_at_round.get(&conn),
        Some(&logout_round)
    );
    assert!(
        !world.sessions.conn_to_creature.contains_key(&conn),
        "dead session must drop ConnId↔CreatureId mapping"
    );
    assert!(world.creatures.get(victim).is_none());

    let self_pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .cloned()
        .unwrap_or_default();
    assert!(
        self_pkts.iter().any(|b| !b.is_empty() && b[0] == 0x6C),
        "dying player must receive self remove (OTClient tile creature)"
    );
    // MESSAGE_EVENT_ADVANCE / TALK_EVENT_MESSAGE = 0xB4 then type 0x13
    assert!(
        self_pkts.iter().any(|b| {
            b.len() >= 3 && b[0] == 0xB4 && b[1] == 0x13 && {
                let text = String::from_utf8_lossy(&b[4..]);
                text.contains("You are dead.")
            }
        }),
        "must send 'You are dead.\\n' event message, got {self_pkts:?}"
    );

    let spec_pkts = world
        .sessions
        .outgoing
        .get(&spec_conn)
        .cloned()
        .unwrap_or_default();
    assert!(
        spec_pkts.iter().any(|b| !b.is_empty() && b[0] == 0x6C),
        "spectators must see the player model removed"
    );
}

/// Death save must write temple + full vitals, not the death tile / HP=1.
/// TFS `Player::death` sets `loginPosition = temple` and `health = healthMax` before save.
#[test]
fn death_save_uses_temple_and_full_vitals() {
    use crate::condition::{ActiveCondition, ConditionData};
    use tfs_rust_common::enums::ConditionType;

    let mut world = beat_driven_test_world();
    let death_pos = Position::new(200, 200, 7);
    ensure_walkable_tile(&mut world.map, death_pos, TEST_SYNTHETIC_GROUND_WP);
    let mut player = test_player("DeadHero", death_pos);
    player.town_id = 1;
    player.base.health = 0;
    player.base.max_health = 185;
    player.mana = 0;
    player.max_mana = 35;
    player.base.active_conditions.push(ActiveCondition::new(
        1,
        0,
        ConditionType::Fire,
        ConditionData::Damage {
            total_rank: 10,
            factor_percent: 0,
        },
        Some(3),
    ));
    let victim = insert_spectator_player(&mut world, ConnId(9), player);

    world.prepare_player_death_save(victim);
    let mut data = world.build_player_save_data(victim).expect("save data");
    let temple = world.player_temple_position(victim).expect("town temple");
    data.player.posx = i32::from(temple.x);
    data.player.posy = i32::from(temple.y);
    data.player.posz = i32::from(temple.z);

    // Live body must stay on the death tile until remove (client remove packet).
    let CreatureKind::Player(p) = world.creatures.get(victim).unwrap() else {
        panic!("player");
    };
    assert_eq!(p.base.position, death_pos);

    assert_eq!(data.player.posx, i32::from(temple.x));
    assert_eq!(data.player.posy, i32::from(temple.y));
    assert_eq!(data.player.posz, i32::from(temple.z));
    assert_eq!(data.player.health, 185);
    assert_eq!(data.player.mana, 35);
    assert!(
        data.player.conditions.as_ref().is_none_or(|b| b.is_empty()),
        "death must not persist DoT conditions into the next login"
    );
}

#[test]
fn dead_connection_allows_logout() {
    let mut world = beat_driven_test_world();
    let conn = ConnId(7);
    world.sessions.dead.insert(conn);
    assert!(world.player_logout_allowed(conn, CreatureId::default(), false));
}

// --- Phase 6: 772 respawn timing (Finding 18, `crnonpl.cc:1296` StartMonsterhomeTimer) ---

/// 772 respawn delay falls in `[regen/2, regen]` with no players online.
#[test]
fn respawn_772_randomized_in_regen_band() {
    let mut world = beat_driven_test_world();
    world.mechanics.profile.respawn_model = crate::formulas::RespawnModel::Monsterhome772;
    // regen = 60s; no players → max_timer = 60s; draw ∈ [30s, 60s].
    let regen = 60_000u64;
    for _ in 0..50 {
        let delay = world.compute_respawn_delay_rounds(regen);
        assert!((30..=60).contains(&delay), "delay {delay} outside [30, 60]");
    }
}

/// `StartMonsterhomeTimer` draws whole seconds: every one from half to the full time comes
/// up, the longest included.
#[test]
fn respawn_772_draws_whole_seconds() {
    let mut world = beat_driven_test_world();
    world.mechanics.profile.respawn_model = crate::formulas::RespawnModel::Monsterhome772;
    let drawn: std::collections::BTreeSet<u32> = (0..500)
        .map(|_| world.compute_respawn_delay_rounds(10_000))
        .collect();
    assert_eq!(drawn.into_iter().collect::<Vec<_>>(), [5, 6, 7, 8, 9, 10]);
}

/// 772 respawn scales down above 200 players: `max_timer = regen * 200 / (n/2 + 100)`.
#[test]
fn respawn_772_scales_down_above_200_players() {
    let mut world = beat_driven_test_world();
    world.mechanics.profile.respawn_model = crate::formulas::RespawnModel::Monsterhome772;
    // Insert 300 fake players by name to drive `player_by_name.len()`.
    for i in 0..300 {
        world
            .player_by_name
            .insert(format!("P{i}"), CreatureId::default());
    }
    let regen = 60_000u64;
    // n=300 → denom = 150+100 = 250 → max_timer = 60*200/250 = 48.
    // draw ∈ [24, 48] — below the no-load [30, 60] band.
    for _ in 0..50 {
        let delay = world.compute_respawn_delay_rounds(regen);
        assert!(
            (24..=48).contains(&delay),
            "delay {delay} outside [24, 48] for 300 players"
        );
    }
}

/// 772 respawn halves above 800 players: `max_timer = regen * 2 / 5`.
#[test]
fn respawn_772_halves_above_800_players() {
    let mut world = beat_driven_test_world();
    world.mechanics.profile.respawn_model = crate::formulas::RespawnModel::Monsterhome772;
    for i in 0..900 {
        world
            .player_by_name
            .insert(format!("P{i}"), CreatureId::default());
    }
    let regen = 60_000u64;
    // n=900 → max_timer = 60*2/5 = 24. draw ∈ [12, 24].
    for _ in 0..50 {
        let delay = world.compute_respawn_delay_rounds(regen);
        assert!(
            (12..=24).contains(&delay),
            "delay {delay} outside [12, 24] for 900 players"
        );
    }
}

/// 1098 respawn stays fixed at `spawntime_ms` regardless of player count.
#[test]
fn respawn_1098_stays_fixed() {
    let mut world = beat_driven_test_world();
    world.mechanics.profile.respawn_model = crate::formulas::RespawnModel::Fixed;
    for i in 0..500 {
        world
            .player_by_name
            .insert(format!("P{i}"), CreatureId::default());
    }
    let regen = 60_000u64;
    for _ in 0..10 {
        assert_eq!(world.compute_respawn_delay_rounds(regen), 60);
    }
}

/// `rateSpawn` 2 is twice as fast in both models, and never below one round.
#[test]
fn rate_spawn_divides_the_delay() {
    use crate::formulas::RespawnModel;
    let mut world = beat_driven_test_world();
    let set = |world: &mut GameWorld, rate: &str| {
        world.config = std::rc::Rc::new(
            crate::config::ConfigManager::from_source(&format!("rateSpawn = {rate}"), "test")
                .unwrap(),
        );
    };
    set(&mut world, "2");
    world.mechanics.profile.respawn_model = RespawnModel::Fixed;
    assert_eq!(world.compute_respawn_delay_rounds(60_000), 30);
    world.mechanics.profile.respawn_model = RespawnModel::Monsterhome772;
    for _ in 0..50 {
        assert!((15..=30).contains(&world.compute_respawn_delay_rounds(60_000)));
    }
    set(&mut world, "0.5");
    for _ in 0..50 {
        assert!((60..=120).contains(&world.compute_respawn_delay_rounds(60_000)));
    }
    set(&mut world, "1000");
    assert_eq!(world.compute_respawn_delay_rounds(60_000), 1);
    world.mechanics.profile.respawn_model = RespawnModel::Fixed;
    assert_eq!(world.compute_respawn_delay_rounds(60_000), 1);
}

fn poison_spider_type() -> MonsterType {
    MonsterType {
        name: "Poison Spider".into(),
        filename: "poison spider.xml".into(),
        name_description: "a poison spider".into(),
        race: "venom".into(),
        experience: 0,
        carry_strength: None,
        speed: 40,
        health_now: 26,
        health_max: 26,
        outfit: MonsterOutfit::default(),
        flags: MonsterTypeFlags::default(),
        mana_cost: 0,
        loot: Vec::new(),
        attack_spells: Vec::new(),
        defenses: MonsterDefenses {
            armor: None,
            defense: None,
            spells: Vec::new(),
            immunity_poison: false,
            immunity_fire: false,
            immunity_energy: false,
            immunity_life_drain: false,
            see_invisible: false,
            immunity_physical: false,
            immunity_paralyze: false,
            immunity_outfit: false,
            ..MonsterDefenses::default()
        },
        max_summons: 0,
        summons: Vec::new(),
        talk_texts: Vec::new(),
        events: Vec::new(),
    }
}

/// 772 `TSummonImpact` / `CreateMonster` — master link + no XP.
#[test]
fn monster_create_summon_links_master() {
    use crate::creature::CreatureKind;
    use crate::test_world::support::{TEST_SYNTHETIC_GROUND_WP, insert_monster};

    let mut world = beat_driven_test_world();
    let mut monsters = HashMap::new();
    monsters.insert("poison spider".into(), poison_spider_type());
    world.monsters_db = Arc::new(MonsterDatabase { monsters });

    let mpos = Position::new(100, 100, 7);
    for dx in -2i32..=2 {
        for dy in -2i32..=2 {
            let p = Position::new((100 + dx) as u16, (100 + dy) as u16, 7);
            ensure_walkable_tile(&mut world.map, p, TEST_SYNTHETIC_GROUND_WP);
        }
    }
    let master = insert_monster(&mut world, "Giant Spider", mpos, 80);
    world.map.register_creature_at(mpos, master);

    let first = world
        .monster_create_summon(master, "Poison Spider", false, mpos)
        .expect("first summon");
    assert_eq!(
        world.creatures.get(first).and_then(|k| k.base().master),
        Some(master)
    );
    assert_eq!(
        world.creatures.get(first).and_then(|k| match k {
            CreatureKind::Monster(m) => Some(m.experience),
            _ => None,
        }),
        Some(0),
        "summons grant no XP"
    );

    let second = world
        .monster_create_summon(master, "Poison Spider", false, mpos)
        .expect("second summon");
    assert_ne!(first, second);
    let summoned = world
        .creatures
        .iter()
        .filter(|(_, k)| k.base().master == Some(master))
        .count();
    assert_eq!(summoned, 2);
}

/// 772 `TMonster` ctor reparents summon-of-summon (`crnonpl.cc:2012–2028`).
#[test]
fn monster_create_summon_reparents_summon_of_summon() {
    use crate::test_world::support::{TEST_SYNTHETIC_GROUND_WP, insert_monster};

    let mut world = beat_driven_test_world();
    let mut monsters = HashMap::new();
    monsters.insert("poison spider".into(), poison_spider_type());
    world.monsters_db = Arc::new(MonsterDatabase { monsters });

    let mpos = Position::new(100, 100, 7);
    for dx in -2i32..=2 {
        for dy in -2i32..=2 {
            let p = Position::new((100 + dx) as u16, (100 + dy) as u16, 7);
            ensure_walkable_tile(&mut world.map, p, TEST_SYNTHETIC_GROUND_WP);
        }
    }
    let wild = insert_monster(&mut world, "Giant Spider", mpos, 80);
    world.map.register_creature_at(mpos, wild);

    let mid = world
        .monster_create_summon(wild, "Poison Spider", false, mpos)
        .expect("mid summon");
    let child = world
        .monster_create_summon(mid, "Poison Spider", false, mpos)
        .expect("child of summon");
    assert_eq!(
        world.creatures.get(child).and_then(|k| k.base().master),
        Some(wild),
        "summon-of-summon must reparent to wild ancestor"
    );
    let under_wild = world
        .creatures
        .iter()
        .filter(|(_, k)| k.base().master == Some(wild))
        .count();
    assert_eq!(
        under_wild, 2,
        "wild master's summon count includes reparented child"
    );
    assert!(world.creatures.monster(mid).is_some());
}

/// `CreateMonster` `SearchFreeField` after `SearchSummonField` (`crnonpl.cc:3169`).
#[test]
fn search_free_field_nudges_off_occupied_center() {
    use crate::test_world::support::{TEST_SYNTHETIC_GROUND_WP, insert_monster};

    let mut world = beat_driven_test_world();
    let center = Position::new(100, 100, 7);
    let east = Position::new(101, 100, 7);
    for dx in -2i32..=2 {
        for dy in -2i32..=2 {
            let p = Position::new((100 + dx) as u16, (100 + dy) as u16, 7);
            ensure_walkable_tile(&mut world.map, p, TEST_SYNTHETIC_GROUND_WP);
        }
    }
    assert_eq!(
        world.search_free_field(center, 2),
        Some(center),
        "clear center stays put"
    );
    let blocker = insert_monster(&mut world, "Blocker", center, 80);
    world.map.register_creature_at(center, blocker);
    assert_eq!(
        world.search_free_field(center, 2),
        Some(east),
        "occupied center nudges east-first spiral"
    );
}

// --- NPC-3: spawn from NpcDatabase ---

fn quentin_pending() -> tfs_rust_content::npcs::PendingNpcDefinition {
    use tfs_rust_content::npcs::{
        DialogueAction, DialoguePolicy, DialoguePredicate, DialogueProgram, DialogueRule,
        DialogueSituation, NpcAppearance, NpcMovement, PendingNpcDefinition, SourceSpan,
    };
    let span = SourceSpan::lua("quentin.lua", 1);
    PendingNpcDefinition {
        name: "Quentin".into(),
        source_file: "quentin.lua".into(),
        appearance: NpcAppearance {
            look_type: 57,
            look_head: 0,
            look_body: 0,
            look_legs: 0,
            look_feet: 0,
            look_addons: 0,
            look_type_ex: 0,
            look_mount: 0,
        },
        health_max: 100,
        movement: NpcMovement {
            radius: 4,
            speed: 10,
        },
        speech_bubble: 1,
        sex: 1,
        race: 1,
        dialogue: Some(DialogueProgram {
            policy: DialoguePolicy::QueuedSingleFocus,
            rules: vec![DialogueRule {
                predicates: vec![DialoguePredicate::Situation {
                    kind: DialogueSituation::Address,
                    span: span.clone(),
                }],
                actions: vec![DialogueAction::Say {
                    text: "Welcome".into(),
                    span: span.clone(),
                }],
                span,
            }],
        }),
        ..Default::default()
    }
}

fn world_with_npc_db(pending: Vec<tfs_rust_content::npcs::PendingNpcDefinition>) -> GameWorld {
    use tfs_rust_content::npcs::validate_pending_definitions;
    use tfs_rust_content::spawns::{SpawnEntry, SpawnZone};

    let mut world = minimal_world();
    world.npcs_db = Arc::new(validate_pending_definitions(pending, None).expect("npc db validate"));

    let home = Position::new(100, 100, 7);
    let zone = SpawnZone {
        center: home,
        radius: 3,
        entries: vec![SpawnEntry::Npc {
            name: "Quentin".into(),
            position: home,
            spawntime_ms: 60_000,
            direction: Some(2),
        }],
    };
    world.spawns = SpawnManager::from_zones(vec![zone]);
    ensure_walkable_tile(&mut world.map, home, ItemTypeId(100));
    for dx in -1..=1 {
        for dy in -1..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            ensure_walkable_tile(
                &mut world.map,
                Position::new(
                    (i32::from(home.x) + dx).max(0) as u16,
                    (i32::from(home.y) + dy).max(0) as u16,
                    home.z,
                ),
                ItemTypeId(100),
            );
        }
    }
    world
}

#[test]
fn spawn_npc_applies_definition_appearance() {
    use crate::creature::CreatureKind;
    use tfs_rust_content::npcs::NpcTypeId;

    let mut world = world_with_npc_db(vec![quentin_pending()]);
    let home = Position::new(100, 100, 7);
    let cid = world
        .spawn_npc("Quentin", home, Direction::South, home, 0, 3, true, true)
        .expect("spawn Quentin");

    let CreatureKind::Npc(n) = world.creatures.get(cid).expect("npc") else {
        panic!("expected Npc");
    };
    assert_eq!(n.base.name, "Quentin");
    assert_eq!(n.base.outfit.look_type, 57);
    assert_eq!(n.base.health, 100);
    assert_eq!(n.base.max_health, 100);
    assert_eq!(n.base.speed, 10);
    assert_eq!(n.base.base_speed, 10);
    assert_eq!(n.definition, NpcTypeId(0));
    assert_ne!(
        n.definition,
        NpcTypeId(u32::MAX),
        "must not be a sentinel placeholder"
    );
    assert_eq!(n.speech_bubble, 1);
    assert_eq!(n.runtime.radius, 4);
    assert_eq!(n.runtime.home_position, n.base.position);
    assert_eq!(
        n.runtime.policy,
        tfs_rust_content::npcs::DialoguePolicy::QueuedSingleFocus
    );
}

/// An NPC stands on its own square, not in the middle of the spawn area (`cract.c:245`).
#[test]
fn classic772_npc_stands_on_its_own_square() {
    use tfs_rust_content::spawns::{SpawnEntry, SpawnZone};

    let mut world = world_with_npc_db(vec![quentin_pending()]);
    world.mechanics = crate::formulas::Mechanics::for_version(ProtocolVersion::V772);
    let own = Position::new(101, 101, 7);
    world.spawns = SpawnManager::from_zones(vec![SpawnZone {
        center: Position::new(100, 100, 7),
        radius: 3,
        entries: vec![SpawnEntry::Npc {
            name: "Quentin".into(),
            position: own,
            spawntime_ms: 60_000,
            direction: Some(2),
        }],
    }]);
    world.startup_spawns();
    let places: Vec<_> = world.creatures.iter().map(|(_, c)| c.position()).collect();
    assert_eq!(places, vec![own]);
}

#[test]
fn spawn_npc_lookup_case_insensitive() {
    use crate::creature::CreatureKind;

    let mut world = world_with_npc_db(vec![quentin_pending()]);
    let home = Position::new(100, 100, 7);
    // Clear first spawn slot claim by spawning via lowercase then removing isn't needed —
    // call spawn with alternate casing on a fresh world for each.
    let cid = world
        .spawn_npc("quentin", home, Direction::South, home, 0, 3, true, true)
        .expect("lowercase quentin");
    let CreatureKind::Npc(n) = world.creatures.get(cid).expect("npc") else {
        panic!("expected Npc");
    };
    assert_eq!(n.base.name, "Quentin");
    assert_eq!(n.base.outfit.look_type, 57);

    // Second world: Title Case already covered by applies_definition; try mixed.
    let mut world2 = world_with_npc_db(vec![quentin_pending()]);
    let cid2 = world2
        .spawn_npc("QUENTIN", home, Direction::South, home, 0, 3, true, true)
        .expect("uppercase QUENTIN");
    assert!(world2.creatures.npc(cid2).is_some());
}

#[test]
fn spawn_npc_unknown_name_returns_none() {
    let mut world = world_with_npc_db(vec![quentin_pending()]);
    let home = Position::new(100, 100, 7);
    let before = world.creatures.len();
    assert!(
        world
            .spawn_npc("Nobody", home, Direction::South, home, 0, 3, true, true)
            .is_none()
    );
    assert_eq!(world.creatures.len(), before);
    assert!(world.spawns.slot(0).unwrap().current.is_none());
}

#[test]
fn lua_script_create_npc_places_without_spawn_slot() {
    use crate::creature::CreatureKind;

    let mut world = world_with_npc_db(vec![quentin_pending()]);
    let home = Position::new(100, 100, 7);
    let id = world
        .lua_script_create_npc("Quentin", home.x, home.y, home.z, true)
        .expect("create")
        .expect("npc id");
    let cid = world.resolve_creature_u64(id).expect("cid");
    let CreatureKind::Npc(n) = world.creatures.get(cid).expect("npc") else {
        panic!("expected Npc");
    };
    assert_eq!(n.base.name, "Quentin");
    assert_eq!(n.runtime.home_position, n.base.position);
    assert!(!world.spawn_slot_by_creature.contains_key(&cid));
    assert!(
        world
            .lua_script_create_npc("Nobody", home.x, home.y, home.z, true)
            .expect("unknown")
            .is_none()
    );
    world.lua_script_npc_set_master_pos(id, 101, 102, 7, Some(5));
    let CreatureKind::Npc(n) = world.creatures.get(cid).expect("npc") else {
        panic!("expected Npc");
    };
    assert_eq!(n.runtime.home_position, Position::new(101, 102, 7));
    assert_eq!(n.runtime.radius, 5);
}

#[test]
fn spawn_npc_default_movement_when_minimal_def() {
    use crate::creature::CreatureKind;
    use tfs_rust_content::npcs::{
        DialogueAction, DialoguePolicy, DialoguePredicate, DialogueProgram, DialogueRule,
        DialogueSituation, NpcAppearance, NpcMovement, PendingNpcDefinition, SourceSpan,
    };

    let span = SourceSpan::lua("min.lua", 1);
    let pending = PendingNpcDefinition {
        name: "Minimal".into(),
        source_file: "min.lua".into(),
        appearance: NpcAppearance::default(),
        health_max: 100,
        movement: NpcMovement::default(),
        dialogue: Some(DialogueProgram {
            policy: DialoguePolicy::QueuedSingleFocus,
            rules: vec![DialogueRule {
                predicates: vec![DialoguePredicate::Situation {
                    kind: DialogueSituation::Address,
                    span: span.clone(),
                }],
                actions: vec![DialogueAction::Say {
                    text: "hi".into(),
                    span: span.clone(),
                }],
                span,
            }],
        }),
        ..Default::default()
    };

    let mut world = world_with_npc_db(vec![pending]);
    // Replace spawn slot name to Minimal.
    let home = Position::new(100, 100, 7);
    world.spawns = SpawnManager::from_zones(vec![tfs_rust_content::spawns::SpawnZone {
        center: home,
        radius: 3,
        entries: vec![tfs_rust_content::spawns::SpawnEntry::Npc {
            name: "Minimal".into(),
            position: home,
            spawntime_ms: 60_000,
            direction: Some(2),
        }],
    }]);
    ensure_walkable_tile(&mut world.map, home, ItemTypeId(100));

    let cid = world
        .spawn_npc("Minimal", home, Direction::South, home, 0, 3, true, true)
        .expect("spawn Minimal");
    let CreatureKind::Npc(n) = world.creatures.get(cid).expect("npc") else {
        panic!("expected Npc");
    };
    assert_eq!(n.base.outfit.look_type, 136);
    assert_eq!(
        n.base.speed,
        i32::from(tfs_rust_content::npcs::NpcMovement::USUAL_SPEED)
    );
    assert_eq!(n.runtime.radius, 0);
    assert_eq!(n.speech_bubble, 0);
}

#[test]
fn spawn_npc_places_on_protection_zone() {
    use crate::tile::{Tile, TileBody, flags as tilestate};
    use tfs_rust_common::enums::ZoneType;

    let mut world = world_with_npc_db(vec![quentin_pending()]);
    let home = Position::new(100, 100, 7);
    // Temple-style PZ tile (Classic772 place_in_pz requires zone match).
    world.map.insert_tile(
        home,
        Tile::Normal(TileBody {
            ground: Some(ItemTypeId(100)),

            ground_item: None,
            stacks: None,
            flags: tilestate::PROTECTIONZONE,
            zone: ZoneType::Protection,
        }),
    );
    for dx in -1..=1 {
        for dy in -1..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let p = Position::new(
                (i32::from(home.x) + dx) as u16,
                (i32::from(home.y) + dy) as u16,
                home.z,
            );
            world.map.insert_tile(
                p,
                Tile::Normal(TileBody {
                    ground: Some(ItemTypeId(100)),

                    ground_item: None,
                    stacks: None,
                    flags: tilestate::PROTECTIONZONE,
                    zone: ZoneType::Protection,
                }),
            );
        }
    }

    let cid = world
        .spawn_npc("Quentin", home, Direction::South, home, 0, 3, true, true)
        .expect("Quentin must place on PZ");
    assert!(world.creatures.npc(cid).is_some());
}

#[test]
fn spawn_npc_strips_tvp_npc_suffix() {
    use crate::creature::CreatureKind;
    use tfs_rust_content::npcs::{
        DialogueAction, DialoguePolicy, DialoguePredicate, DialogueProgram, DialogueRule,
        DialogueSituation, NpcAppearance, NpcMovement, PendingNpcDefinition, SourceSpan,
    };

    let span = SourceSpan::lua("cobra.lua", 1);
    let pending = PendingNpcDefinition {
        name: "Cobra".into(),
        source_file: "cobra.lua".into(),
        appearance: NpcAppearance {
            look_type: 0,
            ..NpcAppearance::default()
        },
        health_max: 100,
        movement: NpcMovement {
            radius: 0,
            speed: 1,
        },
        dialogue: Some(DialogueProgram {
            policy: DialoguePolicy::QueuedSingleFocus,
            rules: vec![DialogueRule {
                predicates: vec![DialoguePredicate::Situation {
                    kind: DialogueSituation::Address,
                    span: span.clone(),
                }],
                actions: vec![DialogueAction::Idle { span: span.clone() }],
                span,
            }],
        }),
        ..Default::default()
    };

    let mut world = world_with_npc_db(vec![pending]);
    let home = Position::new(100, 100, 7);
    world.spawns = SpawnManager::from_zones(vec![SpawnZone {
        center: home,
        radius: 2,
        entries: vec![SpawnEntry::Npc {
            name: "cobra npc".into(),
            position: home,
            spawntime_ms: 60_000,
            direction: Some(2),
        }],
    }]);
    ensure_walkable_tile(&mut world.map, home, ItemTypeId(100));

    let cid = world
        .spawn_npc("cobra npc", home, Direction::South, home, 0, 2, true, true)
        .expect("cobra npc → Cobra");
    let CreatureKind::Npc(n) = world.creatures.get(cid).expect("npc") else {
        panic!("expected Npc");
    };
    assert_eq!(n.base.name, "Cobra");
}

/// Non-player `creature:teleportTo` with `dz != 0` must still notify spectators
/// (`Map::moveCreature` teleport arm). Previously `areInRange<1,1,0>` skipped the
/// broadcast and other clients kept the creature on the old floor.
#[test]
fn lua_monster_teleport_z_plus_one_notifies_spectator() {
    let mut world = beat_driven_test_world();
    let old = Position::new(100, 100, 7);
    let dest = Position::new(100, 100, 8);
    let spec_pos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, old, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, dest, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, spec_pos, TEST_SYNTHETIC_GROUND_WP);

    let monster = insert_monster(&mut world, "Rat", old, 200);
    let conn = ConnId(4);
    let _viewer = insert_spectator_player(&mut world, conn, test_player("Spec", spec_pos));
    world.sessions.outgoing.clear();

    let ok = world
        .teleport_creature(monster, dest.x, dest.y, dest.z, true)
        .expect("teleportTo");
    assert!(ok);
    assert_eq!(
        world.creatures.get(monster).map(|k| k.position()),
        Some(dest)
    );
    let pkts = world.sessions.outgoing.get(&conn);
    assert!(
        pkts.is_some_and(|p| p.iter().any(|b| !b.is_empty())),
        "spectator must receive a remove/appear for teleportTo z+1"
    );
}

/// `ProcessMonsterhomes` (`crnonpl.cc:1457-1487`): a respawn refused because a player is
/// near (`MaxRadius < 0`) restarts the timer with exactly one `random(MaxTimer/2, MaxTimer)`.
#[test]
fn respawn_blocked_by_nearby_player_draws_timer_once() {
    let mut world = world_with_spawn();
    world.mechanics.profile.spawn_placement = crate::formulas::SpawnPlacement::Classic772Bfs;
    world.mechanics.profile.spawn_near_player = crate::formulas::SpawnNearPlayer::RadiusShrink;
    world.mechanics.profile.respawn_model = crate::formulas::RespawnModel::Monsterhome772;
    world.spawns.slots[0].spawntime_ms = 60_000;
    world.spawns.homes[0].spawntime_ms = 60_000;
    let _near = insert_spectator_player(
        &mut world,
        ConnId(1),
        test_player("Near", Position::new(101, 100, 7)),
    );
    world.spawns.arm_home(0, 0, 10);
    world.seed_parity_rng(42);
    let expected = crate::sim_glibc_rand::GlibcRngState::seed(42);
    let expected_delay = expected.random(30, 60) as u32;

    for attempt in 1..=2u64 {
        let now = world.spawns.homes[0].timer_at.expect("home timer armed");
        world.poll_spawn_respawns(now);
        assert!(
            world.spawns.slots[0].current.is_none(),
            "player blocks spawn"
        );
        assert_eq!(
            world.parity_rng.draw_count(),
            attempt,
            "one StartMonsterhomeTimer draw per refused respawn"
        );
        if attempt == 1 {
            assert_eq!(
                world.spawns.homes[0].timer_at,
                Some(now + expected_delay),
                "timer must come from the single draw"
            );
        }
    }
}

/// `LoadMonsterhomes` (`crnonpl.cc:1375-1406`): a boot placement failure starts the home
/// timer once, after the home's creates.
#[test]
fn startup_failed_placement_draws_timer_once() {
    let mut world = minimal_world();
    let mut monsters = HashMap::new();
    monsters.insert("rat".into(), rat_type());
    world.monsters_db = Arc::new(MonsterDatabase { monsters });
    let zone = SpawnZone {
        center: Position::new(100, 100, 7),
        radius: 3,
        entries: vec![SpawnEntry::Monster {
            name: "Rat".into(),
            position: Position::new(100, 100, 7),
            spawntime_ms: 60_000,
            direction: None,
        }],
    };
    world.spawns = SpawnManager::from_zones(vec![zone]);
    world.mechanics.profile.respawn_model = crate::formulas::RespawnModel::Monsterhome772;
    world.seed_parity_rng(42);
    world.clock.round_nr = 10;
    world.startup_spawns();
    assert!(
        world.spawns.slots[0].current.is_none(),
        "no tile to place on"
    );
    assert_eq!(world.parity_rng.draw_count(), 1);
    let expected = crate::sim_glibc_rand::GlibcRngState::seed(42);
    let expected_delay = expected.random(30, 60) as u32;
    assert_eq!(world.spawns.homes[0].timer_at, Some(10 + expected_delay));
}

/// 8.0 only: the dying player also gets the 8.00 death dialog (`0x28`, no payload)
/// right after "You are dead."; 7.72 never sends it.
#[test]
fn player_death_sends_800_death_dialog_only_on_800() {
    for (version, expect) in [
        (tfs_rust_common::ProtocolVersion::V772, false),
        (tfs_rust_common::ProtocolVersion::V800, true),
    ] {
        let mut world = beat_driven_test_world();
        world.codec = tfs_rust_net::Codec::from_version(version).expect("codec");
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let conn = ConnId(1);
        let victim = insert_spectator_player(&mut world, conn, test_player("Victim", pos));
        world
            .sessions
            .known_creatures
            .insert(conn, KnownCreatureTable::default());
        if let Some(p) = world.creatures.player_mut(victim) {
            p.base.health = 0;
        }
        world.apply_creature_death(victim);
        let pkts = world
            .sessions
            .outgoing
            .get(&conn)
            .cloned()
            .unwrap_or_default();
        let dead_msg = pkts
            .iter()
            .position(|b| b.len() > 2 && b[0] == 0xB4 && b[1] == 0x13);
        let dialog = pkts.iter().position(|b| b[..] == [0x28u8]);
        assert_eq!(dialog.is_some(), expect, "{version}: {pkts:?}");
        if expect {
            assert!(dead_msg < dialog, "dialog follows the death message");
        }
    }
}

const OVERSPAWN_HOME: Position = Position {
    x: 100,
    y: 100,
    z: 7,
};

/// One rat on a spawn with `radius`, on a long strip of ground on floors 6 and 7.
fn overspawn_scene(
    version: tfs_rust_common::MechanicsVersion,
    radius: i32,
) -> (GameWorld, CreatureId) {
    let mut world = beat_driven_test_world();
    world.mechanics.profile = crate::formulas::MechanicsProfile::for_version(version);
    let mut monsters = HashMap::new();
    monsters.insert("rat".into(), rat_type());
    world.monsters_db = Arc::new(MonsterDatabase { monsters });
    for x in 95..=170 {
        for y in 98..=102 {
            for z in 6..=7 {
                ensure_walkable_tile(
                    &mut world.map,
                    Position::new(x, y, z),
                    TEST_SYNTHETIC_GROUND_WP,
                );
            }
        }
    }
    world.spawns = SpawnManager::from_zones(vec![SpawnZone {
        center: OVERSPAWN_HOME,
        radius,
        entries: vec![SpawnEntry::Monster {
            name: "Rat".into(),
            position: OVERSPAWN_HOME,
            spawntime_ms: 5_000,
            direction: Some(2),
        }],
    }]);
    world.startup_spawns();
    let (rat, _) = world.creatures.iter().next().expect("rat");
    (world, rat)
}

/// Puts the rat on `to` and lets it think once, then waits out the respawn time.
fn lure(world: &mut GameWorld, rat: CreatureId, to: Position) {
    let from = world.creatures.get(rat).expect("rat").position();
    world.map.unregister_creature_at(from, rat);
    world
        .creatures
        .get_mut(rat)
        .expect("rat")
        .base_mut()
        .position = to;
    world.map.register_creature_at(to, rat);
    if let Some(m) = world.creatures.monster_mut(rat) {
        m.state = crate::creature::MonsterState::Attacking;
    }
    world.monster_idle_stimulus(rat);
    world.process_creatures();
    for _ in 0..40 {
        world.advance_beat(200);
    }
}

#[test]
fn a_monster_lured_away_overspawns_in_740() {
    // Spawn radius, where the rat is lured to, rats afterwards.
    for (radius, to, rats) in [
        (50, Position::new(110, 100, 7), 1),
        (50, Position::new(111, 100, 7), 2),
        (50, Position::new(165, 100, 7), 2),
        (50, Position::new(100, 100, 6), 2),
        (2, Position::new(110, 100, 7), 1),
        (2, Position::new(111, 100, 7), 2),
    ] {
        let (mut world, rat) = overspawn_scene(tfs_rust_common::MechanicsVersion::V740, radius);
        lure(&mut world, rat, to);
        assert!(world.creatures.contains_key(rat), "{radius} {to:?}");
        assert_eq!(world.creatures.len(), rats, "{radius} {to:?}");
    }
}

/// The lured rat no longer belongs to the spawn: its death makes no third one.
#[test]
fn the_death_of_an_overspawned_monster_does_not_respawn_it() {
    let (mut world, rat) = overspawn_scene(tfs_rust_common::MechanicsVersion::V740, 50);
    lure(&mut world, rat, Position::new(120, 100, 7));
    assert_eq!(world.creatures.len(), 2);
    world.remove_creature(rat);
    for _ in 0..40 {
        world.advance_beat(200);
    }
    assert_eq!(world.creatures.len(), 1);
}

#[test]
fn a_monster_out_of_its_home_vanishes_since_750() {
    for version in [ProtocolVersion::V772, ProtocolVersion::V860] {
        for (to, stays) in [
            (Position::new(111, 100, 7), true),
            (Position::new(100, 100, 6), true),
            (Position::new(151, 100, 7), false),
        ] {
            let (mut world, rat) = overspawn_scene(version.into(), 50);
            lure(&mut world, rat, to);
            assert_eq!(
                world.creatures.contains_key(rat),
                stays,
                "{version:?} {to:?}"
            );
            assert_eq!(world.creatures.len(), 1, "{version:?} {to:?}");
        }
    }
}

/// "They will not overspawn by themselves": only an attacking monster goes past the range.
#[test]
fn a_monster_does_not_stray_out_of_its_spawn_by_itself_in_740() {
    use crate::creature::MonsterState::{Attacking, Idle};
    let v740 = tfs_rust_common::MechanicsVersion::V740;
    // Spawn radius, where the rat stands, its state, where it wants to go, may it.
    for (radius, at, state, to, may) in [
        (50, 109, Idle, 110, true),
        (50, 110, Idle, 111, false),
        (50, 110, Attacking, 111, true),
        (2, 102, Idle, 103, false),
        // Lured out of a small home but not far enough to be free: it can still move.
        (2, 106, Idle, 107, true),
        (2, 110, Idle, 111, false),
    ] {
        let (mut world, rat) = overspawn_scene(v740, radius);
        let m = world.creatures.monster_mut(rat).expect("rat");
        m.state = state;
        m.base.position = Position::new(at, 100, 7);
        assert_eq!(
            world.monster_move_possible_planning(rat, Position::new(to, 100, 7)),
            may,
            "{radius} {at} {state:?} {to}"
        );
    }
}
