//! Depot cash helpers for house rent / auctions.
//! Corpus `CountMoney` / `DeleteMoney` / `DeleteCoins` on the house town depot
//! (`houses.c:652-686`), change from `CalculateChange` (`info.c:572`).

use std::collections::HashMap;

use tfs_rust_common::ItemTypeId;
use tfs_rust_db::ItemRecord;

use crate::depot_append::{depot_table_root_pid, prepend_offset_records};
use crate::formulas::DepotLockerStructure;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::player::inventory::money::{
    ITEM_CRYSTAL_COIN, ITEM_GOLD_COIN, ITEM_PLATINUM_COIN, calculate_change,
};
use crate::refused::LogRefused;

const GOLD_WORTH: u64 = 1;
const PLATINUM_WORTH: u64 = 100;
const CRYSTAL_WORTH: u64 = 10_000;

/// Coin stacks of each kind in a depot, then the per-kind deltas `CalculateChange`
/// leaves: positive coins to delete, negative coins to hand back as change.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Coins {
    gold: i64,
    platinum: i64,
    crystal: i64,
}

impl Coins {
    fn add(&mut self, item_type: ItemTypeId, count: i64) {
        match item_type {
            ITEM_GOLD_COIN => self.gold += count,
            ITEM_PLATINUM_COIN => self.platinum += count,
            ITEM_CRYSTAL_COIN => self.crystal += count,
            _ => {}
        }
    }

    fn worth(&self) -> u64 {
        let w = |n: i64, unit: u64| u64::try_from(n).unwrap_or(0).saturating_mul(unit);
        w(self.gold, GOLD_WORTH)
            .saturating_add(w(self.platinum, PLATINUM_WORTH))
            .saturating_add(w(self.crystal, CRYSTAL_WORTH))
    }

    /// `DeleteMoney` (`houses.c:674`): the deltas to apply for paying `amount`, or
    /// `None` when the depot holds too little (callers check `CountMoney` first).
    fn payment(self, amount: u64) -> Option<Self> {
        if self.worth() < amount {
            return None;
        }
        let amount = i32::try_from(amount).ok()?;
        let mut gold = i32::try_from(self.gold).ok()?;
        let mut platinum = i32::try_from(self.platinum).ok()?;
        let mut crystal = i32::try_from(self.crystal).ok()?;
        calculate_change(amount, &mut gold, &mut platinum, &mut crystal);
        Some(Self {
            gold: i64::from(gold),
            platinum: i64::from(platinum),
            crystal: i64::from(crystal),
        })
    }
}

/// `DeleteMoney` order: gold (delete or change), platinum (delete or change), crystal
/// (delete only; `CalculateChange` never gives crystal back).
fn payment_steps(delta: Coins) -> [(ItemTypeId, i64); 3] {
    [
        (ITEM_GOLD_COIN, delta.gold),
        (ITEM_PLATINUM_COIN, delta.platinum),
        (ITEM_CRYSTAL_COIN, delta.crystal),
    ]
}

/// The corpus `Con` for a house payment: the town depot locker (`FinishAuctions` /
/// `CollectRents` load the depot into a `DEPOT_LOCKER`); 1098 pays from the town chest.
fn town_depot_root(world: &mut GameWorld, cid: CreatureId, town_id: u32) -> Option<ItemId> {
    world.town_depot_insert_root(cid, town_id)
}

fn container_tree_coins(world: &GameWorld, root: ItemId) -> Coins {
    let mut coins = Coins::default();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if id != root
            && let Some(item) = world.items.get(id)
        {
            coins.add(item.item_type, i64::from(item.count));
        }
        if let Some(c) = world.container_registry.get(id) {
            stack.extend(c.items.iter().copied());
        }
    }
    coins
}

/// `CountMoney` over the house town depot of an online player.
pub fn player_town_depot_money(world: &mut GameWorld, cid: CreatureId, town_id: u32) -> u64 {
    let Some(root) = town_depot_root(world, cid, town_id) else {
        return 0;
    };
    container_tree_coins(world, root).worth()
}

/// `DeleteMoney` (`houses.c:674`) on the house town depot of an online player: coins
/// leave through `DeleteCoins`, change is created at the front of the depot.
/// Returns false, touching nothing, when the depot holds less than `amount`.
pub fn player_town_depot_delete_money(
    world: &mut GameWorld,
    cid: CreatureId,
    town_id: u32,
    amount: u64,
) -> bool {
    let Some(root) = town_depot_root(world, cid, town_id) else {
        return false;
    };
    let Some(delta) = container_tree_coins(world, root).payment(amount) else {
        return false;
    };
    for (coin, n) in payment_steps(delta) {
        if n > 0 {
            delete_coins(world, root, coin, n);
        } else if n < 0 {
            // `SetObject(Con, coin, 0)` + `ChangeObject(AMOUNT)`: a new stack at the
            // front, whatever the depot already holds.
            let count = u16::try_from(-n).unwrap_or(u16::MAX);
            let stack = world.items.insert(crate::item::Item::new(coin, count));
            world.house_add_item_to_town_depot(cid, town_id, stack);
        }
    }
    true
}

/// `DeleteCoins` (`houses.c:652`): take `amount` coins of `coin` depth first in
/// container order, cutting the first stack bigger than what is still owed.
fn delete_coins(world: &mut GameWorld, con: ItemId, coin: ItemTypeId, mut amount: i64) -> i64 {
    let mut idx = 0;
    while amount > 0 {
        let Some(id) = world
            .container_registry
            .get(con)
            .and_then(|c| c.items.get(idx).copied())
        else {
            break;
        };
        let Some(item) = world.items.get(id) else {
            idx += 1;
            continue;
        };
        if item.item_type == coin {
            let count = i64::from(item.count);
            let take = count.min(amount);
            amount -= take;
            let removed = world.container_remove_thing(con, id, take as u32);
            // A whole stack leaves the container, so the next one slides into `idx`.
            if take < count || removed.is_err() {
                removed.log_refused();
                idx += 1;
            }
            continue;
        }
        if world.container_registry.get(id).is_some() {
            amount = delete_coins(world, id, coin, amount);
        }
        idx += 1;
    }
    amount
}

/// Rows of the house town depot in `player_depotitems`, depth first in container order:
/// loose locker rows (772) before the chest, siblings by ascending sid (the order
/// `load_depot_table` rebuilds).
fn depot_rows_in_order(
    rows: &[ItemRecord],
    structure: DepotLockerStructure,
    town_id: u32,
) -> Vec<usize> {
    let mut children: HashMap<i32, Vec<usize>> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        children.entry(r.pid).or_default().push(i);
    }
    for list in children.values_mut() {
        list.sort_by_key(|&i| rows[i].sid);
    }
    let locker = depot_table_root_pid(structure, town_id);
    let chest = town_id as i32;
    // 1098 pays from the town chest alone: there the "locker" pid is the chest pid.
    let both = [locker, chest];
    let roots = if locker == chest {
        &both[1..]
    } else {
        &both[..]
    };
    let mut order = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for root in roots {
        stack.extend(children.get(root).into_iter().flatten().rev());
        while let Some(i) = stack.pop() {
            order.push(i);
            stack.extend(children.get(&rows[i].sid).into_iter().flatten().rev());
        }
    }
    order
}

fn depot_rows_coins(rows: &[ItemRecord], order: &[usize]) -> Coins {
    let mut coins = Coins::default();
    for &i in order {
        coins.add(
            ItemTypeId(rows[i].itemtype),
            i64::from(rows[i].count.max(0)),
        );
    }
    coins
}

/// `CountMoney` over the house town depot rows of an offline player.
pub fn depot_records_money(
    rows: &[ItemRecord],
    structure: DepotLockerStructure,
    town_id: u32,
) -> u64 {
    let order = depot_rows_in_order(rows, structure, town_id);
    depot_rows_coins(rows, &order).worth()
}

/// `DeleteMoney` (`houses.c:674`) on the house town depot rows of an offline player:
/// coins leave in `DeleteCoins` order, change rows go to the front of the depot, all
/// in `rows` so the caller saves them in one transaction. Returns false, touching
/// nothing, when the depot holds less than `amount`.
pub fn deduct_depot_records(
    rows: &mut Vec<ItemRecord>,
    structure: DepotLockerStructure,
    town_id: u32,
    amount: u64,
) -> bool {
    let order = depot_rows_in_order(rows, structure, town_id);
    let Some(delta) = depot_rows_coins(rows, &order).payment(amount) else {
        return false;
    };
    let mut deleted = vec![false; rows.len()];
    let mut change = Vec::new();
    for (coin, n) in payment_steps(delta) {
        if n < 0 {
            change.push((coin, -n));
            continue;
        }
        let mut owed = n;
        for &i in &order {
            if owed == 0 {
                break;
            }
            let row = &mut rows[i];
            if ItemTypeId(row.itemtype) != coin || deleted[i] {
                continue;
            }
            let count = i64::from(row.count.max(0));
            if count > owed {
                row.count = (count - owed) as i16;
                owed = 0;
            } else {
                owed -= count;
                deleted[i] = true;
            }
        }
    }
    let mut i = 0;
    rows.retain(|_| {
        i += 1;
        !deleted[i - 1]
    });
    let pid = depot_table_root_pid(structure, town_id);
    for (coin, count) in change {
        // Each change stack is created at the front, after the earlier one (`SetObject`
        // index 0): platinum change ends up above gold change.
        let stack = ItemRecord {
            pid,
            sid: 101,
            itemtype: coin.get(),
            count: count as i16,
            attributes: Vec::new(),
        };
        prepend_offset_records(rows, vec![stack]);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::depot_append::LOCKER_ROOT_PID_BASE;
    use crate::test_support::{insert_player, minimal_world, test_player};
    use std::sync::Arc;
    use tfs_rust_common::Position;

    const CLASSIC: DepotLockerStructure = DepotLockerStructure::ClassicDepotChest;
    const TOWN: u32 = 1;

    fn row(pid: i32, sid: i32, coin: ItemTypeId, count: i16) -> ItemRecord {
        ItemRecord {
            pid,
            sid,
            itemtype: coin.get(),
            count,
            attributes: Vec::new(),
        }
    }

    fn summary(rows: &[ItemRecord]) -> Vec<(i32, i32, u16, i16)> {
        rows.iter()
            .map(|r| (r.pid, r.sid, r.itemtype, r.count))
            .collect()
    }

    #[test]
    fn offline_crystal_pays_rent_with_change() {
        let mut rows = vec![row(TOWN as i32, 101, ITEM_CRYSTAL_COIN, 1)];
        assert_eq!(depot_records_money(&rows, CLASSIC, TOWN), 10_000);
        assert!(deduct_depot_records(&mut rows, CLASSIC, TOWN, 50));
        let locker = LOCKER_ROOT_PID_BASE + TOWN as i32;
        assert_eq!(
            summary(&rows),
            vec![
                (locker, 101, ITEM_PLATINUM_COIN.get(), 99),
                (locker, 102, ITEM_GOLD_COIN.get(), 50),
            ]
        );
        assert_eq!(depot_records_money(&rows, CLASSIC, TOWN), 9_950);
    }

    #[test]
    fn offline_exact_payment_leaves_no_change() {
        let mut rows = vec![
            row(TOWN as i32, 101, ITEM_GOLD_COIN, 50),
            row(TOWN as i32, 102, ITEM_PLATINUM_COIN, 2),
        ];
        assert!(deduct_depot_records(&mut rows, CLASSIC, TOWN, 150));
        assert_eq!(
            summary(&rows),
            vec![(TOWN as i32, 102, ITEM_PLATINUM_COIN.get(), 1)]
        );
        assert!(!deduct_depot_records(&mut rows, CLASSIC, TOWN, 101));
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn offline_auction_cost_takes_bid_plus_rent_from_house_town_only() {
        // Bid 25_000 + rent 1_500 out of three crystals; town 2 money is not touched.
        let mut rows = vec![
            row(TOWN as i32, 101, ITEM_CRYSTAL_COIN, 3),
            row(2, 102, ITEM_CRYSTAL_COIN, 5),
        ];
        assert_eq!(depot_records_money(&rows, CLASSIC, TOWN), 30_000);
        assert!(deduct_depot_records(&mut rows, CLASSIC, TOWN, 26_500));
        let locker = LOCKER_ROOT_PID_BASE + TOWN as i32;
        assert_eq!(
            summary(&rows),
            vec![
                (locker, 101, ITEM_PLATINUM_COIN.get(), 35),
                (2, 103, ITEM_CRYSTAL_COIN.get(), 5),
            ]
        );
        assert_eq!(depot_records_money(&rows, CLASSIC, TOWN), 3_500);
    }

    #[test]
    fn offline_coins_leave_depth_first_in_sid_order() {
        // Locker-loose gold first, then the chest: a bag (sid 102) before loose gold.
        let locker = LOCKER_ROOT_PID_BASE + TOWN as i32;
        let mut rows = vec![
            row(locker, 101, ITEM_GOLD_COIN, 10),
            ItemRecord {
                pid: TOWN as i32,
                sid: 102,
                itemtype: 1987,
                count: 1,
                attributes: Vec::new(),
            },
            row(102, 103, ITEM_GOLD_COIN, 30),
            row(TOWN as i32, 104, ITEM_GOLD_COIN, 40),
        ];
        assert!(deduct_depot_records(&mut rows, CLASSIC, TOWN, 25));
        assert_eq!(
            summary(&rows),
            vec![
                (TOWN as i32, 102, 1987, 1),
                (102, 103, ITEM_GOLD_COIN.get(), 15),
                (TOWN as i32, 104, ITEM_GOLD_COIN.get(), 40),
            ]
        );
    }

    fn coin_world() -> (GameWorld, CreatureId, ItemId) {
        let mut world = minimal_world();
        let mut items = HashMap::new();
        for coin in [ITEM_GOLD_COIN, ITEM_PLATINUM_COIN, ITEM_CRYSTAL_COIN] {
            let mut it = crate::test_support::pickup_item_type(coin);
            it.flags |= 1 << 7; // FLAG_STACKABLE
            items.insert(coin.get(), it);
        }
        world.items_db = Arc::new(tfs_rust_content::items::ItemDatabase {
            items: tfs_rust_content::items::key_by_item_type_id(items),
            client_to_server: HashMap::new(),
        });
        world.mechanics.profile.depot_locker_structure = CLASSIC;
        let cid = insert_player(&mut world, test_player("Owner", Position::new(50, 50, 7)));
        let chest = world
            .player_get_depot_chest(cid, TOWN, true)
            .expect("depot chest");
        (world, cid, chest)
    }

    fn put(world: &mut GameWorld, container: ItemId, coin: ItemTypeId, count: u16) {
        let id = world.items.insert(crate::item::Item::new(coin, count));
        super::super::ownership::add_to_container_front(world, container, id);
    }

    /// `(type, count)` of each depot stack, depth first in container order.
    fn depot_stacks(world: &mut GameWorld, cid: CreatureId) -> Vec<(ItemTypeId, u16)> {
        let root = town_depot_root(world, cid, TOWN).expect("depot root");
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if let Some(c) = world.container_registry.get(id) {
                stack.extend(c.items.iter().rev().copied());
            }
            if id != root
                && let Some(item) = world.items.get(id)
                && world.container_registry.get(id).is_none()
            {
                out.push((item.item_type, item.count));
            }
        }
        out
    }

    #[test]
    fn online_crystal_pays_rent_with_change() {
        let (mut world, cid, chest) = coin_world();
        put(&mut world, chest, ITEM_CRYSTAL_COIN, 1);
        assert_eq!(player_town_depot_money(&mut world, cid, TOWN), 10_000);
        assert!(player_town_depot_delete_money(&mut world, cid, TOWN, 50));
        assert_eq!(
            depot_stacks(&mut world, cid),
            vec![(ITEM_PLATINUM_COIN, 99), (ITEM_GOLD_COIN, 50)]
        );
        assert_eq!(player_town_depot_money(&mut world, cid, TOWN), 9_950);
    }

    #[test]
    fn online_exact_payment_and_shortfall() {
        let (mut world, cid, chest) = coin_world();
        put(&mut world, chest, ITEM_PLATINUM_COIN, 2);
        put(&mut world, chest, ITEM_GOLD_COIN, 50);
        assert!(!player_town_depot_delete_money(&mut world, cid, TOWN, 251));
        assert!(player_town_depot_delete_money(&mut world, cid, TOWN, 150));
        assert_eq!(depot_stacks(&mut world, cid), vec![(ITEM_PLATINUM_COIN, 1)]);
    }

    #[test]
    fn online_auction_cost_bid_plus_rent() {
        let (mut world, cid, chest) = coin_world();
        put(&mut world, chest, ITEM_CRYSTAL_COIN, 3);
        assert!(player_town_depot_delete_money(
            &mut world,
            cid,
            TOWN,
            25_000 + 1_500
        ));
        assert_eq!(
            depot_stacks(&mut world, cid),
            vec![(ITEM_PLATINUM_COIN, 35)]
        );
    }
}
