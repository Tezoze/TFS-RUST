//! One borrow of the world shared by NPC dialogue reads and mutations.
//!
//! A dialogue reaction evaluates expressions (`Count(...)`, `QuestValue(...)`, `Random(...)`)
//! through `EvalContext` closures while matching and while applying actions, and it mutates the
//! world through [`NpcActionHost`] / [`CustomPredicateHost`] in between. Both sides go through
//! this `RefCell`, so a read and a mutation can never overlap; they alternate, exactly as the
//! 772 reaction does (`crnonpl.cc:1085-1291` `TBehaviourDatabase::react`, left to right).

use std::cell::RefCell;

use tfs_rust_content::npcs::{NpcCallbackId, ServiceOffer};

use super::actions::NpcActionHost;
use super::match_rule::CustomPredicateHost;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use tfs_rust_lua::ScriptResult;

/// Mutation host over the shared world borrow.
pub(super) struct SharedWorldHost<'a, 'w> {
    pub world: &'a RefCell<&'w mut GameWorld>,
    pub npc_id: CreatureId,
    pub player: CreatureId,
}

impl CustomPredicateHost for SharedWorldHost<'_, '_> {
    fn eval_custom(&mut self, callback_id: NpcCallbackId) -> bool {
        let mut world = self.world.borrow_mut();
        crate::lua::scope::fire_npc_custom_predicate(
            &mut world,
            self.npc_id,
            self.player,
            callback_id,
        )
    }
}

impl NpcActionHost for SharedWorldHost<'_, '_> {
    fn create_item(
        &mut self,
        player: CreatureId,
        item_id: i32,
        count: i32,
        data: i32,
    ) -> ScriptResult<()> {
        NpcActionHost::create_item(&mut **self.world.borrow_mut(), player, item_id, count, data)
    }
    fn delete_item(
        &mut self,
        player: CreatureId,
        item_id: i32,
        count: i32,
        data: i32,
    ) -> ScriptResult<()> {
        NpcActionHost::delete_item(&mut **self.world.borrow_mut(), player, item_id, count, data)
    }
    fn create_money(&mut self, player: CreatureId, amount: i32) -> ScriptResult<()> {
        NpcActionHost::create_money(&mut **self.world.borrow_mut(), player, amount)
    }
    fn delete_money(&mut self, player: CreatureId, amount: i32) -> ScriptResult<()> {
        NpcActionHost::delete_money(&mut **self.world.borrow_mut(), player, amount)
    }
    fn set_hp(&mut self, player: CreatureId, value: i32) -> ScriptResult<()> {
        NpcActionHost::set_hp(&mut **self.world.borrow_mut(), player, value)
    }
    fn set_poison(&mut self, player: CreatureId, cycles: i32, param: i32) -> ScriptResult<()> {
        NpcActionHost::set_poison(&mut **self.world.borrow_mut(), player, cycles, param)
    }
    fn set_burning(&mut self, player: CreatureId, cycles: i32, param: i32) -> ScriptResult<()> {
        NpcActionHost::set_burning(&mut **self.world.borrow_mut(), player, cycles, param)
    }
    fn effect_me(&mut self, npc: CreatureId, effect_id: u16) -> ScriptResult<()> {
        NpcActionHost::effect_me(&mut **self.world.borrow_mut(), npc, effect_id)
    }
    fn effect_opp(&mut self, player: CreatureId, effect_id: u16) -> ScriptResult<()> {
        NpcActionHost::effect_opp(&mut **self.world.borrow_mut(), player, effect_id)
    }
    fn set_quest_value(&mut self, player: CreatureId, id: u32, value: i32) -> ScriptResult<()> {
        NpcActionHost::set_quest_value(&mut **self.world.borrow_mut(), player, id, value)
    }
    fn set_profession(&mut self, player: CreatureId, vocation: i32) -> ScriptResult<()> {
        NpcActionHost::set_profession(&mut **self.world.borrow_mut(), player, vocation)
    }
    fn teach_spell(&mut self, player: CreatureId, spell: i32) -> ScriptResult<()> {
        NpcActionHost::teach_spell(&mut **self.world.borrow_mut(), player, spell)
    }
    fn add_blessing(&mut self, player: CreatureId, index: i32) -> ScriptResult<()> {
        NpcActionHost::add_blessing(&mut **self.world.borrow_mut(), player, index)
    }
    fn set_town(&mut self, player: CreatureId, town_id: i32) -> ScriptResult<()> {
        NpcActionHost::set_town(&mut **self.world.borrow_mut(), player, town_id)
    }
    fn promote(&mut self, player: CreatureId) -> ScriptResult<()> {
        NpcActionHost::promote(&mut **self.world.borrow_mut(), player)
    }
    fn summon(&mut self, npc: CreatureId, monster: &str) -> ScriptResult<()> {
        NpcActionHost::summon(&mut **self.world.borrow_mut(), npc, monster)
    }
    fn begin_leaving(&mut self, npc: CreatureId) {
        NpcActionHost::begin_leaving(&mut **self.world.borrow_mut(), npc);
    }
    fn teleport(&mut self, player: CreatureId, x: i32, y: i32, z: i32) -> ScriptResult<()> {
        NpcActionHost::teleport(&mut **self.world.borrow_mut(), player, x, y, z)
    }
    fn set_start_position(
        &mut self,
        player: CreatureId,
        npc: CreatureId,
        pos: Option<(i32, i32, i32)>,
    ) -> ScriptResult<(i32, i32, i32)> {
        NpcActionHost::set_start_position(&mut **self.world.borrow_mut(), player, npc, pos)
    }
    fn open_defined_shop(&mut self, npc: CreatureId, player: CreatureId) -> ScriptResult<()> {
        NpcActionHost::open_defined_shop(&mut **self.world.borrow_mut(), npc, player)
    }
    fn collect_npc_lines(&mut self, npc: CreatureId, on: bool) {
        NpcActionHost::collect_npc_lines(&mut **self.world.borrow_mut(), npc, on);
    }
    fn take_npc_lines(&mut self, npc: CreatureId) -> Vec<String> {
        NpcActionHost::take_npc_lines(&mut **self.world.borrow_mut(), npc)
    }
    fn list_destinations(&mut self, npc: CreatureId, player: CreatureId) -> ScriptResult<()> {
        NpcActionHost::list_destinations(&mut **self.world.borrow_mut(), npc, player)
    }
    fn offer_service(
        &mut self,
        npc: CreatureId,
        player: CreatureId,
        offer: &ServiceOffer,
    ) -> ScriptResult<()> {
        NpcActionHost::offer_service(&mut **self.world.borrow_mut(), npc, player, offer)
    }
    fn invoke_custom_action(
        &mut self,
        npc: CreatureId,
        player: CreatureId,
        callback_id: NpcCallbackId,
    ) -> ScriptResult<()> {
        NpcActionHost::invoke_custom_action(
            &mut **self.world.borrow_mut(),
            npc,
            player,
            callback_id,
        )
    }
    fn invoke_custom_action_with_vars(
        &mut self,
        npc: CreatureId,
        player: CreatureId,
        callback_id: NpcCallbackId,
        vars: &mut tfs_rust_content::npcs::NpcCustomVars,
    ) -> ScriptResult<()> {
        NpcActionHost::invoke_custom_action_with_vars(
            &mut **self.world.borrow_mut(),
            npc,
            player,
            callback_id,
            vars,
        )
    }
}
