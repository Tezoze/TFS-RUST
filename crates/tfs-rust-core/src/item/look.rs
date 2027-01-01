//! Client item look text.
//!
//! Pack surface: TFS `Item::getDescription` (`src/item.cpp` ~939–1574).
//! 772 observable: name, Arm/Atk/Def/Range, charges, weight — no `showattributes`
//! (speed / skills / magic level) and no absorb-% list (`ice`/`holy`/`death` are later-era).

use tfs_rust_common::Position;
use tfs_rust_common::enums::Skill;
use tfs_rust_content::item_abilities::{
    COMBAT_ABSORB_COUNT, STAT_MAGICPOINTS, STAT_MAXHITPOINTS, STAT_MAXMANAPOINTS,
};
use tfs_rust_content::otb::ItemType;

use crate::item::Item;

// `WeaponType_t` — `src/const.h`
const WEAPON_NONE: u8 = 0;
const WEAPON_DISTANCE: u8 = 5;
const WEAPON_AMMO: u8 = 7;

/// GM/God look extras — TFS `default_onLook.lua` Item ID / Action ID / Unique ID + XYZ.
/// Catalog key and client id are the same value, so only ItemID is shown.
/// UniqueID is the OTBM `ATTR_UNIQUE_ID` used by movements/actions (`uid` in the map editor).
pub fn format_gm_item_look_suffix(
    item_type: tfs_rust_common::ItemTypeId,
    action_id: u16,
    unique_id: u16,
    pos: Position,
) -> String {
    format!(
        "ItemID: {item_type} | ActionID: {action_id} | UniqueID: {unique_id} | XYZ: {} {} {}",
        pos.x, pos.y, pos.z
    )
}

/// `Game::playerLookAt` look distance — `game.cpp` ~3177–3185.
pub fn look_distance_tfs(player_pos: Position, thing_pos: Position) -> i32 {
    let dx = (i32::from(player_pos.x) - i32::from(thing_pos.x)).abs();
    let dy = (i32::from(player_pos.y) - i32::from(thing_pos.y)).abs();
    let mut d = std::cmp::max(dx, dy);
    if player_pos.z != thing_pos.z {
        d += 15;
    }
    d
}

/// A weight in hundredths of an oz as text: "85.00" (7.72 `Look`, TFS
/// `Item::getWeightDescription`), or "85.0" with `one_decimal`
/// (`MechanicsProfile::old_item_text`). No weight in the 7.72 `objects.srv` has a second digit
/// other than 0, so the short form loses nothing.
pub(crate) fn format_weight_oz(weight: u32, one_decimal: bool) -> String {
    if one_decimal {
        return format!("{}.{}", weight / 100, weight % 100 / 10);
    }
    format!("{}.{:02}", weight / 100, weight % 100)
}

fn weight_description_line(it: &ItemType, total_weight_hundredths: u32, count: u16) -> String {
    let they = it.stackable() && count > 1 && it.show_count;
    let prefix = if they { "They weigh " } else { "It weighs " };
    format!(
        "{}{} oz.",
        prefix,
        format_weight_oz(total_weight_hundredths, false)
    )
}

/// `ItemType::getPluralName` — `src/items.h` ~268–286.
fn type_plural_name(it: &ItemType) -> String {
    it.get_plural_name()
}

/// `Item::getPluralName` — `src/item.h` ~960–965.
fn item_plural_name(item: &Item, it: &ItemType) -> String {
    if let Some(p) = item
        .attributes
        .as_deref()
        .and_then(|a| a.get_plural_name_str())
    {
        return p.to_string();
    }
    type_plural_name(it)
}

/// `Item::getNameDescription` — `src/item.cpp` ~1582–1615.
pub fn item_get_name_description_cpp(item: &Item, it: &ItemType, add_article: bool) -> String {
    let sub_type = i32::from(item.count.max(1));
    if it.stackable() && sub_type > 1 {
        let mut s = String::new();
        if it.show_count {
            s.push_str(&format!("{sub_type} "));
        }
        s.push_str(&item_plural_name(item, it));
        return s;
    }

    let name = item
        .attributes
        .as_deref()
        .and_then(|a| a.get_name_str())
        .unwrap_or(it.name.as_str());
    if name.is_empty() {
        return if add_article {
            format!("an item of type {}", it.id)
        } else {
            format!("item of type {}", it.id)
        };
    }

    let mut s = String::new();
    if add_article {
        let art = item
            .attributes
            .as_deref()
            .and_then(|a| a.get_article_str())
            .filter(|a| !a.is_empty())
            .unwrap_or(it.article.as_str());
        if !art.is_empty() {
            s.push_str(art);
            s.push(' ');
        }
    }
    s.push_str(name);
    s
}

#[inline]
fn eff_attack(item: &Item, it: &ItemType) -> i32 {
    item.attributes
        .as_deref()
        .and_then(|a| a.get_attack())
        .unwrap_or(it.attack)
}

#[inline]
fn eff_defense(item: &Item, it: &ItemType) -> i32 {
    item.attributes
        .as_deref()
        .and_then(|a| a.get_defense())
        .unwrap_or(it.defense)
}

#[inline]
fn eff_extra_defense(item: &Item, it: &ItemType) -> i32 {
    item.attributes
        .as_deref()
        .and_then(|a| a.get_extra_defense())
        .unwrap_or(it.extra_defense)
}

#[inline]
fn eff_attack_speed(item: &Item, it: &ItemType) -> u32 {
    let v = item
        .attributes
        .as_deref()
        .map_or(0, |a| a.get_attack_speed());
    if v != 0 { v } else { it.attack_speed }
}

#[inline]
fn eff_shoot_range(item: &Item, it: &ItemType) -> i32 {
    item.attributes
        .as_deref()
        .and_then(|a| a.get_shoot_range_attr())
        .unwrap_or(it.shoot_range)
}

#[inline]
fn eff_hit_chance(item: &Item, it: &ItemType) -> i32 {
    item.attributes
        .as_deref()
        .and_then(|a| a.get_hit_chance_attr())
        .unwrap_or_else(|| i32::from(it.hit_chance))
}

#[inline]
fn eff_armor(item: &Item, it: &ItemType) -> i32 {
    item.attributes
        .as_deref()
        .and_then(|a| a.get_armor())
        .unwrap_or(it.armor)
}

/// Ranged weapon with ammunition type — `item.cpp` ~1006–1027.
fn weapon_suffix_distance_ammo(item: &Item, it: &ItemType, classic_look: bool) -> Option<String> {
    let range = eff_shoot_range(item, it).max(0);
    let attack = eff_attack(item, it);
    let hit = eff_hit_chance(item, it);
    let mut inner = format!("Range:{range}");
    if attack != 0 {
        use std::fmt::Write;
        let _ = write!(inner, ", Atk{attack:+}");
    }
    if !classic_look && hit != 0 {
        use std::fmt::Write;
        let _ = write!(inner, ", Hit%{hit:+}");
    }
    Some(format!(" ({inner})"))
}

/// Melee / distance-without-ammo / wand (non-ammo) — `item.cpp` ~1028–1074 (no `abilities` block).
fn weapon_suffix_non_ammo(item: &Item, it: &ItemType, classic_look: bool) -> Option<String> {
    let attack = eff_attack(item, it);
    let defense = eff_defense(item, it);
    let extra = if classic_look {
        0
    } else {
        eff_extra_defense(item, it)
    };
    let atk_spd = if classic_look {
        0
    } else {
        eff_attack_speed(item, it)
    };

    let mut parts: Vec<String> = Vec::new();
    if attack != 0 {
        parts.push(format!("Atk:{attack}"));
    }
    if atk_spd != 0 {
        parts.push(format!("Atk Spd:{:.1}s", f64::from(atk_spd) / 1000.0));
    }
    if defense != 0 || extra != 0 {
        let mut d = format!("Def:{defense}");
        if extra != 0 {
            use std::fmt::Write;
            let _ = write!(d, " {extra:+}");
        }
        parts.push(d);
    }
    if parts.is_empty() {
        None
    } else {
        Some(format!(" ({})", parts.join(", ")))
    }
}

/// 7.72 `Look` (`operate.cc:1359-1370`): `WEAPON` (melee) and `THROW` objects show
/// " (Atk:a Def:d)" with both values even when 0, a `SHIELD` " (Def:d)". Bows, wands and
/// ammunition show nothing. The 8.0 defense modifier follows the defense, "Def:18 +1"
/// (TibiaWiki "Defense Modifier" rev 128990, 2007-11); 7.72 items have none.
/// `old_item_text`: a shield shows its attack too, " (Atk:0 Def:d)".
fn weapon_suffix_classic(item: &Item, it: &ItemType, old_item_text: bool) -> Option<String> {
    use crate::inventory::{WEAPON_AXE, WEAPON_CLUB, WEAPON_SHIELD, WEAPON_SWORD};
    let melee = matches!(it.weapon_type, WEAPON_SWORD | WEAPON_CLUB | WEAPON_AXE);
    let throw = it.weapon_type == WEAPON_DISTANCE && it.ammo_type == 0;
    let shield = it.weapon_type == WEAPON_SHIELD;
    if melee || throw || (shield && old_item_text) {
        let attack = eff_attack(item, it);
        let defense = eff_defense(item, it);
        match eff_extra_defense(item, it) {
            0 => Some(format!(" (Atk:{attack} Def:{defense})")),
            extra => Some(format!(" (Atk:{attack} Def:{defense} {extra:+})")),
        }
    } else if shield {
        Some(format!(" (Def:{})", eff_defense(item, it)))
    } else {
        None
    }
}

fn weapon_suffix(
    item: &Item,
    it: &ItemType,
    classic_look: bool,
    old_item_text: bool,
) -> Option<String> {
    if it.weapon_type == WEAPON_NONE {
        return None;
    }
    if classic_look {
        return weapon_suffix_classic(item, it, old_item_text);
    }
    if it.weapon_type == WEAPON_AMMO {
        return None;
    }
    if it.weapon_type == WEAPON_DISTANCE && it.ammo_type != 0 {
        weapon_suffix_distance_ammo(item, it, classic_look)
    } else {
        weapon_suffix_non_ammo(item, it, classic_look)
    }
}

/// C++ `combatTypeToIndex` order — display name for `abilities.absorbPercent[i]` in look text.
pub(crate) fn combat_absorb_display_name(i: usize) -> &'static str {
    match i {
        0 => "physical",
        1 => "energy",
        2 => "earth",
        3 => "fire",
        4 => "undefined",
        5 => "life drain",
        6 => "mana drain",
        7 => "healing",
        8 => "drown",
        9 => "ice",
        10 => "holy",
        11 => "death",
        _ => "unknown",
    }
}

/// Non-weapon suffix: `Arm`, then (TFS only) `showAttributes` + absorb %.
/// 772 look keeps Arm; speed / skills / protection % are later-era dump.
fn stats_and_abilities_suffix(item: &Item, it: &ItemType, classic_look: bool) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    let armor = eff_armor(item, it);
    if armor != 0 {
        parts.push(format!("Arm:{armor}"));
    }

    if !classic_look {
        let ab = &it.abilities;
        if it.show_attributes {
            let ml = ab.stats[STAT_MAGICPOINTS];
            if ml != 0 {
                parts.push(format!("magic level {ml:+}"));
            }
            let hp = ab.stats[STAT_MAXHITPOINTS];
            if hp != 0 {
                parts.push(format!("hit points {hp:+}"));
            }
            let mana = ab.stats[STAT_MAXMANAPOINTS];
            if mana != 0 {
                parts.push(format!("mana {mana:+}"));
            }

            let skill_parts: [(Skill, &str); 7] = [
                (Skill::Sword, "sword fighting"),
                (Skill::Club, "club fighting"),
                (Skill::Axe, "axe fighting"),
                (Skill::Distance, "distance fighting"),
                (Skill::Shield, "shielding"),
                (Skill::Fist, "fist fighting"),
                (Skill::Fishing, "fishing"),
            ];
            for (sk, label) in skill_parts {
                let v = ab.skills[sk as usize];
                if v != 0 {
                    parts.push(format!("{label} {v:+}"));
                }
            }

            if ab.speed != 0 {
                parts.push(format!("speed {:+}", ab.speed));
            }
        }

        for (i, &pct) in ab
            .absorb_percent
            .iter()
            .enumerate()
            .take(COMBAT_ABSORB_COUNT)
        {
            if pct != 0 {
                parts.push(format!(
                    "protection {} {:+}%",
                    combat_absorb_display_name(i),
                    pct
                ));
            }
        }
    }

    if parts.is_empty() {
        None
    } else {
        Some(format!(" ({})", parts.join(", ")))
    }
}

fn pluralize_vocation_name(name: &str) -> String {
    if name.ends_with('s') {
        name.to_string()
    } else {
        format!("{name}s")
    }
}

/// Join vocation names like C++ `Item::getDescription` — `item.cpp` ~1400+.
pub(crate) fn vocation_list(names: &[String]) -> String {
    let pluralized: Vec<String> = names.iter().map(|n| pluralize_vocation_name(n)).collect();
    match pluralized.len() {
        0 => "players".to_string(),
        1 => pluralized[0].clone(),
        2 => format!("{} and {}", pluralized[0], pluralized[1]),
        _ => {
            let (last, rest) = pluralized.split_last().expect("len checked");
            format!("{}, and {}", rest.join(", "), last)
        }
    }
}

/// Fluid-container look arm — TFS `item.cpp` ~1407–1413 / TVP `item.cpp` ~1026–1031.
/// `fluid_type_name` is `items[subType].name` when `sub_type > 0`.
fn fluid_container_suffix(sub_type: u16, fluid_type_name: Option<&str>) -> String {
    if sub_type > 0 {
        let name = fluid_type_name
            .filter(|n| !n.is_empty())
            .unwrap_or("unknown");
        format!(" of {name}")
    } else {
        ". It is empty".to_string()
    }
}

/// Splash look arm — TFS `item.cpp` ~1414–1421.
fn splash_suffix(sub_type: u16, fluid_type_name: Option<&str>) -> String {
    let name = if sub_type > 0 {
        fluid_type_name
            .filter(|n| !n.is_empty())
            .unwrap_or("unknown")
    } else {
        "unknown"
    };
    format!(" of {name}")
}

/// `(Vol:N)` for containers — `item.cpp` ~1367–1379.
fn container_volume_suffix(
    item: &Item,
    it: &ItemType,
    hydrated_capacity: Option<u32>,
) -> Option<String> {
    let is_container_type = it.group == ItemType::GROUP_CONTAINER;
    if !is_container_type && hydrated_capacity.is_none() {
        return None;
    }
    if item
        .attributes
        .as_deref()
        .is_some_and(|a| a.has_unique_id())
    {
        return None;
    }
    let volume = hydrated_capacity.unwrap_or_else(|| {
        if is_container_type {
            u32::from(it.max_items)
        } else {
            0
        }
    });
    if volume == 0 {
        None
    } else {
        Some(format!(" (Vol:{volume})"))
    }
}

/// 7.72 `Look` `RESTRICTLEVEL` / `RESTRICTPROFESSION` (`operate.cc:1395-1419`), at any
/// distance: ".\nIt can only be wielded by sorcerers of level 7 or higher". Professions
/// are listed from players without vocation down to knights, joined the way 7.72 joins
/// them ("sorcerers and druids"); promoted names in the item data are not listed.
///
/// From 8.0 (`wield_properly`) the line reads "It can only be wielded properly by ...":
/// TibiaWiki as of 8.60 quotes it for weapons (Diamond Sceptre rev 281962, Dragonbone
/// Staff rev 292715, Dreaded Cleaver rev 304439), shields (Shield of Corruption rev
/// 321369) and armor (Speed Set rev 311498, "knights and paladins of level 100").
fn classic_restrict_suffix(it: &ItemType, wield_properly: bool) -> String {
    const PROFESSIONS: [(&str, &str); 5] = [
        ("knight", "knights"),
        ("paladin", "paladins"),
        ("sorcerer", "sorcerers"),
        ("druid", "druids"),
        ("none", "players without vocation"),
    ];
    if it.min_req_level == 0 && it.voc_equip_names.is_empty() {
        return String::new();
    }
    let mut list = String::new();
    let mut count = 0;
    for (name, plural) in PROFESSIONS.iter().rev() {
        if !it
            .voc_equip_names
            .iter()
            .any(|v| v.eq_ignore_ascii_case(name))
        {
            continue;
        }
        let tail = match count {
            0 => String::new(),
            1 => format!(" and {list}"),
            _ => format!(", {list}"),
        };
        list = format!("{plural}{tail}");
        count += 1;
    }
    if count == 0 {
        list = "players".to_string();
    }
    let properly = if wield_properly { " properly" } else { "" };
    let mut out = format!(".\nIt can only be wielded{properly} by {list}");
    if it.min_req_level > 0 {
        out.push_str(&format!(" of level {} or higher", it.min_req_level));
    }
    out
}

fn append_equip_requirements(s: &mut String, it: &ItemType) {
    if it.min_req_level > 0 || !it.voc_equip_names.is_empty() {
        let voc_part = if it.voc_equip_names.is_empty() {
            "players".to_string()
        } else {
            vocation_list(&it.voc_equip_names)
        };
        let mut req = format!("\nIt can only be wielded properly by {voc_part}");
        if it.min_req_level > 0 {
            use std::fmt::Write;
            let _ = write!(req, " of level {} or higher", it.min_req_level);
        }
        req.push('.');
        s.push_str(&req);
    }
    if it.min_req_magic_level > 0 {
        use std::fmt::Write;
        let _ = write!(
            s,
            "\nIt can only be used properly by players of magic level {} or higher.",
            it.min_req_magic_level
        );
    }
}

/// Rune look vocation names — C++ `Item::getDescription` rune arm (`item.cpp` ~960–985).
/// Empty → `"players"`. Names lowercased + pluralized like C++ `asLowerCaseString` + `'s'`.
fn build_rune_vocation_list(names: &[String]) -> String {
    let pluralized: Vec<String> = names
        .iter()
        .map(|n| pluralize_vocation_name(&n.to_ascii_lowercase()))
        .collect();
    match pluralized.len() {
        0 => "players".to_string(),
        1 => pluralized[0].clone(),
        2 => format!("{} and {}", pluralized[0], pluralized[1]),
        _ => {
            let (last, rest) = pluralized.split_last().expect("len checked");
            format!("{} and {}", rest.join(", "), last)
        }
    }
}

/// C++ `Item::getDescription` allowDistRead arm — `item.cpp` ~1422–1449.
/// Ids 7369–7371 (paper messages) are handled later; excluded here like C++.
fn allow_dist_read_suffix(item: &Item, it: &ItemType, look_distance: i32) -> Option<String> {
    if !it.allow_dist_read() || (it.id >= 7369 && it.id <= 7371) {
        return None;
    }
    let mut s = String::from(".\n");
    if look_distance > 4 {
        s.push_str("You are too far away to read it");
        return Some(s);
    }
    let text = item.text();
    if text.is_empty() {
        s.push_str("Nothing is written on it");
        return Some(s);
    }
    let writer = item.attributes.as_deref().map_or("", |a| a.get_writer());
    if !writer.is_empty() {
        s.push_str(writer);
        s.push_str(" wrote");
        let date = item.attributes.as_deref().map_or(0, |a| a.get_date());
        if date != 0 {
            s.push_str(" on ");
            s.push_str(&format_date_short(date));
        }
        s.push_str(": ");
    } else {
        s.push_str("You read: ");
    }
    s.push_str(text);
    Some(s)
}

/// 7.72 `Look` TEXT arm (`operate.c`), after weight and description, for an object read
/// from a distance (`FontSize > 1`, here `allowDistRead`): "Nothing is written on it.",
/// "<Editor> has written: <text>", "You read: <text>", or "You are too far away to read
/// it." beyond the font size (4 for the stock signs and blackboards). `hide_last_editor`
/// always says "You read".
fn classic_text_suffix(
    item: &Item,
    it: &ItemType,
    look_distance: i32,
    hide_last_editor: bool,
) -> String {
    if !it.allow_dist_read() {
        return String::new();
    }
    let text = item.text();
    if text.is_empty() {
        return "\nNothing is written on it.".to_string();
    }
    if look_distance > 4 {
        return "\nYou are too far away to read it.".to_string();
    }
    let writer = item.writer();
    if writer.is_empty() || hide_last_editor {
        format!("\nYou read: {text}")
    } else {
        format!("\n{writer} has written: {text}")
    }
}

/// C++ `formatDateShort` — `tools.cpp:362` (`strftime` `%d %b %Y`).
fn format_date_short(unix_secs: i64) -> String {
    use std::time::{Duration, UNIX_EPOCH};
    let Some(instant) = UNIX_EPOCH.checked_add(Duration::from_secs(unix_secs.max(0) as u64)) else {
        return String::new();
    };
    let dt: chrono::DateTime<chrono::Local> = instant.into();
    dt.format("%d %b %Y").to_string()
}

/// 7.72 `Look` rune arm (`operate.cc:1406-1418`): `GetMagicItemDescription` gives the
/// spell words and the spell's `RuneLevel`, then ` for magic level N` (left out at 0),
/// `. It's an "<words>"-spell` and the `CHARGES` as ` (Nx)`. No vocation or level text.
/// A rune's count mirrors its charges here. `old_item_text` leaves out the word "magic".
fn classic_rune_suffix(it: &ItemType, item: &Item, old_item_text: bool) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    if it.rune_mag_level > 0 {
        let magic = if old_item_text { "" } else { "magic " };
        let _ = write!(s, " for {magic}level {}", it.rune_mag_level);
    }
    let _ = write!(
        s,
        ". It's an \"{}\"-spell ({}x)",
        it.rune_spell_name, item.count
    );
    s
}

/// C++ `Item::getDescription` rune branch — `item.cpp` ~951–1003.
/// Requires `it.rune_level` / `it.rune_mag_level` patched at rune `spell:register()`.
fn rune_description_suffix(it: &ItemType, item: &Item, vocations: &[String]) -> Option<String> {
    if !it.is_rune() || (it.rune_level <= 0 && it.rune_mag_level <= 0) {
        return None;
    }
    let sub_type = i32::from(item.count.max(1));
    let pronoun = if it.stackable() && sub_type > 1 {
        "They"
    } else {
        "It"
    };
    let mut s = format!(
        " (\"{}\"). {} can only be used by {}",
        it.rune_spell_name,
        pronoun,
        build_rune_vocation_list(vocations)
    );
    s.push_str(" with");
    if it.rune_level > 0 {
        use std::fmt::Write;
        let _ = write!(s, " level {}", it.rune_level);
    }
    if it.rune_mag_level > 0 {
        if it.rune_level > 0 {
            s.push_str(" and");
        }
        use std::fmt::Write;
        let _ = write!(s, " magic level {}", it.rune_mag_level);
    }
    s.push_str(" or higher");
    Some(s)
}

/// Full `Item::getDescription(it, lookDistance, item, subType)`.
///
/// `rune_vocations`: vocation names from the registered `RuneSpell` (`None` / empty →
/// `"players"` in the rune arm). Non-rune items ignore this.
///
/// `show_duration_ms`: remaining duration for `showduration` look text (`None` = no duration attr →
/// "brand-new" when `it.show_duration`). Callers pass scheduler remaining when `DecayState::True`.
///
/// `fluid_type_name`: `items[subType].name` for fluid containers / splashes (`None` →
/// `"unknown"` when filled). Non-fluid items ignore this.
/// TFS 1.4.2 look text used by the unit tests. Live look goes through `item_look_description`.
#[cfg(test)]
pub fn item_get_description_cpp(
    item: &Item,
    it: &ItemType,
    total_weight_hundredths: u32,
    look_distance: i32,
    hydrated_container_capacity: Option<u32>,
    show_duration_ms: Option<i32>,
    rune_vocations: Option<&[String]>,
    fluid_type_name: Option<&str>,
) -> String {
    item_look_description(
        item,
        it,
        total_weight_hundredths,
        look_distance,
        hydrated_container_capacity,
        show_duration_ms,
        rune_vocations,
        fluid_type_name,
        false,
    )
}

/// Full look string. `classic_look` is 772: Arm/Atk/Def/Range only — no speed, skills, or absorb %.
/// Live look goes through `item_look_description_with`.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn item_look_description(
    item: &Item,
    it: &ItemType,
    total_weight_hundredths: u32,
    look_distance: i32,
    hydrated_container_capacity: Option<u32>,
    show_duration_ms: Option<i32>,
    rune_vocations: Option<&[String]>,
    fluid_type_name: Option<&str>,
    classic_look: bool,
) -> String {
    item_look_description_with(
        item,
        it,
        total_weight_hundredths,
        look_distance,
        hydrated_container_capacity,
        show_duration_ms,
        rune_vocations,
        fluid_type_name,
        classic_look,
        LookWording::default(),
    )
}

/// Wording of a classic look that depends on the rules version.
#[derive(Debug, Clone, Copy, Default)]
pub struct LookWording {
    /// The 8.0 weapon level rule: "It can only be wielded properly by knights of level 55 or
    /// higher", since below the level the item is still used, only not properly.
    pub wield_properly: bool,
    /// `MechanicsProfile::old_item_text`.
    pub old_item_text: bool,
    /// `MechanicsProfile::hide_last_editor`.
    pub hide_last_editor: bool,
}

impl LookWording {
    pub fn of(profile: &crate::formulas::MechanicsProfile) -> Self {
        Self {
            wield_properly: profile.weapon_under_level_percent > 0,
            old_item_text: profile.old_item_text,
            hide_last_editor: profile.hide_last_editor,
        }
    }
}

/// The full look string in the wording of the rules version.
#[allow(clippy::too_many_arguments)]
pub fn item_look_description_with(
    item: &Item,
    it: &ItemType,
    total_weight_hundredths: u32,
    look_distance: i32,
    hydrated_container_capacity: Option<u32>,
    show_duration_ms: Option<i32>,
    rune_vocations: Option<&[String]>,
    fluid_type_name: Option<&str>,
    classic_look: bool,
    wording: LookWording,
) -> String {
    // 7.72 `GetName`: the type's name with its article through `Plural` with the amount
    // of a cumulative object (`info.c:28-51`).
    let classic_name = classic_look
        .then(|| item_get_name_description_cpp(&Item::new_single(item.item_type), it, true));
    let mut s = match &classic_name {
        Some(single) if it.stackable() && item.count > 1 => {
            super::look_772::plural(single, i32::from(item.count))
        }
        _ => item_get_name_description_cpp(item, it, true),
    };

    let mut allow_dist_read_emitted = false;
    if classic_look && it.is_rune() {
        s.push_str(&classic_rune_suffix(it, item, wording.old_item_text));
    } else if let Some(rune_sfx) = rune_description_suffix(it, item, rune_vocations.unwrap_or(&[]))
    {
        s.push_str(&rune_sfx);
    } else if it.weapon_type != WEAPON_NONE {
        if let Some(w) = weapon_suffix(item, it, classic_look, wording.old_item_text) {
            s.push_str(&w);
        }
    } else if let Some(st) = stats_and_abilities_suffix(item, it, classic_look) {
        s.push_str(&st);
    } else if let Some(vol) = container_volume_suffix(item, it, hydrated_container_capacity) {
        s.push_str(&vol);
    } else if it.is_fluid_container() {
        // C++ `item.cpp` ~1407–1413 — before allowDistRead / after abilities.
        let sub = item.get_sub_type(it);
        s.push_str(&fluid_container_suffix(sub, fluid_type_name));
    } else if it.is_splash() {
        let sub = item.get_sub_type(it);
        s.push_str(&splash_suffix(sub, fluid_type_name));
    } else if classic_look {
        // 7.72 reads the text after the weight and description (`classic_text_suffix`).
    } else if let Some(adr) = allow_dist_read_suffix(item, it, look_distance) {
        s.push_str(&adr);
        allow_dist_read_emitted = true;
    }

    // 7.72 `KEY`: the number always shows, four digits wide (`operate.c` `Look`).
    if classic_look && it.is_key() {
        s.push_str(&format!(" (Key:{:04})", super::look_772::key_number(item)));
    }

    if it.show_charges {
        let charges = item.attributes.as_deref().map_or(0, |a| a.get_charges());
        if charges > 0 {
            let plural = if charges == 1 { "" } else { "s" };
            s.push_str(&format!(" that has {charges} charge{plural} left"));
        }
    }

    // TFS `item.cpp` ~1463–1498 — `it.showDuration`.
    if it.show_duration && classic_look {
        s.push_str(&super::look_772::energy_left_suffix(show_duration_ms));
    } else if it.show_duration {
        match show_duration_ms {
            Some(ms) => {
                s.push_str(" that will expire in ");
                s.push_str(&format_duration_remaining(ms.max(0) as u32 / 1000));
            }
            None => s.push_str(" that is brand-new"),
        }
    }

    // `item.cpp` ~1500–1509 — skip trailing '.' when allowDistRead already printed
    // `.\nYou read: …` with non-empty text (period was included in that branch).
    if classic_look {
        s.push_str(&classic_restrict_suffix(it, wording.wield_properly));
        // 7.72 `operate.c` look: `BED` with a `TEXTSTRING` names the sleeper.
        if it.is_bed() && !item.text().is_empty() {
            s.push_str(&format!(". {} is sleeping there", item.text()));
        }
    }
    let skip_period = allow_dist_read_emitted && !item.text().is_empty();
    if !skip_period {
        s.push('.');
    }

    // Paper messages 7369–7371 — `item.cpp` ~1564–1571 (text after weight/desc).
    let paper_msg = it.allow_dist_read() && (7369..=7371).contains(&it.id);

    // 772 `operate.cc:2120-2129`: weight when in range 1, `TAKE`, and `GetWeight > 0`.
    // `corpsetype` rows with XML weight still show oz if OTB omitted `FLAG_PICKUPABLE`.
    if look_distance <= 1
        && total_weight_hundredths != 0
        && (it.takeable() || it.xml_attributes.contains_key("corpsetype"))
    {
        s.push('\n');
        match &classic_name {
            // "They weigh" needs a countable name too (`operate.c` `Look`).
            Some(single) => {
                let they =
                    it.stackable() && item.count > 1 && super::look_772::is_countable(single);
                s.push_str(if they { "They weigh " } else { "It weighs " });
                s.push_str(&format_weight_oz(
                    total_weight_hundredths,
                    wording.old_item_text,
                ));
                s.push_str(" oz.");
            }
            None => s.push_str(&weight_description_line(
                it,
                total_weight_hundredths,
                item.count.max(1),
            )),
        }
    }

    if look_distance <= 1 && !classic_look {
        append_equip_requirements(&mut s, it);
    }

    if item
        .attributes
        .as_deref()
        .is_some_and(|a| a.has_description())
        && !item
            .attributes
            .as_deref()
            .expect("has desc")
            .get_description()
            .is_empty()
    {
        s.push('\n');
        s.push_str(item.attributes.as_deref().unwrap().get_description());
    } else if look_distance <= 1 && !it.description.is_empty() {
        s.push('\n');
        s.push_str(&it.description);
    }

    if classic_look {
        s.push_str(&classic_text_suffix(
            item,
            it,
            look_distance,
            wording.hide_last_editor,
        ));
    }

    // C++ `item.cpp` ~1564–1571 — paper message text after description.
    if paper_msg {
        let text = item.text();
        if !text.is_empty() {
            s.push('\n');
            s.push_str(text);
        }
    }

    s
}

/// 772 and 800 look omit TFS `showattributes` / absorb-% dumps (`ice`/`holy`/`death`).
pub fn classic_item_look(codec: &tfs_rust_net::Codec) -> bool {
    !matches!(codec, tfs_rust_net::Codec::V1098(_))
}

/// Format remaining seconds for showduration look text (`item.cpp` ~1466–1494).
fn format_duration_remaining(duration_sec: u32) -> String {
    if duration_sec >= 86400 {
        let days = duration_sec / 86400;
        let hours = (duration_sec % 86400) / 3600;
        let mut s = format!("{} day{}", days, if days != 1 { "s" } else { "" });
        if hours > 0 {
            s.push_str(&format!(
                " and {} hour{}",
                hours,
                if hours != 1 { "s" } else { "" }
            ));
        }
        s
    } else if duration_sec >= 3600 {
        let hours = duration_sec / 3600;
        let minutes = (duration_sec % 3600) / 60;
        let mut s = format!("{} hour{}", hours, if hours != 1 { "s" } else { "" });
        if minutes > 0 {
            s.push_str(&format!(
                " and {} minute{}",
                minutes,
                if minutes != 1 { "s" } else { "" }
            ));
        }
        s
    } else if duration_sec >= 60 {
        let minutes = duration_sec / 60;
        let seconds = duration_sec % 60;
        let mut s = format!("{} minute{}", minutes, if minutes != 1 { "s" } else { "" });
        if seconds > 0 {
            s.push_str(&format!(
                " and {} second{}",
                seconds,
                if seconds != 1 { "s" } else { "" }
            ));
        }
        s
    } else {
        format!(
            "{} second{}",
            duration_sec,
            if duration_sec != 1 { "s" } else { "" }
        )
    }
}

#[cfg(test)]
#[path = "item_look_tests.rs"]
mod tests;
