//! 772 NPC `Profession(n)` numbers → TFS vocation ids.
//!
//! `.npc` scripts pass the decompile's profession numbers (`enums.hh`):
//! `PROFESSION_KNIGHT` 1, `PROFESSION_PALADIN` 2, `PROFESSION_SORCERER` 3,
//! `PROFESSION_DRUID` 4, and `PROFESSION_PROMOTION` 10, which `TPlayer::SetProfession`
//! (`crplayer.cc`) turns into the promoted form of the current profession. Rust keeps
//! TFS vocation ids (`vocations.xml`: 1 sorcerer, 2 druid, 3 paladin, 4 knight, +4 promoted),
//! so the NPC action converts before it sets the vocation.

use tfs_rust_content::vocations::VocationRegistry;

/// `PROFESSION_PROMOTION` (`enums.hh`).
const PROFESSION_PROMOTION: i32 = 10;

/// The TFS vocation id a 772 `Profession(profession)` gives a player whose vocation is
/// `current`. `None` when 7.72 would leave the profession unchanged.
pub(crate) fn vocation_for_profession_772(
    vocations: &VocationRegistry,
    current: i32,
    profession: i32,
) -> Option<i32> {
    // A first profession only goes to a player without one (`crplayer.cc:1044-1047`);
    // promotion needs a profession that is not yet promoted (`:1013-1022`).
    if profession == PROFESSION_PROMOTION {
        return if current == 0 {
            None
        } else {
            vocations.promoted_id(current)
        };
    }
    if current != 0 {
        return None;
    }
    match profession {
        1 => Some(4),
        2 => Some(3),
        3 => Some(1),
        4 => Some(2),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> VocationRegistry {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/defs/vocations.lua");
        VocationRegistry::load(&path).expect("vocations.lua")
    }

    #[test]
    fn first_profession_maps_772_numbers() {
        let v = registry();
        assert_eq!(vocation_for_profession_772(&v, 0, 1), Some(4));
        assert_eq!(vocation_for_profession_772(&v, 0, 2), Some(3));
        assert_eq!(vocation_for_profession_772(&v, 0, 3), Some(1));
        assert_eq!(vocation_for_profession_772(&v, 0, 4), Some(2));
        assert_eq!(vocation_for_profession_772(&v, 4, 3), None);
    }

    #[test]
    fn promotion_needs_an_unpromoted_profession() {
        let v = registry();
        assert_eq!(vocation_for_profession_772(&v, 4, 10), Some(8));
        assert_eq!(vocation_for_profession_772(&v, 1, 10), Some(5));
        assert_eq!(vocation_for_profession_772(&v, 8, 10), None);
        assert_eq!(vocation_for_profession_772(&v, 0, 10), None);
    }
}
