//! Low-level death reset: a player with a vocation who dies down to level 5 or lower
//! (or with no maximum hit points left) starts over as a new character.
//! Corpus: `crplayer.cc:253-288` `TPlayer::~TPlayer` (ResetCharacter), `crplayer.cc:474-553`
//! `TPlayer::LoadData`, `map.cc:2574` `GetStartPosition`, `human.mon` Skills.

use std::collections::HashMap;

use tfs_rust_content::otbm::TownData;
use tfs_rust_db::player::PlayerSaveData;

/// 772 `QuestValues[500]` (`cr.hh:146`). The pack addresses quest values 1:1 as player
/// storage keys (NPC `QuestValue(n)`, blessings 101-105), so keys below this are quests.
const QUEST_VALUE_COUNT: u32 = 500;

/// Town whose temple is the 772 `NewbieStart` (`map.dat` `NewbieStart = [32097,32219,7]`,
/// the Rookgaard temple in the shipped map).
const NEWBIE_TOWN_NAME: &str = "Rookgaard";

/// `~TPlayer` reset test, after the death level loss (`crplayer.cc:253-259`). `reset_level` is
/// `death.resetLevel` of the formula file.
pub(crate) fn character_reset_due(
    reset_level: i32,
    stored_vocation: i32,
    level: i32,
    max_health: i32,
) -> bool {
    (stored_vocation != 0 && level <= reset_level) || max_health <= 0
}

/// Town used as the 772 newbie start (`GetStartPosition(..., true)`, `map.cc:2574`).
pub(crate) fn newbie_town(towns: &HashMap<u32, TownData>) -> Option<&TownData> {
    towns
        .values()
        .find(|t| t.name.eq_ignore_ascii_case(NEWBIE_TOWN_NAME))
}

/// Rewrite a death save for `ResetCharacter` (`crplayer.cc:261-288`).
///
/// - Profession → none; start and position → newbie start (home town and its temple here).
/// - `SpellList[]` → learned spells cleared.
/// - `QuestValues[]` → storage keys `0..500` cleared. Higher keys are pack-only (outfit
///   unlocks, achievements) and have no 772 quest value, so they stay.
/// - `Minimum[] = INT_MIN` makes `LoadData` keep every race default skill (`crplayer.cc:527-536`):
///   the `human.mon` values for level, magic level, hit points, mana, capacity, soul points,
///   food and the fighting skills.
/// - `CurrentOutfit = OriginalOutfit`: the saved look is already the original one; an illusion
///   is a condition, and the death save clears conditions.
pub(crate) fn apply_character_reset(data: &mut PlayerSaveData, newbie: Option<&TownData>) {
    let row = &mut data.player;
    row.vocation = 0;
    match newbie {
        Some(town) => {
            row.town_id = town.id as i32;
            row.posx = i32::from(town.temple_position.x);
            row.posy = i32::from(town.temple_position.y);
            row.posz = i32::from(town.temple_position.z);
        }
        None => tracing::warn!(
            player = row.name.as_str(),
            "no newbie town on the map; reset character keeps its home temple"
        ),
    }

    // human.mon: Level 1, MagicLevel 0, HitPoints 150, Mana 0, CarryStrength 400,
    // SoulPoints 100, Eating 0, fighting skills 10.
    row.level = 1;
    row.experience = 0;
    row.maglevel = 0;
    row.manaspent = 0;
    row.health = 150;
    row.healthmax = 150;
    row.mana = 0;
    row.manamax = 0;
    row.cap = 400;
    row.soul = 100;
    row.soul_cycle = 0;
    row.soul_count = 0;
    row.soul_max_count = 0;
    row.food_remaining = 0;
    for (level, tries) in [
        (&mut row.skill_fist, &mut row.skill_fist_tries),
        (&mut row.skill_club, &mut row.skill_club_tries),
        (&mut row.skill_sword, &mut row.skill_sword_tries),
        (&mut row.skill_axe, &mut row.skill_axe_tries),
        (&mut row.skill_dist, &mut row.skill_dist_tries),
        (&mut row.skill_shielding, &mut row.skill_shielding_tries),
        (&mut row.skill_fishing, &mut row.skill_fishing_tries),
    ] {
        *level = 10;
        *tries = 0;
    }
    // Blessings are quest values 101-105 in 772 (`crplayer.cc:343-348`).
    row.blessings = 0;

    data.spells.clear();
    data.storage.retain(|&(key, _)| key >= QUEST_VALUE_COUNT);
}

#[cfg(test)]
#[path = "death_character_reset_tests.rs"]
mod tests;
