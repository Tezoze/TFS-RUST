//! World, monster and party reads, run as Lua against a lent world.

use tfs_rust_common::{ConnId, Position};
use tfs_rust_content::otbm::TownData;

use super::script_creature_tests::run_script;
use crate::game_state::GameState;
use crate::party::Party;
use crate::test_support::{
    insert_monster, insert_npc, insert_spectator_player, minimal_world, test_player,
};

const POS: Position = Position { x: 50, y: 50, z: 7 };

#[test]
fn spectators_are_the_living_creatures_of_the_box() {
    let mut world = minimal_world();
    let hero = insert_spectator_player(&mut world, ConnId(1), test_player("Hero", POS));
    let rat = insert_monster(&mut world, "Rat", Position::new(53, 50, 7), 100);
    let above = insert_monster(&mut world, "Bat", Position::new(50, 51, 6), 100);
    // In the same map sector as the box, but outside it.
    let far = insert_monster(&mut world, "Far", Position::new(62, 50, 7), 100);
    let dead = insert_monster(&mut world, "Dead", Position::new(51, 50, 7), 100);
    world
        .creatures
        .get_mut(dead)
        .expect("dead")
        .base_mut()
        .is_dead = true;
    let ids = [("HERO", hero), ("RAT", rat), ("BAT", above), ("FAR", far)];
    run_script(
        &mut world,
        &ids,
        r"
        local center = Position(50, 50, 7)
        local function check(list, ...)
            local want = {...}
            assert(#list == #want, #list)
            for i, id in ipairs(want) do
                assert(list[i]:getId() == id, i)
            end
        end
        check(Game.getSpectators(center), HERO, RAT)
        check(Game.getSpectators(center, true), HERO, RAT, BAT)
        check(Game.getSpectators(center, true, true), HERO)
        check(Game.getSpectators(center, false, false, 1, 2, 1, 1), HERO)
        check(Game.getSpectators(center, false, false, 1, 3, 1, 1), HERO, RAT)
        check(Game.getSpectators(center, false, false, 0, 12, 0, 0), HERO, RAT, FAR)
        -- The whole map, and a square and floor off the map.
        check(Game.getSpectators(center, false, false, 1e9, 1e9, 1e9, 1e9), HERO, RAT, FAR)
        check(Game.getSpectators({x = 50, y = 50, z = 255}, true))
        check(Game.getSpectators(center, false, false, -5, -5, -5, -5), HERO)
        ",
    );
}

#[test]
fn world_reads_match_the_world() {
    let mut world = minimal_world();
    insert_spectator_player(&mut world, ConnId(1), test_player("Hero", POS));
    insert_monster(&mut world, "Rat", Position::new(53, 50, 7), 100);
    insert_monster(&mut world, "Rat", Position::new(54, 50, 7), 100);
    insert_npc(&mut world, "Sam", Position::new(55, 50, 7), 100);
    for (id, name) in [(9, "Venore"), (3, "Carlin")] {
        world.map.towns.insert(
            id,
            TownData {
                id,
                name: name.into(),
                temple_position: POS,
            },
        );
    }
    world.map.waypoints.insert("Arena".into(), POS);
    run_script(
        &mut world,
        &[],
        r#"
        assert(Game.getPlayerCount() == 1 and Game.getMonsterCount() == 2)
        assert(Game.getNpcCount() == 1)
        local towns = Game.getTowns()
        assert(#towns == 3 and towns[1]:getId() == 1 and towns[2]:getName() == "Carlin")
        assert(towns[3]:getId() == 9)
        assert(Game.getGameState() == GAME_STATE_NORMAL)
        local arena = Game.getWaypointPositionByName("Arena")
        assert(arena.x == 50 and arena.y == 50 and arena.z == 7)
        assert(Game.getWaypointPositionByName("Nowhere") == nil)
        "#,
    );
    world.game_state = GameState::Closed;
    run_script(
        &mut world,
        &[],
        "assert(Game.getGameState() == GAME_STATE_CLOSED)",
    );
}

#[test]
fn monster_and_npc_constructors_check_the_kind() {
    let mut world = minimal_world();
    let hero = insert_spectator_player(&mut world, ConnId(1), test_player("Hero", POS));
    let rat = insert_monster(&mut world, "Rat", Position::new(53, 50, 7), 100);
    let sam = insert_npc(&mut world, "Sam", Position::new(55, 50, 7), 100);
    let ids = [("HERO", hero), ("RAT", rat), ("SAM", sam)];
    run_script(
        &mut world,
        &ids,
        r#"
        assert(Monster(RAT):getId() == RAT and Monster("rat"):getId() == RAT)
        assert(Monster(Creature(RAT)):getId() == RAT)
        assert(Npc(SAM):getId() == SAM and Npc("SAM"):getId() == SAM)
        assert(Npc(Npc(SAM)):getId() == SAM and Npc(Creature(SAM)):getId() == SAM)
        for _, wrong in ipairs({HERO, SAM, "Hero", "Sam", 0, -1, 2 ^ 60, {}, true}) do
            assert(Monster(wrong) == nil)
        end
        assert(Monster(nil) == nil and Npc(nil) == nil)
        assert(Npc(RAT) == nil and Npc(HERO) == nil and Npc("Rat") == nil)

        local rat, hero = Monster(RAT), Player(HERO)
        local spawn = rat:getSpawnPosition()
        assert(spawn.x == 53 and spawn.y == 50 and spawn.z == 7)
        assert(rat:isIdle() == true)
        assert(hero:getSpawnPosition() == nil and hero:isIdle() == nil)
        assert(hero:canSee(rat:getPosition()) and not hero:canSee(Position(80, 50, 7)))
        "#,
    );
    world.creatures.monster_mut(rat).expect("rat").is_idle = false;
    run_script(&mut world, &ids, "assert(Monster(RAT):isIdle() == false)");
}

#[test]
fn party_loot_text_reaches_every_member_once() {
    let mut world = minimal_world();
    let [leader, member, guest] = [(1, "Leader"), (2, "Member"), (3, "Guest")].map(|(n, name)| {
        let pos = Position::new(50 + n, 50, 7);
        insert_spectator_player(&mut world, ConnId(u32::from(n)), test_player(name, pos))
    });
    let mut party = Party::new(5, leader);
    party.add_member(member);
    party.invited.push(guest);
    world.parties.insert(5, party);
    for cid in [leader, member] {
        world
            .creatures
            .player_mut(cid)
            .expect("player")
            .social
            .party_id = Some(5);
    }
    world.sessions.outgoing.clear();
    run_script(
        &mut world,
        &[("LEADER", leader), ("GUEST", guest)],
        r#"
        local party = Player(LEADER):getParty()
        assert(party:getMemberCount() == 2 and #party:getMembers() == 2)
        assert(party:getInviteeCount() == 1)
        assert(party:getInvitees()[1]:getId() == GUEST)
        party:broadcastPartyLoot("Loot of a rat: gold.")
        "#,
    );
    let texts = |conn| {
        world.sessions.outgoing.get(&ConnId(conn)).map_or(0, |out| {
            out.iter()
                .filter(|p| p.windows(13).any(|w| w == b"Loot of a rat"))
                .count()
        })
    };
    assert_eq!((texts(1), texts(2), texts(3)), (1, 1, 0));
}
