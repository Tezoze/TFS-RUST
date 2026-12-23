//! The file each spell and step script was registered from.
//!
//! The server reads simple spell and teleport scripts at boot and runs a native version in
//! front of Lua (`spell_combat_compile.rs`, `aid_move_compile.rs`). That version must belong to
//! the file that has the spell or the action id, not to another file that lost it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::move_events::MoveEventKind;

#[derive(Debug, Default, Clone)]
pub struct ScriptFiles {
    /// By spell words as [`plain_words`] gives them, or `rune:<id>`.
    spells: HashMap<String, PathBuf>,
    /// `None` until step scripts are loaded.
    moves: Option<HashMap<(MoveEventKind, u16), PathBuf>>,
}

impl ScriptFiles {
    /// The last file of a spell has it. Returns the other file it takes the spell from.
    pub(crate) fn note_spell(&mut self, key: &str, file: &Path) -> Option<PathBuf> {
        let before = self.spells.insert(plain_words(key), file.to_path_buf());
        before.filter(|before| before != file)
    }

    /// The file that has this spell. `key`: the words, or `rune:<id>`.
    pub fn spell_file(&self, key: &str) -> Option<&Path> {
        self.spells.get(&plain_words(key)).map(PathBuf::as_path)
    }

    /// The first file of an action id has it.
    pub(crate) fn note_move(&mut self, kind: MoveEventKind, action_id: u16, file: &Path) {
        self.moves
            .get_or_insert_default()
            .entry((kind, action_id))
            .or_insert_with(|| file.to_path_buf());
    }

    pub(crate) fn forget_spells(&mut self) {
        self.spells.clear();
    }

    pub(crate) fn forget_moves(&mut self) {
        self.moves = Some(HashMap::new());
    }

    /// Whether `file` has this spell. Without loaded scripts every file has its own.
    pub(crate) fn has_spell(&self, key: &str, file: &Path) -> bool {
        let owner = self.spells.get(&plain_words(key));
        owner.is_none_or(|owner| owner == file)
    }

    /// As [`Self::has_spell`]. An action id that no loaded script registered has no file.
    pub(crate) fn has_move(&self, kind: MoveEventKind, action_id: u16, file: &Path) -> bool {
        self.moves.as_ref().is_none_or(|moves| {
            moves
                .get(&(kind, action_id))
                .is_some_and(|owner| owner == file)
        })
    }
}

pub(crate) fn rune_key(item_id: u16) -> String {
    format!("rune:{item_id}")
}

/// Spell words to compare: `Ex,ura, gran`, `ex,ura,gran` and `exura gran` are the same spell.
pub(crate) fn plain_words(words: &str) -> String {
    words.replace([',', ' '], "").to_ascii_lowercase()
}

/// Lua source with its comments blanked out. Text in quotes is left alone.
pub(crate) fn without_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    let mut quote = None;
    while let Some(c) = rest.chars().next() {
        if quote.is_none() && rest.starts_with("--") {
            let end = if rest.starts_with("--[[") {
                rest.find("]]").map(|i| i + 2)
            } else {
                rest.find('\n')
            };
            rest = &rest[end.unwrap_or(rest.len())..];
            continue;
        }
        match quote {
            Some(q) if c == q || c == '\n' => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            _ => {}
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_go_and_text_stays() {
        let source = "a = 1 -- one\n--[[ two\nlines ]]b = \"x -- y\" -- c";
        assert_eq!(without_comments(source), "a = 1 \nb = \"x -- y\" ");
    }
}
