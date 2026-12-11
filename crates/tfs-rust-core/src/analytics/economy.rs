//! Economy facts for the dashboard: gold NPCs give and take, gold rolled into monster
//! loot, and items changing owner in a player trade.
//!
//! Read-only observers of what the game already did. 772 logged the NPC part itself:
//! `TNPC::GiveMoney` / `TNPC::GetMoney` (`crnonpl.c`) write `Log("npc", …)`.

use tfs_rust_common::ItemTypeId;
use tfs_rust_db::analytics::{GoldFlowRow, ItemTransferRow, TransferKind};

use super::{AnalyticsEvent, clamp_u32, unix_now};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::player::inventory::money::{ITEM_CRYSTAL_COIN, ITEM_GOLD_COIN, ITEM_PLATINUM_COIN};

/// Items looked at inside one traded item before the summary stops counting.
const MAX_SUMMARY_ITEMS: usize = 4_096;

/// Gold value of one coin of `item_type`, or 0 when it is not a coin.
pub(crate) fn coin_worth(item_type: ItemTypeId) -> u64 {
    if item_type == ITEM_GOLD_COIN {
        1
    } else if item_type == ITEM_PLATINUM_COIN {
        100
    } else if item_type == ITEM_CRYSTAL_COIN {
        10_000
    } else {
        0
    }
}

/// What one traded item is, for the transfer row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ItemSummary {
    pub item_type: u16,
    pub count: u32,
    pub contained_items: u32,
    pub coin_value: u64,
}

/// The two sides of a player trade, read before the items move.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TradeSnapshot {
    a: (u32, u32),
    b: (u32, u32),
    item_a: ItemSummary,
    item_b: ItemSummary,
}

/// Gold an NPC or script gave to (`amount > 0`) or took from (`amount < 0`) a player.
pub(crate) fn record_gold(world: &mut GameWorld, cid: CreatureId, amount: i64) {
    if !world.analytics.is_enabled() || amount == 0 {
        return;
    }
    let Some(player) = world.creatures.player(cid) else {
        return;
    };
    let row = GoldFlowRow {
        time: unix_now(),
        account_id: player.account_id,
        player_id: player.guid.get(),
        amount,
    };
    world.analytics.emit(AnalyticsEvent::Gold(row));
}

/// Count gold rolled into a monster's loot. Added to the next window's economy sample.
pub(crate) fn note_loot_coins(world: &mut GameWorld, item_type: ItemTypeId, count: u32) {
    let worth = coin_worth(item_type);
    if worth == 0 || !world.analytics.is_enabled() {
        return;
    }
    world.analytics.loot_gold = world
        .analytics
        .loot_gold
        .saturating_add(worth.saturating_mul(u64::from(count)));
}

/// Summarise `root` and everything inside it (bounded walk, no recursion).
pub(crate) fn summarize_item(world: &GameWorld, root: ItemId) -> Option<ItemSummary> {
    let item = world.items.get(root)?;
    let mut summary = ItemSummary {
        item_type: item.item_type.0,
        count: u32::from(item.count.max(1)),
        contained_items: 0,
        coin_value: coin_worth(item.item_type).saturating_mul(u64::from(item.count.max(1))),
    };
    let mut pending = vec![root];
    let mut seen = 0usize;
    while let Some(id) = pending.pop() {
        let Some(container) = world.container_registry.get(id) else {
            continue;
        };
        for &child in &container.items {
            seen += 1;
            if seen > MAX_SUMMARY_ITEMS {
                return Some(summary);
            }
            summary.contained_items += 1;
            if let Some(inner) = world.items.get(child) {
                let worth = coin_worth(inner.item_type);
                summary.coin_value = summary
                    .coin_value
                    .saturating_add(worth.saturating_mul(u64::from(inner.count.max(1))));
            }
            pending.push(child);
        }
    }
    Some(summary)
}

/// Read both sides of a trade that is about to complete. `None` when analytics is off.
pub(crate) fn snapshot_trade(
    world: &GameWorld,
    a: CreatureId,
    b: CreatureId,
    item_a: ItemId,
    item_b: ItemId,
) -> Option<TradeSnapshot> {
    if !world.analytics.is_enabled() {
        return None;
    }
    let ids = |cid| {
        world
            .creatures
            .player(cid)
            .map(|p| (p.account_id, p.guid.get()))
    };
    Some(TradeSnapshot {
        a: ids(a)?,
        b: ids(b)?,
        item_a: summarize_item(world, item_a)?,
        item_b: summarize_item(world, item_b)?,
    })
}

/// Record a completed trade: one row per item, from its old owner to its new one.
pub(crate) fn record_trade(world: &mut GameWorld, snapshot: Option<TradeSnapshot>) {
    let Some(s) = snapshot else {
        return;
    };
    let time = unix_now();
    for (from, to, item) in [(s.a, s.b, s.item_a), (s.b, s.a, s.item_b)] {
        let row = ItemTransferRow {
            time,
            kind: TransferKind::PlayerTrade,
            from_account: from.0,
            from_player: from.1,
            to_account: to.0,
            to_player: to.1,
            item_type: item.item_type,
            count: clamp_u32(item.count),
            contained_items: item.contained_items,
            coin_value: item.coin_value,
        };
        world.analytics.emit(AnalyticsEvent::Transfer(row));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analytics::Analytics;
    use crate::test_world::support::{insert_player, minimal_world, test_player};
    use tfs_rust_common::position::Position;

    #[test]
    fn coins_have_their_gold_value_and_other_items_none() {
        assert_eq!(coin_worth(ITEM_GOLD_COIN), 1);
        assert_eq!(coin_worth(ITEM_PLATINUM_COIN), 100);
        assert_eq!(coin_worth(ITEM_CRYSTAL_COIN), 10_000);
        assert_eq!(coin_worth(ItemTypeId(2854)), 0);
    }

    #[test]
    fn npc_gold_is_recorded_with_its_sign_and_owner() {
        let mut world = minimal_world();
        let (analytics, mut rx) = Analytics::channel(8);
        world.analytics = analytics;
        let mut player = test_player("Trader", Position::new(100, 100, 7));
        player.account_id = 9;
        let guid = player.guid.get();
        let cid = insert_player(&mut world, player);

        record_gold(&mut world, cid, -250);
        record_gold(&mut world, cid, 0);

        let Ok(AnalyticsEvent::Gold(row)) = rx.try_recv() else {
            panic!("expected a gold event");
        };
        assert_eq!((row.account_id, row.player_id, row.amount), (9, guid, -250));
        assert!(rx.try_recv().is_err(), "a zero amount records nothing");
    }

    #[test]
    fn loot_coins_add_up_until_the_window_sample_takes_them() {
        let mut world = minimal_world();
        let (analytics, mut rx) = Analytics::channel(8);
        world.analytics = analytics;

        note_loot_coins(&mut world, ITEM_GOLD_COIN, 30);
        note_loot_coins(&mut world, ITEM_PLATINUM_COIN, 2);
        note_loot_coins(&mut world, ItemTypeId(2854), 5);
        assert_eq!(world.analytics.loot_gold, 230);

        crate::analytics::record_window(&mut world, std::time::Instant::now());
        let mut economy = None;
        while let Ok(event) = rx.try_recv() {
            if let AnalyticsEvent::Economy(row) = event {
                economy = Some(row);
            }
        }
        assert_eq!(economy.map(|r| r.loot_gold), Some(230));
        assert_eq!(world.analytics.loot_gold, 0);
    }
}
