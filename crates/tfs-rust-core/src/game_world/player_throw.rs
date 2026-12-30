//! Client throw / `playerMoveThing` item path.
//!
//! - `Game::playerMoveThing`, `playerMoveItem` — `game.cpp`.
//! - `Map::canThrowObjectTo` — `map.cpp`.

use std::time::Instant;
use tfs_rust_common::ItemTypeId;

use tfs_rust_common::{ConnId, Position, WorldType};

use crate::creature::CreatureKind;
use crate::creature::todo::{ActionObjectRef, CreatureAction};
use crate::cylinder::{Cylinder, CylinderFlags};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::inventory::SLOTP_TWO_HAND;
use crate::player_flags::PLAYER_FLAG_CAN_PUSH_ALL_CREATURES;
use crate::return_value::ReturnValue;
use crate::script_events::creature_arg;
use crate::thing::Thing;
use crate::tile::flags as tilestate;
use crate::top_move_772::push_up_a_floor_blocked;
use tfs_rust_common::script_event::{CallbackKind, EventArg};

const FULL_STACK: u16 = 100;

impl GameWorld {
    // === B.5: Player Throw (item move from client) ===
    // C++ ref: src/game.cpp:644 Game::playerMoveThing, :905 Game::playerMoveItem

    /// Handle `parseThrow` — player moves a thing from one position to another.
    // C++ ref: src/game.cpp Game::playerMoveThing — signature mirrors the protocol call.
    ///
    /// F8 S4/S7 — returns `Result<(), ReturnValue>` so the ToDo `Execute` arm can apply the
    /// C++ `RESULT` catch (`cract.cc:870-889`). `Err(rv)` = hard failure; `Ok(())` =
    /// success **or** walk-to-reach deferral (1098 reactive path — `try_walk_to_and_action`
    /// sets `walk_action` and returns; the 772 ToDo path uses `Go`-prepend via
    /// `execute_player_move` instead).
    #[allow(clippy::too_many_arguments)]
    pub fn player_move_thing(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        from_pos: Position,
        sprite_id: u16,
        from_stack_pos: u8,
        to_pos: Position,
        count: u8,
        now: Instant,
        bound: Option<ItemId>,
    ) -> Result<(), ReturnValue> {
        // 772 `receiving.cc:258` silently rejects `Type.isMapContainer()` (sprite 0).
        if sprite_id == 0 {
            return Ok(());
        }

        // 772 `receiving.cc` `CheckSpecialCoordinates` / `CheckVisibility`.
        if from_pos.x != 0xFFFF {
            // In a container `z` is the place in it, not a floor.
            if from_pos.z > 15 || (to_pos.x != 0xFFFF && to_pos.z > 15) {
                return Err(ReturnValue::NotPossible);
            }
            if !self.can_see_position(cid, from_pos) {
                return Err(ReturnValue::NotPossible);
            }
        }

        // The item the packet named (`bound`), even if one like it covers it by now
        let Some(thing) = bound
            .map(Thing::Item)
            .or_else(|| self.internal_get_thing_move(cid, from_pos, from_stack_pos, sprite_id))
        else {
            return Err(ReturnValue::NotPossible);
        };

        match thing {
            Thing::Creature(moving_creature) => {
                // 772 `TCreature::Move` (`cract.cc:475`) — self-move or push another creature.
                if from_pos.x == 0xFFFF || to_pos.x == 0xFFFF {
                    return Err(ReturnValue::NotPossible);
                }
                if moving_creature == cid {
                    // 772 `Obj == this->CrObject` → `this->Go(DestX, DestY, DestZ)`
                    // (`cract.cc:482-485`): one step, taken at once inside `Move`. `Go` throws
                    // `NOTACCESSIBLE` when the destination is not next to the player
                    // (`cract.cc:383-389`); `on_walk` runs that check on the stored destination.
                    let Some(here) = self.creatures.get(cid).map(|k| k.position()) else {
                        return Err(ReturnValue::NotPossible);
                    };
                    let Some(dir) = self_drag_direction(here, to_pos) else {
                        // His own square is taken, by himself: `MOVENOTPOSSIBLE`.
                        self.on_walk_step_rejected(cid, ReturnValue::NotPossible);
                        return Ok(());
                    };
                    if let Some(k) = self.creatures.get_mut(cid) {
                        let base = k.base_mut();
                        base.walk_queue.clear();
                        base.walk_destinations.clear();
                        base.walk_queue.push_back(dir);
                        base.walk_destinations.push_back(to_pos);
                    }
                    self.on_walk(cid, false, now, None);
                    Ok(())
                } else {
                    self.player_push_creature(cid, moving_creature, from_pos, to_pos)
                }
            }
            Thing::Item(item_id) => {
                // 772 `receiving.cc:258` silently rejects `CUMULATIVE && Count == 0`.
                if count == 0 {
                    let item_type = self
                        .items
                        .get(item_id)
                        .map_or(ItemTypeId(0), |i| i.item_type);
                    let is_stackable = self
                        .items_db
                        .items
                        .get(&item_type)
                        .is_some_and(|t| t.stackable());
                    if is_stackable {
                        return Ok(());
                    }
                }
                if from_pos == to_pos && from_pos.x == 0xFFFF && from_pos.y & 0x40 != 0 {
                    return self.move_item_onto_its_own_place(cid, from_pos, item_id, count);
                }
                if from_pos == to_pos && from_pos.x == 0xFFFF {
                    return self.move_item_into_its_own_slot(cid, from_pos.y, item_id, count);
                }
                self.player_move_item(
                    conn_id,
                    cid,
                    from_pos,
                    sprite_id,
                    from_stack_pos,
                    to_pos,
                    count,
                    item_id,
                    now,
                )
            }
        }
    }

    /// `TCreature::Move` of an object onto its own place in an open container (`cract.c`): it
    /// goes to the front, as from any place of that container, or finds it full
    /// (`CheckContainerDestination`). A stack merges with itself as far as it has room, and
    /// only what is left goes to the front. A container is its own destination.
    fn move_item_onto_its_own_place(
        &mut self,
        cid: CreatureId,
        place: Position,
        item_id: ItemId,
        count: u8,
    ) -> Result<(), ReturnValue> {
        let item = self.items.get(item_id).ok_or(ReturnValue::NotPossible)?;
        if self.items_db.is_container(item.item_type) {
            return Err(ReturnValue::ThisIsImpossible);
        }
        let mut count = u16::from(count);
        let kind = self.items_db.items.get(&item.item_type);
        if kind.is_some_and(|t| t.stackable()) {
            count = count
                .min(item.count)
                .saturating_sub(FULL_STACK.saturating_sub(item.count));
            if count == 0 {
                return Ok(());
            }
        }
        // 7.8 loot protection (`pvp_rules.rs`).
        if self.loot_protection_denies(cid, item_id) {
            return Err(ReturnValue::YouAreNotTheOwner);
        }
        let Some(from @ Cylinder::Container { item_id: bag, .. }) =
            self.internal_get_cylinder(cid, place)
        else {
            return Err(ReturnValue::NotPossible);
        };
        let front = Cylinder::Container {
            item_id: bag,
            index: crate::cylinder::INDEX_WHEREEVER,
        };
        let flags = CylinderFlags::NONE;
        self.internal_move_item(Some(cid), from, front, item_id, count, flags, None)?;
        Ok(())
    }

    /// `TCreature::Move` of a carried object into the slot it is in (`cract.c`): the object
    /// there is itself. A container becomes its own destination (`CROSSREFERENCE`), a stack
    /// merges with itself as far as it has room, and what is left finds the slot taken. Only
    /// a two-handed object in a hand may go where it is (`CheckInventoryDestination`, `Help != Obj`):
    /// the client sees it leave and come back.
    fn move_item_into_its_own_slot(
        &mut self,
        cid: CreatureId,
        slot: u16,
        item_id: ItemId,
        count: u8,
    ) -> Result<(), ReturnValue> {
        let item = self.items.get(item_id).ok_or(ReturnValue::NotPossible)?;
        if self.items_db.is_container(item.item_type) {
            return Err(ReturnValue::ThisIsImpossible);
        }
        let kind = self.items_db.items.get(&item.item_type);
        let room = FULL_STACK.saturating_sub(item.count);
        if kind.is_some_and(|t| t.stackable()) && u16::from(count).min(item.count) <= room {
            return Ok(());
        }
        let two_handed = kind.is_some_and(|t| t.slot_position & SLOTP_TWO_HAND != 0);
        if two_handed && let Ok(slot @ 5..=6) = u8::try_from(slot) {
            self.notify_trades(item_id);
            self.send_player_inventory_slot(cid, slot, None);
            self.send_player_inventory_slot(cid, slot, Some(item_id));
            // `NotifyCreature` for the old and for the new slot.
            self.send_player_stats(cid);
            self.send_player_stats(cid);
            return Ok(());
        }
        Err(ReturnValue::NotEnoughRoom)
    }

    /// 772 `TCreature::Move` push-other branch (`cract.cc:489`).
    /// Pushes `moving_creature` from `from_pos` to `to_pos` if it can occupy the tile.
    fn player_push_creature(
        &mut self,
        actor: CreatureId,
        moving_creature: CreatureId,
        from_pos: Position,
        to_pos: Position,
    ) -> Result<(), ReturnValue> {
        // 772 `TCreature::Move` `if(Obj.isCreature()) Combat.DelayAttack(2000)` runs before
        // any push check, so a refused push still delays the pusher's next swing (and keeps
        // its chosen fight mode for `GetDefendDamage`) (`cract.cc:489-491`).
        if let Some(k) = self.creatures.get_mut(actor) {
            k.base_mut().delay_attack_ms(self.clock.server_ms, 2000);
        }
        // Extract target position + race flag + type in a scoped borrow so `self` is free
        // for the `object_in_range` / `creature_is_peaceful` / `check_push_destination` calls below.
        let (target_pos, unpushable, moving_is_monster) = {
            let Some(target) = self.creatures.get(moving_creature) else {
                return Err(ReturnValue::NotPossible);
            };
            let pos = target.position();
            // 772 Gate A — `CheckMoveObject` race-flag predicate (`operate.cc:439`):
            //   if GetRaceUnpushable(Race) && (WorldType != NON_PVP || !IsPeaceful()) throw NOTMOVABLE
            // A player is a human, who may be pushed. An NPC has the race of its file.
            // `race_unpushable` is the race flag only; the NON_PVP peaceful exception
            // (`crmain.cc:900` base, `crnonpl.cc:2295` `TMonster::IsPeaceful`) is applied below.
            let unpush = match target {
                CreatureKind::Monster(m) => m.race_unpushable(),
                CreatureKind::Player(_) => false,
                CreatureKind::Npc(n) => self
                    .npcs_db
                    .get(n.definition)
                    .is_some_and(|npc| npc.race_unpushable()),
            };
            let is_monster = matches!(target, CreatureKind::Monster(_));
            (pos, unpush, is_monster)
        };
        // **772 deviation — GM bypass:** `PlayerFlag_CanPushAllCreatures` (TFS
        // `const.h:517`) lets access groups bypass Gate A (race unpushable) + Gate B
        // (per-creature `MovePossible`). 772 has no such bypass — this is a custom
        // feature using TFS domain shape. Gate C (range, elevation, AVOID, PZ→non-PZ,
        // `ThrowPossible`) still applies.
        // 772 `Move` runs `CheckTopMoveObject` before `CheckMoveObject` (`operate.cc:1356`):
        // a movable item lying on top of the creature hides it (`top_move_772`).
        if self.creatures.player(actor).is_some()
            && !self.creature_is_top_move_object(actor, moving_creature, target_pos)
        {
            return Err(ReturnValue::NotPossible);
        }
        // **772 deviation (approved by Tezoze):** 7.72 lets a field dropped on parcels
        // expose the player standing on them (`CheckTopMoveObject`, `operate.cc:296-341`),
        // and `CheckMapDestination` (`operate.cc:499`) then allows pushing them up a floor
        // from height >= 24. Rust treats that as a bug: nobody pushes another creature up a
        // floor, the same refusal as when the parcels hide the player.
        if push_up_a_floor_blocked(actor, moving_creature, target_pos, to_pos) {
            return Err(ReturnValue::NotPossible);
        }
        let can_push_all = self.player_has_flag(actor, PLAYER_FLAG_CAN_PUSH_ALL_CREATURES);
        // P12 (C7) — execute-time `ObjectAccessible(CreatureID, Obj, 1)` re-check
        // (`operate.cc:424` inside `CheckMoveObject`, runs before the race-flag
        // gate at `operate.cc:439`). The 1000ms `ToDoMove` wait (P-B) lets the
        // target walk away; 772 rejects at execute, so must Rust. Checks the
        // creature's **current** position, not the enqueue-time `from_pos`.
        if !self.object_in_range(actor, target_pos, 1) {
            return Err(ReturnValue::NotPossible);
        }
        // Gate A — race-flag predicate with NON_PVP peaceful exception.
        // GM bypass: `CanPushAllCreatures` skips the race-unpushable check entirely.
        if !can_push_all
            && unpushable
            && !(matches!(self.settings.pvp.world_type, WorldType::NoPvp)
                && self.creature_is_peaceful(moving_creature))
        {
            return Err(ReturnValue::NotMoveable);
        }

        // Asked before `check_push_destination`, which already pushes things out of a
        // monster's way. A script may have moved anyone, so the checks above run again.
        if self.has_callback(CallbackKind::MoveCreature) {
            let args = [
                creature_arg(actor),
                creature_arg(moving_creature),
                EventArg::Position(target_pos),
                EventArg::Position(to_pos),
            ];
            let refused = self
                .run_callback(CallbackKind::MoveCreature, &args)
                .refuses();
            if refused
                || !self.creature_lives(actor)
                || !self.creature_lives(moving_creature)
                || self
                    .creatures
                    .get(moving_creature)
                    .is_none_or(|k| k.position() != target_pos)
                || !self.creature_is_top_move_object(actor, moving_creature, target_pos)
                || !self.object_in_range(actor, target_pos, 1)
            {
                return Ok(());
            }
        }

        // 772 `CheckMapDestination` creature-container arm (`operate.cc:493-532`) —
        // Gate C: range cap (P3), elevation-sum floor-change gate (P5/C1), per-creature
        // `MovePossible` (P-D/Gate B), dest AVOID (P6), PZ→non-PZ, and `ThrowPossible`
        // (P9/C6). D3: no TFS-style `tile_query_add_creature` follows — Gate A/B/C are
        // the whole 772 push gate (`operate.cc:1356-1359`).
        // D4: 772 `CheckMapDestination` reads `Orig*` from `GetObjectCoordinates(Obj)` —
        // the creature's **live** position (`operate.cc:482`), not the packet-time
        // `from_pos`. With P-B's 1000 ms `ToDoMove` wait the target can walk in between;
        // all gates (range cap, elevation, PZ→non-PZ, `ThrowPossible`) must use the live
        // position. `bypass_move_possible` = GM `CanPushAllCreatures` — skips Gate B
        // (`MovePossible`) but keeps AVOID/PZ→non-PZ (Gate C).
        self.check_push_destination(
            moving_creature,
            target_pos,
            to_pos,
            target_pos,
            moving_is_monster,
            can_push_all,
        )?;

        // D3: 772 `::Move` (`operate.cc:1356-1359`) runs no TFS-style `queryAdd` on the
        // push path — `CheckTopMoveObject` / `CheckMoveObject` / `CheckMapDestination`
        // (Gate A/B/C) are the whole gate. Creature blocking now lives in
        // `tile_is_bank_and_passable` (D1) via `base_move_possible` / `MovePossible`, so
        // same-floor pushes onto occupied tiles return `NOROOM` with the correct error
        // code. Cross-floor pushes onto occupied tiles stack (D2 — 772 quirk: a creature
        // is `Unpass` but not `Unmove`, so `JumpPossible(dest, false)` passes and
        // `MovePossible` is skipped for monster floor-changes via C5).

        let old_snap = crate::walk::capture_creature_stack_snapshot(self, from_pos);
        let old_stack = self.creature_self_stack_at(moving_creature, from_pos);

        let kick_dir = crate::walk::direction_from_positions(from_pos, to_pos);

        // 772 `NotifyTurn(Con)` (state only, no 0x6B) before `MoveObject`.
        if let Some(k) = self.creatures.get_mut(moving_creature) {
            crate::walk::set_direction_from_step_for_kick(from_pos, to_pos, k);
        }

        if !self.codec.caps().move_creature_self_packet {
            // `NotifyGo` only moves the pushed creature's `EarliestWalkTime`; its pending
            // wakeup stays, and `Execute` defers a `TDGo` there (`CalculateDelay`).
            self.push_moves_announced_one_by_one(moving_creature, from_pos, to_pos);
        } else {
            // Walk order: land, `queryDestination` chain, CollisionEvent (Lua StepIn /
            // `doRelocate`), then packets `from → live`.
            // C++ ref: `game.cpp` ~863–880.
            self.move_creature_on_map(moving_creature, from_pos, to_pos);
            let _ = self.apply_query_destination_chain(moving_creature, to_pos);
            self.flush_pending_creature_step_events();
            let live = self
                .creatures
                .get(moving_creature)
                .map_or(to_pos, |k| k.position());
            self.emit_player_relocate_self_packets(moving_creature, from_pos, live, old_stack);
            self.broadcast_spectator_move(moving_creature, from_pos, live, &old_snap);
            self.check_player_reach_after_move(moving_creature);
            self.apply_notify_go_after_relocate(moving_creature, from_pos, live, kick_dir, false);
        }

        Ok(())
    }

    /// The map moves and packets of a 7.72 push. A trapdoor, pitfall or quest tile under
    /// the destination moves the creature on with a second `Move`, and every `Move`
    /// announces itself before its collision runs (operate.c `Move`:
    /// `AnnounceMovingCreature`, `MoveObject`, `NotifyGo`, `CollisionEvent`,
    /// `NotifyAllCreatures`). So a spectator sees the creature pushed onto the trapdoor
    /// and then leave it, and nearby creatures are told once it has landed.
    pub(crate) fn push_moves_announced_one_by_one(
        &mut self,
        cid: CreatureId,
        from: Position,
        to: Position,
    ) {
        let mut moves: Vec<(Position, Position, i32, crate::tile::CreatureStackSnapshot)> =
            Vec::new();
        let mut at = from;
        let mut next = Some(to);
        // `MAP_MAX_LAYERS` hops at most, as in `apply_query_destination_chain`.
        for _ in 0..16 {
            let Some(dest) = next else { break };
            if dest == at {
                break;
            }
            let snap = crate::walk::capture_creature_stack_snapshot(self, at);
            let stack = self.creature_self_stack_at(cid, at);
            if !self.move_creature_on_map_untold(cid, at, dest) {
                break;
            }
            moves.push((at, dest, stack, snap));
            at = dest;
            next = self.floor_change_step(at, true).map(|(pos, _)| pos);
        }
        for (seg_from, seg_to, stack, snap) in &moves {
            self.emit_player_relocate_self_packets(cid, *seg_from, *seg_to, *stack);
            self.broadcast_spectator_move(cid, *seg_from, *seg_to, snap);
        }
        // `NotifyGo` closes the pushed player's out-of-reach containers and trade, and sets
        // `EarliestWalkTime`: a sleeper the push wakes waits for the end of the step.
        self.check_player_reach_after_move(cid);
        for (seg_from, seg_to, ..) in &moves {
            let dir = crate::walk::direction_from_positions(*seg_from, *seg_to);
            self.apply_notify_go_after_relocate(cid, *seg_from, *seg_to, dir, false);
        }
        // The collision scripts run before `NotifyAllCreatures` (operate.c `Move`).
        let npc_stimuli = self.flush_step_events_after_announce(Some(cid));
        let told_from: Vec<Position> = moves.iter().map(|m| m.0).collect();
        self.tell_creatures_of_step(cid, &told_from);
        for (moved, npc_from, npc_to) in npc_stimuli {
            self.npc_dispatch_creature_move(moved, npc_from, npc_to, false);
        }
    }

    /// 772 `CoordinateFlag(x,y,z, AVOID)` (`operate.cc:525`, `enums.hh:240`).
    ///
    /// `AVOID` covers two `objects.srv` sources:
    /// - **Magic fields** (`Avoid` + `AvoidDamageTypes≠0`) → `MAGICFIELD` tile-state bit
    ///   (set on field creation, `walk/walk_tile.rs:656`).
    /// - **Furniture / terrain** (`Avoid` + `AvoidDamageTypes=0`) → OTB `blockPathFind`
    ///   per-item flag (chairs, boxes, crates, stairs, trapdoors, …). Not captured by
    ///   the `MAGICFIELD` tile flag — must scan the tile stack.
    pub(crate) fn tile_has_avoid(&self, pos: Position) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        // Magic-field AVOID (tile flag, set on field creation).
        if body.flags & tilestate::MAGICFIELD != 0 {
            return true;
        }
        // Furniture/terrain AVOID — per-item `blockPathFind` (772 `Avoid` + `AvoidDamageTypes=0`).
        // Check ground + down/top items; ground AVOID covers Bank+Avoid trapdoors/stairs.
        if let Some(ground) = body.ground
            && self.items_db.is_avoid(ground)
        {
            return true;
        }
        body.down_items()
            .iter()
            .chain(body.top_items().iter())
            .any(|&iid| {
                self.items
                    .get(iid)
                    .is_some_and(|it| self.items_db.is_avoid(it.item_type))
            })
    }

    /// 772 `CheckMapDestination` creature-container arm (`operate.cc:493-532`).
    ///
    /// Pre: `moving != actor` (pushing another creature), both on map tiles, `to` is a map tile.
    /// `moving_is_monster` selects the `OrigZ == DestZ || Type != MONSTER` guard (C5) —
    /// when the moving creature is a monster changing floors (`dz != 0`), `MovePossible` and
    /// the AVOID/PZ checks are **skipped** (the decompile only runs them for same-floor or
    /// non-monster pushes). `from` is the moving creature's **live** position
    /// (`GetObjectCoordinates(Obj)` — `operate.cc:482`), used for the range cap, elevation
    /// gate, PZ→non-PZ, and `ThrowPossible`. D4: callers must pass the live position, not
    /// the packet-time `from_pos`. `origin` is also the live position (used by `MovePossible`
    /// as `this->posx/posy/posz`); `from` and `origin` are the same value from the push path.
    /// `bypass_move_possible` = GM `CanPushAllCreatures` — skips Gate B (`MovePossible`)
    /// but keeps AVOID/PZ→non-PZ (Gate C). **772 deviation** — 772 has no such bypass.
    fn check_push_destination(
        &mut self,
        moving_creature: CreatureId,
        from: Position,
        to: Position,
        origin: Position,
        moving_is_monster: bool,
        bypass_move_possible: bool,
    ) -> Result<(), ReturnValue> {
        // P3: 1-tile range cap (`operate.cc:493-496`).
        let dx = (i32::from(to.x) - i32::from(from.x)).abs();
        let dy = (i32::from(to.y) - i32::from(from.y)).abs();
        let dz = (i32::from(to.z) - i32::from(from.z)).abs();
        if dx > 1 || dy > 1 || dz > 1 {
            return Err(ReturnValue::DestinationOutOfReach); // OUTOFRANGE
        }

        // P5 (C1): up/down elevation-sum split (`operate.cc:499-507`).
        // Up-floor checks **origin** elevation sum; down-floor checks **dest** elevation sum.
        // `GetHeight` (`info.cc:689`) — elevation sum, not a hasHeight count.
        if to.z == from.z - 1 {
            // Up a floor — origin must have enough elevation to jump up.
            let elev = self.map.get_tile(from).map_or(0, |t| {
                crate::walk::walk_tile::tile_elevation_sum(
                    t.body(),
                    self.items_db.as_ref(),
                    &self.items,
                )
            });
            if elev < 24 {
                return Err(ReturnValue::NotEnoughRoom); // NOROOM
            }
        } else if to.z == from.z + 1 {
            // Down a floor — dest must have enough elevation to jump down.
            let elev = self.map.get_tile(to).map_or(0, |t| {
                crate::walk::walk_tile::tile_elevation_sum(
                    t.body(),
                    self.items_db.as_ref(),
                    &self.items,
                )
            });
            if elev < 24 {
                return Err(ReturnValue::ThereIsNoWay); // NOWAY
            }
        }

        // C5: `MovePossible`, AVOID, and PZ checks are nested inside
        // `if(OrigZ == DestZ || Type != MONSTER)` (`operate.cc:515-532`). When the moving
        // creature is a monster changing floors (`dz != 0`), all three are skipped.
        if dz == 0 || !moving_is_monster {
            // P-D / Gate B — per-creature `MovePossible(Execute=true, OrigZ != DestZ)`
            // (`operate.cc:515-516`). Dispatch on the moving creature's type.
            // C2/C3: thrown results (`ENTERPROTECTIONZONE`, `NOTINVITED`, `EXHAUSTED`)
            // propagate unchanged; `Ok(false)` → `NOROOM` for pushing another creature
            // (`operate.cc:517-518`: `CreatureID != MovingCreature->ID` → `NOROOM`).
            // **772 deviation — GM bypass:** `bypass_move_possible` (from
            // `CanPushAllCreatures`) skips the entire `MovePossible` dispatch including
            // the kick loop. AVOID/PZ→non-PZ below still apply (Gate C).
            if from == to {
                // The creature's own square is taken, by the creature itself.
                return Err(ReturnValue::NotEnoughRoom); // NOROOM
            }
            if !bypass_move_possible {
                let jump = from.z != to.z;
                let result = match self.creatures.get(moving_creature) {
                    Some(CreatureKind::Player(_)) => {
                        self.player_move_possible_push(moving_creature, to, origin, jump)
                    }
                    Some(CreatureKind::Monster(_)) => {
                        self.monster_move_possible_push(moving_creature, to)
                    }
                    Some(CreatureKind::Npc(_)) => self.npc_move_possible_push(moving_creature, to),
                    None => Ok(false),
                };
                match result {
                    // C2/C3: thrown results propagate unchanged (ENTERPROTECTIONZONE,
                    // NOTINVITED, EXHAUSTED) — not remapped to NOROOM.
                    Err(rv) => return Err(rv),
                    // `Ok(false)` → NOROOM for pushing another creature (`operate.cc:518`).
                    Ok(false) => return Err(ReturnValue::NotEnoughRoom),
                    Ok(true) => {}
                }
            }

            // P6: dest AVOID (magic field) blocks pushing another creature (`operate.cc:525`).
            if self.tile_has_avoid(to) {
                return Err(ReturnValue::NotEnoughRoom); // NOROOM
            }

            // PZ → non-PZ (`operate.cc:529-530`).
            if self.tile_in_protection_zone(from) && !self.tile_in_protection_zone(to) {
                return Err(ReturnValue::ActionNotPermittedInProtectionZone); // PROTECTIONZONE
            }
        }

        // P9 (C6): `ThrowPossible(Orig, Dest, 1)` (`operate.cc:576`) — NOT trivially true;
        // tests `UNTHROW` on the dest tile + floor-descent loop for `dz != 0`.
        if !self.map.throw_possible(from, to, 1) {
            return Err(ReturnValue::CannotThrow); // CANNOTTHROW
        }

        Ok(())
    }

    /// 772 `Move` of a `HANG` object onto a hook tile the player is not next to
    /// (`cract.cc:627-643`): pick the object up unless carried, walk next to the hook and
    /// move it again (`carry_and_walk_772`). The retry moves one object (`Count` 1).
    fn hang_hook_walk_to_reach(
        &mut self,
        cid: CreatureId,
        from_pos: Position,
        to_pos: Position,
        item_id: ItemId,
        sprite_id: u16,
    ) -> Result<(), ReturnValue> {
        let stack_pos = if from_pos.x == 0xFFFF {
            0
        } else {
            self.map
                .get_tile(from_pos)
                .and_then(|t| t.get_item_stack_pos(item_id))
                .unwrap_or(0)
        };
        let obj = ActionObjectRef {
            pos: from_pos,
            stack_pos,
            sprite_id,
            creature_id: None,
        };
        let retry = CreatureAction::Move {
            obj,
            dest: to_pos,
            count: 1,
            bound: Some(Thing::Item(item_id)),
        };
        self.todo_carry_walk_and_retry(cid, item_id, obj, to_pos, retry)
    }

    /// Handle the item branch of playerMoveThing.
    // C++ ref: src/game.cpp:905 Game::playerMoveItem
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn player_move_item(
        &mut self,
        _conn_id: ConnId,
        cid: CreatureId,
        from_pos: Position,
        sprite_id: u16,
        _from_stack_pos: u8,
        to_pos: Position,
        count: u8,
        item_id: ItemId,
        _now: Instant,
    ) -> Result<(), ReturnValue> {
        // Verify client sprite ID matches
        if let Some(item) = self.items.get(item_id) {
            let it = self.items_db.items.get(&item.item_type);
            let client_id = it.map_or(0, |t| t.client_id);
            if client_id != sprite_id {
                return Err(ReturnValue::NotPossible);
            }
            // Check moveable
            let is_moveable = it.is_some_and(|t| t.moveable());
            if !is_moveable {
                // 7.72 `Move` runs `CheckTopMoveObject` before `CheckMoveObject`
                // (`operate.cc:1356-1361`). On a map tile an unmovable object is never the
                // top move object unless it is the tile's first object (the ground), so the
                // player gets NOTACCESSIBLE there (`operate.cc:296-341`). Nor is the ground
                // once something movable lies or stands on it.
                let covered = from_pos.x != 0xFFFF
                    && self.top_move_object_772(from_pos, None) != Some(Thing::Item(item_id));
                return Err(if covered {
                    ReturnValue::NotPossible
                } else {
                    ReturnValue::NotMoveable
                });
            }
        } else {
            return Err(ReturnValue::NotPossible);
        }
        // 7.8 loot protection (`pvp_rules.rs`).
        if self.loot_protection_denies(cid, item_id) {
            return Err(ReturnValue::YouAreNotTheOwner);
        }

        // Resolve cylinders
        let Some(from_cylinder) = self.internal_get_cylinder(cid, from_pos) else {
            return Err(ReturnValue::NotPossible);
        };
        let to_cylinder = if to_pos.x == 0xFFFF && to_pos.y == 0 {
            let found =
                self.resolve_inventory_any(cid, item_id, u32::from(count), CylinderFlags::NONE)?;
            if let Cylinder::Inventory { slot, .. } = found
                && found == from_cylinder
            {
                return self.move_item_into_its_own_slot(cid, u16::from(slot), item_id, count);
            }
            found
        } else if to_pos.x != 0xFFFF && self.map.get_tile(to_pos).is_none() {
            // A map spot with no tile is a 7.72 map container with no ground:
            // `CheckMapDestination` finds it blocked → `NOROOM` (`operate.cc:485-487`),
            // after `CheckTopMoveObject` looked at what lies on the object.
            if self.mechanics.profile.only_top_item_moves
                && from_pos.x != 0xFFFF
                && self.top_move_object_772(from_pos, None) != Some(Thing::Item(item_id))
            {
                return Err(ReturnValue::NotPossible);
            }
            return Err(ReturnValue::NotEnoughRoom);
        } else if to_pos.x == 0xFFFF && to_pos.y & 0x40 != 0 {
            // A closed window has no container: `DestCon == NONE` → `OUTOFRANGE`, or
            // `NOTACCESSIBLE` when the window's parent was meant (`cract.cc`
            // `TCreature::Move`, special-coordinate branch).
            const PARENT_OF_WINDOW: u8 = 254;
            let closed = if to_pos.z == PARENT_OF_WINDOW {
                ReturnValue::NotPossible
            } else {
                ReturnValue::DestinationOutOfReach
            };
            self.internal_get_cylinder(cid, to_pos).ok_or(closed)?
        } else {
            self.internal_get_cylinder(cid, to_pos)
                .ok_or(ReturnValue::NotPossible)?
        };

        let Some(player_pos) = self.creatures.get(cid).map(|p| p.position()) else {
            return Err(ReturnValue::NotPossible);
        };

        // Source z-level check — TFS uses `mapFromPos` (`game.cpp` ~965).
        if from_pos.x != 0xFFFF && player_pos.z != from_pos.z {
            let rv = if player_pos.z > from_pos.z {
                ReturnValue::FirstGoUpStairs
            } else {
                ReturnValue::FirstGoDownStairs
            };
            return Err(rv);
        }

        let map_to_pos = match to_cylinder {
            Cylinder::Tile { pos } => pos,
            Cylinder::Container { .. } | Cylinder::Inventory { .. } => player_pos,
        };

        // 772 `CheckMapDestination` HANG hook destination range check (`operate.cc:538-573`).
        // The generic ObjectInRange/ThrowPossible/IsMapBlocked checks now live in
        // `internal_move_item` so Lua and monster moves also pay them.
        if to_pos.x != 0xFFFF
            && let Some(tile) = self.map.get_tile(map_to_pos)
        {
            let body = tile.body();
            if (body.flags & (tilestate::HOOKEAST | tilestate::HOOKSOUTH)) != 0
                && let Some(it) = self.items_db.items.get(
                    &self
                        .items
                        .get(item_id)
                        .map_or(ItemTypeId(0), |i| i.item_type),
                )
                && it.is_hangable()
                && !self.object_in_range(cid, map_to_pos, 1)
            {
                return self.hang_hook_walk_to_reach(cid, from_pos, to_pos, item_id, sprite_id);
            }
        }

        // 8.5: only a player invited to a house may put items on its tiles (yards and
        // balconies are protected from trash thrown in from outside); 7.72's NOTINVITED.
        if self.mechanics.profile.house_items_need_invite
            && let Cylinder::Tile { pos } = to_cylinder
            && let Some(crate::tile::Tile::House(h)) = self.map.get_tile(pos)
            && !self.creatures.player(cid).is_some_and(|p| {
                self.houses
                    .is_invited(h.house_id, &crate::house::HouseVisitor::of(p))
            })
            && !crate::player_flags::has_player_flag(
                self.player_group_flags(cid),
                crate::player_flags::PLAYER_FLAG_CAN_EDIT_HOUSES,
            )
        {
            return Err(ReturnValue::PlayerIsNotInvited);
        }

        let dest_id = match to_cylinder {
            Cylinder::Inventory { player_id, slot } => {
                self.get_player_inventory_item(player_id, slot)
            }
            Cylinder::Tile { .. } | Cylinder::Container { .. } => None,
        };

        // Snapshot source count to detect partial merges (772 `cract.cc:578-599`).
        let source_before = self.items.get(item_id).map_or(1, |i| u32::from(i.count));

        let result = self.internal_move_item(
            Some(cid),
            from_cylinder,
            to_cylinder,
            item_id,
            u16::from(count),
            CylinderFlags::NONE,
            None,
        );

        let result = match result {
            Ok(r) => Ok(r),
            Err(rv) => match dest_id {
                // 7.72 `TCreature::Move`: with a stack of the same kind there, `DestObj` is
                // `NONE` after the merge, whether it had room or not, so the failure of the
                // rest is thrown, with no swap.
                Some(dest_id)
                    if Self::is_inventory_move_catch(rv)
                        && dest_id != item_id
                        && !self.is_stack_of_same_kind(item_id, dest_id) =>
                {
                    let back_to = match from_cylinder {
                        // The dragged object still lies in its slot, so the other one has no
                        // room there and its refusal is the answer.
                        Cylinder::Inventory { slot, .. } => {
                            return Err(self.taken_slot_refusal(cid, dest_id, slot));
                        }
                        // `Obj.getContainer()`, never the object at the dragged one's place.
                        Cylinder::Container { item_id, .. } => Cylinder::Container {
                            item_id,
                            index: crate::cylinder::INDEX_WHEREEVER,
                        },
                        tile @ Cylinder::Tile { .. } => tile,
                    };
                    // 772 catch-and-swap (cract.cc:607-623): move the occupying dest item
                    // back to the source cylinder, then retry the original move while
                    // ignoring the swapped item during CheckTopMoveObject/Merge. The scripts
                    // are asked first, or a refusal would leave the held object thrown out.
                    self.script_on_move_item(
                        cid,
                        item_id,
                        u16::from(count),
                        from_cylinder,
                        to_cylinder,
                    )?;
                    self.internal_move_item(
                        Some(cid),
                        to_cylinder,
                        back_to,
                        dest_id,
                        Self::MOVE_ALL,
                        CylinderFlags::NONE,
                        None,
                    )?;
                    self.internal_move_item(
                        Some(cid),
                        from_cylinder,
                        to_cylinder,
                        item_id,
                        u16::from(count),
                        CylinderFlags::NONE,
                        Some(dest_id),
                    )
                }
                _ => Err(rv),
            },
        };

        result?;

        // 772 `TCreature::Move` merge-then-continue: if only part of the request merged,
        // the rest continues as a separate `Move` with the merge target suppressed.
        let source_after = self.items.get(item_id).map_or(0, |i| u32::from(i.count));
        let requested = u32::from(count).min(source_before);
        let moved = source_before - source_after;
        if moved > 0
            && moved < requested
            && self.items.get(item_id).is_some()
            && to_cylinder != from_cylinder
        {
            self.internal_move_item(
                Some(cid),
                from_cylinder,
                to_cylinder,
                item_id,
                (requested - moved) as u16,
                CylinderFlags::NO_MERGE,
                None,
            )?;
        }

        Ok(())
    }

    /// `CheckInventoryDestination(Obj, slot)` (operate.c) for a slot another object lies in.
    pub(crate) fn taken_slot_refusal(
        &mut self,
        cid: CreatureId,
        obj: ItemId,
        slot: u8,
    ) -> ReturnValue {
        use crate::inventory::{InventorySlot, SLOTP_TWO_HAND};
        let two_handed = self
            .items
            .get(obj)
            .and_then(|i| self.items_db.items.get(&i.item_type))
            .is_some_and(|t| t.slot_position & SLOTP_TWO_HAND != 0);
        let hand = slot == InventorySlot::Left as u8 || slot == InventorySlot::Right as u8;
        if hand {
            return if two_handed {
                ReturnValue::BothHandsNeedToBeFree
            } else {
                ReturnValue::NotEnoughRoom
            };
        }
        let count = self.items.get(obj).map_or(1, |i| u32::from(i.count));
        match self.player_query_add(cid, slot, obj, count, CylinderFlags::NONE) {
            Err(rv) if rv != ReturnValue::NeedExchange => rv,
            _ => ReturnValue::NotEnoughRoom,
        }
    }

    /// `Obj.getFlag(CUMULATIVE) && Obj.getObjectType() == DestObj.getObjectType()`.
    fn is_stack_of_same_kind(&self, obj: ItemId, other: ItemId) -> bool {
        let kind = |id| self.items.get(id).map(|i| i.item_type);
        kind(obj) == kind(other)
            && kind(obj)
                .and_then(|t| self.items_db.items.get(&t))
                .is_some_and(|t| t.stackable())
    }

    /// 772 `TCreature::Move` catch-and-swap result list (cract.cc:610):
    /// `NOROOM` / `HANDSNOTFREE` / `HANDBLOCKED` / `ONEWEAPONONLY`.
    fn is_inventory_move_catch(rv: ReturnValue) -> bool {
        matches!(
            rv,
            ReturnValue::NotEnoughRoom
                | ReturnValue::BothHandsNeedToBeFree
                | ReturnValue::CanOnlyUseOneWeapon
                | ReturnValue::CanOnlyUseOneShield
                | ReturnValue::DropTwoHandedItem
        )
    }
}

#[cfg(test)]
mod push_gate_a_tests {
    //! Phase P-A — 772 Gate A pushability predicate (`operate.cc:439` `CheckMoveObject`).
    use super::*;
    use crate::creature::MonsterAiConfig;
    use crate::test_support::{
        beat_driven_world, ensure_walkable_tile, insert_monster_with_config, insert_player,
        test_player,
    };
    use tfs_rust_common::Position;

    /// Walkable `from`/`to` tiles + moving creature registered at `from`. Returns `(actor, mover)`.
    ///
    /// **P-B (P12):** the actor is placed **adjacent** to `from` (within range 1)
    /// so the execute-time `ObjectAccessible(CreatureID, Obj, 1)` re-check passes.
    /// The old P-A setup placed the actor 2 tiles away (only needed for
    /// `DelayAttack`); P12's adjacency re-check now rejects that.
    fn setup_push_arena(
        world: &mut GameWorld,
        from: Position,
        to: Position,
        mover_cfg: MonsterAiConfig,
    ) -> (CreatureId, CreatureId) {
        ensure_walkable_tile(&mut world.map, from, ItemTypeId(1));
        ensure_walkable_tile(&mut world.map, to, ItemTypeId(1));
        // Actor player — adjacent to `from` for P12's `ObjectAccessible(…, 1)`.
        // Place on the opposite side of `to` to avoid overlapping the destination.
        let actor_pos = Position::new(from.x, from.y.saturating_sub(1), from.z);
        ensure_walkable_tile(&mut world.map, actor_pos, ItemTypeId(1));
        let actor = insert_player(world, test_player("Actor", actor_pos));
        let mover = insert_monster_with_config(world, "Mover", from, 200, mover_cfg);
        (actor, mover)
    }

    /// P2: PVP world, `unpushable`-race monster → Gate A blocks with `NotMoveable`
    /// (772 `NOTMOVABLE`), regardless of speed.
    #[test]
    fn pvp_unpushable_race_monster_blocked() {
        let mut world = beat_driven_world();
        // default world_type is Pvp.
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let cfg = MonsterAiConfig {
            pushable: false,
            ..MonsterAiConfig::default()
        };
        let (actor, mover) = setup_push_arena(&mut world, from, to, cfg);

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Err(ReturnValue::NotMoveable));
    }

    /// P2 core divergence: a `pushable`-race monster with `speed == 0` **passes** Gate A.
    /// 772 `GetRaceUnpushable` consults the race flag only — not speed. The old TFS
    /// `is_pushable()` (`pushable && speed != 0`) would have blocked this; P-A removes that.
    #[test]
    fn speed_zero_pushable_race_passes_gate_a() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        // pushable race (default true), but speed 0.
        let (actor, mover) = setup_push_arena(&mut world, from, to, MonsterAiConfig::default());
        if let Some(k) = world.creatures.get_mut(mover) {
            k.base_mut().speed = 0;
        }

        // Gate A passes; the full push succeeds on the valid arena.
        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Ok(()));
    }

    /// P2 NON_PVP exception: a player-summon of an `unpushable` race is peaceful
    /// (`crnonpl.cc:2295` `TMonster::IsPeaceful`) → pushable in NON_PVP.
    #[test]
    fn nopvp_peaceful_summon_of_unpushable_race_pushable() {
        let mut world = beat_driven_world();
        world.settings.pvp.world_type = WorldType::NoPvp;
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let cfg = MonsterAiConfig {
            pushable: false,
            ..MonsterAiConfig::default()
        };
        let (actor, mover) = setup_push_arena(&mut world, from, to, cfg);
        // Make the mover a player-summon → peaceful.
        if let Some(k) = world.creatures.get_mut(mover) {
            k.base_mut().master = Some(actor);
        }

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Ok(()));
    }

    /// P2: NON_PVP world, `unpushable`-race monster that is **not** peaceful (no player
    /// master) → still blocked. The peaceful exception only covers peaceful creatures.
    #[test]
    fn nopvp_unpushable_non_peaceful_monster_blocked() {
        let mut world = beat_driven_world();
        world.settings.pvp.world_type = WorldType::NoPvp;
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let cfg = MonsterAiConfig {
            pushable: false,
            ..MonsterAiConfig::default()
        };
        let (actor, mover) = setup_push_arena(&mut world, from, to, cfg);
        // No master → not peaceful.

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Err(ReturnValue::NotMoveable));
    }

    /// Baseline: a normal (`pushable`-race) monster is pushable in PVP.
    #[test]
    fn normal_monster_pushable_in_pvp() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let (actor, mover) = setup_push_arena(&mut world, from, to, MonsterAiConfig::default());

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Ok(()));
    }

    /// P7: NPC pushability is no longer hardcoded `false`. NPCs have no 772 `Race` for
    /// Gate A → `unpushable = false` → passes Gate A. (Gate B/C `MovePossible` govern NPC
    /// pushability, not Gate A.) Verified in NON_PVP where the old code also blocked.
    #[test]
    fn npc_passes_gate_a() {
        use crate::creature::{CreatureBase, Npc, Outfit};
        use tfs_rust_common::enums::{CombatType, Direction, SkullType};

        let mut world = beat_driven_world();
        world.settings.pvp.world_type = WorldType::NoPvp;
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, from, ItemTypeId(1));
        ensure_walkable_tile(&mut world.map, to, ItemTypeId(1));
        let actor_pos = Position::new(100, 99, 7); // P12: adjacent to `from` (dy=1)
        ensure_walkable_tile(&mut world.map, actor_pos, ItemTypeId(1));
        let actor = insert_player(&mut world, test_player("Actor", actor_pos));

        // Build a minimal NPC at `from` (no definition DB entry — `Npc::placeholder`).
        let base = CreatureBase {
            name: "Npc".into(),
            position: from,
            direction: Direction::North,
            health: 100,
            max_health: 100,
            outfit: Outfit::default(),
            speed: 220,
            base_speed: 220,
            var_speed: 0,
            skull: SkullType::None,
            drunkenness: 0,
            active_conditions: Vec::new(),
            walk_queue: Default::default(),
            walk_destinations: Default::default(),
            last_step: None,
            last_step_cost: 1,
            last_step_ground_speed: 150,
            next_wakeup: None,
            last_step_server_ms: None,
            earliest_walk_server_ms: 0,
            earliest_spell_server_ms: 0,
            earliest_multiuse_server_ms: 0,
            cancel_next_walk: false,
            force_update_follow_path: false,
            walk_update_ticks: 0,
            is_updating_path: false,
            has_follow_path: false,
            movement_blocked: false,
            stairhop_blocked_until: None,
            follow_target: None,
            attack_target: None,
            attack_target_wire: 0,
            master: None,
            master_is_player: false,
            summoned_creatures: 0,
            damage_map: Default::default(),
            last_hit_by: None,
            last_damage_type: CombatType::Physical,
            poison_damage_origin: None,
            fire_damage_origin: None,
            energy_damage_origin: None,
            earliest_attack_ms: 0,
            latest_attack_round: 0,
            earliest_defend_ms: 0,
            last_defend_ms: 0,
            learning_points: 0,
            todo: Default::default(),
            chase_mode: Default::default(),
            last_auto_walk_armed_ms: u64::MAX,
            drop_loot: true,
            skill_loss: true,
            is_dead: false,
            logging_out: false,
            logout_allowed: false,
        };
        let npc = world
            .creatures
            .insert(CreatureKind::Npc(Npc::placeholder(base)));
        world.map.register_creature_at(from, npc);

        // Gate A passes (NPC has no race flag). The push may fail at a later gate, but it
        // must NOT be `NotMoveable` (the old hardcoded `Npc => false` return).
        let rv = world.player_push_creature(actor, npc, from, to);
        assert_ne!(rv, Err(ReturnValue::NotMoveable));
    }
}

#[cfg(test)]
mod push_phase_b_tests {
    //! Phase P-B — `ToDoMove` creature-container delay (P1) + execute-time
    //! adjacency re-check (P12). See `docs/772_PLAYER_PUSH_AUDIT.md` §4 P-B.
    use super::*;
    use crate::creature::todo::CreatureAction;
    use crate::test_support::{
        beat_driven_world, ensure_walkable_tile, insert_monster_with_config, insert_player,
        test_player,
    };
    use tfs_rust_common::Position;

    /// Default outfit `look_type` for `insert_monster_with_config` (`Outfit::default`).
    /// `internal_get_thing_move` resolves a creature via `find_tile_bottom_visible_creature`
    /// (no sprite matching — matches TVP 772 `internalGetThing` STACKPOS_MOVE).
    // A creature on the wire is type 99 (`info.c` `GetObject`).
    const MONSTER_SPRITE: u16 = 99;

    /// Set up a push arena: actor adjacent to `from`, monster at `from`, dest at `to`.
    /// `server_ms` is set to `server_ms`. Returns `(actor, mover, obj)`.
    fn setup_push_arena_pb(
        world: &mut GameWorld,
        server_ms: u64,
        from: Position,
        to: Position,
    ) -> (CreatureId, CreatureId, ActionObjectRef) {
        world.clock.server_ms = server_ms;
        ensure_walkable_tile(&mut world.map, from, ItemTypeId(1));
        ensure_walkable_tile(&mut world.map, to, ItemTypeId(1));
        // Actor adjacent to `from` (dy=1) for P12's `ObjectAccessible(…, 1)`.
        let actor_pos = Position::new(from.x, from.y.saturating_sub(1), from.z);
        ensure_walkable_tile(&mut world.map, actor_pos, ItemTypeId(1));
        let actor = insert_player(world, test_player("Actor", actor_pos));
        let mover = insert_monster_with_config(world, "Mover", from, 200, Default::default());
        let obj = ActionObjectRef {
            pos: from,
            stack_pos: 0,
            sprite_id: MONSTER_SPRITE,
            creature_id: None,
        };
        (actor, mover, obj)
    }

    /// P1: creature-container push enqueues `Wait{1000}` (not `Wait{100}`).
    /// 772 `cract.cc:1156-1159`: `Delay = 1000` for creature containers.
    #[test]
    fn creature_push_enqueues_1000ms_delay() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let (actor, _mover, obj) = setup_push_arena_pb(&mut world, 5000, from, to);

        world
            .enqueue_player_move(actor, obj, to, 1)
            .expect("creature push enqueues");

        let todo = &world.creatures.get(actor).unwrap().base().todo;
        assert_eq!(todo.queue.len(), 2, "creature push → [Wait(1000), Move]");
        // Deadline = server_ms + 1000 = 5000 + 1000 = 6000.
        assert!(matches!(
            todo.queue[0],
            CreatureAction::Wait { deadline_ms: 6000 }
        ));
        assert!(matches!(todo.queue[1], CreatureAction::Move { .. }));
    }

    /// P1: creature-container push adds the PUSHED creature's remaining walk cooldown to the
    /// 1000ms delay. Original binary `ToDoMove` reads `GetCreature(Obj)->EarliestWalkTime`
    /// (fusion32 `cract.cc:1157-1159` reads the pusher's): the pusher's own cooldown is ignored.
    #[test]
    fn creature_push_delay_includes_walk_cooldown() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let (actor, mover, obj) = setup_push_arena_pb(&mut world, 5000, from, to);
        // Pushed creature: 3000ms walk cooldown remaining → delay = 1000 + 3000 = 4000.
        world
            .creatures
            .get_mut(mover)
            .unwrap()
            .base_mut()
            .earliest_walk_server_ms = 8000;
        // The pusher's own cooldown does not count.
        world
            .creatures
            .get_mut(actor)
            .unwrap()
            .base_mut()
            .earliest_walk_server_ms = 20_000;

        world
            .enqueue_player_move(actor, obj, to, 1)
            .expect("creature push enqueues");

        let todo = &world.creatures.get(actor).unwrap().base().todo;
        // Deadline = server_ms + 1000 + 3000 = 5000 + 4000 = 9000.
        assert!(matches!(
            todo.queue[0],
            CreatureAction::Wait { deadline_ms: 9000 }
        ));
    }

    /// P1: creature-container push to a dest with no ground (BANK) → `Err(NotPossible)`.
    /// 772 `cract.cc:1145-1148`: `DestBank = GetFirstObject(DestX, DestY, DestZ)`;
    /// if `DestBank == NONE || !BANK` → throw NOTACCESSIBLE.
    #[test]
    fn creature_push_dest_without_ground_rejected() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        // Only set up `from` tile + actor; leave `to` without a tile (no ground).
        world.clock.server_ms = 5000;
        ensure_walkable_tile(&mut world.map, from, ItemTypeId(1));
        let actor_pos = Position::new(100, 99, 7);
        ensure_walkable_tile(&mut world.map, actor_pos, ItemTypeId(1));
        let actor = insert_player(&mut world, test_player("Actor", actor_pos));
        insert_monster_with_config(&mut world, "Mover", from, 200, Default::default());
        let obj = ActionObjectRef {
            pos: from,
            stack_pos: 0,
            sprite_id: MONSTER_SPRITE,
            creature_id: None,
        };

        let rv = world.enqueue_player_move(actor, obj, to, 1);
        assert_eq!(rv, Err(ReturnValue::NotPossible));
    }

    /// P12 (C7): execute-time `ObjectAccessible(…, 1)` re-check — if the target
    /// walks out of range during the 1000ms wait, the push is rejected at execute.
    /// `player_push_creature` checks the creature's **current** position, not
    /// `from_pos`. Here the actor is 2 tiles from the target → rejected.
    #[test]
    fn p12_target_out_of_range_rejected() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, from, ItemTypeId(1));
        ensure_walkable_tile(&mut world.map, to, ItemTypeId(1));
        // Actor 2 tiles away (dy=2) — NOT within range 1.
        let actor_pos = Position::new(100, 98, 7);
        ensure_walkable_tile(&mut world.map, actor_pos, ItemTypeId(1));
        let actor = insert_player(&mut world, test_player("Actor", actor_pos));
        let mover = insert_monster_with_config(&mut world, "Mover", from, 200, Default::default());

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Err(ReturnValue::NotPossible));
    }

    /// P12 (C7): when the target is adjacent, the push succeeds (positive case).
    /// Verifies the adjacency check doesn't over-reject.
    #[test]
    fn p12_target_in_range_succeeds() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, from, ItemTypeId(1));
        ensure_walkable_tile(&mut world.map, to, ItemTypeId(1));
        // Actor adjacent (dy=1) — within range 1.
        let actor_pos = Position::new(100, 99, 7);
        ensure_walkable_tile(&mut world.map, actor_pos, ItemTypeId(1));
        let actor = insert_player(&mut world, test_player("Actor", actor_pos));
        let mover = insert_monster_with_config(&mut world, "Mover", from, 200, Default::default());

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Ok(()));
    }

    /// P1: creature-container push with `earliest_walk_server_ms` in the past
    /// (cooldown already expired) → delay is exactly 1000ms (no negative addition).
    #[test]
    fn creature_push_expired_cooldown_is_exactly_1000ms() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let (actor, _mover, obj) = setup_push_arena_pb(&mut world, 5000, from, to);
        // Cooldown already expired (earliest_walk < server_ms).
        world
            .creatures
            .get_mut(actor)
            .unwrap()
            .base_mut()
            .earliest_walk_server_ms = 3000;

        world
            .enqueue_player_move(actor, obj, to, 1)
            .expect("creature push enqueues");

        let todo = &world.creatures.get(actor).unwrap().base().todo;
        // Deadline = 5000 + 1000 = 6000 (no cooldown addition).
        assert!(matches!(
            todo.queue[0],
            CreatureAction::Wait { deadline_ms: 6000 }
        ));
    }
}

#[cfg(test)]
mod push_phase_c_tests {
    //! Phase P-C — `CheckMapDestination` creature-container arm (`operate.cc:493-532`).
    //! Tests P3 (range cap), P5 (elevation-sum gate), P6 (dest AVOID), P9 (ThrowPossible),
    //! and PZ→non-PZ. See `docs/772_PLAYER_PUSH_AUDIT.md` §4 P-C.
    use super::*;
    use crate::test_support::{
        beat_driven_world, ensure_walkable_tile, insert_monster_with_config, insert_player,
        test_player,
    };
    use tfs_rust_common::Position;
    use tfs_rust_common::enums::ZoneType;
    use tfs_rust_content::otb::ItemType;

    /// Item type ID for test height items (avoids collision with 1987/2148).
    const HEIGHT_ITEM_TYPE: ItemTypeId = ItemTypeId(500);

    /// Create an `ItemType` with `has_height` flag and the given `elevation` value.
    /// 772 `HEIGHT` flag + `ELEVATION` attribute (`enums.hh:760`, `info.cc:689`).
    /// `FLAG_HAS_HEIGHT` = `1 << 3` (private in `ItemType` — use raw value).
    fn height_item_type(elevation: i32) -> ItemType {
        ItemType {
            server_id: HEIGHT_ITEM_TYPE.get(),
            flags: 1 << 3, // FLAG_HAS_HEIGHT
            elevation,
            ..Default::default()
        }
    }

    /// Set up a push arena: actor adjacent to `from`, monster at `from`, dest at `to`.
    /// Optionally registers a height item type with the given elevation in the items_db.
    fn setup_push_arena_pc(
        world: &mut GameWorld,
        from: Position,
        to: Position,
        height_elevation: Option<i32>,
    ) -> (CreatureId, CreatureId) {
        ensure_walkable_tile(&mut world.map, from, ItemTypeId(1));
        ensure_walkable_tile(&mut world.map, to, ItemTypeId(1));
        let actor_pos = Position::new(from.x, from.y.saturating_sub(1), from.z);
        ensure_walkable_tile(&mut world.map, actor_pos, ItemTypeId(1));
        let actor = insert_player(world, test_player("Actor", actor_pos));
        let mover = insert_monster_with_config(world, "Mover", from, 200, Default::default());
        if let Some(elev) = height_elevation {
            let mut new_db = (*world.items_db).clone();
            new_db
                .items
                .insert(HEIGHT_ITEM_TYPE, height_item_type(elev));
            world.items_db = std::sync::Arc::new(new_db);
        }
        (actor, mover)
    }

    /// Place a height item (type `HEIGHT_ITEM_TYPE`) on the tile at `pos`.
    fn place_height_item(world: &mut GameWorld, pos: Position) {
        let item_id = world
            .items
            .insert(crate::item::Item::new_single(HEIGHT_ITEM_TYPE));
        if let Some(tile) = world.map.get_tile_mut(pos) {
            tile.body_mut().down_items_mut().push(item_id);
        }
    }

    /// Set a tile's zone to Protection.
    fn set_pz_tile(world: &mut GameWorld, pos: Position) {
        if let Some(tile) = world.map.get_tile_mut(pos) {
            tile.body_mut().zone = ZoneType::Protection;
        }
    }

    /// Set a tile's flags to include MAGICFIELD (772 AVOID).
    fn set_avoid_tile(world: &mut GameWorld, pos: Position) {
        if let Some(tile) = world.map.get_tile_mut(pos) {
            tile.body_mut().flags |= tilestate::MAGICFIELD;
        }
    }

    /// Set a tile's flags to include UNTHROW.
    fn set_unthrow_tile(world: &mut GameWorld, pos: Position) {
        if let Some(tile) = world.map.get_tile_mut(pos) {
            tile.body_mut().flags |= tilestate::UNTHROW;
        }
    }

    /// P3: push 2 tiles away → `DestinationOutOfReach` (772 `OUTOFRANGE`).
    #[test]
    fn p3_two_tile_push_rejected() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(102, 100, 7); // dx=2 > 1
        let (actor, mover) = setup_push_arena_pc(&mut world, from, to, None);

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Err(ReturnValue::DestinationOutOfReach));
    }

    /// P3: push 1 tile away → succeeds (positive case).
    #[test]
    fn p3_one_tile_push_succeeds() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7); // dx=1
        let (actor, mover) = setup_push_arena_pc(&mut world, from, to, None);

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Ok(()));
    }

    /// P5 (C1): push up a floor from a low-elevation-sum origin. 7.72 says `NOROOM`;
    /// Rust refuses every push up a floor first (deviation approved by Tezoze,
    /// `top_move_772::push_up_a_floor_blocked`).
    #[test]
    fn p5_push_up_low_elevation_origin_rejected() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(100, 100, 6); // up a floor (to.z = from.z - 1)
        let (actor, mover) = setup_push_arena_pc(&mut world, from, to, Some(23));
        // Place a height item with elevation 23 on the origin tile → sum = 23 < 24.
        place_height_item(&mut world, from);
        // Dest tile at z=6 must exist.
        ensure_walkable_tile(&mut world.map, to, ItemTypeId(1));

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Err(ReturnValue::NotPossible));
    }

    /// P5 (C1): push up a floor from a sufficient-elevation-sum origin → passes the
    /// elevation gate (elevation sum ≥ 24). May fail at a later gate, but not NOROOM.
    #[test]
    fn p5_push_up_sufficient_elevation_passes_height_gate() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(100, 100, 6);
        let (actor, mover) = setup_push_arena_pc(&mut world, from, to, Some(24));
        place_height_item(&mut world, from); // sum = 24 ≥ 24
        ensure_walkable_tile(&mut world.map, to, ItemTypeId(1));

        let rv = world.player_push_creature(actor, mover, from, to);
        // Should NOT be NotEnoughRoom (elevation gate passed). May fail at ThrowPossible
        // or MovePossible (P-D), but the height gate itself passes.
        assert_ne!(rv, Err(ReturnValue::NotEnoughRoom));
    }

    /// G1: three HEIGHT items with field elevation 0 each contribute 8 (`GetHeight` = 24).
    #[test]
    fn p5_three_default_elevation_height_items_pass_gate() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(100, 100, 6);
        let (actor, mover) = setup_push_arena_pc(&mut world, from, to, Some(0));
        place_height_item(&mut world, from);
        place_height_item(&mut world, from);
        place_height_item(&mut world, from);
        ensure_walkable_tile(&mut world.map, to, ItemTypeId(1));

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_ne!(rv, Err(ReturnValue::NotEnoughRoom));
    }

    /// P5 (C1): push down a floor to a low-elevation-sum dest → `ThereIsNoWay`
    /// (772 `NOWAY`). Dest elevation sum < 24.
    #[test]
    fn p5_push_down_low_elevation_dest_rejected() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(100, 100, 8); // down a floor (to.z = from.z + 1)
        let (actor, mover) = setup_push_arena_pc(&mut world, from, to, Some(23));
        // Place a height item with elevation 23 on the DEST tile → sum = 23 < 24.
        place_height_item(&mut world, to);
        ensure_walkable_tile(&mut world.map, to, ItemTypeId(1));

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Err(ReturnValue::ThereIsNoWay)); // NOWAY
    }

    /// P5 (C1): same-floor push ignores elevation entirely — no height items needed.
    /// The elevation gate only fires for `dz != 0`.
    #[test]
    fn p5_same_floor_push_ignores_elevation() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7); // dz = 0
        let (actor, mover) = setup_push_arena_pc(&mut world, from, to, None);
        // No height items anywhere — elevation sum = 0. Same-floor push should succeed.

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Ok(()));
    }

    /// P6: push onto a magic-field tile (772 `AVOID`) → `NotEnoughRoom` (772 `NOROOM`).
    /// `AVOID` maps to `MAGICFIELD` tile-state (`walk/walk_tile.rs:656`).
    #[test]
    fn p6_push_onto_magic_field_rejected() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let (actor, mover) = setup_push_arena_pc(&mut world, from, to, None);
        set_avoid_tile(&mut world, to);

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Err(ReturnValue::NotEnoughRoom)); // NOROOM
    }

    /// PZ → non-PZ: pushing a creature from a PZ tile to a non-PZ tile →
    /// `ActionNotPermittedInProtectionZone` (772 `PROTECTIONZONE`).
    #[test]
    fn pz_to_non_pz_push_rejected() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let (actor, mover) = setup_push_arena_pc(&mut world, from, to, None);
        set_pz_tile(&mut world, from);

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Err(ReturnValue::ActionNotPermittedInProtectionZone));
    }

    /// P9 (C6): push onto a `UNTHROW` dest tile → `CannotThrow` (772 `CANNOTTHROW`).
    /// Requires a floor tile below the origin so `ThrowPossible` checks the dest at z.
    #[test]
    fn p9_push_onto_unthrow_dest_rejected() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let (actor, mover) = setup_push_arena_pc(&mut world, from, to, None);
        // Place a ground tile at z=6 below the origin so `ThrowPossible` checks z=7.
        ensure_walkable_tile(&mut world.map, Position::new(100, 100, 6), ItemTypeId(1));
        set_unthrow_tile(&mut world, to);

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Err(ReturnValue::CannotThrow));
    }

    /// C5: monster changing floors (dz != 0) skips the AVOID/PZ guard.
    /// A monster pushed down a floor onto an AVOID tile should NOT be rejected by
    /// the AVOID check (the guard `dz == 0 || !moving_is_monster` is false).
    /// It may fail at the elevation gate or ThrowPossible, but not at AVOID.
    #[test]
    fn c5_monster_floor_change_skips_avoid_guard() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(100, 100, 8); // down a floor, dz=1
        let (actor, mover) = setup_push_arena_pc(&mut world, from, to, Some(24));
        // Place height item on dest with elevation 24 → passes elevation gate.
        place_height_item(&mut world, to);
        ensure_walkable_tile(&mut world.map, to, ItemTypeId(1));
        set_avoid_tile(&mut world, to); // AVOID on dest — should be skipped for monster floor-change

        let rv = world.player_push_creature(actor, mover, from, to);
        // Should NOT be NotEnoughRoom (AVOID is skipped for monster floor-change).
        // May fail at ThrowPossible, but the AVOID check must not fire.
        assert_ne!(rv, Err(ReturnValue::NotEnoughRoom));
    }
}

#[cfg(test)]
#[path = "game_world_player_throw_push_phase_d_tests.rs"]
mod push_phase_d_tests;

#[cfg(test)]
mod push_gm_bypass_tests {
    //! GM `CanPushAllCreatures` bypass — **772 deviation** (no such bypass in the decompile).
    //! Tests that the flag bypasses Gate A (race unpushable) + Gate B (MovePossible) but
    //! keeps Gate C (range cap, AVOID, PZ→non-PZ). See `docs/772_PLAYER_PUSH_AUDIT.md`.
    use super::*;
    use crate::creature::MonsterAiConfig;
    use crate::test_support::{
        beat_driven_world, ensure_walkable_tile, insert_monster_with_config, insert_player,
        test_player,
    };
    use crate::tile::{HouseTile, Tile, TileBody};
    use tfs_rust_common::Position;
    use tfs_rust_common::enums::ZoneType;
    use tfs_rust_content::groups::Group;

    /// Register a GM group (id 2) with `canpushallcreatures` flag and assign the actor to it.
    fn make_gm(world: &mut GameWorld, actor: CreatureId) {
        let mut new_groups = (*world.groups).clone();
        let mut flags = std::collections::HashMap::new();
        flags.insert("canpushallcreatures".to_string(), true);
        new_groups.groups.insert(
            2,
            Group {
                id: 2,
                name: "GM".into(),
                access: true,
                max_depot_items: 0,
                max_vip_entries: 0,
                flags,
            },
        );
        world.groups = std::sync::Arc::new(new_groups);
        if let Some(p) = world.creatures.player_mut(actor) {
            p.group_id = 2;
        }
    }

    /// Set a tile's zone to Protection.
    fn set_pz_tile(world: &mut GameWorld, pos: Position) {
        if let Some(tile) = world.map.get_tile_mut(pos) {
            tile.body_mut().zone = ZoneType::Protection;
            tile.body_mut().flags |= tilestate::PROTECTIONZONE;
        }
    }

    /// Insert a house tile at `pos` with the given `house_id`.
    fn insert_house_tile(world: &mut GameWorld, pos: Position, house_id: u32) {
        world.map.insert_tile(
            pos,
            Tile::House(HouseTile {
                inner: TileBody {
                    ground: Some(ItemTypeId(1)),
                    ground_item: None,
                    stacks: None,
                    flags: 0,
                    zone: ZoneType::Normal,
                },
                house_id,
            }),
        );
    }

    /// Standard push arena: actor adjacent to `from`, monster at `from`, dest at `to`.
    fn setup_arena(
        world: &mut GameWorld,
        from: Position,
        to: Position,
    ) -> (CreatureId, CreatureId) {
        ensure_walkable_tile(&mut world.map, from, ItemTypeId(1));
        ensure_walkable_tile(&mut world.map, to, ItemTypeId(1));
        let actor_pos = Position::new(from.x, from.y.saturating_sub(1), from.z);
        ensure_walkable_tile(&mut world.map, actor_pos, ItemTypeId(1));
        let actor = insert_player(world, test_player("Actor", actor_pos));
        let mover =
            insert_monster_with_config(world, "Mover", from, 200, MonsterAiConfig::default());
        (actor, mover)
    }

    /// GM bypasses Gate A — can push an unpushable-race monster.
    #[test]
    fn gm_bypasses_gate_a_unpushable_race() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let (actor, mover) = setup_arena(&mut world, from, to);
        make_gm(&mut world, actor);
        // Make the monster unpushable (race flag).
        if let Some(m) = world.creatures.monster_mut(mover) {
            m.pushable = false;
        }

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Ok(())); // Gate A bypassed
    }

    /// Non-GM is still blocked by Gate A (regression).
    #[test]
    fn non_gm_blocked_by_gate_a_unpushable_race() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let (actor, mover) = setup_arena(&mut world, from, to);
        // No make_gm — actor stays group 1 (no flags).
        if let Some(m) = world.creatures.monster_mut(mover) {
            m.pushable = false;
        }

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Err(ReturnValue::NotMoveable));
    }

    /// GM bypasses Gate B — can push a monster out of its home range.
    #[test]
    fn gm_bypasses_gate_b_home_range() {
        let mut world = beat_driven_world();
        let from = Position::new(101, 100, 7);
        let to = Position::new(102, 100, 7);
        let (actor, mover) = setup_arena(&mut world, from, to);
        make_gm(&mut world, actor);
        // Spawn at (100,100,7), home_radius=1 → dest (102,100,7) is distance 2 (out of range).
        if let Some(m) = world.creatures.monster_mut(mover) {
            m.spawn_position = Position::new(100, 100, 7);
            m.home_radius = 1;
        }

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Ok(())); // Gate B bypassed
    }

    /// GM bypasses Gate B — can push a monster into a PZ tile.
    #[test]
    fn gm_bypasses_gate_b_into_pz() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let (actor, mover) = setup_arena(&mut world, from, to);
        make_gm(&mut world, actor);
        set_pz_tile(&mut world, to);

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Ok(())); // Gate B bypassed
    }

    /// GM bypasses Gate B — can push a monster into a house tile.
    #[test]
    fn gm_bypasses_gate_b_into_house() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let (actor, mover) = setup_arena(&mut world, from, to);
        make_gm(&mut world, actor);
        insert_house_tile(&mut world, to, 1);

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Ok(())); // Gate B bypassed
    }

    /// GM still respects Gate C — 1-tile range cap applies.
    #[test]
    fn gm_still_respects_gate_c_range_cap() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(102, 100, 7); // 2 tiles away
        ensure_walkable_tile(&mut world.map, from, ItemTypeId(1));
        ensure_walkable_tile(&mut world.map, to, ItemTypeId(1));
        let actor_pos = Position::new(100, 99, 7);
        ensure_walkable_tile(&mut world.map, actor_pos, ItemTypeId(1));
        let actor = insert_player(&mut world, test_player("Actor", actor_pos));
        let mover =
            insert_monster_with_config(&mut world, "Mover", from, 200, MonsterAiConfig::default());
        make_gm(&mut world, actor);

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Err(ReturnValue::DestinationOutOfReach)); // Gate C enforced
    }

    /// GM still respects Gate C — PZ→non-PZ boundary applies.
    #[test]
    fn gm_still_respects_gate_c_pz_boundary() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let (actor, mover) = setup_arena(&mut world, from, to);
        make_gm(&mut world, actor);
        // Origin is PZ, dest is not → PZ→non-PZ reject (Gate C).
        set_pz_tile(&mut world, from);

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Err(ReturnValue::ActionNotPermittedInProtectionZone));
    }

    /// GM still respects Gate C — dest AVOID (magic field) applies.
    #[test]
    fn gm_still_respects_gate_c_avoid() {
        let mut world = beat_driven_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let (actor, mover) = setup_arena(&mut world, from, to);
        make_gm(&mut world, actor);
        // Set AVOID (MAGICFIELD) flag on dest tile.
        if let Some(tile) = world.map.get_tile_mut(to) {
            tile.body_mut().flags |= tilestate::MAGICFIELD;
        }

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(rv, Err(ReturnValue::NotEnoughRoom)); // Gate C enforced
    }
}

#[cfg(test)]
mod push_followup_d4_d8_tests {
    //! Follow-up audit D4 + D8 — live origin gates + end-to-end chain-push from the
    //! player-push entry. See `docs/772_PLAYER_PUSH_AUDIT_FOLLOWUP.md` §3 D4/D8.
    use super::*;
    use crate::creature::{MonsterAiConfig, MonsterState};
    use crate::test_support::{
        beat_driven_world, ensure_walkable_tile, insert_monster_with_config, insert_player,
        test_player,
    };
    use tfs_rust_common::Position;

    /// `KickCreatures` + ATTACKING + target set — the posture required for the kick loop
    /// (`crnonpl.cc:2194-2202`).
    fn kicker_config() -> MonsterAiConfig {
        MonsterAiConfig {
            can_push_creatures: true,
            target_distance: 1,
            ..MonsterAiConfig::default()
        }
    }

    /// Insert a chain-push monster: `KickCreatures`, ATTACKING, target set, registered on tile.
    fn insert_chain_monster(
        world: &mut GameWorld,
        name: &str,
        pos: Position,
        target: CreatureId,
    ) -> CreatureId {
        let cid = insert_monster_with_config(world, name, pos, 200, kicker_config());
        world.map.register_creature_at(pos, cid);
        if let Some(m) = world.creatures.monster_mut(cid) {
            m.state = MonsterState::Attacking;
            m.base.attack_target = Some(target);
            m.base.follow_target = Some(target);
        }
        cid
    }

    /// D8: A→B→C chain-push driven from `player_push_creature` (not `monster_push_before_step`).
    /// Actor pushes attacking cyclops (Target set, `canPushCreatures`) onto a tile held by a
    /// pushable monster which is itself boxed in by a third → chain-push via the player-push
    /// entry, not the on-walk entry. This is the "X - X - X" scenario the user described.
    /// 772: `operate.cc:516` → `crnonpl.cc:2141` → `crnonpl.cc:2241` → `crnonpl.cc:3066`.
    #[test]
    fn player_push_chains_three_monsters() {
        let mut world = beat_driven_world();

        // Layout (same as `f2_chain_push_three_monsters` but driven from player push):
        //   actor(100,99) → mover(100,100) → blocker(101,100) → third(101,101) → escape(101,102)
        // N(101,99) is absent so the blocker tries S(101,101) first → chain-kicks third.
        let actor_pos = Position::new(100, 99, 7);
        let mpos = Position::new(100, 100, 7);
        let bpos = Position::new(101, 100, 7);
        let cpos = Position::new(101, 101, 7);
        let escape = Position::new(101, 102, 7);
        let tpos = Position::new(105, 105, 7);
        for &p in &[actor_pos, mpos, bpos, cpos, escape, tpos] {
            ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
        }

        let actor = insert_player(&mut world, test_player("Actor", actor_pos));
        let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
        let c = insert_chain_monster(&mut world, "RatC", cpos, target);
        let b = insert_chain_monster(&mut world, "RatB", bpos, target);
        let a = insert_chain_monster(&mut world, "Cyclops", mpos, target);

        // Player pushes the cyclops from (100,100) to (101,100) — the blocker's tile.
        // The kick loop inside `monster_move_possible_push` chains: A kicks B, B kicks C,
        // C relocates to escape, B relocates to C's old spot, A's dest is clear.
        let rv = world.player_push_creature(actor, a, mpos, bpos);
        assert_eq!(rv, Ok(()), "chain-push from player entry must succeed");

        // B relocated to C's old spot (chain-push).
        assert_eq!(
            world.creatures.get(b).map(|k| k.position()),
            Some(cpos),
            "B must relocate to C's old spot (chain-push)"
        );
        // C relocated to the free escape tile.
        assert_eq!(
            world.creatures.get(c).map(|k| k.position()),
            Some(escape),
            "C must relocate to the free escape tile"
        );
        // A (the pushed mover) is now on the destination tile.
        assert_eq!(
            world.creatures.get(a).map(|k| k.position()),
            Some(bpos),
            "A must be on the destination tile after the push"
        );
        // No stacking: A, B, C on different tiles.
        let a_pos = world.creatures.get(a).map(|k| k.position());
        let b_pos = world.creatures.get(b).map(|k| k.position());
        let c_pos = world.creatures.get(c).map(|k| k.position());
        assert_ne!(a_pos, b_pos, "A and B must not share a tile");
        assert_ne!(b_pos, c_pos, "B and C must not share a tile");
        assert_ne!(a_pos, c_pos, "A and C must not share a tile");
    }

    /// D8: a monster without a target (`Target = 0`) does NOT enter the kick loop — the
    /// blocker on the dest tile is a hard block → `NotEnoughRoom` (772 `NOROOM`), no kick
    /// side effects. `crnonpl.cc:2198`: `Target == 0` → no kick.
    #[test]
    fn player_push_monster_without_target_is_noroom() {
        let mut world = beat_driven_world();

        let actor_pos = Position::new(100, 99, 7);
        let mpos = Position::new(100, 100, 7);
        let bpos = Position::new(101, 100, 7);
        let escape = Position::new(101, 99, 7); // free escape for the blocker (not used)
        for &p in &[actor_pos, mpos, bpos, escape] {
            ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
        }

        let actor = insert_player(&mut world, test_player("Actor", actor_pos));
        // Mover: `can_push_creatures` but NO target, NOT attacking → kick loop skipped.
        let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
        // Blocker: pushable monster on the dest tile.
        let blocker = insert_monster_with_config(
            &mut world,
            "Blocker",
            bpos,
            200,
            MonsterAiConfig::default(),
        );
        world.map.register_creature_at(bpos, blocker);

        let rv = world.player_push_creature(actor, mover, mpos, bpos);
        assert_eq!(rv, Err(ReturnValue::NotEnoughRoom), "no target → NOROOM");

        // Blocker must NOT have been kicked — still on its original tile.
        assert_eq!(
            world.creatures.get(blocker).map(|k| k.position()),
            Some(bpos),
            "blocker must not be relocated without a kick loop"
        );
        // Mover must NOT have moved.
        assert_eq!(
            world.creatures.get(mover).map(|k| k.position()),
            Some(mpos),
            "mover must not have moved"
        );
    }

    /// D4: the push gates (range cap, elevation, PZ, `ThrowPossible`) must use the
    /// creature's **live** position, not the packet-time `from_pos`. 772
    /// `CheckMapDestination` reads `Orig*` from `GetObjectCoordinates(Obj)` — the live
    /// position (`operate.cc:482`).
    ///
    /// Setup: the mover's live position is 1 tile from `to`, but the stale `from_pos` is
    /// >1 tile away. With the D4 fix, the range cap uses the live position → passes. Without
    /// > it, the range cap uses the stale position → `DestinationOutOfReach`.
    ///
    /// To avoid the actual move step (which would ghost with a stale `from_pos`), the dest
    /// tile has a `MAGICFIELD` (AVOID) flag so the push fails at the AVOID gate with
    /// `NotEnoughRoom` — proving the range cap passed.
    #[test]
    fn player_push_uses_live_target_position() {
        let mut world = beat_driven_world();

        // Mover's live position: (101, 102). Stale from_pos: (101, 100). Dest: (101, 101).
        // Live → dest: dy=1 (in range). Stale → dest: dy=1 (also in range — need a bigger gap).
        // Adjust: live (101, 103), stale (101, 100), dest (101, 102).
        // Live → dest: dy=1 (in range). Stale → dest: dy=2 (OUTOFRANGE).
        let live_pos = Position::new(101, 103, 7);
        let stale_from = Position::new(101, 100, 7);
        let to = Position::new(101, 102, 7);
        // Actor adjacent to live position for `object_in_range`.
        let actor_pos = Position::new(101, 104, 7);
        for &p in &[live_pos, stale_from, to, actor_pos] {
            ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
        }
        // Set AVOID (MAGICFIELD) on dest so the push fails there (not at range cap).
        if let Some(tile) = world.map.get_tile_mut(to) {
            tile.body_mut().flags |= tilestate::MAGICFIELD;
        }

        let actor = insert_player(&mut world, test_player("Actor", actor_pos));
        // Mover registered at live position.
        let mover = insert_monster_with_config(
            &mut world,
            "Mover",
            live_pos,
            200,
            MonsterAiConfig::default(),
        );
        world.map.register_creature_at(live_pos, mover);

        // Call with stale from_pos — D4 fix makes the range cap use live_pos instead.
        let rv = world.player_push_creature(actor, mover, stale_from, to);
        // With D4 fix: range cap passes (live → dest = 1 tile), then AVOID → NotEnoughRoom.
        // Without D4 fix: range cap fails (stale → dest = 2 tiles) → DestinationOutOfReach.
        assert_eq!(
            rv,
            Err(ReturnValue::NotEnoughRoom),
            "D4: range cap must use live position (passes), then AVOID blocks — \
             not DestinationOutOfReach from stale position"
        );
    }
}

#[cfg(test)]
mod push_followup_d1_d2_d3_tests {
    //! Follow-up audit D1 + D2 + D3 — creatures are UNPASS (D1), cross-floor stacking
    //! (D2), and removal of `tile_query_add_creature` from the push path (D3).
    //! See `docs/772_PLAYER_PUSH_AUDIT_FOLLOWUP.md` §3 D1/D2/D3.
    use super::*;
    use crate::creature::{CreatureKind, MonsterAiConfig, Player};
    use crate::test_support::{
        beat_driven_world, ensure_walkable_tile, insert_monster_with_config, insert_player,
        synthetic_ground_item_type, test_player,
    };
    use tfs_rust_common::Position;
    use tfs_rust_content::otb::ItemType;

    /// Item type ID for test height items (avoids collision with 1987/2148).
    /// Mirrors `push_phase_c_tests::HEIGHT_ITEM_TYPE`.
    const HEIGHT_ITEM_TYPE: ItemTypeId = ItemTypeId(500);

    /// `ItemType` with `has_height` flag and the given `elevation` value.
    /// 772 `HEIGHT` flag + `ELEVATION` attribute (`enums.hh:760`, `info.cc:689`).
    fn height_item_type(elevation: i32) -> ItemType {
        ItemType {
            server_id: HEIGHT_ITEM_TYPE.get(),
            flags: 1 << 3, // FLAG_HAS_HEIGHT
            elevation,
            ..Default::default()
        }
    }

    /// Register ground type 1 as a BANK ground in the items_db.
    /// Needed for `tile_is_bank_and_passable` (772 `BANK` flag) in player `MovePossible`.
    fn register_ground_bank(world: &mut GameWorld) {
        let mut new_db = (*world.items_db).clone();
        new_db.items.insert(
            ItemTypeId(1),
            synthetic_ground_item_type(ItemTypeId(1), 150),
        );
        world.items_db = std::sync::Arc::new(new_db);
    }

    /// Register the height item type with the given elevation in the items_db.
    fn register_height_item(world: &mut GameWorld, elevation: i32) {
        let mut new_db = (*world.items_db).clone();
        new_db
            .items
            .insert(HEIGHT_ITEM_TYPE, height_item_type(elevation));
        world.items_db = std::sync::Arc::new(new_db);
    }

    /// Insert a player AND register them on the map tile.
    fn insert_player_on_tile(world: &mut GameWorld, player: Player, pos: Position) -> CreatureId {
        let cid = world.creatures.insert(CreatureKind::Player(player));
        world.map.register_creature_at(pos, cid);
        cid
    }

    /// Place a height item (type `HEIGHT_ITEM_TYPE`) on the tile at `pos`.
    fn place_height_item(world: &mut GameWorld, pos: Position) {
        let item_id = world
            .items
            .insert(crate::item::Item::new_single(HEIGHT_ITEM_TYPE));
        if let Some(tile) = world.map.get_tile_mut(pos) {
            tile.body_mut().down_items_mut().push(item_id);
        }
    }

    /// D1: pushing a player onto a tile occupied by another creature (same floor) must
    /// return `NotEnoughRoom` (772 `NOROOM`) from Gate B (`MovePossible`), not a late
    /// `tile_query_add_creature` block. 772 `objects.srv` TypeID 99 = `{Container,Unpass}`
    /// (`objects.srv:61-64`) — any creature on the tile makes `CoordinateFlag(UNPASS)`
    /// true → `tile_is_bank_and_passable` returns false → `Ok(false)` → `NOROOM`.
    #[test]
    fn player_push_player_onto_occupied_tile_is_noroom() {
        let mut world = beat_driven_world();
        register_ground_bank(&mut world);

        let actor_pos = Position::new(100, 99, 7);
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        for &p in &[actor_pos, from, to] {
            ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
        }

        let actor = insert_player(&mut world, test_player("Actor", actor_pos));
        let mover = insert_player_on_tile(&mut world, test_player("Mover", from), from);
        // Blocker creature on the dest tile — registered on the map.
        let blocker =
            insert_monster_with_config(&mut world, "Blocker", to, 200, MonsterAiConfig::default());

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(
            rv,
            Err(ReturnValue::NotEnoughRoom),
            "D1: pushing a player onto an occupied tile must be NOROOM from Gate B"
        );

        // Neither the mover nor the blocker moved.
        assert_eq!(
            world.creatures.get(mover).map(|k| k.position()),
            Some(from),
            "mover must not have moved"
        );
        assert_eq!(
            world.creatures.get(blocker).map(|k| k.position()),
            Some(to),
            "blocker must not have moved"
        );
    }

    /// D2: cross-floor push onto an occupied tile — 772 lets creatures stack because a
    /// creature is `Unpass` but not `Unmove`, so `JumpPossible(dest, false)` passes. For
    /// a monster cross-floor push, C5 skips `MovePossible` entirely. After D3, no
    /// `tile_query_add_creature` blocks the stack. Both creatures end up on the dest tile.
    #[test]
    fn player_push_across_floor_onto_occupied_tile_stacks() {
        let mut world = beat_driven_world();
        register_height_item(&mut world, 24);

        let actor_pos = Position::new(100, 99, 7);
        let from = Position::new(100, 100, 7);
        // Down a floor (dz = 1) through open air at (101,100,7): the original binary's
        // `ThrowPossible` only tests lines on floors up to the origin's, so the column
        // above the destination must be open.
        let to = Position::new(101, 100, 8);
        for &p in &[actor_pos, from, to] {
            ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
        }
        // Place a height item on the dest tile → elevation sum = 24 ≥ 24 (passes gate).
        place_height_item(&mut world, to);

        let actor = insert_player(&mut world, test_player("Actor", actor_pos));
        // Monster mover — C5 skips MovePossible for dz != 0.
        let mover =
            insert_monster_with_config(&mut world, "Mover", from, 200, MonsterAiConfig::default());
        // Blocker creature on the dest tile.
        let blocker =
            insert_monster_with_config(&mut world, "Blocker", to, 200, MonsterAiConfig::default());

        let rv = world.player_push_creature(actor, mover, from, to);
        assert_eq!(
            rv,
            Ok(()),
            "D2: cross-floor push onto an occupied tile must succeed (creatures stack in 772)"
        );

        // Both creatures are now on the dest tile — stacked.
        assert_eq!(
            world.creatures.get(mover).map(|k| k.position()),
            Some(to),
            "mover must be on the dest tile after the cross-floor push"
        );
        assert_eq!(
            world.creatures.get(blocker).map(|k| k.position()),
            Some(to),
            "blocker must still be on the dest tile (stacked)"
        );
        // Verify they actually share the tile in the map.
        let dest_creatures = world
            .map
            .get_tile(to)
            .map_or_default(|t| t.body().creatures().to_vec());
        assert!(
            dest_creatures.contains(&mover) && dest_creatures.contains(&blocker),
            "D2: both mover and blocker must be registered on the dest tile (stacked)"
        );
    }
}

#[cfg(test)]
mod push_hole_spectator_tests {
    //! Push onto `FLOORCHANGE_DOWN` must chain `queryDestination` and notify spectators
    //! of the final downstairs tile — not freeze the creature on the hole.
    use super::*;
    use crate::creature::MonsterAiConfig;
    use crate::test_support::{
        beat_driven_world, ensure_walkable_tile, insert_monster_with_config,
        insert_spectator_player, synthetic_ground_item_type, test_player,
    };
    use crate::tile::{Tile, TileBody};
    use tfs_rust_common::ConnId;
    use tfs_rust_common::Position;
    use tfs_rust_common::enums::ZoneType;

    /// The one way down a creature can be pushed onto: it has no `Avoid` flag.
    const OPEN_TRAPDOOR: ItemTypeId = ItemTypeId(476);

    fn register_ground_bank(world: &mut GameWorld) {
        let mut new_db = (*world.items_db).clone();
        new_db.items.insert(
            ItemTypeId(1),
            synthetic_ground_item_type(ItemTypeId(1), 150),
        );
        new_db.items.insert(
            OPEN_TRAPDOOR,
            synthetic_ground_item_type(OPEN_TRAPDOOR, 150),
        );
        world.items_db = std::sync::Arc::new(new_db);
    }

    /// `player_push_creature` onto a `FLOORCHANGE_DOWN` tile lands downstairs
    /// and sends the actor (spectator conn) a creature-down update — not only a same-z 0x6D
    /// onto the hole. (Live item 293 has no xml floorchange; Lua `teleportTo` is Test B.)
    #[test]
    fn player_push_onto_hole_notifies_spectator_downstairs() {
        let mut world = beat_driven_world();
        register_ground_bank(&mut world);

        let from = Position::new(100, 100, 7);
        let hole = Position::new(101, 100, 7);
        let below = Position::new(101, 100, 8);
        let actor_pos = Position::new(100, 99, 7);
        let conn = ConnId(1);

        ensure_walkable_tile(&mut world.map, from, ItemTypeId(1));
        ensure_walkable_tile(&mut world.map, actor_pos, ItemTypeId(1));
        ensure_walkable_tile(&mut world.map, below, ItemTypeId(1));
        world.map.insert_tile(
            hole,
            Tile::Normal(TileBody {
                ground: Some(OPEN_TRAPDOOR),
                ground_item: None,
                stacks: None,
                flags: tilestate::FLOORCHANGE_DOWN,
                zone: ZoneType::Normal,
            }),
        );

        let actor = insert_spectator_player(&mut world, conn, test_player("Actor", actor_pos));
        let mover =
            insert_monster_with_config(&mut world, "Mover", from, 200, MonsterAiConfig::default());
        world.sessions.outgoing.clear();

        let rv = world.player_push_creature(actor, mover, from, hole);
        assert_eq!(rv, Ok(()));

        let pos = world.creatures.get(mover).map(|k| k.position());
        assert_eq!(
            pos,
            Some(below),
            "queryDestination must drop the creature downstairs"
        );
        let on_hole = world
            .map
            .get_tile(hole)
            .is_some_and(|t| t.body().creatures().contains(&mover));
        assert!(!on_hole, "creature must not stay registered on the hole");
        let pkts = world.sessions.outgoing.get(&conn);
        assert!(
            pkts.is_some_and(|p| p.iter().any(|b| !b.is_empty())),
            "spectator must receive a creature-down update (remove/appear), not a same-z hole 0x6D only"
        );
    }
}

/// The step direction `Go` takes toward `to` (any direction when `to` is not adjacent:
/// the adjacency check rejects that step). `None` for the player's own tile.
fn self_drag_direction(
    from: tfs_rust_common::Position,
    to: tfs_rust_common::Position,
) -> Option<tfs_rust_common::enums::Direction> {
    use tfs_rust_common::enums::Direction;
    let dx = (i32::from(to.x) - i32::from(from.x)).signum();
    let dy = (i32::from(to.y) - i32::from(from.y)).signum();
    Some(match (dx, dy) {
        (0, -1) => Direction::North,
        (1, 0) => Direction::East,
        (0, 1) => Direction::South,
        (-1, 0) => Direction::West,
        (-1, 1) => Direction::SouthWest,
        (1, 1) => Direction::SouthEast,
        (-1, -1) => Direction::NorthWest,
        (1, -1) => Direction::NorthEast,
        _ => return None,
    })
}

#[cfg(test)]
mod push_reach_tests {
    use super::*;
    use crate::container::Container;
    use crate::creature::CreatureKind;
    use crate::test_support::{
        beat_driven_world, ensure_walkable_tile, insert_player, synthetic_ground_item_type,
        test_player,
    };
    use tfs_rust_common::{ConnId, Position};

    /// `cract.cc:1528-1572` `NotifyGo`: a pushed player loses a chest window out of reach.
    #[test]
    fn pushed_player_out_of_reach_loses_ground_container() {
        let mut world = beat_driven_world();
        let mut db = (*world.items_db).clone();
        db.items.insert(
            ItemTypeId(1),
            synthetic_ground_item_type(ItemTypeId(1), 150),
        );
        world.items_db = std::sync::Arc::new(db);

        let actor_pos = Position::new(100, 99, 7);
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        let chest_pos = Position::new(99, 100, 7);
        for p in [actor_pos, from, to, chest_pos] {
            ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
        }
        let chest = world.items.insert(crate::item::Item::new(1987, 1));
        world
            .internal_add_item_to_tile(chest_pos, chest, crate::cylinder::CylinderFlags::NO_LIMIT)
            .expect("chest on tile");
        world.container_registry.register(Container::new(chest, 20));

        let actor = insert_player(&mut world, test_player("Actor", actor_pos));
        let mover = world
            .creatures
            .insert(CreatureKind::Player(test_player("Mover", from)));
        world.map.register_creature_at(from, mover);
        world.register_conn_mapping(ConnId(1), mover);
        world
            .container_registry
            .add_container(mover, chest, Some(0), 0)
            .expect("open chest");

        assert_eq!(world.player_push_creature(actor, mover, from, to), Ok(()));
        assert_eq!(world.creatures.get(mover).map(|k| k.position()), Some(to));
        assert!(
            world
                .container_registry
                .open_container_entries(mover)
                .is_empty(),
            "the pushed player's chest window closes"
        );
    }
}

#[cfg(test)]
mod house_yard_tests {
    //! 8.5: house yards are protected from items thrown in by uninvited players.
    use super::*;
    use crate::item::Item;
    use crate::test_support::{
        beat_driven_test_world, ensure_walkable_tile, insert_player, test_player,
    };
    use crate::tile::{HouseTile, Tile, TileBody};
    use std::sync::Arc;
    use tfs_rust_common::enums::ZoneType;
    use tfs_rust_content::otb::ItemType;

    const STONE: u16 = 1781;

    fn throw_into_house(protected: bool) -> Result<(), ReturnValue> {
        let mut world = beat_driven_test_world();
        world.mechanics.profile.house_items_need_invite = protected;
        let mut db = (*world.items_db).clone();
        db.items.insert(
            ItemTypeId(STONE),
            ItemType {
                id: STONE,
                server_id: STONE,
                client_id: STONE,
                flags: 1 << 6,
                ..ItemType::default()
            },
        );
        world.items_db = Arc::new(db);
        let here = Position::new(100, 100, 7);
        let yard = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, here, ItemTypeId(100));
        world.map.insert_tile(
            yard,
            Tile::House(HouseTile {
                inner: TileBody {
                    ground: Some(ItemTypeId(100)),
                    ground_item: None,
                    stacks: None,
                    flags: 0,
                    zone: ZoneType::Normal,
                },
                house_id: 7,
            }),
        );
        world.houses.ensure_houses([7]);
        let cid = insert_player(&mut world, test_player("Thrower", here));
        let stone = world.items.insert(Item::new_single(STONE));
        world
            .internal_add_item_to_tile(here, stone, CylinderFlags::NONE)
            .expect("stone on the ground");
        world.player_move_item(
            ConnId(1),
            cid,
            here,
            STONE,
            1,
            yard,
            1,
            stone,
            Instant::now(),
        )
    }

    #[test]
    fn uninvited_player_cannot_throw_items_into_a_house_from_8_5() {
        assert_eq!(throw_into_house(true), Err(ReturnValue::PlayerIsNotInvited));
        assert_ne!(
            throw_into_house(false),
            Err(ReturnValue::PlayerIsNotInvited)
        );
    }
}
