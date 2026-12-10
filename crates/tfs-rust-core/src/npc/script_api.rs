//! Lua `Npc` methods that change the NPC itself: speech bubble and ending a conversation.
//!
//! TFS-layer API only; 7.72 NPC scripts have no equivalent.

use crate::creature::NpcActivity;
use crate::game_world::GameWorld;

impl GameWorld {
    /// `npc:setSpeechBubble(type)`. Spectators see it the next time the NPC appears on
    /// their screen (the 7.72 protocol has no speech-bubble update packet).
    pub fn npc_lua_set_speech_bubble_u64(
        &mut self,
        npc_u64: u64,
        bubble: u8,
    ) -> Result<(), String> {
        let npc = self
            .resolve_creature_u64(npc_u64)
            .ok_or_else(|| "npc not found".to_string())?;
        let n = self.creatures.npc_mut(npc).ok_or("not an npc")?;
        n.speech_bubble = bubble;
        Ok(())
    }

    /// `npc:endConversation([player])`: end a conversation quietly, without a farewell.
    /// With no player it ends the current one. The player also leaves the waiting queue,
    /// and a per-player NPC forgets that player's topic and price.
    pub fn npc_lua_end_conversation_u64(
        &mut self,
        npc_u64: u64,
        player_u64: Option<u64>,
    ) -> Result<(), String> {
        let npc = self
            .resolve_creature_u64(npc_u64)
            .ok_or_else(|| "npc not found".to_string())?;
        let player = match player_u64 {
            None => None,
            Some(id) => Some(
                self.resolve_creature_u64(id)
                    .ok_or_else(|| "player not found".to_string())?,
            ),
        };
        let n = self.creatures.npc_mut(npc).ok_or("not an npc")?;
        let Some(player) = player.or(n.runtime.focus) else {
            return Ok(());
        };
        n.runtime.player_sessions.remove(&player);
        n.runtime.queue.retain(|q| q.player != player);
        if n.runtime.focus == Some(player) {
            n.runtime.focus = None;
            n.runtime.activity = NpcActivity::Idle;
            n.runtime.topic = 0;
        }
        Ok(())
    }
}
