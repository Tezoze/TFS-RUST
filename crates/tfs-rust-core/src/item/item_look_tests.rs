use super::*;
use crate::item::Item;
use tfs_rust_common::ItemTypeId;

const FLAG_STACKABLE: u32 = 1 << 7;
const FLAG_PICKUPABLE: u32 = 1 << 5;

#[test]
fn spear_stack_description_like_tfs_item_cpp() {
    let it = ItemType {
        id: 2389,
        name: "spear".into(),
        article: "a".into(),
        flags: FLAG_STACKABLE | FLAG_PICKUPABLE,
        weapon_type: WEAPON_DISTANCE,
        attack: 25,
        weight: 2000,
        ammo_type: 0,
        ..Default::default()
    };

    let item = Item::new(it.id, 4);
    let total = 8000u32;
    let s = item_get_description_cpp(&item, &it, total, 1, None, None, None, None);
    assert_eq!(s, "4 spears (Atk:25).\nThey weigh 80.00 oz.");
}

#[test]
fn gm_look_suffix_includes_action_and_unique_id() {
    let pos = Position::new(32098, 32203, 8);
    assert_eq!(
        format_gm_item_look_suffix(ItemTypeId(4798), 0, 0, pos),
        "ItemID: 4798 | ActionID: 0 | UniqueID: 0 | XYZ: 32098 32203 8"
    );
    assert_eq!(
        format_gm_item_look_suffix(ItemTypeId(1945), 1001, 2001, pos),
        "ItemID: 1945 | ActionID: 1001 | UniqueID: 2001 | XYZ: 32098 32203 8"
    );
}

#[test]
fn weight_format_matches_item_cpp() {
    assert_eq!(format_weight_oz(8000, false), "80.00");
    assert_eq!(format_weight_oz(5, false), "0.05");
    assert_eq!(format_weight_oz(50, false), "0.50");
}

/// Regression: armor + `showattributes` magic level + vocation/level lines (`item.cpp` getDescription).
#[test]
fn armor_shows_magic_level_and_requirements_like_tfs() {
    use tfs_rust_content::item_abilities::STAT_MAGICPOINTS;

    let mut it = ItemType {
        name: "yalahari mask".into(),
        article: "a".into(),
        flags: FLAG_PICKUPABLE,
        weight: 3500,
        armor: 5,
        show_attributes: true,
        voc_equip_names: vec!["sorcerer".into(), "druid".into()],
        min_req_level: 80,
        ..Default::default()
    };
    it.abilities.stats[STAT_MAGICPOINTS] = 2;

    let item = Item::new(it.id, 1);
    let s = item_get_description_cpp(&item, &it, 3500, 1, None, None, None, None);
    assert_eq!(
        s,
        "a yalahari mask (Arm:5, magic level +2).\n\
It weighs 35.00 oz.\n\
It can only be wielded properly by sorcerers and druids of level 80 or higher."
    );
}

/// Regression: container `(Vol:N)` — `item.cpp` ~1367–1379.
#[test]
fn backpack_shows_volume_like_tfs() {
    let it = ItemType {
        id: 1988,
        name: "backpack".into(),
        article: "a".into(),
        flags: FLAG_PICKUPABLE,
        group: ItemType::GROUP_CONTAINER,
        max_items: 20,
        weight: 1800,
        ..Default::default()
    };

    let item = Item::new(it.id, 1);
    let s = item_get_description_cpp(&item, &it, 1800, 1, None, None, None, None);
    assert_eq!(s, "a backpack (Vol:20).\nIt weighs 18.00 oz.");
}

/// Regression: non-armor absorb + charges + level (`item.cpp` getDescription).
#[test]
fn necklace_shows_protection_charges_and_level_requirement() {
    let mut it = ItemType {
        name: "necklace of the deep".into(),
        article: "a".into(),
        flags: FLAG_PICKUPABLE,
        weight: 500,
        show_charges: true,
        min_req_level: 120,
        ..Default::default()
    };
    it.abilities.absorb_percent[5] = 50; // `CombatType::LifeDrain` index

    let mut item = Item::new(it.id, 1);
    item.set_charges(50);
    let s = item_get_description_cpp(&item, &it, 500, 1, None, None, None, None);
    assert_eq!(
        s,
        "a necklace of the deep (protection life drain +50%) that has 50 charges left.\n\
It weighs 5.00 oz.\n\
It can only be wielded properly by players of level 120 or higher."
    );
}

/// Ground tiles use ephemeral items — `Item::getDescription` with type-only weight (`item.cpp` ~1548).
#[test]
fn ground_water_description() {
    let it = ItemType {
        id: 1,
        name: "water".into(),
        ..Default::default()
    };

    let item = Item::new_single(it.id);
    let s = item_get_description_cpp(&item, &it, it.weight, 3, None, None, None, None);
    assert_eq!(s, "water.");
}

#[test]
fn showduration_expire_text_and_brand_new() {
    let it = ItemType {
        id: 2169,
        name: "time ring".into(),
        article: "a".into(),
        flags: FLAG_PICKUPABLE,
        show_duration: true,
        weight: 90,
        ..Default::default()
    };
    let item = Item::new_single(it.id);
    let brand = item_get_description_cpp(&item, &it, 90, 1, None, None, None, None);
    assert!(brand.contains("that is brand-new"), "brand-new: {brand}");

    let with_dur = item_get_description_cpp(&item, &it, 90, 1, None, Some(125_000), None, None);
    assert!(
        with_dur.contains("that will expire in 2 minutes and 5 seconds"),
        "expire: {with_dur}"
    );
}

/// C++ `Item::getDescription` rune arm — `item.cpp` ~951–1003.
#[test]
fn sudden_death_rune_look_includes_spell_words_and_maglevel() {
    let it = ItemType {
        id: 2268,
        name: "spell rune".into(),
        article: "a".into(),
        flags: FLAG_PICKUPABLE,
        type_tag: 10, // ITEM_TYPE_RUNE
        weight: 120,
        rune_spell_name: "adori vita vis".into(),
        rune_level: 0,
        rune_mag_level: 15,
        ..Default::default()
    };
    let item = Item::new_single(it.id);
    let s = item_get_description_cpp(&item, &it, 120, 1, None, None, None, None);
    assert!(
            s.starts_with("a spell rune (\"adori vita vis\"). It can only be used by players with magic level 15 or higher."),
            "got: {s}"
        );
    assert!(s.contains("It weighs 1.20 oz."), "weight: {s}");
}

/// 7.72 `Look` rune arm (`operate.cc:1406-1418`): magic level, spell words, charges.
#[test]
fn classic_rune_look_shows_magic_level_words_and_charges() {
    let it = ItemType {
        id: 3198,
        name: "spell rune".into(),
        article: "a".into(),
        flags: FLAG_PICKUPABLE,
        type_tag: 10, // ITEM_TYPE_RUNE
        weight: 120,
        rune_spell_name: "adori gran".into(),
        rune_mag_level: 3,
        charges: 5,
        ..Default::default()
    };
    let item = Item::from_item_type(&it, 5);
    let s = item_look_description(&item, &it, 120, 1, None, None, None, None, true);
    assert_eq!(
        s,
        "a spell rune for magic level 3. It's an \"adori gran\"-spell (5x).\nIt weighs 1.20 oz."
    );
}

/// 7.4: one decimal in the weight, an attack value on shields and "for level" on a rune (docs/740.md).
#[test]
fn old_item_text_has_one_decimal_shield_attack_and_a_level_on_runes() {
    let look = |it: &ItemType, count, weight| {
        let item = Item::from_item_type(it, count);
        let wording = LookWording {
            old_item_text: true,
            ..Default::default()
        };
        item_look_description_with(&item, it, weight, 1, None, None, None, None, true, wording)
    };
    let rune = ItemType {
        name: "spell rune".into(),
        article: "a".into(),
        flags: FLAG_PICKUPABLE,
        type_tag: 10, // ITEM_TYPE_RUNE
        rune_spell_name: "adori vita vis".into(),
        rune_mag_level: 15,
        ..Default::default()
    };
    assert_eq!(
        look(&rune, 1, 120),
        "a spell rune for level 15. It's an \"adori vita vis\"-spell (1x).\nIt weighs 1.2 oz."
    );
    let hammer = ItemType {
        name: "war hammer".into(),
        article: "a".into(),
        flags: FLAG_PICKUPABLE,
        weapon_type: 2, // WEAPON_CLUB
        attack: 45,
        defense: 10,
        ..Default::default()
    };
    assert_eq!(
        look(&hammer, 1, 8500),
        "a war hammer (Atk:45 Def:10).\nIt weighs 85.0 oz."
    );
    let shield = ItemType {
        name: "steel shield".into(),
        article: "a".into(),
        flags: FLAG_PICKUPABLE,
        weapon_type: crate::inventory::WEAPON_SHIELD,
        defense: 21,
        ..Default::default()
    };
    assert_eq!(
        look(&shield, 1, 6900),
        "a steel shield (Atk:0 Def:21).\nIt weighs 69.0 oz."
    );
    assert_eq!(format_weight_oz(10, true), "0.1");
    assert_eq!(format_weight_oz(10, false), "0.10");
}

/// C++ `item.cpp` ~1407–1413 / TVP `item.cpp` ~1026–1031 — vial of manafluid.
#[test]
fn fluid_container_look_shows_of_fluid_name() {
    let it = ItemType {
        id: 2006,
        name: "vial".into(),
        article: "a".into(),
        group: ItemType::GROUP_FLUID,
        flags: FLAG_PICKUPABLE,
        weight: 180,
        ..Default::default()
    };
    // 772 `FLUID_MANAFLUID` = 10; items.xml id 10 = "manafluid".
    let mut item = Item::new(it.id, 10);
    item.set_fluid_type(10);
    let s = item_get_description_cpp(&item, &it, 180, 1, None, None, None, Some("manafluid"));
    assert_eq!(s, "a vial of manafluid.\nIt weighs 1.80 oz.", "got: {s}");
}

/// Persistence often stores fluid only in `count` (ATTR_COUNT) — look must still resolve.
#[test]
fn fluid_container_look_uses_count_when_fluid_attr_unset() {
    let it = ItemType {
        id: 2006,
        name: "vial".into(),
        article: "a".into(),
        group: ItemType::GROUP_FLUID,
        flags: FLAG_PICKUPABLE,
        weight: 180,
        ..Default::default()
    };
    let item = Item::new(it.id, 10); // no set_fluid_type
    assert_eq!(item.get_sub_type(&it), 10);
    let s = item_get_description_cpp(&item, &it, 180, 1, None, None, None, Some("manafluid"));
    assert!(s.starts_with("a vial of manafluid."), "got: {s}");
}

#[test]
fn fluid_container_look_empty() {
    let it = ItemType {
        id: 2006,
        name: "vial".into(),
        article: "a".into(),
        group: ItemType::GROUP_FLUID,
        flags: FLAG_PICKUPABLE,
        weight: 180,
        ..Default::default()
    };
    let mut item = Item::new(it.id, 0);
    item.set_fluid_type(0);
    let s = item_get_description_cpp(&item, &it, 180, 1, None, None, None, None);
    assert_eq!(s, "a vial. It is empty.\nIt weighs 1.80 oz.", "got: {s}");
}

/// C++ `item.cpp` ~1422–1449 — signs / blackboards (`allowDistRead`).
#[test]
fn sign_allow_dist_read_shows_you_read_text() {
    let it = ItemType {
        id: 1429,
        name: "sign".into(),
        article: "a".into(),
        allow_dist_read_override: Some(true),
        weight: 0,
        ..Default::default()
    };
    let mut item = Item::new_single(it.id);
    item.set_text("Temple Street");
    let s = item_get_description_cpp(&item, &it, 0, 1, None, None, None, None);
    assert_eq!(s, "a sign.\nYou read: Temple Street");
}

#[test]
fn sign_allow_dist_read_empty_and_far() {
    let it = ItemType {
        id: 1810,
        name: "blackboard".into(),
        article: "a".into(),
        allow_dist_read_override: Some(true),
        ..Default::default()
    };
    let item = Item::new_single(it.id);
    let near = item_get_description_cpp(&item, &it, 0, 1, None, None, None, None);
    assert_eq!(near, "a blackboard.\nNothing is written on it.");
    let far = item_get_description_cpp(&item, &it, 0, 5, None, None, None, None);
    assert_eq!(far, "a blackboard.\nYou are too far away to read it.");
}

#[test]
fn corpse_look_shows_weight_and_killed_by() {
    let mut it = ItemType {
        id: 2813,
        name: "dead rat".into(),
        article: "a".into(),
        flags: FLAG_PICKUPABLE,
        weight: 6300,
        max_items: 5,
        group: ItemType::GROUP_CONTAINER,
        ..Default::default()
    };
    it.xml_attributes
        .insert("corpsetype".into(), "blood".into());
    let item = Item::new(it.id, 1);
    let s = item_get_description_cpp(&item, &it, 6300, 1, Some(5), None, None, None);
    assert!(s.contains("It weighs 63.00 oz."), "weight: {s}");
    assert!(s.contains("(Vol:5)"), "volume: {s}");
}

#[test]
fn corpse_look_shows_weight_without_otb_pickupable() {
    let mut it = ItemType {
        id: 2813,
        name: "dead rat".into(),
        article: "a".into(),
        flags: 0,
        weight: 6300,
        ..Default::default()
    };
    it.xml_attributes
        .insert("corpsetype".into(), "blood".into());
    let item = Item::new(it.id, 1);
    let s = item_get_description_cpp(&item, &it, 6300, 1, None, None, None, None);
    assert!(
        s.contains("It weighs 63.00 oz."),
        "weight without FLAG_PICKUPABLE: {s}"
    );
}

#[test]
fn player_corpse_look_appends_killed_by() {
    let mut it = ItemType {
        id: 3128,
        name: "dead human".into(),
        article: "a".into(),
        max_items: 10,
        group: ItemType::GROUP_CONTAINER,
        ..Default::default()
    };
    it.xml_attributes
        .insert("corpsetype".into(), "blood".into());
    let mut item = Item::new(it.id, 1);
    item.set_description("You recognize Alice. He was killed by Bob.");
    let s = item_get_description_cpp(&item, &it, 0, 1, Some(10), None, None, None);
    assert!(
        s.contains("You recognize Alice. He was killed by Bob."),
        "killed-by: {s}"
    );
}

/// 772 look: name + weight only. TFS `showattributes` speed dump is 1098-era.
#[test]
fn classic_look_omits_boots_of_haste_speed() {
    let mut it = ItemType {
        id: 2195,
        name: "boots of haste".into(),
        flags: FLAG_PICKUPABLE,
        weight: 750,
        show_attributes: true,
        ..Default::default()
    };
    it.abilities.speed = 20;
    let item = Item::new_single(it.id);

    let tfs = item_get_description_cpp(&item, &it, 750, 1, None, None, None, None);
    assert_eq!(tfs, "boots of haste (speed +20).\nIt weighs 7.50 oz.");

    let classic = item_look_description(&item, &it, 750, 1, None, None, None, None, true);
    assert_eq!(classic, "boots of haste.\nIt weighs 7.50 oz.");
    assert!(!classic.contains("speed"), "classic: {classic}");
}

/// 772 look: name + charges + weight. Absorb dump includes later-era ice/holy/death.
#[test]
fn classic_look_omits_might_ring_protection_list() {
    let mut it = ItemType {
        id: 2164,
        name: "might ring".into(),
        article: "a".into(),
        flags: FLAG_PICKUPABLE,
        weight: 100,
        show_charges: true,
        show_attributes: true,
        ..Default::default()
    };
    // Physical + leftover ice/holy/death slots (TFS magic expander used to fill these).
    it.abilities.absorb_percent[0] = 20;
    for i in [1, 2, 3, 9, 10, 11] {
        it.abilities.absorb_percent[i] = 20;
    }
    let mut item = Item::new_single(it.id);
    item.set_charges(20);

    let tfs = item_get_description_cpp(&item, &it, 100, 1, None, None, None, None);
    assert!(tfs.contains("protection physical +20%"), "tfs: {tfs}");
    assert!(tfs.contains("protection ice +20%"), "tfs: {tfs}");
    assert!(tfs.contains("protection holy +20%"), "tfs: {tfs}");
    assert!(tfs.contains("protection death +20%"), "tfs: {tfs}");

    let classic = item_look_description(&item, &it, 100, 1, None, None, None, None, true);
    assert_eq!(
        classic,
        "a might ring that has 20 charges left.\nIt weighs 1.00 oz."
    );
    assert!(!classic.contains("protection"), "classic: {classic}");
}

/// 772 still shows Arm / Atk / Def (corpus look), not only name.
#[test]
fn classic_look_keeps_armor_and_weapon_stats() {
    let plate = ItemType {
        name: "plate armor".into(),
        article: "a".into(),
        flags: FLAG_PICKUPABLE,
        weight: 12000,
        armor: 10,
        show_attributes: true,
        ..Default::default()
    };
    let plate_item = Item::new_single(plate.id);
    let plate_look =
        item_look_description(&plate_item, &plate, 12000, 1, None, None, None, None, true);
    assert_eq!(plate_look, "a plate armor (Arm:10).\nIt weighs 120.00 oz.");

    let sword = ItemType {
        name: "sword".into(),
        article: "a".into(),
        flags: FLAG_PICKUPABLE,
        weight: 3500,
        weapon_type: 1, // WEAPON_SWORD
        attack: 14,
        defense: 12,
        extra_defense: 1,
        hit_chance: 10,
        attack_speed: 2000,
        ..Default::default()
    };
    let sword_item = Item::new_single(sword.id);
    let sword_look =
        item_look_description(&sword_item, &sword, 3500, 1, None, None, None, None, true);
    // The 8.0 defense modifier ("Def:18 +1", TibiaWiki "Defense Modifier" rev 128990);
    // 7.72 items have none, so a 7.72 look never shows it.
    assert_eq!(
        sword_look,
        "a sword (Atk:14 Def:12 +1).\nIt weighs 35.00 oz."
    );
    assert!(!sword_look.contains("Hit%"), "classic: {sword_look}");
    assert!(!sword_look.contains("Atk Spd"), "classic: {sword_look}");
}

/// 7.72 says "wielded by"; from 8.0 (the 8.60 shard, where a weapon below its level is
/// still used) it says "wielded properly by" (TibiaWiki as of 8.60: Speed Set rev 311498,
/// Diamond Sceptre rev 281962).
#[test]
fn restriction_says_properly_only_with_the_8_0_level_rule() {
    let giant_sword = ItemType {
        name: "giant sword".into(),
        article: "a".into(),
        flags: FLAG_PICKUPABLE,
        weight: 18000,
        weapon_type: 1, // WEAPON_SWORD
        attack: 46,
        defense: 22,
        voc_equip_names: vec!["knight".into()],
        min_req_level: 55,
        ..Default::default()
    };
    let item = Item::new_single(giant_sword.id);
    let look = |properly| {
        item_look_description_with(
            &item,
            &giant_sword,
            18000,
            1,
            None,
            None,
            None,
            None,
            true,
            LookWording {
                wield_properly: properly,
                ..Default::default()
            },
        )
    };
    assert_eq!(
        look(false),
        "a giant sword (Atk:46 Def:22).\nIt can only be wielded by knights of level 55 or higher.\nIt weighs 180.00 oz."
    );
    assert_eq!(
        look(true),
        "a giant sword (Atk:46 Def:22).\nIt can only be wielded properly by knights of level 55 or higher.\nIt weighs 180.00 oz."
    );

    let speed_armor = ItemType {
        name: "elite draken mail".into(),
        article: "an".into(),
        armor: 13,
        voc_equip_names: vec!["paladin".into(), "knight".into()],
        min_req_level: 100,
        ..Default::default()
    };
    let armor_item = Item::new_single(speed_armor.id);
    let armor_look = item_look_description_with(
        &armor_item,
        &speed_armor,
        0,
        1,
        None,
        None,
        None,
        None,
        true,
        LookWording {
            wield_properly: true,
            ..Default::default()
        },
    );
    assert!(
        armor_look.ends_with(
            "\nIt can only be wielded properly by knights and paladins of level 100 or higher."
        ),
        "{armor_look}"
    );
}

/// 772 `Look` gives a weight only for `TAKE` objects. `allow_pickupable` means things can lie on
/// the item, as on a quest chest, not that it can be taken.
#[test]
fn a_fixed_chest_has_no_weight_in_its_look() {
    let it = ItemType {
        id: 2479,
        name: "chest".into(),
        article: "a".into(),
        allow_pickupable: true,
        weight: 12000,
        ..Default::default()
    };
    let item = Item::new(it.id, 1);
    let s = item_look_description(&item, &it, 12000, 1, None, None, None, None, true);
    assert_eq!(s, "a chest.");
}

/// 7.72 `Look` names the editor of a text read from a distance; before 7.6 nothing did.
#[test]
fn a_sign_names_its_last_editor_only_since_7_6() {
    let sign = ItemType {
        name: "sign".into(),
        article: "a".into(),
        allow_dist_read_override: Some(true),
        ..Default::default()
    };
    let mut item = Item::new_single(sign.id);
    item.set_text("Keep out");
    item.set_writer("Bob");
    let look = |hide_last_editor| {
        let wording = LookWording {
            hide_last_editor,
            ..Default::default()
        };
        item_look_description_with(&item, &sign, 0, 1, None, None, None, None, true, wording)
    };
    assert_eq!(look(false), "a sign.\nBob has written: Keep out");
    assert_eq!(look(true), "a sign.\nYou read: Keep out");
}
