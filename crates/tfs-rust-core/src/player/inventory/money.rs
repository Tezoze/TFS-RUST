//! TFS-shaped money helpers with 772 denomination / change outcomes.
//!
//! Coin ids: gold `3031`×1, platinum `3035`×100, crystal `3043`×10000.
//! C++: `TNPC::GiveMoney` / `GetMoney` (`crnonpl.cc:1904-1934`),
//! `CalculateChange` (`info.cc:634-687`).

use tfs_rust_common::ItemTypeId;

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use tfs_rust_lua::ScriptResult;

/// Gold coin client id (former server 2148).
pub const ITEM_GOLD_COIN: ItemTypeId = ItemTypeId(3031);
/// Platinum coin client id (former server 2152).
pub const ITEM_PLATINUM_COIN: ItemTypeId = ItemTypeId(3035);
/// Crystal coin client id (former server 2160).
pub const ITEM_CRYSTAL_COIN: ItemTypeId = ItemTypeId(3043);

const GOLD_WORTH: u64 = 1;
const PLATINUM_WORTH: u64 = 100;
const CRYSTAL_WORTH: u64 = 10_000;

impl GameWorld {
    /// Total gold-equivalent of gold/platinum/crystal coins in inventory.
    pub fn player_count_money(&self, cid: CreatureId) -> u64 {
        let gold = u64::from(self.player_get_item_type_count(cid, ITEM_GOLD_COIN, -1));
        let plat = u64::from(self.player_get_item_type_count(cid, ITEM_PLATINUM_COIN, -1));
        let crystal = u64::from(self.player_get_item_type_count(cid, ITEM_CRYSTAL_COIN, -1));
        gold * GOLD_WORTH + plat * PLATINUM_WORTH + crystal * CRYSTAL_WORTH
    }

    /// 772 `TNPC::GiveMoney` — split amount into crystal/platinum/gold and add stacks.
    pub fn player_create_money(&mut self, cid: CreatureId, amount: i32) -> ScriptResult<()> {
        if amount <= 0 {
            return Ok(());
        }
        let amount = amount as u32;
        let crystal = amount / 10_000;
        let rem = amount % 10_000;
        let platinum = rem / 100;
        let gold = rem % 100;
        // `TNPC::GiveMoney` (`crnonpl.cc:1903-1910`): crystal, platinum, then gold.
        give_coins(self, cid, ITEM_CRYSTAL_COIN, crystal)?;
        give_coins(self, cid, ITEM_PLATINUM_COIN, platinum)?;
        give_coins(self, cid, ITEM_GOLD_COIN, gold)?;
        crate::analytics::economy::record_gold(self, cid, i64::from(amount));
        Ok(())
    }

    /// 772 `TNPC::GetMoney` — remove coins via [`calculate_change`], giving change when needed.
    pub fn player_delete_money(&mut self, cid: CreatureId, amount: i32) -> ScriptResult<()> {
        if amount <= 0 {
            return Ok(());
        }
        let amount = amount as u32;
        if self.player_count_money(cid) < u64::from(amount) {
            return Err(format!("insufficient money for {amount}").into());
        }
        let mut gold = self.player_get_item_type_count(cid, ITEM_GOLD_COIN, -1) as i32;
        let mut platinum = self.player_get_item_type_count(cid, ITEM_PLATINUM_COIN, -1) as i32;
        let mut crystal = self.player_get_item_type_count(cid, ITEM_CRYSTAL_COIN, -1) as i32;
        calculate_change(amount as i32, &mut gold, &mut platinum, &mut crystal);

        // 7.72 `TNPC::GetMoney` (`crnonpl.c`) takes every payment first (gold, platinum,
        // crystal) and only then gives the change (gold, platinum). fusion32 interleaved
        // them per coin type.
        for (item_id, delta) in [
            (ITEM_GOLD_COIN, gold),
            (ITEM_PLATINUM_COIN, platinum),
            (ITEM_CRYSTAL_COIN, crystal),
        ] {
            apply_coin_delta(self, cid, item_id, delta.max(0))?;
        }
        for (item_id, delta) in [(ITEM_GOLD_COIN, gold), (ITEM_PLATINUM_COIN, platinum)] {
            apply_coin_delta(self, cid, item_id, delta.min(0))?;
        }
        crate::analytics::economy::record_gold(self, cid, -i64::from(amount));
        Ok(())
    }

    /// Add `count` of `item_id` to the player (backpack / wherever / map drop).
    pub fn player_add_item_count(
        &mut self,
        cid: CreatureId,
        item_id: ItemTypeId,
        count: u32,
        data: i32,
    ) -> ScriptResult<()> {
        if count == 0 {
            return Ok(());
        }
        // Stackable coins come in stacks of up to 100; loop for large amounts.
        let mut remaining = count;
        while remaining > 0 {
            let chunk = remaining.min(100);
            self.add_item_to_player(cid, item_id, chunk, data, true, 0)?
                .ok_or_else(|| format!("failed to add item {item_id} x{chunk}"))?;
            remaining -= chunk;
        }
        Ok(())
    }
}

fn give_coins(
    world: &mut GameWorld,
    cid: CreatureId,
    item_id: ItemTypeId,
    count: u32,
) -> ScriptResult<()> {
    let mut remaining = count;
    while remaining > 0 {
        let chunk = remaining.min(100);
        world
            .create_at_creature(cid, item_id, chunk as u16)
            .ok_or_else(|| format!("failed to add item {item_id} x{chunk}"))?;
        remaining -= chunk;
    }
    Ok(())
}

fn apply_coin_delta(
    world: &mut GameWorld,
    cid: CreatureId,
    item_id: ItemTypeId,
    delta: i32,
) -> ScriptResult<()> {
    if delta > 0 {
        // `TNPC::GetMoney` takes coins through `GetFrom` = `DeleteAtCreature`
        // (`crnonpl.cc:1896-1901`, `operate.cc:2739-2761`).
        if !world.delete_at_creature(cid, item_id, delta as u32, -1) {
            return Err(format!("failed to remove {delta} of item {item_id}").into());
        }
    } else if delta < 0 {
        // Change goes out as `TNPC::GiveTo` does: stacks of up to 100 through
        // `CreateAtCreature` (`crnonpl.cc:1883-1888`).
        give_coins(world, cid, item_id, (-delta) as u32)?;
    }
    Ok(())
}

/// 772 `CalculateChange` — mutates coin counts to the remove(+)/give-change(−) deltas.
///
/// C++ `info.cc:634-687`. On insufficient funds the C++ function logs and returns
/// without modifying; callers must pre-check total worth.
pub fn calculate_change(amount: i32, gold: &mut i32, platinum: &mut i32, crystal: &mut i32) {
    let go = *gold;
    let pl = *platinum;
    let cr = *crystal;

    if (i64::from(cr) * 10_000 + i64::from(pl) * 100 + i64::from(go)) < i64::from(amount) {
        return;
    }

    let amount_cr = amount / 10_000;
    let mut amount_rem = amount % 10_000;
    let (out_cr, out_pl, out_go) = if (pl * 100 + go) < amount_rem {
        let c = amount_cr + 1;
        let rem = amount_rem - 10_000;
        (c, rem / 100, rem % 100)
    } else {
        let c = if cr < amount_cr {
            amount_rem = amount - cr * 10_000;
            cr
        } else {
            amount_cr
        };
        let amount_pl = amount_rem / 100;
        let amount_go = amount_rem % 100;
        if go < amount_go {
            (c, amount_pl + 1, amount_go - 100)
        } else if pl < amount_pl {
            (c, pl, amount_rem - pl * 100)
        } else {
            (c, amount_pl, amount_go)
        }
    };

    *gold = out_go;
    *platinum = out_pl;
    *crystal = out_cr;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculate_change_exact_gold() {
        let mut g = 50;
        let mut p = 0;
        let mut c = 0;
        calculate_change(30, &mut g, &mut p, &mut c);
        assert_eq!((g, p, c), (30, 0, 0));
    }

    #[test]
    fn calculate_change_breaks_platinum() {
        // 1 platinum, pay 30 → remove 1 plat, give 70 gold change → deltas +1 plat, −70 gold
        let mut g = 0;
        let mut p = 1;
        let mut c = 0;
        calculate_change(30, &mut g, &mut p, &mut c);
        assert_eq!(p, 1);
        assert_eq!(g, -70);
        assert_eq!(c, 0);
    }

    #[test]
    fn calculate_change_insufficient_leaves_unchanged() {
        let mut g = 5;
        let mut p = 0;
        let mut c = 0;
        calculate_change(100, &mut g, &mut p, &mut c);
        assert_eq!((g, p, c), (5, 0, 0));
    }
}
