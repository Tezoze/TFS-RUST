//! 7.72 `Collision` rules for a creature that steps onto a trapdoor, pitfall or trap
//! (`moveuse.cc` `CollisionEvent`, called at the end of `operate.cc` `Move`).
//!
//! `moveuse.dat`, "Teleporters Relative" and "Trap Damage":
//! - `:1423` `IsType (Obj1,293), IsCreature (Obj2) -> MoveTopRel(Obj1,[0,0,1]), Change(Obj1,294,0)`
//! - `:1451` `IsType (Obj1,475), IsCreature (Obj2) -> MoveTopRel(Obj1,[0,0,1]), Change(Obj1,476,0)`
//! - `:1470` `IsType (Obj1,1066), IsCreature (Obj2) -> MoveTopRel(Obj1,[0,0,1]), Change(Obj1,1067,0)`
//! - `:1507` `IsType (Obj1,2128), IsCreature (Obj2) -> Delete(Obj1)`
//! - `:1521` `IsType (Obj1,2145), IsCreature (Obj2) -> Change(Obj1,2146,0)`
//! - `:1522` `IsType (Obj1,2146), IsCreature (Obj2) -> Damage(Obj1,Obj2,1,60)`
//! - `:1523` `IsType (Obj1,2148), IsCreature (Obj2) -> Damage(Obj1,Obj2,1,60)`
//! - `:1527` `IsType (Obj1,3482), IsCreature (Obj2), !IsPeaceful (Obj2) -> Change(Obj1,3481,0), Damage(Obj1,Obj2,1,30)`
//! - `:1528` `IsType (Obj1,3482) -> Change(Obj1,3481,0), Effect(Obj1,3)`
//! - `:1529` `IsType (Obj1,3944), IsCreature (Obj2) -> Change(Obj1,3945,0), Damage(Obj1,Obj2,2,30)`
//!
//! `Obj1` is the object on the field and `Obj2` the creature that arrived. The plain
//! holes and stairs (`MoveTopRel` alone) are in `walk/floor_rules.rs`; an item landing on
//! a trap is `item_collision_772.rs`.

use tfs_rust_common::{ItemTypeId, Position};

use crate::event_dispatcher::TileMoveEventItem;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::refused::LogRefused;

/// `DamageType` bits of `Damage(Obj1, Obj2, DamageType, Damage)` (`enums.hh`).
const DAMAGE_PHYSICAL: i32 = 1;
const DAMAGE_POISON: i32 = 2;
const EFFECT_POFF: u8 = 3;

/// What a rule does once its type and `IsCreature` conditions hold.
#[derive(Clone, Copy)]
enum Rule {
    /// `MoveTopRel(Obj1,[0,0,1]), Change(Obj1, next, 0)`.
    Drop { next: u16 },
    /// `Delete(Obj1)`.
    Delete,
    /// `Change(Obj1, next, 0)`.
    Change { next: u16 },
    /// `Damage(Obj1, Obj2, kind, amount)`.
    Damage { kind: i32, amount: i32 },
    /// `Change(Obj1, next, 0), Damage(Obj1, Obj2, kind, amount)`.
    Snap { next: u16, kind: i32, amount: i32 },
    /// The bear trap: `Snap` for a creature that is not peaceful, else
    /// `Change(Obj1, next, 0), Effect(Obj1, 3)`.
    BearTrap { next: u16, amount: i32 },
}

fn rule_for(type_id: ItemTypeId) -> Option<Rule> {
    Some(match type_id.get() {
        293 => Rule::Drop { next: 294 },
        475 => Rule::Drop { next: 476 },
        1066 => Rule::Drop { next: 1067 },
        2128 => Rule::Delete,
        2145 => Rule::Change { next: 2146 },
        2146 | 2148 => Rule::Damage {
            kind: DAMAGE_PHYSICAL,
            amount: 60,
        },
        3482 => Rule::BearTrap {
            next: 3481,
            amount: 30,
        },
        3944 => Rule::Snap {
            next: 3945,
            kind: DAMAGE_POISON,
            amount: 30,
        },
        _ => return None,
    })
}

/// Run the collision rules of the field `at` for the creature `cid` that stepped onto it.
/// `CollisionEvent` tries the field's objects from the bank up and each object's first
/// matching rule runs.
pub(crate) fn on_creature_step(
    world: &mut GameWorld,
    cid: CreatureId,
    at: Position,
    step_in_items: &[TileMoveEventItem],
) {
    for entry in step_in_items {
        // The object may have changed or gone since the step was recorded.
        let Some(live_type) = world.items.get(entry.item_id).map(|i| i.item_type) else {
            continue;
        };
        let Some(rule) = rule_for(live_type) else {
            continue;
        };
        // A step script for the item id says what the item does.
        if world.events.has_creature_move_event(true, live_type, 0, 0) {
            continue;
        }
        if world.creatures.get(cid).is_none() {
            return;
        }
        match rule {
            Rule::Drop { next } => {
                let below = Position::new(at.x, at.y, at.z.saturating_add(1));
                crate::aid_move_events::native_do_relocate(world, at, below);
                change(world, entry.item_id, next);
            }
            Rule::Delete => {
                world.remove_item_count(entry.item_id, 1).log_refused();
            }
            Rule::Change { next } => change(world, entry.item_id, next),
            Rule::Damage { kind, amount } => {
                world.moveuse_damage_772(None, cid, kind, amount);
            }
            Rule::Snap { next, kind, amount } => {
                change(world, entry.item_id, next);
                world.moveuse_damage_772(None, cid, kind, amount);
            }
            Rule::BearTrap { next, amount } => {
                change(world, entry.item_id, next);
                if world.creature_is_peaceful(cid) {
                    world.broadcast_magic_effect(at, EFFECT_POFF);
                } else {
                    world.moveuse_damage_772(None, cid, DAMAGE_PHYSICAL, amount);
                }
            }
        }
    }
}

/// `Change(Obj1, next, 0)`: the new type, with its expiry started.
fn change(world: &mut GameWorld, item: ItemId, next: u16) {
    world
        .transform_item(item, ItemTypeId(next), -1)
        .log_refused();
    world.start_decay(item);
}
