use super::*;
use std::collections::HashMap;
use std::path::PathBuf;

fn data_monster() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/monster")
}

fn repo_items() -> ItemDatabase {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    ItemDatabase::load_ron(&root.join("data/items/items.ron")).unwrap_or_else(|_| ItemDatabase {
        items: HashMap::new(),
        client_to_server: HashMap::new(),
    })
}

fn empty_items() -> ItemDatabase {
    ItemDatabase {
        items: HashMap::new(),
        client_to_server: HashMap::new(),
    }
}

fn parse_file(slug: &str) -> MonsterType {
    let path = data_monster().join(format!("{slug}.lua"));
    let src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{slug}: {e}"));
    parse_monster_lua(&src, &format!("{slug}.lua"), &repo_items())
        .unwrap_or_else(|e| panic!("{slug} parse: {e}"))
}

fn spell_attr<'a>(n: &'a MonsterSpellNode, k: &str) -> Option<&'a str> {
    n.attributes.get(k).map(String::as_str)
}

fn spell_child<'a>(n: &'a MonsterSpellNode, k: &str) -> Option<&'a str> {
    n.attribute_children
        .iter()
        .find(|(a, _)| a.eq_ignore_ascii_case(k))
        .map(|(_, v)| v.as_str())
}

fn assert_spell_shape(a: &MonsterSpellNode, b: &MonsterSpellNode) {
    assert_eq!(spell_attr(a, "name"), spell_attr(b, "name"));
    assert_eq!(spell_attr(a, "delay"), spell_attr(b, "delay"));
    assert_eq!(spell_attr(a, "min"), spell_attr(b, "min"));
    assert_eq!(spell_attr(a, "max"), spell_attr(b, "max"));
    assert_eq!(spell_attr(a, "radius"), spell_attr(b, "radius"));
    assert_eq!(spell_attr(a, "length"), spell_attr(b, "length"));
    assert_eq!(spell_attr(a, "spread"), spell_attr(b, "spread"));
    assert_eq!(spell_attr(a, "target"), spell_attr(b, "target"));
    assert_eq!(spell_child(a, "areaeffect"), spell_child(b, "areaeffect"));
    assert_eq!(spell_child(a, "shooteffect"), spell_child(b, "shooteffect"));
}

#[test]
fn slug_red_butterfly_and_dragon() {
    assert_eq!(monster_lua_slug("Red Butterfly"), "red_butterfly");
    assert_eq!(monster_lua_slug("dragon"), "dragon");
    assert_eq!(monster_lua_slug("Dragon"), "dragon");
}

#[test]
fn parse_dragon_lua_goldens() {
    if !data_monster().join("dragon.lua").is_file() {
        return;
    }
    let m = parse_file("dragon");
    // 7.72 spelling (`dragon.mon` `Name = "dragon"`); lookups ignore case.
    assert_eq!(m.name, "dragon");
    assert_eq!(m.flags.strategy_nearest, 70);
    assert_eq!(m.flags.strategy_health, 10);
    assert_eq!(m.flags.strategy_damage, 10);
    assert_eq!(m.flags.strategy_random, 10);
    assert_eq!(m.flags.lose_target_percent, 5);
    assert_eq!(m.speed, 45);
    assert_eq!(m.outfit.corpse_id, 4025);
    assert_eq!(m.flags.run_away_health, 300);
    assert_eq!(m.attack_spells.len(), 3);
    assert_eq!(spell_attr(&m.attack_spells[0], "name"), Some("melee"));
    assert_eq!(spell_attr(&m.attack_spells[0], "skill"), Some("55"));
    assert_eq!(spell_attr(&m.attack_spells[0], "attack"), Some("42"));
    assert_eq!(spell_attr(&m.attack_spells[1], "name"), Some("fire"));
    assert_eq!(spell_attr(&m.attack_spells[1], "delay"), Some("9"));
    assert_eq!(spell_attr(&m.attack_spells[2], "delay"), Some("7"));
    assert!(!m.loot.is_empty());
    assert_eq!(m.talk_texts[0], "#y GROOAAARRR");
    assert!(m.defenses.immunity_fire);
    assert!(!m.defenses.immunity_energy);
    assert!(m.defenses.immunity_paralyze);
    assert!(!m.defenses.immunity_outfit);
}

#[test]
fn amazon_lua_all_false_immunities() {
    if !data_monster().join("amazon.lua").is_file() {
        return;
    }
    let m = parse_file("amazon");
    assert!(!m.defenses.immunity_fire);
    assert!(!m.defenses.immunity_energy);
    assert!(!m.defenses.immunity_poison);
    assert!(!m.defenses.immunity_physical);
    assert!(!m.defenses.immunity_outfit);
    assert!(!m.defenses.immunity_life_drain);
    assert!(!m.defenses.immunity_paralyze);
    assert!(!m.defenses.see_invisible);
    let src = std::fs::read_to_string(data_monster().join("amazon.lua")).unwrap();
    assert!(src.contains("paralyze = false"));
    assert!(src.contains("outfit = false"));
}

#[test]
fn ancient_scarab_lua_paralyze_outfit_life_drain() {
    if !data_monster().join("ancient_scarab.lua").is_file() {
        return;
    }
    let m = parse_file("ancient_scarab");
    assert!(m.defenses.immunity_paralyze);
    assert!(m.defenses.immunity_outfit);
    assert!(m.defenses.immunity_life_drain);
    assert!(m.defenses.see_invisible);
}

#[test]
fn red_butterfly_lua_name_and_title() {
    if !data_monster().join("red_butterfly.lua").is_file() {
        return;
    }
    let src = std::fs::read_to_string(data_monster().join("red_butterfly.lua")).unwrap();
    assert!(src.contains("name = \"Red Butterfly\""));
    assert!(src.contains("title = \"Butterfly\""));
    let (lookup, m) =
        parse_monster_lua_named(&src, "red_butterfly.lua", &empty_items()).expect("parse");
    assert_eq!(lookup, "Red Butterfly");
    assert_eq!(m.name, "Butterfly");
}

#[test]
fn giant_spider_lua_summons() {
    if !data_monster().join("giant_spider.lua").is_file() {
        return;
    }
    let m = parse_file("giant_spider");
    assert_eq!(m.max_summons, 2);
    assert_eq!(m.summons.len(), 1);
    assert_eq!(m.summons[0].name, "Poison Spider");
    assert_eq!(m.summons[0].delay, 10);
    assert_eq!(m.summons[0].max, 2);
}

#[test]
fn warlock_lua_spell_names() {
    if !data_monster().join("warlock.lua").is_file() {
        return;
    }
    let m = parse_file("warlock");
    let names: Vec<_> = m
        .attack_spells
        .iter()
        .map(|s| spell_attr(s, "name").unwrap_or(""))
        .collect();
    assert_eq!(
        names,
        vec![
            "melee",
            "energy",
            "firefield",
            "firefield",
            "fire",
            "speed",
            "manadrain",
            "physical",
        ]
    );
    assert_eq!(spell_attr(&m.attack_spells[1], "delay"), Some("8"));
    assert_eq!(spell_attr(&m.attack_spells[5], "duration"), Some("40000"));
    assert_eq!(
        spell_attr(&m.attack_spells[5], "speedvariation"),
        Some("20")
    );
    assert_eq!(
        spell_child(&m.attack_spells[1], "areaeffect"),
        Some("energy")
    );
    assert_eq!(m.defenses.spells.len(), 2);
    assert_eq!(spell_attr(&m.defenses.spells[0], "name"), Some("invisible"));
}

#[test]
fn all_lua_monsters_emit_parse_round_trip() {
    let dir = data_monster();
    if !dir.join("dragon.lua").is_file() {
        return;
    }
    let items = repo_items();
    let mut n = 0usize;
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("read dir")
        .filter_map(std::result::Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("lua"))
        .filter(|p| {
            !p.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .contains('#')
        })
        .collect();
    files.sort();
    for path in files {
        n += 1;
        let src = std::fs::read_to_string(&path).expect("read");
        let file = path.display().to_string();
        let (lookup, parsed) = parse_monster_lua_named(&src, &file, &items)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let emitted = emit_monster_lua(&lookup, &parsed, Some(&items));
        let again = parse_monster_lua(&emitted, &file, &items)
            .unwrap_or_else(|e| panic!("{} reparse: {e}", path.display()));
        assert_eq!(again.name, parsed.name, "{lookup}");
        assert_eq!(again.speed, parsed.speed, "{lookup}");
        assert_eq!(
            again.flags.lose_target_percent, parsed.flags.lose_target_percent,
            "{lookup}"
        );
        assert_eq!(
            again.flags.strategy_nearest, parsed.flags.strategy_nearest,
            "{lookup}"
        );
        assert_eq!(
            again.attack_spells.len(),
            parsed.attack_spells.len(),
            "{lookup}"
        );
        assert_eq!(again.summons, parsed.summons, "{lookup}");
        assert_eq!(again.max_summons, parsed.max_summons, "{lookup}");
        assert_eq!(again.loot.len(), parsed.loot.len(), "{lookup}");
        assert_eq!(again.talk_texts, parsed.talk_texts, "{lookup}");
        assert_eq!(
            again.defenses.immunity_paralyze, parsed.defenses.immunity_paralyze,
            "{lookup}"
        );
        assert_eq!(
            again.defenses.immunity_outfit, parsed.defenses.immunity_outfit,
            "{lookup}"
        );
        assert_eq!(
            again.defenses.immunity_life_drain, parsed.defenses.immunity_life_drain,
            "{lookup}"
        );
        assert_eq!(
            again.defenses.see_invisible, parsed.defenses.see_invisible,
            "{lookup}"
        );
        for (a, b) in again.attack_spells.iter().zip(parsed.attack_spells.iter()) {
            assert_spell_shape(a, b);
        }
    }
    assert_eq!(n, 160, "stock 772 pack size");
}

#[test]
fn load_dir_lua_keys_by_name_skips_hash_prefix() {
    let dir = data_monster();
    if !dir.join("dragon.lua").is_file() {
        return;
    }
    let items = repo_items();
    let db = load_monster_dir(&dir, &items).expect("load lua monsters");
    assert_eq!(db.monsters.len(), 160, "one type per lua file");
    let dragon = db.get_by_name("Dragon").expect("dragon");
    assert_eq!(dragon.name, "dragon");
    assert_eq!(dragon.speed, 45);
    let red = db.get_by_name("red butterfly").expect("red butterfly");
    assert_eq!(red.name, "Butterfly");
    let butterfly = db.get_by_name("butterfly").expect("butterfly");
    assert_eq!(butterfly.name, "butterfly");
    assert!(!butterfly.flags.summonable);
    let human = db.get_by_name("human").expect("human");
    assert_eq!(human.health_max, 150);
    assert!(!human.flags.summonable);
    assert!(!human.flags.illusionable);
    assert!(
        !db.monsters.values().any(|m| m.filename.contains('#')),
        "filenames with # must not load"
    );
    let amazon = db.get_by_name("amazon").expect("amazon");
    assert!(!amazon.defenses.immunity_fire);
    assert!(!amazon.defenses.immunity_paralyze);
    let scarab = db.get_by_name("ancient scarab").expect("ancient scarab");
    assert!(scarab.defenses.immunity_paralyze);
    assert!(scarab.defenses.immunity_outfit);
    assert!(scarab.defenses.immunity_life_drain);
}

#[test]
fn load_dir_duplicate_name_fails() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("tfs-mon-lua-dup-{nanos}"));
    std::fs::create_dir_all(&dir).unwrap();
    let src = "return { schema = 1, name = \"Rat\" }\n";
    std::fs::write(dir.join("a.lua"), src).unwrap();
    std::fs::write(dir.join("b.lua"), src).unwrap();
    let items = empty_items();
    let Err(err) = load_monster_dir(&dir, &items) else {
        panic!("duplicate name should fail")
    };
    let msg = err.to_string();
    assert!(msg.contains("duplicate"), "{msg}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn charged_loot_has_no_sub_type_and_kickers_stay_pushable() {
    if !data_monster().join("demon.lua").is_file() {
        return;
    }
    // A 7.72 `Inventory` row has no sub type: a might ring (20 charges) from demon loot must
    // not carry its charges as a loot sub type (which the spawn roll wrote as a duration).
    let demon = parse_file("demon");
    let ring = demon
        .loot
        .iter()
        .find(|b| b.id == 3048)
        .expect("demon might ring");
    assert_eq!(ring.sub_type, 0);
    // deathslicer.mon: `KickCreatures` without `Unpushable` (`operate.cc` `CheckMoveObject`).
    let slicer = parse_file("deathslicer");
    assert!(slicer.flags.can_push_creatures);
    assert!(slicer.flags.pushable);
}

#[test]
fn parses_elements_and_8_1_immunities() {
    let src = r#"
return {
  schema = 1,
  name = "Frosty",
  immunities = { fire = true, ice = true, holy = false, death = true },
  elements = { physical = 90, energy = 110, ice = 0, drown = 0, life_drain = 50 },
}
"#;
    let m = parse_monster_lua(src, "frosty.lua", &empty_items()).expect("parse");
    let d = &m.defenses;
    assert!(d.immunity_fire && d.immunity_ice && d.immunity_death);
    assert!(!d.immunity_holy);
    assert_eq!(d.elements.physical, 90);
    assert_eq!(d.elements.energy, 110);
    assert_eq!(d.elements.ice, 0);
    assert_eq!(d.elements.drown, 0);
    assert_eq!(d.elements.life_drain, 50);
    assert_eq!(d.elements.fire, 100, "missing key is 100");
    assert_eq!(
        d.elements
            .percent(tfs_rust_common::enums::CombatType::Energy),
        110
    );

    let again = parse_monster_lua(
        &emit_monster_lua("Frosty", &m, None),
        "frosty.lua",
        &empty_items(),
    )
    .expect("reparse");
    assert_eq!(again.defenses.elements, d.elements);
    assert!(again.defenses.immunity_ice && again.defenses.immunity_death);
    assert!(!again.defenses.immunity_holy);

    let typo = "return { schema = 1, name = \"Typo\", elements = { frie = 110 } }";
    assert!(
        parse_monster_lua(typo, "typo.lua", &empty_items()).is_err(),
        "unknown element keys are an error"
    );
}

#[test]
fn a_7_72_file_has_no_elements() {
    if !data_monster().join("dragon.lua").is_file() {
        return;
    }
    let dragon = parse_file("dragon");
    assert!(dragon.defenses.elements.is_neutral());
    assert!(!dragon.defenses.immunity_ice);
    let emitted = emit_monster_lua("dragon", &dragon, None);
    assert!(!emitted.contains("elements"), "7.72 files stay as they are");
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load_version(
    v: impl Into<tfs_rust_common::MechanicsVersion>,
    items: &ItemDatabase,
) -> MonsterDatabase {
    let paths = tfs_rust_common::DataPaths::for_version(repo_root().join("data"), v);
    MonsterDatabase::load_paths(&paths, items).expect("load monsters")
}

#[test]
fn monsters_860_overlay_has_the_8_60_creatures() {
    use tfs_rust_common::ProtocolVersion;
    let root = repo_root();
    let overlay = root.join("data/versions/860/monster");
    if !overlay.join("dragon.lua").is_file() {
        return;
    }
    let items =
        ItemDatabase::load_version(&root.join("data"), tfs_rust_common::ProtocolVersion::V860)
            .expect("items");
    let db = load_version(ProtocolVersion::V860, &items);
    let base = load_monster_dir(&root.join("data/monster"), &items).expect("base");
    assert_eq!(base.monsters.len(), 160);
    // Two only the 8.0 folder has: Ghazbaran and the magic pillar.
    assert_eq!(
        db.monsters.len(),
        160 + 285 + 2,
        "the monsters of 7.8 to 8.60"
    );
    assert!(!base.monsters.contains_key("frost dragon"));

    // TibiaWiki "Frost Dragon", 2010: hp 1800, exp 2100.
    let frost = db.get_by_name("frost dragon").expect("frost dragon");
    assert_eq!((frost.health_max, frost.experience), (1800, 2100));
    assert!(frost.defenses.immunity_ice && frost.defenses.immunity_fire);

    // TibiaWiki "Dragon", 2010-08-22: hp 1000, exp 700, earth 20%, fire 0%, energy 80%,
    // ice 110%; 8.x loot: dragon's tail, green dragon leather / scale, strong health potion.
    let dragon = db.get_by_name("dragon").expect("dragon");
    assert_eq!((dragon.health_max, dragon.experience), (1000, 700));
    let d = &dragon.defenses;
    assert!(d.immunity_fire && !d.immunity_poison);
    assert_eq!(
        (d.elements.earth, d.elements.energy, d.elements.ice),
        (20, 80, 110)
    );
    let ids: Vec<u32> = dragon.loot.iter().map(|b| b.id).collect();
    for id in [11457, 5877, 5920, 20236, 3031, 3416] {
        assert!(ids.contains(&id), "dragon loot {id}");
    }
    assert!(!ids.contains(&3286), "no mace on the 8.60 page");
    let ham = dragon
        .loot
        .iter()
        .find(|b| b.id == 3583)
        .expect("dragon ham");
    assert_eq!((ham.chance, ham.countmax), (45000, 3), "7.72 chance kept");

    // Warlock: 3500 hp, ice immune, earth 5%.
    let warlock = db.get_by_name("warlock").expect("warlock");
    assert_eq!(warlock.health_max, 3500);
    assert!(warlock.defenses.immunity_ice && !warlock.defenses.immunity_poison);
    assert_eq!(warlock.defenses.elements.earth, 5);

    // Every overlay loot row is a catalog item (none skipped on load).
    for entry in std::fs::read_dir(&overlay).expect("overlay") {
        let path = entry.expect("entry").path();
        let src = std::fs::read_to_string(&path).expect("read");
        let (name, m) = parse_monster_lua_named(&src, &path.display().to_string(), &items)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let rows = src
            .lines()
            .filter(|l| l.trim_start().starts_with("{ id ="))
            .count();
        assert_eq!(
            m.loot.len(),
            rows,
            "{name}: every loot id is in the 8.60 catalog"
        );
        assert!(db.get_by_name(&name).is_some(), "{name} is in the 8.60 set");
    }
}

/// 7.4 dwarf guards give 170 experience (docs/740.md). The rest of the file must stay the
/// 7.72 one, so a later fix to the base is not lost in the copy.
#[test]
fn dwarf_guard_740_differs_only_in_experience() {
    use tfs_rust_common::{MechanicsVersion, ProtocolVersion};
    let items = repo_items();
    let experience = |db: &MonsterDatabase| db.get_by_name("dwarf guard").expect("row").experience;
    let old = load_version(MechanicsVersion::V740, &items);
    let base = load_version(ProtocolVersion::V772, &items);
    assert_eq!((experience(&old), experience(&base)), (170, 165));
    assert_eq!(old.monsters.len(), base.monsters.len());

    let lines = |rel: &str| -> Vec<String> {
        std::fs::read_to_string(repo_root().join(rel))
            .expect("monster file")
            .lines()
            .filter(|l| !l.starts_with("--"))
            .map(str::to_owned)
            .collect()
    };
    let old = lines("data/versions/740/monster/dwarf_guard.lua");
    let base = lines("data/monster/dwarf_guard.lua");
    assert_eq!(old.len(), base.len());
    let changed: Vec<&str> = old
        .iter()
        .zip(&base)
        .filter(|(a, b)| a != b)
        .map(|(a, _)| a.trim())
        .collect();
    assert_eq!(changed, ["experience = 170,"]);
}

/// 7.4 demons drop 1 to 6 coconuts, 40% of the time (docs/740.md). The rest of the file must
/// stay the 7.72 one.
#[test]
fn demon_740_differs_only_in_coconuts() {
    use tfs_rust_common::{MechanicsVersion, ProtocolVersion};
    const COCONUT: u32 = 3589;
    let items = repo_items();
    let loot = |db: &MonsterDatabase| -> Vec<(u32, i32, i32)> {
        let demon = db.get_by_name("demon").expect("demon");
        demon
            .loot
            .iter()
            .map(|b| (b.id, b.chance, b.countmax))
            .collect()
    };
    let old = loot(&load_version(MechanicsVersion::V740, &items));
    let base = loot(&load_version(ProtocolVersion::V772, &items));
    assert!(base.iter().all(|row| row.0 != COCONUT));
    // The first row is rolled last, so the coconuts never take the place of other loot.
    assert_eq!(old[0], (COCONUT, 40000, 6));
    assert_eq!(old[1..], base);

    let rest = |rel: &str| -> Vec<String> {
        std::fs::read_to_string(repo_root().join(rel))
            .expect("monster file")
            .lines()
            .filter(|l| !l.starts_with("--") && !l.contains("{ id = 3589,"))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(
        rest("data/versions/740/monster/demon.lua"),
        rest("data/monster/demon.lua")
    );
}

/// 7.4 has the old decorative wands instead of the 7.6 ones, and no worms (docs/740.md). Every
/// copy must stay the 7.72 file apart from its wand and worm rows.
#[test]
fn monsters_740_differ_only_in_wand_and_worm_loot() {
    const WANDS: [u16; 11] = [
        3065, 3066, 3067, 3069, 3070, 3071, 3072, 3073, 3074, 3075, WORM,
    ];
    const WORM: u16 = 3492;
    let split = |path: &std::path::Path| -> (Vec<String>, Vec<u16>) {
        let mut wands = Vec::new();
        let rest = std::fs::read_to_string(path)
            .expect("monster file")
            .lines()
            .filter(|l| !l.starts_with("--"))
            .filter(|l| {
                let id = l
                    .trim_start()
                    .strip_prefix("{ id = ")
                    .and_then(|r| r.split(',').next()?.parse().ok())
                    .filter(|id| WANDS.contains(id));
                wands.extend(id);
                id.is_none()
            })
            .map(str::to_owned)
            .collect();
        (rest, wands)
    };
    let mut drops = Vec::new();
    for entry in std::fs::read_dir(repo_root().join("data/monster")).expect("monsters") {
        let base = entry.expect("entry").path();
        if base.extension().is_none_or(|e| e != "lua") {
            continue;
        }
        let name = base.file_name().expect("name").to_str().expect("utf-8");
        let old = repo_root().join("data/versions/740/monster").join(name);
        let (base_rest, base_wands) = split(&base);
        if !old.is_file() {
            assert!(
                base_wands.is_empty(),
                "{name} drops a 7.6 wand or a worm in 7.4"
            );
            continue;
        }
        let (old_rest, old_wands) = split(&old);
        // These two have their own tests above.
        if !["dwarf_guard.lua", "demon.lua"].contains(&name) {
            assert_eq!(old_rest, base_rest, "{name}");
        }
        drops.extend(old_wands.into_iter().map(|id| (name.to_owned(), id)));
    }
    drops.sort();
    let drops: Vec<(&str, u16)> = drops.iter().map(|(n, id)| (n.as_str(), *id)).collect();
    assert_eq!(
        drops,
        [
            ("behemoth.lua", 3072),
            ("fire_devil.lua", 3075),
            ("ghost.lua", 3066),
            ("necromancer.lua", 3070),
            ("orc_shaman.lua", 3074),
            ("rahemos.lua", 3069),
            ("warlock.lua", 3069),
        ]
    );
}

#[test]
fn monsters_772_ignore_the_860_overlay() {
    use tfs_rust_common::ProtocolVersion;
    if !data_monster().join("dragon.lua").is_file() {
        return;
    }
    let items = repo_items();
    for v in [ProtocolVersion::V772, ProtocolVersion::V800] {
        let db = load_version(v, &items);
        let base = load_monster_dir(&data_monster(), &items).expect("base");
        // 8.0 adds the monsters of its new areas. Those of 7.72 stay, some with more loot.
        let new = if v == ProtocolVersion::V800 { 128 } else { 0 };
        assert_eq!(db.monsters.len(), base.monsters.len() + new);
        for (key, m) in &base.monsters {
            let o = db.monsters.get(key).expect("same creatures");
            assert_eq!(
                (o.health_max, o.experience),
                (m.health_max, m.experience),
                "{key} on {v:?}"
            );
            for block in &m.loot {
                let kept = |b: &&LootBlock| (b.id, b.chance) == (block.id, block.chance);
                assert!(o.loot.iter().any(|b| kept(&b)), "{key} drops {}", block.id);
            }
            if v == ProtocolVersion::V772 {
                assert_eq!(o.filename, m.filename, "{key} loads from data/monster");
            }
        }
        let dragon = db.get_by_name("dragon").expect("dragon");
        assert!(dragon.defenses.immunity_poison);
        assert!(dragon.defenses.elements.is_neutral());
        assert!(dragon.loot.iter().any(|b| b.id == 3286), "7.72 mace");
        let warlock = db.get_by_name("warlock").expect("warlock");
        assert_eq!(warlock.health_max, 3200);
    }
}

#[test]
fn events_name_the_scripts_of_a_monster() {
    let src = r#"return { schema = 1, name = "Boss", events = { "BossHit", "BossDeath" } }"#;
    let boss = parse_monster_lua(src, "boss.lua", &empty_items()).expect("parse");
    assert_eq!(boss.events, ["BossHit", "BossDeath"]);
    assert!(parse_file("dragon").events.is_empty());
}

/// 7.72 gives its traps a `GoStrength` of -1. With the 0 of TFS they walk about, only slowly.
#[test]
fn what_cannot_move_has_a_speed_below_zero() {
    use tfs_rust_common::ProtocolVersion;
    let traps = ["flamethrower", "magicthrower", "lavahole"];
    let old = ["magic pillar"];
    let new = ["deaththrower", "eye of the seven", "hell hole", "pillar"];
    for (version, more) in [
        (ProtocolVersion::V800, &old[..]),
        (ProtocolVersion::V860, &new[..]),
    ] {
        let items = ItemDatabase::load_version(&repo_root().join("data"), version).expect("items");
        let db = load_version(version, &items);
        for name in traps.iter().chain(more) {
            let monster = db.get_by_name(name).expect(name);
            assert_eq!(monster.speed, -1, "{name} on {version:?}");
        }
    }
}

/// Speeds are those of 7.72: `GoStrength`, and per cent in spells. A source with the numbers of TFS has
/// `2 * GoStrength + 80` and per mille, which made the arena of 8.0 run at double speed and more.
#[test]
fn speeds_of_8_0_and_8_60_are_not_those_of_tfs() {
    use tfs_rust_common::ProtocolVersion;
    let data = repo_root().join("data");
    let speeds = |v: ProtocolVersion| {
        let items = ItemDatabase::load_version(&data, v).expect("items");
        let db = load_version(v, &items);
        let speeds = db.monsters.iter().map(|(key, m)| (key.clone(), m.speed));
        speeds.collect::<std::collections::HashMap<_, _>>()
    };
    let (old, new) = (speeds(ProtocolVersion::V800), speeds(ProtocolVersion::V860));
    for (name, speed) in old {
        assert!(speed <= 230, "{name}: {speed}, the fastest of 7.72 has 230");
        if let Some(&later) = new.get(&name).filter(|s| **s > 0) {
            assert_ne!(speed, 2 * later + 80, "{name}");
        }
    }
    let mut spells = 0;
    for version in ["800", "860"] {
        let folder = data.join("versions").join(version).join("monster");
        for file in std::fs::read_dir(folder).expect("monsters") {
            let path = file.expect("file").path();
            let text = std::fs::read_to_string(&path).expect("text");
            for line in text.lines().filter(|l| l.starts_with("    ")) {
                let value = line.trim().strip_prefix("speed = ");
                if let Some(value) = value.and_then(|v| v.trim_end_matches(',').parse::<i32>().ok())
                {
                    assert!((-135..=200).contains(&value), "{path:?}: {value}");
                    spells += 1;
                }
            }
        }
    }
    assert!(spells > 100, "{spells} spells");
}
