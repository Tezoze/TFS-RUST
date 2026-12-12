//! Pack `onLogin` result handling on the login sequence (TFS `Player::onPlacedCreature`).

use tfs_rust_common::{ConnId, PlayerGuid, Position};
use tfs_rust_lua::{LuaRuntime, MoveEventsRegistry};

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::lua::scope::register_lua_mutation_hooks;
use crate::test_support::{insert_player, minimal_world, test_player};

fn world_with_login_script(src: &str) -> GameWorld {
    register_lua_mutation_hooks();
    let mut world = minimal_world();
    let runtime = LuaRuntime::new().expect("lua runtime");
    runtime.exec_chunk("login_test", src).expect("login script");
    runtime
        .install_pending_creature_events()
        .expect("install creature events");
    world.events = std::rc::Rc::new(LuaEventDispatcher::new(
        runtime,
        MoveEventsRegistry::default(),
    ));
    let (tx, _game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
    world.scheduler = Some(std::rc::Rc::new(crate::scheduler::Scheduler::new(
        tx,
        tokio::runtime::Handle::current(),
    )));
    world
}

fn log_in(world: &mut GameWorld, name: &str, conn: ConnId) -> CreatureId {
    let mut player = test_player(name, Position::new(50, 50, 7));
    player.guid = PlayerGuid::new(88);
    if let Some(p) = player.persist.as_mut() {
        p.player_row.id = 88;
    }
    let cid = insert_player(world, player);
    world.register_conn_mapping(conn, cid);
    crate::login::finalize_player_login(world, cid);
    cid
}

#[test]
fn on_login_false_kicks_the_player_out_of_the_world() {
    let _rt = crate::test_support::test_runtime().enter();
    let mut world = world_with_login_script(
        r#"
        local e = CreatureEvent("Refuse")
        function e.onLogin(player) return false end
        e:register()
        "#,
    );
    let conn = ConnId(5);
    let cid = log_in(&mut world, "Refused", conn);

    assert!(world.creatures.get(cid).is_none(), "body removed");
    assert!(!world.sessions.conn_to_creature.contains_key(&conn));
    assert!(
        world.sessions.idle_kicks.contains(&(conn, true)),
        "connection scheduled for close"
    );
    assert!(world.player_saves.has_pending_save(PlayerGuid::new(88)));
}

#[test]
fn on_login_true_keeps_the_player() {
    let _rt = crate::test_support::test_runtime().enter();
    let mut world = world_with_login_script(
        r#"
        local e = CreatureEvent("Allow")
        function e.onLogin(player) return true end
        e:register()
        "#,
    );
    let conn = ConnId(6);
    let cid = log_in(&mut world, "Welcome", conn);

    assert!(world.creatures.get(cid).is_some());
    assert_eq!(world.sessions.conn_to_creature.get(&conn), Some(&cid));
    assert!(world.sessions.idle_kicks.is_empty());
}
