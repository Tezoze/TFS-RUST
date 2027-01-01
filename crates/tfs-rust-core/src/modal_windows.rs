//! Dialogs a script shows a player (`ModalWindow`), and their answers (TFS
//! `Player::sendModalWindow`, `Game::playerAnswerModalWindow`).

use tfs_rust_common::script_event::{CreatureHook, EventArg};
use tfs_rust_lua::{ModalWindow, ScriptError, ScriptResult};

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::script_events::creature_arg;

/// What the client answers when a window has no choices, or none was picked.
const NO_CHOICE: u8 = 0xFF;

/// A window a player has not answered yet.
#[derive(Debug, Clone)]
pub(crate) struct OpenWindow {
    viewer: CreatureId,
    id: u32,
    buttons: Vec<u8>,
    choices: Vec<u8>,
}

impl GameWorld {
    pub(crate) fn player_send_modal_window_u64(
        &mut self,
        creature_u64: u64,
        window: &ModalWindow,
    ) -> ScriptResult<bool> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::PlayerNotFound)?;
        if !self.codec.caps().modal_windows {
            return Ok(false);
        }
        let Some(conn) = self.conn_for_creature(cid) else {
            return Ok(false);
        };
        let creatures = &self.creatures;
        self.modal_windows
            .retain(|w| creatures.get(w.viewer).is_some());
        if self
            .modal_windows
            .iter()
            .any(|w| w.viewer == cid && w.id == window.id)
        {
            return Ok(false);
        }
        let ids = |list: &[(String, u8)]| list.iter().map(|&(_, id)| id).collect();
        self.modal_windows.push(OpenWindow {
            viewer: cid,
            id: window.id,
            buttons: ids(&window.buttons),
            choices: ids(&window.choices),
        });
        let message = tfs_rust_net::outgoing_extra::send_modal_window(
            window.id,
            &window.title,
            &window.message,
            &window.buttons,
            &window.choices,
            window.default_escape,
            window.default_enter,
            window.priority,
        );
        self.enqueue_outgoing(conn, message.into_bytes());
        Ok(true)
    }

    /// Only a window that was sent is answered, once, and with what it offered.
    pub(crate) fn player_answer_modal_window(
        &mut self,
        cid: CreatureId,
        id: u32,
        button: u8,
        choice: u8,
    ) {
        let Some(at) = self
            .modal_windows
            .iter()
            .position(|w| w.viewer == cid && w.id == id)
        else {
            return;
        };
        let window = self.modal_windows.swap_remove(at);
        if !window.buttons.contains(&button)
            || (choice != NO_CHOICE && !window.choices.contains(&choice))
        {
            return;
        }
        let args = [
            creature_arg(cid),
            EventArg::int(id),
            EventArg::int(button),
            EventArg::int(choice),
        ];
        self.run_creature_hook(CreatureHook::ModalWindow, cid, &args);
    }
}
