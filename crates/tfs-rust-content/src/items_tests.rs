use super::*;
use crate::item_abilities::{CONDITION_DRUNK, STAT_MAGICPOINTS, combat_absorb_index};
use std::collections::HashMap;
use std::fs;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::enums::{CombatType, Skill};

#[test]
fn runespellname_and_rune_register_patch_itemtype() {
    let mut item = ItemType {
        id: 2268,
        name: "spell rune".into(),
        type_tag: ITEM_TYPE_RUNE,
        ..Default::default()
    };
    apply_xml_attribute(&mut item, "runespellname", "adori vita vis", 2268);
    assert_eq!(item.rune_spell_name, "adori vita vis");

    let mut db = ItemDatabase {
        items: std::collections::HashMap::from([(ItemTypeId(2268), item)]),
        client_to_server: std::collections::HashMap::new(),
    };
    let rune = crate::spells::RuneSpellDef {
        rune_id: 2268,
        magic_level: 15,
        charges: 1,
        ..Default::default()
    };
    db.apply_rune_spell_registration(&rune);
    let it = db.items.get(&ItemTypeId(2268)).unwrap();
    assert_eq!(it.rune_mag_level, 15);
    assert_eq!(it.charges, 1);
    assert_eq!(it.name, "spell rune"); // empty rune name keeps XML name
    assert!(it.is_rune());
}

#[test]
fn applies_runtime_critical_xml_overrides() {
    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "moveable", "0", 100);
    apply_xml_attribute(&mut item, "blockprojectile", "1", 100);
    apply_xml_attribute(&mut item, "allowpickupable", "true", 100);
    apply_xml_attribute(&mut item, "storeitem", "1", 100);
    apply_xml_attribute(&mut item, "walkstack", "0", 100);
    apply_xml_attribute(&mut item, "containersize", "12", 100);

    assert_eq!(item.moveable_override, Some(false));
    assert_eq!(item.block_projectile_override, Some(true));
    assert!(item.allow_pickupable);
    assert!(item.store_item);
    assert!(!item.walk_stack);
    assert_eq!(item.max_items, 12);
}

#[test]
fn itemtype_defaults_match_cpp_shoot_range_and_max_hit_chance() {
    let it = ItemType::default();
    assert_eq!(it.shoot_range, 1);
    assert_eq!(it.max_hit_chance, -1);
    assert_eq!(it.hit_chance, 0);
    assert_eq!(it.floor_change, 0);
    assert_eq!(it.charges, 0);
}

#[test]
fn showcharges_showattributes_level_vocation_xml_to_itemtype() {
    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "showcharges", "1", 1);
    apply_xml_attribute(&mut item, "showattributes", "true", 1);
    apply_xml_attribute(&mut item, "levelrequired", "120", 1);
    apply_xml_attribute(&mut item, "magiclevelrequired", "15", 1);
    apply_xml_attribute(&mut item, "vocation", "Sorcerer", 1);
    apply_xml_attribute(&mut item, "vocation", "Druid", 1);

    assert!(item.show_charges);
    assert!(item.show_attributes);
    assert_eq!(item.min_req_level, 120);
    assert_eq!(item.min_req_magic_level, 15);
    assert_eq!(
        item.voc_equip_names,
        vec!["sorcerer".to_string(), "druid".to_string()]
    );
}

/// C++ `ITEM_PARSE_DURATION` / `DECAYTO` / `STOPDURATION` / `SHOWDURATION` — firefield-like attrs.
#[test]
fn decay_duration_decayto_stop_show_xml_to_itemtype() {
    let mut item = ItemType {
        id: 1487,
        ..ItemType::default()
    };
    apply_xml_attribute(&mut item, "duration", "200", 1487);
    apply_xml_attribute(&mut item, "decayto", "1488", 1487);
    apply_xml_attribute(&mut item, "showduration", "1", 1487);

    assert_eq!(item.decay_time, 200);
    assert_eq!(item.decay_to, 1488);
    assert!(item.show_duration);
    assert!(!item.stop_time);
    assert_eq!(
        item.xml_attributes.get("duration"),
        Some(&"200".to_string())
    );

    let mut lamp = ItemType {
        id: 2041,
        ..ItemType::default()
    };
    apply_xml_attribute(&mut lamp, "stopduration", "true", 2041);
    assert!(lamp.stop_time);
    assert_eq!(lamp.decay_to, -1);
}

#[test]
fn itemtype_decay_defaults_match_cpp() {
    let it = ItemType::default();
    assert_eq!(it.decay_time, 0);
    assert_eq!(it.decay_to, -1);
    assert!(!it.stop_time);
    assert!(!it.show_duration);
    assert_eq!(it.destroy_to, 0);
    assert_eq!(it.fluid_source, 0);
}

/// E3: XML `destroyto` / `fluidsource` land on typed fields.
/// Domain: `ITEM_PARSE_DESTROYTO` / `ITEM_PARSE_FLUIDSOURCE` (`src/items.cpp`).
/// Outcomes: 772 sequential `FLUID_*` (`const.h:94-106`), not TFS colour-mapped ids.
#[test]
fn destroyto_and_fluidsource_xml_to_itemtype() {
    let mut statue = ItemType {
        id: 1442,
        ..ItemType::default()
    };
    apply_xml_attribute(&mut statue, "destroyto", "2256", 1442);
    assert_eq!(statue.destroy_to, 2256);

    let mut mud = ItemType {
        id: 355,
        ..ItemType::default()
    };
    apply_xml_attribute(&mut mud, "fluidsource", "mud", 355);
    assert_eq!(mud.fluid_source, 4); // FLUID_MUD

    let mut water = ItemType::default();
    apply_xml_attribute(&mut water, "fluidsource", "water", 1771);
    assert_eq!(water.fluid_source, 1); // FLUID_WATER

    let mut lemonade = ItemType::default();
    apply_xml_attribute(&mut lemonade, "fluidsource", "lemonade", 1772);
    assert_eq!(lemonade.fluid_source, 12); // FLUID_LEMONADE

    let mut wine = ItemType::default();
    apply_xml_attribute(&mut wine, "fluidsource", "wine", 1773);
    assert_eq!(wine.fluid_source, 2); // FLUID_WINE

    let mut beer = ItemType::default();
    apply_xml_attribute(&mut beer, "fluidsource", "beer", 1776);
    assert_eq!(beer.fluid_source, 3); // FLUID_BEER

    let mut blood = ItemType::default();
    apply_xml_attribute(&mut blood, "fluidsource", "blood", 1);
    assert_eq!(blood.fluid_source, 5); // FLUID_BLOOD

    let mut slime = ItemType::default();
    apply_xml_attribute(&mut slime, "fluidsource", "slime", 1);
    assert_eq!(slime.fluid_source, 6); // FLUID_SLIME

    let mut unknown = ItemType::default();
    apply_xml_attribute(&mut unknown, "fluidsource", "coconut", 1);
    assert_eq!(unknown.fluid_source, 0);
}

#[test]
fn readable_writeable_follow_items_cpp() {
    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "readable", "true", 1);
    assert_eq!(item.can_read_text_override, Some(true));

    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "readable", "false", 1);
    assert_eq!(item.can_read_text_override, Some(false));

    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "writeable", "true", 1);
    assert!(item.can_write_text);
    assert_eq!(item.can_read_text_override, Some(true));

    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "writeable", "false", 1);
    assert!(!item.can_write_text);
    assert_eq!(item.can_read_text_override, Some(false));
}

#[test]
fn forceuse_effect_writeonce_and_bed_xml_to_itemtype() {
    let mut ladder = ItemType::default();
    apply_xml_attribute(&mut ladder, "forceuse", "true", 1386);
    assert_eq!(ladder.force_use_override, Some(true));
    assert!(ladder.force_use());

    let mut portal = ItemType::default();
    apply_xml_attribute(&mut portal, "effect", "teleport", 1387);
    assert_eq!(portal.magic_effect, 11);

    let mut paper = ItemType::default();
    apply_xml_attribute(&mut paper, "writeonceitemid", "1954", 1947);
    assert_eq!(paper.write_once_item_id, 1954);

    let mut bed = ItemType {
        id: 1754,
        ..ItemType::default()
    };
    apply_xml_attribute(&mut bed, "type", "bed", 1754);
    apply_xml_attribute(&mut bed, "malesleeper", "1762", 1754);
    apply_xml_attribute(&mut bed, "partnerdirection", "south", 1754);
    assert!(bed.is_bed());
    assert_eq!(bed.bed_partner_dir, 2);
    assert_eq!(bed.transform_to_on_use[1], 1762);
    assert_eq!(bed.transform_to_on_use[0], 1762);

    let mut items = HashMap::new();
    items.insert(1754, bed);
    items.insert(
        1762,
        ItemType {
            id: 1762,
            server_id: 1762,
            ..ItemType::default()
        },
    );
    link_bed_transforms(&mut items);
    assert_eq!(items.get(&1762).map(|t| t.transform_to_free), Some(1754));
}

/// Pack XML actually reaches typed fields (not only `xml_attributes`).
#[test]
fn pack_xml_wires_forceuse_effect_writeonce_and_beds() {
    use std::path::Path;

    let ron = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/items/772/items.ron");
    let db = ItemDatabase::load_ron(&ron).expect("772 items.ron");

    let ladder = db.items.get(&ItemTypeId(1948)).expect("1948");
    assert!(ladder.force_use());

    let portal = db.items.get(&ItemTypeId(1949)).expect("1949");
    assert!(portal.is_teleport());
    assert_eq!(portal.magic_effect, 11);

    let paper = db.items.get(&ItemTypeId(2813)).expect("2813");
    // 7.72 blank paper is rewriteable (`Write` flag) and never turns into another type.
    assert!(paper.can_write_text);
    assert_eq!(paper.write_once_item_id, 0);

    let parchment = db.items.get(&ItemTypeId(2814)).expect("2814");
    assert_eq!(parchment.name, "parchment");
    assert!(parchment.can_write_text);

    let bed = db.items.get(&ItemTypeId(2487)).expect("2487");
    assert!(bed.is_bed());
    assert_eq!(bed.bed_partner_dir, 2);
    assert_eq!(bed.transform_to_on_use[1], 2495);
    assert_eq!(
        db.items.get(&ItemTypeId(2495)).map(|t| t.transform_to_free),
        Some(2487)
    );
}

/// Pack absorb percents match 772 `objects.srv` `ProtectionDamageTypes` / `DamageReduction`
/// (`crmain.cc` `DamageReduction`). Mask 287 = physical+poison+fire+energy+0x10+lifedrain;
/// unnamed bit 0x10 is omitted. SSA/protection mask 17 keeps physical only.
#[test]
/// 772 `objects.srv` `ProtectionDamageTypes` + `DamageReduction` (`crmain.cc` absorb).
/// Mask 287 = physical/poison/fire/energy/lifedrain (+ unused 0x10). TFS-only armor absorbs must stay 0.
fn pack_xml_772_objects_srv_jewelry_absorbs() {
    use std::path::Path;

    let ron = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/items/772/items.ron");
    let db = ItemDatabase::load_ron(&ron).expect("772 items.ron");

    let absorb = |id: u16, ct: CombatType| -> i16 {
        db.items
            .get(&ItemTypeId(id))
            .expect("item")
            .abilities
            .absorb_percent[combat_absorb_index(ct)]
    };

    assert_eq!(absorb(3045, CombatType::Energy), 10);
    assert_eq!(absorb(3054, CombatType::Earth), 10);
    assert_eq!(absorb(3056, CombatType::ManaDrain), 15);
    assert_eq!(absorb(3081, CombatType::Physical), 80);
    assert_eq!(absorb(3083, CombatType::LifeDrain), 20);
    assert_eq!(absorb(3084, CombatType::Physical), 6);
    assert_eq!(absorb(3085, CombatType::Fire), 8);

    for ct in [CombatType::Energy, CombatType::Fire, CombatType::Earth] {
        assert_eq!(absorb(3048, ct), 25);
        assert_eq!(absorb(3082, ct), 10);
    }
    assert_eq!(absorb(3048, CombatType::Physical), 25);
    assert_eq!(absorb(3048, CombatType::LifeDrain), 25);
    assert_eq!(absorb(3082, CombatType::Physical), 10);
    assert_eq!(absorb(3082, CombatType::LifeDrain), 10);

    for id in [3396_u16, 3397, 3398, 3575] {
        assert_eq!(absorb(id, CombatType::Physical), 0);
        assert_eq!(absorb(id, CombatType::Earth), 0);
    }
}

#[test]
fn can_read_text_xml_overrides_otb_readable_flag() {
    const FLAG_READABLE: u32 = 1 << 14;
    let mut item = ItemType {
        flags: FLAG_READABLE,
        ..ItemType::default()
    };
    assert!(item.can_read_text());
    apply_xml_attribute(&mut item, "readable", "0", 1);
    assert!(!item.can_read_text());
}

#[test]
fn blocking_and_allowdistread_overrides() {
    const FLAG_BLOCK_SOLID: u32 = 1 << 0;
    const FLAG_ALLOWDISTREAD: u32 = 1 << 20;
    let mut solid = ItemType {
        flags: 0,
        ..ItemType::default()
    };
    assert!(!solid.block_solid());
    apply_xml_attribute(&mut solid, "blocking", "1", 1);
    assert!(solid.block_solid());

    let mut not_solid = ItemType {
        flags: FLAG_BLOCK_SOLID,
        ..ItemType::default()
    };
    assert!(not_solid.block_solid());
    apply_xml_attribute(&mut not_solid, "blocking", "false", 1);
    assert!(!not_solid.block_solid());

    let mut dist = ItemType {
        flags: 0,
        ..ItemType::default()
    };
    assert!(!dist.allow_dist_read());
    apply_xml_attribute(&mut dist, "allowdistread", "yes", 1);
    assert!(dist.allow_dist_read());

    let mut no_dist = ItemType {
        flags: FLAG_ALLOWDISTREAD,
        ..ItemType::default()
    };
    assert!(no_dist.allow_dist_read());
    apply_xml_attribute(&mut no_dist, "allowdistread", "0", 1);
    assert!(!no_dist.allow_dist_read());
}

#[test]
fn hitchance_and_maxhitchance_clamped() {
    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "hitchance", "200", 1);
    assert_eq!(item.hit_chance, 100);
    apply_xml_attribute(&mut item, "hitchance", "-999", 1);
    assert_eq!(item.hit_chance, -100);

    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "maxhitchance", "500", 1);
    assert_eq!(item.max_hit_chance, 100);
    apply_xml_attribute(&mut item, "maxhitchance", "-3", 1);
    assert_eq!(item.max_hit_chance, 0);
}

#[test]
fn unknown_xml_key_triggers_warning_path_only_for_unlisted_keys() {
    assert!(is_known_xml_key("speed"));
    assert!(!is_known_xml_key("totally_unknown_key_xyz"));
}

/// C++: `Items::parseItemNode` `abilities` — `src/items.cpp` ~860–1158.
#[test]
fn item_abilities_typed_from_xml_attributes() {
    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "speed", "20", 1);
    assert_eq!(item.abilities.speed, 20);
    assert_eq!(item.speed, 0);

    apply_xml_attribute(&mut item, "skillsword", "5", 1);
    assert_eq!(item.abilities.skills[Skill::Sword as usize], 5);

    apply_xml_attribute(&mut item, "absorbpercentenergy", "3", 1);
    apply_xml_attribute(&mut item, "absorbpercentenergy", "2", 1);
    let e = combat_absorb_index(CombatType::Energy);
    assert_eq!(item.abilities.absorb_percent[e], 5);

    apply_xml_attribute(&mut item, "absorbpercentall", "1", 1);
    assert!(item.abilities.absorb_percent.iter().all(|&v| v >= 1));

    apply_xml_attribute(&mut item, "healthgain", "7", 1);
    assert!(item.abilities.regeneration);
    assert_eq!(item.abilities.health_gain, 7);

    apply_xml_attribute(&mut item, "elementfire", "12", 1);
    assert_eq!(item.abilities.element_damage, 12);
    assert_eq!(item.abilities.element_type, Some(CombatType::Fire));

    apply_xml_attribute(&mut item, "suppressdrunk", "1", 1);
    assert!(item.abilities.condition_suppressions & CONDITION_DRUNK != 0);

    apply_xml_attribute(&mut item, "magicpoints", "2", 1);
    assert_eq!(item.abilities.stats[STAT_MAGICPOINTS], 2);
    apply_xml_attribute(&mut item, "magiclevelpoints", "3", 1);
    assert_eq!(item.abilities.stats[STAT_MAGICPOINTS], 3);
}

/// Corpus `DAMAGE_ENERGY/FIRE/POISON` — not TFS ice/holy/death (`items.cpp` ITEM_PARSE_ABSORBPERCENTMAGIC).
#[test]
fn absorbpercentmagic_is_energy_fire_earth_not_ice_holy_death() {
    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "absorbpercentmagic", "20", 1);
    let ab = &item.abilities;
    assert_eq!(
        ab.absorb_percent[combat_absorb_index(CombatType::Energy)],
        20
    );
    assert_eq!(ab.absorb_percent[combat_absorb_index(CombatType::Fire)], 20);
    assert_eq!(
        ab.absorb_percent[combat_absorb_index(CombatType::Earth)],
        20
    );
    assert_eq!(
        ab.absorb_percent[combat_absorb_index(CombatType::Physical)],
        0
    );
    assert_eq!(ab.absorb_percent[combat_absorb_index(CombatType::Ice)], 0);
    assert_eq!(ab.absorb_percent[combat_absorb_index(CombatType::Holy)], 0);
    assert_eq!(ab.absorb_percent[combat_absorb_index(CombatType::Death)], 0);
}

#[test]
fn absorbpercentelements_omits_ice() {
    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "absorbpercentelements", "5", 1);
    let ab = &item.abilities;
    assert_eq!(
        ab.absorb_percent[combat_absorb_index(CombatType::Energy)],
        5
    );
    assert_eq!(ab.absorb_percent[combat_absorb_index(CombatType::Ice)], 0);
}

#[test]
fn absorbpercentice_explicit_xml_still_sets_slot() {
    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "absorbpercentice", "10", 1);
    assert_eq!(
        item.abilities.absorb_percent[combat_absorb_index(CombatType::Ice)],
        10
    );
}

/// C++ duplicate keys: `absorbpercentearth` / `fieldabsorbpercentearth` → same as poison/earth index (`src/items.cpp`).
#[test]
fn absorb_earth_keys_alias_earth_combat_type_like_cpp() {
    let i = combat_absorb_index(CombatType::Earth);
    let mut a = ItemType::default();
    apply_xml_attribute(&mut a, "absorbpercentpoison", "4", 1);
    let mut b = ItemType::default();
    apply_xml_attribute(&mut b, "absorbpercentearth", "4", 1);
    assert_eq!(a.abilities.absorb_percent[i], b.abilities.absorb_percent[i]);

    let mut c = ItemType::default();
    apply_xml_attribute(&mut c, "fieldabsorbpercentpoison", "2", 1);
    let mut d = ItemType::default();
    apply_xml_attribute(&mut d, "fieldabsorbpercentearth", "2", 1);
    assert_eq!(
        c.abilities.field_absorb_percent[i],
        d.abilities.field_absorb_percent[i]
    );
}

#[test]
fn slottype_single_token_sets_slot_like_cpp() {
    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "slottype", "head", 1);
    assert_ne!(item.slot_position & super::SLOTP_HEAD, 0);
}

#[test]
fn slottype_pipe_not_split_unknown_like_cpp() {
    let mut item = ItemType::default();
    let before = item.slot_position;
    apply_xml_attribute(&mut item, "slottype", "head|body", 1);
    assert_eq!(item.slot_position, before);
}

#[test]
fn floorchange_or_bitmask_like_cpp() {
    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "floorchange", "down", 1);
    apply_xml_attribute(&mut item, "floorchange", "north", 1);
    assert_eq!(item.floor_change, (1 << 0) | (1 << 1));
}

#[test]
fn type_teleport_sets_item_type_tag() {
    let mut item = ItemType::default();
    apply_xml_attribute(&mut item, "type", "teleport", 1387);
    assert_eq!(item.type_tag, ITEM_TYPE_TELEPORT);
}

#[test]
fn charges_typed_field_and_charges_default() {
    let mut items = HashMap::new();
    items.insert(
        10,
        ItemType {
            id: 10,
            server_id: 10,
            ..ItemType::default()
        },
    );
    apply_xml_attribute(items.get_mut(&10).unwrap(), "charges", "5", 10);
    let db = ItemDatabase {
        items: crate::items::key_by_item_type_id(items),
        client_to_server: HashMap::new(),
    };
    assert_eq!(db.items.get(&ItemTypeId(10)).unwrap().charges, 5);
    assert_eq!(db.charges_default(ItemTypeId(10)), 5);
}

#[test]
fn merge_xml_skips_duplicate_id_attributes_keeps_first_block() {
    let mut items = HashMap::new();
    let xml = r#"<items>
  <item fromid="100" toid="102" name="first range">
    <attribute key="weight" value="100" />
  </item>
  <item id="101" name="duplicate override">
    <attribute key="weight" value="999" />
  </item>
</items>"#;
    let path = std::env::temp_dir().join(format!(
        "items-xml-dup-range-{}-{}.xml",
        std::process::id(),
        101u16
    ));
    fs::write(&path, xml).expect("write temp xml");

    ItemDatabase::merge_xml(&mut items, &path).expect("merge xml");
    let _ = fs::remove_file(&path);

    let it = items.get(&101).expect("item 101");
    assert_eq!(it.name, "first range");
    assert_eq!(it.weight, 100);
}

#[test]
fn container_truth_uses_group() {
    let mut items = HashMap::new();
    items.insert(
        100,
        ItemType {
            id: 100,
            server_id: 100,
            group: ItemType::GROUP_CONTAINER,
            ..ItemType::default()
        },
    );
    items.insert(
        101,
        ItemType {
            id: 101,
            server_id: 101,
            ..ItemType::default()
        },
    );

    let db = ItemDatabase {
        items: crate::items::key_by_item_type_id(items),
        client_to_server: HashMap::new(),
    };
    assert!(db.is_container(ItemTypeId(100)));
    assert!(!db.is_container(ItemTypeId(101)));
}

#[test]
fn nested_attribute_is_stored_with_parent_prefix() {
    let mut item = ItemType::default();
    apply_nested_xml_attribute(&mut item, "field", "ticks", "2000");
    assert_eq!(
        item.xml_attributes.get("field.ticks"),
        Some(&"2000".to_string())
    );
}

#[test]
fn merge_xml_parses_non_empty_nested_attribute_block() {
    let mut items = HashMap::new();
    items.insert(
        200,
        ItemType {
            id: 200,
            server_id: 200,
            ..ItemType::default()
        },
    );

    let xml = r#"<items>
  <item id="200" name="test field">
    <attribute key="moveable" value="0" />
    <attribute key="field" value="fire">
      <attribute key="ticks" value="4000" />
      <attribute key="count" value="3" />
    </attribute>
  </item>
</items>"#;
    let path = std::env::temp_dir().join(format!(
        "items-xml-nested-{}-{}.xml",
        std::process::id(),
        200u16
    ));
    fs::write(&path, xml).expect("write temp xml");

    ItemDatabase::merge_xml(&mut items, &path).expect("merge xml");
    let _ = fs::remove_file(&path);

    let it = items.get(&200).expect("item exists");
    assert_eq!(it.moveable_override, Some(false));
    assert_eq!(it.xml_attributes.get("field"), Some(&"fire".to_string()));
    assert_eq!(
        it.xml_attributes.get("field.ticks"),
        Some(&"4000".to_string())
    );
    assert_eq!(it.xml_attributes.get("field.count"), Some(&"3".to_string()));
    assert!(it.is_magic_field());
}

#[test]
fn merge_xml_applies_attributes_even_if_otb_name_exists() {
    let mut items = HashMap::new();
    items.insert(
        300,
        ItemType {
            id: 300,
            server_id: 300,
            name: "from otb".to_string(),
            ..ItemType::default()
        },
    );

    let xml = r#"<items>
  <item id="300" name="xml name">
    <attribute key="description" value="xml description" />
    <attribute key="weight" value="123" />
  </item>
</items>"#;
    let path = std::env::temp_dir().join(format!(
        "items-xml-otb-name-{}-{}.xml",
        std::process::id(),
        300u16
    ));
    fs::write(&path, xml).expect("write temp xml");

    ItemDatabase::merge_xml(&mut items, &path).expect("merge xml");
    let _ = fs::remove_file(&path);

    let it = items.get(&300).expect("item exists");
    assert_eq!(it.name, "xml name");
    assert_eq!(it.description, "xml description");
    assert_eq!(it.weight, 123);
}

/// XML-9 / audit: overlapping `fromid`/`toid` ranges — first block wins for ids already defined.
#[test]
fn merge_xml_overlapping_ranges_first_wins_for_shared_ids() {
    let mut items = HashMap::new();
    let xml = r#"<items>
  <item fromid="100" toid="105" name="first">
    <attribute key="weight" value="100" />
  </item>
  <item fromid="102" toid="110" name="second">
    <attribute key="weight" value="999" />
  </item>
</items>"#;
    let path = std::env::temp_dir().join(format!(
        "items-xml-overlap-{}-{}.xml",
        std::process::id(),
        1u8
    ));
    fs::write(&path, xml).expect("write temp xml");

    ItemDatabase::merge_xml(&mut items, &path).expect("merge xml");
    let _ = fs::remove_file(&path);

    for id in 100..=101 {
        assert_eq!(items.get(&id).map(|i| i.weight), Some(100), "id {id}");
    }
    for id in 102..=105 {
        assert_eq!(
            items.get(&id).map(|i| i.weight),
            Some(100),
            "id {id} first range"
        );
    }
    for id in 106..=110 {
        assert_eq!(
            items.get(&id).map(|i| i.weight),
            Some(999),
            "id {id} second only"
        );
    }
}

/// OTB-2: `client_id == 0` must not appear in `clientToServer` reverse map.
#[test]
fn client_id_zero_omitted_from_client_to_server_map() {
    let mut items = HashMap::new();
    items.insert(
        1,
        ItemType {
            id: 1,
            server_id: 1,
            client_id: 0,
            ..ItemType::default()
        },
    );
    items.insert(
        2,
        ItemType {
            id: 2,
            server_id: 2,
            client_id: 4242,
            ..ItemType::default()
        },
    );
    let m = ItemDatabase::build_client_to_server_map(&items);
    assert!(!m.contains_key(&0));
    assert_eq!(m.get(&4242), Some(&2));
}

/// C++: `Items::buildInventoryList` — `src/items.cpp` (lines 511–530).
#[test]
fn inventory_client_ids_matches_cpp_predicate() {
    let i = ItemType {
        id: 1,
        server_id: 1,
        client_id: 5000,
        attack: 10,
        ..Default::default()
    };
    let j = ItemType {
        id: 2,
        server_id: 2,
        client_id: 6000,
        ..Default::default()
    };
    let k = ItemType {
        id: 3,
        server_id: 3,
        client_id: 7000,
        slot_position: super::SLOTP_HEAD,
        ..Default::default()
    };
    let mut items = HashMap::new();
    items.insert(1, i);
    items.insert(2, j);
    items.insert(3, k);
    let db = ItemDatabase {
        items: crate::items::key_by_item_type_id(items),
        client_to_server: HashMap::new(),
    };
    let v = db.inventory_client_ids();
    assert_eq!(v, vec![5000, 7000]);
}

/// OTB `ITEM_ATTR_SPEED` is the 772 `WAYPOINTS` bank attribute used by `TShortway::FillMap`.
/// Loaded from patched `items.otb` only — no `objects.srv` overlay.
#[test]
fn ground_tile_speeds_come_from_otb_without_objects_srv_overlay() {
    use std::path::Path;

    let ron = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/items/772/items.ron");
    let db = ItemDatabase::load_ron(&ron).expect("772 items.ron");

    // Canonical ids from `data/items/items.xml` (not name lookup — many grass variants).
    let grass_wp = db.ground_speed_for_item(ItemTypeId(102));
    let dirt_wp = db.ground_speed_for_item(ItemTypeId(103));
    let sand_wp = db.ground_speed_for_item(ItemTypeId(104));

    assert_eq!(grass_wp, 150, "grass (102) WAYPOINTS/speed");
    assert_eq!(dirt_wp, 110, "dirt (103) WAYPOINTS/speed");
    assert_eq!(sand_wp, 160, "sand (104) WAYPOINTS/speed");
    assert!(
        sand_wp > grass_wp && grass_wp > dirt_wp,
        "relative ordering: dirt fastest, grass mid, sand slow (grass={grass_wp}, dirt={dirt_wp}, sand={sand_wp})"
    );
}

/// E3: known `items.xml` rows for `destroyto` / `fluidsource`.
#[test]
fn destroyto_and_fluidsource_match_items_xml_rows() {
    use std::path::Path;

    let ron = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/items/772/items.ron");
    let db = ItemDatabase::load_ron(&ron).expect("772 items.ron");

    let statue = db.items.get(&ItemTypeId(2025)).expect("statue 2025");
    assert_eq!(statue.destroy_to, 3141);

    let mud = db.items.get(&ItemTypeId(355)).expect("muddy floor 355");
    assert_eq!(mud.fluid_source, 4); // FLUID_MUD

    let water_cask = db.items.get(&ItemTypeId(2520)).expect("water cask 2520");
    assert_eq!(water_cask.fluid_source, 1); // FLUID_WATER

    let lemonade_cask = db.items.get(&ItemTypeId(2521)).expect("lemonade cask 2521");
    assert_eq!(lemonade_cask.fluid_source, 12); // FLUID_LEMONADE

    let wine_cask = db.items.get(&ItemTypeId(2522)).expect("wine cask 2522");
    assert_eq!(wine_cask.fluid_source, 2); // FLUID_WINE

    let beer_cask = db.items.get(&ItemTypeId(2525)).expect("beer cask 1776");
    assert_eq!(beer_cask.fluid_source, 3); // FLUID_BEER

    let grass = db.items.get(&ItemTypeId(102)).expect("grass 102");
    assert_eq!(grass.destroy_to, 0);
    assert_eq!(grass.fluid_source, 0);
}

/// R1: known `items.xml` rows for `onUseQuest` found-text + capacity.
/// Domain: `ItemType::name` / `article` / `getPluralName` / `weight` / `isContainer`.
#[test]
fn r1_name_article_plural_weight_container_match_items_xml_rows() {
    use std::path::Path;

    let ron = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/items/772/items.ron");
    let db = ItemDatabase::load_ron(&ron).expect("772 items.ron");

    let gold = db.items.get(&ItemTypeId(3031)).expect("gold coin 3031");
    assert_eq!(gold.name, "gold coin");
    assert_eq!(gold.article, "a");
    assert_eq!(gold.get_plural_name(), "gold coins");
    assert_eq!(gold.weight, 10);
    assert!(!gold.is_container());

    let bag = db.items.get(&ItemTypeId(2853)).expect("bag 2853");
    assert_eq!(bag.name, "bag");
    assert_eq!(bag.article, "a");
    assert_eq!(bag.get_plural_name(), "bags");
    assert_eq!(bag.weight, 800);
    assert!(bag.is_container());

    let grass = db.items.get(&ItemTypeId(102)).expect("grass 102");
    assert_eq!(grass.name, "grass");
    assert!(grass.article.is_empty());
    assert_eq!(grass.get_plural_name(), "grass");
    assert!(!grass.is_container());
}
