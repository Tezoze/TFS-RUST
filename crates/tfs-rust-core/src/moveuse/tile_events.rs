//! `CollisionEvent` and `SeparationEvent` (`moveuse.cc:2289-2470`): an object arriving on or
//! leaving a map field hands its `Collision` / `Separation` rules to the generated item rules.
//!
//! Both run two passes over the field's objects in chain order: first the moving object's
//! own rules against each other object (`Obj1` = the mover), then each other object's rules
//! against the mover (`Obj2` = the mover). They stop as soon as the mover is gone. Teleport
//! fields are native elsewhere; a creature leaving an open level/quest door closes it here
//! (`moveuse.cc:2327`) and that ends the pass. Depot switch floors are native too
//! (`stepping_tiles.rs`, owner's choice over one rule per depot tile).

use tfs_rust_common::Position;
use tfs_rust_lua::moveuse::{MoveUseKind, MoveUseObject, MoveUseObjects};

use super::MoveUseThing;
use crate::game_world::GameWorld;

thread_local! {
    /// Objects whose separation is running, so a rule moving them does not repeat it.
    static SEPARATING: std::cell::RefCell<Vec<MoveUseThing>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

impl GameWorld {
    /// `CollisionEvent(Obj, Dest)` for `thing`, which has just arrived on `pos`.
    pub(crate) fn mu_collision_event(&mut self, thing: MoveUseThing, pos: Position) {
        self.mu_field_event(MoveUseKind::Collision, thing, pos);
    }

    /// `SeparationEvent(Obj, Start)` for `thing`, which is about to leave `pos`. A rule that
    /// moves or deletes `thing` itself leaves the field again; that inner leave runs no
    /// second separation (7.72 calls it once, before the object goes).
    pub(crate) fn mu_separation_event(&mut self, thing: MoveUseThing, pos: Position) {
        if SEPARATING.with(|s| s.borrow().contains(&thing)) {
            return;
        }
        SEPARATING.with(|s| s.borrow_mut().push(thing));
        self.mu_field_event(MoveUseKind::Separation, thing, pos);
        SEPARATING.with(|s| s.borrow_mut().retain(|&t| t != thing));
    }

    fn mu_field_event(&mut self, kind: MoveUseKind, thing: MoveUseThing, pos: Position) {
        let thing_type = self.mu_type(thing);
        let own_rules = self.events.has_moveuse(kind, thing_type);
        let chain = self.mu_tile_chain(pos);
        let any_rules = own_rules
            || chain.iter().any(|&h| {
                h != thing
                    && (self.events.has_moveuse(kind, self.mu_type(h))
                        || (kind == MoveUseKind::Separation && self.mu_is_open_door(h))
                        || self.mu_is_depot_switch(h))
            });
        if !any_rules {
            return;
        }
        if own_rules {
            for &help in &chain {
                if help == thing || !self.mu_exists(help) {
                    continue;
                }
                self.mu_handle_event(kind, thing_type, thing, help);
                if !self.mu_exists(thing) {
                    return;
                }
            }
        }
        for &help in &chain {
            if help == thing || !self.mu_exists(help) {
                continue;
            }
            if let (MoveUseThing::Creature(cid), MoveUseThing::Item(item)) = (thing, help) {
                if kind == MoveUseKind::Separation
                    && crate::doors::close_on_separation(self, cid, item)
                {
                    break;
                }
                let depot_switch = match kind {
                    MoveUseKind::Collision => {
                        crate::stepping_tiles::depot_switch_collision(self, cid, item)
                    }
                    MoveUseKind::Separation => {
                        crate::stepping_tiles::depot_switch_separation(self, cid, item)
                    }
                    _ => false,
                };
                if depot_switch {
                    continue;
                }
            }
            let help_type = self.mu_type(help);
            if self.events.has_moveuse(kind, help_type) {
                self.mu_handle_event(kind, help_type, help, thing);
            }
            if !self.mu_exists(thing) {
                return;
            }
        }
    }

    fn mu_is_open_door(&self, thing: MoveUseThing) -> bool {
        let MoveUseThing::Item(item_id) = thing else {
            return false;
        };
        self.items.get(item_id).is_some_and(|i| {
            self.door_ids.open_level.contains(&i.item_type)
                || self.door_ids.open_quest.contains(&i.item_type)
        })
    }

    fn mu_is_depot_switch(&self, thing: MoveUseThing) -> bool {
        let MoveUseThing::Item(item_id) = thing else {
            return false;
        };
        self.items
            .get(item_id)
            .is_some_and(|i| crate::stepping_tiles::is_depot_switch_type(self, i.item_type))
    }

    fn mu_exists(&self, thing: MoveUseThing) -> bool {
        self.mu_resolve(thing.to_object()).is_some()
    }

    /// `HandleEvent(EventType, NONE, Obj1, Obj2)` (`moveuse.cc:1494`).
    fn mu_handle_event(
        &mut self,
        kind: MoveUseKind,
        type_id: u16,
        obj1: MoveUseThing,
        obj2: MoveUseThing,
    ) {
        let objects = MoveUseObjects {
            user: MoveUseObject::None,
            obj1: obj1.to_object(),
            obj2: obj2.to_object(),
            temp: MoveUseObject::None,
        };
        let _ = crate::lua::lend::with_script_world(self, |events| {
            events.dispatch_moveuse(kind, type_id, objects)
        });
    }
}
