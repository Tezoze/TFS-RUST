//! Immediate NPC dialogue mutation host (NPC-5).
//!
//! Domain: TFS-style `Npc` actions on the game thread.
//! 772 outcomes: left-to-right `TBehaviourDatabase::react` mutations (`crnonpl.cc:1085-1291`)
//! with no rollback on partial failure.

use crate::ids::CreatureId;
use tfs_rust_lua::{ScriptError, ScriptResult};

/// Game-thread host for standard dialogue mutations.
///
/// Implemented by [`crate::game_world::GameWorld`]. Failures return `Err` and are
/// logged by the caller; already-applied actions remain applied.
pub trait NpcActionHost {
    fn create_item(
        &mut self,
        player: CreatureId,
        item_id: i32,
        count: i32,
        data: i32,
    ) -> ScriptResult<()>;
    fn delete_item(
        &mut self,
        player: CreatureId,
        item_id: i32,
        count: i32,
        data: i32,
    ) -> ScriptResult<()>;
    fn create_money(&mut self, player: CreatureId, amount: i32) -> ScriptResult<()>;
    fn delete_money(&mut self, player: CreatureId, amount: i32) -> ScriptResult<()>;
    fn set_hp(&mut self, player: CreatureId, value: i32) -> ScriptResult<()>;
    fn set_poison(&mut self, player: CreatureId, cycles: i32, param: i32) -> ScriptResult<()>;
    fn set_burning(&mut self, player: CreatureId, cycles: i32, param: i32) -> ScriptResult<()>;
    fn effect_me(&mut self, npc: CreatureId, effect_id: u16) -> ScriptResult<()>;
    fn effect_opp(&mut self, player: CreatureId, effect_id: u16) -> ScriptResult<()>;
    fn set_quest_value(&mut self, player: CreatureId, id: u32, value: i32) -> ScriptResult<()>;
    fn set_profession(&mut self, player: CreatureId, vocation: i32) -> ScriptResult<()>;
    fn teach_spell(&mut self, player: CreatureId, spell: i32) -> ScriptResult<()>;
    /// TVP `Bless(n)` — set blessing bit `n-1` (1-based).
    fn add_blessing(&mut self, player: CreatureId, index: i32) -> ScriptResult<()> {
        let _ = (player, index);
        Ok(())
    }
    /// TVP `Town(n)` — `setTown` by numeric id, no teleport.
    fn set_town(&mut self, player: CreatureId, town_id: i32) -> ScriptResult<()> {
        let _ = (player, town_id);
        Ok(())
    }
    /// TVP `Promote` — promoted vocation + storage 30018.
    fn promote(&mut self, player: CreatureId) -> ScriptResult<()> {
        let _ = player;
        Ok(())
    }
    /// `Idle` after speech: NPC enters LEAVING at once so later actions (Teleport) do not
    /// trigger a VANISH reply (`crnonpl.c` `TBehaviourDatabase::react` action 7 /
    /// `TNPC::CreatureMoveStimulus`).
    fn begin_leaving(&mut self, npc: CreatureId) {
        let _ = npc;
    }
    fn summon(&mut self, npc: CreatureId, monster: &str) -> ScriptResult<()>;
    fn teleport(&mut self, player: CreatureId, x: i32, y: i32, z: i32) -> ScriptResult<()>;
    /// `pos = None` → use NPC home coordinates (772 bare `StartPosition`).
    fn set_start_position(
        &mut self,
        player: CreatureId,
        npc: CreatureId,
        pos: Option<(i32, i32, i32)>,
    ) -> ScriptResult<(i32, i32, i32)>;

    /// Open the catalog stored on this NPC.
    fn open_defined_shop(&mut self, npc: CreatureId, player: CreatureId) -> ScriptResult<()> {
        let _ = (npc, player);
        Err("shop is not available".into())
    }

    /// Say the NPC destination list.
    fn list_destinations(&mut self, npc: CreatureId, player: CreatureId) -> ScriptResult<()> {
        let _ = (npc, player);
        Err("destinations are not available".into())
    }

    /// Bless, promote, teach, or travel after one requirement check.
    fn offer_service(
        &mut self,
        npc: CreatureId,
        player: CreatureId,
        offer: &tfs_rust_content::npcs::ServiceOffer,
    ) -> ScriptResult<()> {
        let _ = (npc, player, offer);
        Err("service is not available".into())
    }

    /// Start (`true`) or stop collecting this NPC's `npc:say` and service lines while a
    /// rule's actions run, so they become replies in order.
    fn collect_npc_lines(&mut self, npc: CreatureId, on: bool) {
        let _ = (npc, on);
    }

    /// Lines collected since the last call (see [`Self::collect_npc_lines`]).
    fn take_npc_lines(&mut self, npc: CreatureId) -> Vec<String> {
        let _ = npc;
        Vec::new()
    }

    /// NPC-7: invoke a custom Lua action callback.
    fn invoke_custom_action(
        &mut self,
        npc: CreatureId,
        player: CreatureId,
        callback_id: tfs_rust_content::npcs::NpcCallbackId,
    ) -> ScriptResult<()>;

    /// Like [`Self::invoke_custom_action`], with the conversation registers the callback
    /// may read and change.
    fn invoke_custom_action_with_vars(
        &mut self,
        npc: CreatureId,
        player: CreatureId,
        callback_id: tfs_rust_content::npcs::NpcCallbackId,
        vars: &mut tfs_rust_content::npcs::NpcCustomVars,
    ) -> ScriptResult<()> {
        let _ = vars;
        self.invoke_custom_action(npc, player, callback_id)
    }
}

/// Logging context for a failed action.
#[derive(Debug, Clone)]
pub struct ActionFailCtx<'a> {
    pub npc_name: &'a str,
    pub player: CreatureId,
    pub rule_span: &'a str,
    pub action_index: usize,
}

pub fn log_action_failure(ctx: &ActionFailCtx<'_>, err: &ScriptError) {
    tracing::warn!(
        npc = %ctx.npc_name,
        player = ?ctx.player,
        rule = %ctx.rule_span,
        action = ctx.action_index,
        "{err}"
    );
}
