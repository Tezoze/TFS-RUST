//! `/reload spells`: load the spells and runes again without a restart.
//!
//! All of them are swapped at once, or none: after a mistake in any file the old ones stay.
//! Learned spells are stored by name, and running conditions keep their own numbers.

use std::rc::Rc;
use std::sync::Arc;

use crate::game_world::GameWorld;
use crate::native_spell_combat::NativeSpellCombatRegistry;

/// `RELOAD_TYPE_SPELLS` (`tfs-rust-lua` constants).
pub(crate) const RELOAD_TYPE_SPELLS: i32 = 14;

impl GameWorld {
    /// Run `/reload spells`. Called with no script on the stack. Returns how many there are.
    pub(crate) fn spell_reload(&mut self) -> Result<usize, String> {
        let events = Rc::get_mut(&mut self.events).ok_or("event dispatcher is still in use")?;
        let loaded = events
            .reload_spells()
            .ok_or("this server has no spell scripts to reload")??;
        Arc::make_mut(&mut self.items_db).apply_rune_spell_defs(&loaded.registry);
        self.native_spell_combats = NativeSpellCombatRegistry::from_compiled(loaded.combats);
        self.spells = Arc::new(loaded.registry);
        Ok(self.spells.len())
    }
}
