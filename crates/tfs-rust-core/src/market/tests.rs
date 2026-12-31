use std::sync::Arc;

use tfs_rust_common::{ConnId, ItemTypeId, PlayerGuid, Position};
use tfs_rust_net::outgoing_market::MARKET_OWN_HISTORY;

use super::*;
use crate::test_world::support::{
    insert_spectator_player, minimal_world, pickup_item_type, test_player,
};

const SWORD: u16 = 3264;

fn market_world() -> GameWorld {
    let mut w = minimal_world();
    let items = &mut Arc::make_mut(&mut w.items_db).items;
    items.insert(ItemTypeId(SWORD), pickup_item_type(ItemTypeId(SWORD)));
    let dir = std::env::temp_dir().join(format!(
        "market-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&dir).expect("folder");
    let file = dir.join("market.ron");
    std::fs::write(&file, format!("Market(wares: [{SWORD}], counts_as: [])")).expect("file");
    w.market.wares = Arc::new(MarketWares::load(&file).expect("wares"));
    w.market.book.duration = 1000;
    std::fs::remove_dir_all(&dir).expect("folder");
    w
}

fn trader(w: &mut GameWorld, n: u32, balance: u64) -> CreatureId {
    let mut p = test_player(&format!("Trader {n}"), Position::new(100, 100, 7));
    p.guid = PlayerGuid::new(n);
    p.account_id = n;
    p.economy.balance = balance;
    p.premium_ends_at = u32::MAX;
    let cid = insert_spectator_player(w, ConnId(n), p);
    w.player_by_guid.insert(PlayerGuid::new(n), cid);
    w.player_enter_market(cid);
    cid
}

fn store(w: &mut GameWorld, cid: CreatureId, item: Item) -> ItemId {
    let chest = w.player_get_depot_chest(cid, 1, true).expect("chest");
    let id = w.items.insert(item);
    crate::house::add_to_container_front(w, chest, id);
    id
}

fn balance(w: &GameWorld, cid: CreatureId) -> u64 {
    w.creatures.player(cid).expect("player").economy.balance
}

fn inbox(w: &GameWorld, cid: CreatureId) -> usize {
    let root = w.creatures.player(cid).and_then(|p| p.inbox_root);
    root.and_then(|r| w.container_registry.get(r))
        .map_or(0, |c| c.items.len())
}

fn only_offer(w: &GameWorld) -> (u32, u16, u16) {
    let mut all = w.market.book.offers_for(SWORD, Side::Buy);
    all.extend(w.market.book.offers_for(SWORD, Side::Sell));
    assert_eq!(all.len(), 1);
    (all[0].ends, all[0].counter, all[0].amount)
}

#[test]
fn the_fee_is_one_percent_between_20_and_1000() {
    assert_eq!((fee(1), fee(2001), fee(1_000_000)), (20, 21, 1000));
}

#[test]
fn an_offer_to_sell_is_taken_in_parts() {
    let mut w = market_world();
    let seller = trader(&mut w, 1, 100);
    let buyer = trader(&mut w, 2, 500);
    for _ in 0..3 {
        store(&mut w, seller, Item::new_single(SWORD));
    }
    // One with a text on it is no ware.
    let mut marked = Item::new_single(SWORD);
    marked.set_text("mine");
    store(&mut w, seller, marked);
    w.player_create_market_offer(seller, 1, SWORD, 4, 100, false);
    assert!(w.market.book.offers_for(SWORD, Side::Sell).is_empty());
    assert_eq!(balance(&w, seller), 100, "nothing is paid for nothing");

    w.player_create_market_offer(seller, 1, SWORD, 3, 100, false);
    assert_eq!(balance(&w, seller), 80);
    assert_eq!(w.market_goods(seller).len(), 0);

    let (ends, counter, _) = only_offer(&w);
    w.player_accept_market_offer(seller, ends, counter, 1);
    assert_eq!(only_offer(&w).2, 3, "not by its own account");
    w.player_accept_market_offer(buyer, ends, counter, 2);
    assert_eq!((balance(&w, buyer), balance(&w, seller)), (300, 280));
    assert_eq!(inbox(&w, buyer), 2);
    assert_eq!(only_offer(&w).2, 1);
    w.player_accept_market_offer(buyer, ends, counter, 2);
    assert_eq!(only_offer(&w).2, 1, "more than there is");
    assert_eq!(w.market.book.days_of(SWORD, Side::Sell)[0].highest, 100);
    // Bought goods can be sold again from the inbox.
    assert_eq!(w.market_goods(buyer).len(), 2);
}

#[test]
fn an_offer_to_buy_holds_the_money() {
    let mut w = market_world();
    let buyer = trader(&mut w, 1, 1020);
    let seller = trader(&mut w, 2, 0);
    w.player_create_market_offer(buyer, 0, SWORD, 2, 500, true);
    assert_eq!(balance(&w, buyer), 0);
    let shown = w.market.book.offers_for(SWORD, Side::Buy);
    assert_eq!(shown[0].player_name.as_deref(), Some("Anonymous"));
    let (ends, counter, _) = only_offer(&w);
    w.player_accept_market_offer(seller, ends, counter, 1);
    assert_eq!(balance(&w, seller), 0, "nothing to sell");
    store(&mut w, seller, Item::new_single(SWORD));
    w.player_accept_market_offer(seller, ends, counter, 1);
    assert_eq!((balance(&w, seller), inbox(&w, buyer)), (500, 1));
    w.player_cancel_market_offer(seller, ends, counter);
    assert_eq!(only_offer(&w).2, 1, "only the owner cancels");
    w.player_cancel_market_offer(buyer, ends, counter);
    assert_eq!(balance(&w, buyer), 500);
    let history = w.market.book.own_history(PlayerGuid::new(1), Side::Buy);
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].state, Some(MarketOfferState::Cancelled as u8));
    w.player_browse_market(buyer, MARKET_OWN_HISTORY);
}

/// The owner is gone when the time is over: the goods wait for the next login.
#[test]
fn an_expired_offer_goes_back_to_an_owner_who_is_offline() {
    let mut w = market_world();
    let seller = trader(&mut w, 1, 100);
    for _ in 0..3 {
        store(&mut w, seller, Item::new_single(SWORD));
    }
    w.player_create_market_offer(seller, 1, SWORD, 3, 1, false);
    assert_eq!(only_offer(&w).2, 3);
    w.player_by_guid.remove(&PlayerGuid::new(1));
    w.market.book.duration = 0;
    w.tick_market();
    assert!(w.market.book.offers_for(SWORD, Side::Sell).is_empty());
    let mut loaded = crate::mail::tests::stub_loaded(1);
    w.apply_outbox_to_loaded(PlayerGuid::new(1), &mut loaded);
    assert!(loaded.items.depot.is_empty());
    let sent: Vec<u16> = loaded.items.inbox.iter().map(|r| r.itemtype).collect();
    assert_eq!(sent, [SWORD; 3]);
}

#[test]
fn nobody_trades_without_the_window() {
    let mut w = market_world();
    let buyer = trader(&mut w, 1, 1020);
    w.player_leave_market(buyer);
    w.player_create_market_offer(buyer, 0, SWORD, 1, 500, false);
    assert_eq!(balance(&w, buyer), 1020);
}
