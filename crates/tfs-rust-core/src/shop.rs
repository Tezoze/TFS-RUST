//! NPC shop window runtime — TFS pack surface.
//!
//! Pack: `Game::playerPurchaseItem` / `playerSellItem` / `playerCloseShop` / `playerLookInShop`
//! — `game.cpp`; `Player::openShopWindow` / `closeShopWindow` / `updateSaleShopList` /
//! `hasShopItemForSale` — `player.cpp`; `Npc::onPlayerTrade` — `npc.cpp`.
//! Wire: TVP / TFS `ProtocolGame::sendShop` (0x7A) / `sendSaleItemList` (0x7B) / `sendCloseShop` (0x7C).

use tfs_rust_common::ConnId;
use tfs_rust_common::ItemTypeId;
use tfs_rust_net::codec::client_color_to_fluid_800;
use tfs_rust_net::item_encode::client_fluid_to_server;
use tfs_rust_net::outgoing_extra::{
    ShopItemWire, send_close_shop, send_sale_item_list, send_shop, send_text_message_simple,
};

use crate::container::ContainerIterator;
use crate::creature::{CreatureKind, Player};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::item::Item;
use crate::item::look::{
    LookWording, classic_item_look, item_look_description_with, look_distance_tfs,
};
use crate::login_out::creature_wire_id;
use crate::player::inventory::money::{ITEM_CRYSTAL_COIN, ITEM_GOLD_COIN, ITEM_PLATINUM_COIN};
const MESSAGE_INFO_DESCR: u8 = 0x16;
const SHOP_MAX_AMOUNT: u8 = 100;

/// One line in the player's active shop catalog (`Player::shopItemList` / `ShopInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveShopItem {
    pub item_id: ItemTypeId,
    pub sub_type: u8,
    pub buy_price: u32,
    pub sell_price: u32,
    pub name: String,
    /// Packed offer: each purchased unit is one of these containers.
    pub container_id: Option<u16>,
}

impl GameWorld {
    /// `Player::openShopWindow` — assign owner, store catalog, push 0x7A + 0x7B.
    pub fn player_open_shop(
        &mut self,
        player: CreatureId,
        npc: CreatureId,
        items: Vec<ActiveShopItem>,
    ) {
        let Some(_) = self.creatures.player(player) else {
            return;
        };
        let Some(_) = self.creatures.npc(npc) else {
            return;
        };
        self.player_close_shop(player, false);
        let Some(npc_kind) = self.creatures.get(npc) else {
            return;
        };
        let wire_id = creature_wire_id(npc, npc_kind);
        if let Some(p) = self.creatures.player_mut(player) {
            p.shop_owner = Some(wire_id);
            p.shop_items = items;
            p.shop_messages = tfs_rust_content::npcs::NpcShopMessages::default();
            (p.shop_bag_item_id, p.shop_bag_price) = self
                .mechanics
                .profile
                .shop
                .backpack
                .unwrap_or((crate::shop_purchase::DEFAULT_SHOPPING_BAG, 0));
        }
        self.send_shop_to_player(player, npc);
        self.player_update_sale_shop_list(player);
    }

    /// Open the catalog stored on the NPC definition for the focused player.
    pub fn player_open_npc_shop(&mut self, player: CreatureId, npc: CreatureId) {
        let def_id = match self.creatures.get(npc) {
            Some(CreatureKind::Npc(n)) => n.definition,
            _ => return,
        };
        let shop = self.npcs_db.get(def_id).and_then(|def| def.shop.clone());
        let Some(shop) = shop else {
            let text = tfs_rust_content::npcs::NpcShopMessages::default().no_shop;
            self.shop_text(player, &text, self.codec.failure_message_type());
            return;
        };
        let items = shop
            .items
            .iter()
            .map(|line| ActiveShopItem {
                item_id: ItemTypeId(line.item_id),
                sub_type: line.subtype,
                buy_price: line.buy_price,
                sell_price: line.sell_price,
                name: line.name.clone(),
                container_id: line.container_id,
            })
            .collect();
        let messages = shop.messages.clone();
        let (bag_item, bag_price) = if let Some(backpack) = self.mechanics.profile.shop.backpack {
            backpack
        } else if shop.bag_item_id == 0 {
            (crate::shop_purchase::DEFAULT_SHOPPING_BAG, shop.bag_price)
        } else {
            (shop.bag_item_id, shop.bag_price)
        };
        self.player_open_shop(player, npc, items);
        if let Some(p) = self.creatures.player_mut(player) {
            p.shop_messages = messages;
            p.shop_bag_item_id = bag_item;
            p.shop_bag_price = bag_price;
        }
    }

    /// `Player::closeShopWindow` — clear state, optional 0x7C, drop Lua callback refs.
    pub fn player_close_shop(&mut self, player: CreatureId, send_wire: bool) {
        let had_shop = self
            .creatures
            .get(player)
            .and_then(|k| match k {
                CreatureKind::Player(p) => p.shop_owner,
                CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
            })
            .is_some();
        if !had_shop {
            if let Some(p) = self.creatures.player_mut(player) {
                p.shop_items.clear();
            }
            return;
        }

        let npc = self.player_shop_npc(player);
        if let Some(npc_id) = npc {
            self.events.on_npc_shop_close(npc_id, player);
        }
        self.clear_player_shop_callbacks(player);

        if let Some(p) = self.creatures.player_mut(player) {
            p.shop_owner = None;
            p.shop_items.clear();
        }

        if send_wire {
            self.send_close_shop_to_player(player);
        }
    }

    /// `Game::playerLookInShop` — item description via pack look helper.
    pub fn player_look_in_shop(
        &mut self,
        conn_id: ConnId,
        player: CreatureId,
        client_id: u16,
        count: u8,
    ) {
        let Some((server_id, sub_type)) = self.resolve_shop_client_item(player, client_id, count)
        else {
            return;
        };
        if !self.has_shop_item_for_sale(player, ItemTypeId(server_id), sub_type) {
            return;
        }
        let Some(it) = self.items_db.items.get(&ItemTypeId(server_id)) else {
            return;
        };
        let item = if it.is_splash() || it.is_fluid_container() {
            Item::new(server_id, u16::from(sub_type))
        } else {
            Item::new_single(server_id)
        };
        let player_pos = self.creatures.get(player).map_or_default(|k| k.position());
        let desc = item_look_description_with(
            &item,
            it,
            it.weight,
            look_distance_tfs(player_pos, player_pos),
            None,
            None,
            None,
            None,
            classic_item_look(&self.codec),
            LookWording::of(&self.mechanics.profile),
        );
        let msg = format!("You see {desc}");
        self.enqueue_outgoing(
            conn_id,
            send_text_message_simple(MESSAGE_INFO_DESCR, &msg).into_bytes(),
        );
    }

    /// `Game::playerPurchaseItem` — validate catalog, Lua buy callback or native fallback.
    pub fn player_purchase_item(
        &mut self,
        player: CreatureId,
        client_id: u16,
        count: u8,
        amount: u8,
        ignore_cap: bool,
        in_backpacks: bool,
    ) {
        if amount == 0 || amount > SHOP_MAX_AMOUNT {
            return;
        }
        let Some(npc) = self.player_shop_npc(player) else {
            return;
        };
        if !self.npc_player_in_focus_range(npc, player) {
            return;
        }
        let Some((server_id, sub_type)) = self.resolve_shop_client_item(player, client_id, count)
        else {
            return;
        };
        if !self.has_shop_item_for_buy(player, ItemTypeId(server_id), sub_type) {
            return;
        }

        // TFS `Npc::onPlayerTrade` runs the callback in a full script env. The packet arrives
        // with no script on the stack, so lend the world for read and write here.
        let invoked = crate::lua::lend::with_script_world(self, |events| {
            events.on_npc_shop_buy(
                npc,
                player,
                ItemTypeId(server_id),
                sub_type,
                amount,
                ignore_cap,
                in_backpacks,
            )
        });
        if !invoked {
            let _ = self.native_shop_buy(
                player,
                ItemTypeId(server_id),
                sub_type,
                amount,
                ignore_cap,
                in_backpacks,
            );
        }
        self.player_update_sale_shop_list(player);
    }

    /// `Game::playerSellItem` — validate catalog, Lua sell callback or native fallback.
    pub fn player_sell_item(
        &mut self,
        player: CreatureId,
        client_id: u16,
        count: u8,
        amount: u8,
        ignore_equipped: bool,
    ) {
        if amount == 0 || amount > SHOP_MAX_AMOUNT {
            return;
        }
        let Some(npc) = self.player_shop_npc(player) else {
            return;
        };
        if !self.npc_player_in_focus_range(npc, player) {
            return;
        }
        let Some((server_id, sub_type)) = self.resolve_shop_client_item(player, client_id, count)
        else {
            return;
        };
        if !self.has_shop_item_for_sell(player, ItemTypeId(server_id), sub_type) {
            return;
        }

        // Same full script env as the buy callback (`Npc::onPlayerTrade`).
        let invoked = crate::lua::lend::with_script_world(self, |events| {
            events.on_npc_shop_sell(
                npc,
                player,
                ItemTypeId(server_id),
                sub_type,
                amount,
                ignore_equipped,
            )
        });
        if !invoked {
            let _ = self.native_shop_sell(
                player,
                ItemTypeId(server_id),
                sub_type,
                amount,
                ignore_equipped,
            );
        }
        self.player_update_sale_shop_list(player);
    }

    /// `Player::updateSaleShopList` — rebuild sellable counts and send 0x7B.
    pub fn player_update_sale_shop_list(&mut self, player: CreatureId) {
        let Some(p) = self.creatures.player(player) else {
            return;
        };
        if p.shop_owner.is_none() {
            return;
        }
        let (coins, sale_counts) = self.shop_window_state(player, p);
        let Some(conn) = self.conn_for_creature(player) else {
            return;
        };
        let pkt = send_sale_item_list(coins, &sale_counts, self.codec.version());
        self.enqueue_outgoing(conn, pkt.into_bytes());
        if let Some(p) = self.creatures.player_mut(player) {
            p.shop_told = Some((coins, sale_counts));
        }
    }

    fn shop_window_state(&self, player: CreatureId, p: &Player) -> (u64, Vec<(u16, u8)>) {
        (
            self.player_shop_money_total(player),
            self.build_sale_counts(player, &p.shop_items),
        )
    }

    /// Closes every trade window whose NPC is gone or no longer in talking range of its player,
    /// however the two got apart (a step, a teleport, a step of the NPC).
    fn close_left_shops(&mut self) {
        let left: Vec<_> = (self.sessions.conn_to_creature.values().copied())
            .filter(|&cid| {
                (self.creatures.player(cid)).is_some_and(|p| p.shop_owner.is_some())
                    && !self.player_shop_in_range(cid)
            })
            .collect();
        for cid in left {
            self.player_close_shop(cid, true);
        }
    }

    fn player_shop_in_range(&self, player: CreatureId) -> bool {
        self.player_shop_npc(player)
            .is_some_and(|npc| self.npc_player_in_focus_range(npc, player))
    }

    /// The conversation of `player` with `npc` is over: its trade window goes too.
    pub(crate) fn npc_close_shop_of(&mut self, npc: CreatureId, player: CreatureId) {
        if self.player_shop_npc(player) == Some(npc) {
            self.player_close_shop(player, true);
        }
    }

    /// Before the packets go out: every open trade window shows what its player really has.
    /// The client refuses to buy for more than it was told. The hooks on single moves
    /// ([`Self::try_update_sale_shop_list`]) miss coins that join or leave a stack.
    pub(crate) fn refresh_open_shops(&mut self) {
        self.close_left_shops();
        let outdated: Vec<_> = (self.sessions.conn_to_creature.values().copied())
            .filter(|&cid| {
                self.creatures.player(cid).is_some_and(|p| {
                    p.shop_owner.is_some()
                        && p.shop_told.as_ref() != Some(&self.shop_window_state(cid, p))
                })
            })
            .collect();
        for cid in outdated {
            self.player_update_sale_shop_list(cid);
        }
    }

    /// Resolve `Player::shopOwner` wire id to live NPC `CreatureId`.
    pub fn player_shop_npc(&self, player: CreatureId) -> Option<CreatureId> {
        let wire = match self.creatures.get(player) {
            Some(CreatureKind::Player(p)) => p.shop_owner?,
            _ => return None,
        };
        self.creature_by_wire_id(wire)
    }

    /// NPC with dialogue focus on `player` (shop open from `.npc` scripts).
    pub fn find_shop_npc_for_player(&self, player: CreatureId) -> Option<CreatureId> {
        // Fast path: the shop owner the player already has (audit M4).
        if let Some(npc) = self.player_shop_npc(player)
            && self.npc_talks_to(npc, player)
        {
            return Some(npc);
        }
        self.creatures.iter().find_map(|(cid, kind)| {
            matches!(kind, CreatureKind::Npc(_))
                .then_some(cid)
                .filter(|&cid| self.npc_talks_to(cid, player))
        })
    }

    /// `Player::hasShopItemForSale` — catalog buy-price + fluid subtype gate.
    pub fn has_shop_item_for_sale(
        &self,
        player: CreatureId,
        item_id: ItemTypeId,
        sub_type: u8,
    ) -> bool {
        self.has_shop_item_for_buy(player, item_id, sub_type)
    }

    fn has_shop_item_for_buy(&self, player: CreatureId, item_id: ItemTypeId, sub_type: u8) -> bool {
        self.shop_line_matches(player, item_id, sub_type, true, false)
    }

    fn has_shop_item_for_sell(
        &self,
        player: CreatureId,
        item_id: ItemTypeId,
        sub_type: u8,
    ) -> bool {
        self.shop_line_matches(player, item_id, sub_type, false, true)
    }

    fn shop_line_matches(
        &self,
        player: CreatureId,
        item_id: ItemTypeId,
        sub_type: u8,
        require_buy: bool,
        require_sell: bool,
    ) -> bool {
        let Some(p) = self.creatures.player(player) else {
            return false;
        };
        let Some(it) = self.items_db.items.get(&item_id) else {
            return false;
        };
        p.shop_items.iter().any(|entry| {
            entry.item_id == item_id
                && (!require_buy || entry.buy_price != 0)
                && (!require_sell || entry.sell_price != 0)
                && (!it.is_fluid_container() || entry.sub_type == sub_type)
        })
    }

    /// Build wire rows for `sendShop` from the player's active catalog.
    pub fn build_shop_wire_items(&self, player: CreatureId) -> Vec<ShopItemWire> {
        let Some(p) = self.creatures.player(player) else {
            return Vec::new();
        };
        p.shop_items
            .iter()
            .filter_map(|entry| {
                let it = self.items_db.items.get(&entry.item_id)?;
                let display_name = if entry.name.is_empty() {
                    it.name.clone()
                } else {
                    entry.name.clone()
                };
                Some(ShopItemWire {
                    client_id: self.items_db.wire_id_for_server(entry.item_id),
                    fluid_subtype: entry.sub_type,
                    is_fluid: it.is_splash() || it.is_fluid_container(),
                    real_name: display_name,
                    weight: it.weight,
                    buy_price: entry.buy_price,
                    sell_price: entry.sell_price,
                })
            })
            .collect()
    }

    /// Build `(client_item_id, count)` pairs for `sendSaleItemList`.
    pub fn build_sale_counts(
        &self,
        player: CreatureId,
        shop_items: &[ActiveShopItem],
    ) -> Vec<(u16, u8)> {
        let mut out = Vec::new();
        for entry in shop_items {
            if entry.sell_price == 0 {
                continue;
            }
            let Some(it) = self.items_db.items.get(&entry.item_id) else {
                continue;
            };
            let subtype_query = if it.is_fluid_container() || it.is_splash() {
                i32::from(entry.sub_type)
            } else if !it.stackable() && it.charges > 0 {
                if entry.sub_type == 0 {
                    -1
                } else {
                    i32::from(entry.sub_type)
                }
            } else {
                -1
            };
            let count = self.player_get_item_type_count(player, entry.item_id, subtype_query);
            if count > 0 {
                let client_id = self.items_db.wire_id_for_server(entry.item_id);
                out.push((client_id, count.min(u32::from(u8::MAX)) as u8));
            }
        }
        out
    }

    fn native_shop_buy(
        &mut self,
        player: CreatureId,
        item_id: ItemTypeId,
        sub_type: u8,
        amount: u8,
        ignore_cap: bool,
        in_backpacks: bool,
    ) -> bool {
        let Some(line) = self.shop_line(player, item_id, sub_type).cloned() else {
            return false;
        };
        if line.buy_price == 0 {
            return false;
        }
        let query = self.shop_purchase_query(player, &line, amount, ignore_cap, in_backpacks);
        let plan = crate::shop_purchase::plan_purchase(&query);
        if plan.units == 0 {
            let reason = crate::shop_purchase::empty_plan_reason(&query);
            self.shop_fail_message(player, reason, &line.name);
            return false;
        }
        let item_name = if line.name.is_empty() {
            self.items_db
                .items
                .get(&item_id)
                .map_or_default(|it| it.name.clone())
        } else {
            line.name.clone()
        };
        let Some((units, cost)) =
            self.deliver_shop_purchase(player, item_id, sub_type, &query, &plan)
        else {
            self.shop_fail_message(player, crate::shop_purchase::ShopFail::Space, &item_name);
            return false;
        };
        self.shop_result_message(player, true, units, cost, &item_name);
        true
    }

    fn shop_purchase_query(
        &self,
        player: CreatureId,
        line: &ActiveShopItem,
        amount: u8,
        ignore_cap: bool,
        in_backpacks: bool,
    ) -> crate::shop_purchase::PurchaseQuery {
        use crate::shop_purchase::{BagSpec, DEFAULT_SHOPPING_BAG, PurchaseQuery};
        let it = self.items_db.items.get(&line.item_id);
        let unit_weight = it.map_or(0, |t| t.weight);
        let stackable = it.is_some_and(|t| t.stackable());
        let packed = line.container_id.is_some();
        let bag_id = if let Some(container) = line.container_id {
            container
        } else {
            self.player_shop_bag_id(player)
                .unwrap_or(DEFAULT_SHOPPING_BAG)
        };
        let capacity = self.container_capacity(ItemTypeId(bag_id));
        let bag_weight = self
            .items_db
            .items
            .get(&ItemTypeId(bag_id))
            .map_or(0, |t| t.weight);
        let bag_price = if packed {
            0
        } else {
            self.player_bag_price(player, bag_id)
        };
        let pack_size = line.container_id.map(|_| {
            if stackable {
                capacity.saturating_mul(100).max(1)
            } else {
                capacity.max(1)
            }
        });
        PurchaseQuery {
            amount: u32::from(amount),
            unit_price: line.buy_price,
            unit_weight,
            stackable,
            ignore_cap,
            in_backpacks: in_backpacks && !packed,
            pack_size,
            money: self.player_shop_money_total(player),
            free_capacity: self.player_free_capacity_u32(player).unwrap_or(0),
            bag: BagSpec {
                item_id: ItemTypeId(bag_id),
                capacity,
                weight: bag_weight,
                price: bag_price,
            },
        }
    }

    fn player_shop_bag_id(&self, player: CreatureId) -> Option<u16> {
        match self.creatures.get(player) {
            Some(CreatureKind::Player(p)) if p.shop_bag_item_id != 0 => Some(p.shop_bag_item_id),
            _ => None,
        }
    }

    fn player_bag_price(&self, player: CreatureId, bag_id: u16) -> u32 {
        // 8.3: every backpack costs the same, whatever the NPC sells backpacks for.
        if let Some((_, price)) = self.mechanics.profile.shop.backpack {
            return price;
        }
        let catalog = match self.creatures.get(player) {
            Some(CreatureKind::Player(p)) => p
                .shop_items
                .iter()
                .find(|line| line.item_id == ItemTypeId(bag_id) && line.buy_price > 0)
                .map(|line| line.buy_price),
            _ => None,
        };
        if let Some(price) = catalog {
            return price;
        }
        match self.creatures.get(player) {
            Some(CreatureKind::Player(p)) => p.shop_bag_price,
            _ => 0,
        }
    }

    fn native_shop_sell(
        &mut self,
        player: CreatureId,
        item_id: ItemTypeId,
        sub_type: u8,
        amount: u8,
        ignore_equipped: bool,
    ) -> bool {
        let sell_price = self
            .shop_line(player, item_id, sub_type)
            .map_or(0, |l| l.sell_price);
        if sell_price == 0 {
            return false;
        }
        let data = if self
            .items_db
            .items
            .get(&item_id)
            .is_some_and(|t| t.is_fluid_container())
        {
            i32::from(sub_type)
        } else {
            -1
        };
        let item_name = self
            .shop_line(player, item_id, sub_type)
            .map(|l| l.name.clone())
            .filter(|n| !n.is_empty())
            .or_else(|| self.items_db.items.get(&item_id).map(|it| it.name.clone()))
            .unwrap_or_default();
        if !self.player_remove_item_of_type(
            player,
            item_id,
            u32::from(amount),
            data,
            ignore_equipped,
        ) {
            self.shop_result_message(player, false, 0, 0, &item_name);
            return false;
        }
        let payout = i32::try_from(sell_price * u32::from(amount)).unwrap_or(i32::MAX);
        if self.player_create_money(player, payout).is_err() {
            return false;
        }
        let total = u64::from(sell_price) * u64::from(amount);
        self.shop_result_message(player, false, u32::from(amount), total, &item_name);
        true
    }

    fn shop_fail_message(
        &mut self,
        player: CreatureId,
        reason: crate::shop_purchase::ShopFail,
        item_name: &str,
    ) {
        let template = self.player_shop_template(player, reason);
        let text = tfs_rust_content::npcs::NpcShopMessages::default()
            .format(&template, "", 0, 0, item_name);
        self.shop_text(player, &text, self.codec.failure_message_type());
    }

    fn player_shop_template(
        &self,
        player: CreatureId,
        reason: crate::shop_purchase::ShopFail,
    ) -> String {
        use crate::shop_purchase::ShopFail;
        let messages = match self.creatures.get(player) {
            Some(CreatureKind::Player(p)) => p.shop_messages.clone(),
            _ => tfs_rust_content::npcs::NpcShopMessages::default(),
        };
        match reason {
            ShopFail::Money => messages.need_money,
            ShopFail::Space => messages.need_space,
            ShopFail::NotForSale => messages.no_shop,
        }
    }

    fn shop_result_message(
        &mut self,
        player: CreatureId,
        bought: bool,
        count: u32,
        total: u64,
        item_name: &str,
    ) {
        let messages = match self.creatures.get(player) {
            Some(CreatureKind::Player(p)) => p.shop_messages.clone(),
            _ => return,
        };
        if !bought && count == 0 {
            let template = messages.need_item.clone();
            let text = messages.format(&template, "", 0, 0, item_name);
            self.shop_text(player, &text, self.codec.failure_message_type());
            return;
        }
        let template = if bought {
            messages.bought.clone()
        } else {
            messages.sold.clone()
        };
        let text = messages.format(&template, "", count, total, item_name);
        self.shop_text(player, &text, MESSAGE_INFO_DESCR);
    }

    fn shop_text(&mut self, player: CreatureId, text: &str, kind: u8) {
        let Some(conn) = self.conn_for_creature(player) else {
            return;
        };
        self.enqueue_outgoing(conn, send_text_message_simple(kind, text).into_bytes());
    }

    fn shop_line(
        &self,
        player: CreatureId,
        item_id: ItemTypeId,
        sub_type: u8,
    ) -> Option<&ActiveShopItem> {
        let CreatureKind::Player(p) = self.creatures.get(player)? else {
            return None;
        };
        p.shop_items.iter().find(|entry| {
            entry.item_id == item_id
                && (!self
                    .items_db
                    .items
                    .get(&item_id)
                    .is_some_and(|t| t.is_fluid_container())
                    || entry.sub_type == sub_type)
        })
    }

    fn resolve_shop_client_item(
        &self,
        player: CreatureId,
        client_id: u16,
        count: u8,
    ) -> Option<(u16, u8)> {
        let _ = player;
        let server_id = self.items_db.server_for_wire(client_id).get();
        if !self.items_db.items.contains_key(&ItemTypeId(server_id)) {
            return None;
        }
        let it = self.items_db.items.get(&ItemTypeId(server_id))?;
        let sub_type = if it.is_splash() || it.is_fluid_container() {
            // 8.60 echoes the fluid type the shop list sent (`send_shop`). 8.0 echoes a
            // color index (`reverseFluidMap`). 7.72 / 10.98 echo `fluidMap`.
            if self.codec.version().caps().npc_shop_classic {
                count
            } else if self.codec.version().raw() == 800 {
                client_color_to_fluid_800(count)
            } else {
                client_fluid_to_server(count)
            }
        } else {
            count
        };
        Some((server_id, sub_type))
    }

    fn player_shop_money_total(&self, player: CreatureId) -> u64 {
        let coins = self.player_count_money(player);
        if !self.mechanics.profile.shop.pays_from_bank {
            return coins;
        }
        let bank = match self.creatures.get(player) {
            Some(CreatureKind::Player(p)) => p.economy.balance,
            _ => 0,
        };
        coins.saturating_add(bank)
    }

    fn send_shop_to_player(&mut self, player: CreatureId, npc: CreatureId) {
        let Some(conn) = self.conn_for_creature(player) else {
            return;
        };
        let npc_name = self
            .creatures
            .get(npc)
            .map_or_default(|k| k.base().name.clone());
        let items = self.build_shop_wire_items(player);
        let pkt = send_shop(&npc_name, &items, self.codec.version());
        self.enqueue_outgoing(conn, pkt.into_bytes());
    }

    fn send_close_shop_to_player(&mut self, player: CreatureId) {
        let Some(conn) = self.conn_for_creature(player) else {
            return;
        };
        let pkt = send_close_shop();
        self.enqueue_outgoing(conn, pkt.into_bytes());
    }

    fn clear_player_shop_callbacks(&mut self, player: CreatureId) {
        self.events.clear_player_shop_lua_callbacks(player);
    }

    /// Inventory/container change hook — `Player::updateSaleShopList`.
    pub(crate) fn try_update_sale_shop_list(
        &mut self,
        player: CreatureId,
        item_id: crate::ids::ItemId,
    ) {
        let should_refresh = match self.creatures.get(player) {
            Some(CreatureKind::Player(p)) if p.shop_owner.is_some() => {
                self.shop_inventory_change_affects_sale_list(player, item_id)
            }
            _ => false,
        };
        if should_refresh {
            self.player_update_sale_shop_list(player);
        }
    }

    fn shop_inventory_change_affects_sale_list(
        &self,
        player: CreatureId,
        item_id: crate::ids::ItemId,
    ) -> bool {
        let Some(item) = self.items.get(item_id) else {
            return false;
        };
        let item_type = item.item_type;
        if matches!(
            item_type,
            ITEM_GOLD_COIN | ITEM_PLATINUM_COIN | ITEM_CRYSTAL_COIN
        ) {
            return true;
        }
        let Some(p) = self.creatures.player(player) else {
            return false;
        };
        if p.shop_items
            .iter()
            .any(|entry| entry.sell_price != 0 && entry.item_id == item_type)
        {
            return true;
        }
        if self.container_registry.get(item_id).is_some() {
            for child in ContainerIterator::new(&self.container_registry, item_id) {
                if self.shop_inventory_change_affects_sale_list(player, child) {
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::test_support::{
        bag_item_type, ensure_walkable_tile, insert_npc, insert_player, minimal_world,
        pickup_item_type, test_player,
    };
    use tfs_rust_common::ConnId;
    use tfs_rust_common::Position;

    pub(crate) fn shop_fixture() -> (GameWorld, CreatureId, CreatureId) {
        let mut world = minimal_world();
        {
            let db = Arc::make_mut(&mut world.items_db);
            db.items.entry(ITEM_GOLD_COIN).or_insert_with(|| {
                let mut it = pickup_item_type(ITEM_GOLD_COIN);
                it.client_id = ITEM_GOLD_COIN.get();
                it.flags |= 1 << 7;
                it
            });
            for &sid in &[ITEM_GOLD_COIN, ItemTypeId(1987u16)] {
                if let Some(it) = db.items.get_mut(&sid) {
                    it.client_id = sid.get();
                    if sid == ITEM_GOLD_COIN {
                        it.flags |= 1 << 7; // ItemType::FLAG_STACKABLE
                    }
                }
                db.client_to_server.insert(sid.get(), sid.get());
            }
        }
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
        let player = insert_player(&mut world, test_player("Buyer", pos));
        let npc = insert_npc(&mut world, "Merchant", pos, 100);
        world.register_conn_mapping(ConnId(1), player);
        equip_backpack(&mut world, player);
        if let Some(n) = world.creatures.npc_mut(npc) {
            n.runtime.focus = Some(player);
        }
        (world, player, npc)
    }

    fn equip_backpack(world: &mut GameWorld, cid: CreatureId) {
        use crate::container::Container;
        use crate::inventory::InventorySlot;
        let bp = world.items.insert(Item::new_single(1987));
        world
            .internal_add_item_to_inventory_slot(cid, InventorySlot::Backpack as u8, bp)
            .expect("backpack slot");
        let mut reg = std::mem::take(&mut world.container_registry);
        reg.register(Container::new(bp, 20));
        world.container_registry = reg;
    }

    fn gold_shop_item() -> ActiveShopItem {
        ActiveShopItem {
            item_id: ITEM_GOLD_COIN,
            sub_type: 0,
            buy_price: 1,
            sell_price: 1,
            name: "gold coin".into(),
            container_id: None,
        }
    }

    /// 8.60 shop: the client echoes the fluid type the shop list sent (0x405560 look,
    /// 0x405710 buy, 0x4058f0 sell), so a vial of mana (10) comes back as 10, not as
    /// the 8.0 colour table's purple; wine (2) stays wine.
    #[test]
    fn shop_fluid_subtype_860_is_the_fluid_type() {
        let (mut world, player, _npc) = shop_fixture();
        {
            let db = Arc::make_mut(&mut world.items_db);
            let mut vial = pickup_item_type(ItemTypeId(2006));
            vial.client_id = 2006;
            vial.group = tfs_rust_content::otb::ItemType::GROUP_FLUID;
            db.items.insert(ItemTypeId(2006), vial);
            db.client_to_server.insert(2006, 2006);
        }
        world.codec = tfs_rust_net::Codec::from_version(tfs_rust_common::ProtocolVersion::V860)
            .expect("860 codec");
        assert_eq!(
            world.resolve_shop_client_item(player, 2006, 10),
            Some((2006, 10))
        );
        assert_eq!(
            world.resolve_shop_client_item(player, 2006, 2),
            Some((2006, 2))
        );
        world.codec = tfs_rust_net::Codec::from_version(tfs_rust_common::ProtocolVersion::V800)
            .expect("800 codec");
        assert_eq!(
            world.resolve_shop_client_item(player, 2006, 2),
            Some((2006, 10)),
            "8.0 keeps the colour table"
        );
    }

    #[test]
    fn open_and_close_shop_clears_state() {
        let (mut world, player, npc) = shop_fixture();
        world.player_open_shop(player, npc, vec![gold_shop_item()]);
        assert!(
            world
                .creatures
                .get(player)
                .and_then(|k| match k {
                    CreatureKind::Player(p) => p.shop_owner,
                    _ => None,
                })
                .is_some()
        );
        world.player_close_shop(player, false);
        assert!(
            world
                .creatures
                .get(player)
                .and_then(|k| match k {
                    CreatureKind::Player(p) => p.shop_owner,
                    _ => None,
                })
                .is_none()
        );
        assert!(
            world
                .creatures
                .get(player)
                .and_then(|k| match k {
                    CreatureKind::Player(p) => Some(p.shop_items.is_empty()),
                    _ => None,
                })
                .unwrap()
        );
    }

    #[test]
    fn buy_requires_money() {
        let (mut world, player, npc) = shop_fixture();
        world.player_open_shop(player, npc, vec![gold_shop_item()]);
        let client_id = ITEM_GOLD_COIN;
        world.player_purchase_item(player, client_id.get(), 0, 5, false, false);
        assert_eq!(
            world.player_get_item_type_count(player, ITEM_GOLD_COIN, -1),
            0
        );
    }

    fn bag_shop_item() -> ActiveShopItem {
        ActiveShopItem {
            item_id: ItemTypeId(1987),
            sub_type: 0,
            buy_price: 5,
            sell_price: 0,
            name: "backpack".into(),
            container_id: None,
        }
    }

    #[test]
    fn buy_with_money_adds_items() {
        let (mut world, player, npc) = shop_fixture();
        world.player_create_money(player, 10).expect("seed money");
        let money_before = world.player_count_money(player);
        world.player_open_shop(player, npc, vec![bag_shop_item()]);
        let client_id = 1987u16;
        world.player_purchase_item(player, client_id, 0, 1, false, false);
        assert!(
            world.player_get_item_type_count(player, ItemTypeId(1987), -1) >= 2,
            "expected an extra backpack after purchase"
        );
        assert!(world.player_count_money(player) < money_before);
        assert_eq!(world.player_count_money(player), money_before - 5);
    }

    #[test]
    fn remove_gold_works_while_shop_open() {
        let (mut world, player, npc) = shop_fixture();
        world
            .player_add_item_count(player, ITEM_GOLD_COIN, 8, -1)
            .expect("seed stack");
        world.player_open_shop(player, npc, vec![gold_shop_item()]);
        assert!(world.player_remove_item_of_type(player, ITEM_GOLD_COIN, 3, -1, false));
        assert_eq!(
            world.player_get_item_type_count(player, ITEM_GOLD_COIN, -1),
            5
        );
    }

    fn bag_sell_item() -> ActiveShopItem {
        ActiveShopItem {
            item_id: ItemTypeId(1987),
            sub_type: 0,
            buy_price: 0,
            sell_price: 2,
            name: "backpack".into(),
            container_id: None,
        }
    }

    #[test]
    fn sell_removes_items_and_pays() {
        let (mut world, player, npc) = shop_fixture();
        world
            .player_add_item_count(player, ItemTypeId(1987), 1, -1)
            .expect("seed extra backpack");
        let bags_before = world.player_get_item_type_count(player, ItemTypeId(1987), -1);
        assert!(bags_before >= 2);
        let money_before = world.player_count_money(player);
        world.player_open_shop(player, npc, vec![bag_sell_item()]);
        let client_id = 1987u16;
        assert_ne!(client_id, 0);
        assert!(world.has_shop_item_for_sell(player, ItemTypeId(1987), 0));
        world.player_sell_item(player, client_id, 0, 1, true);
        assert_eq!(
            world.player_get_item_type_count(player, ItemTypeId(1987), -1),
            bags_before - 1
        );
        assert_eq!(world.player_count_money(player), money_before + 2);
    }

    #[test]
    fn sale_list_counts_refresh_on_inventory_change() {
        let (mut world, player, npc) = shop_fixture();
        world
            .player_add_item_count(player, ITEM_GOLD_COIN, 4, -1)
            .expect("seed stack");
        world.player_open_shop(player, npc, vec![gold_shop_item()]);
        let shop_items = world
            .creatures
            .get(player)
            .and_then(|k| match k {
                CreatureKind::Player(p) => Some(p.shop_items.clone()),
                _ => None,
            })
            .unwrap();
        let gold_client = ITEM_GOLD_COIN;
        let before = world.build_sale_counts(player, &shop_items);
        assert_eq!(
            before
                .iter()
                .find(|(id, _)| *id == gold_client.get())
                .map(|(_, c)| *c),
            Some(4)
        );
        world.player_remove_item_of_type(player, ITEM_GOLD_COIN, 2, -1, false);
        let after = world.build_sale_counts(player, &shop_items);
        assert_eq!(
            after
                .iter()
                .find(|(id, _)| *id == gold_client.get())
                .map(|(_, c)| *c),
            Some(2)
        );
        world.player_update_sale_shop_list(player);
    }

    /// 4 squares to the sides and 3 up and down is the range of a conversation (`crnonpl.c:1332`).
    #[test]
    fn the_window_closes_once_when_the_player_is_out_of_range() {
        for (dx, dy, dz, stays) in [
            (4, 3, 0, true),
            (5, 0, 0, false),
            (0, 4, 0, false),
            (0, 0, 1, false),
        ] {
            let (mut world, player, npc) = shop_fixture();
            world.player_open_shop(player, npc, vec![bag_shop_item()]);
            let mut pos = world.creatures.get(npc).expect("npc").position();
            pos.x += dx;
            pos.y += dy;
            pos.z += dz;
            world
                .creatures
                .player_mut(player)
                .expect("player")
                .base
                .position = pos;
            let closes = |world: &mut GameWorld| {
                let sent = world.flush_output_buffers().into_values().flatten();
                sent.filter(|p| p.as_ref().first() == Some(&0x7C)).count()
            };
            assert_eq!(closes(&mut world), usize::from(!stays), "{dx} {dy} {dz}");
            assert_eq!(world.player_shop_npc(player).is_some(), stays);
            assert_eq!(closes(&mut world), 0, "once is enough");
        }
    }

    /// The client refuses to buy for more than the last `0x7B` said.
    #[test]
    fn coins_that_join_a_stack_reach_the_open_window() {
        let (mut world, player, npc) = shop_fixture();
        world.player_create_money(player, 5).expect("first coins");
        world.player_open_shop(player, npc, vec![bag_shop_item()]);
        let told = |world: &mut GameWorld| {
            let sent = world.flush_output_buffers();
            let lists = sent.into_values().flatten();
            let lists = lists.filter(|p| p.as_ref().first() == Some(&0x7B)).count();
            let shown = world
                .creatures
                .player(player)
                .expect("player")
                .shop_told
                .clone();
            (lists > 0, shown.expect("open window").0)
        };
        assert_eq!(told(&mut world), (true, 5));
        world.player_create_money(player, 7).expect("more coins");
        assert_eq!(told(&mut world), (true, 12));
        world
            .player_delete_money(player, 2)
            .expect("a part of the stack");
        assert_eq!(told(&mut world), (true, 10));
        assert_eq!(told(&mut world), (false, 10), "nothing changed");
    }

    #[test]
    fn partial_buy_charges_only_what_was_delivered() {
        let (mut world, player, npc) = shop_fixture();
        world.player_create_money(player, 25).expect("seed");
        let mut line = bag_shop_item();
        line.buy_price = 10;
        world.player_open_shop(player, npc, vec![line]);
        let before = world.player_get_item_type_count(player, ItemTypeId(1987), -1);
        world.player_purchase_item(player, 1987, 0, 5, false, false);
        assert_eq!(
            world.player_get_item_type_count(player, ItemTypeId(1987), -1),
            before + 2
        );
        assert_eq!(world.player_count_money(player), 5);
    }

    #[test]
    fn backpack_buy_wraps_the_order() {
        let (mut world, player, npc) = shop_fixture();
        world.mechanics.profile.shop.backpack = None;
        {
            let db = std::sync::Arc::make_mut(&mut world.items_db);
            db.items
                .insert(ItemTypeId(1988), bag_item_type(ItemTypeId(1988)));
            db.client_to_server.insert(1988, 1988);
        }
        world.player_create_money(player, 20).expect("seed");
        if let Some(p) = world.creatures.player_mut(player) {
            p.shop_bag_item_id = 1988;
            p.shop_bag_price = 5;
        }
        world.player_open_shop(player, npc, vec![bag_shop_item()]);
        if let Some(p) = world.creatures.player_mut(player) {
            p.shop_bag_item_id = 1988;
            p.shop_bag_price = 5;
        }
        world.player_purchase_item(player, 1987, 0, 1, false, true);
        assert!(world.player_get_item_type_count(player, ItemTypeId(1988), -1) >= 1);
        assert_eq!(world.player_count_money(player), 10);
    }

    /// The bought bag did not know the shopping bag it came in, so the shopping bag could go into
    /// it: a bag in itself, which overflowed the stack and ended the server.
    #[test]
    fn a_shopping_bag_does_not_go_into_the_bag_that_was_bought_with_it() {
        let (mut world, player, npc) = shop_fixture();
        world.mechanics.profile.shop.backpack = None;
        let db = std::sync::Arc::make_mut(&mut world.items_db);
        db.items
            .insert(ItemTypeId(1988), bag_item_type(ItemTypeId(1988)));
        db.client_to_server.insert(1988, 1988);
        world.player_create_money(player, 20).expect("seed");
        world.player_open_shop(player, npc, vec![bag_shop_item()]);
        let p = world.creatures.player_mut(player).expect("player");
        p.shop_bag_item_id = 1988;
        p.shop_bag_price = 5;
        world.player_purchase_item(player, 1987, 0, 1, false, true);

        let mut items = world.items.iter();
        let shopping_bag = items.find(|(_, i)| i.item_type == ItemTypeId(1988));
        let outer = shopping_bag.expect("bought").0;
        let inner = world.container_registry.get(outer).expect("a bag").items[0];
        world.hydrate_container_if_needed(inner);
        let known = world.container_registry.get(inner).expect("a bag");
        assert_eq!(known.parent_container, Some(outer));
        assert_eq!(
            world.container_query_add(
                inner,
                crate::cylinder::INDEX_WHEREEVER,
                outer,
                1,
                crate::cylinder::CylinderFlags::NONE,
                Some(player),
            ),
            Err(crate::return_value::ReturnValue::ThisIsImpossible)
        );
    }

    #[test]
    fn find_shop_npc_matches_focus() {
        let (world, player, npc) = shop_fixture();
        assert_eq!(world.find_shop_npc_for_player(player), Some(npc));
    }
}
