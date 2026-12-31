//! The cooldowns of 10.98: a spell waits for itself and for its groups, and the client is told
//! both (0xA4, 0xA5) for its cooldown bar.
//!
//! Domain: TFS 1.4.2 `Spell::playerSpellCheck` and `Spell::postCastSpell` (`spells.cpp`). The
//! numbers are in `data/versions/1098/spell_cooldowns.ron`; the other versions have no such file
//! and keep their own exhaustion.

use tfs_rust_content::spell_cooldowns::SpellCooldown;
use tfs_rust_net::outgoing_extra::{send_spell_cooldown, send_spell_group_cooldown};

use crate::game_world::GameWorld;
use crate::ids::CreatureId;

impl GameWorld {
    /// Whether nothing of `cooldown` still runs for the player.
    pub(crate) fn spell_cooldown_over(&self, cid: CreatureId, cooldown: &SpellCooldown) -> bool {
        let now = self.clock.server_ms;
        let own = self.creatures.player(cid).is_none_or(|p| {
            p.spell_cooldown_end
                .get(&u16::from(cooldown.id))
                .is_none_or(|&end| now >= end)
        });
        own && cooldown
            .groups
            .iter()
            .all(|&(group, _)| self.spell_group_ready(cid, group, now))
    }

    /// Start `cooldown` after a cast, and tell the client.
    pub(crate) fn start_spell_cooldown(&mut self, cid: CreatureId, cooldown: &SpellCooldown) {
        if self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_HAS_NO_EXHAUSTION) {
            return;
        }
        let mut packets = Vec::new();
        if cooldown.id != 0 && cooldown.own_ms > 0 {
            let end = self.clock.server_ms + u64::from(cooldown.own_ms);
            if let Some(p) = self.creatures.player_mut(cid) {
                p.spell_cooldown_end.insert(u16::from(cooldown.id), end);
            }
            packets.push(send_spell_cooldown(cooldown.id, cooldown.own_ms));
        }
        for &(group, ms) in cooldown.groups.iter().filter(|(_, ms)| *ms > 0) {
            self.player_apply_spell_group_exhaust(cid, group, u64::from(ms));
            packets.push(send_spell_group_cooldown(group, ms));
        }
        if let Some(conn) = self.conn_for_creature(cid) {
            for packet in packets {
                self.enqueue_outgoing(conn, packet.into_bytes());
            }
        }
    }
}
