use std::sync::Arc;

use tfs_rust_common::{ItemTypeId, Position};
use tfs_rust_content::otbm::TownData;
use tfs_rust_db::player::PlayerSaveData;

use crate::game_world::GameWorld;
use crate::test_support::{insert_player, test_player, test_runtime};
use crate::test_world::support::{ensure_walkable_tile, minimal_world};

const ROOK_TEMPLE: Position = Position {
    x: 32097,
    y: 32219,
    z: 7,
};
const HOME_TEMPLE: Position = Position {
    x: 32369,
    y: 32241,
    z: 7,
};

/// Kill a level-6 knight with 1500 experience (the level 6 threshold), so the 10%
/// death loss leaves level 5, and return the queued death save.
fn die_and_take_death_save(level: i32, experience: u64) -> Arc<PlayerSaveData> {
    die_with_reset_level(5, level, experience)
}

fn die_with_reset_level(reset: i32, level: i32, experience: u64) -> Arc<PlayerSaveData> {
    let _rt = test_runtime().enter();
    let mut world: GameWorld = minimal_world();
    world.mechanics.profile.death_reset_level = reset;
    let (tx, _game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
    world.scheduler = Some(std::rc::Rc::new(crate::scheduler::Scheduler::new(
        tx,
        tokio::runtime::Handle::current(),
    )));
    for (id, name, temple) in [(1, "Thais", HOME_TEMPLE), (10, "Rookgaard", ROOK_TEMPLE)] {
        world.map.towns.insert(
            id,
            TownData {
                id,
                name: name.into(),
                temple_position: temple,
            },
        );
    }
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let cid = insert_player(&mut world, {
        let mut p = test_player("Resettee", pos);
        p.vocation_id = 4;
        p.town_id = 1;
        p.level = level;
        p.experience = experience;
        p.skills.sword = 30;
        p.skills.sword_tries = 77;
        p.skills.maglevel = 2;
        p.skills.manaspent = 500;
        if let Some(b) = p.persist.as_mut() {
            b.spells = vec!["light healing".into()];
            // 250 and 499: quest values; 30018: pack `PlayerStorageKeys.promotion`, outside.
            b.storage = vec![(250, 3), (499, 1), (30_018, 1)];
        }
        p
    });
    // Keep the job queued so the test can read it back.
    world.player_saves.begin_step();
    world.apply_creature_death(cid);
    let (_, mut jobs) = world.player_saves.take_for_flush();
    assert_eq!(jobs.len(), 1, "one death save queued");
    let mut players = std::mem::take(&mut jobs[0].players);
    assert_eq!(players.len(), 1);
    players.remove(0)
}

/// `death.resetLevel = 0` in the formula file.
#[test]
fn without_a_reset_level_nobody_starts_over() {
    let save = die_with_reset_level(0, 6, 1500);
    assert_eq!((save.player.vocation, save.player.level), (4, 5));
}

/// crplayer.cc:253-288 — a vocation player who dies to level 5 is saved as a fresh
/// vocation-less character at the newbie start.
#[test]
fn level_six_knight_dying_to_level_five_is_reset() {
    let save = die_and_take_death_save(6, 1500);
    let row = &save.player;
    assert_eq!(row.vocation, 0);
    assert_eq!(row.town_id, 10, "home town becomes the newbie town");
    assert_eq!(
        (row.posx, row.posy, row.posz),
        (32097, 32219, 7),
        "next login at the newbie start"
    );
    assert_eq!((row.level, row.experience), (1, 0));
    assert_eq!((row.maglevel, row.manaspent), (0, 0));
    assert_eq!((row.skill_sword, row.skill_sword_tries), (10, 0));
    assert_eq!(
        (row.health, row.healthmax, row.mana, row.manamax),
        (150, 150, 0, 0)
    );
    assert_eq!(row.cap, 400);
    assert!(save.spells.is_empty(), "learned spells cleared");
    assert_eq!(
        save.storage,
        vec![(30_018, 1)],
        "quest values 0..500 cleared, other keys kept"
    );
}

/// A player who stays above level 5 keeps the vocation and progress.
#[test]
fn death_above_level_five_is_not_reset() {
    let save = die_and_take_death_save(10, 9300);
    let row = &save.player;
    assert_eq!(row.vocation, 4);
    assert_eq!(row.town_id, 1);
    assert_eq!((row.posx, row.posy, row.posz), (32369, 32241, 7));
    assert!(row.level > 5);
    assert_eq!(save.spells, vec!["light healing".to_string()]);
    assert!(save.storage.contains(&(250, 3)));
}
