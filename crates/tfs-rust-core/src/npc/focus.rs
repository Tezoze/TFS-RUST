//! Talk / idle stimulus and queued-single-focus ownership.

use std::cell::RefCell;

use tfs_rust_common::enums::ConditionType;
use tfs_rust_content::npcs::{DialoguePolicy, DialogueProgram};

use super::events::{DialogueEvent, DialogueSituationKind, DialogueTrace, QueueOp};
use super::expr::{EvalContext, PlayerVocationKind};
use super::match_rule::match_dialogue_rule_with_custom;
use super::react::{ReactMeta, apply_dialogue_plan};
use super::shared_world::SharedWorldHost;
use crate::creature::todo::CreatureAction;
use crate::creature::{CreatureKind, NpcActivity, QueuedNpcAddress};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::monster::ai::compute_look_toward_target;
use crate::walk::creature_rotate_announce;

impl GameWorld {
    /// The conversation policy an NPC runs under on this server.
    ///
    /// From 8.2 (`ProtocolCaps::npc_channel`) every NPC talks to each player in that
    /// player's NPC channel, so it serves many players at once and is never busy: TibiaWiki
    /// `Updates/8.2` (news 748, "Improved NPC Chat System") and `NPCs Channel` ("a solution
    /// for the waiting lines at banks and other miscellaneous NPCs"). The 7.72 scripts then
    /// run with one session per player instead of one focus and a wait queue.
    pub(crate) fn npc_policy(&self, npc_id: CreatureId) -> DialoguePolicy {
        if self.codec.version().caps().npc_channel {
            return DialoguePolicy::PerPlayer;
        }
        self.creatures
            .npc(npc_id)
            .map_or(DialoguePolicy::QueuedSingleFocus, |n| n.runtime.policy)
    }

    /// Whether `npc` is in a conversation with `player`: its focus, or (per-player) an
    /// open session.
    pub(crate) fn npc_talks_to(&self, npc_id: CreatureId, player: CreatureId) -> bool {
        self.creatures.npc(npc_id).is_some_and(|n| {
            n.runtime.focus == Some(player)
                || n.runtime
                    .player_sessions
                    .get(&player)
                    .is_some_and(|s| s.active)
        })
    }

    /// 772 `TNPC::TalkStimulus` — `crnonpl.cc:1682-1711`.
    pub fn npc_talk_stimulus(
        &mut self,
        npc_id: CreatureId,
        speaker: CreatureId,
        text: &str,
        trace: &mut DialogueTrace,
    ) {
        if npc_id == speaker {
            return;
        }
        let Some(_) = self.creatures.npc(npc_id) else {
            return;
        };
        let Some(_) = self.creatures.player(speaker) else {
            return;
        };

        match self.npc_policy(npc_id) {
            DialoguePolicy::QueuedSingleFocus => {
                self.npc_talk_queued_single_focus(npc_id, speaker, text, trace);
            }
            DialoguePolicy::PerPlayer => {
                self.npc_talk_per_player(npc_id, speaker, text, trace);
            }
        }

        self.npc_fire_say(npc_id, speaker, text);
    }

    /// NPC-7: optional Lua onSay, after the native dialogue has reacted (Lua runs
    /// after native code and never replaces its result).
    fn npc_fire_say(&mut self, npc_id: CreatureId, speaker: CreatureId, text: &str) {
        if let Some(n) = self.creatures.npc(npc_id)
            && let Some(cb) = self.npcs_db.get(n.definition).and_then(|d| d.on_say)
        {
            crate::lua::scope::fire_npc_say(self, npc_id, cb, speaker, text);
        }
    }

    /// 772 `TNPC::IdleStimulus` — timeout VANISH, ADDRESSQUEUE, sleep, roam (`crnonpl.cc:1718-1808`).
    pub fn npc_idle_stimulus(&mut self, npc_id: CreatureId, trace: &mut DialogueTrace) {
        // `onThink` runs once a second from `npc_tick_think`, asleep or awake.
        if self.npc_policy(npc_id) != DialoguePolicy::QueuedSingleFocus {
            self.npc_idle_per_player(npc_id, trace);
            return;
        }
        let Some(npc) = self.creatures.npc(npc_id) else {
            return;
        };

        let round = self.clock.round_nr;
        let tuning = self.mechanics.profile.npc;
        let timeout = tuning.conversation_timeout_rounds;
        let talking = npc.runtime.activity == NpcActivity::Talking;
        let last_talk = npc.runtime.last_talk_round;

        if talking {
            // VANISH only once `RoundNr > LastTalk + 30` (`crnonpl.c:1234`).
            if last_talk.saturating_add(timeout) >= round {
                // Still within window — keepalive Wait (`crnonpl.cc:1720-1722`).
                let keepalive_ms = u64::from(tuning.talking_keepalive_ms);
                let _ = self.creature_todo_add(
                    npc_id,
                    CreatureAction::Wait {
                        deadline_ms: self.clock.server_ms.saturating_add(keepalive_ms),
                    },
                );
                self.todo_start_from_action(npc_id, keepalive_ms.max(1));
                return;
            }
            // Timeout → VANISH then idle.
            let focus = npc.runtime.focus;
            if let Some(player) = focus {
                self.npc_react(
                    npc_id,
                    player,
                    "",
                    DialogueSituationKind::Vanish,
                    false,
                    trace,
                );
            }
            if let Some(npc) = self.creatures.npc_mut(npc_id) {
                npc.runtime.activity = NpcActivity::Idle;
                npc.runtime.focus = None;
                trace.push(DialogueEvent::State { value: "idle" });
                trace.push(DialogueEvent::Focus {
                    player: None,
                    temporary: false,
                });
            }
        }

        // `if(State != IDLE) return;` once, before the drain (`crnonpl.c:1243`).
        if !matches!(
            self.creatures.get(npc_id),
            Some(CreatureKind::Npc(n)) if n.runtime.activity == NpcActivity::Idle
        ) {
            return;
        }
        while let Some(entry) = self
            .creatures
            .npc_mut(npc_id)
            .and_then(|npc| npc.runtime.queue.pop_front())
        {
            trace.push(DialogueEvent::Queue {
                op: QueueOp::Pop,
                player: entry.player,
                text: entry.text.clone(),
            });

            // Every popped entry clears the ToDo first (`crnonpl.c:1247`), so a farewell
            // left by the previous entry is dropped; a missing partner sets IDLE.
            let _ = self.creature_todo_clear(npc_id);
            if !self.creatures.contains_key(entry.player)
                || !self.npc_player_in_focus_range(npc_id, entry.player)
            {
                if let Some(npc) = self.creatures.npc_mut(npc_id) {
                    npc.runtime.activity = NpcActivity::Idle;
                }
                continue;
            }

            if let Some(npc) = self.creatures.npc_mut(npc_id) {
                npc.runtime.activity = NpcActivity::Talking;
                npc.runtime.focus = Some(entry.player);
                npc.runtime.last_partner = Some(entry.player);
            }
            trace.push(DialogueEvent::State { value: "talking" });
            trace.push(DialogueEvent::Focus {
                player: Some(entry.player),
                temporary: false,
            });

            self.npc_react(
                npc_id,
                entry.player,
                &entry.text,
                DialogueSituationKind::AddressQueue,
                true,
                trace,
            );

            // Only TALKING stops the drain (`crnonpl.c:1259`). LEAVING goes on to the
            // next queued player, whose `ToDoClear` drops the pending farewell.
            let still_talking = matches!(
                self.creatures.get(npc_id),
                Some(CreatureKind::Npc(n)) if n.runtime.activity == NpcActivity::Talking
            );
            if still_talking {
                self.npc_turn_to(npc_id, entry.player, trace);
                if let Some(npc) = self.creatures.npc_mut(npc_id) {
                    npc.runtime.last_talk_round = self.clock.round_nr;
                }
                return;
            }
        }

        // Sleep / roam when idle and unlocked (`crnonpl.cc:1761-1806`).
        let locked = self
            .creatures
            .get(npc_id)
            .is_some_and(|k| k.base().todo.locked);
        let idle = matches!(
            self.creatures.get(npc_id),
            Some(CreatureKind::Npc(n)) if n.runtime.activity == NpcActivity::Idle
        );
        if idle && !locked {
            let engaged = matches!(
                self.creatures.get(npc_id),
                Some(CreatureKind::Npc(n)) if n.runtime.is_engaged()
            );
            if !engaged {
                self.npc_voice_tick(npc_id);
            }
            self.npc_idle_roam_or_sleep(npc_id, trace);
        }
    }

    /// Sleep when no players nearby; otherwise try cardinal roam (`crnonpl.cc:1761-1806`).
    fn npc_idle_roam_or_sleep(&mut self, npc_id: CreatureId, trace: &mut DialogueTrace) {
        let tuning = self.mechanics.profile.npc;
        if !self.npc_players_in_sleep_range(npc_id) {
            if let Some(npc) = self.creatures.npc_mut(npc_id) {
                npc.runtime.activity = NpcActivity::Sleeping;
            }
            trace.push(DialogueEvent::State { value: "sleeping" });
            return;
        }

        let delay = u64::from(tuning.idle_roam_delay_ms);
        let deadline_ms = self.clock.server_ms.saturating_add(delay);
        if self.npc_try_roam_step(npc_id) {
            let _ = self.enqueue_creature_go(npc_id);
            let _ = self.creature_todo_add(npc_id, CreatureAction::Wait { deadline_ms });
            if let Some(npc) = self.creatures.npc_mut(npc_id) {
                npc.runtime.next_walk = Some(self.clock.server_ms.saturating_add(delay));
            }
            self.todo_start_from_action(npc_id, 1);
        } else {
            let _ = self.creature_todo_add(npc_id, CreatureAction::Wait { deadline_ms });
            if let Some(npc) = self.creatures.npc_mut(npc_id) {
                npc.runtime.next_walk = Some(self.clock.server_ms.saturating_add(delay));
            }
            self.todo_start_from_action(npc_id, delay.max(1));
        }
    }

    /// `TFindCreatures(sleep_range, …, FIND_PLAYERS)` — any player in box (`crnonpl.cc:1762`).
    fn npc_players_in_sleep_range(&self, npc_id: CreatureId) -> bool {
        let tuning = self.mechanics.profile.npc;
        let npc_pos = match self.creatures.get(npc_id) {
            Some(CreatureKind::Npc(n)) => n.base.position,
            _ => return false,
        };
        // Sector lookup instead of a world scan (audit M4).
        let mut found = false;
        self.for_each_player_near(
            npc_pos,
            tuning.sleep_search_range_x,
            tuning.sleep_search_range_y,
            // `TFindCreatures::getNext` (`crmain.c`) has no floor check: any floor counts.
            |_| {
                found = true;
                false
            },
        );
        found
    }

    /// Up to `idle_roam_attempts` random cardinal steps; queues walk on success.
    ///
    /// C++ `TNPC::IdleStimulus` roam — `crnonpl.cc:1768-1793` / `MovePossible` `:1672-1679`.
    fn npc_try_roam_step(&mut self, npc_id: CreatureId) -> bool {
        use tfs_rust_common::enums::Direction;

        let (pos, home, radius) = match self.creatures.get(npc_id) {
            Some(CreatureKind::Npc(n)) => {
                (n.base.position, n.runtime.home_position, n.runtime.radius)
            }
            _ => return false,
        };
        let attempts = self.mechanics.profile.npc.idle_roam_attempts;
        const ROAM_DIRS: [Direction; 4] = [
            Direction::West,
            Direction::East,
            Direction::North,
            Direction::South,
        ];
        for _ in 0..attempts {
            let dir = ROAM_DIRS[self.parity_rand_mod(4) as usize];
            let dest = pos.offset(dir);
            if !self.npc_move_possible(npc_id, dest, home, radius) {
                continue;
            }
            if let Some(k) = self.creatures.get_mut(npc_id) {
                let base = k.base_mut();
                base.walk_queue.clear();
                base.walk_destinations.clear();
                base.walk_queue.push_back(dir);
                base.walk_destinations.push_back(dest);
                base.has_follow_path = false;
                base.force_update_follow_path = false;
            }
            return true;
        }
        false
    }

    /// 772 `TNPC::MovePossible` — `crnonpl.cc:1672-1679`.
    ///
    /// `BANK && !UNPASS && !AVOID && z==startz && within Radius && !House`.
    /// `AVOID` covers both magic fields (damaging) and furniture/terrain
    /// (`AvoidDamageTypes=0` → OTB `blockPathFind`: chairs, boxes, stairs, …).
    fn npc_move_possible(
        &self,
        npc_id: CreatureId,
        dest: tfs_rust_common::Position,
        home: tfs_rust_common::Position,
        radius: u16,
    ) -> bool {
        if dest.z != home.z {
            return false;
        }
        let r = i32::from(radius);
        if (i32::from(dest.x) - i32::from(home.x)).abs() > r
            || (i32::from(dest.y) - i32::from(home.y)).abs() > r
        {
            return false;
        }
        let Some(tile) = self.map.get_tile(dest) else {
            return false;
        };
        if matches!(tile, crate::tile::Tile::House(_)) {
            return false;
        }
        let chain = tile.body().map_object_chain();
        let Some(crate::tile::MapStackEntry::Ground(server_id)) = chain.first() else {
            return false;
        };
        if !self.items_db.is_terrain_bank(*server_id)
            || self.items_db.is_unpassable_for_field(*server_id)
        {
            return false;
        }
        for entry in &chain {
            match entry {
                crate::tile::MapStackEntry::Ground(sid) => {
                    // Ground AVOID: Bank+Avoid grounds (trapdoors, stairs with
                    // `Avoid` in objects.srv) map to OTB `blockPathFind`.
                    if self.items_db.is_avoid(*sid) {
                        return false;
                    }
                }
                crate::tile::MapStackEntry::Item(item_id) => {
                    let Some(item) = self.items.get(*item_id) else {
                        return false;
                    };
                    let sid = item.item_type;
                    if self.items_db.is_avoid(sid) || self.items_db.is_unpassable_for_field(sid) {
                        return false;
                    }
                }
                crate::tile::MapStackEntry::Creature(cid) if *cid != npc_id => {
                    return false;
                }
                crate::tile::MapStackEntry::Creature(_) => {}
            }
        }
        true
    }

    /// Prune queue entries that are gone or out of focus range (`CreatureMoveStimulus` queue half).
    /// `removed` is a creature leaving the world (`Type == 0`), dropped even while it still
    /// exists (`crnonpl.c:1306-1318`).
    pub fn npc_prune_queue(
        &mut self,
        npc_id: CreatureId,
        removed: Option<CreatureId>,
        trace: &mut DialogueTrace,
    ) {
        let tuning = self.mechanics.profile.npc;
        let npc_pos = match self.creatures.get(npc_id) {
            Some(CreatureKind::Npc(n)) => n.base.position,
            _ => return,
        };
        let queue = match self.creatures.get_mut(npc_id) {
            Some(CreatureKind::Npc(npc)) => std::mem::take(&mut npc.runtime.queue),
            _ => return,
        };
        let mut kept = std::collections::VecDeque::new();
        for entry in queue {
            let keep = match self.creatures.get(entry.player) {
                Some(_) if removed == Some(entry.player) => false,
                Some(k) => {
                    let p = k.position();
                    p.z == npc_pos.z
                        && (i32::from(p.x) - i32::from(npc_pos.x)).unsigned_abs()
                            < tuning.focus_range_x as u32
                        && (i32::from(p.y) - i32::from(npc_pos.y)).unsigned_abs()
                            < tuning.focus_range_y as u32
                }
                None => false,
            };
            if keep {
                kept.push_back(entry);
            } else {
                trace.push(DialogueEvent::Queue {
                    op: QueueOp::Pop,
                    player: entry.player,
                    text: entry.text,
                });
            }
        }
        if let Some(npc) = self.creatures.npc_mut(npc_id) {
            npc.runtime.queue = kept;
        }
    }

    /// Movement / removal stimulus for focused interlocutor and queue (`crnonpl.cc:1811-1868`).
    pub fn npc_creature_move_stimulus(
        &mut self,
        npc_id: CreatureId,
        moved: CreatureId,
        deleted: bool,
        trace: &mut DialogueTrace,
    ) {
        self.npc_prune_queue(npc_id, deleted.then_some(moved), trace);
        if self.npc_policy(npc_id) == DialoguePolicy::PerPlayer
            && self.codec.version().caps().npc_channel
        {
            self.npc_move_stimulus_per_player(npc_id, moved, deleted, trace);
            return;
        }

        let (focus, activity) = match self.creatures.get(npc_id) {
            Some(CreatureKind::Npc(n)) => (n.runtime.focus, n.runtime.activity),
            _ => return,
        };

        // Wake sleeping NPCs on nearby player move (`crnonpl.cc:1863-1867`).
        if focus.is_none() {
            if activity == NpcActivity::Sleeping && !deleted && moved != npc_id {
                if let Some(npc) = self.creatures.npc_mut(npc_id) {
                    npc.runtime.activity = NpcActivity::Idle;
                }
                trace.push(DialogueEvent::State { value: "idle" });
                self.creature_todo_yield(npc_id);
            }
            // `Interlocutor == NULL` while still Talking/Leaving on a self-move:
            // C++ `ChangeState(IDLE, true)` yields the idle loop (`crnonpl.cc:1841-1844`).
            if (activity == NpcActivity::Talking || activity == NpcActivity::Leaving)
                && moved == npc_id
            {
                if let Some(npc) = self.creatures.npc_mut(npc_id) {
                    npc.runtime.activity = NpcActivity::Idle;
                }
                trace.push(DialogueEvent::State { value: "idle" });
                self.creature_todo_yield(npc_id);
            }
            return;
        }
        let focus = focus.expect("checked");
        if moved != focus && moved != npc_id {
            return;
        }

        if !matches!(activity, NpcActivity::Talking | NpcActivity::Leaving) {
            return;
        }

        if !deleted && self.creatures.contains_key(focus) {
            self.npc_turn_to(npc_id, focus, trace);
        }

        if activity == NpcActivity::Talking
            && (deleted || !self.npc_player_in_focus_range(npc_id, focus))
        {
            self.npc_react(
                npc_id,
                focus,
                "",
                DialogueSituationKind::Vanish,
                false,
                trace,
            );
            if let Some(npc) = self.creatures.npc_mut(npc_id) {
                npc.runtime.activity = NpcActivity::Idle;
                npc.runtime.focus = None;
            }
            trace.push(DialogueEvent::State { value: "idle" });
            trace.push(DialogueEvent::Focus {
                player: None,
                temporary: false,
            });
            // `ChangeState(IDLE, true)` arms `ToDoWait(0)` + `ToDoStart()`
            // (`crnonpl.cc:1850-1855`, `:1973-1978`).
            self.creature_todo_yield(npc_id);
        }
    }
}

impl GameWorld {
    fn npc_talk_queued_single_focus(
        &mut self,
        npc_id: CreatureId,
        speaker: CreatureId,
        text: &str,
        trace: &mut DialogueTrace,
    ) {
        let engaged = match self.creatures.get(npc_id) {
            Some(CreatureKind::Npc(n)) => {
                n.runtime.activity == NpcActivity::Talking || !n.runtime.queue.is_empty()
            }
            _ => return,
        };

        if engaged {
            let focus = match self.creatures.get(npc_id) {
                Some(CreatureKind::Npc(n)) => n.runtime.focus,
                _ => return,
            };
            let partner = focus.or_else(|| self.creatures.npc(npc_id)?.runtime.last_partner);
            if Some(speaker) == partner {
                if let Some(n) = self.creatures.npc_mut(npc_id) {
                    n.runtime.last_talk_round = self.clock.round_nr;
                }
                self.npc_react(
                    npc_id,
                    speaker,
                    text,
                    DialogueSituationKind::Default,
                    false,
                    trace,
                );
            } else {
                // BUSY: temporarily swap interlocutor.
                let saved = focus;
                trace.push(DialogueEvent::Situation {
                    name: DialogueSituationKind::Busy.name(),
                });
                if let Some(n) = self.creatures.npc_mut(npc_id) {
                    n.runtime.focus = Some(speaker);
                }
                trace.push(DialogueEvent::Focus {
                    player: Some(speaker),
                    temporary: true,
                });
                self.npc_react_inner(
                    npc_id,
                    speaker,
                    text,
                    DialogueSituationKind::Busy,
                    false,
                    false,
                    trace,
                );
                if let Some(n) = self.creatures.npc_mut(npc_id) {
                    n.runtime.focus = saved;
                }
                trace.push(DialogueEvent::Focus {
                    player: saved,
                    temporary: false,
                });
            }
        } else {
            // ADDRESS — `ToDoClear` then Talking (`crnonpl.cc:1703-1707`).
            trace.push(DialogueEvent::Situation {
                name: DialogueSituationKind::Address.name(),
            });
            let _ = self.creature_todo_clear(npc_id);
            if let Some(n) = self.creatures.npc_mut(npc_id) {
                n.runtime.activity = NpcActivity::Talking;
                n.runtime.focus = Some(speaker);
                n.runtime.last_partner = Some(speaker);
                n.runtime.last_talk_round = self.clock.round_nr;
            }
            trace.push(DialogueEvent::State { value: "talking" });
            trace.push(DialogueEvent::Focus {
                player: Some(speaker),
                temporary: false,
            });
            self.npc_react_inner(
                npc_id,
                speaker,
                text,
                DialogueSituationKind::Address,
                true,
                false,
                trace,
            );
            // `if(this->State == TALKING) TurnToInterlocutor()` (`crnonpl.cc:1708`): an
            // address that ends in `Idle` leaves the NPC LEAVING, so it does not turn.
            let still_talking = matches!(
                self.creatures.get(npc_id),
                Some(CreatureKind::Npc(n)) if n.runtime.activity == NpcActivity::Talking
            );
            if still_talking {
                self.npc_turn_to(npc_id, speaker, trace);
            }
        }
    }

    fn npc_talk_per_player(
        &mut self,
        npc_id: CreatureId,
        speaker: CreatureId,
        text: &str,
        trace: &mut DialogueTrace,
    ) {
        let active = match self.creatures.get(npc_id) {
            Some(CreatureKind::Npc(n)) => n
                .runtime
                .player_sessions
                .get(&speaker)
                .is_some_and(|s| s.active),
            _ => return,
        };
        let situation = if active {
            DialogueSituationKind::Default
        } else {
            DialogueSituationKind::Address
        };
        if !active {
            if let Some(n) = self.creatures.npc_mut(npc_id) {
                let session = n.runtime.player_sessions.entry(speaker).or_default();
                session.active = true;
                session.last_talk_round = self.clock.round_nr;
            }
            trace.push(DialogueEvent::State { value: "talking" });
            trace.push(DialogueEvent::Focus {
                player: Some(speaker),
                temporary: false,
            });
        } else if let Some(n) = self.creatures.npc_mut(npc_id)
            && let Some(s) = n.runtime.player_sessions.get_mut(&speaker)
        {
            s.last_talk_round = self.clock.round_nr;
        }
        if let Some(n) = self.creatures.npc_mut(npc_id) {
            n.runtime.focus = Some(speaker);
            n.runtime.activity = NpcActivity::Talking;
        }
        self.npc_react(npc_id, speaker, text, situation, true, trace);
        self.npc_turn_to(npc_id, speaker, trace);
    }

    fn npc_idle_per_player(&mut self, npc_id: CreatureId, trace: &mut DialogueTrace) {
        let timeout = self.mechanics.profile.npc.conversation_timeout_rounds;
        let round = self.clock.round_nr;
        let expired: Vec<CreatureId> = match self.creatures.get(npc_id) {
            Some(CreatureKind::Npc(n)) => n
                .runtime
                .player_sessions
                .iter()
                // Expires once `RoundNr > LastTalk + 30` (`crnonpl.c:1234`).
                .filter(|(_, s)| s.active && s.last_talk_round.saturating_add(timeout) < round)
                .map(|(id, _)| *id)
                .collect(),
            _ => return,
        };
        for player in expired {
            self.npc_react(
                npc_id,
                player,
                "",
                DialogueSituationKind::Vanish,
                false,
                trace,
            );
            if let Some(n) = self.creatures.npc_mut(npc_id) {
                // A finished conversation forgets its topic and price, like TFS
                // `releaseFocus`; dropping the entry also keeps the map from growing
                // with every player who ever spoke to this NPC.
                n.runtime.player_sessions.remove(&player);
                if n.runtime.focus == Some(player) {
                    n.runtime.focus = None;
                }
            }
            trace.push(DialogueEvent::Focus {
                player: None,
                temporary: false,
            });
        }
        let (alone, locked) = match self.creatures.get(npc_id) {
            Some(CreatureKind::Npc(n)) => (
                !n.runtime.player_sessions.values().any(|s| s.active),
                n.base.todo.locked,
            ),
            _ => return,
        };
        if alone {
            if let Some(n) = self.creatures.npc_mut(npc_id)
                && matches!(
                    n.runtime.activity,
                    NpcActivity::Talking | NpcActivity::Leaving
                )
            {
                n.runtime.activity = NpcActivity::Idle;
                n.runtime.focus = None;
                trace.push(DialogueEvent::State { value: "idle" });
            }
            self.npc_voice_tick(npc_id);
            // With nobody to talk to, a per-player NPC sleeps or walks about like a 7.72
            // one (`crnonpl.cc:1761-1806`).
            let idle = matches!(
                self.creatures.get(npc_id),
                Some(CreatureKind::Npc(n)) if n.runtime.activity == NpcActivity::Idle
            );
            if idle && !locked && self.codec.version().caps().npc_channel {
                self.npc_idle_roam_or_sleep(npc_id, trace);
            }
        }
    }

    /// 8.2 movement stimulus: a player who leaves the NPC's range, or logs out, ends only
    /// their own conversation (VANISH for that player); a nearby move wakes a sleeping NPC.
    fn npc_move_stimulus_per_player(
        &mut self,
        npc_id: CreatureId,
        moved: CreatureId,
        deleted: bool,
        trace: &mut DialogueTrace,
    ) {
        let (activity, focus, talking): (_, _, Vec<CreatureId>) = match self.creatures.get(npc_id) {
            Some(CreatureKind::Npc(n)) => (
                n.runtime.activity,
                n.runtime.focus,
                n.runtime
                    .player_sessions
                    .iter()
                    .filter(|(id, s)| s.active && (moved == npc_id || **id == moved))
                    .map(|(id, _)| *id)
                    .collect(),
            ),
            _ => return,
        };
        if activity == NpcActivity::Sleeping && !deleted && moved != npc_id {
            if let Some(npc) = self.creatures.npc_mut(npc_id) {
                npc.runtime.activity = NpcActivity::Idle;
            }
            trace.push(DialogueEvent::State { value: "idle" });
            self.creature_todo_yield(npc_id);
            return;
        }
        for player in talking {
            let gone = (deleted && player == moved)
                || !self.creatures.contains_key(player)
                || !self.npc_player_in_focus_range(npc_id, player);
            if !gone {
                if focus == Some(player) {
                    self.npc_turn_to(npc_id, player, trace);
                }
                continue;
            }
            self.npc_react(
                npc_id,
                player,
                "",
                DialogueSituationKind::Vanish,
                false,
                trace,
            );
            if let Some(n) = self.creatures.npc_mut(npc_id) {
                n.runtime.player_sessions.remove(&player);
                if n.runtime.focus == Some(player) {
                    n.runtime.focus = None;
                }
            }
            trace.push(DialogueEvent::Focus {
                player: None,
                temporary: false,
            });
        }
    }

    fn npc_react(
        &mut self,
        npc_id: CreatureId,
        player: CreatureId,
        text: &str,
        situation: DialogueSituationKind,
        may_turn: bool,
        trace: &mut DialogueTrace,
    ) {
        self.npc_react_inner(npc_id, player, text, situation, may_turn, true, trace);
    }

    fn npc_react_inner(
        &mut self,
        npc_id: CreatureId,
        player: CreatureId,
        text: &str,
        situation: DialogueSituationKind,
        may_turn: bool,
        emit_situation: bool,
        trace: &mut DialogueTrace,
    ) {
        let _ = may_turn;
        if emit_situation {
            trace.push(DialogueEvent::Situation {
                name: situation.name(),
            });
        }

        let def_id = match self.creatures.get(npc_id) {
            Some(CreatureKind::Npc(n)) => n.definition,
            _ => return,
        };
        let Some(def) = self.npcs_db.get(def_id) else {
            return;
        };
        let Some(program) = def.dialogue.as_ref() else {
            return;
        };
        let program: DialogueProgram = program.clone();
        let per_player = self.npc_policy(npc_id) == DialoguePolicy::PerPlayer;
        let tuning = self.mechanics.profile.npc;
        let npc_name = def.name.clone();
        let premium = self.player_is_premium(player);

        let (player_name, sex, level, hp, vocation, maglevel, promoted, pz_block, poison, burning) =
            match self.creatures.get(player) {
                Some(CreatureKind::Player(p)) => {
                    // `TimerValue()` of the poison skill is its damage pool (`evaluate` data 17).
                    let poison =
                        super::skill_timer_772::timer_value(self, player, ConditionType::Poison)
                            .max(0);
                    let burning = p
                        .base
                        .active_conditions
                        .iter()
                        .find(|c| c.ctype == ConditionType::Fire)
                        .map_or(0, |c| c.timer_rounds_left.unwrap_or(1).max(0));
                    (
                        p.base.name.clone(),
                        match p.sex {
                            tfs_rust_common::PlayerSex::Male => 1u8,
                            tfs_rust_common::PlayerSex::Female => 2u8,
                        },
                        p.level,
                        p.base.health,
                        vocation_kind(&self.vocations, p.vocation_id),
                        p.magic_level(),
                        // Rebuild `react` property 11: `GetRealProfession() >= 10`; premium ignored.
                        crate::player::active_vocation::is_stored_promoted(
                            &self.vocations,
                            p.vocation_id,
                        ),
                        p.earliest_protection_zone_round > self.clock.round_nr,
                        poison,
                        burning,
                    )
                }
                _ => return,
            };
        let money = self.player_count_money(player).min(i32::MAX as u64) as i32;

        let (topic, price, amount, item_type, data, session_string) =
            self.npc_session_vars(npc_id, player, per_player);
        let (world_pvp_enforced, world_non_pvp) = self.npc_world_pvp_flags();

        // Live inventory / quest / spell / RNG reads for this reaction. Reads and the
        // dialogue's mutations share one `RefCell` borrow of the world, so they alternate
        // (`shared_world.rs`).
        let shared = RefCell::new(&mut *self);
        let inv = |id: i32| -> i32 {
            if id <= 0 {
                return 0;
            }
            let Ok(item_id) = u16::try_from(id) else {
                return 0;
            };
            let world = shared.borrow();
            // 772 `Count(...)` checks `Npc->Data` against fluid/key subtype
            // (`info.cc:541-588`). Read the live value so `SetSession data=...`
            // inside the same rule is visible to later predicates/actions.
            let data = world
                .creatures
                .get(npc_id)
                .and_then(|k| match k {
                    crate::creature::CreatureKind::Npc(n) => Some(n),
                    crate::creature::CreatureKind::Player(_)
                    | crate::creature::CreatureKind::Monster(_) => None,
                })
                .map_or(0, |n| {
                    if per_player {
                        n.runtime.player_sessions.get(&player).map_or(0, |s| s.data)
                    } else {
                        n.runtime.data
                    }
                });
            world.player_get_item_type_count_npc(player, tfs_rust_common::ItemTypeId(item_id), data)
                as i32
        };
        let quest = |id: u32| -> i32 { shared.borrow().player_quest_value_772(player, id) };
        let spell_k = |id: i32| -> i32 {
            let world = shared.borrow();
            match world.creatures.get(player) {
                Some(CreatureKind::Player(p)) => p.persist.as_ref().map_or(0, |b| {
                    i32::from(crate::spell::learn::persist_knows_spell_nr(
                        &world.spells,
                        &b.spells,
                        id,
                    ))
                }),
                _ => 0,
            }
        };
        let spell_l = |id: i32| -> i32 {
            crate::spell::learn::spell_level_for_nr(&shared.borrow().spells, id)
        };
        let spell_nr = |name: &str| -> i32 {
            crate::spell::learn::spell_nr_for_name(&shared.borrow().spells, name).unwrap_or(0)
        };
        let mut rng = |lo: i32, hi: i32| -> i32 { shared.borrow().parity_random(lo, hi) };

        let game_minutes = shared.borrow().world_time_minutes();
        let (game_hour, game_minute) = ((game_minutes / 60) as u8, (game_minutes % 60) as u8);

        let mut ctx = EvalContext {
            topic,
            price,
            amount,
            item_type,
            data,
            captures: [-1, -1],
            player_name: player_name.as_str(),
            player_hp: hp,
            player_level: level,
            player_magic_level: maglevel,
            player_sex: sex,
            player_vocation: vocation,
            player_premium: premium,
            player_promoted: promoted,
            player_pz_block: pz_block,
            burning,
            poison,
            money,
            inventory_count: &inv,
            quest_value: &quest,
            spell_known: &spell_k,
            spell_nr: &spell_nr,
            spell_level: &spell_l,
            rng: &mut rng,
            game_hour,
            game_minute,
            world_pvp_enforced,
            world_non_pvp,
            tuning,
            session_string,
        };

        let Some(matched) = match_dialogue_rule_with_custom(
            &program,
            text,
            situation,
            &mut ctx,
            &mut SharedWorldHost {
                world: &shared,
                npc_id,
                player,
            },
        ) else {
            return;
        };
        trace.push(DialogueEvent::MatchRule {
            index: matched.rule_index,
        });

        let meta = ReactMeta {
            npc_id,
            npc_name: &npc_name,
        };
        let plan = apply_dialogue_plan(
            &program,
            matched,
            situation,
            player,
            text,
            &mut ctx,
            tuning,
            &mut SharedWorldHost {
                world: &shared,
                npc_id,
                player,
            },
            &meta,
            trace,
        );
        drop(ctx);

        self.npc_apply_plan(npc_id, player, text, situation, &plan, trace);
    }

    fn npc_session_vars(
        &self,
        npc_id: CreatureId,
        player: CreatureId,
        per_player: bool,
    ) -> (i32, i32, i32, i32, i32, String) {
        let Some(n) = self.creatures.npc(npc_id) else {
            return (0, 0, 0, 0, 0, String::new());
        };
        if per_player && let Some(s) = n.runtime.player_sessions.get(&player) {
            return (
                s.topic,
                s.price,
                s.amount,
                s.item_type,
                s.data,
                s.session_string.clone(),
            );
        }
        (
            n.runtime.topic,
            n.runtime.price,
            n.runtime.amount,
            n.runtime.item_type,
            n.runtime.data,
            n.runtime.session_string.clone(),
        )
    }

    fn npc_apply_plan(
        &mut self,
        npc_id: CreatureId,
        player: CreatureId,
        text: &str,
        situation: DialogueSituationKind,
        plan: &super::react::DialoguePlan,
        trace: &mut DialogueTrace,
    ) {
        let round = self.clock.round_nr;
        let per_player = self.npc_policy(npc_id) == DialoguePolicy::PerPlayer;

        if plan.queue_player {
            self.npc_enqueue(npc_id, player, text, trace);
        }

        if let Some(npc) = self.creatures.npc_mut(npc_id) {
            if per_player {
                let s = npc.runtime.player_sessions.entry(player).or_default();
                if let Some(v) = plan.topic {
                    s.topic = v;
                }
                if let Some(v) = plan.price {
                    s.price = v;
                }
                if let Some(v) = plan.amount {
                    s.amount = v;
                }
                if let Some(v) = plan.item_type {
                    s.item_type = v;
                }
                if let Some(v) = plan.data {
                    s.data = v;
                }
                if let Some(ref v) = plan.session_string {
                    s.session_string.clone_from(v);
                }
            } else {
                if let Some(v) = plan.topic {
                    npc.runtime.topic = v;
                }
                if let Some(v) = plan.price {
                    npc.runtime.price = v;
                }
                if let Some(v) = plan.amount {
                    npc.runtime.amount = v;
                }
                if let Some(v) = plan.item_type {
                    npc.runtime.item_type = v;
                }
                if let Some(v) = plan.data {
                    npc.runtime.data = v;
                }
                if let Some(ref v) = plan.session_string {
                    npc.runtime.session_string.clone_from(v);
                }
            }

            if plan.go_idle {
                npc.runtime.activity = NpcActivity::Idle;
                npc.runtime.focus = None;
                if per_player {
                    npc.runtime.player_sessions.remove(&player);
                }
                trace.push(DialogueEvent::State { value: "idle" });
                trace.push(DialogueEvent::Focus {
                    player: None,
                    temporary: false,
                });
            } else if plan.deferred_idle {
                // Immediate Leaving; `ToDoChangeState(IDLE)` runs after replies (`crnonpl.cc:1219-1222`).
                npc.runtime.activity = NpcActivity::Leaving;
                // Per-player: this player's conversation is over now; the farewell is
                // still said, and the others' sessions go on.
                if per_player {
                    npc.runtime.player_sessions.remove(&player);
                }
                trace.push(DialogueEvent::State { value: "leaving" });
            }

            if plan.start_todo && situation != DialogueSituationKind::Busy {
                let add = plan.final_talk_delay_ms / 1000;
                npc.runtime.last_talk_round = round.saturating_add(add);
            }
        }

        // A farewell closes the trade window; a timeout (VANISH) leaves it to who still looks at it.
        if (plan.go_idle || plan.deferred_idle) && situation != DialogueSituationKind::Vanish {
            self.npc_close_shop_of(npc_id, player);
        }

        // Schedule Wait→Talk pairs + optional ChangeState + trailing Wait/Start (NPC-6).
        // Busy reactions do not extend LastTalk and still may speak; C++ only skips LastTalk bump.
        if plan.start_todo || !plan.replies.is_empty() || plan.deferred_idle {
            self.npc_schedule_todo_from_plan(npc_id, player, plan, trace);
        }
    }

    /// Enqueue `ToDoWait`/`ToDoTalk`/`ToDoChangeState`/`ToDoStart` from a dialogue plan.
    ///
    /// C++ `TBehaviourDatabase::react` — `crnonpl.cc:1087-1291`.
    fn npc_schedule_todo_from_plan(
        &mut self,
        npc_id: CreatureId,
        player: CreatureId,
        plan: &super::react::DialoguePlan,
        trace: &mut DialogueTrace,
    ) {
        use super::events::TodoOp;

        // 7.72 `ToDoAdd` clears the batch in flight. An NPC that talks to many players at
        // once (8.2) keeps the answers it still owes the others and drops only those to
        // this player, as 7.72 does for its one partner.
        let locked = self
            .creatures
            .get(npc_id)
            .is_some_and(|k| k.base().todo.locked);
        if locked && self.npc_policy(npc_id) == DialoguePolicy::PerPlayer {
            let pending: Vec<CreatureAction> = self
                .creatures
                .get_mut(npc_id)
                .map_or_else(Vec::new, |k| k.base_mut().todo.queue.drain(..).collect());
            let mut kept: Vec<CreatureAction> = Vec::with_capacity(pending.len());
            for action in pending {
                let to_player = matches!(
                    &action,
                    CreatureAction::Talk { npc_partner: Some(p), .. } if *p == player
                );
                if to_player {
                    if matches!(kept.last(), Some(CreatureAction::Wait { .. })) {
                        kept.pop();
                    }
                    continue;
                }
                kept.push(action);
            }
            // The pause after the last line belongs to that conversation; the new answer
            // does not wait for it.
            while matches!(kept.last(), Some(CreatureAction::Wait { .. })) {
                kept.pop();
            }
            let _ = self.creature_todo_clear(npc_id);
            if let Some(k) = self.creatures.get_mut(npc_id) {
                k.base_mut().todo.queue.extend(kept);
            }
        }

        for reply in &plan.replies {
            let deadline_ms = self
                .clock
                .server_ms
                .saturating_add(u64::from(reply.delay_ms));
            let _ = self.creature_todo_add(npc_id, CreatureAction::Wait { deadline_ms });
            let _ = self.creature_todo_add(
                npc_id,
                CreatureAction::npc_reply(reply.text.clone(), player),
            );
            trace.push(DialogueEvent::Todo {
                op: TodoOp::Talk,
                delay_ms: Some(reply.delay_ms),
            });
        }

        if plan.deferred_idle {
            let _ =
                self.creature_todo_add(npc_id, CreatureAction::ChangeNpcState { to_idle: true });
        }

        if self.npc_policy(npc_id) == DialoguePolicy::PerPlayer
            && let Some(k) = self.creatures.get_mut(npc_id)
        {
            in_order_of_time(&mut k.base_mut().todo.queue);
        }

        if plan.start_todo {
            let final_delay = u64::from(plan.final_talk_delay_ms);
            let final_deadline_ms = self.clock.server_ms.saturating_add(final_delay);
            let _ = self.creature_todo_add(
                npc_id,
                CreatureAction::Wait {
                    deadline_ms: final_deadline_ms,
                },
            );
            // Trace Wait/Start already emitted in `apply_dialogue_plan`.
            // `ToDoStart` arms the wakeup at `CalculateDelay()` of the first entry
            // (`cract.cc:1062-1077`): a `TDWait` waits for `max(Wait.Time,
            // EarliestWalkTime)`, so an NPC that just stepped answers after the step.
            self.todo_start(npc_id);
        } else if !plan.replies.is_empty() || plan.deferred_idle {
            self.todo_start(npc_id);
        }
    }

    fn npc_enqueue(
        &mut self,
        npc_id: CreatureId,
        player: CreatureId,
        text: &str,
        trace: &mut DialogueTrace,
    ) {
        let Some(npc) = self.creatures.npc_mut(npc_id) else {
            return;
        };
        if npc.runtime.queue.iter().any(|e| e.player == player) {
            trace.push(DialogueEvent::Queue {
                op: QueueOp::DedupeSkip,
                player,
                text: text.to_string(),
            });
            return;
        }
        npc.runtime.queue.push_back(QueuedNpcAddress {
            player,
            text: text.to_string(),
        });
        trace.push(DialogueEvent::Queue {
            op: QueueOp::Push,
            player,
            text: text.to_string(),
        });
    }

    pub(super) fn npc_turn_to(
        &mut self,
        npc_id: CreatureId,
        target: CreatureId,
        trace: &mut DialogueTrace,
    ) {
        let (pos, current) = match self.creatures.get(npc_id) {
            Some(CreatureKind::Npc(n)) => (n.base.position, n.base.direction),
            _ => return,
        };
        let target_pos = match self.creatures.get(target) {
            Some(k) => k.position(),
            None => return,
        };
        // 7.72 `TCreature::Rotate(TCreature*)` announces the turn even when the
        // direction stays the same (`cract.cc:447-473`).
        let new_dir = compute_look_toward_target(pos, target_pos, current);
        creature_rotate_announce(self, npc_id, new_dir);
        trace.push(DialogueEvent::TurnTo { player: target });
    }

    pub(crate) fn npc_player_in_focus_range(&self, npc_id: CreatureId, player: CreatureId) -> bool {
        let tuning = self.mechanics.profile.npc;
        let npc_pos = match self.creatures.get(npc_id) {
            Some(CreatureKind::Npc(n)) => n.base.position,
            _ => return false,
        };
        let p = match self.creatures.get(player) {
            Some(k) => k.position(),
            None => return false,
        };
        p.z == npc_pos.z
            && (i32::from(p.x) - i32::from(npc_pos.x)).unsigned_abs() < tuning.focus_range_x as u32
            && (i32::from(p.y) - i32::from(npc_pos.y)).unsigned_abs() < tuning.focus_range_y as u32
    }
}

/// Pack `vocations.lua` names (and TFS ids) for `property = "knight"` etc.
/// 772 `PROFESSION_*` ids are not the stored `vocation_id` (Elite Knight = 8).
fn vocation_kind(
    vocations: &tfs_rust_content::vocations::VocationRegistry,
    vocation_id: i32,
) -> PlayerVocationKind {
    if let Some(def) = vocations.get(vocation_id) {
        return vocation_kind_from_name(&def.name);
    }
    vocation_kind_tfs_ids(vocation_id)
}

fn vocation_kind_from_name(name: &str) -> PlayerVocationKind {
    let n = name.to_ascii_lowercase();
    if n.contains("knight") {
        PlayerVocationKind::Knight
    } else if n.contains("paladin") {
        PlayerVocationKind::Paladin
    } else if n.contains("sorcerer") {
        PlayerVocationKind::Sorcerer
    } else if n.contains("druid") {
        PlayerVocationKind::Druid
    } else {
        PlayerVocationKind::None
    }
}

/// The answers of an NPC that talks to many players at once, each at its own time: a long story for
/// one does not hold up the others. A `Wait` and what follows it stay together.
fn in_order_of_time(queue: &mut std::collections::VecDeque<CreatureAction>) {
    let mut parts: Vec<(u64, Vec<CreatureAction>)> = Vec::new();
    for action in queue.drain(..) {
        match (&action, parts.last_mut()) {
            (CreatureAction::Wait { deadline_ms }, _) => parts.push((*deadline_ms, vec![action])),
            (_, Some((_, part))) => part.push(action),
            (_, None) => parts.push((0, vec![action])),
        }
    }
    parts.sort_by_key(|(time, _)| *time);
    queue.extend(parts.into_iter().flat_map(|(_, part)| part));
}

fn vocation_kind_tfs_ids(vocation_id: i32) -> PlayerVocationKind {
    match vocation_id {
        1 | 5 => PlayerVocationKind::Sorcerer,
        2 | 6 => PlayerVocationKind::Druid,
        3 | 7 => PlayerVocationKind::Paladin,
        4 | 8 => PlayerVocationKind::Knight,
        _ => PlayerVocationKind::None,
    }
}

/// Deliver a line said aloud to the NPCs near. With an NPC channel only a greeting counts there:
/// an NPC in a conversation with the player goes on in the channel ([`deliver_npc_channel_line`]).
pub(crate) fn deliver_npc_say_stimuli(world: &mut GameWorld, speaker: CreatureId, text: &str) {
    let greeting_only = world.codec.version().caps().npc_channel;
    deliver_to_npcs(world, speaker, text, greeting_only);
}

/// Deliver a line typed into the NPC channel to the NPCs near.
pub(crate) fn deliver_npc_channel_line(world: &mut GameWorld, speaker: CreatureId, text: &str) {
    deliver_to_npcs(world, speaker, text, false);
}

fn deliver_to_npcs(world: &mut GameWorld, speaker: CreatureId, text: &str, greeting_only: bool) {
    let pos = match world.creatures.get(speaker) {
        Some(CreatureKind::Player(p)) => p.base.position,
        _ => return,
    };
    let candidates = super::stimulus::collect_npc_speech_candidates(world, speaker, pos);
    let mut sink = DialogueTrace::default();
    for npc_id in candidates {
        if greeting_only && world.npc_talks_to(npc_id, speaker) {
            world.npc_fire_say(npc_id, speaker, text);
        } else {
            world.npc_talk_stimulus(npc_id, speaker, text, &mut sink);
        }
    }
}

impl GameWorld {
    /// Fan out move/delete stimuli to nearby NPCs (`TNPC::CreatureMoveStimulus`).
    pub(crate) fn npc_dispatch_creature_move(
        &mut self,
        moved: CreatureId,
        old_pos: tfs_rust_common::Position,
        new_pos: tfs_rust_common::Position,
        deleted: bool,
    ) {
        // `NotifyAllCreatures` (`operate.cc:922-986`): `TFindCreatures` with
        // StimulusRadius 10 on every floor. A move searches one box centred between the
        // two tiles, widened by half the step, unless the ends are more than 20 apart:
        // then the old end gets its own search first. Each search notifies on its own,
        // so an NPC inside both boxes hears the move twice, as in 7.72.
        const STIMULUS_RADIUS: u16 = 10;
        let mut boxes: Vec<(u16, u16, u16, u16)> = Vec::with_capacity(2);
        if old_pos == new_pos {
            boxes.push((new_pos.x, new_pos.y, STIMULUS_RADIUS, STIMULUS_RADIUS));
        } else {
            let dx = old_pos.x.abs_diff(new_pos.x);
            let dy = old_pos.y.abs_diff(new_pos.y);
            if dx > STIMULUS_RADIUS * 2 || dy > STIMULUS_RADIUS * 2 {
                boxes.push((old_pos.x, old_pos.y, STIMULUS_RADIUS, STIMULUS_RADIUS));
                boxes.push((new_pos.x, new_pos.y, STIMULUS_RADIUS, STIMULUS_RADIUS));
            } else {
                let mid = |a: u16, b: u16| ((u32::from(a) + u32::from(b)) / 2) as u16;
                boxes.push((
                    mid(old_pos.x, new_pos.x),
                    mid(old_pos.y, new_pos.y),
                    STIMULUS_RADIUS + dx.div_ceil(2),
                    STIMULUS_RADIUS + dy.div_ceil(2),
                ));
            }
        }
        let mut ids = Vec::new();
        for (cx, cy, rx, ry) in boxes {
            let mut raw = Vec::new();
            self.map
                .grid
                .collect_spectators_sector_order(cx, cy, new_pos.z, rx, ry, &mut raw);
            ids.extend(
                raw.into_iter()
                    .filter(|cid| self.creatures.npc(*cid).is_some()),
            );
        }
        // Also notify the moved creature if it is an NPC (self-move).
        if self.creatures.npc(moved).is_some() && !ids.contains(&moved) {
            ids.push(moved);
        }

        // NPC-7: lifecycle onMove when the NPC itself walked (not deleted).
        if !deleted && let Some(n) = self.creatures.npc(moved) {
            let cb = self.npcs_db.get(n.definition).and_then(|d| d.on_move);
            if let Some(cb) = cb {
                crate::lua::scope::fire_npc_move(self, moved, cb, old_pos, new_pos);
            }
        }

        let mut sink = DialogueTrace::default();
        for &npc_id in &ids {
            self.npc_creature_move_stimulus(npc_id, moved, deleted, &mut sink);
        }
        // TFS creature callbacks run after the native stimulus (Lua after native).
        self.npc_fire_creature_events(&ids, moved, old_pos, new_pos, deleted);
    }

    /// Safety-net timeout tick for talking NPCs with an empty unlocked ToDo queue.
    ///
    /// Primary path is ToDo keepalive → `IdleStimulus` (`crnonpl.cc:1720-1722`). This only
    /// catches orphaned talkers (no pending Wait) so we do not double-fire with an armed batch.
    pub(crate) fn npc_tick_conversation_timeouts(&mut self) {
        let timeout = self.mechanics.profile.npc.conversation_timeout_rounds;
        let round = self.clock.round_nr;
        let due: Vec<CreatureId> = self
            .creatures
            .npc_ids()
            .iter()
            .copied()
            .filter(|&id| {
                self.creatures.npc(id).is_some_and(|n| {
                    n.runtime.activity == NpcActivity::Talking
                        && n.runtime.last_talk_round.saturating_add(timeout) < round
                        && !n.base.todo.locked
                        && n.base.todo.is_empty()
                })
            })
            .collect();
        let mut sink = DialogueTrace::default();
        for npc_id in due {
            self.npc_idle_stimulus(npc_id, &mut sink);
        }
    }
}

#[cfg(test)]
mod vocation_kind_tests {
    use super::*;

    #[test]
    fn elite_knight_is_knight_property() {
        assert_eq!(
            vocation_kind_from_name("Elite Knight"),
            PlayerVocationKind::Knight
        );
        assert_eq!(vocation_kind_tfs_ids(8), PlayerVocationKind::Knight);
        assert_eq!(vocation_kind_tfs_ids(4), PlayerVocationKind::Knight);
        assert_eq!(
            vocation_kind_from_name("Master Sorcerer"),
            PlayerVocationKind::Sorcerer
        );
        assert_eq!(vocation_kind_tfs_ids(5), PlayerVocationKind::Sorcerer);
        assert_eq!(
            vocation_kind_from_name("Royal Paladin"),
            PlayerVocationKind::Paladin
        );
        assert_eq!(
            vocation_kind_from_name("Elder Druid"),
            PlayerVocationKind::Druid
        );
        assert_eq!(vocation_kind_from_name("None"), PlayerVocationKind::None);
    }
}
