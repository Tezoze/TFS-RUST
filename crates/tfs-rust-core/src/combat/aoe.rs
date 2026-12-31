//! AoE combat execution from Lua `Combat:execute()` — PC-3a.
//!
//! C++ reference:
//! - 772 `ExecuteCircleSpell` — `tibia-game-master/src/magic.cc:459` iterates
//!   rings `0..=R`, checks `ThrowPossible` + `IsProtectionZone` per tile, then
//!   calls `Impact->handleField` + `Impact->handleCreature` per creature on the tile.
//! - 1098 `Combat::doCombat(caster, position)` — `src/combat.cpp:737` resolves
//!   the area tile list, checks `canDoCombat` per tile, and applies damage to
//!   every creature on each tile via `doAreaCombat` (`combat.cpp:929`).
//! - 1098 `luaCombatExecute` — `src/luascript.cpp:13198` dispatches on variant
//!   type (NUMBER → target, POSITION/TARGETPOSITION → area).
//! - Tile item create — `Combat::combatTileEffects` — `combat.cpp:557`.
//! - Distance FX — `Combat::postCombatEffects` — `combat.cpp:643`.

use tfs_rust_common::ItemTypeId;

use tfs_rust_common::Position;
use tfs_rust_common::enums::{CombatType, ConditionType, WorldType, ZoneType};
use tfs_rust_lua::CombatExecuteRequest;

use crate::combat::{CombatDamage, CombatParams, apply_condition};
use crate::creature::{CreatureKind, roll_target_defense};
use crate::cylinder::CylinderFlags;
use crate::game_world::GameWorld;
use crate::game_world::chat::{active_condition_from_apply_spec, condition_type_from_lua};
use crate::ids::CreatureId;
use crate::item::Item;
use crate::item::attributes::ItemAttributes;
use crate::login_out::creature_wire_id;
use crate::return_value::ReturnValue;
use tfs_rust_lua::ScriptResult;

/// Tile iteration result from 772 `ExecuteCircleSpell` filtering (`magic.cc:468-500`).
///
/// `tiles` is every position that passed PZ + LoS checks; `targets` is every
/// `(creature, tile)` pair from those tiles (after caster/NPC filtering).
/// Callers broadcast effects, create fields, and apply impacts from these lists.
pub(crate) struct AreaIteration {
    /// All tile positions that passed PZ + LoS filtering.
    pub tiles: Vec<Position>,
    /// Creatures on passing tiles: `(creature_id, tile_position)`.
    pub targets: Vec<(CreatureId, Position)>,
}

impl GameWorld {
    /// Physical spell mitigation — 772 `TDamageImpact` AllowDefense + `Damage()` armor.
    ///
    /// C++: `magic.cc:147-151` (`GetDefendDamage`); `crmain.cc:624-629` (`GetArmorStrength`).
    /// TFS domain: `COMBAT_PARAM_BLOCKSHIELD` / `BLOCKARMOR`. Shared by Lua AoE and
    /// monster CASTING (`AllowDefense=true` always for physical impacts).
    ///
    /// H1 — Armor is no longer subtracted here; it is returned as `Some(armor)` for the
    /// caller to pass via `CombatParams::armor` so `combat_execute_with_stimulus` applies
    /// it after PvP-half/absorb (`crmain.cc:624-630`). Defense is still rolled here (C++
    /// `GetDefendDamage` runs before `Damage()`).
    ///
    /// Returns `(post-defense magnitude, optional armor value)`. Broadcasts poff (3)
    /// when defense fully absorbs.
    pub(crate) fn mitigate_physical_spell_damage(
        &mut self,
        target_id: CreatureId,
        target_pos: Position,
        raw_magnitude: i32,
        block_shield: bool,
        block_armor: bool,
    ) -> (i32, Option<i32>) {
        let mut abs_dmg = raw_magnitude.abs();
        if abs_dmg <= 0 {
            return (0, None);
        }
        let profile = self.mechanics.profile;
        let server_ms = self.clock.server_ms;
        let mut defense_snap = self.melee_defense_snapshot_for(target_id);
        if block_shield {
            let defense_gate_passed = self
                .creatures
                .get(target_id)
                .is_some_and(|k| server_ms >= k.base().earliest_defend_ms);
            if defense_gate_passed && defense_snap.has_shield {
                self.player_shield_skill_learning(target_id, true);
                defense_snap = self.melee_defense_snapshot_for(target_id);
            }
            let defense_roll = match self.creatures.get_mut(target_id) {
                Some(kind) => roll_target_defense(
                    kind.base_mut(),
                    server_ms,
                    &profile,
                    &self.mechanics.hooks,
                    defense_snap,
                    &self.parity_rng,
                ),
                None => 0,
            };
            if defense_gate_passed {
                self.player_shield_wearout(target_id);
            }
            abs_dmg = (abs_dmg - defense_roll).max(0);
        }
        // H1 — Return armor value for the shared path instead of subtracting here.
        let armor = if block_armor {
            Some(defense_snap.armor)
        } else {
            None
        };
        // A blocked hit (0) gets its poff from `TCreature::Damage`, after the attacker
        // mark (`crmain.cc:494`, `:577-579`).
        let _ = target_pos;
        (abs_dmg, armor)
    }

    /// 772 `ExecuteCircleSpell` tile iteration from offsets — `magic.cc:468-500`.
    ///
    /// Converts `offsets` relative to `center` into absolute positions (skipping
    /// negative coordinates), then delegates to [`filter_area_positions`] for the
    /// shared per-tile filtering. Used by the Lua `Combat:execute` path.
    pub(crate) fn collect_area_targets(
        &self,
        center: Position,
        los_origin: Position,
        offsets: &[(i32, i32)],
        aggressive: bool,
        skip_caster: Option<CreatureId>,
        skip_npcs: bool,
    ) -> AreaIteration {
        let positions: Vec<Position> = offsets
            .iter()
            .filter_map(|&(dx, dy)| {
                let tx = i32::from(center.x) + dx;
                let ty = i32::from(center.y) + dy;
                if tx < 0 || ty < 0 {
                    return None;
                }
                Some(Position {
                    x: tx as u16,
                    y: ty as u16,
                    z: center.z,
                })
            })
            .collect();
        self.filter_area_positions(&positions, los_origin, aggressive, skip_caster, skip_npcs)
    }

    /// Per-tile filtering shared by Lua and monster paths — 772 `ExecuteCircleSpell`
    /// `magic.cc:468-500`: PZ skip, `ThrowPossible` LoS, creature collection.
    ///
    /// Takes absolute tile positions (from `monster_idle_spell_tiles` or converted
    /// from offsets by `collect_area_targets`). Returns passing tiles + filtered
    /// `(creature, tile)` pairs. Callers handle effect broadcast, field creation,
    /// and impact application.
    pub(crate) fn filter_area_positions(
        &self,
        tiles: &[Position],
        los_origin: Position,
        aggressive: bool,
        skip_caster: Option<CreatureId>,
        skip_npcs: bool,
    ) -> AreaIteration {
        let mut result_tiles: Vec<Position> = Vec::new();
        let mut targets: Vec<(CreatureId, Position)> = Vec::new();

        for &tile_pos in tiles {
            // PZ skip — 772 `magic.cc:475`.
            if aggressive && self.tile_in_protection_zone(tile_pos) {
                continue;
            }

            // LoS — 772 `ThrowPossible` (`magic.cc:479/589`), power 0.
            if !self.map.throw_possible(los_origin, tile_pos, 0) {
                continue;
            }

            result_tiles.push(tile_pos);

            // Collect creatures — 772 `GetFirstObject` loop (`magic.cc:485-494`).
            if let Some(tile) = self.map.get_tile(tile_pos) {
                for &cid in tile.body().creatures() {
                    if skip_caster == Some(cid) {
                        continue;
                    }
                    if skip_npcs && aggressive && self.creatures.npc(cid).is_some() {
                        continue;
                    }
                    targets.push((cid, tile_pos));
                }
            }
        }

        AreaIteration {
            tiles: result_tiles,
            targets,
        }
    }
}

/// Map a Lua `COMBAT_*` bit-flag value to the Rust `CombatType` enum.
/// Mirrors `CombatDef::resolved_combat_type` in `tfs-rust-lua/src/userdata/combat.rs`.
pub(crate) fn combat_type_from_lua(value: i32) -> CombatType {
    match value {
        0 => CombatType::Undefined, // COMBAT_NONE — condition/FX-only (utevo lux, haste, …)
        1 => CombatType::Physical,
        2 => CombatType::Energy,
        4 => CombatType::Earth,
        8 => CombatType::Fire,
        16 => CombatType::Undefined,
        32 => CombatType::LifeDrain,
        64 => CombatType::ManaDrain,
        128 => CombatType::Healing,
        256 => CombatType::Drown,
        512 => CombatType::Ice,
        1024 => CombatType::Holy,
        2048 => CombatType::Death,
        _ => CombatType::Physical,
    }
}

/// The `COMBAT_*` value scripts see, the other way of [`combat_type_from_lua`].
pub(crate) fn combat_type_to_lua(kind: CombatType) -> i32 {
    match kind {
        CombatType::Undefined => 0,
        CombatType::Physical => 1,
        CombatType::Energy | CombatType::EnergyPeriodic => 2,
        CombatType::Earth | CombatType::PoisonPeriodic => 4,
        CombatType::Fire | CombatType::FirePeriodic => 8,
        CombatType::LifeDrain => 32,
        CombatType::ManaDrain => 64,
        CombatType::Healing => 128,
        CombatType::Drown => 256,
        CombatType::Ice => 512,
        CombatType::Holy => 1024,
        CombatType::Death => 2048,
    }
}

/// TFS `const.h` / `combatTileEffects` field & wall item ids.
const ITEM_FIREFIELD_PVP_FULL: ItemTypeId = ItemTypeId(2118);
const ITEM_FIREFIELD_PVP_MEDIUM: ItemTypeId = ItemTypeId(2119);
const ITEM_FIREFIELD_PVP_SMALL: ItemTypeId = ItemTypeId(2120);
const ITEM_FIREFIELD_PERSISTENT_FULL: ItemTypeId = ItemTypeId(2123);
const ITEM_FIREFIELD_PERSISTENT_MEDIUM: ItemTypeId = ItemTypeId(2124);
const ITEM_FIREFIELD_PERSISTENT_SMALL: ItemTypeId = ItemTypeId(2125);
const ITEM_FIREFIELD_NOPVP: ItemTypeId = ItemTypeId(2131);
const ITEM_POISONFIELD_PVP: ItemTypeId = ItemTypeId(2121);
const ITEM_POISONFIELD_PERSISTENT: ItemTypeId = ItemTypeId(2127);
const ITEM_POISONFIELD_NOPVP: ItemTypeId = ItemTypeId(2134);
const ITEM_ENERGYFIELD_PVP: ItemTypeId = ItemTypeId(2122);
const ITEM_ENERGYFIELD_PERSISTENT: ItemTypeId = ItemTypeId(2126);
const ITEM_ENERGYFIELD_NOPVP: ItemTypeId = ItemTypeId(2135);
const ITEM_MAGICWALL: ItemTypeId = ItemTypeId(2128);
const ITEM_MAGICWALL_PERSISTENT: ItemTypeId = ItemTypeId(2129);
const ITEM_MAGICWALL_NOPVP: ItemTypeId = ItemTypeId(20669);
const ITEM_WILDGROWTH: ItemTypeId = ItemTypeId(2130);
const ITEM_WILDGROWTH_PERSISTENT: ItemTypeId = ItemTypeId(3635);
const ITEM_WILDGROWTH_NOPVP: ItemTypeId = ItemTypeId(20670);
const ITEM_MAGICWALL_SAFE_860: ItemTypeId = ItemTypeId(10181);
const ITEM_WILDGROWTH_SAFE_860: ItemTypeId = ItemTypeId(10182);

/// Remap CREATEITEM id — TFS `Combat::combatTileEffects` (`combat.cpp:560-614`).
fn remap_create_item_id(
    raw: ItemTypeId,
    world_type: WorldType,
    tile_zone: ZoneType,
    caster_is_player_or_summon: bool,
) -> ItemTypeId {
    let mut item_id = match raw {
        ITEM_FIREFIELD_PERSISTENT_FULL => ITEM_FIREFIELD_PVP_FULL,
        ITEM_FIREFIELD_PERSISTENT_MEDIUM => ITEM_FIREFIELD_PVP_MEDIUM,
        ITEM_FIREFIELD_PERSISTENT_SMALL => ITEM_FIREFIELD_PVP_SMALL,
        ITEM_ENERGYFIELD_PERSISTENT => ITEM_ENERGYFIELD_PVP,
        ITEM_POISONFIELD_PERSISTENT => ITEM_POISONFIELD_PVP,
        ITEM_MAGICWALL_PERSISTENT => ITEM_MAGICWALL,
        ITEM_WILDGROWTH_PERSISTENT => ITEM_WILDGROWTH,
        other => other,
    };

    if caster_is_player_or_summon
        && (world_type == WorldType::NoPvp || tile_zone == ZoneType::NoPvp)
    {
        item_id = match item_id {
            ITEM_FIREFIELD_PVP_FULL => ITEM_FIREFIELD_NOPVP,
            ITEM_POISONFIELD_PVP => ITEM_POISONFIELD_NOPVP,
            ITEM_ENERGYFIELD_PVP => ITEM_ENERGYFIELD_NOPVP,
            ITEM_MAGICWALL => ITEM_MAGICWALL_NOPVP,
            ITEM_WILDGROWTH => ITEM_WILDGROWTH_NOPVP,
            other => other,
        };
    }

    item_id
}

/// A magic wall or a wild growth of any version.
fn is_magic_barrier(item_id: ItemTypeId) -> bool {
    matches!(
        item_id,
        ITEM_MAGICWALL
            | ITEM_MAGICWALL_NOPVP
            | ITEM_MAGICWALL_SAFE_860
            | ITEM_WILDGROWTH
            | ITEM_WILDGROWTH_NOPVP
            | ITEM_WILDGROWTH_SAFE_860
    )
}

fn create_item_applies_infight(item_id: ItemTypeId) -> bool {
    matches!(
        item_id,
        ITEM_FIREFIELD_PVP_FULL | ITEM_POISONFIELD_PVP | ITEM_ENERGYFIELD_PVP
    )
}

impl GameWorld {
    /// Execute a Lua-originated combat request — PC-3a.
    ///
    /// C++ reference: `Combat::doCombat(caster, position)` — `combat.cpp:737`.
    /// The Lua side resolved area offsets + formula min/max; this method iterates
    /// tiles, checks `throw_possible` + PZ per tile (matching 772
    /// `ExecuteCircleSpell` `magic.cc:475-481`), and applies damage to every
    /// creature on each affected tile via `combat_execute_with_stimulus`.
    pub fn combat_execute_from_lua(&mut self, request: &CombatExecuteRequest) -> ScriptResult<()> {
        let caster_id = self.resolve_creature_u64(request.caster_id);
        let center = Position {
            x: request.center_x,
            y: request.center_y,
            z: request.center_z,
        };
        let combat_type = combat_type_from_lua(request.combat_type);

        // 772 `CastSpell` PZ gate — `magic.cc:3403-3407`: aggressive spells cast
        // from a PZ tile are rejected (unless the caster has ATTACK_EVERYWHERE).
        // We skip the right check here (GM flags wired separately); the tile-level
        // PZ skip below still applies per-tile for aggressive combat.
        if request.aggressive
            && let Some(caster) = caster_id
            && let Some(cpos) = self.creatures.get(caster).map(|k| k.position())
            && self
                .map
                .get_tile(cpos)
                .is_some_and(|t| t.body().zone == ZoneType::Protection)
        {
            // C++ throws PROTECTIONZONE — we silently skip (the Lua
            // spell script handles the cancel message).
            return Ok(());
        }

        // Shared tile iteration — 772 `ExecuteCircleSpell` `magic.cc:468-500`.
        // `collect_area_targets` handles PZ skip, LoS (`ThrowPossible`), and creature
        // collection (with NPC skip for aggressive). Effect broadcast and create-item
        // collection are deferred to after `CheckAffectedPlayers` (which may abort).
        //
        // LoS origin: 772 `AngleShapeSpell` checks `ThrowPossible` from the
        // **caster** position (`magic.cc:589`), while `ExecuteCircleSpell`
        // checks from the **center** (`magic.cc:479`). When center == caster
        // (non-directional spells), these are identical. For directional spells
        // (beams/waves), the center is 1 tile in front of the caster, so LoS
        // must be from the caster to correctly block tiles behind walls.
        let caster_pos = Position {
            x: request.caster_x,
            y: request.caster_y,
            z: request.caster_z,
        };
        let los_origin = if caster_pos == center {
            center
        } else {
            caster_pos
        };

        let skip_caster = if request.aggressive { caster_id } else { None };
        let iter = self.collect_area_targets(
            center,
            los_origin,
            &request.area_offsets,
            request.aggressive,
            skip_caster,
            true, // skip NPCs for aggressive — TFS `Combat::canDoCombat` (`combat.cpp:243-248`)
        );
        let mut targets = iter.targets;
        // The scripts run `combat:execute` on the target's tile; 7.72 `Heal` takes the creature.
        if let Some(only) = self.script_env.combat_only_target {
            targets.retain(|(id, _)| *id == only);
        }

        // `Heal` and `MassHeal` (`magic.c`): on a non-PvP world only players and their
        // summons can be healed. `Heal` refuses the cast, `MassHeal` passes the others by.
        if combat_type == CombatType::Healing && self.settings.pvp.world_type == WorldType::NoPvp {
            let found = targets.len();
            targets.retain(|(id, _)| self.is_peaceful_772(*id));
            if self.script_env.combat_only_target.is_some() && targets.len() < found {
                self.script_env.heal_refused = true;
                return Ok(());
            }
        }

        // The area shows its effects, but players do not hurt each other on a non-PvP world
        // or below `protectionLevel`.
        if request.aggressive
            && let Some(caster) = caster_id
        {
            targets.retain(|(id, _)| !self.harm_passes_by(caster, *id));
        }

        // TFS `Combat::canDoCombat` group flags — skip (or cancel single-target) PvP/PvE
        // the caster's group forbids. 772 has no per-player-target right; GMs used `NO_ATTACK`.
        if request.aggressive
            && let Some(caster) = caster_id
        {
            let block_players = self.player_cannot_attack_player(caster);
            let block_monsters = self.player_cannot_attack_monster(caster);
            if block_players || block_monsters {
                let had_blocked_player = block_players
                    && targets
                        .iter()
                        .any(|(id, _)| self.creatures.player(*id).is_some());
                targets.retain(|(id, _)| match self.creatures.get(*id) {
                    Some(CreatureKind::Player(_)) => !block_players,
                    Some(CreatureKind::Monster(_)) => !block_monsters,
                    _ => true,
                });
                if had_blocked_player && targets.is_empty() {
                    if let Some(conn) = self.conn_for_creature(caster) {
                        self.send_cancel_message(conn, ReturnValue::YouMayNotAttackThisPlayer);
                    }
                    return Err("You may not attack this person.".into());
                }
            }
        }

        // Collect create-item tiles from passing positions — Lua-specific
        // (`Combat::combatTileEffects` — `combat.cpp:557`).
        let create_tiles: Vec<(Position, ZoneType)> = if request.create_item > 0 {
            iter.tiles
                .iter()
                .map(|&pos| {
                    let zone = self
                        .map
                        .get_tile(pos)
                        .map_or(ZoneType::Normal, |t| t.body().zone);
                    (pos, zone)
                })
                .collect()
        } else {
            Vec::new()
        };

        // 772 `CheckAffectedPlayers` (`magic.cc:708`) looks at the target field only:
        // `Combat` / `MassCombat` / the field spells pass their target (`magic.cc:823`,
        // `:876`, `:1073`, `:1138`, `:1204`), a self-centred spell its own field, and
        // `AngleCombat` (waves, beams) does not call it at all.
        let directional = caster_pos != center && !self.script_env.rune_effect_exhaust;
        if request.aggressive
            && !directional
            && let Some(caster) = caster_id
            && !self.check_affected_players(caster, center)
        {
            if let Some(conn) = self.conn_for_creature(caster) {
                self.send_cancel_message(conn, ReturnValue::TurnSecureModeToAttackUnmarkedPlayers);
            }
            return Err(
                "Turn secure mode off if you really want to attack unmarked players.".into(),
            );
        }

        // 772 `CheckMana` inside `Combat` / `MassCombat` / `CreateField` still runs
        // when the rune's mana argument is 0 (`magic.cc:882`, `:829`, `:1079`): after
        // the target checks, before the missile. Delay is 2000 ms (1000 on enforced
        // PvP), which outlasts the 1000 ms multiuse gate, so a retried use throws
        // `EXHAUSTED`.
        self.note_rune_effect_spell_exhaust(caster_id, request);

        // Distance shoot — once from caster → center (`postCombatEffects`).
        if request.distance_effect > 0
            && let Some(cid) = caster_id
        {
            let from = self.creatures.get(cid).map_or(caster_pos, |k| k.position());
            // Shape spells skip the shot at their own square (`magic.cc:530`).
            if from != center {
                self.broadcast_distance_shoot(from, center, request.distance_effect as u8);
            }
        }

        // CREATEITEM invariants — `combatTileEffects` (`combat.cpp:557-631`).
        let world_type = self.settings.pvp.world_type;
        let (caster_is_player_or_summon, owner_wire, infight_player) =
            match caster_id.and_then(|cid| self.creatures.get(cid).map(|k| (cid, k))) {
                Some((cid, kind)) => {
                    let owner = creature_wire_id(cid, kind);
                    let is_player = matches!(kind, CreatureKind::Player(_));
                    let is_summon = kind.base().is_summon();
                    let infight = if is_player {
                        Some(cid)
                    } else if is_summon {
                        kind.base().master
                    } else {
                        None
                    };
                    (is_player || is_summon, Some(owner), infight)
                }
                None => (false, None, None),
            };

        // 772 `CreateField` / `MassCreateField` fire/poison/energy end with
        // `BlockLogout(60, true)` after every field is laid (`magic.cc:1091-1095`,
        // `magic.cc:1180-1184`).
        let mut applied_infight = false;

        // Apply damage / heal / conditions / dispel per target.
        // C++ `Combat::doTargetCombat` + `postCombatEffects` (`combat.cpp:643`):
        // damage first, then conditionList, then dispelType. Heal+DISPEL both run
        // (antidote is damage=0 + dispel only).
        // `COMBAT_PARAM_NODAMAGE` skips the damage arm only (soulfire FX path).
        let damage_min = request.damage_min;
        let damage_max = request.damage_max;
        let block_armor = request.block_armor;
        let block_shield = request.block_shield;
        let condition_specs = &request.conditions;
        let dispel_flag = request.dispel_type;
        let no_damage = request.no_damage
            || combat_type == CombatType::Undefined
            || (damage_min == 0 && damage_max == 0);

        // 772 `ExecuteCircleSpell` (`magic.cc:468-500`) works one tile at a time:
        // the field, then each creature on the tile, then `GraphicalEffect`.
        // `MassHeal` (`magic.c`) has its own loop that shows the effect on a tile before
        // it heals the creatures there; a single-tile `Heal` shows it after.
        let effect_first = combat_type == CombatType::Healing && iter.tiles.len() > 1;
        for &tile in &iter.tiles {
            let mut healed_a_body = false;
            if effect_first && request.effect > 0 {
                self.broadcast_magic_effect(tile, request.effect as u8);
            }
            if request.create_item > 0
                && let Some(&(tile_pos, zone)) = create_tiles.iter().find(|(p, _)| *p == tile)
            {
                let mut item_type = remap_create_item_id(
                    ItemTypeId(request.create_item as u16),
                    world_type,
                    zone,
                    caster_is_player_or_summon,
                );
                // 8.53 Optional PvP: a character's Magic Wall and Wild Growth do not block
                // characters (`Wild Growth` rev 319249). The 8.60 catalog has them as
                // 10181 and 10182 (TFS 8.60 `ITEM_MAGICWALL_SAFE` / `ITEM_WILDGROWTH_SAFE`);
                // 20669 and 20670 are the 10.98 ids.
                if self.mechanics.profile.pvp_rules.stacking_rules {
                    item_type = match item_type {
                        ITEM_MAGICWALL_NOPVP => ITEM_MAGICWALL_SAFE_860,
                        ITEM_WILDGROWTH_NOPVP => ITEM_WILDGROWTH_SAFE_860,
                        other => other,
                    };
                } else if matches!(item_type, ITEM_MAGICWALL_NOPVP | ITEM_WILDGROWTH_NOPVP)
                    && !self.items_db.items.contains_key(&item_type)
                {
                    // A catalog without the 10.98 ids has one magic wall and one wild growth.
                    item_type = if item_type == ITEM_MAGICWALL_NOPVP {
                        ITEM_MAGICWALL
                    } else {
                        ITEM_WILDGROWTH
                    };
                }
                let mut item = Item::new_single(item_type);
                if let Some(owner) = owner_wire {
                    item.attributes
                        .get_or_insert_with(|| Box::new(ItemAttributes::new()))
                        .set_owner(owner);
                }
                let iid = self.items.insert(item);
                // `CreateField` deletes the fields that lie there, for a magic wall and a wild
                // growth too. The new field does that by itself (`internal_add_item_to_tile`).
                if is_magic_barrier(item_type) {
                    self.remove_replaceable_magic_fields_on_tile(tile_pos);
                }
                if create_item_applies_infight(item_type) {
                    applied_infight = true;
                }
                match self.internal_add_item_to_tile(tile_pos, iid, CylinderFlags::NONE) {
                    Ok(_) => {}
                    Err(_) => {
                        // Quiet skip — C++ deletes the item on failed add.
                        self.items.remove(iid);
                    }
                }
            }

            for &(target_id, target_pos) in targets.iter().filter(|(_, p)| *p == tile) {
                // Don't damage the caster with their own aggressive spell — 772
                // `CheckAffectedPlayers` / 1098 `Combat::canDoCombat(caster, target)`.
                // Non-aggressive buffs (light/haste) still apply to the caster.
                if request.aggressive && Some(target_id) == caster_id {
                    continue;
                }

                // `Skills[HITPOINTS]->Get() <= 0`: a body that has not left the map yet is not
                // healed, and nobody hears of its health (`Heal`, `MassHeal`).
                if combat_type == CombatType::Healing
                    && self
                        .creatures
                        .get(target_id)
                        .is_none_or(|k| k.base().health <= 0)
                {
                    healed_a_body = true;
                    continue;
                }

                // Capture the notify snapshot BEFORE `combat_execute_with_stimulus` —
                // `mark_dead` leaves the body, but `apply_creature_death` (tests/Lua) still
                // removes immediately. Snapshot also forces killing-blow HP percent to 0.
                let notify_snap = self.combat_notify_snapshot(target_id);
                let hp_before = self.creatures.get(target_id).map_or(0, |k| k.base().health);

                if !no_damage {
                    // Roll damage — 1098 `getCombatDamage` (`combat.cpp:100`). For
                    // `COMBAT_FORMULA_DAMAGE` the min/max are the literal range. For
                    // level/magic formula the Lua side already resolved the values.
                    let value = crate::combat::uniform_random_glibc(
                        &self.parity_rng,
                        damage_min,
                        damage_max,
                    );

                    // Healing spells (COMBAT_HEALING) use positive deltas; damage uses
                    // negative. 772 `THealingImpact` vs `TDamageImpact` (`magic.cc:210,119`).
                    let mut physical_armor: Option<i32> = None;
                    let signed_value = if combat_type == CombatType::Healing {
                        value.max(0)
                    } else if combat_type == CombatType::Physical {
                        // Shared with monster CASTING — `mitigate_physical_spell_damage`.
                        let (abs_dmg, armor) = self.mitigate_physical_spell_damage(
                            target_id,
                            target_pos,
                            value,
                            block_shield,
                            block_armor,
                        );
                        physical_armor = armor;
                        -abs_dmg
                    } else {
                        -value.abs()
                    };

                    let damage = CombatDamage {
                        primary: (combat_type, signed_value),
                        secondary: (CombatType::Undefined, 0),
                    };
                    // Dispel is applied after damage so heal+paralyze-clear both work.
                    let params = CombatParams {
                        origin: crate::combat::HitOrigin::Spell,
                        primary_type: combat_type,
                        dispel: None,
                        apply_condition: None,
                        armor: physical_armor,
                        full_player_damage: false,
                    };

                    self.combat_execute_with_stimulus(caster_id, target_id, &damage, &params);
                    if combat_type == CombatType::Healing {
                        // `HitPoints->Change` announces the health, damage does so inside
                        // `combat_execute_with_stimulus` (`TCreature::Damage`).
                        if let Some(snap) = notify_snap {
                            self.notify_creature_healed(target_id, snap);
                        }
                        // Spell heals clear paralyze on their own (`magic.cc:202-205`).
                        // The pack dispel flag is a separate condition removal.
                        self.clear_paralyze_after_heal_spell(target_id, hp_before);
                    }
                }

                // Apply `combat:addCondition` list — C++ `conditionList` post-effects.
                for spec in condition_specs {
                    let mut cond = active_condition_from_apply_spec(spec, &self.mechanics.profile);
                    let go_act = self
                        .creatures
                        .get(target_id)
                        .map_or(0, |k| k.base().base_speed);
                    crate::creature::apply_spell_speed_mdact(&mut cond, go_act, spec.speed);
                    let ctype = cond.ctype;
                    // 7.72 `Shielding` re-arms a running `SKILL_MANASHIELD` with `SetTimer`,
                    // whose `DelTimer` first sends the state without it (`crskill.c`).
                    if ctype == ConditionType::ManaShield
                        && self.creatures.player(target_id).is_some_and(|p| {
                            p.base.active_conditions.iter().any(|c| c.ctype == ctype)
                        })
                    {
                        self.send_player_icons_timer_cleared(target_id, ctype);
                    }
                    // `Enlight` leaves a stronger light alone and tells nobody (`magic.c`).
                    if self.creatures.get(target_id).is_some_and(|k| {
                        k.base()
                            .active_conditions
                            .iter()
                            .any(|c| c.is_brighter_than(&cond))
                    }) {
                        continue;
                    }
                    apply_condition(&mut self.creatures, target_id, cond);
                    self.on_condition_started(target_id, ctype);
                }

                // `COMBAT_PARAM_DISPEL` — C++ `dispelType` in `postCombatEffects`.
                if let Some(flag) = dispel_flag {
                    let dtype = condition_type_from_lua(flag);
                    if dtype != ConditionType::None {
                        let removed = if let Some(kind) = self.creatures.get_mut(target_id) {
                            let before = kind.base().active_conditions.len();
                            kind.base_mut()
                                .active_conditions
                                .retain(|c| c.ctype != dtype);
                            before != kind.base().active_conditions.len()
                        } else {
                            false
                        };
                        if removed {
                            self.on_condition_ended(target_id, dtype);
                        }
                    }
                }
            }

            // `CreateField` of one square ends with `BlockLogout`; the effect comes after it.
            if applied_infight
                && iter.tiles.len() == 1
                && let Some(pid) = infight_player
            {
                applied_infight = false;
                self.player_block_logout_infight(pid, true);
            }

            // `Heal` returns before its effect when the hit points are 0.
            if !effect_first && !healed_a_body && request.effect > 0 {
                self.broadcast_magic_effect(tile, request.effect as u8);
            }
        }

        if applied_infight && let Some(pid) = infight_player {
            self.player_block_logout_infight(pid, true);
        }

        Ok(())
    }

    /// Spell clock for a rune whose effect is damage or a field.
    /// Condition-only effects (paralyze, `MagicGoStrength` delay 1000) stay off
    /// this path: that delay lines up with multiuse and does not print the line.
    fn note_rune_effect_spell_exhaust(
        &mut self,
        caster: Option<CreatureId>,
        request: &CombatExecuteRequest,
    ) {
        let armed = self.script_env.rune_effect_exhaust;
        if !armed || !request.aggressive {
            return;
        }
        if request.combat_type == 0 && request.create_item == 0 {
            return;
        }
        let Some(cid) = caster else {
            return;
        };
        // `Mana->Change(0)` and `Soul->Change(0)` each send player data (`magic.cc:760-763`).
        self.spell_spend_mana(cid, 0, 0);
        // 8.1: runes use the group clocks (`player_apply_rune_exhaust`).
        if self.mechanics.profile.spell_groups {
            return;
        }
        let delay = self.spell_exhaust_delay_ms(0);
        self.player_apply_spell_exhaust_ms(cid, delay);
    }
}

/// Helper: extract a creature's position from the SlotMap.
#[allow(dead_code)]
fn creature_position(world: &GameWorld, cid: CreatureId) -> Option<Position> {
    world.creatures.get(cid).map(|k| k.position())
}

/// Helper: check if a creature is a player (for PVP secure-mode gating).
#[allow(dead_code)]
fn is_player(world: &GameWorld, cid: CreatureId) -> bool {
    world.creatures.player(cid).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remap_persistent_fire_to_pvp() {
        assert_eq!(
            remap_create_item_id(
                ITEM_FIREFIELD_PERSISTENT_FULL,
                WorldType::Pvp,
                ZoneType::Normal,
                true
            ),
            ITEM_FIREFIELD_PVP_FULL
        );
    }

    #[test]
    fn remap_pvp_fire_to_nopvp_in_nopvp_world() {
        assert_eq!(
            remap_create_item_id(
                ITEM_FIREFIELD_PVP_FULL,
                WorldType::NoPvp,
                ZoneType::Normal,
                true
            ),
            ITEM_FIREFIELD_NOPVP
        );
    }

    #[test]
    fn remap_skips_nopvp_for_non_player_casters() {
        assert_eq!(
            remap_create_item_id(
                ITEM_FIREFIELD_PVP_FULL,
                WorldType::NoPvp,
                ZoneType::Normal,
                false
            ),
            ITEM_FIREFIELD_PVP_FULL
        );
    }

    /// Physical Combat:execute with BLOCKARMOR reduces damage by armor roll.
    #[test]
    fn physical_block_armor_reduces_spell_damage() {
        use crate::creature::MonsterAiConfig;
        use crate::test_support::{insert_monster_with_config, minimal_world, sim_hero_player};
        use slotmap::Key;
        use tfs_rust_lua::CombatExecuteRequest;

        let mut world = minimal_world();
        let pos = Position::new(100, 100, 7);
        let caster = world
            .creatures
            .insert(CreatureKind::Player(sim_hero_player("Mage", pos)));
        let target_pos = Position::new(101, 100, 7);
        let mut cfg = MonsterAiConfig::default();
        cfg.armor = 50;
        cfg.defense = 0;
        let target = insert_monster_with_config(&mut world, "Armored", target_pos, 100, cfg);

        let req = CombatExecuteRequest {
            caster_id: caster.data().as_ffi(),
            center_x: target_pos.x,
            center_y: target_pos.y,
            center_z: target_pos.z,
            caster_x: pos.x,
            caster_y: pos.y,
            caster_z: pos.z,
            combat_type: 1, // PHYSICAL
            effect: 0,
            aggressive: true,
            block_armor: true,
            block_shield: false,
            area_offsets: vec![(0, 0)],
            damage_min: 40,
            damage_max: 40,
            conditions: vec![],
            dispel_type: None,
            create_item: 0,
            no_damage: false,
            distance_effect: 0,
            target_caster_or_topmost: false,
        };
        world.combat_execute_from_lua(&req).expect("execute");
        let hp = world.creatures.get(target).unwrap().base().health;
        // Armor 50 vs fixed 40 → often fully absorbed; without armor HP would be 60.
        assert!(
            hp > 60,
            "BLOCKARMOR must mitigate physical spell damage (hp={hp}, expected >60)"
        );
    }

    /// Damage rune combat moves `EarliestSpellTime` by the `CheckMana` delay.
    #[test]
    fn rune_damage_combat_arms_spell_exhaust() {
        use crate::test_support::{minimal_world, sim_hero_player};
        use slotmap::Key;
        use tfs_rust_lua::CombatExecuteRequest;

        let mut world = minimal_world();
        world.mechanics.profile.spell_groups = false;
        world.clock.server_ms = 5_000;
        world.settings.pvp.world_type = WorldType::Pvp;
        let pos = Position::new(100, 100, 7);
        let caster = world
            .creatures
            .insert(CreatureKind::Player(sim_hero_player("Mage", pos)));
        let req = CombatExecuteRequest {
            caster_id: caster.data().as_ffi(),
            center_x: pos.x,
            center_y: pos.y,
            center_z: pos.z,
            caster_x: pos.x,
            caster_y: pos.y,
            caster_z: pos.z,
            combat_type: 1,
            effect: 0,
            aggressive: true,
            block_armor: false,
            block_shield: false,
            area_offsets: vec![(0, 0)],
            damage_min: 0,
            damage_max: 0,
            conditions: vec![],
            dispel_type: None,
            create_item: 0,
            no_damage: true,
            distance_effect: 0,
            target_caster_or_topmost: false,
        };

        world.combat_execute_from_lua(&req).expect("spoken combat");
        assert_eq!(
            world
                .creatures
                .get(caster)
                .unwrap()
                .base()
                .earliest_spell_server_ms,
            0,
            "a spoken combat must not take the rune CheckMana clock"
        );

        world.script_env.rune_effect_exhaust = true;
        world.combat_execute_from_lua(&req).expect("rune combat");
        world.script_env.rune_effect_exhaust = false;
        assert_eq!(
            world
                .creatures
                .get(caster)
                .unwrap()
                .base()
                .earliest_spell_server_ms,
            7_000
        );
    }
}
