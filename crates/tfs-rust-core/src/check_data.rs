//! `tfs-rust --check-data`: read the config and all content as a start does, without a
//! database, a port or a world.
//!
//! Mistakes are logged as warnings and errors like at a start; the caller counts them. What a
//! script does when it runs is not checked.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::DataPaths;
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::monsters::MonsterDatabase;
use tfs_rust_content::otb::ItemType;
use tfs_rust_content::pipeline::Content;
use tfs_rust_content::raids::RaidWave;
use tfs_rust_content::spawns::SpawnEntry;
use tfs_rust_content::spell_rule::SpellRule;
use tfs_rust_content::spells::SpellRegistry;

use crate::config::{DbConfig, MysqlPoolConfig};
use crate::native_spell_combat::{NativeSpellCombatRegistry, SpellRuns};
use crate::run_server;

/// Returns the report to print. An error is what would stop a start.
pub async fn check_data() -> anyhow::Result<String> {
    crate::lua::scope::register_lua_mutation_hooks();
    let start = run_server::load_config()?;
    let config = &start.config;
    MysqlPoolConfig::from_config(config).map_err(|e| anyhow::anyhow!("config: {e}"))?;
    if std::env::var_os("DATABASE_URL").is_none() {
        DbConfig::from_config(config).map_err(|e| anyhow::anyhow!("config: {e}"))?;
    }
    let paths = run_server::data_paths(start.mechanics_version);
    let map_rel = run_server::resolve_map_relative_path(config, &paths)?;
    let mut content = tfs_rust_content::pipeline::load_paths(paths.clone(), &map_rel)
        .await
        .map_err(|e| anyhow::anyhow!("content load: {e}"))?;
    run_server::house_rent_policy(config, content.house_prices.take())?;

    let travel = std::mem::take(&mut content.travel);
    let boot = run_server::boot_lua(config, &paths, &mut content.items, travel)?;
    crate::formulas::load_mechanics(paths.root(), paths.version());
    run_server::load_tables(&paths);
    warn_about_unknown_creatures(&content, &boot.npc_database);
    for (spell, monster) in unknown_spell_monsters(&boot.spell_registry, &content.monsters) {
        tracing::warn!("the spell or rune {spell} raises a monster that does not exist: {monster}");
    }
    for (id, name, problem) in unfit_items(&content.items) {
        tracing::warn!(id, name, "{problem}");
    }
    warn_about_unlisted_raids(&content, &paths);

    let mut out = String::new();
    let _ = writeln!(
        out,
        "Client {}, rules {}, map {}",
        start.protocol_version,
        start.mechanics_version,
        paths.file(&map_rel).display()
    );
    let _ = writeln!(
        out,
        "Loaded {} items, {} monsters, {} NPCs, {} spells, {} runes, {} raids, \
         {} spawns",
        content.items.items.len(),
        content.monsters.monsters.len(),
        boot.npc_database.len(),
        boot.spell_registry.instant_by_words.len(),
        boot.spell_registry.runes_by_id.len(),
        content.raids.by_name.len(),
        content.map.spawn_zones.len(),
    );
    let combats = NativeSpellCombatRegistry::from_compiled(
        tfs_rust_lua::compile_native_spell_combats_in(&paths, &boot.script_files),
    );
    let runs = SpellRuns::of(&boot.spell_registry, &combats, &boot.script_files);
    out.push_str(&list_spells(&runs));

    let mut items = slotmap::SlotMap::with_key();
    crate::map::Map::from_otbm(content.otbm, Arc::as_ref(&content.items), &mut items)
        .map_err(|e| anyhow::anyhow!("OTBM tile load: {e}"))?;
    Ok(out)
}

/// Which spells and runes run natively, and which run their Lua script.
fn list_spells(runs: &SpellRuns) -> String {
    let mut out = String::new();
    for (names, what) in [
        (&runs.rule, "run natively, by their rule"),
        (&runs.combat, "run natively, as a simple combat script"),
        (&runs.lua, "run in Lua"),
    ] {
        let _ = write!(out, "{} spells and runes {what}", names.len());
        let mut width = usize::MAX;
        for (i, name) in names.iter().enumerate() {
            out.push_str(if i == 0 { ":" } else { "," });
            if width.saturating_add(name.len()) > 96 {
                out.push_str("\n   ");
                width = 3;
            }
            let _ = write!(out, " {name}");
            width += name.len() + 2;
        }
        out.push('\n');
    }
    out
}

/// Spawns and raids that name a creature the content does not have.
fn warn_about_unknown_creatures(content: &Content, npcs: &tfs_rust_content::npcs::NpcDatabase) {
    let mut monsters = BTreeSet::new();
    let mut unknown_npcs = BTreeSet::new();
    let mut monster = |name: &str| {
        if content.monsters.get_by_name(name).is_none() {
            monsters.insert(name.to_string());
        }
    };
    for entry in content.map.spawn_zones.iter().flat_map(|z| &z.entries) {
        match entry {
            SpawnEntry::Monster { name, .. } => monster(name),
            SpawnEntry::Monsters { monsters, .. } => monsters.iter().for_each(|m| monster(&m.name)),
            SpawnEntry::Npc { name, .. } => {
                if npcs.get_by_name(name).is_none() {
                    unknown_npcs.insert(name.clone());
                }
            }
        }
    }
    for wave in content.raids.by_name.values().flat_map(|r| &r.waves) {
        match wave {
            RaidWave::SingleSpawn { name, .. } => monster(name),
            RaidWave::AreaSpawn { monsters, .. } => monsters.iter().for_each(|m| monster(&m.name)),
            RaidWave::Announce { .. } | RaidWave::Script { .. } => {}
        }
    }
    if !monsters.is_empty() {
        tracing::warn!(names = ?monsters, "spawns or raids name monsters that do not exist");
    }
    if !unknown_npcs.is_empty() {
        tracing::warn!(names = ?unknown_npcs, "spawns name NPCs that do not exist");
    }
}

/// Name of the spell and monster, for every `raiseDead` rule with a monster nobody knows.
fn unknown_spell_monsters(
    spells: &SpellRegistry,
    monsters: &MonsterDatabase,
) -> Vec<(String, String)> {
    let instants = spells
        .instant_by_words
        .values()
        .map(|spell| (&spell.name, &spell.rule));
    let runes = spells
        .runes_by_id
        .values()
        .map(|rune| (&rune.name, &rune.rule));
    let mut out: Vec<(String, String)> = instants
        .chain(runes)
        .filter_map(|(spell, rule)| match rule {
            Some(SpellRule::RaiseDead { monster, .. }) => Some((spell.clone(), monster.clone())),
            _ => None,
        })
        .filter(|(_, monster)| monsters.get_by_name(monster).is_none())
        .collect();
    out.sort();
    out
}

/// Id, name and problem of every item the client misreads. It reads one byte more for things that
/// stack or hold a liquid, and knows them by their look, so all items with the same look must
/// agree on that.
fn unfit_items(db: &ItemDatabase) -> Vec<(u16, String, String)> {
    let kind = |t: &ItemType| (t.stackable(), t.is_splash(), t.is_fluid_container());
    let mut items: Vec<&ItemType> = db.items.values().collect();
    // The item that has the look as its own number says what it is.
    items.sort_by_key(|t| (t.server_id != t.client_id, t.server_id));
    let mut looks: HashMap<u16, &ItemType> = HashMap::new();
    let mut out = Vec::new();
    for item in items {
        let look = *looks.entry(item.client_id).or_insert(item);
        if kind(look) != kind(item) {
            let problem = format!(
                "the client misreads this item: `Stackable` and the liquid kinds must be the same \
                 as on {} ({}), which has the same look",
                look.server_id, look.name
            );
            out.push((item.server_id, item.name.clone(), problem));
        }
    }
    out.sort();
    out
}

/// Raid files that no list names.
fn warn_about_unlisted_raids(content: &Content, paths: &DataPaths) {
    let listed: BTreeSet<&str> = content
        .raids
        .by_name
        .values()
        .map(|raid| raid.filename.as_str())
        .collect();
    let folders =
        std::iter::once(paths.root()).chain(paths.overlays().iter().map(PathBuf::as_path));
    for folder in folders {
        let files = std::fs::read_dir(folder.join("raids"))
            .into_iter()
            .flatten();
        for file in files.flatten().map(|entry| entry.path()) {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let is_raid = file.extension().is_some_and(|e| e == "xml") && name != "raids.xml";
            if is_raid && !name.starts_with('#') && !listed.contains(&*name) {
                tracing::warn!("{}: no raids.xml names this raid", file.display());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tfs_rust_common::ItemTypeId;

    #[test]
    fn items_the_client_misreads_are_found() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        for version in [
            tfs_rust_common::ProtocolVersion::V772,
            tfs_rust_common::ProtocolVersion::V860,
        ] {
            let mut db = ItemDatabase::load_version(&data, version).expect("items");
            assert_eq!(unfit_items(&db), [], "{version}: as shipped");
            let [coin, sword] = [3031, 3264].map(|id| db.items[&ItemTypeId(id)].clone());
            for (id, item, look) in [(45001, &sword, &coin), (45002, &coin, &coin)] {
                let mut item = item.clone();
                (item.server_id, item.client_id) = (id, look.client_id);
                db.items.insert(ItemTypeId(id), item);
            }
            let ids: Vec<u16> = unfit_items(&db).into_iter().map(|p| p.0).collect();
            assert_eq!(ids, [45001], "{version}");
        }
    }
}
