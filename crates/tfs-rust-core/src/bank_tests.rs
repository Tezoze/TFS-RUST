//! Bank accounts: deposit, withdraw, transfer and change, with the 8.40 and 8.60 rules.

use std::collections::HashMap;
use std::sync::Arc;

use tfs_rust_common::{ItemTypeId, PlayerGuid, Position};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::otb::ItemType;
use tfs_rust_lua::BankRequest;

use crate::container::Container;
use crate::formulas::BankRules;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::item::Item;
use crate::player::inventory::money::{ITEM_CRYSTAL_COIN, ITEM_GOLD_COIN, ITEM_PLATINUM_COIN};
use crate::test_support::{
    ensure_walkable_tile, insert_npc, insert_player, minimal_world, test_player,
};

const BAG: u16 = 1987;
const KNIGHT: i32 = 4;

fn coin(id: ItemTypeId) -> ItemType {
    let mut it = crate::test_support::pickup_item_type(id);
    it.flags |= 1 << 7; // FLAG_STACKABLE
    it.weight = 10; // 0.10 oz
    it
}

/// A world with coins and a bag, on the 8.60 bank rules.
fn world_860() -> GameWorld {
    let mut world = minimal_world();
    let mut items = HashMap::new();
    items.insert(BAG, crate::test_support::bag_item_type(ItemTypeId(BAG)));
    for id in [ITEM_GOLD_COIN, ITEM_PLATINUM_COIN, ITEM_CRYSTAL_COIN] {
        items.insert(id.get(), coin(id));
    }
    world.items_db = Arc::new(ItemDatabase {
        items: tfs_rust_content::items::key_by_item_type_id(items),
        client_to_server: HashMap::new(),
    });
    world.mechanics.profile.bank = BankRules::for_version(860);
    world
}

/// An online character with a backpack, `guid` and `vocation`.
fn add_player(world: &mut GameWorld, name: &str, guid: u32, vocation: i32) -> CreatureId {
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let mut p = test_player(name, pos);
    p.guid = PlayerGuid::new(guid);
    p.vocation_id = vocation;
    p.capacity = 40_000;
    let cid = insert_player(world, p);
    world.player_by_name.insert(name.to_string(), cid);
    world.player_by_guid.insert(PlayerGuid::new(guid), cid);
    let bag = world.items.insert(Item::new_single(BAG));
    world.container_registry.register(Container::new(bag, 20));
    if let Some(p) = world.creatures.player_mut(cid) {
        p.equipment_slots[2] = Some(bag);
    }
    cid
}

fn id(cid: CreatureId) -> u64 {
    GameWorld::creature_to_script_id(cid)
}

fn balance(world: &GameWorld, cid: CreatureId) -> u64 {
    world.creatures.player(cid).expect("player").economy.balance
}

fn set_balance(world: &mut GameWorld, cid: CreatureId, value: u64) {
    world
        .creatures
        .player_mut(cid)
        .expect("player")
        .economy
        .balance = value;
}

fn bank(world: &mut GameWorld, cid: CreatureId, request: BankRequest) -> &'static str {
    world.player_bank_u64(id(cid), request).expect("bank")
}

fn transfer(name: &str, amount: u64) -> BankRequest {
    BankRequest::Transfer {
        name: name.into(),
        amount,
        npc: None,
        done: String::new(),
        failed: String::new(),
        junior: String::new(),
    }
}

#[test]
fn deposit_moves_coins_into_the_account() {
    let mut world = world_860();
    let p = add_player(&mut world, "Hero", 1, KNIGHT);
    world.player_create_money(p, 1_250).expect("coins");
    assert_eq!(
        bank(&mut world, p, BankRequest::Deposit { amount: 0 }),
        "zero"
    );
    assert_eq!(
        bank(&mut world, p, BankRequest::Deposit { amount: 2_000 }),
        "money"
    );
    assert_eq!(
        bank(&mut world, p, BankRequest::Deposit { amount: 1_250 }),
        "ok"
    );
    assert_eq!(balance(&world, p), 1_250);
    assert_eq!(world.player_count_money(p), 0);
}

/// 8.40: a character without a vocation keeps at most 1000 gold in the bank.
#[test]
fn junior_accounts_hold_at_most_1000_gold() {
    let mut world = world_860();
    let p = add_player(&mut world, "Rookie", 1, 0);
    world.player_create_money(p, 1_500).expect("coins");
    assert_eq!(
        bank(&mut world, p, BankRequest::Deposit { amount: 1_001 }),
        "limit"
    );
    assert_eq!(
        bank(&mut world, p, BankRequest::Deposit { amount: 1_000 }),
        "ok"
    );
    assert_eq!(
        bank(&mut world, p, BankRequest::Deposit { amount: 1 }),
        "limit"
    );
    assert_eq!(balance(&world, p), 1_000);

    // 8.0 has no limit.
    world.mechanics.profile.bank = BankRules::for_version(800);
    assert_eq!(
        bank(&mut world, p, BankRequest::Deposit { amount: 500 }),
        "ok"
    );
    assert_eq!(balance(&world, p), 1_500);
}

#[test]
fn withdraw_pays_out_coins() {
    let mut world = world_860();
    let p = add_player(&mut world, "Hero", 1, KNIGHT);
    set_balance(&mut world, p, 12_345);
    assert_eq!(
        bank(&mut world, p, BankRequest::Withdraw { amount: 0 }),
        "zero"
    );
    assert_eq!(
        bank(&mut world, p, BankRequest::Withdraw { amount: 12_346 }),
        "balance"
    );
    assert_eq!(balance(&world, p), 12_345);
    assert_eq!(
        bank(&mut world, p, BankRequest::Withdraw { amount: 12_345 }),
        "ok"
    );
    assert_eq!(balance(&world, p), 0);
    assert_eq!(world.player_count_money(p), 12_345);
    assert_eq!(
        world.player_get_item_type_count(p, ITEM_CRYSTAL_COIN, -1),
        1
    );
}

/// 8.60: no payout the player cannot carry; 8.0 pays out regardless.
#[test]
fn withdraw_needs_capacity_on_860_only() {
    let mut world = world_860();
    let p = add_player(&mut world, "Hero", 1, KNIGHT);
    set_balance(&mut world, p, 500);
    world.creatures.player_mut(p).expect("player").capacity = 0;
    assert_eq!(
        bank(&mut world, p, BankRequest::Withdraw { amount: 500 }),
        "capacity"
    );
    assert_eq!(balance(&world, p), 500, "nothing taken from the account");
    assert_eq!(world.player_count_money(p), 0);

    world.mechanics.profile.bank = BankRules::for_version(800);
    assert_eq!(
        bank(&mut world, p, BankRequest::Withdraw { amount: 500 }),
        "ok"
    );
    assert_eq!(balance(&world, p), 0);
}

#[test]
fn transfer_to_an_online_character() {
    let mut world = world_860();
    let a = add_player(&mut world, "Alice", 1, KNIGHT);
    let b = add_player(&mut world, "Bob", 2, KNIGHT);
    set_balance(&mut world, a, 1_000);
    assert_eq!(bank(&mut world, a, transfer("bob", 0)), "zero");
    assert_eq!(bank(&mut world, a, transfer("bob", 1_001)), "balance");
    assert_eq!(bank(&mut world, a, transfer("ALICE", 10)), "self");
    assert_eq!(bank(&mut world, a, transfer("bob", 400)), "ok");
    assert_eq!(balance(&world, a), 600);
    assert_eq!(balance(&world, b), 400);
}

/// Rookgaard sends no gold, and mainland sends none to Rookgaard.
#[test]
fn junior_accounts_neither_send_nor_receive_transfers() {
    let mut world = world_860();
    let main = add_player(&mut world, "Alice", 1, KNIGHT);
    let rook = add_player(&mut world, "Rookie", 2, 0);
    set_balance(&mut world, main, 100);
    set_balance(&mut world, rook, 100);
    assert_eq!(bank(&mut world, rook, transfer("Alice", 50)), "junior");
    assert_eq!(bank(&mut world, main, transfer("Rookie", 50)), "target");
    assert_eq!(balance(&world, main), 100);
    assert_eq!(balance(&world, rook), 100);
}

#[test]
fn transfer_to_an_offline_character_is_paid_after_the_lookup() {
    let mut world = world_860();
    let a = add_player(&mut world, "Alice", 1, KNIGHT);
    set_balance(&mut world, a, 1_000);
    assert_eq!(bank(&mut world, a, transfer("Carol", 300)), "pending");
    assert_eq!(balance(&world, a), 700, "taken while the lookup runs");
    let request = *world.bank.lookups.keys().next().expect("lookup");

    world.apply_bank_target_lookup_finished(
        request,
        Some((PlayerGuid::new(9), "Carol".into(), KNIGHT)),
    );
    assert!(world.bank.lookups.is_empty());
    // No database in tests: the credit waits, and Carol's next login adds it.
    let credit = world.bank.credits[&PlayerGuid::new(9)];
    assert_eq!(credit.queued, 300);
    let mut loaded = crate::mail::tests::stub_loaded(9);
    loaded.player.balance = 50;
    world.apply_bank_credits_to_loaded(PlayerGuid::new(9), &mut loaded);
    assert_eq!(loaded.player.balance, 350);
    assert!(world.bank.credits.is_empty());
}

/// A shutdown during the lookup neither loses the gold nor starts a write it would not
/// wait for: the gold goes back to the sender, or waits as a credit for the shutdown write.
#[test]
fn a_shutdown_settles_transfers_still_looking_up() {
    let mut world = world_860();
    let a = add_player(&mut world, "Alice", 1, KNIGHT);
    set_balance(&mut world, a, 1_000);
    assert_eq!(bank(&mut world, a, transfer("Carol", 300)), "pending");
    assert_eq!(bank(&mut world, a, transfer("Dave", 200)), "pending");
    assert_eq!(balance(&world, a), 500);
    let mut lookups: Vec<_> = world.bank.lookups.drain().collect();
    lookups.sort_by_key(|(r, _)| *r);
    // Carol was not found: Alice gets her 300 back.
    world.settle_shutdown_lookup(&lookups[0].1, None);
    assert_eq!(balance(&world, a), 800);
    // Dave is offline: his 200 waits for the shutdown write.
    world.settle_shutdown_lookup(&lookups[1].1, Some((PlayerGuid::new(9), KNIGHT)));
    let credit = world.bank.credits[&PlayerGuid::new(9)];
    assert_eq!((credit.queued, credit.in_flight), (200, 0));
}

#[test]
fn transfer_to_a_missing_or_junior_character_comes_back() {
    let mut world = world_860();
    let a = add_player(&mut world, "Alice", 1, KNIGHT);
    let npc = insert_npc(&mut world, "Suzy", Position::new(101, 100, 7), 100);
    set_balance(&mut world, a, 1_000);

    let request = BankRequest::Transfer {
        name: "Nobody".into(),
        amount: 300,
        npc: Some(id(npc)),
        done: "done".into(),
        failed: "This player does not exist.".into(),
        junior: "junior".into(),
    };
    assert_eq!(bank(&mut world, a, request), "pending");
    let r = *world.bank.lookups.keys().next().expect("lookup");
    world.apply_bank_target_lookup_finished(r, None);
    assert_eq!(balance(&world, a), 1_000, "refunded");
    assert!(world.bank.credits.is_empty());

    assert_eq!(bank(&mut world, a, transfer("Rookie", 200)), "pending");
    let r = *world.bank.lookups.keys().next().expect("lookup");
    world.apply_bank_target_lookup_finished(r, Some((PlayerGuid::new(5), "Rookie".into(), 0)));
    assert_eq!(balance(&world, a), 1_000, "no gold to Rookgaard");
}

/// A credit whose write is running holds the login, which loads again after the write.
#[test]
fn a_login_waits_for_a_credit_being_written() {
    let mut world = world_860();
    let guid = PlayerGuid::new(9);
    world.bank.credits.insert(
        guid,
        crate::bank::BankCredit {
            in_flight: 300,
            ..Default::default()
        },
    );
    assert!(world.bank_login_should_defer(guid));
    world.apply_bank_credit_finished(guid, true);
    assert!(!world.bank_login_should_defer(guid));
    assert!(world.bank.credits.is_empty(), "the database holds it now");

    world.bank.credits.insert(
        guid,
        crate::bank::BankCredit {
            in_flight: 300,
            ..Default::default()
        },
    );
    world.apply_bank_credit_finished(guid, false);
    assert_eq!(world.bank.credits[&guid].queued, 300, "kept for a retry");
}

#[test]
fn change_swaps_coins_of_equal_worth() {
    let mut world = world_860();
    let p = add_player(&mut world, "Hero", 1, KNIGHT);
    world
        .player_add_item_count(p, ITEM_GOLD_COIN, 250, -1)
        .expect("gold");
    let change = |from: ItemTypeId, to: ItemTypeId, count| BankRequest::Change {
        from: from.get(),
        to: to.get(),
        count,
    };
    assert_eq!(
        bank(&mut world, p, change(ITEM_GOLD_COIN, ITEM_PLATINUM_COIN, 3)),
        "money"
    );
    assert_eq!(
        bank(&mut world, p, change(ITEM_GOLD_COIN, ITEM_PLATINUM_COIN, 2)),
        "ok"
    );
    assert_eq!(world.player_get_item_type_count(p, ITEM_GOLD_COIN, -1), 50);
    assert_eq!(
        world.player_get_item_type_count(p, ITEM_PLATINUM_COIN, -1),
        2
    );
    assert_eq!(
        bank(
            &mut world,
            p,
            change(ITEM_PLATINUM_COIN, ITEM_GOLD_COIN, 100)
        ),
        "ok"
    );
    assert_eq!(
        world.player_get_item_type_count(p, ITEM_PLATINUM_COIN, -1),
        1
    );
    assert_eq!(world.player_count_money(p), 250);
}

/// The balance goes into the save row and comes back from the loaded row.
#[test]
fn the_balance_is_saved_and_loaded() {
    let mut world = world_860();
    let p = add_player(&mut world, "Hero", 1, KNIGHT);
    set_balance(&mut world, p, 987_654);
    let save = world.build_player_save_data(p).expect("save");
    assert_eq!(save.player.balance, 987_654);

    let mut loaded = crate::mail::tests::stub_loaded(1);
    loaded.player.balance = 987_654;
    let player = crate::login::player_from_loaded(
        loaded,
        world.mechanics.profile.step_speed,
        &world.vocations,
        &world.groups,
    );
    assert_eq!(player.economy.balance, 987_654);
}

/// Talk to the real 8.60 Suzy (`data/versions/860`) through the Lua runtime.
mod dialogue_860 {
    use std::rc::Rc;

    use tfs_rust_common::{DataPaths, ProtocolVersion};
    use tfs_rust_lua::{LuaRuntime, MoveEventsRegistry};

    use super::*;
    use crate::lua::event_dispatcher::LuaEventDispatcher;
    use crate::npc::{DialogueEvent, DialogueTrace};

    fn suzy_world() -> (GameWorld, CreatureId, CreatureId) {
        crate::lua::scope::register_lua_mutation_hooks();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let items = ItemDatabase::load_version(&root, tfs_rust_common::ProtocolVersion::V860)
            .expect("items");
        let mut runtime = LuaRuntime::new().expect("runtime");
        runtime
            .set_data_paths(DataPaths::for_version(&root, ProtocolVersion::V860))
            .expect("paths");
        let db = runtime
            .load_npc_definitions(&root, &items)
            .expect("8.60 NPCs");
        let def = db.get_by_name("Suzy").expect("Suzy").id;
        let mut world = world_860();
        world.npcs_db = Arc::new(db);
        let player = add_player(&mut world, "Hero", 1, KNIGHT);
        let home = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, home, ItemTypeId(100));
        let npc = insert_npc(&mut world, "Suzy", home, 100);
        world.creatures.npc_mut(npc).expect("npc").definition = def;
        let lua = Rc::new(LuaEventDispatcher::new(
            runtime,
            MoveEventsRegistry::default(),
        ));
        world.events = lua as Rc<dyn crate::event_dispatcher::EventDispatcher>;
        (world, player, npc)
    }

    /// What Suzy answers to `text`.
    fn say(world: &mut GameWorld, npc: CreatureId, player: CreatureId, text: &str) -> String {
        let mut trace = DialogueTrace::default();
        world.npc_talk_stimulus(npc, player, text, &mut trace);
        crate::test_support::drain_todos_until_idle(world);
        trace
            .events
            .iter()
            .filter_map(|e| match e {
                DialogueEvent::Say { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn suzy_keeps_the_account_of_8_60() {
        let (mut world, p, npc) = suzy_world();
        world.player_create_money(p, 2_000).expect("coins");
        say(&mut world, npc, p, "hi");
        assert_eq!(
            say(&mut world, npc, p, "bank"),
            "We can change money for you. You can also access your bank account."
        );
        assert_eq!(
            say(&mut world, npc, p, "deposit 1500"),
            "Would you really like to deposit 1500 gold?"
        );
        assert!(
            say(&mut world, npc, p, "yes")
                .starts_with("Alright, we have added the amount of 1500 gold")
        );
        assert_eq!(balance(&world, p), 1_500);
        assert_eq!(
            say(&mut world, npc, p, "balance"),
            "Your account balance is 1500 gold."
        );

        // Amounts above the 500 of `%1` are read from the message.
        assert_eq!(
            say(&mut world, npc, p, "withdraw 1200"),
            "Are you sure you wish to withdraw 1200 gold from your bank account?"
        );
        say(&mut world, npc, p, "yes");
        assert_eq!(balance(&world, p), 300);
        assert_eq!(world.player_count_money(p), 1_700);

        // 8.60: no payout without capacity.
        world.creatures.player_mut(p).expect("player").capacity = 0;
        say(&mut world, npc, p, "withdraw 300");
        assert!(say(&mut world, npc, p, "yes").starts_with("Whoah, hold on"));
        assert_eq!(balance(&world, p), 300);

        // Transfer, name asked separately.
        let bob = add_player(&mut world, "Bob", 2, KNIGHT);
        assert_eq!(
            say(&mut world, npc, p, "transfer 200"),
            "Who would you like transfer 200 gold to?"
        );
        assert_eq!(
            say(&mut world, npc, p, "Bob"),
            "Would you really like to transfer 200 gold to Bob?"
        );
        assert_eq!(
            say(&mut world, npc, p, "yes"),
            "Very well. You have transferred 200 gold to Bob."
        );
        assert_eq!(balance(&world, p), 100);
        assert_eq!(balance(&world, bob), 200);

        // "no" cancels.
        say(&mut world, npc, p, "transfer 50 to Bob");
        assert_eq!(
            say(&mut world, npc, p, "no"),
            "As you wish. Is there something else I can do for you?"
        );
        assert_eq!(balance(&world, p), 100);
    }
}

/// The banker names a junior account instead of "does not exist" when the offline
/// character is on Rookgaard.
#[test]
fn an_offline_junior_target_gets_the_junior_answer() {
    use crate::bank::{TransferTexts, lookup_outcome};
    let texts = || TransferTexts {
        done: "done".into(),
        failed: "missing".into(),
        junior: "junior".into(),
    };
    let alice = PlayerGuid::new(1);
    let rookie = PlayerGuid::new(5);
    assert_eq!(
        lookup_outcome(Some((rookie, 0)), alice, texts()),
        (alice, "junior".into())
    );
    assert_eq!(
        lookup_outcome(Some((rookie, KNIGHT)), alice, texts()),
        (rookie, "done".into())
    );
    assert_eq!(
        lookup_outcome(None, alice, texts()),
        (alice, "missing".into())
    );
    assert_eq!(
        lookup_outcome(Some((alice, KNIGHT)), alice, texts()),
        (alice, "missing".into())
    );
    let old_script = TransferTexts {
        junior: String::new(),
        ..texts()
    };
    assert_eq!(
        lookup_outcome(Some((rookie, 0)), alice, old_script),
        (alice, "missing".into())
    );
}
