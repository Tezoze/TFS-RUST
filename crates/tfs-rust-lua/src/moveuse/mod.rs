//! Item rules: `moveuse.dat` rules as Lua (`data/scripts/item_rules/`, global `ItemRules`).
//!
//! 7.72 keeps its map and quest mechanics in `moveuse.dat`: rules of the form
//! `Event, Condition, ... -> Action, ...`, tried in file order by `HandleEvent`
//! (`moveuse.cc:1494-1533`). The generator (`gen-item-rules`) writes each rule as a Lua
//! call such as
//!
//! ```lua
//! ItemRules.use(2772, function(e)
//!     return e:isPosition(OBJ1, 33290, 31715, 12) and e:isObjectThere(33295, 31677, 15, 1791)
//! end, function(e)
//!     e:change(OBJ1, 2773, 0)
//! end)
//! ```
//!
//! [`rules`] keeps the registered rules per event and first type and runs them the way
//! `HandleEvent` does. [`event`] is the `e` object: one method per `CheckCondition` and
//! `ExecuteAction` case, each backed by a native port in `tfs-rust-core` through
//! [`crate::ScriptHost::moveuse_condition`] / [`crate::ScriptHost::moveuse_action`].

mod event;
mod rules;
mod types;

pub use event::ItemRuleEvent;
pub use rules::{
    MOVEUSE_MAX_RECURSION, MoveUseRules, clear_moveuse_rules, dispatch_moveuse, has_moveuse_rules,
    load_moveuse_scripts, register_moveuse_globals,
};
pub use types::{
    MoveUseAction, MoveUseCompare, MoveUseCondition, MoveUseKind, MoveUseObject, MoveUseObjects,
    MoveUseRef,
};
