//! Lua Gap 3 script writes — tools-script verbs (`addSkillTries`, tile/game create, target combat).
//!
//! Domain: TFS `luascript.cpp` (`luaPlayerAddSkillTries`, `luaTileAddItem`,
//! `luaGameCreateItem`, `luaDoTargetCombat`).
//! Outcomes: 772 skill tries via `skill_increase`; PZ-lock is a read (`earliest_protection_zone_round`).

use slotmap::Key;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::CombatType;

use crate::combat::aoe::combat_type_from_lua;
use crate::combat::{CombatDamage, CombatParams};
use crate::creature::CreatureKind;
use crate::cylinder::CylinderFlags;
use crate::game_world::GameWorld;
use crate::item::Item;
use crate::player::combat::SkillNr;
use crate::return_value::ReturnValue;
use tfs_rust_lua::ScriptResult;

impl GameWorld {
    /// `player:addSkillTries(skill, tries)` — `luaPlayerAddSkillTries` → `addSkillAdvance`.
    ///
    /// Does **not** multiply by `rateSkill`. The data-pack wrapper
    /// (`data/lib/core/player.lua`) sets `APPLY_SKILL_MULTIPLIER = false` so TFS
    /// `Player:onGainSkillTries` returns the raw try count.
    pub fn lua_script_add_skill_tries(
        &mut self,
        creature_u64: u64,
        skill: i32,
        tries: u64,
    ) -> ScriptResult<bool> {
        let Some(cid) = self.resolve_creature_u64(creature_u64) else {
            return Ok(false);
        };
        let Some(skill_nr) = SkillNr::from_tfs_skill_id(skill) else {
            // C++ still returns `true` when the player userdata exists.
            return Ok(self.creatures.player(cid).is_some());
        };
        if self.creatures.player(cid).is_none() {
            return Ok(false);
        }
        let tries = self.script_skill_tries(cid, skill_nr.try_index(), tries);
        let profile = self.mechanics.profile;
        let levels_gained = {
            let hooks = &self.mechanics.hooks;
            let Some(p) = self.creatures.player_mut(cid) else {
                return Ok(false);
            };
            p.skill_increase(skill_nr, tries, &profile, hooks)
        };
        self.notify_skill_tries_gained(cid, skill_nr, levels_gained);
        Ok(true)
    }

    /// Whether the client can show the item. One it does not have stops it, so scripts and
    /// gamemasters cannot create such an item.
    pub(crate) fn client_has_item(&self, item_type: ItemTypeId) -> bool {
        let Some(client) = self.codec.client_limits() else {
            return true;
        };
        let known = (self.items_db.items.get(&item_type))
            .is_none_or(|it| client.items.contains(&it.client_id));
        if !known {
            tracing::warn!(%item_type, "not created: the client does not have this item");
        }
        known
    }

    fn lua_create_item_instance(&self, item_type: ItemTypeId, count: u16) -> Option<Item> {
        if !self.client_has_item(item_type) {
            return None;
        }
        let it = self.items_db.items.get(&item_type)?;
        Some(Item::from_item_type(it, count))
    }

    /// SlotMap id for Lua after a successful create. Hydrates containers
    /// (TFS `Item::CreateItem` returns `Container` for container types).
    fn lua_created_item_script_id(&mut self, iid: crate::ids::ItemId) -> u64 {
        self.hydrate_container_if_needed(iid);
        iid.data().as_ffi()
    }

    /// `tile:addItem(itemId[, count[, flags]])` — `luaTileAddItem` → `internalAddItem`.
    /// Returns the SlotMap id that landed on the tile (may differ after stack merge).
    pub fn lua_script_tile_add_item(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        item_type: ItemTypeId,
        count: u16,
        flags: u32,
    ) -> ScriptResult<Option<u64>> {
        let pos = Position { x, y, z };
        if self.map.get_tile(pos).is_none() {
            return Ok(None);
        }
        let Some(item) = self.lua_create_item_instance(item_type, count) else {
            return Ok(None);
        };
        let iid = self.items.insert(item);
        let cyl_flags = CylinderFlags { bits: flags };
        match self.internal_add_item_to_tile(pos, iid, cyl_flags) {
            Ok(landed) => Ok(Some(self.lua_created_item_script_id(landed))),
            Err(_) => {
                self.items.remove(iid);
                Ok(None)
            }
        }
    }

    /// `Game.createItem(itemId[, count[, position]])` — `luaGameCreateItem`.
    ///
    /// With a position: `internalAddItem` + `FLAG_NOLIMIT`. Without: detached SlotMap item.
    /// Container types are hydrated (TFS `Item::CreateItem` → `Container`).
    pub fn lua_script_game_create_item(
        &mut self,
        item_type: ItemTypeId,
        count: u16,
        position: Option<(u16, u16, u8)>,
    ) -> ScriptResult<Option<u64>> {
        let Some(item) = self.lua_create_item_instance(item_type, count) else {
            return Ok(None);
        };
        let iid = self.items.insert(item);
        let Some((x, y, z)) = position else {
            return Ok(Some(self.lua_created_item_script_id(iid)));
        };
        let pos = Position { x, y, z };
        if self.map.get_tile(pos).is_none() {
            self.items.remove(iid);
            return Ok(None);
        }
        match self.internal_add_item_to_tile(pos, iid, CylinderFlags::NO_LIMIT) {
            Ok(landed) => Ok(Some(self.lua_created_item_script_id(landed))),
            Err(_) => {
                self.items.remove(iid);
                Ok(None)
            }
        }
    }

    /// `Game.createTile(position[, isDynamic])` — `luaGameCreateTile`.
    /// Get-or-create. `is_dynamic` is accepted (TFS DynamicTile vs StaticTile) but unused.
    pub fn lua_script_game_create_tile(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        _is_dynamic: bool,
    ) -> ScriptResult<()> {
        let pos = Position { x, y, z };
        if self.map.get_tile(pos).is_none() {
            self.map.insert_tile(pos, crate::tile::Tile::empty_normal());
        }
        Ok(())
    }

    /// `doTargetCombat` / `doTargetCombatHealth` — `luaDoTargetCombat`.
    /// Single target; `attacker = None` is environment damage (`cid == 0`).
    pub fn lua_script_target_combat_health(
        &mut self,
        attacker_u64: Option<u64>,
        target_u64: u64,
        combat_type_lua: i32,
        damage_min: i32,
        damage_max: i32,
        effect: i32,
    ) -> ScriptResult<bool> {
        let Some(target_id) = self.resolve_creature_u64(target_u64) else {
            return Ok(false);
        };
        let attacker_id = attacker_u64.and_then(|id| self.resolve_creature_u64(id));
        let combat_type = combat_type_from_lua(combat_type_lua);
        // TFS `Combat::canDoCombat` group flags — `doTargetCombat` is the
        // single-target back door around `Combat:execute`. Healing still applies.
        if combat_type != CombatType::Healing
            && let Some(attacker) = attacker_id
            && (self.player_group_blocks_attack_on(attacker, target_id)
                || self.protection_level_blocks(attacker, target_id))
        {
            if let Some(conn) = self.conn_for_creature(attacker) {
                let rv = match self.creatures.get(target_id) {
                    Some(CreatureKind::Player(_)) => ReturnValue::YouMayNotAttackThisPlayer,
                    _ => ReturnValue::YouMayNotAttackThisCreature,
                };
                self.send_cancel_message(conn, rv);
            }
            return Ok(false);
        }
        let target_pos = self
            .creatures
            .get(target_id)
            .map_or(Position { x: 0, y: 0, z: 0 }, |k| k.position());

        let value = crate::combat::uniform_random_glibc(&self.parity_rng, damage_min, damage_max);
        let notify_snap = self.combat_notify_snapshot(target_id);
        let mut physical_armor: Option<i32> = None;
        let signed_value = if combat_type == CombatType::Healing {
            value.max(0)
        } else if combat_type == CombatType::Physical {
            let (abs_dmg, armor) =
                self.mitigate_physical_spell_damage(target_id, target_pos, value, false, false);
            physical_armor = armor;
            -abs_dmg
        } else {
            -value.abs()
        };

        let damage = CombatDamage {
            primary: (combat_type, signed_value),
            secondary: (CombatType::Undefined, 0),
        };
        let params = CombatParams {
            origin: crate::combat::HitOrigin::Spell,
            primary_type: combat_type,
            dispel: None,
            apply_condition: None,
            armor: physical_armor,
            full_player_damage: false,
        };
        self.combat_execute_with_stimulus(attacker_id, target_id, &damage, &params);

        if effect > 0 {
            self.broadcast_magic_effect(target_pos, effect as u8);
        }

        // Damage notifies inside `combat_execute_with_stimulus` (`TCreature::Damage`).
        if combat_type == CombatType::Healing
            && let Some(snap) = notify_snap
        {
            self.notify_creature_healed(target_id, snap);
        }
        Ok(true)
    }

    /// `player:setGhostMode(enabled)` — TVP `luaPlayerSetGhostMode` (`luascript.cpp`).
    ///
    /// Non-access spectators get `0x6C` on enter and `0x6A` on leave. Self and
    /// access players keep the body and get `0x8E` (empty outfit, then the real
    /// one). An outfit packet after `0x6C` is what crashes the 772 client.
    pub fn lua_script_set_ghost_mode(
        &mut self,
        creature_u64: u64,
        enabled: bool,
    ) -> ScriptResult<()> {
        let Some(cid) = self.resolve_creature_u64(creature_u64) else {
            return Ok(());
        };
        let Some(p) = self.creatures.player(cid) else {
            return Ok(());
        };
        if p.ghost_mode == enabled {
            return Ok(());
        }
        let pos = p.base.position;
        let invisible = p.base.is_invisible();
        let spectators: Vec<(tfs_rust_common::ConnId, crate::ids::CreatureId)> = self
            .spectator_conns_via_grid(pos)
            .into_iter()
            .filter_map(|conn| {
                let viewer = *self.sessions.conn_to_creature.get(&conn)?;
                (viewer != cid).then_some((conn, viewer))
            })
            .collect();

        if let Some(p) = self.creatures.player_mut(cid) {
            p.ghost_mode = enabled;
        }

        // `Player::sendCreatureChangeVisible`: lookType 0 is the 772 sparkle.
        // Skipped while an Invisible condition is up (`luascript.cpp` `isInvisible`).
        let outfit_bytes = {
            let Some(kind) = self.creatures.get(cid) else {
                return Ok(());
            };
            let wire_id = crate::login_out::creature_wire_id(cid, kind);
            let outfit = if enabled {
                tfs_rust_net::creature_encode::OutfitWire::default()
            } else {
                let o = &kind.base().outfit;
                tfs_rust_net::creature_encode::OutfitWire {
                    look_type: o.look_type.max(0) as u16,
                    look_head: o.look_head.clamp(0, 255) as u8,
                    look_body: o.look_body.clamp(0, 255) as u8,
                    look_legs: o.look_legs.clamp(0, 255) as u8,
                    look_feet: o.look_feet.clamp(0, 255) as u8,
                    look_addons: o.look_addons.clamp(0, 255) as u8,
                    look_mount: crate::login_out::wire_look_mount(o),
                    look_type_ex: 0,
                }
            };
            self.codec
                .encode_creature_outfit(wire_id, &self.codec.known_look(outfit))
                .into_bytes()
        };
        if !invisible && let Some(own) = self.sessions.creature_to_conn.get(&cid).copied() {
            self.enqueue_outgoing(own, outfit_bytes.clone());
        }

        // Index after the flag flip. `getClientIndexOfCreature` still returns the
        // target (the body the client currently has) and skips other creatures
        // that client never drew.
        let remove_indexes = if enabled {
            let snap = crate::walk::capture_creature_stack_snapshot(self, pos);
            Some(crate::walk::stack_indexes_for_snapshot(self, &snap, cid))
        } else {
            None
        };

        for (conn, viewer) in spectators {
            let access = self.player_is_access_player(viewer);
            if access {
                if !invisible {
                    self.enqueue_outgoing(conn, outfit_bytes.clone());
                }
                continue;
            }
            // Invisible players are already absent from other clients' tiles.
            // TVP still removes them because those clients keep invisible players.
            if invisible {
                continue;
            }
            if let Some((ref stack_772, ref stack_otc)) = remove_indexes {
                let stack_raw = crate::walk::stack_for_viewer(self, stack_772, stack_otc, viewer);
                self.send_creature_remove_to_conn(conn, cid, pos, stack_raw);
            } else {
                self.send_creature_appear_to_conn(conn, viewer, cid, pos);
            }
        }

        // VIP list reads ghost as offline for non-access watchers.
        self.broadcast_vip_status(cid, true);
        if !enabled {
            self.monsters_notice_revealed_player(cid, pos);
        }
        Ok(())
    }

    /// `creature:remove()` — TFS `luaCreatureRemove`. Players: save, forced logout, close TCP.
    // crplayer.cc:231-245 ~TPlayer saves before the body leaves; connections.cc:275-296 closes.
    pub fn lua_script_creature_remove(&mut self, creature_u64: u64) -> ScriptResult<()> {
        let Some(cid) = self.resolve_creature_u64(creature_u64) else {
            return Ok(());
        };
        if self.creatures.player(cid).is_some() {
            match self.build_player_save_data(cid) {
                Ok(data) => self.queue_player_save(data, "lua remove"),
                Err(e) => tracing::warn!(?e, ?cid, "lua remove: player save snapshot failed"),
            }
            if let Some(conn) = self.sessions.creature_to_conn.get(&cid).copied() {
                self.player_logout(conn, cid, true, true);
                // The game loop closes the socket; the mapping is already gone, so the
                // queued kick neither saves nor removes the body again.
                self.sessions.idle_kicks.push((conn, true));
                return Ok(());
            }
        }
        self.remove_creature(cid);
        Ok(())
    }
}

#[cfg(test)]
#[path = "game_world_lua_tools_tests.rs"]
mod tests;
