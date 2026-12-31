//! `ModalWindow` userdata: a dialog of the 9.6 and later clients with buttons and choices.
//!
//! C++ reference: `luascript.cpp` `luaModalWindow*` (TFS 1.4.2). The answer comes back as
//! `CreatureEvent` `onModalWindow(player, id, buttonId, choiceId)`.

use mlua::{AnyUserData, UserData, UserDataMethods};

use crate::context::CreatureRef;

/// What a button or choice id of 255 means to the client: none.
const NONE: u8 = 0xFF;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModalWindow {
    pub id: u32,
    pub title: String,
    pub message: String,
    pub buttons: Vec<(String, u8)>,
    pub choices: Vec<(String, u8)>,
    pub default_enter: u8,
    pub default_escape: u8,
    /// Shown before anything else.
    pub priority: bool,
}

impl ModalWindow {
    pub fn new(id: u32, title: String, message: String) -> Self {
        Self {
            id,
            title,
            message,
            buttons: Vec::new(),
            choices: Vec::new(),
            default_enter: NONE,
            default_escape: NONE,
            priority: false,
        }
    }
}

pub fn register_modal_window_constructor(lua: &mlua::Lua) -> Result<(), mlua::Error> {
    lua.register_userdata_type::<ModalWindow>(|_registry| {})?;
    let new = lua.create_function(|lua, (id, title, message): (u32, String, String)| {
        lua.create_userdata(ModalWindow::new(id, title, message))
    })?;
    crate::class_registry::register_class(lua, "ModalWindow", Some(new))?;
    Ok(())
}

impl UserData for ModalWindow {
    fn register(registry: &mut mlua::UserDataRegistry<Self>) {
        crate::class_registry::register_with_recording(registry, "ModalWindow");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("getId", |_, this, ()| Ok(this.id));
        methods.add_method("getTitle", |_, this, ()| Ok(this.title.clone()));
        methods.add_method("getMessage", |_, this, ()| Ok(this.message.clone()));
        methods.add_method_mut("setTitle", |_, this, text: String| {
            this.title = text;
            Ok(true)
        });
        methods.add_method_mut("setMessage", |_, this, text: String| {
            this.message = text;
            Ok(true)
        });
        methods.add_method("getButtonCount", |_, this, ()| Ok(this.buttons.len()));
        methods.add_method("getChoiceCount", |_, this, ()| Ok(this.choices.len()));
        methods.add_method_mut("addButton", |_, this, (id, text): (u8, String)| {
            this.buttons.push((text, id));
            Ok(true)
        });
        methods.add_method_mut("addChoice", |_, this, (id, text): (u8, String)| {
            this.choices.push((text, id));
            Ok(true)
        });
        methods.add_method(
            "getDefaultEnterButton",
            |_, this, ()| Ok(this.default_enter),
        );
        methods.add_method_mut("setDefaultEnterButton", |_, this, id: u8| {
            this.default_enter = id;
            Ok(true)
        });
        methods.add_method("getDefaultEscapeButton", |_, this, ()| {
            Ok(this.default_escape)
        });
        methods.add_method_mut("setDefaultEscapeButton", |_, this, id: u8| {
            this.default_escape = id;
            Ok(true)
        });
        methods.add_method("hasPriority", |_, this, ()| Ok(this.priority));
        methods.add_method_mut("setPriority", |_, this, priority: bool| {
            this.priority = priority;
            Ok(true)
        });
        // `sendToPlayer(player)`: false when the client has no such window, or the player has
        // one with this id open already.
        methods.add_method("sendToPlayer", |_, this, player: AnyUserData| {
            let player = player.borrow::<CreatureRef>()?.0;
            crate::lua_mutation::call_lua_send_modal_window(player, this)
                .map_err(mlua::Error::runtime)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_builds_a_window() {
        let lua = mlua::Lua::new();
        register_modal_window_constructor(&lua).expect("register");
        let window: AnyUserData = lua
            .load(
                r#"
                local w = ModalWindow(7, "Title", "Text")
                w:addButton(1, "Ok") w:addButton(2, "Cancel") w:addChoice(9, "First")
                w:setDefaultEnterButton(1) w:setDefaultEscapeButton(2)
                return w
                "#,
            )
            .eval()
            .expect("window");
        let w = window.borrow::<ModalWindow>().expect("a ModalWindow");
        assert_eq!((w.id, w.default_enter, w.default_escape), (7, 1, 2));
        assert_eq!(w.buttons, [("Ok".into(), 1), ("Cancel".into(), 2)]);
        assert_eq!(w.choices, [("First".into(), 9)]);
    }
}
