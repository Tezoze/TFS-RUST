//! NPC shop Lua callbacks fired from the shop window packets.
//!
//! TFS: `Game::playerPurchaseItem` / `playerSellItem` (`game.cpp`) call
//! `Npc::onPlayerTrade` → the `openShopWindow` buy/sell callback with a full script env
//! (`LuaScriptInterface::reserveScriptEnv`), so the callback can move money and items.
//! The packets arrive at top level (no enclosing script), so the world must be lent for
//! read and write here, not inherited from an enclosing script.

use std::rc::Rc;
use tfs_rust_common::ItemTypeId;

use tfs_rust_lua::{LuaRuntime, MoveEventsRegistry};

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::player::inventory::money::ITEM_GOLD_COIN;
use crate::shop::tests::shop_fixture;
use slotmap::Key;

const BACKPACK: ItemTypeId = ItemTypeId(1987);

/// Buy: take 5 gold per unit, hand over the item. Sell: take the item, pay 2 gold per unit.
const SHOP_SCRIPT: &str = r"
function shopTestOnBuy(player, itemId, subType, amount, ignoreCap, inBackpacks)
  if player:removeMoney(5 * amount) then
    player:addItem(itemId, amount)
  end
end

function shopTestOnSell(player, itemId, subType, amount, ignoreEquipped)
  if player:removeItem(itemId, amount, -1, ignoreEquipped) then
    player:addItem(3031, 2 * amount) -- gold coin (ITEM_GOLD_COIN)
  end
end
";

fn lua_shop_world() -> Option<(GameWorld, CreatureId)> {
    crate::lua::scope::register_lua_mutation_hooks();
    let runtime = match LuaRuntime::new() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("LuaRuntime::new failed — skipping: {e}");
            return None;
        }
    };
    runtime
        .exec_chunk("shop_test", SHOP_SCRIPT)
        .expect("load shop callbacks");
    let (mut world, player, _npc) = shop_fixture();
    let lua = Rc::new(LuaEventDispatcher::new(
        runtime,
        MoveEventsRegistry::default(),
    ));
    world.events = Rc::clone(&lua) as Rc<dyn crate::event_dispatcher::EventDispatcher>;
    // The NPC script opens the window from inside its own (lent) script call.
    let open = format!(
        "openShopWindow({}, {{ {{ id = {BACKPACK}, buy = 5, sell = 2, name = \"backpack\" }} }}, \
         shopTestOnBuy, shopTestOnSell)",
        tfs_rust_lua::lua_creature_id::to_lua(player.data().as_ffi())
    );
    crate::lua::lend::with_script_world(&mut world, |_| {
        lua.runtime()
            .exec_chunk("shop_open", &open)
            .expect("openShopWindow");
    });
    drop(lua);
    let open_now = matches!(
        world.creatures.get(player),
        Some(CreatureKind::Player(p)) if p.shop_owner.is_some()
    );
    assert!(open_now, "openShopWindow must open the window");
    Some((world, player))
}

#[test]
fn lua_buy_callback_from_the_buy_packet_moves_money_and_items() {
    let Some((mut world, player)) = lua_shop_world() else {
        return;
    };
    world.player_create_money(player, 12).expect("seed money");
    let bags = world.player_get_item_type_count(player, BACKPACK, -1);

    // Packet path: `GameCommand::ShopPurchase` → `player_purchase_item`, no script on the stack.
    world.player_purchase_item(player, BACKPACK.get(), 0, 2, false, false);

    assert_eq!(
        world.player_get_item_type_count(player, BACKPACK, -1),
        bags + 2
    );
    assert_eq!(world.player_count_money(player), 2);
    assert!(!tfs_rust_lua::lua_context_active());
    assert!(!tfs_rust_lua::lua_mutation_scope_active());
}

#[test]
fn lua_sell_callback_from_the_sell_packet_moves_items_and_money() {
    let Some((mut world, player)) = lua_shop_world() else {
        return;
    };
    world
        .player_add_item_count(player, BACKPACK, 1, -1)
        .expect("seed extra backpack");
    let bags = world.player_get_item_type_count(player, BACKPACK, -1);
    let money = world.player_count_money(player);

    world.player_sell_item(player, BACKPACK.get(), 0, 1, true);

    assert_eq!(
        world.player_get_item_type_count(player, BACKPACK, -1),
        bags - 1
    );
    assert_eq!(
        world.player_get_item_type_count(player, ITEM_GOLD_COIN, -1),
        u32::try_from(money).expect("small") + 2
    );
}
