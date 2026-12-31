//! The lines about an item in the Market's "Details" (TFS `ProtocolGame::sendMarketDetail`).
//! Their order is fixed; the client puts a title before each that is not empty.

use tfs_rust_common::enums::Skill;
use tfs_rust_content::item_abilities::{STAT_MAGICPOINTS, combat_absorb_index};
use tfs_rust_content::otb::ItemType;

use crate::inventory::{
    SLOTP_TWO_HAND, WEAPON_AMMO, WEAPON_AXE, WEAPON_CLUB, WEAPON_DISTANCE, WEAPON_SHIELD,
    WEAPON_SWORD, WEAPON_WAND,
};
use crate::item::look::{combat_absorb_display_name, format_weight_oz, vocation_list};

const SKILLS: [(Skill, &str); 7] = [
    (Skill::Fist, "fist fighting"),
    (Skill::Club, "club fighting"),
    (Skill::Sword, "sword fighting"),
    (Skill::Axe, "axe fighting"),
    (Skill::Distance, "distance fighting"),
    (Skill::Shield, "shielding"),
    (Skill::Fishing, "fishing"),
];

fn number(n: i64) -> String {
    if n == 0 { String::new() } else { n.to_string() }
}

pub(crate) fn lines(it: &ItemType) -> [String; 15] {
    [
        number(it.armor.into()),
        attack(it),
        if it.is_container() {
            number(it.max_items.into())
        } else {
            String::new()
        },
        match (it.defense, it.extra_defense) {
            (0, _) => String::new(),
            (defense, 0) => defense.to_string(),
            (defense, extra) => format!("{defense} {extra:+}"),
        },
        it.description.trim_end_matches('.').to_string(),
        if it.decay_time == 0 {
            String::new()
        } else {
            format!("{} seconds", it.decay_time)
        },
        protection(it),
        number(it.min_req_level.into()),
        number(it.min_req_magic_level.into()),
        if it.voc_equip_names.is_empty() {
            String::new()
        } else {
            vocation_list(&it.voc_equip_names)
        },
        it.rune_spell_name.clone(),
        boosts(it),
        number(it.charges.into()),
        weapon(it),
        if it.weight == 0 {
            String::new()
        } else {
            format!("{} oz", format_weight_oz(it.weight, false))
        },
    ]
}

fn attack(it: &ItemType) -> String {
    let element = it
        .abilities
        .element_type
        .filter(|_| it.abilities.element_damage != 0);
    match element {
        Some(element) if it.attack != 0 => format!(
            "{} physical {:+} {}",
            it.attack,
            it.abilities.element_damage,
            combat_absorb_display_name(combat_absorb_index(element))
        ),
        _ => number(it.attack.into()),
    }
}

fn protection(it: &ItemType) -> String {
    let parts: Vec<String> = it
        .abilities
        .absorb_percent
        .iter()
        .enumerate()
        .filter(|&(_, &percent)| percent != 0)
        .map(|(i, percent)| format!("{} {percent:+}%", combat_absorb_display_name(i)))
        .collect();
    parts.join(", ")
}

fn boosts(it: &ItemType) -> String {
    let mut parts: Vec<String> = SKILLS
        .iter()
        .map(|&(skill, name)| (name, it.abilities.skills[skill as usize]))
        .filter(|&(_, n)| n != 0)
        .map(|(name, n)| format!("{name} {n:+}"))
        .collect();
    let magic = it.abilities.stats[STAT_MAGICPOINTS];
    if magic != 0 {
        parts.push(format!("magic level {magic:+}"));
    }
    if it.abilities.speed != 0 {
        parts.push(format!("speed {:+}", it.abilities.speed));
    }
    parts.join(", ")
}

fn weapon(it: &ItemType) -> String {
    let name = match it.weapon_type {
        WEAPON_SWORD => "sword",
        WEAPON_CLUB => "club",
        WEAPON_AXE => "axe",
        WEAPON_SHIELD => "shield",
        WEAPON_DISTANCE => "distance",
        WEAPON_WAND => "wand",
        WEAPON_AMMO => "ammunition",
        _ => "",
    };
    match (name, it.slot_position & SLOTP_TWO_HAND != 0) {
        (name, false) => name.to_string(),
        ("", true) => "two-handed".to_string(),
        (name, true) => format!("{name}, two-handed"),
    }
}
