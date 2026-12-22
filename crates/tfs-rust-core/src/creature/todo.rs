//! Per-creature ToDo action queue for 772 idle-driven AI.
//!
//! - 772 `TCreature::Execute` / `ToDoList` — `cract.cc:728`.
//! - `ToDoWait` — `cract.cc:1008`; idle pacing — `crnonpl.cc:2693–2807,2852`.
//! - Global wakeup heap: [`ToDoQueue`](crate::todo_queue::ToDoQueue) + `next_wakeup`.
//!
//! # Clock seam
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
//! **Other clock (not built):** a continuous `Instant` → `server_ms` mapping, same heap, no
//! Beat quantization. The API contract (`schedule_at` / `now_beat`) does not change.

use std::collections::VecDeque;
use std::time::Instant;

use slotmap::Key;

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::monster::ai::{chebyshev, monster_idle_chase_step_budget};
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
/// `RUST_LOG=tfs_rust_core::creature::todo=debug,tfs_rust_core::idle_stimulus=debug`.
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
        .map_or_else(|| "-".into(), |id| format!("{id:?}"));
    tracing::debug!(
        event,
        creature = name,
        ?cid,
        server_ms = world.clock.server_ms,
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
        /// The player an NPC answers. With the NPC channel (8.2,
        /// `ProtocolCaps::npc_channel`) the line goes to that player only as
        /// `TALK_FROM_NPC`; without it the NPC says it in the viewport as before.
        npc_partner: Option<CreatureId>,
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
            npc_partner: None,
        }
    }

    /// An NPC dialogue answer to `player` (`TBehaviourDatabase::react` replies).
    pub(crate) fn npc_reply(text: impl Into<String>, player: CreatureId) -> Self {
        let mut talk = Self::talk_text(text);
        if let Self::Talk { npc_partner, .. } = &mut talk {
            *npc_partner = Some(player);
        }
        talk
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
    /// The packet handler's own `ToDoWait(100)` ahead of a `ToDoUse`/`ToDoTurn` builder:
    /// its deadline and the queue slot it goes in, inserted only once the builder has
    /// not thrown (the catch's `ToDoClear` would drop it).
    fn leading_packet_wait(&self, cid: CreatureId) -> (usize, u64) {
        let len = self
            .creatures
            .get(cid)
            .map_or(0, |k| k.base().todo.queue.len());
        (len, self.clock.server_ms.saturating_add(100))
    }

    fn insert_leading_packet_wait(&mut self, cid: CreatureId, (slot, deadline_ms): (usize, u64)) {
        if let Some(k) = self.creatures.get_mut(cid) {
            let queue = &mut k.base_mut().todo.queue;
            queue.insert(slot.min(queue.len()), CreatureAction::Wait { deadline_ms });
        }
    }

    pub(crate) fn enqueue_creature_wait(&mut self, cid: CreatureId, delay_ms: u64) -> bool {
        let deadline_ms = self.clock.server_ms.saturating_add(delay_ms);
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
        let needs_ranged_wait =
            self.creatures.player(cid).is_some() && self.player_weapon_distance(cid) != 1;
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
                    .map_or(0, |k| k.base().direction as u8);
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
        if obj2.is_some_and(|o2| self.rope_spot_blocked_740(o2.pos))
            && !bound.is_some_and(|item| self.item_uses_from_afar(item))
        {
            return Err(ReturnValue::NotPossible);
        }
        let obj2 = obj2.map(|o2| self.bind_use_target_creature(o2));
        // D2/D6 — `UPSTAIRS`/`DOWNSTAIRS` z-floor before walk/wait (`cract.cc:1272-1276`).
        self.validate_action_object_z_floor(cid, obj1)?;
        // `CUseObject` / `CUseTwoObjects` wait first (`receiving.c:856/898`), so a walk
        // to the object starts a round later; `ToDoUse` then waits again before the use.
        // A throw below clears it again (`ToDoClear` in the catch).
        let first_wait = self.leading_packet_wait(cid);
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
        self.insert_leading_packet_wait(cid, first_wait);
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
        let pushed = match thing {
            Some(Thing::Creature(id)) => Some(id),
            _ => None,
        };
        let is_creature_container = pushed.is_some();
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
            // 772 `cract.cc:1156-1159`: `Delay = 1000` + the remaining walk cooldown of
            // the pushed creature. The original binary reads the cooldown from the
            // creature `GetCreature(Obj)` returned, not from the pusher (the fusion32
            // decompile reads `this->EarliestWalkTime`).
            let mut d: u64 = 1000;
            if let Some(k) = pushed.and_then(|id| self.creatures.get(id)) {
                let base = k.base();
                if base.earliest_walk_server_ms > self.clock.server_ms {
                    d += base.earliest_walk_server_ms - self.clock.server_ms;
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
        // `CTurnObject` waits first (`receiving.cc:980`), so a walk to the object starts
        // a round later; `ToDoTurn` then walks and waits again (`cract.c:1161-1176`).
        let first_wait = self.leading_packet_wait(cid);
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
        self.insert_leading_packet_wait(cid, first_wait);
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
        self.schedule_creature_wakeup(cid, self.clock.server_ms.saturating_add(delay));
    }

    /// Clear `LockToDo` when the todo batch and walk segment are fully drained
    /// (`cract.cc` `ToDoClear` before `IdleStimulus` when `ActToDo >= NrToDo`).
    ///
    /// A future `next_wakeup` after a popped `ToDoWait` still counts as in-flight
    /// (`cract.cc:795-801` leaves `TDWait` pending until Delay expires). Keep the lock
    /// so IdleStimulus cannot re-enter and erase the pause (NPC roam Wait(2000)).
    pub(crate) fn creature_todo_release_lock_if_drained(&mut self, cid: CreatureId) {
        let server_ms = self.clock.server_ms;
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
        self.creatures.get(cid).map_or(0, |k| {
            let base = k.base();
            let wait = crate::exhaust::swing_delay_ms(
                base.earliest_attack_ms,
                base.earliest_spell_server_ms,
                self.clock.server_ms,
            );
            // 8.4 Protector and Swift Foot: no weapon swings while they last.
            let buff = match k {
                CreatureKind::Player(p) => p
                    .buff_flag_ends_ms(crate::condition::BUFF_NO_ATTACK)
                    .saturating_sub(self.clock.server_ms),
                _ => 0,
            };
            wait.max(buff)
        })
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
        self.creatures.get(cid).map_or(0, |k| {
            crate::exhaust::multiuse_delay_ms(
                k.base().earliest_multiuse_server_ms,
                self.clock.server_ms,
                true,
            )
        })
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
            let dest = self.creatures.get(follow_id).map_or(from, |t| t.position());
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
        self.schedule_creature_wakeup(cid, self.clock.server_ms.saturating_add(1));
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
        let now = self.clock.server_ms;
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
    /// - `ENTERPROTECTIONZONE` (48) → `PlayerIsPzLocked` (walk PZ-entry lock, snapback set);
    ///   `PROTECTIONZONE` → `ActionNotPermittedInProtectionZone` (no snapback, `sending.cc:335`)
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
                | ReturnValue::PlayerIsPzLocked // ENTERPROTECTIONZONE (48) walk PZ-entry lock
        );
        // Explicit `SendSnapback` from the Execute catch — gated on `SnapbackNecessary`
        // (`had_pending_go`). The 3-result exemption is already handled by
        // `send_result_snapback` above (unconditional), so no exempt guard needed here.
        if send_result_snapback || snapback {
            let dir_byte = self
                .creatures
                .get(cid)
                .map_or(0, |k| k.base().direction as u8);
            self.enqueue_encoded(conn, self.codec.encode_cancel_walk(dir_byte));
        }
    }
}

#[cfg(test)]
#[path = "creature_todo_tests.rs"]
mod tests;
