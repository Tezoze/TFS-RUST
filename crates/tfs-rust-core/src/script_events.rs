//! Runs the scripts of `EventCallback` and `CreatureEvent` at the places of the game that ask
//! for them. Every function here first asks whether a script has the event at all, so a server
//! without one does no extra work and nothing changes.
//!
//! C++ reference: `events.cpp`, `creatureevent.cpp`.

use slotmap::Key;
use tfs_rust_common::Position;
use tfs_rust_common::enums::CombatType;
use tfs_rust_common::script_event::{
    CallbackKind, CreatureHook, EventArg, EventReply, ScriptDamage,
};

use crate::combat::aoe::{combat_type_from_lua, combat_type_to_lua};
use crate::combat::{CombatDamage, HitOrigin};
use crate::creature::Outfit;
use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::lua::lend::with_script_world;
use crate::return_value::ReturnValue;

/// `CONTAINER_POSITION`: the x of a place in a container or on the body.
const CONTAINER_POSITION: u16 = 0xFFFF;
/// Bit of the y of a place in an open container; the rest is the container's window number.
const CONTAINER_FLAG: u16 = 0x40;

pub(crate) fn creature_arg(id: CreatureId) -> EventArg {
    EventArg::Creature(id.data().as_ffi())
}

pub(crate) fn opt_creature_arg(id: Option<CreatureId>) -> EventArg {
    id.map_or(EventArg::Nil, creature_arg)
}

pub(crate) fn item_arg(id: ItemId) -> EventArg {
    EventArg::Item(id.data().as_ffi())
}

/// What must be the same after a script for a checked move to go on.
#[derive(PartialEq, Eq)]
struct MoveState {
    item: Option<(u16, Option<Cylinder>)>,
    destination: Option<Vec<ItemId>>,
}

impl GameWorld {
    pub(crate) fn has_callback(&self, kind: CallbackKind) -> bool {
        self.events.has_callback(kind)
    }

    /// Run the `EventCallback`s of `kind`. Everything read from the world before the call may
    /// be gone after it.
    pub(crate) fn run_callback(&mut self, kind: CallbackKind, args: &[EventArg]) -> EventReply {
        if !self.has_callback(kind) {
            return EventReply::None;
        }
        with_script_world(self, |events| events.call_callback(kind, args))
    }

    /// Whether `cid` takes part in an event of `hook`, or could.
    pub(crate) fn has_creature_hook(&self, hook: CreatureHook, cid: CreatureId) -> bool {
        self.events.has_creature_hook(hook)
            && self
                .creatures
                .get(cid)
                .is_some_and(|k| !k.script_event_names().is_empty())
    }

    /// Run the `CreatureEvent`s of `hook` that `cid` is registered for.
    pub(crate) fn run_creature_hook(
        &mut self,
        hook: CreatureHook,
        cid: CreatureId,
        args: &[EventArg],
    ) -> EventReply {
        if !self.has_creature_hook(hook, cid) {
            return EventReply::None;
        }
        let names = self.script_event_names(cid);
        with_script_world(self, |events| {
            events.call_creature_hook(hook, Some(&names), args)
        })
    }

    pub(crate) fn script_event_names(&self, cid: CreatureId) -> Vec<String> {
        self.creatures
            .get(cid)
            .map_or_default(|k| k.script_event_names().to_vec())
    }

    /// Whether `cid` is in the world and alive: the question after a script.
    pub(crate) fn creature_lives(&self, cid: CreatureId) -> bool {
        self.creatures.contains_key(cid) && !self.creature_is_dead(cid)
    }

    /// `onAdvance(player, skill, oldLevel, newLevel)`, for every player (TFS
    /// `CreatureEvents::playerAdvance`). Skill 7 is magic, 8 is the level.
    pub(crate) fn script_on_advance(&mut self, cid: CreatureId, skill: i32, old: u32, new: u32) {
        if new <= old
            || !self.events.has_creature_hook(CreatureHook::Advance)
            || self.creatures.player(cid).is_none()
        {
            return;
        }
        let args = [
            creature_arg(cid),
            EventArg::int(skill),
            EventArg::int(old),
            EventArg::int(new),
        ];
        with_script_world(self, |events| {
            events.call_creature_hook(CreatureHook::Advance, None, &args)
        });
    }

    /// `onHealthChange` for a hit or a heal. `None` when no script saw it; the target may be
    /// gone afterwards.
    pub(crate) fn script_health_change(
        &mut self,
        attacker: Option<CreatureId>,
        target: CreatureId,
        damage: &CombatDamage,
        origin: HitOrigin,
    ) -> Option<CombatDamage> {
        if (damage.primary.1 == 0 && damage.secondary.1 == 0)
            || !self.has_creature_hook(CreatureHook::HealthChange, target)
        {
            return None;
        }
        let names = self.script_event_names(target);
        let to_script = |(kind, amount)| (combat_type_to_lua(kind), amount);
        let before = ScriptDamage {
            primary: to_script(damage.primary),
            secondary: to_script(damage.secondary),
        };
        let after = with_script_world(self, |events| {
            events.call_health_change(&names, target, attacker, before, origin as i32)
        });
        // Mana drain takes no hit points: it cannot be chosen here.
        let from_script = |(kind, amount), old| {
            let new = match combat_type_from_lua(kind) {
                CombatType::ManaDrain => old,
                new => new,
            };
            (new, amount)
        };
        Some(CombatDamage {
            primary: from_script(after.primary, damage.primary.0),
            secondary: from_script(after.secondary, damage.secondary.0),
        })
    }

    /// `onHealthChange` for a heal that does not go through the damage path. A script can make
    /// it nothing, but not a hit.
    pub(crate) fn script_heal(
        &mut self,
        healer: Option<CreatureId>,
        target: CreatureId,
        amount: i32,
    ) -> i32 {
        let heal = CombatDamage {
            primary: (CombatType::Healing, amount),
            secondary: (CombatType::Undefined, 0),
        };
        self.script_health_change(healer, target, &heal, HitOrigin::Spell)
            .map_or(amount, |d| d.primary.1.max(0))
    }

    /// `onPrepareDeath(creature, killer)`, asked when `damage` would kill `cid`. `false`: the
    /// hit does nothing (a script refused it, or `cid` is gone).
    pub(crate) fn script_allows_death(
        &mut self,
        cid: CreatureId,
        killer: Option<CreatureId>,
        damage: i32,
    ) -> bool {
        let lethal = self
            .creatures
            .get(cid)
            .is_some_and(|k| k.base().health > 0 && damage >= k.base().health);
        if !lethal || !self.has_creature_hook(CreatureHook::PrepareDeath, cid) {
            return true;
        }
        let args = [creature_arg(cid), opt_creature_arg(killer)];
        !self
            .run_creature_hook(CreatureHook::PrepareDeath, cid, &args)
            .refuses()
            && self.creature_lives(cid)
    }

    /// `onThink(creature, interval)` once a second, for players and monsters registered for it.
    pub(crate) fn script_tick_think(&mut self, interval_ms: u32) {
        if !self.events.has_creature_hook(CreatureHook::Think) {
            return;
        }
        for cid in self.creatures.list_order().to_vec() {
            if self.creature_lives(cid) {
                self.run_creature_hook(
                    CreatureHook::Think,
                    cid,
                    &[creature_arg(cid), EventArg::int(interval_ms)],
                );
            }
        }
    }

    /// `GlobalEvent` `onThink` and `onTime`, looked at once a second.
    pub(crate) fn script_tick_timed_events(&mut self) {
        if !self.events.has_timed_events() {
            return;
        }
        let now_ms = u64::from(self.clock.round_nr) * 1000;
        let local_seconds = self.clock.local_seconds();
        for name in self.events.due_timed_events(now_ms, local_seconds) {
            with_script_world(self, |events| events.run_timed_event(&name));
        }
    }

    /// `onHear(creature, speaker, words, type)` for each listener.
    pub(crate) fn script_on_hear(
        &mut self,
        hearers: &[CreatureId],
        speaker: CreatureId,
        text: &str,
        speak_type: u8,
    ) {
        if !self.has_callback(CallbackKind::Hear) {
            return;
        }
        for &hearer in hearers {
            if hearer == speaker || !self.creatures.contains_key(hearer) {
                continue;
            }
            if !self.creatures.contains_key(speaker) {
                return;
            }
            self.run_callback(
                CallbackKind::Hear,
                &[
                    creature_arg(hearer),
                    creature_arg(speaker),
                    EventArg::Text(text.to_owned()),
                    EventArg::int(speak_type),
                ],
            );
        }
    }

    /// `false` when a script refuses the new look of `cid`.
    pub(crate) fn script_allows_outfit(&mut self, cid: CreatureId, outfit: &Outfit) -> bool {
        if !self.has_callback(CallbackKind::ChangeOutfit) {
            return true;
        }
        let fields = vec![
            ("lookType", outfit.look_type),
            ("lookTypeEx", outfit.look_type_ex),
            ("lookHead", outfit.look_head),
            ("lookBody", outfit.look_body),
            ("lookLegs", outfit.look_legs),
            ("lookFeet", outfit.look_feet),
            ("lookAddons", outfit.look_addons),
            ("lookMount", 0),
        ];
        let args = [creature_arg(cid), EventArg::Outfit(fields)];
        !self
            .run_callback(CallbackKind::ChangeOutfit, &args)
            .refuses()
    }

    /// The look text after `onLook` / `onLookInTrade`: `None` when nothing is to be sent.
    /// `args` ends with the server's own text, the argument the scripts change.
    pub(crate) fn script_look_text(
        &mut self,
        kind: CallbackKind,
        args: &[EventArg],
        text: String,
    ) -> Option<String> {
        match self.run_callback(kind, args) {
            EventReply::Text(text) => (!text.is_empty()).then_some(text),
            EventReply::Bool(false) => None,
            _ => Some(text),
        }
    }

    /// `onMoveItem`: `Err` with the reason a script gave.
    pub(crate) fn script_on_move_item(
        &mut self,
        player: CreatureId,
        item: ItemId,
        count: u16,
        from: Cylinder,
        to: Cylinder,
    ) -> Result<(), ReturnValue> {
        if !self.has_callback(CallbackKind::MoveItem) {
            return Ok(());
        }
        let before = self.move_state(item, &to);
        let args = self.move_item_args(player, item, count, from, to);
        match self.run_callback(CallbackKind::MoveItem, &args) {
            EventReply::Number(n) => ReturnValue::from_script_int(n as i32).into_result()?,
            EventReply::Bool(false) => return Err(ReturnValue::NotPossible),
            _ => {}
        }
        // The move was checked before the script: go on only when it still fits.
        if self.creatures.contains_key(player) && self.move_state(item, &to) == before {
            Ok(())
        } else {
            Err(ReturnValue::NotPossible)
        }
    }

    /// `onItemMoved`, after the move.
    pub(crate) fn script_on_item_moved(
        &mut self,
        player: CreatureId,
        item: ItemId,
        count: u16,
        from: Cylinder,
        to: Cylinder,
    ) {
        if !self.has_callback(CallbackKind::ItemMoved) || !self.items.contains_key(item) {
            return;
        }
        let args = self.move_item_args(player, item, count, from, to);
        self.run_callback(CallbackKind::ItemMoved, &args);
    }

    fn move_item_args(
        &self,
        player: CreatureId,
        item: ItemId,
        count: u16,
        from: Cylinder,
        to: Cylinder,
    ) -> [EventArg; 7] {
        [
            creature_arg(player),
            item_arg(item),
            EventArg::int(count),
            EventArg::Position(self.client_position(player, from)),
            EventArg::Position(self.client_position(player, to)),
            cylinder_arg(from),
            cylinder_arg(to),
        ]
    }

    fn move_state(&self, item: ItemId, to: &Cylinder) -> MoveState {
        MoveState {
            item: self.items.get(item).map(|i| (i.count, i.parent)),
            destination: match to {
                Cylinder::Tile { pos } => self.map.get_tile(*pos).map(|t| {
                    let body = t.body();
                    body.ground_item
                        .into_iter()
                        .chain(body.top_items().iter().copied())
                        .chain(body.down_items().iter().copied())
                        .collect()
                }),
                Cylinder::Container { item_id, .. } => self
                    .container_registry
                    .get(*item_id)
                    .map(|c| c.items.clone()),
                Cylinder::Inventory { player_id, slot } => {
                    self.creatures.player(*player_id).map(|_| {
                        self.get_player_inventory_item(*player_id, *slot)
                            .into_iter()
                            .collect()
                    })
                }
            },
        }
    }

    /// The place as the client writes it (TFS passes the packet's own positions).
    fn client_position(&self, player: CreatureId, place: Cylinder) -> Position {
        match place {
            Cylinder::Tile { pos } => pos,
            Cylinder::Inventory { slot, .. } => {
                Position::new(CONTAINER_POSITION, u16::from(slot), 0)
            }
            Cylinder::Container { item_id, index } => {
                let window = self
                    .container_registry
                    .get_cid_for_container(player, item_id)
                    .unwrap_or(0);
                Position::new(
                    CONTAINER_POSITION,
                    CONTAINER_FLAG | u16::from(window),
                    u8::try_from(index).unwrap_or(0),
                )
            }
        }
    }
}

fn cylinder_arg(place: Cylinder) -> EventArg {
    match place {
        Cylinder::Tile { pos } => EventArg::Tile(pos),
        Cylinder::Container { item_id, .. } => item_arg(item_id),
        Cylinder::Inventory { player_id, .. } => creature_arg(player_id),
    }
}

#[cfg(test)]
#[path = "script_events_tests.rs"]
mod tests;
