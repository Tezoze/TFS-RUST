//! NPCs — instance state; Lua lifecycle/custom hooks go through `EventDispatcher` (NPC-7).
//!
//! Domain: TFS-style `Npc` instance; definitions live in [`tfs_rust_content::npcs::NpcDatabase`].
//! C++ reference: `Npc` (`npc.h`); 772 runtime state shaped after `TNonPlayer` behaviour focus.

use std::collections::{HashMap, VecDeque};

use tfs_rust_common::Position;
use tfs_rust_content::npcs::{DialoguePolicy, NpcTypeId};

use crate::creature::base::CreatureBase;
use crate::ids::CreatureId;

/// Per-instance NPC activity (772 sleep/wake / talk / leave).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NpcActivity {
    Sleeping,
    #[default]
    Idle,
    Talking,
    Leaving,
}

/// One FIFO wait-queue entry (`QueuedPlayers` + `QueuedAddresses`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedNpcAddress {
    pub player: CreatureId,
    pub text: String,
}

/// Per-player session vars when [`DialoguePolicy::PerPlayer`] is active.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NpcPlayerSession {
    pub topic: i32,
    pub price: i32,
    pub amount: i32,
    pub item_type: i32,
    pub data: i32,
    pub session_string: String,
    pub last_talk_round: u32,
    pub active: bool,
}

impl Default for NpcPlayerSession {
    /// A new conversation. `Amount` starts at 1 like `TNPC::TNPC` (`crnonpl.cc:1577`), so
    /// a bare `Create(Type)` gives one object until a rule sets `Amount`.
    fn default() -> Self {
        Self {
            topic: 0,
            price: 0,
            amount: 1,
            item_type: 0,
            data: 0,
            session_string: String::new(),
            last_talk_round: 0,
            active: false,
        }
    }
}

/// Game-thread-only conversation / roam state.
#[derive(Debug, Clone)]
pub struct NpcRuntimeState {
    pub activity: NpcActivity,
    pub policy: DialoguePolicy,
    pub topic: i32,
    pub price: i32,
    pub amount: i32,
    pub item_type: i32,
    pub data: i32,
    pub session_string: String,
    pub last_talk_round: u32,
    pub home_position: Position,
    pub radius: u16,
    /// Next roam attempt deadline in `server_ms` (NPC-6).
    pub next_walk: Option<u64>,
    pub focus: Option<CreatureId>,
    /// 7.72 `Interlocutor`: whom the NPC spoke with last, kept after the talk is over. While
    /// others wait in the queue, this player is still answered as the partner.
    pub last_partner: Option<CreatureId>,
    pub queue: VecDeque<QueuedNpcAddress>,
    /// Opt-in per-player sessions ([`DialoguePolicy::PerPlayer`]).
    pub player_sessions: HashMap<CreatureId, NpcPlayerSession>,
    /// Next `server_ms` when each `npc:voice` line may be considered.
    pub next_voice_at: Vec<u64>,
    /// Lines from `npc:say` and service replies while a dialogue rule runs; they join the
    /// rule's replies in action order. `None` outside a rule.
    pub rule_lines: Option<Vec<String>>,
}

impl NpcRuntimeState {
    /// Fresh idle state at `home` with definition radius and conversation policy.
    pub fn at_home(home: Position, radius: u16, policy: DialoguePolicy) -> Self {
        Self {
            // `TNonplayer::TNonplayer` starts every NPC asleep (`crnonpl.cc:1533`); a
            // player's move or appearance wakes it (`TNPC::CreatureMoveStimulus`).
            activity: NpcActivity::Sleeping,
            policy,
            topic: 0,
            price: 0,
            // `TNPC::TNPC` sets `Amount = 1` (`crnonpl.cc:1577`), so a bare `Create(Type)`
            // gives one object until a rule sets `Amount`.
            amount: 1,
            item_type: 0,
            data: 0,
            session_string: String::new(),
            last_talk_round: 0,
            home_position: home,
            radius,
            next_walk: None,
            focus: None,
            last_partner: None,
            queue: VecDeque::new(),
            player_sessions: HashMap::new(),
            next_voice_at: Vec::new(),
            rule_lines: None,
        }
    }

    /// Whether the NPC is currently holding a conversation (or has waiters).
    pub fn is_engaged(&self) -> bool {
        matches!(self.activity, NpcActivity::Talking | NpcActivity::Leaving)
            || !self.queue.is_empty()
            || self.focus.is_some()
    }
}

#[derive(Debug, Clone)]
pub struct Npc {
    pub base: CreatureBase,
    /// Typed definition id into [`tfs_rust_content::npcs::NpcDatabase`].
    pub definition: NpcTypeId,
    /// Copied from definition at spawn for wire encoding without DB re-lookup.
    pub speech_bubble: u8,
    /// Auto-incrementing wire id (same scheme as `Monster::wire_id`).
    /// C++ `Npc::setID` uses the same `monsterAutoID` counter (`monster.h:168`).
    pub wire_id: u32,
    pub runtime: NpcRuntimeState,
}

impl Npc {
    /// Ad-hoc test/sim NPC with no definition database entry.
    ///
    /// Production spawns must go through [`crate::game_world::GameWorld::spawn_npc`].
    pub fn placeholder(base: CreatureBase) -> Self {
        let home = base.position;
        Self {
            base,
            definition: NpcTypeId(0),
            speech_bubble: 0,
            wire_id: 0,
            runtime: NpcRuntimeState::at_home(home, 0, DialoguePolicy::QueuedSingleFocus),
        }
    }
}
