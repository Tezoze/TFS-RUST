//! Per-creature ToDo action queue for 772 idle-driven AI.
//!
//! - 772 `TCreature::Execute` / `ToDoList` — `cract.cc:728`.
//! - `ToDoWait` — `cract.cc:1008`; idle pacing — `crnonpl.cc:2693–2807,2852`.
//! - Global wakeup heap: [`ToDoQueue`](crate::todo_queue::ToDoQueue) + `next_wakeup`.
//!
//! # Clock seam (Phase 0 — documented, 1098 side not yet implemented)
//!
//! The ToDo engine is clock-agnostic by design. The seam is two methods on [`GameWorld`]:
//!
//! - **`now_beat()`** — current logical time. On 772 this is `server_ms` (Beat-quantized:
//!   `EarliestWalkTime = now + ceil(Delay/Beat)*Beat`, `cract.cc:1530`). On 1098 it will be
//!   a pass-through `Instant`-derived ms (no Beat quantization).
//! - **`schedule_at(cid, time)`** — insert into the global wakeup heap at `time`. Currently
//!   [`GameWorld::schedule_creature_wakeup`]; the 1098 adapter will wrap the same heap with
//!   a wall-clock → logical-ms conversion.
//!
//! **772 (current):** `server_ms` + `ToDoQueue` (Beat-quantized). All references to
//! `server_ms` / `next_wakeup` / `Beat` in this module are the 772 realization of this seam.
//! **1098 (future Phase 2):** continuous `Instant` → `server_ms` mapping, same heap, no
//! Beat quantization. The API contract (`schedule_at` / `now_beat`) does not change.

use std::collections::VecDeque;
use std::time::Instant;

use slotmap::Key;

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::monster_ai::{chebyshev, monster_idle_chase_step_budget};
use crate::pathfinding::CHASE_PATH_MAX_STEPS;
use crate::return_value::ReturnValue;
use crate::thing::Thing;
use tfs_rust_common::{ConnId, Position};

/// C++ `ToDoWait(1000)` after roam, dist_dance, dist_flee fail, master dist 2–3 (`crnonpl.cc`).
pub const MONSTER_IDLE_WAIT_MS: u64 = 1000;

/// C++ `ToDoWait(100)` re-arm on the active close-chase `ToDoAttack` tail when
/// `GetDistance() != 1` (`cract.cc:1353-1364`). Target-retained retry only —
/// roam/idle tails keep `MONSTER_IDLE_WAIT_MS` (`crnonpl.cc:2933`, `:2942`).
pub const MONSTER_CLOSE_CHASE_RETRY_MS: u64 = 100;

/// Snapshot per-creature + global ToDo state — enable with
/// `RUST_LOG=tfs_rust_core::creature_todo=debug,tfs_rust_core::idle_stimulus=debug`.
pub(crate) fn trace_creature_todo(world: &GameWorld, cid: CreatureId, event: &str) {
    let Some(k) = world.creatures.get(cid) else {
        tracing::debug!(event, ?cid, "idle_todo: creature gone");
        return;
    };
    let base = k.base();
    let name = base.name.as_str();
    let action_queue_len = base.todo.queue.len();
    let action_locked = base.todo.locked;
    let walk_queue_len = base.walk_queue.len();
    let follow = base
        .follow_target
        .map(|id| format!("{id:?}"))
        .unwrap_or_else(|| "-".into());
    tracing::debug!(
        event,
        creature = name,
        ?cid,
        server_ms = world.server_ms,
        action_queue_len,
        action_locked,
        walk_queue_len,
        next_wakeup = ?base.next_wakeup,
        heap_len = world.todo_queue.len(),
        follow,
        "idle_todo"
    );
    tracing::trace!(
        target: "chase",
        event = "todo_label",
        tick = world.chase_trace_tick(),
        id = cid.data().as_ffi(),
        name,
        label = event,
        queue_len = action_queue_len,
        locked = action_locked,
        walk_queue_len,
    );
}

/// Resolved-at-enqueue object identity for `Use`/`Move`/`Turn` actions.
///
/// Rust analog of the decompile's `Object` handle resolved by `GetObject` in
/// `ToDoUse`/`ToDoMove`/`ToDoTurn` (`cract.cc:1260/1125/1327`). Carries enough
/// to re-locate + re-validate the item at execute time (mirroring `Obj.exists()`
/// in the `Execute` drain, `cract.cc:783-898`). **Does not cache a raw `ItemId`** —
/// the SlotMap could reuse a freed slot's generation, so the executor must re-resolve
/// via `resolve_item_at_position` + `validate_item_sprite` and return `NOTACCESSIBLE`
/// on mismatch (F8 §7 risk note).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ActionObjectRef {
    /// Wire `Position` — encodes map tile / inventory slot / container slot via the
    /// `0xFFFF` / `0x40` conventions (same encoding `resolve_item_at_position` reads).
    pub pos: Position,
    /// Wire `stack_pos` / `RNum` — tile stack index or container slot index.
    pub stack_pos: u8,
    /// Expected client sprite id — re-validated at execute time via
    /// `validate_item_sprite` (mirrors `Obj.exists()` type check).
    pub sprite_id: u16,
    /// Clicked creature for `UseWithCreature` — `UseMagicItem` dest seed (`magic.cc:4063`).
    pub creature_id: Option<CreatureId>,
}

/// 772 ToDo action kinds — Rust enum instead of C++ `void*` task list.
///
/// Mirrors the `TToDoEntry::Code` discriminator in `cract.cc:812-868` (`TDGo`, `TDAttack`,
/// `TDWait`, …). `TDRotate` (`cract.cc:818`) is **not** modeled as a queued action: the 772
/// idle combat tail calls `Rotate(Target)` directly (`crnonpl.cc:2872-2873`), so the 0x6B turn
/// broadcast lands in the same beat as the first `TDGo` move packet — making the turn
/// imperceptible. Enqueuing it caused a visible "turn on the spot" defect (audit: turn-on-spot).
///
/// Not `Copy`: [`CreatureAction::Talk`] owns reply text (NPC-6 dialogue / drunk Hicks).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreatureAction {
    /// `TDGo` — execute one walk step from `listWalkDir`.
    Go,
    /// `TDWait` — absolute `Wait.Time` deadline (`cract.cc:1033` `ToDoWait`:
    /// `ServerMilliseconds + Delay`). Execute uses `max(deadline, EarliestWalkTime)`
    /// (`CalculateDelay` `cract.cc:905-915`).
    Wait { deadline_ms: u64 },
    /// `TDAttack` — melee/ranged strike (`cract.cc:1325`); execute stub until Phase E2.
    Attack,
    /// `TDTalk` — speak text on the next ToDo execute (`cract.cc:848`, `:1367-1390`).
    ///
    /// Player `CTalk` sets `check_spamming` true (mode / channel / addressee from the
    /// wire); `Execute` calls `player_say`. NPC replies and drunk `"Hicks!"` use
    /// [`Self::talk_text`] (`CheckSpamming=false` viewport broadcast).
    Talk {
        text: String,
        speak_class: u8,
        channel_id: u16,
        addressee: String,
        check_spamming: bool,
    },
    /// `TDChangeState` — deferred NPC activity transition (`cract.cc:859-861`, `:1393`).
    /// Execute sets Idle (clearing focus) with stimulus yield (`ChangeNPCState(..., true)`).
    ChangeNpcState { to_idle: bool },
    /// `TDUse` — `cract.cc:1258-1296` `ToDoUse`. `obj2.is_none()` = single-object use
    /// (`CUseObject` `receiving.cc:384`); `obj2.is_some()` = two-object use
    /// (`CUseTwoObjects` `receiving.cc:430`), gated by `earliest_multiuse_server_ms` in
    /// `CalculateDelay` (`cract.cc:925`). `open_index` is the client's preferred container
    /// cid (`UseItemPayload.index`, `cract.cc:1294` "next free container index"); 0 for
    /// `UseItemEx` (which has no index byte).
    Use {
        obj1: ActionObjectRef,
        obj2: Option<ActionObjectRef>,
        open_index: u8,
        /// Obj1 as `ToDoUse` found it at packet time (`cract.cc:1319`, `use_bound_772`).
        bound: Option<crate::ids::ItemId>,
    },
    /// `TDMove` — `cract.cc:1123-1172` `ToDoMove` (`CMoveObject` `receiving.cc:233`).
    /// `obj` = source, `dest` = throw destination (map/inventory/container encoded in
    /// `Position`), `count` = stack count. Maps to Rust `GamePacket::Throw` (not
    /// `MoveObject` — F8 §0.1 F5).
    Move {
        obj: ActionObjectRef,
        dest: Position,
        count: u8,
        /// The object `ToDoMove` found when the packet came in (`cract.cc:1184`
        /// `GetObject`). `TDMove` keeps its `ObjectID` and moves that object wherever it
        /// is by then (`cract.cc:823-826`); `None` re-resolves `obj` at execute.
        bound: Option<Thing>,
    },
    /// `TDTurn` — `cract.cc:1326-1351` `ToDoTurn` (rotate a rotatable *item*,
    /// `CTurnObject` `receiving.cc:549`). **Not** `CRotate` (player facing) — that is
    /// [`Self::Rotate`].
    Turn { obj: ActionObjectRef },
    /// `TDRotate` — `cract.cc:1168-1180` `ToDoRotate` (`CRotate` `receiving.cc:213`).
    /// Execute calls `TCreature::Rotate(int)` (`cract.cc:447-450`).
    Rotate {
        dir: tfs_rust_common::enums::Direction,
    },
    /// `TDTrade` — `cract.cc:1202-1256` `ToDoTrade` / execute `Trade` (`cract.cc:653`).
    Trade {
        obj: ActionObjectRef,
        partner_wire: u32,
    },
}

impl CreatureAction {
    /// NPC dialogue / drunk Hicks — `Talk(Mode, NULL, Text, false)` (`cract.cc:409`, `:848`).
    pub(crate) fn talk_text(text: impl Into<String>) -> Self {
        Self::Talk {
            text: text.into(),
            speak_class: 1, // TALKTYPE_SAY
            channel_id: 0,
            addressee: String::new(),
            check_spamming: false,
        }
    }
}

/// Per-creature action queue paired with the global wakeup heap.
#[derive(Debug, Clone, Default)]
pub struct CreatureTodo {
    pub queue: VecDeque<CreatureAction>,
    /// C++ `LockToDo` — true from `ToDoStart` until `ToDoClear` / batch drain
    /// (`cract.cc:1010-1012`). Blocks `IdleStimulus` / `ToDoYield` while a batch is in flight.
    pub locked: bool,
    /// C++ `Stop` flag — set by `ToDoStop` when `LockToDo` is true (`cract.cc:1002-1008`).
    /// The in-flight step lands, then `Execute` clears the rest and snapbacks
    /// (`cract.cc:813-817`, `:935-939`). A push `TDMove` behind a wait that has not
    /// finished is part of that rest.
    pub todo_stop: bool,
    /// Set when an action's `catch(RESULT)` already re-armed the list (`ToDoWait(1000);
    /// ToDoStart()`): 7.72 `Execute` then `break`s out of its loop (`cract.cc:904-932`)
    /// instead of running the new entry in the same pass.
    pub catch_break: bool,
}

impl CreatureTodo {
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    pub fn has_go(&self) -> bool {
        self.queue.iter().any(|a| matches!(a, CreatureAction::Go))
    }

    pub fn has_wait(&self) -> bool {
        self.queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Wait { .. }))
    }

    pub fn has_attack(&self) -> bool {
        self.queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Attack))
    }

    pub fn has_talk(&self) -> bool {
        self.queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Talk { .. }))
    }

    pub fn has_use(&self) -> bool {
        self.queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Use { .. }))
    }

    pub fn has_move(&self) -> bool {
        self.queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Move { .. }))
    }

    pub fn has_turn(&self) -> bool {
        self.queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Turn { .. }))
    }
}

impl GameWorld {
    pub(crate) fn creature_todo_queue_empty(&self, cid: CreatureId) -> bool {
        self.creatures
            .get(cid)
            .is_some_and(|k| k.base().todo.is_empty())
    }

    /// Push `Go` if not already queued — avoids duplicate action storms.
    pub(crate) fn enqueue_creature_go(&mut self, cid: CreatureId) -> bool {
        self.enqueue_creature_go_at(cid, false)
    }

    /// Push `Go` at queue front or back when not already queued.
    ///
    /// Mid-batch chase re-arms must use `front=true` so steps drain before `Attack`
    /// (`ToDoGo` then `TDAttack` — `cract.cc:1325`).
    pub(crate) fn enqueue_creature_go_at(&mut self, cid: CreatureId, front: bool) -> bool {
        let Some(k) = self.creatures.get_mut(cid) else {
            return false;
        };
        if k.base().todo.has_go() {
            return false;
        }
        if front {
            k.base_mut().todo.queue.push_front(CreatureAction::Go);
        } else {
            k.base_mut().todo.queue.push_back(CreatureAction::Go);
        }
        tracing::debug!(
            creature = k.base().name.as_str(),
            ?cid,
            front,
            action_queue_len = k.base().todo.queue.len(),
            "idle_todo: enqueue_go"
        );
        true
    }

    /// Push `Wait` onto the action queue with an absolute deadline
    /// (`cract.cc:1033` `ToDoWait` → `TD.Wait.Time = ServerMilliseconds + Delay`).
    pub(crate) fn enqueue_creature_wait(&mut self, cid: CreatureId, delay_ms: u64) -> bool {
        let deadline_ms = self.server_ms.saturating_add(delay_ms);
        let Some(k) = self.creatures.get_mut(cid) else {
            return false;
        };
        k.base_mut()
            .todo
            .queue
            .push_back(CreatureAction::Wait { deadline_ms });
        let name = k.base().name.clone();
        let queue_len = k.base().todo.queue.len();
        tracing::debug!(
            creature = name.as_str(),
            ?cid,
            delay_ms,
            deadline_ms,
            action_queue_len = queue_len,
            "idle_todo: enqueue_wait"
        );
        tracing::trace!(
            target: "chase",
            event = "todo_wait",
            tick = self.chase_trace_tick(),
            id = cid.data().as_ffi(),
            name = name.as_str(),
            delay_ms,
            phase = "enqueue",
        );
        true
    }

    /// Push `Attack` if not already queued.
    ///
    /// 772 `ToDoAttack` prepends `ToDoWait(100)` when `GetDistance() != 1`
    /// (`cract.cc:1358-1360`) — ranged arm floor. Monsters are Fist-only → distance 1.
    pub(crate) fn enqueue_creature_attack(&mut self, cid: CreatureId) -> bool {
        if self
            .creatures
            .get(cid)
            .is_none_or(|k| k.base().todo.has_attack())
        {
            return false;
        }
        let needs_ranged_wait = matches!(self.creatures.get(cid), Some(CreatureKind::Player(_)))
            && self.player_weapon_distance(cid) != 1;
        if needs_ranged_wait {
            self.enqueue_creature_wait(cid, 100);
        }
        let Some(k) = self.creatures.get_mut(cid) else {
            return false;
        };
        k.base_mut().todo.queue.push_back(CreatureAction::Attack);
        tracing::debug!(
            creature = k.base().name.as_str(),
            ?cid,
            action_queue_len = k.base().todo.queue.len(),
            "idle_todo: enqueue_attack"
        );
        true
    }

    /// C++ `TCreature::ToDoTalk` — `cract.cc:1367-1390`: enqueue `TDTalk` at the back.
    pub(crate) fn enqueue_creature_talk(
        &mut self,
        cid: CreatureId,
        text: impl Into<String>,
    ) -> bool {
        let Some(k) = self.creatures.get_mut(cid) else {
            return false;
        };
        k.base_mut()
            .todo
            .queue
            .push_back(CreatureAction::talk_text(text));
        tracing::debug!(
            creature = k.base().name.as_str(),
            ?cid,
            action_queue_len = k.base().todo.queue.len(),
            "idle_todo: enqueue_talk"
        );
        true
    }

    /// C++ `TCreature::ToDoAdd` preamble — `cract.cc:991-1000`.
    ///
    /// If a batch is already in flight (`todo.locked`), clears it first. Players with a
    /// pending `Go` receive a `SendSnapback` (`0xB5`). NPCs/monsters just get the queue
    /// cleared (any pending `ChangeNpcState` is applied by [`GameWorld::creature_todo_clear`]).
    /// Then appends `action` to the back of the queue.
    ///
    /// Phase A: used for NPC dialogue scheduling only; player/monster call sites still use
    /// the raw enqueue builders until audited in Phase B.
    pub(crate) fn creature_todo_add(&mut self, cid: CreatureId, action: CreatureAction) -> bool {
        let locked = self
            .creatures
            .get(cid)
            .is_some_and(|k| k.base().todo.locked);
        if locked {
            let had_go = self.creature_todo_clear(cid);
            if had_go && let Some(conn) = self.conn_for_creature(cid) {
                let dir_byte = self
                    .creatures
                    .get(cid)
                    .map(|k| k.base().direction as u8)
                    .unwrap_or(0);
                self.enqueue_encoded(conn, self.codec.encode_cancel_walk(dir_byte));
            }
        }
        let Some(k) = self.creatures.get_mut(cid) else {
            return false;
        };
        let name = k.base().name.clone();
        let queue_len = k.base().todo.queue.len().saturating_add(1);
        tracing::debug!(
            creature = name.as_str(),
            ?cid,
            ?action,
            action_queue_len = queue_len,
            "idle_todo: creature_todo_add"
        );
        k.base_mut().todo.queue.push_back(action);
        true
    }

    /// F8 S2 — validate that an item exists at the wire location with the expected
    /// sprite, using the **Use/Turn** resolution path (`resolve_item_at_position` +
    /// `find_tile_item_by_client_sprite` fallback for map tiles). Mirrors the
    /// decompile's `GetObject` (`cract.cc:1260/1327`) which throws `RESULT` at
    /// enqueue time if the object can't be resolved. Returns the `ActionObjectRef`
    /// (wire identity triple, unchanged) on success; `Err(NotPossible)` on failure —
    /// C++ `NOTACCESSIBLE` maps to `ReturnValue::NotPossible` (matching
    /// `walk/mod.rs:1506`'s `NOTACCESSIBLE` → `NotPossible` convention).
    ///
    /// Item-only — bare ground is not an `ItemId`. Use [`Self::validate_use_object_ref`]
    /// for `UseItem` (allows ground).
    pub(crate) fn validate_action_object_ref(
        &self,
        cid: CreatureId,
        obj: ActionObjectRef,
    ) -> Result<ActionObjectRef, ReturnValue> {
        let item_id = self.resolve_use_object(cid, obj.pos, obj.stack_pos, obj.sprite_id);
        let Some(item_id) = item_id else {
            return Err(ReturnValue::NotPossible);
        };
        // Re-validate sprite — mirrors `Obj.exists()` type check (`cract.cc:783-898`).
        if !self.validate_item_sprite(item_id, obj.sprite_id) {
            return Err(ReturnValue::NotPossible);
        }
        Ok(obj)
    }

    /// Use / UseEx **obj1** validation: item **or** bare map ground (TypeID match).
    ///
    /// Ground has no SlotMap `ItemId`. 772 `GetObject` still finds the bank by TypeID on
    /// the map chain; without this arm, `enqueue_player_use` never walks to floor teleports.
    pub(crate) fn validate_use_object_ref(
        &self,
        cid: CreatureId,
        obj: ActionObjectRef,
    ) -> Result<ActionObjectRef, ReturnValue> {
        if self.validate_action_object_ref(cid, obj).is_ok() {
            return Ok(obj);
        }
        if self
            .resolve_ground_use_type(obj.pos, obj.stack_pos, obj.sprite_id)
            .is_some()
        {
            return Ok(obj);
        }
        Err(ReturnValue::NotPossible)
    }

    /// Use-with **target** (obj2): item, creature, **or** an existing map tile.
    ///
    /// TFS `Game::playerUseItemEx` validates the from-item only; `RuneSpell` uses
    /// `toPosition` (`spells.cpp` `executeUse` / `playerRuneSpellCheck`). Empty
    /// ground-only tiles used to lack a SlotMap `ItemId` (`tile.rs` `item_id_for_use`);
    /// requiring an item or creature rejected floor aims (SD never poffed; GFB
    /// never cast). Accept any loaded map tile by position — rune miss vs AoE
    /// stays in `player_cast_rune`.
    ///
    /// C++ `Game::playerUseWithCreature` / `useItemEx` with a creature thing —
    /// needTarget runes also aim at creatures. Stock
    /// [`validate_action_object_ref`] only accepts items, so UseItemEx on a
    /// creature stackpos / UseWithCreature would fail before cast without the
    /// creature / tile arms below.
    pub(crate) fn validate_use_ex_target_ref(
        &self,
        cid: CreatureId,
        obj: ActionObjectRef,
    ) -> Result<ActionObjectRef, ReturnValue> {
        if self.validate_action_object_ref(cid, obj).is_ok() {
            return Ok(obj);
        }
        // 7.72 `ToDoUse` resolves Obj2 with `GetObject` (`cract.cc:1326`), which walks the
        // map chain for the first object whose disguise is the client's type, ignoring
        // `RNum` (`info.cc:412-427`); none → `NOTACCESSIBLE` at once.
        // `CUseOnCreature` passes the creature itself (`receiving.cc:512`).
        if obj
            .creature_id
            .is_some_and(|c| self.creatures.contains_key(c))
        {
            return Ok(obj);
        }
        if obj.pos.x != 0xFFFF && self.map_has_client_type(obj.pos, obj.sprite_id) {
            return Ok(obj);
        }
        Err(ReturnValue::NotPossible)
    }

    /// Whether the tile at `pos` holds an object the client calls `client_type`
    /// (99 = a creature).
    fn map_has_client_type(&self, pos: Position, client_type: u16) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        if client_type == 99 {
            return !body.creatures().is_empty();
        }
        let ground = body.ground.into_iter();
        let items = body
            .script_stack_item_ids()
            .filter_map(|id| self.items.get(id).map(|i| i.item_type));
        ground
            .chain(items)
            .any(|t| self.items_db.wire_id_for_server(t) == client_type)
    }

    /// F8 D2/D6 — `ObjectInRange` z-floor gate shared by `ToDoUse`/`ToDoMove`/
    /// `ToDoTurn` (`cract.cc:1131-1135/1272-1276/1332-1336`). For map-tile sources
    /// (`obj.pos.x != 0xFFFF`), throws `UPSTAIRS`/`DOWNSTAIRS` (Rust
    /// `FirstGoUpStairs`/`FirstGoDownStairs`) when the player and object are on
    /// different floors — before any walk attempt. Mirrors `info.cc:233-257`
    /// `ObjectInRange`'s `posz == ObjZ` precondition; the same-z Chebyshev
    /// `|dx|<=1 && |dy|<=1` reach test lives in the execute arms (D6).
    /// Inventory/container sources (`0xFFFF`) skip the check (always "adjacent").
    pub(crate) fn validate_action_object_z_floor(
        &self,
        cid: CreatureId,
        obj: ActionObjectRef,
    ) -> Result<(), ReturnValue> {
        if obj.pos.x == 0xFFFF {
            return Ok(());
        }
        let Some(k) = self.creatures.get(cid) else {
            return Err(ReturnValue::NotPossible);
        };
        let pp = k.position();
        // C++ `posz > ObjZ → UPSTAIRS` (player deeper than object → go up),
        // `posz < ObjZ → DOWNSTAIRS` (player above object → go down).
        if pp.z > obj.pos.z {
            Err(ReturnValue::FirstGoUpStairs)
        } else if pp.z < obj.pos.z {
            Err(ReturnValue::FirstGoDownStairs)
        } else {
            Ok(())
        }
    }

    /// F8 S2 — `ToDoUse` builder (`cract.cc:1258-1296`). Resolves both objects now
    /// (mirroring `GetObject`'s `throw RESULT` on failure), applies the D2/D6
    /// z-floor gate (`cract.cc:1272-1276`), enqueues walk-to-reach `Go` if the
    /// player isn't adjacent (`cract.cc:1281-1283` `ObjectInRange(1)` → `ToDoGo`),
    /// then `Wait{100}` (`receiving.cc:384/430`), then `Use`. `obj2.is_none()` =
    /// single-object `CUseObject` (`receiving.cc:384`); `obj2.is_some()` = two-object
    /// `CUseTwoObjects` (`receiving.cc:430`). `open_index` is the client's preferred
    /// container cid (`UseItemPayload.index`); 0 for `UseItemEx` (no index byte).
    pub(crate) fn enqueue_player_use(
        &mut self,
        cid: CreatureId,
        obj1: ActionObjectRef,
        obj2: Option<ActionObjectRef>,
        open_index: u8,
    ) -> Result<(), ReturnValue> {
        self.validate_use_object_ref(cid, obj1)?;
        if let Some(o2) = obj2 {
            // obj2 may be a creature (needTarget runes) — not only an item.
            self.validate_use_ex_target_ref(cid, o2)?;
        }
        // `ToDoUse` binds both objects at packet time (`cract.cc:1319-1330`).
        let bound = self.resolve_use_object(cid, obj1.pos, obj1.stack_pos, obj1.sprite_id);
        let obj2 = obj2.map(|o2| self.bind_use_target_creature(o2));
        // D2/D6 — `UPSTAIRS`/`DOWNSTAIRS` z-floor before walk/wait (`cract.cc:1272-1276`).
        self.validate_action_object_z_floor(cid, obj1)?;
        // D6 — `ObjectInRange(1)` enqueue-time range check (`cract.cc:1281-1283`).
        // If the player isn't adjacent to the map-tile source, enqueue `Go` walk
        // steps BEFORE `Wait{100}` + `Use` — matching the C++ `ToDoUse` builder which
        // calls `ToDoGo(…, false, INT_MAX)` before `ToDoWait(100)`. The execute arm's
        // `needs_walk` check remains as a fallback for edge cases (player pushed
        // mid-walk, etc.). Inventory/container sources (`0xFFFF`) are always in range.
        if !self.object_in_range(cid, obj1.pos, 1) {
            let now = Instant::now();
            self.setup_player_walk_to_target(cid, obj1.pos, now)?;
            // Push `Go` only if the walk queue has steps — `finish_creature_todo_execute`
            // re-arms `Go` for each subsequent step until the walk queue drains.
            let has_steps = self
                .creatures
                .get(cid)
                .is_some_and(|k| !k.base().walk_queue.is_empty());
            if has_steps && let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().todo.queue.push_back(CreatureAction::Go);
            }
        }
        // `ToDoWait(100)` then `ToDoUse(...)` — `receiving.cc:384/430`.
        self.enqueue_creature_wait(cid, 100);
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().todo.queue.push_back(CreatureAction::Use {
                obj1,
                obj2,
                open_index,
                bound,
            });
        }
        trace_creature_todo(self, cid, "enqueue_player_use");
        Ok(())
    }

    /// F8 S2 — `ToDoMove` builder (`cract.cc:1123-1172`, `CMoveObject`
    /// `receiving.cc:233`). Resolves the source object now, applies the D2/D6
    /// z-floor gate (`cract.cc:1131-1135`), enqueues walk-to-reach `Go` if the
    /// player isn't adjacent (`cract.cc:1138-1140` `ObjectInRange(1)` → `ToDoGo`),
    /// then `Wait{Delay}` + `Move`. The `CMoveObject` handler itself adds no
    /// leading `ToDoWait` — but `ToDoMove` **always** does, so the resulting queue
    /// for an adjacent map item is `[Wait{100}, Move]`.
    ///
    /// **P-B (P1):** the creature-container branch (`cract.cc:1144-1163`) sets
    /// `Delay = 1000` + remaining walk cooldown and requires the destination to
    /// have a `BANK` first object (ground tile). The item branch uses `Delay = 100`
    /// (`cract.cc:1155`). `dest` is the throw destination (map/inventory/container
    /// encoded in `Position`), `count` is the stack count. Maps to Rust
    /// `GamePacket::Throw` (not `MoveObject` — F8 §0.1 F5).
    pub(crate) fn enqueue_player_move(
        &mut self,
        cid: CreatureId,
        obj: ActionObjectRef,
        dest: Position,
        count: u8,
    ) -> Result<(), ReturnValue> {
        // 772 `ToDoMove` resolves the source object now via `GetObject`
        // (`cract.cc:1125`). Branch on creature-container vs item to select the
        // correct delay — P1 (`cract.cc:1144-1163`). `internal_get_thing_move`
        // already validates the sprite for items, so `validate_move_object_ref`
        // (which rejects creatures) is not called here.
        let thing = self.internal_get_thing_move(cid, obj.pos, obj.stack_pos, obj.sprite_id);
        let is_creature_container = matches!(thing, Some(Thing::Creature(_)));
        // 772 `GetObject` throws NOTACCESSIBLE if the object doesn't exist.
        if thing.is_none() {
            return Err(ReturnValue::NotPossible);
        }
        // D2/D6 — `UPSTAIRS`/`DOWNSTAIRS` z-floor before walk/wait (`cract.cc:1131-1135`).
        self.validate_action_object_z_floor(cid, obj)?;
        // D6 — `ObjectInRange(1)` enqueue-time range check (`cract.cc:1138-1140`).
        if !self.object_in_range(cid, obj.pos, 1) {
            let now = Instant::now();
            self.setup_player_walk_to_target(cid, obj.pos, now)?;
            let has_steps = self
                .creatures
                .get(cid)
                .is_some_and(|k| !k.base().walk_queue.is_empty());
            if has_steps && let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().todo.queue.push_back(CreatureAction::Go);
            }
        }
        // P-B (P1) — `cract.cc:1144-1163`: creature-container branch sets
        // `Delay = 1000` + remaining walk cooldown and requires a `BANK` (ground)
        // first object on the destination. Item branch uses `Delay = 100`
        // (`cract.cc:1155`). Without this, creature pushes fire at ~100 ms
        // instead of ~1000 ms (P1).
        let delay = if is_creature_container {
            // 772 `cract.cc:1145-1148`: dest must have a BANK first object (ground).
            // `ReturnValue::NotAccessible` doesn't exist in the Rust enum — use
            // `NotPossible` (matching existing `validate_move_object_ref` patterns).
            if dest.x == 0xFFFF {
                return Err(ReturnValue::NotPossible);
            }
            let Some(to_tile) = self.map.get_tile(dest) else {
                return Err(ReturnValue::NotPossible);
            };
            if to_tile.body().ground.is_none() {
                return Err(ReturnValue::NotPossible);
            }
            // 772 `cract.cc:1156-1159`: `Delay = 1000` + remaining walk cooldown.
            let mut d: u64 = 1000;
            if let Some(k) = self.creatures.get(cid) {
                let base = k.base();
                if base.earliest_walk_server_ms > self.server_ms {
                    d += base.earliest_walk_server_ms - self.server_ms;
                }
            }
            d
        } else {
            // D1 — item path: `Delay = 100` (`cract.cc:1155,1165`).
            100
        };
        self.enqueue_creature_wait(cid, delay);
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().todo.queue.push_back(CreatureAction::Move {
                obj,
                dest,
                count,
                bound: thing,
            });
        }
        trace_creature_todo(self, cid, "enqueue_player_move");
        Ok(())
    }

    /// F8 S2 — `ToDoTurn` builder (`cract.cc:1326-1351`, `CTurnObject`
    /// `receiving.cc:549`). Rotates a rotatable *item* (wall torch/rope) — **not**
    /// `CRotate` (player facing, `receiving.cc:213`, already immediate). Resolves
    /// the object now, applies the D2/D6 z-floor gate (`cract.cc:1334-1338`),
    /// enqueues walk-to-reach `Go` if the player isn't adjacent
    /// (`cract.cc:1340-1341` `ObjectInRange(1)` → `ToDoGo`), then `Wait{100}`
    /// (`receiving.cc:549`), then `Turn`. The executor is new code (S4 — nothing
    /// exists to reuse, F8 §0.1 F2).
    pub(crate) fn enqueue_player_turn(
        &mut self,
        cid: CreatureId,
        obj: ActionObjectRef,
    ) -> Result<(), ReturnValue> {
        self.validate_action_object_ref(cid, obj)?;
        // D2/D6 — `UPSTAIRS`/`DOWNSTAIRS` z-floor before walk/wait (`cract.cc:1334-1338`).
        self.validate_action_object_z_floor(cid, obj)?;
        // D6 — `ObjectInRange(1)` enqueue-time range check (`cract.cc:1340-1341`).
        if !self.object_in_range(cid, obj.pos, 1) {
            let now = Instant::now();
            self.setup_player_walk_to_target(cid, obj.pos, now)?;
            let has_steps = self
                .creatures
                .get(cid)
                .is_some_and(|k| !k.base().walk_queue.is_empty());
            if has_steps && let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().todo.queue.push_back(CreatureAction::Go);
            }
        }
        // `ToDoWait(100)` then `ToDoTurn(...)` — `receiving.cc:549`.
        self.enqueue_creature_wait(cid, 100);
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut()
                .todo
                .queue
                .push_back(CreatureAction::Turn { obj });
        }
        trace_creature_todo(self, cid, "enqueue_player_turn");
        Ok(())
    }

    /// Schedule the next action wakeup after `delay_ms` logical time.
    ///
    /// C++ `ToDoStart` sets `LockToDo = true` for the whole batch (`cract.cc:1010-1012`)
    /// until `ToDoClear`. Rust keeps [`CreatureTodo::locked`] set here and clears it only
    /// on explicit clear / batch drain ([`Self::creature_todo_release_lock_if_drained`]).
    pub(crate) fn todo_start_from_action(&mut self, cid: CreatureId, delay_ms: u64) {
        // C++ `ToDoStart` clamps `Delay < 1` to `1` (`cract.cc:1016`), so a re-insertion is always
        // at least `server_ms + 1` — strictly future, so it cannot be re-drained in the same beat.
        // This is the engine's anti-re-entrancy guarantee (audit Finding 17 / Phase 2).
        let delay = delay_ms.max(1);
        if let Some(k) = self.creatures.get_mut(cid)
            && !k.base().todo.is_empty()
        {
            k.base_mut().todo.locked = true;
        }
        self.schedule_creature_wakeup(cid, self.server_ms.saturating_add(delay));
    }

    /// Clear `LockToDo` when the todo batch and walk segment are fully drained
    /// (`cract.cc` `ToDoClear` before `IdleStimulus` when `ActToDo >= NrToDo`).
    ///
    /// A future `next_wakeup` after a popped `ToDoWait` still counts as in-flight
    /// (`cract.cc:795-801` leaves `TDWait` pending until Delay expires). Keep the lock
    /// so IdleStimulus cannot re-enter and erase the pause (NPC roam Wait(2000)).
    pub(crate) fn creature_todo_release_lock_if_drained(&mut self, cid: CreatureId) {
        let server_ms = self.server_ms;
        let Some(k) = self.creatures.get_mut(cid) else {
            return;
        };
        let base = k.base_mut();
        if !base.todo.is_empty() || !base.walk_queue.is_empty() {
            return;
        }
        if base.next_wakeup.is_some_and(|w| w > server_ms) {
            return;
        }
        base.todo.locked = false;
    }

    /// C++ `TDAttack` branch in `ToDoStart` — `cract.cc:909-918`.
    pub(crate) fn todo_attack_delay_ms(&self, cid: CreatureId) -> u64 {
        self.creatures
            .get(cid)
            .map(|k| {
                let base = k.base();
                crate::exhaust::swing_delay_ms(
                    base.earliest_attack_ms,
                    base.earliest_spell_server_ms,
                    self.server_ms,
                )
            })
            .unwrap_or(0)
    }

    /// F8 S3 — C++ `CalculateDelay(TDUse)` core — `cract.cc:925-932`. Returns
    /// `EarliestMultiuseTime - ServerMilliseconds` **only if `has_obj2`** (two-object
    /// use); single-object use is ungated (delay 0). Called by the execute-arm gate check
    /// (action already popped — passes `obj2.is_some()` directly). The S6 handler does NOT
    /// call this — the `Wait{100}` prefix drives the initial `ToDoStart` delay, and the
    /// multiuse gate is applied here when the `Use` action reaches the front during the
    /// execute drain (mirroring C++ `Execute` re-running `CalculateDelay` per entry).
    pub(crate) fn multiuse_gate_delay_ms(&self, cid: CreatureId, has_obj2: bool) -> u64 {
        if !has_obj2 {
            return 0;
        }
        self.creatures
            .get(cid)
            .map(|k| {
                crate::exhaust::multiuse_delay_ms(
                    k.base().earliest_multiuse_server_ms,
                    self.server_ms,
                    true,
                )
            })
            .unwrap_or(0)
    }

    /// Enqueue Wait and `ToDoStart` (`cract.cc:1061-1075`): the wakeup is at
    /// `CalculateDelay()` of the front entry, so a lone `Wait(1000)` sleeps 1000 ms.
    pub(crate) fn idle_enqueue_wait_and_start(&mut self, cid: CreatureId, delay_ms: u64) {
        if !self.enqueue_creature_wait(cid, delay_ms) {
            return;
        }
        trace_creature_todo(self, cid, "idle_enqueue_wait");
        self.todo_start(cid);
    }

    /// Enqueue `Wait` then `Go` and arm the first step — master follow Manhattan 3 (`crnonpl.cc:2769-2773`).
    pub(crate) fn idle_enqueue_wait_then_paced_go(
        &mut self,
        cid: CreatureId,
        wait_ms: u64,
        todo_via: Option<&str>,
    ) {
        if !self.enqueue_creature_wait(cid, wait_ms) {
            return;
        }
        if !self.enqueue_creature_go(cid)
            && !self
                .creatures
                .get(cid)
                .is_some_and(|k| k.base().todo.has_go())
        {
            return;
        }
        if tracing::enabled!(target: "chase", tracing::Level::TRACE)
            && let Some((from, dest, must_reach, max_steps)) =
                self.idle_todo_go_trace_contract(cid, todo_via)
            && let Some(k) = self.creatures.get(cid)
        {
            match todo_via.filter(|v| *v != "roam") {
                Some(arm) => {
                    tracing::trace!(
                        target: "chase",
                        event = "todo_go",
                        tick = self.chase_trace_tick(),
                        id = cid.data().as_ffi(),
                        name = k.base().name.as_str(),
                        from_x = from.x,
                        from_y = from.y,
                        from_z = from.z,
                        dest_x = dest.x,
                        dest_y = dest.y,
                        dest_z = dest.z,
                        must = must_reach,
                        max = max_steps,
                        arm,
                    );
                }
                None => {
                    tracing::trace!(
                        target: "chase",
                        event = "todo_go",
                        tick = self.chase_trace_tick(),
                        id = cid.data().as_ffi(),
                        name = k.base().name.as_str(),
                        from_x = from.x,
                        from_y = from.y,
                        from_z = from.z,
                        dest_x = dest.x,
                        dest_y = dest.y,
                        dest_z = dest.z,
                        must = must_reach,
                        max = max_steps,
                    );
                }
            }
        }
        // `ToDoStart` takes `CalculateDelay()` of the front entry, here the `Wait`
        // (`cract.cc:1061-1075`), not the step delay of the `Go` behind it.
        self.todo_start(cid);
    }

    fn idle_todo_go_trace_contract(
        &self,
        cid: CreatureId,
        todo_via: Option<&str>,
    ) -> Option<(Position, Position, bool, i32)> {
        let k = self.creatures.get(cid)?;
        let from = k.position();
        let follow_id = k.base().follow_target;
        let walk_step_dest = k.base().walk_queue.front().map(|dir| from.offset(*dir));
        let is_dance = todo_via == Some("idle_dance");
        let is_flee = todo_via == Some("idle_flee");

        let (dest, must_reach, max_steps) = if is_dance {
            (walk_step_dest.unwrap_or(from), true, i32::MAX)
        } else if is_flee {
            // 772 `SearchFlightField` follow-up `ToDoGo(must:true, INT_MAX)` (`crnonpl.cc:2680,2762`).
            (walk_step_dest.unwrap_or(from), true, i32::MAX)
        } else if let Some(follow_id) = follow_id {
            let dest = self
                .creatures
                .get(follow_id)
                .map(|t| t.position())
                .unwrap_or(from);
            let max_steps = match self.creatures.get(cid) {
                Some(CreatureKind::Monster(m)) => {
                    let target_distance = self.monster_effective_target_distance(m.target_distance);
                    let cheb = chebyshev(from, dest);
                    let uses_dist_branch =
                        self.monster_idle_uses_dist_branch(cid, from, follow_id, target_distance);
                    let is_dist_chase = uses_dist_branch && cheb > target_distance;
                    let is_melee_chase = !uses_dist_branch && cheb > 1;
                    let (budget, _) = monster_idle_chase_step_budget(
                        is_melee_chase,
                        is_dist_chase,
                        cheb,
                        target_distance,
                    );
                    budget as i32
                }
                _ => CHASE_PATH_MAX_STEPS as i32,
            };
            (dest, false, max_steps)
        } else {
            (from, false, CHASE_PATH_MAX_STEPS as i32)
        };

        Some((from, dest, must_reach, max_steps))
    }

    /// Enqueue Go (and optional trailing Wait), then schedule the Go wakeup.
    pub(crate) fn idle_enqueue_paced_go(
        &mut self,
        cid: CreatureId,
        first_step: bool,
        todo_via: Option<&str>,
        wait_after_ms: Option<u64>,
    ) {
        if !self.enqueue_creature_go(cid)
            && !self
                .creatures
                .get(cid)
                .is_some_and(|k| k.base().todo.has_go())
        {
            return;
        }
        if let Some(ms) = wait_after_ms {
            self.enqueue_creature_wait(cid, ms);
        }
        if tracing::enabled!(target: "chase", tracing::Level::TRACE)
            && let Some(k) = self.creatures.get(cid)
        {
            let follow_id = k.base().follow_target;
            let is_dance = todo_via == Some("idle_dance");
            let is_flee = todo_via == Some("idle_flee");

            if let Some((from, dest, must_reach, max_steps)) =
                self.idle_todo_go_trace_contract(cid, todo_via)
            {
                let arm = todo_via.filter(|v| *v != "roam");
                if is_dance || is_flee || follow_id.is_some() {
                    match arm {
                        Some(arm) => {
                            tracing::trace!(
                                target: "chase",
                                event = "todo_go",
                                tick = self.chase_trace_tick(),
                                id = cid.data().as_ffi(),
                                name = k.base().name.as_str(),
                                from_x = from.x,
                                from_y = from.y,
                                from_z = from.z,
                                dest_x = dest.x,
                                dest_y = dest.y,
                                dest_z = dest.z,
                                must = must_reach,
                                max = max_steps,
                                arm,
                            );
                        }
                        None => {
                            tracing::trace!(
                                target: "chase",
                                event = "todo_go",
                                tick = self.chase_trace_tick(),
                                id = cid.data().as_ffi(),
                                name = k.base().name.as_str(),
                                from_x = from.x,
                                from_y = from.y,
                                from_z = from.z,
                                dest_x = dest.x,
                                dest_y = dest.y,
                                dest_z = dest.z,
                                must = must_reach,
                                max = max_steps,
                            );
                        }
                    }
                } else if todo_via == Some("roam") {
                    tracing::trace!(
                        target: "chase",
                        event = "todo_go",
                        tick = self.chase_trace_tick(),
                        id = cid.data().as_ffi(),
                        name = k.base().name.as_str(),
                        via = "enter",
                        from_x = from.x,
                        from_y = from.y,
                        from_z = from.z,
                        dest_x = from.x,
                        dest_y = from.y,
                        dest_z = from.z,
                        must = false,
                        max = 1,
                        arm = "roam",
                    );
                }
            }
        }
        trace_creature_todo(self, cid, "idle_enqueue_go");
        // Phase 4: 1098 arm deleted — both eras use the beat `todo_start_go_delay` path.
        let _ = self.todo_start_go_delay(cid, first_step);
    }

    /// Arm the next todo step on the heap without synchronous re-entry (avoids stack overflow).
    pub(crate) fn schedule_immediate_todo_wakeup(&mut self, cid: CreatureId) {
        if let Some(k) = self.creatures.get_mut(cid) {
            let base = k.base_mut();
            if !base.todo.is_empty() || !base.walk_queue.is_empty() {
                base.todo.locked = true;
            }
        }
        self.schedule_creature_wakeup(cid, self.server_ms.saturating_add(1));
    }

    /// C++ `TCreature::ToDoYield` — `cract.cc:1001` (`ToDoWait(0)` + `ToDoStart` when not `LockToDo`).
    pub(crate) fn creature_todo_yield(&mut self, cid: CreatureId) {
        // Phase 4: 1098 defer deleted — both eras use ToDo yield.
        let locked = self
            .creatures
            .get(cid)
            .is_some_and(|k| k.base().todo.locked);
        if locked {
            return;
        }
        if !self.enqueue_creature_wait(cid, 0) {
            return;
        }
        trace_creature_todo(self, cid, "todo_yield");
        // C++ `ToDoYield` = `ToDoWait(0)` + `ToDoStart` (`cract.cc:1076-1082`). `ToDoStart`
        // takes `CalculateDelay()`, and for a `TDWait` that is `max(Wait.Time,
        // EarliestWalkTime)` (`cract.cc:952-966`): a yield right after a step waits out the
        // step. `ToDoStart` clamps `Delay < 1` to 1 (`cract.cc:1067`).
        let delay = self.todo_calculate_delay_ms(cid);
        self.todo_start_from_action(cid, delay);
    }

    /// C++ `TCreature::ToDoStart` (`cract.cc:1061-1075`): arm the next wakeup at
    /// `CalculateDelay()` (at least 1 ms) when the list is not empty.
    pub(crate) fn todo_start(&mut self, cid: CreatureId) {
        if self.creature_todo_queue_empty(cid) {
            return;
        }
        let delay = self.todo_calculate_delay_ms(cid);
        self.todo_start_from_action(cid, delay);
    }

    /// C++ `TCreature::CalculateDelay` (`cract.cc:952-1000`) for the front of the queue.
    pub(crate) fn todo_calculate_delay_ms(&self, cid: CreatureId) -> u64 {
        let Some(k) = self.creatures.get(cid) else {
            return 0;
        };
        let base = k.base();
        let now = self.server_ms;
        match base.todo.queue.front() {
            Some(CreatureAction::Wait { deadline_ms }) => (*deadline_ms)
                .max(base.earliest_walk_server_ms)
                .saturating_sub(now),
            Some(CreatureAction::Go) => base.earliest_walk_server_ms.saturating_sub(now),
            Some(CreatureAction::Use { obj2, .. }) => crate::exhaust::multiuse_delay_ms(
                base.earliest_multiuse_server_ms,
                now,
                obj2.is_some(),
            ),
            Some(CreatureAction::Attack) => self.todo_attack_delay_ms(cid),
            _ => 0,
        }
    }

    /// Whether `cid` runs on the unified 772 ToDo/`Execute`/`IdleStimulus` path.
    ///
    /// Phase 0 walk-engine unification: widened from monster-only to include **players** so both
    /// share `Execute` → `Go`/`Attack` → `IdleStimulus` → `Combat.CanToDoAttack`
    /// (`cract.cc:783`, `crplayer.cc:388`). NPC-6: NPCs share the same path for reply
    /// timing, roam, and sleep/wake (`TNPC::IdleStimulus` `crnonpl.cc:1718`).
    /// Phase 6: `beat_driven_loop` collapsed — both eras unconditionally use the ToDo path.
    pub(crate) fn creature_uses_todo_execute(&self, cid: CreatureId) -> bool {
        self.creatures.get(cid).is_some_and(|k| {
            matches!(
                k,
                CreatureKind::Monster(_) | CreatureKind::Player(_) | CreatureKind::Npc(_)
            )
        })
    }

    /// F8 S4 — C++ `Execute` `RESULT` catch — `cract.cc:870-889`.
    ///
    /// Called by the `Use`/`Move`/`Turn` execute arms when the executor returns
    /// `Err(rv)`. Mirrors the C++ catch:
    /// 1. `ToDoClear()` — clear the queue; `had_pending_go` drives the snapback decision
    ///    (`cract.cc:871`, `:953-989`).
    /// 2. `EXHAUSTED` → `ToDoWait(1000)` + `ToDoStart` (`cract.cc:872-874`).
    ///    Else → `ToDoYield` = `ToDoWait(0)` + `ToDoStart` (`cract.cc:875-877`, `:1026-1031`).
    /// 3. Player-only: `SendResult` (= `send_cancel_message`) + conditional `SendSnapback`
    ///    (`cract.cc:879-886`). Snapback is skipped for `MOVENOTPOSSIBLE` / `NOTINVITED` /
    ///    `ENTERPROTECTIONZONE` (772 RESULT codes 52/50/48, `enums.hh:440-444`).
    ///
    /// 772 RESULT → Rust `ReturnValue` mapping (approximate — no exact variants for
    /// `MOVENOTPOSSIBLE`/`NOTTURNABLE`/`DESTROYED`; `NotPossible`/`ThereIsNoWay` are the
    /// existing convention per `walk/mod.rs:1506`):
    /// - `EXHAUSTED` (49) → `YouAreExhausted`
    /// - `NOTINVITED` (50) → `PlayerIsNotInvited`
    /// - `ENTERPROTECTIONZONE` (48) → `ActionNotPermittedInProtectionZone` (combat)
    ///   or `PlayerIsPzLocked` (walk PZ-entry lock — same snapback set)
    /// - `MOVENOTPOSSIBLE` (52) → `NotPossible` (Go arm only — `on_walk_step_rejected`)
    /// - `NOWAY` → `ThereIsNoWay` (NOT `MOVENOTPOSSIBLE` — not in the 3-result snapback set)
    pub(crate) fn apply_todo_result_catch(&mut self, cid: CreatureId, rv: ReturnValue) {
        // 772 `SnapbackNecessary = (this->ToDoClear() || this->Stop)` (`cract.cc:871`).
        // `Stop` must be captured before `creature_todo_clear` resets `todo_stop`.
        let was_stopped = self
            .creatures
            .get(cid)
            .is_some_and(|k| k.base().todo.todo_stop);

        // `ToDoClear` — clear the queue. `creature_todo_clear` also clears walk state
        // (broader than C++ `ToDoClear`, but correct for a failed action restart).
        let had_pending_go = self.creature_todo_clear(cid);

        let snapback_necessary = had_pending_go || was_stopped;

        if rv == ReturnValue::YouAreExhausted {
            // `EXHAUSTED` → `ToDoWait(1000)` + `ToDoStart` (`cract.cc:872-874`).
            self.enqueue_creature_wait(cid, 1000);
            self.todo_start_from_action(cid, 1000);
            trace_creature_todo(self, cid, "result_catch_exhausted");
        } else {
            // `ToDoYield` = `ToDoWait(0)` + `ToDoStart` (`cract.cc:875-877`, `:1026-1031`).
            self.enqueue_creature_wait(cid, 0);
            self.todo_start_from_action(cid, 0);
            trace_creature_todo(self, cid, "result_catch_yield");
        }

        // Player-only: `SendResult` + conditional `SendSnapback` (`cract.cc:879-886`).
        if let Some(conn) = self.conn_for_creature(cid) {
            self.send_result_player(conn, cid, rv, snapback_necessary);
        }
    }

    /// `SendResult` + conditional `SendSnapback` — the player tail of the `RESULT` catch
    /// (`cract.cc:879-886`). Split out so `apply_todo_result_catch` stays readable.
    ///
    /// C++ splits the snapback across two functions:
    /// - **`SendResult`** (`sending.cc:351-356`) sends `SendSnapback` **unconditionally** for
    ///   `ENTERPROTECTIONZONE` / `NOTINVITED` / `MOVENOTPOSSIBLE` (the "3-result set").
    /// - **`Execute` catch** (`cract.cc:881-886`) sends `SendSnapback` for **other** results
    ///   only when `SnapbackNecessary` (a pending `TDGo` was cleared). The 3-result exemption
    ///   here exists only to avoid a double snapback.
    ///
    /// Net: 3-result set → 1 unconditional snapback; other results → 1 snapback iff
    /// `SnapbackNecessary`. `MOVENOTPOSSIBLE` never reaches this path (the Go arm uses
    /// `on_walk_step_rejected`), so only the first 2 are listed. `ThereIsNoWay` (C++ `NOWAY`)
    /// is NOT in the 3-result set — it was wrongly exempt (S4/S6 fix).
    fn send_result_player(
        &mut self,
        conn: ConnId,
        cid: CreatureId,
        rv: ReturnValue,
        snapback: bool,
    ) {
        // `SendResult` — `sending.cc:285-357`: text via `SendMessage(TALK_FAILURE_MESSAGE, ...)`.
        self.send_cancel_message(conn, rv);
        // `SendResult` sends `SendSnapback` unconditionally for the 3-result set
        // (`sending.cc:353-355`). `MOVENOTPOSSIBLE` is in the C++ set but never reaches
        // this path (Go arm → `on_walk_step_rejected`), so only 2 variants are listed.
        let send_result_snapback = matches!(
            rv,
            ReturnValue::PlayerIsNotInvited // NOTINVITED (50)
                | ReturnValue::ActionNotPermittedInProtectionZone // ENTERPROTECTIONZONE (48) combat
                | ReturnValue::PlayerIsPzLocked // ENTERPROTECTIONZONE (48) walk PZ-entry lock
        );
        // Explicit `SendSnapback` from the Execute catch — gated on `SnapbackNecessary`
        // (`had_pending_go`). The 3-result exemption is already handled by
        // `send_result_snapback` above (unconditional), so no exempt guard needed here.
        if send_result_snapback || snapback {
            let dir_byte = self
                .creatures
                .get(cid)
                .map(|k| k.base().direction as u8)
                .unwrap_or(0);
            self.enqueue_encoded(conn, self.codec.encode_cancel_walk(dir_byte));
        }
    }
}

#[cfg(test)]
mod tests {
    use tfs_rust_common::Position;

    use crate::creature::CreatureKind;
    use crate::creature_todo::{
        ActionObjectRef, CreatureAction, CreatureTodo, MONSTER_IDLE_WAIT_MS,
    };
    use crate::ids::CreatureId;
    use crate::test_world::support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, dist_idle_monster_config,
        ensure_walkable_tile, insert_monster, insert_monster_with_config, insert_player,
        minimal_world, test_player,
    };

    fn beat_driven_test_world_at(ms: u64) -> crate::game_world::GameWorld {
        let mut world = beat_driven_test_world();
        world.server_ms = ms;
        world
    }

    #[test]
    fn wait_action_queues_go_then_wait() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let monster = insert_monster(&mut world, "Rat", pos, 200);

        world.idle_enqueue_paced_go(monster, true, Some("roam"), Some(MONSTER_IDLE_WAIT_MS));

        let todo = &world.creatures.get(monster).unwrap().base().todo;
        assert_eq!(todo.queue.len(), 2);
        assert!(matches!(todo.queue[0], CreatureAction::Go));
        assert!(matches!(
            todo.queue[1],
            CreatureAction::Wait {
                deadline_ms: MONSTER_IDLE_WAIT_MS
            }
        ));
    }

    #[test]
    fn wait_execute_schedules_wakeup_at_delay() {
        let mut world = beat_driven_test_world_at(500);
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let monster = insert_monster(&mut world, "Rat", pos, 200);

        world.idle_enqueue_wait_and_start(monster, MONSTER_IDLE_WAIT_MS);
        world.run_monster_todo_execute(monster);

        let base = world.creatures.get(monster).unwrap().base();
        assert!(
            matches!(
                base.todo.queue.front(),
                Some(CreatureAction::Wait { deadline_ms })
                    if *deadline_ms == 500 + MONSTER_IDLE_WAIT_MS
            ),
            "a future Wait stays queued until it is due"
        );
        assert_eq!(base.next_wakeup, Some(500 + MONSTER_IDLE_WAIT_MS));
    }

    #[test]
    fn idle_todo_go_trace_contract_uses_dist_chase_step_budget() {
        let mut world = beat_driven_test_world();
        let mpos = Position::new(100, 100, 7);
        let ppos = Position::new(106, 100, 7);
        for x in 100..=106u16 {
            ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), 150);
        }

        let monster = insert_monster_with_config(
            &mut world,
            "Hunter",
            mpos,
            200,
            dist_idle_monster_config(4),
        );
        let player = insert_player(&mut world, test_player("Hero", ppos));
        world.map.register_creature_at(ppos, player);

        if let Some(CreatureKind::Monster(m)) = world.creatures.get_mut(monster) {
            m.base.follow_target = Some(player);
            m.base.attack_target = Some(player);
        }

        let (_, dest, must_reach, max_steps) = world
            .idle_todo_go_trace_contract(monster, Some("idle_drain"))
            .expect("trace contract");
        assert_eq!(dest, ppos);
        assert!(!must_reach);
        assert_eq!(max_steps, 2, "dist chase at cheb=6 band=4 must log max=2");
    }

    #[test]
    fn idle_todo_go_trace_contract_uses_single_step_flee_contract() {
        let mut world = beat_driven_test_world();
        let mpos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, mpos, 150);
        ensure_walkable_tile(&mut world.map, Position::new(101, 100, 7), 150);

        let monster = insert_monster(&mut world, "Hunter", mpos, 200);
        if let Some(k) = world.creatures.get_mut(monster) {
            k.base_mut()
                .walk_queue
                .push_back(tfs_rust_common::enums::Direction::East);
        }

        let (_, dest, must_reach, max_steps) = world
            .idle_todo_go_trace_contract(monster, Some("idle_flee"))
            .expect("trace contract");
        assert_eq!(dest, Position::new(101, 100, 7));
        assert!(must_reach);
        assert_eq!(
            max_steps,
            i32::MAX,
            "flee trace must mirror ToDoGo(must=true,max=INT_MAX)"
        );
    }

    #[test]
    fn has_use_move_turn_helpers_detect_queued_variants() {
        let obj = ActionObjectRef {
            pos: Position::new(100, 100, 7),
            stack_pos: 0,
            sprite_id: 100,
            creature_id: None,
        };
        let mut todo = CreatureTodo::default();
        assert!(!todo.has_use());
        assert!(!todo.has_move());
        assert!(!todo.has_turn());

        todo.queue.push_back(CreatureAction::Use {
            obj1: obj,
            obj2: None,
            open_index: 0,
            bound: None,
        });
        assert!(todo.has_use());
        assert!(!todo.has_move());
        assert!(!todo.has_turn());

        todo.queue.push_back(CreatureAction::Move {
            obj,
            dest: Position::new(101, 100, 7),
            count: 1,
            bound: None,
        });
        assert!(todo.has_use());
        assert!(todo.has_move());
        assert!(!todo.has_turn());

        todo.queue.push_back(CreatureAction::Turn { obj });
        assert!(todo.has_use());
        assert!(todo.has_move());
        assert!(todo.has_turn());
    }

    // === F8 S2 — builder queue-shape + failure tests ===
    // C++ ref: `cract.cc:1258-1296` `ToDoUse`, `:1123-1172` `ToDoMove`,
    //          `:1326-1351` `ToDoTurn`; `receiving.cc:384/430/233/549` handlers.
    // The `beat_driven_test_world` items_db registers bag (1987, GROUP_CONTAINER)
    // and gold (2148, pickupable) with `client_id=0` (default), so `sprite_id=0`
    // validates via `validate_item_sprite` (`client_id_for_server == 0`).

    /// Place a bag (container) item on a tile and return its `ActionObjectRef`.
    /// Used by the Use/Turn success tests — `item_id_for_tile_use` finds
    /// containers via `is_container` priority.
    fn place_bag_on_tile(
        world: &mut crate::game_world::GameWorld,
        pos: Position,
    ) -> ActionObjectRef {
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let item_id = world.items.insert(crate::item::Item::new_single(1987));
        world
            .map
            .get_tile_mut(pos)
            .expect("tile just inserted")
            .add_item(item_id);
        ActionObjectRef {
            pos,
            stack_pos: 0,
            sprite_id: 1987,
            creature_id: None,
        }
    }

    /// Place a gold (pickupable, moveable) item on a tile and return its
    /// `ActionObjectRef`. Used by the Move success test —
    /// `internal_get_thing_move` finds moveable down-items via `get_top_down_item`.
    fn place_gold_on_tile(
        world: &mut crate::game_world::GameWorld,
        pos: Position,
    ) -> ActionObjectRef {
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let item_id = world.items.insert(crate::item::Item::new_single(2148));
        world
            .map
            .get_tile_mut(pos)
            .expect("tile just inserted")
            .add_item(item_id);
        ActionObjectRef {
            pos,
            stack_pos: 0,
            sprite_id: 2148,
            creature_id: None,
        }
    }

    fn register_item_type(
        world: &mut crate::game_world::GameWorld,
        item_type_id: u16,
        mut it: tfs_rust_content::otb::ItemType,
    ) {
        it.id = item_type_id;
        it.server_id = item_type_id;
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(item_type_id, it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }

    /// Wall (hook orientation) + hangable on the same tile via `internal_add_item_to_tile`.
    fn place_hangable_on_hook_wall(
        world: &mut crate::game_world::GameWorld,
        wall_pos: Position,
        wall_type: u16,
        hang_type: u16,
        wall_flags: u32,
        hang_flags: u32,
    ) -> ActionObjectRef {
        ensure_walkable_tile(&mut world.map, wall_pos, TEST_SYNTHETIC_GROUND_WP);
        register_item_type(
            world,
            wall_type,
            tfs_rust_content::otb::ItemType {
                flags: wall_flags,
                client_id: wall_type,
                ..tfs_rust_content::otb::ItemType::default()
            },
        );
        register_item_type(
            world,
            hang_type,
            tfs_rust_content::otb::ItemType {
                flags: hang_flags,
                client_id: hang_type,
                ..tfs_rust_content::otb::ItemType::default()
            },
        );
        let wall_id = world.items.insert(crate::item::Item::new_single(wall_type));
        world
            .internal_add_item_to_tile(wall_pos, wall_id, crate::cylinder::CylinderFlags::NO_LIMIT)
            .expect("place wall");
        let hang_id = world.items.insert(crate::item::Item::new_single(hang_type));
        world
            .internal_add_item_to_tile(wall_pos, hang_id, crate::cylinder::CylinderFlags::NO_LIMIT)
            .expect("place hangable");
        ActionObjectRef {
            pos: wall_pos,
            stack_pos: 0,
            sprite_id: hang_type,
            creature_id: None,
        }
    }

    fn insert_test_player(world: &mut crate::game_world::GameWorld, pos: Position) -> CreatureId {
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let cid = world
            .creatures
            .insert(CreatureKind::Player(test_player("S2Hero", pos)));
        world.map.register_creature_at(pos, cid);
        cid
    }

    #[test]
    fn enqueue_player_use_single_prepends_wait_then_use() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj1 = place_bag_on_tile(&mut world, item_pos);

        world
            .enqueue_player_use(cid, obj1, None, 0)
            .expect("bag on tile resolves");

        let todo = &world.creatures.get(cid).unwrap().base().todo;
        assert_eq!(todo.queue.len(), 2, "Use single → [Wait{{100}}, Use]");
        assert!(matches!(
            todo.queue[0],
            CreatureAction::Wait { deadline_ms: 100 }
        ));
        match todo.queue[1] {
            CreatureAction::Use {
                obj1: ref o1,
                obj2,
                open_index,
                ..
            } => {
                assert_eq!(*o1, obj1);
                assert!(obj2.is_none(), "single-object use has no obj2");
                assert_eq!(open_index, 0);
            }
            ref other => panic!("expected Use, got {other:?}"),
        }
    }

    #[test]
    fn enqueue_player_use_two_object_prepends_wait_then_use_with_obj2() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        let item_pos2 = Position::new(102, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj1 = place_bag_on_tile(&mut world, item_pos);
        let obj2 = place_bag_on_tile(&mut world, item_pos2);

        world
            .enqueue_player_use(cid, obj1, Some(obj2), 3)
            .expect("both bags resolve");

        let todo = &world.creatures.get(cid).unwrap().base().todo;
        assert_eq!(todo.queue.len(), 2, "Use two-object → [Wait{{100}}, Use]");
        assert!(matches!(
            todo.queue[0],
            CreatureAction::Wait { deadline_ms: 100 }
        ));
        match todo.queue[1] {
            CreatureAction::Use {
                obj1: _,
                obj2: Some(ref o2),
                open_index,
                ..
            } => {
                assert_eq!(*o2, obj2);
                assert_eq!(open_index, 3);
            }
            ref other => panic!("expected Use with obj2, got {other:?}"),
        }
    }

    #[test]
    fn enqueue_player_move_prepends_wait_then_move() {
        // D1 — `ToDoMove` always calls `this->ToDoWait(100)` (`cract.cc:1155,1165`),
        // so the builder queue is `[Wait{100}, Move]`, matching the reference's
        // ~100 ms throw floor (not the next-beat ~1 ms execution the old code had).
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        let dest = Position::new(105, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj = place_gold_on_tile(&mut world, item_pos);

        world
            .enqueue_player_move(cid, obj, dest, 1)
            .expect("gold on tile resolves");

        let todo = &world.creatures.get(cid).unwrap().base().todo;
        assert_eq!(todo.queue.len(), 2, "Move → [Wait{{100}}, Move]");
        assert!(
            matches!(todo.queue[0], CreatureAction::Wait { deadline_ms: 100 }),
            "front = Wait{{100}}"
        );
        match todo.queue[1] {
            CreatureAction::Move {
                obj: ref o,
                dest: d,
                count,
                ..
            } => {
                assert_eq!(*o, obj);
                assert_eq!(d, dest);
                assert_eq!(count, 1);
            }
            ref other => panic!("expected Move, got {other:?}"),
        }
    }

    #[test]
    fn enqueue_player_turn_prepends_wait_then_turn() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj = place_bag_on_tile(&mut world, item_pos);

        world
            .enqueue_player_turn(cid, obj)
            .expect("bag on tile resolves");

        let todo = &world.creatures.get(cid).unwrap().base().todo;
        assert_eq!(todo.queue.len(), 2, "Turn → [Wait{{100}}, Turn]");
        assert!(matches!(
            todo.queue[0],
            CreatureAction::Wait { deadline_ms: 100 }
        ));
        match todo.queue[1] {
            CreatureAction::Turn { obj: ref o } => assert_eq!(*o, obj),
            ref other => panic!("expected Turn, got {other:?}"),
        }
    }

    #[test]
    fn enqueue_player_use_fails_on_absent_object() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let absent = ActionObjectRef {
            pos: Position::new(200, 200, 7), // no tile, no item
            stack_pos: 0,
            sprite_id: 0,
            creature_id: None,
        };

        let result = world.enqueue_player_use(cid, absent, None, 0);

        assert_eq!(result, Err(crate::return_value::ReturnValue::NotPossible));
        assert!(
            world.creatures.get(cid).unwrap().base().todo.is_empty(),
            "failed builder must not enqueue anything"
        );
    }

    #[test]
    fn enqueue_player_turn_fails_on_absent_object() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let absent = ActionObjectRef {
            pos: Position::new(200, 200, 7),
            stack_pos: 0,
            sprite_id: 0,
            creature_id: None,
        };

        let result = world.enqueue_player_turn(cid, absent);

        assert_eq!(result, Err(crate::return_value::ReturnValue::NotPossible));
        assert!(
            world.creatures.get(cid).unwrap().base().todo.is_empty(),
            "failed builder must not enqueue anything"
        );
    }

    #[test]
    fn enqueue_player_move_fails_on_absent_object() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let absent = ActionObjectRef {
            pos: Position::new(200, 200, 7),
            stack_pos: 0,
            sprite_id: 0,
            creature_id: None,
        };

        let result = world.enqueue_player_move(cid, absent, Position::new(105, 100, 7), 1);

        assert_eq!(result, Err(crate::return_value::ReturnValue::NotPossible));
        assert!(
            world.creatures.get(cid).unwrap().base().todo.is_empty(),
            "failed builder must not enqueue anything"
        );
    }

    // === F8 S4 — Turn executor + RESULT catch tests ===
    // C++ ref: `operate.cc:2562-2583` `Turn`, `cract.cc:870-889` RESULT catch,
    //          `cract.cc:1026-1031` `ToDoYield`, `enums.hh:390-453` RESULT codes.

    /// Helper: register a rotatable item type (server id `id`, rotates to `to`) in the
    /// test `items_db` and return the registered `ItemType`. The default
    /// `beat_driven_test_world` items_db only has bag (1987) + gold (2148); rotatable
    /// items need `rotatable()` + `rotate_to` set.
    fn register_rotatable_item(
        world: &mut crate::game_world::GameWorld,
        server_id: u16,
        rotate_to: u16,
    ) {
        use tfs_rust_content::otb::ItemType;
        let mut it = ItemType {
            server_id,
            ..Default::default()
        };
        // `FLAG_ROTATABLE` = `1 << 15` (`otb.rs:427`) — private, so set the bit directly.
        it.flags |= 1u32 << 15;
        it.rotate_to = rotate_to;
        // Rebuild the items_db Arc with the new entry added. Tests own the only ref.
        let mut items_map = world.items_db.items.clone();
        items_map.insert(server_id, it);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items: items_map,
            client_to_server: std::collections::HashMap::new(),
        });
    }

    /// Place a rotatable item on a tile and return its `ActionObjectRef`.
    fn place_rotatable_on_tile(
        world: &mut crate::game_world::GameWorld,
        pos: Position,
        server_id: u16,
        rotate_to: u16,
    ) -> ActionObjectRef {
        register_rotatable_item(world, server_id, rotate_to);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let item_id = world.items.insert(crate::item::Item::new_single(server_id));
        world
            .map
            .get_tile_mut(pos)
            .expect("tile just inserted")
            .add_item(item_id);
        ActionObjectRef {
            pos,
            stack_pos: 0,
            sprite_id: server_id,
            creature_id: None,
        }
    }

    /// `Turn` executor: rotatable item transforms to `rotate_to` on success.
    /// C++ ref: `operate.cc:2577-2583` `Change(Obj, RotateTarget, 0)`.
    #[test]
    fn player_rotate_item_transforms_rotatable_item() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj = place_rotatable_on_tile(&mut world, item_pos, 5001, 5002);

        let item_id = world
            .resolve_rotate_item_id(cid, obj)
            .expect("rotatable item resolves");
        assert_eq!(
            world.items.get(item_id).unwrap().item_type,
            5001,
            "item starts at original type"
        );

        world
            .player_rotate_item(cid, obj)
            .expect("rotatable item rotates");

        assert_eq!(
            world.items.get(item_id).unwrap().item_type,
            5002,
            "item transformed to rotate_to"
        );
    }

    /// `Turn` executor: non-rotatable item → `Err(NotPossible)` (C++ `NOTTURNABLE`).
    #[test]
    fn player_rotate_item_fails_on_non_rotatable() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        // Bag (1987) is a container, not rotatable.
        let obj = place_bag_on_tile(&mut world, item_pos);

        let result = world.player_rotate_item(cid, obj);
        assert_eq!(
            result,
            Err(crate::return_value::ReturnValue::NotPossible),
            "non-rotatable item → NOTTURNABLE → NotPossible"
        );
    }

    /// `Turn` executor: out-of-range map tile → `Err(NotPossible)` (C++ `NOTACCESSIBLE`).
    #[test]
    fn player_rotate_item_fails_when_out_of_range() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let far_pos = Position::new(110, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj = place_rotatable_on_tile(&mut world, far_pos, 5001, 5002);

        let result = world.player_rotate_item(cid, obj);
        assert_eq!(
            result,
            Err(crate::return_value::ReturnValue::NotPossible),
            "out-of-range item → NOTACCESSIBLE → NotPossible"
        );
    }

    /// `Turn` executor: absent item → `Err(NotPossible)` (C++ `DESTROYED`).
    #[test]
    fn player_rotate_item_fails_on_absent_object() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let absent = ActionObjectRef {
            pos: Position::new(200, 200, 7),
            stack_pos: 0,
            sprite_id: 0,
            creature_id: None,
        };

        let result = world.player_rotate_item(cid, absent);
        assert_eq!(
            result,
            Err(crate::return_value::ReturnValue::NotPossible),
            "absent item → DESTROYED → NotPossible"
        );
    }

    /// `Turn` executor: `rotate_to == 0` → `Err(NotPossible)` (no rotation target).
    #[test]
    fn player_rotate_item_fails_when_rotate_to_zero() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj = place_rotatable_on_tile(&mut world, item_pos, 5001, 0);

        let result = world.player_rotate_item(cid, obj);
        assert_eq!(
            result,
            Err(crate::return_value::ReturnValue::NotPossible),
            "rotate_to=0 → no rotation target → NotPossible"
        );
    }

    /// RESULT catch: `EXHAUSTED` → `ToDoWait(1000)` + `ToDoStart` + queue cleared.
    /// C++ ref: `cract.cc:872-874`.
    #[test]
    fn apply_todo_result_catch_exhausted_clears_queue_and_waits_1000() {
        let mut world = beat_driven_test_world_at(5000);
        let player_pos = Position::new(100, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        // Pre-populate the queue with a Turn so we can verify clear.
        let obj = place_rotatable_on_tile(&mut world, Position::new(101, 100, 7), 5001, 5002);
        world
            .enqueue_player_turn(cid, obj)
            .expect("rotatable resolves");
        assert!(
            !world.creatures.get(cid).unwrap().base().todo.is_empty(),
            "queue populated before catch"
        );

        world.apply_todo_result_catch(cid, crate::return_value::ReturnValue::YouAreExhausted);

        let base = world.creatures.get(cid).unwrap().base();
        // `ToDoClear` wipes the queue, then `ToDoWait(1000)` enqueues a single
        // `Wait{1000}`. The original Turn/Wait entries are gone; only the catch's
        // Wait remains (`cract.cc:872-874`).
        assert_eq!(
            base.todo.queue.len(),
            1,
            "EXHAUSTED catch → ToDoClear + ToDoWait(1000) → [Wait{{1000}}]"
        );
        assert!(
            matches!(
                base.todo.queue[0],
                CreatureAction::Wait { deadline_ms: 6000 }
            ),
            "ToDoWait(1000) at server_ms=5000 → deadline 6000"
        );
    }

    /// RESULT catch: non-exhausted error → `ToDoYield` = `ToDoWait(0)` + `ToDoStart`.
    /// C++ ref: `cract.cc:875-877`, `:1026-1031`.
    #[test]
    fn apply_todo_result_catch_non_exhausted_yields_wait_zero() {
        let mut world = beat_driven_test_world_at(5000);
        let player_pos = Position::new(100, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj = place_rotatable_on_tile(&mut world, Position::new(101, 100, 7), 5001, 5002);
        world
            .enqueue_player_turn(cid, obj)
            .expect("rotatable resolves");

        world.apply_todo_result_catch(cid, crate::return_value::ReturnValue::NotPossible);

        let base = world.creatures.get(cid).unwrap().base();
        assert_eq!(
            base.todo.queue.len(),
            1,
            "non-exhausted catch → [Wait{{0}}] (ToDoYield)"
        );
        assert!(
            matches!(
                base.todo.queue[0],
                CreatureAction::Wait { deadline_ms: 5000 }
            ),
            "ToDoWait(0) at server_ms=5000 → deadline 5000"
        );
    }

    /// RESULT catch: `ThereIsNoWay` (C++ `NOWAY`) is NOT in the 3-result snapback set.
    /// With `had_pending_go = true` (a Go was queued), the snapback fires via the
    /// `SnapbackNecessary` gate. This test verifies the queue is cleared + yielded and
    /// does not panic — the actual snapback packet requires a conn and is exercised in
    /// integration tests.
    #[test]
    fn apply_todo_result_catch_noway_with_pending_go_yields() {
        let mut world = beat_driven_test_world_at(5000);
        let player_pos = Position::new(100, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        // Enqueue a Go so `had_pending_go` is true.
        ensure_walkable_tile(
            &mut world.map,
            Position::new(102, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
        if let Some(k) = world.creatures.get_mut(cid) {
            k.base_mut().todo.queue.push_back(CreatureAction::Go);
        }

        // `ThereIsNoWay` (NOWAY) is NOT exempt — snapback fires when `had_pending_go`.
        world.apply_todo_result_catch(cid, crate::return_value::ReturnValue::ThereIsNoWay);

        let base = world.creatures.get(cid).unwrap().base();
        assert_eq!(base.todo.queue.len(), 1, "yield enqueued Wait{{0}}");
        assert!(
            matches!(
                base.todo.queue[0],
                CreatureAction::Wait { deadline_ms: 5000 }
            ),
            "ToDoWait(0) at server_ms=5000 → deadline 5000"
        );
    }

    /// RESULT catch: the 2-result exempt set (`PlayerIsNotInvited` /
    /// `ActionNotPermittedInProtectionZone`) sends an **unconditional** snapback
    /// (matching C++ `SendResult`, `sending.cc:353-355`), regardless of
    /// `had_pending_go`. Verify the queue state is correct even with no pending Go.
    #[test]
    fn apply_todo_result_catch_exempt_results_yield_without_pending_go() {
        let mut world = beat_driven_test_world_at(5000);
        let player_pos = Position::new(100, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        ensure_walkable_tile(
            &mut world.map,
            Position::new(102, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
        // No Go queued — `had_pending_go` is false. The exempt results still send
        // snapback unconditionally (C++ `SendResult`), but the queue state is yield.
        world.apply_todo_result_catch(cid, crate::return_value::ReturnValue::PlayerIsNotInvited);

        let base = world.creatures.get(cid).unwrap().base();
        assert_eq!(base.todo.queue.len(), 1, "yield enqueued Wait{{0}}");
        assert!(
            matches!(
                base.todo.queue[0],
                CreatureAction::Wait { deadline_ms: 5000 }
            ),
            "ToDoWait(0) at server_ms=5000 → deadline 5000"
        );
    }

    /// `Use` execute arm: single-object use on a bag opens the container (success).
    /// Verifies the execute dispatch reaches `player_use_item` and returns `Ok(())`.
    #[test]
    fn execute_player_use_single_object_opens_container() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj1 = place_bag_on_tile(&mut world, item_pos);

        // `execute_player_use` re-validates + dispatches to `player_use_item`.
        // No conn registered → returns `Ok(())` (no-op, no panic).
        let result = world.execute_player_use(cid, obj1, None, 0);
        assert!(result.is_ok(), "single-object use dispatches without conn");
    }

    /// 772 `ObjectAccessible` (`info.cc:266-295`): HANG on HOOKEAST is usable from the east
    /// (inside), not from the west (outside). Covers wall lamps and any other hangable.
    #[test]
    fn execute_player_use_hangable_on_hookeast_rejects_west_allows_east() {
        const WALL: u16 = 1270;
        const LAMP: u16 = 2037;
        const PAINTING: u16 = 2056;
        const FLAG_HANGABLE: u32 = 1 << 16;
        const FLAG_VERTICAL: u32 = 1 << 17;
        const FLAG_BLOCK_SOLID: u32 = 1 << 0;

        let wall_pos = Position::new(101, 100, 7);
        let west = Position::new(100, 100, 7);
        let east = Position::new(102, 100, 7);

        for hang_type in [LAMP, PAINTING] {
            let mut world = beat_driven_test_world();
            ensure_walkable_tile(&mut world.map, west, TEST_SYNTHETIC_GROUND_WP);
            ensure_walkable_tile(&mut world.map, east, TEST_SYNTHETIC_GROUND_WP);
            let obj = place_hangable_on_hook_wall(
                &mut world,
                wall_pos,
                WALL,
                hang_type,
                FLAG_VERTICAL | FLAG_BLOCK_SOLID,
                FLAG_HANGABLE,
            );
            let flags = world.map.get_tile(wall_pos).unwrap().body().flags;
            assert_ne!(
                flags & crate::tile::flags::HOOKEAST,
                0,
                "vertical wall must stamp HOOKEAST"
            );

            let west_cid = insert_test_player(&mut world, west);
            assert_eq!(
                world.execute_player_use(west_cid, obj, None, 0),
                Err(crate::return_value::ReturnValue::NotPossible),
                "hangable {hang_type} from west of HOOKEAST → NOTACCESSIBLE"
            );

            let east_cid = insert_test_player(&mut world, east);
            assert!(
                world.execute_player_use(east_cid, obj, None, 0).is_ok(),
                "hangable {hang_type} from east of HOOKEAST must use"
            );
        }
    }

    /// HOOKSOUTH hangable: north (outside) blocked, south (inside) allowed.
    #[test]
    fn execute_player_use_hangable_on_hooksouth_rejects_north_allows_south() {
        const WALL: u16 = 1271;
        const LAMP: u16 = 2039;
        const FLAG_HANGABLE: u32 = 1 << 16;
        const FLAG_HORIZONTAL: u32 = 1 << 18;
        const FLAG_BLOCK_SOLID: u32 = 1 << 0;

        let mut world = beat_driven_test_world();
        let wall_pos = Position::new(100, 101, 7);
        let north = Position::new(100, 100, 7);
        let south = Position::new(100, 102, 7);
        ensure_walkable_tile(&mut world.map, north, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, south, TEST_SYNTHETIC_GROUND_WP);
        let obj = place_hangable_on_hook_wall(
            &mut world,
            wall_pos,
            WALL,
            LAMP,
            FLAG_HORIZONTAL | FLAG_BLOCK_SOLID,
            FLAG_HANGABLE,
        );

        let north_cid = insert_test_player(&mut world, north);
        assert_eq!(
            world.execute_player_use(north_cid, obj, None, 0),
            Err(crate::return_value::ReturnValue::NotPossible),
            "hangable from north of HOOKSOUTH → NOTACCESSIBLE"
        );
        let south_cid = insert_test_player(&mut world, south);
        assert!(
            world.execute_player_use(south_cid, obj, None, 0).is_ok(),
            "hangable from south of HOOKSOUTH must use"
        );
    }

    /// Non-hangable on a hook wall is not gated by hook side (`ObjectAccessible` HANG-only).
    #[test]
    fn execute_player_use_non_hangable_on_hookeast_allows_west() {
        const WALL: u16 = 1270;
        const LEVER: u16 = 1945;
        const FLAG_VERTICAL: u32 = 1 << 17;
        const FLAG_BLOCK_SOLID: u32 = 1 << 0;
        const FLAG_USEABLE: u32 = 1 << 4;

        let mut world = beat_driven_test_world();
        let wall_pos = Position::new(101, 100, 7);
        let west = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, west, TEST_SYNTHETIC_GROUND_WP);
        let obj = place_hangable_on_hook_wall(
            &mut world,
            wall_pos,
            WALL,
            LEVER,
            FLAG_VERTICAL | FLAG_BLOCK_SOLID,
            FLAG_USEABLE,
        );
        let cid = insert_test_player(&mut world, west);
        assert!(
            world.execute_player_use(cid, obj, None, 0).is_ok(),
            "non-hangable on a hook wall remains usable from the west"
        );
    }

    /// `Move` execute arm: re-validation failure (absent object) → `Err(NotPossible)`.
    /// The `RESULT` catch is applied by the caller (`execute_creature_todo_action`);
    /// here we verify the executor returns the error.
    ///
    /// **P-B:** `validate_move_object_ref` was removed from `execute_player_move`
    /// (it rejected creatures). Re-validation now happens inside `player_move_thing`
    /// via `internal_get_thing_move`. The test registers a conn (so the executor
    /// doesn't short-circuit on "no conn") and uses a non-zero sprite (so
    /// `player_move_thing` doesn't silently reject `sprite_id == 0`).
    #[test]
    fn execute_player_move_fails_on_absent_object() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        // P-B: register a conn so `execute_player_move` reaches `player_move_thing`.
        world.register_conn_mapping(tfs_rust_common::ConnId(1), cid);
        let absent = ActionObjectRef {
            pos: Position::new(200, 200, 7),
            stack_pos: 0,
            // P-B: non-zero sprite — `player_move_thing` silently rejects sprite 0
            // (772 `Type.isMapContainer()`). Use a non-zero sprite so the absent
            // object is actually re-resolved and rejected.
            sprite_id: 100,
            creature_id: None,
        };

        let result = world.execute_player_move(cid, absent, Position::new(105, 100, 7), 1);
        assert_eq!(
            result,
            Err(crate::return_value::ReturnValue::NotPossible),
            "absent object → re-validation fails → NotPossible"
        );
    }

    // === F8 S5 — Go-prepend walk-to-reach tests ===
    // C++ ref: `cract.cc:600-760` `Use` executor — if the target isn't reachable,
    // prepend `ToDoGo(dest)` + re-enqueue `ToDoUse`/`ToDoMove` + `ToDoStart`.

    /// Helper: lay a walkable corridor from `start` to `end` (inclusive, X axis).
    fn ensure_walkable_corridor_x(
        world: &mut crate::game_world::GameWorld,
        start_x: u16,
        end_x: u16,
        y: u16,
        z: u8,
    ) {
        for x in start_x..=end_x {
            ensure_walkable_tile(
                &mut world.map,
                Position::new(x, y, z),
                TEST_SYNTHETIC_GROUND_WP,
            );
        }
    }

    /// S5/D6: `enqueue_player_use` with a not-adjacent map tile → enqueues `Go`
    /// walk-to-reach BEFORE `Wait{100}` + `Use`, matching the C++ `ToDoUse` builder
    /// (`cract.cc:1281-1283` `ObjectInRange(1)` → `ToDoGo`). The queue becomes
    /// `[Go, Wait{100}, Use]` and `walk_queue` is populated.
    #[test]
    fn s5_use_not_adjacent_prepends_go_and_re_enqueues_use() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(105, 100, 7);
        ensure_walkable_corridor_x(&mut world, 100, 105, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj1 = place_bag_on_tile(&mut world, item_pos);

        world
            .enqueue_player_use(cid, obj1, None, 0)
            .expect("bag on tile resolves");

        // D6: builder enqueues `Go` before `Wait{100}` + `Use` when not adjacent.
        let base = world.creatures.get(cid).unwrap().base();
        assert_eq!(
            base.todo.queue.len(),
            3,
            "not-adjacent Use → [Go, Wait{{100}}, Use]"
        );
        assert!(
            matches!(base.todo.queue[0], CreatureAction::Go),
            "front = Go (walk-to-reach)"
        );
        assert!(
            matches!(
                base.todo.queue[1],
                CreatureAction::Wait { deadline_ms: 100 }
            ),
            "second = Wait{{100}}"
        );
        assert!(
            matches!(base.todo.queue[2], CreatureAction::Use { .. }),
            "third = Use"
        );
        assert!(
            !base.walk_queue.is_empty(),
            "walk_queue populated for walk-to-reach"
        );
    }

    /// D6 regression: using a map-tile item from exactly 2 tiles away must enqueue
    /// `Go` walk-to-reach — the player must walk to adjacency before the use fires.
    /// This is the "sewer grate from 2 tiles away" bug: the enqueue-time
    /// `ObjectInRange(1)` check was missing, allowing the use to execute without
    /// walking. C++ ref: `cract.cc:1281-1283` `!ObjectInRange(1)` → `ToDoGo(…)`.
    #[test]
    fn d6_use_two_tiles_away_enqueues_go_walk_to_reach() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        // Item exactly 2 tiles east — Chebyshev distance 2, outside `ObjectInRange(1)`.
        let item_pos = Position::new(102, 100, 7);
        ensure_walkable_corridor_x(&mut world, 100, 102, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj1 = place_bag_on_tile(&mut world, item_pos);

        world
            .enqueue_player_use(cid, obj1, None, 0)
            .expect("bag on tile resolves");

        let base = world.creatures.get(cid).unwrap().base();
        // Must be [Go, Wait{100}, Use] — Go walks the player 1 step east to (101,100),
        // then Wait{100} fires, then Use executes from adjacency (distance 1).
        assert_eq!(
            base.todo.queue.len(),
            3,
            "2-tile-away Use → [Go, Wait{{100}}, Use]"
        );
        assert!(
            matches!(base.todo.queue[0], CreatureAction::Go),
            "front = Go (walk-to-reach)"
        );
        assert!(
            matches!(
                base.todo.queue[1],
                CreatureAction::Wait { deadline_ms: 100 }
            ),
            "second = Wait{{100}}"
        );
        assert!(
            matches!(base.todo.queue[2], CreatureAction::Use { .. }),
            "third = Use"
        );
        assert!(
            !base.walk_queue.is_empty(),
            "walk_queue populated — player will walk before using"
        );
    }

    /// S5: `Use` execute arm with an adjacent map tile → no `Go`-prepend.
    /// Dispatches to the executor directly (queue empty after execute).
    #[test]
    fn s5_use_adjacent_does_not_go_prepend() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        ensure_walkable_corridor_x(&mut world, 100, 101, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj1 = place_bag_on_tile(&mut world, item_pos);

        world
            .enqueue_player_use(cid, obj1, None, 0)
            .expect("bag on tile resolves");
        // Pop the `Wait{100}`.
        if let Some(k) = world.creatures.get_mut(cid) {
            k.base_mut().todo.queue.pop_front();
        }

        let kind = world.execute_creature_todo_action(cid);
        // Adjacent → dispatches to executor. No conn → Ok(()). Kind = Wait.
        assert!(
            matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Wait)),
            "adjacent Use → Wait (no Go-prepend)"
        );
        // The test bag type is not an openable container here, so `Use` ends in the
        // `NOTUSABLE` catch (`ToDoYield` = one `Wait{0}`); no `Go` and no `Use` remain.
        let base = world.creatures.get(cid).unwrap().base();
        assert!(
            base.todo
                .queue
                .iter()
                .all(|a| matches!(a, CreatureAction::Wait { .. })),
            "adjacent Use executed without a Go-prepend"
        );
        assert!(base.walk_queue.is_empty(), "no walk_queue for adjacent Use");
    }

    /// S5: `Use` execute arm with an inventory source → no `Go`-prepend.
    /// Inventory/container sources are always "adjacent" (no walk needed).
    #[test]
    fn s5_use_inventory_source_does_not_go_prepend() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, player_pos, TEST_SYNTHETIC_GROUND_WP);
        let cid = insert_test_player(&mut world, player_pos);
        // Inventory slot encoding: pos.x = 0xFFFF, pos.y = 0x40 | slot.
        let inv_obj = ActionObjectRef {
            pos: Position::new(0xFFFF, 0x40 | 1, 7),
            stack_pos: 0,
            sprite_id: 0,
            creature_id: None,
        };

        // Enqueue — validate_action_object_ref may fail for an empty inventory slot,
        // so we push the Use directly (bypassing the builder's validation) to test
        // the execute arm's adjacency logic only.
        if let Some(k) = world.creatures.get_mut(cid) {
            k.base_mut().todo.queue.push_back(CreatureAction::Use {
                obj1: inv_obj,
                obj2: None,
                open_index: 0,
                bound: None,
            });
        }

        let kind = world.execute_creature_todo_action(cid);
        // Inventory source → no Go-prepend → dispatches to executor.
        // No conn + no item at that slot → executor returns Err(NotPossible) → RESULT catch.
        // The catch enqueues Wait{0} (ToDoYield). Kind = Wait.
        assert!(
            matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Wait)),
            "inventory Use → Wait (no Go-prepend)"
        );
        let base = world.creatures.get(cid).unwrap().base();
        assert!(
            !base
                .todo
                .queue
                .iter()
                .any(|a| matches!(a, CreatureAction::Go)),
            "no Go enqueued for inventory source"
        );
        assert!(
            base.walk_queue.is_empty(),
            "no walk_queue for inventory source"
        );
    }

    /// S5/D6: `enqueue_player_move` with a not-adjacent map tile → enqueues `Go`
    /// walk-to-reach BEFORE `Wait{100}` + `Move`, matching the C++ `ToDoMove` builder
    /// (`cract.cc:1138-1140` `ObjectInRange(1)` → `ToDoGo`). The queue becomes
    /// `[Go, Wait{100}, Move]` and `walk_queue` is populated.
    #[test]
    fn s5_move_not_adjacent_prepends_go_and_re_enqueues_move() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(105, 100, 7);
        let dest = Position::new(110, 100, 7);
        ensure_walkable_corridor_x(&mut world, 100, 110, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj = place_gold_on_tile(&mut world, item_pos);

        world
            .enqueue_player_move(cid, obj, dest, 1)
            .expect("gold on tile resolves");

        // D6: builder enqueues `Go` before `Wait{100}` + `Move` when not adjacent.
        let base = world.creatures.get(cid).unwrap().base();
        assert_eq!(
            base.todo.queue.len(),
            3,
            "not-adjacent Move → [Go, Wait{{100}}, Move]"
        );
        assert!(
            matches!(base.todo.queue[0], CreatureAction::Go),
            "front = Go (walk-to-reach)"
        );
        assert!(
            matches!(
                base.todo.queue[1],
                CreatureAction::Wait { deadline_ms: 100 }
            ),
            "second = Wait{{100}}"
        );
        assert!(
            matches!(base.todo.queue[2], CreatureAction::Move { .. }),
            "third = Move"
        );
        assert!(
            !base.walk_queue.is_empty(),
            "walk_queue populated for walk-to-reach"
        );
    }

    /// S5/D6: `enqueue_player_use` with no path to target → `Err(ThereIsNoWay)`.
    /// The C++ `ToDoUse` builder calls `ToDoGo(…)` which throws `NOWAY` when no path
    /// exists (`cract.cc:1096-1104`); the `CUseObject` catch sends `SendResult` +
    /// `ToDoClear` (`receiving.cc:423-427`). In Rust, the builder propagates the error
    /// and the caller (`game_loop.rs`) sends the cancel message.
    #[test]
    fn s5_use_no_path_to_target_applies_result_catch() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        // Item on an isolated tile — no walkable path from player.
        let item_pos = Position::new(105, 100, 7);
        ensure_walkable_tile(&mut world.map, player_pos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, item_pos, TEST_SYNTHETIC_GROUND_WP);
        // No corridor between (100,100) and (105,100) — tiles 101-104 are missing.
        let cid = insert_test_player(&mut world, player_pos);
        let obj1 = place_bag_on_tile(&mut world, item_pos);

        let result = world.enqueue_player_use(cid, obj1, None, 0);
        assert_eq!(
            result,
            Err(crate::return_value::ReturnValue::ThereIsNoWay),
            "no path → ThereIsNoWay (C++ NOWAY)"
        );
        assert!(
            world.creatures.get(cid).unwrap().base().todo.is_empty(),
            "failed builder must not enqueue anything"
        );
    }

    /// S5: `setup_player_walk_to_target` sets up the walk queue without clearing ToDo.
    /// Verifies the helper populates `walk_queue`/`walk_destinations` and does NOT
    /// touch the ToDo action queue (unlike `player_auto_walk_path` which clears).
    #[test]
    fn s5_setup_player_walk_to_target_populates_walk_queue_without_clearing_todo() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let target = Position::new(103, 100, 7);
        ensure_walkable_corridor_x(&mut world, 100, 103, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);

        // Pre-populate the ToDo queue to verify it's NOT cleared.
        if let Some(k) = world.creatures.get_mut(cid) {
            k.base_mut()
                .todo
                .queue
                .push_back(CreatureAction::Wait { deadline_ms: 500 });
        }

        let now = std::time::Instant::now();
        let result = world.setup_player_walk_to_target(cid, target, now);
        assert!(result.is_ok(), "path to target exists");

        let base = world.creatures.get(cid).unwrap().base();
        assert!(!base.walk_queue.is_empty(), "walk_queue populated");
        assert!(
            !base.walk_destinations.is_empty(),
            "walk_destinations populated"
        );
        assert_eq!(
            base.todo.queue.len(),
            1,
            "ToDo queue unchanged (Wait{{500}} still there)"
        );
        assert!(
            matches!(
                base.todo.queue[0],
                CreatureAction::Wait { deadline_ms: 500 }
            ),
            "ToDo queue not cleared by setup_player_walk_to_target"
        );
    }

    /// Regression: `get_creature_path_to` returns forward execution order (first step
    /// first), but `walk_queue` uses `push_back` + `pop_back` (LIFO). The helper must
    /// reverse the path so `pop_back` yields the first step — not the last. Without the
    /// fix, the player walks the path backwards and clashes into obstacles.
    /// C++ ref: `cract.cc:1050-1107` `ToDoGo` → `TShortway::Calculate` enqueues `TDGo`
    /// entries in execution order (origin → destination); `Go` executor processes them
    /// one at a time (`cract.cc:379-445`).
    #[test]
    fn s5_setup_player_walk_to_target_walk_queue_pop_order_matches_execution() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        // Target 3 tiles east — path should be [East, East, East] (forward order).
        let target = Position::new(103, 100, 7);
        ensure_walkable_corridor_x(&mut world, 100, 103, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);

        let now = std::time::Instant::now();
        let result = world.setup_player_walk_to_target(cid, target, now);
        assert!(result.is_ok(), "path to target exists");

        let base = world.creatures.get(cid).unwrap().base();
        // pop_back yields the first step — East toward (101,100,7).
        let first_step = base.walk_queue.iter().rev().next().copied();
        assert_eq!(
            first_step,
            Some(tfs_rust_common::enums::Direction::East),
            "pop_back must yield the first step (East), not the last — \
             forward-order path must be reversed before push_back"
        );
        // walk_destinations pop_back must give the first destination (101,100,7).
        let first_dest = base.walk_destinations.iter().rev().next().copied();
        assert_eq!(
            first_dest,
            Some(Position::new(101, 100, 7)),
            "walk_destinations pop_back must match the first step's destination"
        );
    }

    /// S5/D6: `enqueue_player_turn` with a not-adjacent map tile → enqueues `Go`
    /// walk-to-reach BEFORE `Wait{100}` + `Turn`, matching the C++ `ToDoTurn` builder
    /// (`cract.cc:1340-1341` `ObjectInRange(1)` → `ToDoGo`). The queue becomes
    /// `[Go, Wait{100}, Turn]` and `walk_queue` is populated.
    #[test]
    fn s5_turn_not_adjacent_prepends_go_and_re_enqueues_turn() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(105, 100, 7);
        ensure_walkable_corridor_x(&mut world, 100, 105, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj = place_rotatable_on_tile(&mut world, item_pos, 5001, 5002);

        world
            .enqueue_player_turn(cid, obj)
            .expect("rotatable on tile resolves");

        // D6: builder enqueues `Go` before `Wait{100}` + `Turn` when not adjacent.
        let base = world.creatures.get(cid).unwrap().base();
        assert_eq!(
            base.todo.queue.len(),
            3,
            "not-adjacent Turn → [Go, Wait{{100}}, Turn]"
        );
        assert!(
            matches!(base.todo.queue[0], CreatureAction::Go),
            "front = Go (walk-to-reach)"
        );
        assert!(
            matches!(
                base.todo.queue[1],
                CreatureAction::Wait { deadline_ms: 100 }
            ),
            "second = Wait{{100}}"
        );
        assert!(
            matches!(base.todo.queue[2], CreatureAction::Turn { .. }),
            "third = Turn"
        );
        assert!(
            !base.walk_queue.is_empty(),
            "walk_queue populated for walk-to-reach"
        );
    }

    /// S5/D3: `Turn` execute arm with an adjacent map tile → no `Go`-prepend.
    /// Dispatches to `player_rotate_item` directly; the rotatable item transforms
    /// to `rotate_to` (mirrors `s5_use_adjacent_does_not_go_prepend`).
    #[test]
    fn s5_turn_adjacent_does_not_go_prepend() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        ensure_walkable_corridor_x(&mut world, 100, 101, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj = place_rotatable_on_tile(&mut world, item_pos, 5001, 5002);

        let item_id = world
            .resolve_rotate_item_id(cid, obj)
            .expect("rotatable item resolves");

        world
            .enqueue_player_turn(cid, obj)
            .expect("rotatable on tile resolves");
        // Drain the `Wait{100}`.
        if let Some(k) = world.creatures.get_mut(cid) {
            k.base_mut().todo.queue.pop_front();
        }

        let kind = world.execute_creature_todo_action(cid);
        // Adjacent → dispatches to `player_rotate_item` → Ok. Kind = Wait.
        assert!(
            matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Wait)),
            "adjacent Turn → Wait (no Go-prepend)"
        );
        let base = world.creatures.get(cid).unwrap().base();
        assert!(
            base.todo.queue.is_empty(),
            "queue drained after adjacent Turn execute"
        );
        assert!(
            base.walk_queue.is_empty(),
            "no walk_queue for adjacent Turn"
        );
        // Verify the rotate actually fired (item transformed to `rotate_to`).
        assert_eq!(
            world.items.get(item_id).unwrap().item_type,
            5002,
            "adjacent Turn rotated the item"
        );
    }

    /// S5/D6: `enqueue_player_turn` with no path to target → `Err(ThereIsNoWay)`.
    /// Same as `s5_use_no_path_to_target_applies_result_catch` — the C++ `ToDoTurn`
    /// builder calls `ToDoGo(…)` which throws `NOWAY` (`cract.cc:1096-1104`).
    #[test]
    fn s5_turn_no_path_to_target_applies_result_catch() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        // Rotatable on an isolated tile — no walkable path from player.
        let item_pos = Position::new(105, 100, 7);
        ensure_walkable_tile(&mut world.map, player_pos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, item_pos, TEST_SYNTHETIC_GROUND_WP);
        // No corridor between (100,100) and (105,100) — tiles 101-104 are missing.
        let cid = insert_test_player(&mut world, player_pos);
        let obj = place_rotatable_on_tile(&mut world, item_pos, 5001, 5002);

        let result = world.enqueue_player_turn(cid, obj);
        assert_eq!(
            result,
            Err(crate::return_value::ReturnValue::ThereIsNoWay),
            "no path → ThereIsNoWay (C++ NOWAY)"
        );
        assert!(
            world.creatures.get(cid).unwrap().base().todo.is_empty(),
            "failed builder must not enqueue anything"
        );
    }

    // === F8 D2/D6 — z-floor gate tests ===
    // C++ ref: `cract.cc:1131-1135/1272-1276/1332-1336` `UPSTAIRS`/`DOWNSTAIRS`;
    //          `info.cc:233-257` `ObjectInRange` `posz == ObjZ` precondition.

    /// D2/D6 — `enqueue_player_use` rejects a map-tile source below the player
    /// (player z=6, item z=7 → player above object → `FirstGoDownStairs`).
    /// C++ ref: `cract.cc:1276-1278` `if(this->posz < ObjZ) throw DOWNSTAIRS`.
    #[test]
    fn enqueue_player_use_rejects_cross_floor_below_with_downstairs() {
        let mut world = beat_driven_test_world();
        // player z=6 < item z=7 → player above object → DOWNSTAIRS.
        let player_pos = Position::new(100, 100, 6);
        let item_pos = Position::new(101, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj1 = place_bag_on_tile(&mut world, item_pos);

        let result = world.enqueue_player_use(cid, obj1, None, 0);
        assert_eq!(
            result,
            Err(crate::return_value::ReturnValue::FirstGoDownStairs),
            "player above object (z=6 < z=7) → DOWNSTAIRS"
        );
        assert!(
            world.creatures.get(cid).unwrap().base().todo.is_empty(),
            "z-floor reject must not enqueue anything"
        );
    }

    /// D2/D6 — `enqueue_player_use` rejects a map-tile source above the player
    /// (player z=7, item z=6 → player deeper than object → `FirstGoUpStairs`).
    /// C++ ref: `cract.cc:1272-1276` `if(this->posz > ObjZ) throw UPSTAIRS`.
    #[test]
    fn enqueue_player_use_rejects_cross_floor_above_with_upstairs() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 6);
        let cid = insert_test_player(&mut world, player_pos);
        let obj1 = place_bag_on_tile(&mut world, item_pos);

        let result = world.enqueue_player_use(cid, obj1, None, 0);
        assert_eq!(
            result,
            Err(crate::return_value::ReturnValue::FirstGoUpStairs),
            "player deeper than object (z=7 > z=6) → UPSTAIRS"
        );
        assert!(
            world.creatures.get(cid).unwrap().base().todo.is_empty(),
            "z-floor reject must not enqueue anything"
        );
    }

    /// D2/D6 — `enqueue_player_use` accepts a same-z map-tile source (the
    /// existing happy path; this guards against the z-gate over-firing).
    #[test]
    fn enqueue_player_use_accepts_same_floor_map_tile() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj1 = place_bag_on_tile(&mut world, item_pos);

        world
            .enqueue_player_use(cid, obj1, None, 0)
            .expect("same-z map tile passes the z-floor gate");
        assert_eq!(
            world.creatures.get(cid).unwrap().base().todo.queue.len(),
            2,
            "same-z → [Wait{{100}}, Use]"
        );
    }

    /// D2/D6 — `enqueue_player_move` rejects a cross-floor map-tile source.
    /// C++ ref: `cract.cc:1131-1135`.
    #[test]
    fn enqueue_player_move_rejects_cross_floor_with_upstairs() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 6);
        let dest = Position::new(105, 100, 6);
        let cid = insert_test_player(&mut world, player_pos);
        let obj = place_gold_on_tile(&mut world, item_pos);

        // player z=7 > item z=6 → UPSTAIRS.
        let result = world.enqueue_player_move(cid, obj, dest, 1);
        assert_eq!(
            result,
            Err(crate::return_value::ReturnValue::FirstGoUpStairs),
            "Move cross-floor source → UPSTAIRS"
        );
        assert!(
            world.creatures.get(cid).unwrap().base().todo.is_empty(),
            "z-floor reject must not enqueue anything"
        );
    }

    /// D2/D6 — `enqueue_player_move` rejects a cross-floor source below the player.
    #[test]
    fn enqueue_player_move_rejects_cross_floor_with_downstairs() {
        let mut world = beat_driven_test_world();
        // player z=6, item z=7 → player above object → DOWNSTAIRS.
        let player_pos = Position::new(100, 100, 6);
        let item_pos = Position::new(101, 100, 7);
        let dest = Position::new(105, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj = place_gold_on_tile(&mut world, item_pos);

        let result = world.enqueue_player_move(cid, obj, dest, 1);
        assert_eq!(
            result,
            Err(crate::return_value::ReturnValue::FirstGoDownStairs),
            "Move cross-floor source → DOWNSTAIRS"
        );
        assert!(
            world.creatures.get(cid).unwrap().base().todo.is_empty(),
            "z-floor reject must not enqueue anything"
        );
    }

    /// D2/D6 — `enqueue_player_turn` rejects a cross-floor map-tile source.
    /// C++ ref: `cract.cc:1334-1338`.
    #[test]
    fn enqueue_player_turn_rejects_cross_floor_with_upstairs() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let item_pos = Position::new(101, 100, 6);
        let cid = insert_test_player(&mut world, player_pos);
        let obj = place_rotatable_on_tile(&mut world, item_pos, 5001, 5002);

        let result = world.enqueue_player_turn(cid, obj);
        assert_eq!(
            result,
            Err(crate::return_value::ReturnValue::FirstGoUpStairs),
            "Turn cross-floor source → UPSTAIRS"
        );
        assert!(
            world.creatures.get(cid).unwrap().base().todo.is_empty(),
            "z-floor reject must not enqueue anything"
        );
    }

    /// D2/D6 — `enqueue_player_turn` rejects a cross-floor source below the player.
    #[test]
    fn enqueue_player_turn_rejects_cross_floor_with_downstairs() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 6);
        let item_pos = Position::new(101, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj = place_rotatable_on_tile(&mut world, item_pos, 5001, 5002);

        let result = world.enqueue_player_turn(cid, obj);
        assert_eq!(
            result,
            Err(crate::return_value::ReturnValue::FirstGoDownStairs),
            "Turn cross-floor source → DOWNSTAIRS"
        );
        assert!(
            world.creatures.get(cid).unwrap().base().todo.is_empty(),
            "z-floor reject must not enqueue anything"
        );
    }

    /// D2/D6 — inventory/container sources (`pos.x == 0xFFFF`) skip the z-gate.
    /// The z-floor only applies to map-tile sources (`cract.cc:1131` `if(ObjX != 0xFFFF)`).
    #[test]
    fn validate_action_object_z_floor_skips_inventory_source() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        // Inventory slot encoding: pos.x = 0xFFFF — z is irrelevant.
        let inv_obj = ActionObjectRef {
            pos: Position::new(0xFFFF, 0x40 | 1, 99),
            stack_pos: 0,
            sprite_id: 0,
            creature_id: None,
        };

        let result = world.validate_action_object_z_floor(cid, inv_obj);
        assert!(
            result.is_ok(),
            "inventory source skips z-floor gate regardless of z"
        );
    }

    // === Empty-ground UseItemEx targets (rune floor aim) ===
    // Ground has no SlotMap ItemId — validate_use_ex_target_ref must accept the
    // tile by position so player_cast_rune can miss-poff (SD) or AoE (GFB).

    /// Inventory slot `CONST_SLOT_AMMO` (10) + empty map tile as use-with target.
    fn inventory_rune_and_empty_ground(
        world: &mut crate::game_world::GameWorld,
        rune_type: u16,
        need_target: bool,
    ) -> (
        tfs_rust_common::ConnId,
        CreatureId,
        ActionObjectRef,
        ActionObjectRef,
    ) {
        use tfs_rust_common::ConnId;
        use tfs_rust_content::spells::RuneSpellDef;

        let player_pos = Position::new(100, 100, 7);
        let ground_pos = Position::new(105, 100, 7);
        let cid = insert_test_player(world, player_pos);
        let conn = ConnId(1);
        world.register_conn_mapping(conn, cid);
        ensure_walkable_tile(&mut world.map, ground_pos, TEST_SYNTHETIC_GROUND_WP);

        let rune_id = world.items.insert(crate::item::Item::new_single(rune_type));
        if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(cid) {
            // CONST_SLOT_AMMO = 10 → array index 9
            p.equipment_slots[9] = Some(rune_id);
        }

        std::sync::Arc::make_mut(&mut world.spells)
            .runes_by_id
            .insert(
                rune_type,
                RuneSpellDef {
                    name: if need_target {
                        "Sudden Death".into()
                    } else {
                        "Great Fireball".into()
                    },
                    rune_id: rune_type,
                    charges: 1,
                    need_target,
                    allow_far_use: true,
                    check_floor: true,
                    is_aggressive: true,
                    ..Default::default()
                },
            );

        let obj1 = ActionObjectRef {
            pos: Position::new(0xFFFF, 10, 0), // inventory ammo slot
            stack_pos: 0,
            sprite_id: rune_type,
            creature_id: None,
        };
        // Client empty-ground aim: stackpos 0 + ground sprite — no ItemId on tile.
        let obj2 = ActionObjectRef {
            pos: ground_pos,
            stack_pos: 0,
            // 7.72 `GetObject` matches the client type: the ground's own.
            sprite_id: TEST_SYNTHETIC_GROUND_WP,
            creature_id: None,
        };
        (conn, cid, obj1, obj2)
    }

    #[test]
    fn validate_use_ex_target_ref_accepts_empty_ground_tile() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let ground_pos = Position::new(105, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        ensure_walkable_tile(&mut world.map, ground_pos, TEST_SYNTHETIC_GROUND_WP);

        let obj = ActionObjectRef {
            pos: ground_pos,
            stack_pos: 0,
            sprite_id: TEST_SYNTHETIC_GROUND_WP,
            creature_id: None,
        };
        world
            .validate_use_ex_target_ref(cid, obj)
            .expect("empty ground map tile must be a valid UseItemEx target");
        // No creature there: type 99 is `NOTACCESSIBLE` (`cract.cc:1326`).
        let creature_aim = ActionObjectRef {
            sprite_id: 99,
            ..obj
        };
        assert_eq!(
            world.validate_use_ex_target_ref(cid, creature_aim),
            Err(crate::return_value::ReturnValue::NotPossible)
        );
    }

    #[test]
    fn validate_use_ex_target_ref_rejects_void_map_tile() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let void = ActionObjectRef {
            pos: Position::new(200, 200, 7),
            stack_pos: 0,
            sprite_id: 0,
            creature_id: None,
        };
        assert_eq!(
            world.validate_use_ex_target_ref(cid, void),
            Err(crate::return_value::ReturnValue::NotPossible)
        );
    }

    /// needTarget rune on empty ground → enqueue OK, cast miss → POFF + cancel.
    #[test]
    fn need_target_rune_on_empty_ground_poffs_as_miss() {
        let mut world = beat_driven_test_world();
        let (conn, cid, obj1, obj2) = inventory_rune_and_empty_ground(&mut world, 2268, true);

        world
            .enqueue_player_use(cid, obj1, Some(obj2), 0)
            .expect("empty-ground UseItemEx must enqueue (not NotPossible at validate)");

        // Skip Wait{100} — execute Use directly.
        let use_action = world
            .creatures
            .get_mut(cid)
            .unwrap()
            .base_mut()
            .todo
            .queue
            .pop_back()
            .expect("Use action");
        let CreatureAction::Use {
            obj1,
            obj2,
            open_index,
            ..
        } = use_action
        else {
            panic!("expected Use, got {use_action:?}");
        };
        world.pending_outgoing.clear();
        let result = world.execute_player_use(cid, obj1, obj2, open_index);
        // `UseMagicItem` catches `NOCREATURE` itself (`magic.cc:4329-4337`): the use
        // returns normally after the POFF and the result text.
        assert_eq!(result, Ok(()), "SD miss is answered inside the rune use");

        let pkts = world
            .pending_outgoing
            .get(&conn)
            .expect("caster must receive POFF packet");
        assert!(
            pkts.iter()
                .any(|p| p.len() >= 7 && p[0] == 0x83 && p[p.len() - 1] == 3),
            "needTarget miss must broadcast CONST_ME_POFF (3) on caster"
        );
    }

    /// Floor AoE rune (GFB) on empty ground reaches cast (not blocked at validate).
    /// Without a Lua `onCastSpell`, fire returns false → NotPossible + POFF — still
    /// proves we passed the empty-ground gate and skipped the needTarget miss arm.
    #[test]
    fn floor_aoe_rune_on_empty_ground_reaches_cast() {
        let mut world = beat_driven_test_world();
        let (conn, cid, obj1, obj2) = inventory_rune_and_empty_ground(&mut world, 2304, false);

        world
            .enqueue_player_use(cid, obj1, Some(obj2), 0)
            .expect("GFB empty-ground aim must enqueue");

        let use_action = world
            .creatures
            .get_mut(cid)
            .unwrap()
            .base_mut()
            .todo
            .queue
            .pop_back()
            .expect("Use action");
        let CreatureAction::Use {
            obj1,
            obj2,
            open_index,
            ..
        } = use_action
        else {
            panic!("expected Use, got {use_action:?}");
        };
        world.pending_outgoing.clear();
        let result = world.execute_player_use(cid, obj1, obj2, open_index);
        assert_ne!(
            result,
            Err(crate::return_value::ReturnValue::CanOnlyUseThisRuneOnCreatures),
            "need_target=false must not take the SD miss arm"
        );
        assert_eq!(
            result,
            Err(crate::return_value::ReturnValue::NotPossible),
            "no Lua callback → cast fails after validation (proves cast was reached)"
        );
        let pkts = world
            .pending_outgoing
            .get(&conn)
            .expect("failed cast still emits POFF from player_cast_rune");
        assert!(
            pkts.iter()
                .any(|p| p.len() >= 7 && p[0] == 0x83 && p[p.len() - 1] == 3),
            "cast path must have run (POFF on Lua miss)"
        );
    }

    fn pop_and_execute_use(
        world: &mut crate::game_world::GameWorld,
        cid: CreatureId,
    ) -> Result<(), crate::return_value::ReturnValue> {
        let use_action = world
            .creatures
            .get_mut(cid)
            .unwrap()
            .base_mut()
            .todo
            .queue
            .pop_back()
            .expect("Use action");
        let CreatureAction::Use {
            obj1,
            obj2,
            open_index,
            ..
        } = use_action
        else {
            panic!("expected Use, got {use_action:?}");
        };
        world.execute_player_use(cid, obj1, obj2, open_index)
    }

    fn ammo_rune_count(world: &crate::game_world::GameWorld, cid: CreatureId) -> u16 {
        let Some(CreatureKind::Player(p)) = world.creatures.get(cid) else {
            panic!("player");
        };
        let item_id = p.equipment_slots[9].expect("ammo rune");
        world.items.get(item_id).expect("rune item").count
    }

    #[test]
    fn rune_cast_blocks_when_magic_level_too_low() {
        let mut world = beat_driven_test_world();
        let (_conn, cid, obj1, obj2) = inventory_rune_and_empty_ground(&mut world, 2304, false);
        std::sync::Arc::make_mut(&mut world.spells)
            .runes_by_id
            .get_mut(&2304)
            .unwrap()
            .rune_magic_level = 15;
        world
            .enqueue_player_use(cid, obj1, Some(obj2), 0)
            .expect("enqueue");
        assert_eq!(
            pop_and_execute_use(&mut world, cid),
            Err(crate::return_value::ReturnValue::NotRequiredLevelToUseRune)
        );
        assert_eq!(ammo_rune_count(&world, cid), 1, "ML fail must not consume");
    }

    #[test]
    fn rune_cast_blocks_when_earliest_spell_time_pending() {
        let mut world = beat_driven_test_world();
        world.server_ms = 1_000;
        let (_conn, cid, obj1, obj2) = inventory_rune_and_empty_ground(&mut world, 2304, false);
        if let Some(k) = world.creatures.get_mut(cid) {
            k.base_mut().earliest_spell_server_ms = 5_000;
        }
        world
            .enqueue_player_use(cid, obj1, Some(obj2), 0)
            .expect("enqueue");
        assert_eq!(
            pop_and_execute_use(&mut world, cid),
            Err(crate::return_value::ReturnValue::YouAreExhausted)
        );
        assert_eq!(ammo_rune_count(&world, cid), 1, "exhaust must not consume");
    }

    #[test]
    fn aggressive_rune_in_pz_does_not_consume() {
        use tfs_rust_common::enums::ZoneType;

        let mut world = beat_driven_test_world();
        let (_conn, cid, obj1, obj2) = inventory_rune_and_empty_ground(&mut world, 2304, false);
        let pos = world.creatures.get(cid).unwrap().position();
        if let Some(tile) = world.map.get_tile_mut(pos) {
            tile.body_mut().zone = ZoneType::Protection;
        }
        world
            .enqueue_player_use(cid, obj1, Some(obj2), 0)
            .expect("enqueue");
        assert_eq!(
            pop_and_execute_use(&mut world, cid),
            Err(crate::return_value::ReturnValue::ActionNotPermittedInProtectionZone)
        );
        assert_eq!(ammo_rune_count(&world, cid), 1, "PZ fail must not consume");
    }

    // === Single-object Use on bare ground (no SlotMap ItemId) ===
    // 772 `GetObject` matches bank by TypeID (`info.cc:412-419`). Wrong TypeID →
    // NOTACCESSIBLE (no walk). Non-usable ground after walk → NOTUSABLE
    // ("You cannot use this object."), not "Sorry, not possible."

    fn bare_ground_use_ref(pos: Position) -> ActionObjectRef {
        ActionObjectRef {
            pos,
            stack_pos: 0,
            sprite_id: TEST_SYNTHETIC_GROUND_WP, // server id; client_id often 0 in tests
            creature_id: None,
        }
    }

    #[test]
    fn enqueue_player_use_bare_ground_walks_when_not_adjacent() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let ground_pos = Position::new(105, 100, 7);
        ensure_walkable_corridor_x(&mut world, 100, 105, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj1 = bare_ground_use_ref(ground_pos);

        world
            .enqueue_player_use(cid, obj1, None, 0)
            .expect("bare ground must validate for UseItem");

        let base = world.creatures.get(cid).unwrap().base();
        assert_eq!(
            base.todo.queue.len(),
            3,
            "not-adjacent bare-ground Use → [Go, Wait{{100}}, Use]"
        );
        assert!(matches!(base.todo.queue[0], CreatureAction::Go));
        assert!(matches!(
            base.todo.queue[1],
            CreatureAction::Wait { deadline_ms: 100 }
        ));
        assert!(matches!(base.todo.queue[2], CreatureAction::Use { .. }));
        assert!(!base.walk_queue.is_empty());
    }

    #[test]
    fn enqueue_player_use_bare_ground_rejects_wrong_typeid() {
        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let ground_pos = Position::new(105, 100, 7);
        ensure_walkable_corridor_x(&mut world, 100, 105, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        let obj1 = ActionObjectRef {
            pos: ground_pos,
            stack_pos: 0,
            sprite_id: 9999, // not ground TypeID — 772 GetObject → NONE,
            creature_id: None,
        };

        assert_eq!(
            world.enqueue_player_use(cid, obj1, None, 0),
            Err(crate::return_value::ReturnValue::NotPossible),
            "wrong TypeID → NotPossible (NOTACCESSIBLE); must not walk"
        );
        let base = world.creatures.get(cid).unwrap().base();
        assert!(base.todo.queue.is_empty(), "no ToDo on failed GetObject");
        assert!(base.walk_queue.is_empty(), "no walk on wrong TypeID");
    }

    #[test]
    fn execute_player_use_plain_ground_cannot_use_this_object() {
        use tfs_rust_common::ConnId;

        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let ground_pos = Position::new(101, 100, 7);
        ensure_walkable_corridor_x(&mut world, 100, 101, 100, 7);
        let cid = insert_test_player(&mut world, player_pos);
        world.register_conn_mapping(ConnId(1), cid);
        let obj1 = bare_ground_use_ref(ground_pos);

        world
            .enqueue_player_use(cid, obj1, None, 0)
            .expect("adjacent bare ground enqueues");
        // Drain Wait{100}; Use is next.
        if let Some(k) = world.creatures.get_mut(cid) {
            k.base_mut().todo.queue.pop_front();
        }
        let use_action = world
            .creatures
            .get_mut(cid)
            .unwrap()
            .base_mut()
            .todo
            .queue
            .pop_front();
        let Some(CreatureAction::Use {
            obj1,
            obj2,
            open_index,
            ..
        }) = use_action
        else {
            panic!("expected Use, got {use_action:?}");
        };
        assert_eq!(
            world.execute_player_use(cid, obj1, obj2, open_index),
            Err(crate::return_value::ReturnValue::CannotUseThisObject),
            "plain ground → NOTUSABLE / You cannot use this object."
        );
    }

    #[test]
    fn execute_player_use_teleport_ground_moves_player_down() {
        use tfs_rust_common::ConnId;

        let mut world = beat_driven_test_world();
        let player_pos = Position::new(100, 100, 7);
        let grate_pos = Position::new(101, 100, 7);
        let dest = Position::new(101, 100, 8);
        // Type 430 = sewer grate / down-floor use (`teleport.lua` / floor_change_use).
        ensure_walkable_tile(&mut world.map, player_pos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, grate_pos, 430);
        ensure_walkable_tile(&mut world.map, dest, TEST_SYNTHETIC_GROUND_WP);
        let cid = insert_test_player(&mut world, player_pos);
        world.register_conn_mapping(ConnId(1), cid);

        let obj1 = ActionObjectRef {
            pos: grate_pos,
            stack_pos: 0,
            sprite_id: 430,
            creature_id: None,
        };
        world
            .enqueue_player_use(cid, obj1, None, 0)
            .expect("teleport ground validates");
        if let Some(k) = world.creatures.get_mut(cid) {
            k.base_mut().todo.queue.pop_front(); // Wait
        }
        let use_action = world
            .creatures
            .get_mut(cid)
            .unwrap()
            .base_mut()
            .todo
            .queue
            .pop_front();
        let Some(CreatureAction::Use {
            obj1,
            obj2,
            open_index,
            ..
        }) = use_action
        else {
            panic!("expected Use, got {use_action:?}");
        };
        world
            .execute_player_use(cid, obj1, obj2, open_index)
            .expect("grate ground use teleports");
        assert_eq!(
            world.creatures.get(cid).unwrap().position(),
            dest,
            "type 430 ground Use → same (x,y) one floor down"
        );
    }

    /// G9 — fist (GetDistance==1) does not prepend Wait(100).
    #[test]
    fn ranged_attack_builder_skips_wait_for_fist() {
        let mut world = beat_driven_test_world();
        let cid = insert_test_player(&mut world, Position::new(100, 100, 7));
        assert_eq!(world.player_weapon_distance(cid), 1);
        assert!(world.enqueue_creature_attack(cid));
        let todo = &world.creatures.get(cid).unwrap().base().todo;
        assert_eq!(todo.queue.len(), 1);
        assert!(matches!(todo.queue[0], CreatureAction::Attack));
    }
}
