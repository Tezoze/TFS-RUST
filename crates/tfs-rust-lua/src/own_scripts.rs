//! Own scripts against the server's native copies.
//!
//! The server reads simple spell and teleport scripts at boot and runs a native version in
//! front of Lua (`spell_combat_compile.rs`, `aid_move_compile.rs`). A script in an operator's own
//! folder always runs as it is written: it gets no native version, and what it registers takes
//! the native version of a shipped script away. Otherwise the own script would never run.

use std::collections::HashSet;

use crate::move_events::MoveEventKind;

/// What own scripts registered. Empty without own folders.
#[derive(Debug, Default, Clone)]
pub struct OwnScripts {
    /// Spell words as [`plain_words`] gives them, or `rune:<id>`.
    spells: HashSet<String>,
    moves: HashSet<(MoveEventKind, u16)>,
}

impl OwnScripts {
    pub fn note_spell(&mut self, key: &str) {
        self.spells.insert(plain_words(key));
    }

    pub(crate) fn note_move(&mut self, kind: MoveEventKind, action_id: u16) {
        self.moves.insert((kind, action_id));
    }

    /// Whether an own script registered the spell with these words, or the rune `rune:<id>`.
    pub fn has_spell(&self, key: &str) -> bool {
        !self.spells.is_empty() && self.spells.contains(&plain_words(key))
    }

    pub fn has_rune(&self, item_id: u16) -> bool {
        !self.spells.is_empty() && self.spells.contains(&format!("rune:{item_id}"))
    }

    pub(crate) fn has_move(&self, kind: MoveEventKind, action_id: u16) -> bool {
        self.moves.contains(&(kind, action_id))
    }
}

/// Spell words to compare: `Ex,ura, gran`, `ex,ura,gran` and `exura gran` are the same spell.
pub(crate) fn plain_words(words: &str) -> String {
    words.replace([',', ' '], "").to_ascii_lowercase()
}
