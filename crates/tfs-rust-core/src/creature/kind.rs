//! Runtime creature discriminant.
// C++ reference: `dynamic_cast` between `Player` / `Monster` / `Npc`.

use crate::creature::monster::Monster;
use crate::creature::npc::Npc;
use crate::creature::player::Player;
use tfs_rust_common::Position;

#[derive(Debug)]
// `Player` is the largest variant, but boxing it would add indirection to the hottest
// creature-access path. Entity storage is intentionally contiguous / no-indirection
// (see steering: tfs-entity-storage). Keep inline.
#[allow(clippy::large_enum_variant)]
pub enum CreatureKind {
    Player(Player),
    Monster(Monster),
    Npc(Npc),
}

impl CreatureKind {
    pub fn position(&self) -> Position {
        self.base().position
    }

    pub fn set_position(&mut self, pos: Position) {
        self.base_mut().position = pos;
    }

    pub fn base(&self) -> &crate::creature::base::CreatureBase {
        match self {
            Self::Player(p) => &p.base,
            Self::Monster(m) => &m.base,
            Self::Npc(n) => &n.base,
        }
    }

    pub fn base_mut(&mut self) -> &mut crate::creature::base::CreatureBase {
        match self {
            Self::Player(p) => &mut p.base,
            Self::Monster(m) => &mut m.base,
            Self::Npc(n) => &mut n.base,
        }
    }

    /// Names from `creature:registerEvent` (an NPC has `onThink` and others of its own).
    pub fn script_event_names(&self) -> &[String] {
        match self {
            Self::Player(p) => p.registered_creature_events.as_slice(),
            Self::Monster(m) => m.registered_creature_events.as_slice(),
            Self::Npc(_) => &[],
        }
    }

    pub fn is_summon(&self) -> bool {
        self.base().is_summon()
    }
}
