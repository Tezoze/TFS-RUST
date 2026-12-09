//! 772 NPC `Profession(n)` numbers → TFS vocation ids.
//!
//! `.npc` scripts pass the decompile's profession numbers (`enums.hh`):
//! `PROFESSION_KNIGHT` 1, `PROFESSION_PALADIN` 2, `PROFESSION_SORCERER` 3,
//! `PROFESSION_DRUID` 4, and `PROFESSION_PROMOTION` 10, which `TPlayer::SetProfession`
//! (`crplayer.cc`) turns into the promoted form of the current profession. Rust keeps
//! TFS vocation ids (`vocations.xml`: 1 sorcerer, 2 druid, 3 paladin, 4 knight, +4 promoted),
//! so the NPC action converts before it sets the vocation.

use tfs_rust_content::vocations::VocationDatabase;

/// `PROFESSION_PROMOTION` (`enums.hh`).
const PROFESSION_PROMOTION: i32 = 10;

/// The TFS vocation id a 772 `Profession(profession)` gives a player whose vocation is
/// `current`. `None` when 7.72 would leave the profession unchanged.
pub(crate) fn vocation_for_profession_772(
    vocations: &VocationDatabase,
    current: i32,
    profession: i32,
) -> Option<i32> {
    match profession {
        1 => Some(4),
        2 => Some(3),
        3 => Some(1),
        4 => Some(2),
        PROFESSION_PROMOTION => vocations.promoted_id(current),
        _ => None,
    }
}
