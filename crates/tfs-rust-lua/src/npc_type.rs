//! Lua `NpcType(name)` builder — pending registration into `_pending_npcs`.
//!
//! Domain: TFS-style `NpcType` content API; callbacks are opaque ids in definitions
//! while `mlua::RegistryKey`s stay on [`crate::runtime::LuaRuntime`].
//!
//! 772: no Lua NPC types — metadata + Behaviour in `.npc` files (imported later).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use mlua::{Lua, RegistryKey, UserData, UserDataMethods, Value};

use tfs_rust_content::known_fields::FieldCheck;
use tfs_rust_content::npcs::{
    NpcDestination, NpcShopDefinition, NpcShopItem, NpcShopMessages, NpcVoice, PendingNpcDefinition,
};

use crate::npc_dialogue::NpcDialogueProgram;
use crate::script_watch::{self, ScriptType};

/// Pending NPC registration snapshot (UserData for `_pending_npcs`).
#[derive(Debug, Clone, Default)]
pub struct PendingNpc {
    pub def: PendingNpcDefinition,
}

impl UserData for PendingNpc {}

/// Builder returned by `NpcType(name)`.
#[derive(Clone)]
pub struct NpcTypeBuilder {
    pub pending: Rc<RefCell<PendingNpc>>,
    /// Named custom action callbacks captured before `:register()`.
    pub action_fns: Rc<RefCell<HashMap<String, RegistryKey>>>,
    /// Named custom predicate callbacks.
    pub predicate_fns: Rc<RefCell<HashMap<String, RegistryKey>>>,
    /// Lifecycle callbacks: think/appear/disappear/move/say.
    pub lifecycle_fns: Rc<RefCell<HashMap<String, RegistryKey>>>,
    /// Set by the first `:register()`; a second call is an error instead of an NPC
    /// registered again without its callbacks.
    pub registered: Rc<std::cell::Cell<bool>>,
}

/// Register `NpcType` constructor and metatable methods.
pub fn register_npc_type(lua: &Lua) -> Result<(), mlua::Error> {
    lua.register_userdata_type::<NpcTypeBuilder>(|_registry| {})?;
    lua.register_userdata_type::<PendingNpc>(|_registry| {})?;

    let ctor = lua.create_function(|lua, name: String| {
        if name.trim().is_empty() {
            return Err(mlua::Error::runtime("NpcType: name must not be empty"));
        }
        let file = script_watch::file(lua);
        let pending = Rc::new(RefCell::new(PendingNpc {
            def: PendingNpcDefinition {
                name,
                source_file: file,
                health_max: 100,
                ..Default::default()
            },
        }));
        script_watch::made(lua, ScriptType::NpcType, Rc::as_ptr(&pending) as usize);
        Ok(NpcTypeBuilder {
            pending,
            action_fns: Rc::new(RefCell::new(HashMap::new())),
            predicate_fns: Rc::new(RefCell::new(HashMap::new())),
            lifecycle_fns: Rc::new(RefCell::new(HashMap::new())),
            registered: Rc::new(std::cell::Cell::new(false)),
        })
    })?;
    lua.globals().set("NpcType", ctor)?;
    Ok(())
}

/// An optional table field: `nil` is `None`; a value of the wrong type or out of range
/// is an error instead of being silently ignored.
fn field<T: mlua::FromLua>(table: &mlua::Table, key: &str) -> mlua::Result<Option<T>> {
    match table.get::<Value>(key)? {
        Value::Nil => Ok(None),
        _ => table
            .get::<T>(key)
            .map(Some)
            .map_err(|e| mlua::Error::runtime(format!("NpcType: bad value for {key}: {e}"))),
    }
}

const LOOK_FIELDS: &[&str] = &[
    "lookType",
    "lookHead",
    "lookBody",
    "lookLegs",
    "lookFeet",
    "lookAddons",
    "lookTypeEx",
    "lookMount",
];
const DESTINATION_FIELDS: &[&str] = &["name", "x", "y", "z", "price", "premium", "level"];
const SHOP_FIELDS: &[&str] = &["items", "messages", "bag", "bagPrice"];
const SHOP_ITEM_FIELDS: &[&str] = &["id", "subType", "buy", "sell", "name", "container"];
const SHOP_MESSAGE_FIELDS: &[&str] = &[
    "noShop",
    "needMoney",
    "needSpace",
    "bought",
    "sold",
    "needItem",
];

impl NpcTypeBuilder {
    /// Log the fields of `table`, given to the method `place`, that the server does not know.
    fn warn_fields(&self, table: &mlua::Table, place: &str, known: &[&str]) {
        let mut check = FieldCheck::default();
        check.record(table, place, known);
        self.warn(check);
    }

    fn warn(&self, check: FieldCheck) {
        check.warn(&self.pending.borrow().def.source_file);
    }
}

impl UserData for NpcTypeBuilder {
    fn register(registry: &mut mlua::UserDataRegistry<Self>) {
        crate::class_registry::register_with_recording(registry, "NpcType");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("appearance", |_, this, table: mlua::Table| {
            this.warn_fields(&table, "appearance", LOOK_FIELDS);
            let mut def = this.pending.borrow_mut();
            let a = &mut def.def.appearance;
            if let Some(v) = field::<u16>(&table, "lookType")? {
                a.look_type = v;
            }
            if let Some(v) = field::<u8>(&table, "lookHead")? {
                a.look_head = v;
            }
            if let Some(v) = field::<u8>(&table, "lookBody")? {
                a.look_body = v;
            }
            if let Some(v) = field::<u8>(&table, "lookLegs")? {
                a.look_legs = v;
            }
            if let Some(v) = field::<u8>(&table, "lookFeet")? {
                a.look_feet = v;
            }
            if let Some(v) = field::<u8>(&table, "lookAddons")? {
                a.look_addons = v;
            }
            if let Some(v) = field::<u16>(&table, "lookTypeEx")? {
                a.look_type_ex = v;
            }
            if let Some(v) = field::<u16>(&table, "lookMount")? {
                a.look_mount = v;
            }
            Ok(true)
        });

        methods.add_method_mut("movement", |_, this, table: mlua::Table| {
            this.warn_fields(&table, "movement", &["radius", "speed"]);
            let mut def = this.pending.borrow_mut();
            let m = &mut def.def.movement;
            if let Some(v) = field::<u16>(&table, "radius")? {
                m.radius = v;
            }
            if let Some(v) = field::<u16>(&table, "speed")? {
                m.speed = v;
            }
            Ok(true)
        });

        methods.add_method_mut("health", |_, this, max: u32| {
            if max == 0 {
                return Err(mlua::Error::runtime("NpcType:health: must be at least 1"));
            }
            this.pending.borrow_mut().def.health_max = max;
            Ok(true)
        });

        methods.add_method_mut("speechBubble", |_, this, bubble: u8| {
            this.pending.borrow_mut().def.speech_bubble = bubble;
            Ok(true)
        });

        methods.add_method_mut("sex", |_, this, sex: u8| {
            this.pending.borrow_mut().def.sex = sex;
            Ok(true)
        });

        methods.add_method_mut("race", |_, this, race: u16| {
            this.pending.borrow_mut().def.race = race;
            Ok(true)
        });

        methods.add_method_mut("parameter", |_, this, (key, value): (String, String)| {
            this.pending.borrow_mut().def.parameters.insert(key, value);
            Ok(true)
        });

        methods.add_method_mut("voice", |_, this, table: mlua::Table| {
            this.warn_fields(&table, "voice", &["text", "interval", "chance"]);
            let text: String = table.get("text")?;
            let interval_ms: u32 = field(&table, "interval")?.unwrap_or(0);
            let chance: u32 = field(&table, "chance")?.unwrap_or(0);
            if text.is_empty() || interval_ms == 0 || !(1..=100).contains(&chance) {
                return Err(mlua::Error::runtime(format!(
                    "NpcType:voice: needs text, interval >= 1 and chance 1-100 (got {text:?}, {interval_ms}, {chance})"
                )));
            }
            this.pending.borrow_mut().def.voices.push(NpcVoice {
                text,
                interval_ms,
                chance,
            });
            Ok(true)
        });

        methods.add_method_mut("shop", |_, this, table: mlua::Table| {
            let mut check = FieldCheck::default();
            check.record(&table, "shop", SHOP_FIELDS);
            check.rows(&table, "shop", "items", SHOP_ITEM_FIELDS, &[]);
            check.child(&table, "shop", "messages", SHOP_MESSAGE_FIELDS);
            this.warn(check);
            this.pending.borrow_mut().def.shop = Some(parse_npc_shop(&table)?);
            Ok(true)
        });

        methods.add_method_mut("destinations", |_, this, table: mlua::Table| {
            let mut check = FieldCheck::default();
            check.list(&table, "destinations", DESTINATION_FIELDS, &[]);
            this.warn(check);
            let mut out = Vec::new();
            for pair in table.sequence_values::<mlua::Table>() {
                let row = pair?;
                out.push(NpcDestination {
                    name: row.get("name").unwrap_or_default(),
                    x: row.get("x").unwrap_or(0),
                    y: row.get("y").unwrap_or(0),
                    z: row.get("z").unwrap_or(0),
                    price: row.get("price").unwrap_or(0u32),
                    premium: row.get("premium").unwrap_or(false),
                    level: row.get("level").unwrap_or(0u32),
                });
            }
            this.pending.borrow_mut().def.destinations = out;
            Ok(true)
        });

        methods.add_method_mut("dialogue", |_, this, prog: mlua::AnyUserData| {
            let program = prog.borrow::<NpcDialogueProgram>()?.0.clone();
            this.pending.borrow_mut().def.dialogue = Some(program);
            Ok(true)
        });

        methods.add_method_mut(
            "onCustomAction",
            |lua, this, (name, func): (String, mlua::Function)| {
                if name.trim().is_empty() {
                    return Err(mlua::Error::runtime(
                        "onCustomAction: name must not be empty",
                    ));
                }
                let key = lua.create_registry_value(func)?;
                this.action_fns.borrow_mut().insert(name, key);
                Ok(true)
            },
        );

        methods.add_method_mut(
            "onCustomPredicate",
            |lua, this, (name, func): (String, mlua::Function)| {
                if name.trim().is_empty() {
                    return Err(mlua::Error::runtime(
                        "onCustomPredicate: name must not be empty",
                    ));
                }
                let key = lua.create_registry_value(func)?;
                this.predicate_fns.borrow_mut().insert(name, key);
                Ok(true)
            },
        );

        methods.add_method_mut("onThink", |lua, this, func: mlua::Function| {
            let key = lua.create_registry_value(func)?;
            this.lifecycle_fns.borrow_mut().insert("think".into(), key);
            Ok(true)
        });
        methods.add_method_mut("onAppear", |lua, this, func: mlua::Function| {
            let key = lua.create_registry_value(func)?;
            this.lifecycle_fns.borrow_mut().insert("appear".into(), key);
            Ok(true)
        });
        methods.add_method_mut("onDisappear", |lua, this, func: mlua::Function| {
            let key = lua.create_registry_value(func)?;
            this.lifecycle_fns
                .borrow_mut()
                .insert("disappear".into(), key);
            Ok(true)
        });
        methods.add_method_mut("onMove", |lua, this, func: mlua::Function| {
            let key = lua.create_registry_value(func)?;
            this.lifecycle_fns.borrow_mut().insert("move".into(), key);
            Ok(true)
        });
        methods.add_method_mut("onCreatureAppear", |lua, this, func: mlua::Function| {
            let key = lua.create_registry_value(func)?;
            this.lifecycle_fns
                .borrow_mut()
                .insert("creatureAppear".into(), key);
            Ok(true)
        });
        methods.add_method_mut("onCreatureDisappear", |lua, this, func: mlua::Function| {
            let key = lua.create_registry_value(func)?;
            this.lifecycle_fns
                .borrow_mut()
                .insert("creatureDisappear".into(), key);
            Ok(true)
        });
        methods.add_method_mut("onCreatureMove", |lua, this, func: mlua::Function| {
            let key = lua.create_registry_value(func)?;
            this.lifecycle_fns
                .borrow_mut()
                .insert("creatureMove".into(), key);
            Ok(true)
        });
        methods.add_method_mut("onSay", |lua, this, func: mlua::Function| {
            let key = lua.create_registry_value(func)?;
            this.lifecycle_fns.borrow_mut().insert("say".into(), key);
            Ok(true)
        });

        methods.add_method("register", |lua, this, ()| {
            if this.registered.replace(true) {
                return Err(mlua::Error::runtime(format!(
                    "NpcType:register: {:?} is already registered",
                    this.pending.borrow().def.name
                )));
            }
            script_watch::registered(lua, ScriptType::NpcType, Rc::as_ptr(&this.pending) as usize);
            let globals = lua.globals();
            let pending: mlua::Table = globals.get("_pending_npcs").map_err(|_| {
                mlua::Error::runtime(
                    "NpcType:register: _pending_npcs missing (call load_npc_definitions)",
                )
            })?;
            let idx = pending.len()? + 1;

            let snapshot = this.pending.borrow().clone();
            pending.set(idx, snapshot)?;

            // Parallel callback tables: idx → { name → function }
            let action_cbs: mlua::Table = globals
                .get("_pending_npc_action_callbacks")
                .map_err(|_| mlua::Error::runtime("_pending_npc_action_callbacks missing"))?;
            let pred_cbs: mlua::Table = globals
                .get("_pending_npc_predicate_callbacks")
                .map_err(|_| mlua::Error::runtime("_pending_npc_predicate_callbacks missing"))?;
            let life_cbs: mlua::Table = globals
                .get("_pending_npc_lifecycle_callbacks")
                .map_err(|_| mlua::Error::runtime("_pending_npc_lifecycle_callbacks missing"))?;

            let actions_map = lua.create_table()?;
            for (name, key) in this.action_fns.borrow_mut().drain() {
                let func: mlua::Function = lua.registry_value(&key)?;
                actions_map.set(name, func)?;
            }
            action_cbs.set(idx, actions_map)?;

            let preds_map = lua.create_table()?;
            for (name, key) in this.predicate_fns.borrow_mut().drain() {
                let func: mlua::Function = lua.registry_value(&key)?;
                preds_map.set(name, func)?;
            }
            pred_cbs.set(idx, preds_map)?;

            let life_map = lua.create_table()?;
            for (name, key) in this.lifecycle_fns.borrow_mut().drain() {
                let func: mlua::Function = lua.registry_value(&key)?;
                life_map.set(name, func)?;
            }
            life_cbs.set(idx, life_map)?;

            Ok(true)
        });
    }
}

fn parse_npc_shop(table: &mlua::Table) -> Result<NpcShopDefinition, mlua::Error> {
    let mut shop = NpcShopDefinition::default();
    if let Ok(items) = table.get::<mlua::Table>("items") {
        for pair in items.sequence_values::<mlua::Table>() {
            let row = pair?;
            let container: Option<u16> = row.get("container").ok();
            shop.items.push(NpcShopItem {
                item_id: row.get("id")?,
                subtype: row.get("subType").unwrap_or(0),
                buy_price: row.get("buy").unwrap_or(0u32),
                sell_price: row.get("sell").unwrap_or(0u32),
                name: row.get("name").unwrap_or_default(),
                container_id: container.filter(|id| *id != 0),
            });
        }
    }
    if let Ok(messages) = table.get::<mlua::Table>("messages") {
        let defaults = NpcShopMessages::default();
        shop.messages = NpcShopMessages {
            no_shop: messages.get("noShop").unwrap_or(defaults.no_shop),
            need_money: messages.get("needMoney").unwrap_or(defaults.need_money),
            need_space: messages.get("needSpace").unwrap_or(defaults.need_space),
            bought: messages.get("bought").unwrap_or(defaults.bought),
            sold: messages.get("sold").unwrap_or(defaults.sold),
            need_item: messages.get("needItem").unwrap_or(defaults.need_item),
        };
    }
    shop.bag_item_id = table.get("bag").unwrap_or(0u16);
    shop.bag_price = table.get("bagPrice").unwrap_or(0u32);
    Ok(shop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::npc_dialogue::register_npc_dialogue;

    fn setup() -> Lua {
        let lua = Lua::new();
        register_npc_dialogue(&lua).unwrap();
        register_npc_type(&lua).unwrap();
        lua.globals()
            .set("_pending_npcs", lua.create_table().unwrap())
            .unwrap();
        lua.globals()
            .set("_pending_npc_action_callbacks", lua.create_table().unwrap())
            .unwrap();
        lua.globals()
            .set(
                "_pending_npc_predicate_callbacks",
                lua.create_table().unwrap(),
            )
            .unwrap();
        lua.globals()
            .set(
                "_pending_npc_lifecycle_callbacks",
                lua.create_table().unwrap(),
            )
            .unwrap();
        lua
    }

    #[test]
    fn ctor_and_fluent_setters() {
        let lua = setup();
        let ud: mlua::AnyUserData = lua
            .load(
                r#"
                local npc = NpcType("Quentin")
                npc:appearance({ lookType = 57 })
                npc:movement({ radius = 4, speed = 10 })
                npc:health(150)
                return npc
                "#,
            )
            .eval()
            .unwrap();
        let b = ud.borrow::<NpcTypeBuilder>().unwrap();
        let d = &b.pending.borrow().def;
        assert_eq!(d.name, "Quentin");
        assert_eq!(d.appearance.look_type, 57);
        assert_eq!(d.movement.radius, 4);
        assert_eq!(d.movement.speed, 10);
        assert_eq!(d.health_max, 150);
    }

    #[test]
    fn setters_reject_bad_values() {
        let lua = setup();
        for bad in [
            r#"NpcType("A"):appearance({ lookHead = 300 })"#,
            r#"NpcType("A"):appearance({ lookType = "x" })"#,
            r#"NpcType("A"):movement({ speed = -1 })"#,
            r#"NpcType("A"):health(0)"#,
            r#"NpcType("A"):voice({ text = "Hi", interval = 0, chance = 10 })"#,
            r#"NpcType("A"):voice({ text = "Hi", interval = 5000, chance = 150 })"#,
        ] {
            assert!(lua.load(bad).exec().is_err(), "{bad} should fail");
        }
        lua.load(r#"NpcType("A"):voice({ text = "Hi", interval = 5000, chance = 10 })"#)
            .exec()
            .expect("valid voice");
    }

    #[test]
    fn register_twice_is_an_error() {
        let lua = setup();
        let err = lua
            .load(r#"local npc = NpcType("Twice"); npc:register(); npc:register()"#)
            .exec()
            .unwrap_err()
            .to_string();
        assert!(err.contains("already registered"), "{err}");
    }

    #[test]
    fn register_pushes_pending() {
        let lua = setup();
        lua.load(
            r#"
            local npc = NpcType("Guard")
            npc:dialogue(NpcDialogue({
                policy = "queued_single_focus",
                rules = {
                    {
                        when = { { situation = "address" }, { words = { "hi$" } } },
                        actions = { { say = "Halt!" } }
                    }
                }
            }))
            npc:register()
            "#,
        )
        .exec()
        .unwrap();
        let pending: mlua::Table = lua.globals().get("_pending_npcs").unwrap();
        assert_eq!(pending.len().unwrap(), 1);
        let ud: mlua::AnyUserData = pending.get(1).unwrap();
        let p = ud.borrow::<PendingNpc>().unwrap();
        assert_eq!(p.def.name, "Guard");
        assert!(p.def.dialogue.is_some());
    }
}
