//! One requirement check for bless, promotion, spells, and travel.
//!
//! Pack surface: TFS `StdModule.bless` / `promote` / `learnSpell` / `travel`.
//! Default purse is inventory gold (`DeleteMoney`). `purse = "total"` also spends bank gold.

use tfs_rust_common::Position;
use tfs_rust_content::npcs::{ServiceKind, ServiceOffer, ServicePurse};

use super::actions::NpcActionHost;
use crate::creature::{CreatureKind, NpcActivity};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player::money_lib::player_remove_total_money;
use crate::spell::learn::persist_knows_spell_nr;
use tfs_rust_lua::ScriptResult;

const STORAGE_PROMOTION: u32 = 30018;
const TRAVEL_EFFECT: u8 = 11;

impl GameWorld {
    pub(crate) fn npc_say_destinations(&mut self, npc: CreatureId) -> ScriptResult<()> {
        let def_id = match self.creatures.get(npc) {
            Some(CreatureKind::Npc(n)) => n.definition,
            _ => return Err("destinations: npc not found".into()),
        };
        let names: Vec<String> = self
            .npcs_db
            .get(def_id)
            .map_or_default(|def| def.destinations.iter().map(|d| d.name.clone()).collect());
        let text = if names.is_empty() {
            "I do not travel.".to_string()
        } else {
            format!("I sail to {}.", names.join(", "))
        };
        self.npc_say_line(npc, &text);
        Ok(())
    }

    pub(crate) fn apply_npc_service(
        &mut self,
        npc: CreatureId,
        player: CreatureId,
        offer: &ServiceOffer,
    ) -> ScriptResult<()> {
        let mut resolved = self.resolve_service(npc, offer)?;
        resolved.price = self.service_discounted_price(player, &resolved);
        if resolved.premium && !self.player_is_premium(player) {
            return self.service_refuse(npc, "You need a premium account.");
        }
        let (level, blessings, pz_locked, vocation) = match self.creatures.get(player) {
            Some(CreatureKind::Player(p)) => (
                p.level,
                p.blessings,
                p.earliest_protection_zone_round > self.clock.round_nr,
                p.vocation_id,
            ),
            _ => return Err("service: player not found".into()),
        };
        if resolved.level > 0 && level < i32::try_from(resolved.level).unwrap_or(i32::MAX) {
            return self.service_refuse(npc, "You do not have the required level.");
        }
        if resolved.pz_clear && pz_locked {
            return self.service_refuse(npc, "You cannot do this while fighting.");
        }
        if matches!(resolved.kind, ServiceKind::Promote) && vocation == 0 {
            return self.service_refuse(npc, "You need a vocation first.");
        }
        if self.service_already(player, vocation, blessings, &resolved.kind) {
            return self.service_refuse(npc, "You already have this.");
        }
        if resolved.price > 0 && !self.service_can_pay(player, resolved.price, resolved.purse) {
            return self.service_refuse(npc, "You do not have enough money.");
        }
        self.service_charge(player, resolved.price, resolved.purse)?;
        self.service_grant(npc, player, &resolved)?;
        if !resolved.text.is_empty() {
            self.npc_say_line(npc, &resolved.text);
        }
        Ok(())
    }

    /// The offer's price less every discount whose quest value matches, never below 0.
    pub(crate) fn service_discounted_price(&self, player: CreatureId, offer: &ServiceOffer) -> u32 {
        let off: u32 = offer
            .discounts
            .iter()
            .filter(|d| self.player_quest_value_772(player, d.quest) == d.value)
            .map(|d| d.amount)
            .fold(0, u32::saturating_add);
        offer.price.saturating_sub(off)
    }

    fn resolve_service(&self, npc: CreatureId, offer: &ServiceOffer) -> ScriptResult<ServiceOffer> {
        let ServiceKind::Travel {
            destination: Some(name),
            ..
        } = &offer.kind
        else {
            return Ok(offer.clone());
        };
        let def_id = match self.creatures.get(npc) {
            Some(CreatureKind::Npc(n)) => n.definition,
            _ => return Err("travel: npc not found".into()),
        };
        let dest = self
            .npcs_db
            .get(def_id)
            .and_then(|def| {
                def.destinations
                    .iter()
                    .find(|d| d.name.eq_ignore_ascii_case(name))
            })
            .cloned()
            .ok_or_else(|| format!("travel: unknown destination {name}"))?;
        let mut resolved = offer.clone();
        resolved.kind = ServiceKind::Travel {
            x: dest.x,
            y: dest.y,
            z: dest.z,
            destination: Some(dest.name),
        };
        if dest.price > 0 {
            resolved.price = dest.price;
        }
        resolved.premium = resolved.premium || dest.premium;
        resolved.level = resolved.level.max(dest.level);
        Ok(resolved)
    }

    fn service_already(
        &self,
        player: CreatureId,
        vocation: i32,
        blessings: i8,
        kind: &ServiceKind,
    ) -> bool {
        match kind {
            ServiceKind::Bless { index } => {
                let Some(blessing) = tfs_rust_content::npcs::Blessing::from_index(*index) else {
                    return false;
                };
                // Five of the six blessings are kept as quest values 101-105 (that is
                // where `add_blessing` writes them), not in the mask.
                match blessing.quest_id() {
                    Some(quest) => self.player_get_storage(player, quest) >= 1,
                    None => (blessings & blessing.mask()) != 0,
                }
            }
            // Read like a 7.72 quest value (unset = 0, `crplayer.cc` zeroed `QuestValues`);
            // only 1 counts as promoted, so this matches the old -1 reader.
            ServiceKind::Promote => self.player_quest_value_772(player, STORAGE_PROMOTION) == 1,
            ServiceKind::Spell { spell } => match self.creatures.get(player) {
                Some(CreatureKind::Player(p)) => p
                    .persist
                    .as_ref()
                    .is_some_and(|b| persist_knows_spell_nr(&self.spells, &b.spells, *spell)),
                _ => false,
            },
            ServiceKind::Travel { .. } => {
                let _ = vocation;
                false
            }
        }
    }

    fn service_can_pay(&self, player: CreatureId, price: u32, purse: ServicePurse) -> bool {
        let coins = self.player_count_money(player);
        let have = match purse {
            ServicePurse::Inventory => coins,
            ServicePurse::Total => {
                let bank = match self.creatures.get(player) {
                    Some(CreatureKind::Player(p)) => p.economy.balance,
                    _ => 0,
                };
                coins.saturating_add(bank)
            }
        };
        have >= u64::from(price)
    }

    fn service_charge(
        &mut self,
        player: CreatureId,
        price: u32,
        purse: ServicePurse,
    ) -> ScriptResult<()> {
        if price == 0 {
            return Ok(());
        }
        match purse {
            ServicePurse::Inventory => {
                self.player_delete_money(player, i32::try_from(price).unwrap_or(i32::MAX))
            }
            ServicePurse::Total => {
                if player_remove_total_money(self, player, u64::from(price)) {
                    Ok(())
                } else {
                    Err("You do not have enough money.".into())
                }
            }
        }
    }

    fn service_grant(
        &mut self,
        npc: CreatureId,
        player: CreatureId,
        offer: &ServiceOffer,
    ) -> ScriptResult<()> {
        match &offer.kind {
            ServiceKind::Bless { index } => self.add_blessing(player, *index),
            ServiceKind::Promote => self.promote(player),
            ServiceKind::Spell { spell } => self.teach_spell(player, *spell),
            ServiceKind::Travel { x, y, z, .. } => {
                let origin = self
                    .creatures
                    .get(player)
                    .map(|k| k.position())
                    .ok_or_else(|| "travel: player not found".to_string())?;
                let dest = Position {
                    x: u16::try_from(*x).map_err(|_| format!("travel: bad x {x}"))?,
                    y: u16::try_from(*y).map_err(|_| format!("travel: bad y {y}"))?,
                    z: u8::try_from(*z).map_err(|_| format!("travel: bad z {z}"))?,
                };
                self.teleport(player, *x, *y, *z)?;
                self.broadcast_magic_effect(origin, TRAVEL_EFFECT);
                self.broadcast_magic_effect(dest, TRAVEL_EFFECT);
                if let Some(n) = self.creatures.npc_mut(npc) {
                    n.runtime.activity = NpcActivity::Idle;
                    n.runtime.focus = None;
                    n.runtime.player_sessions.remove(&player);
                }
                Ok(())
            }
        }
    }

    fn service_refuse(&mut self, npc: CreatureId, text: &str) -> ScriptResult<()> {
        self.npc_say_line(npc, text);
        Err(text.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{
        ensure_walkable_tile, insert_npc, insert_player, minimal_world, test_player,
    };
    use tfs_rust_common::Position;
    use tfs_rust_content::npcs::SourceSpan;

    fn offer(kind: ServiceKind, price: u32, purse: ServicePurse) -> ServiceOffer {
        ServiceOffer {
            kind,
            price,
            premium: false,
            level: 0,
            pz_clear: false,
            purse,
            text: String::new(),
            discounts: Vec::new(),
            span: SourceSpan::default(),
        }
    }

    fn fixture() -> (GameWorld, CreatureId, CreatureId) {
        let mut world = minimal_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, tfs_rust_common::ItemTypeId(100));
        let player = insert_player(&mut world, test_player("Pilgrim", pos));
        let npc = insert_npc(&mut world, "Monk", pos, 100);
        (world, player, npc)
    }

    #[test]
    fn not_enough_gold_leaves_blessings_unchanged() {
        let (mut world, player, npc) = fixture();
        let before = match world.creatures.get(player) {
            Some(CreatureKind::Player(p)) => p.blessings,
            _ => panic!("player"),
        };
        let err = world
            .apply_npc_service(
                npc,
                player,
                &offer(
                    ServiceKind::Bless { index: 1 },
                    10_000,
                    ServicePurse::Inventory,
                ),
            )
            .expect_err("short gold");
        assert!(err.to_string().contains("enough money"));
        match world.creatures.get(player) {
            Some(CreatureKind::Player(p)) => assert_eq!(p.blessings, before),
            _ => panic!("player"),
        }
        assert_eq!(world.player_count_money(player), 0);
    }

    #[test]
    fn total_purse_can_spend_bank() {
        let (mut world, player, npc) = fixture();
        if let Some(p) = world.creatures.player_mut(player) {
            p.economy.balance = 10_000;
        }
        world
            .apply_npc_service(
                npc,
                player,
                &offer(ServiceKind::Bless { index: 1 }, 10_000, ServicePurse::Total),
            )
            .expect("bank pays");
        match world.creatures.get(player) {
            Some(CreatureKind::Player(p)) => {
                assert_ne!(p.blessings, 0);
                assert_eq!(p.economy.balance, 0);
            }
            _ => panic!("player"),
        }
    }

    #[test]
    fn discounts_take_matching_quest_values_off_the_price() {
        let (mut world, player, npc) = fixture();
        world
            .player_set_storage(player, 80_000, 1)
            .expect("storage");
        world
            .player_set_storage(player, 80_001, 2)
            .expect("storage");
        let mut travel = offer(ServiceKind::Bless { index: 1 }, 25, ServicePurse::Total);
        travel.discounts = vec![
            tfs_rust_content::npcs::ServiceDiscount {
                quest: 80_000,
                value: 1,
                amount: 10,
            },
            tfs_rust_content::npcs::ServiceDiscount {
                quest: 80_001,
                value: 1,
                amount: 10,
            },
        ];
        assert_eq!(world.service_discounted_price(player, &travel), 15);
        world
            .player_set_storage(player, 80_001, 1)
            .expect("storage");
        assert_eq!(world.service_discounted_price(player, &travel), 5);
        travel.price = 15;
        assert_eq!(world.service_discounted_price(player, &travel), 0);
        if let Some(p) = world.creatures.player_mut(player) {
            p.economy.balance = 5;
        }
        travel.price = 25;
        world
            .apply_npc_service(npc, player, &travel)
            .expect("discounted price is affordable");
        match world.creatures.get(player) {
            Some(CreatureKind::Player(p)) => assert_eq!(p.economy.balance, 0),
            _ => panic!("player"),
        }
    }
}
