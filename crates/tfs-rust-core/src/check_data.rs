//! `tfs-rust --check-data`: read the config and all content as a start does, without a
//! database, a port or a world, and say what the own folders (`dataLayers`) change.
//!
//! Mistakes are logged as warnings and errors like at a start; the caller counts them. What a
//! script does when it runs is not checked.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tfs_rust_common::{DataPaths, OwnFileKind};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::otb::ItemType;
use tfs_rust_content::pipeline::Content;
use tfs_rust_content::raids::RaidWave;
use tfs_rust_content::spawns::SpawnEntry;

use crate::config::{DbConfig, MysqlPoolConfig};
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
    let paths = run_server::data_paths_from_config(config, start.mechanics_version)?;
    let map_rel = run_server::resolve_map_relative_path(config, &paths)?;
    let mut content = tfs_rust_content::pipeline::load_paths(paths.clone(), &map_rel)
        .await
        .map_err(|e| anyhow::anyhow!("content load: {e}"))?;
    run_server::house_rent_policy(config, content.house_prices.take())?;

    let travel = std::mem::take(&mut content.travel);
    let boot = run_server::boot_lua(config, &paths, &mut content.items, travel)?;
    crate::formulas::load_mechanics_in(&paths);
    run_server::load_tables(&paths);
    warn_about_unknown_creatures(&content, &boot.npc_database);
    warn_about_own_items(&content.items, &paths)?;
    warn_about_unlisted_raids(&content, &paths);

    let mut out = String::new();
    let _ = writeln!(
        out,
        "Client {}, rules {}, map {}",
        start.protocol_version,
        start.mechanics_version,
        paths.file(&map_rel).display()
    );
    list_own_files(&mut out, &paths, &unused_beside_map(&content, &map_rel));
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

    let mut items = slotmap::SlotMap::with_key();
    crate::map::Map::from_otbm(content.otbm, Arc::as_ref(&content.items), &mut items)
        .map_err(|e| anyhow::anyhow!("OTBM tile load: {e}"))?;
    Ok(out)
}

/// Tells which files under `world/` belong to a map that is not loaded.
fn unused_beside_map(content: &Content, map_rel: &str) -> impl Fn(&Path) -> bool {
    let map = Path::new(map_rel);
    let stem = map.file_stem().unwrap_or_default().to_string_lossy();
    let names = tfs_rust_content::pipeline::names_beside_map(&stem, &content.map);
    let folder = map.parent().map_or_default(Path::to_path_buf);
    let used: Vec<PathBuf> = names.iter().map(|name| folder.join(name)).collect();
    move |rel: &Path| rel.starts_with("world") && !used.iter().any(|u| u == rel)
}

fn list_own_files(out: &mut String, paths: &DataPaths, unused: &dyn Fn(&Path) -> bool) {
    if paths.own_layers().is_empty() {
        let _ = writeln!(out, "No own folders (dataLayers)");
    }
    for own in paths.own_layers() {
        let _ = writeln!(out, "Own folder {}", own.display());
        for file in paths.own_files(own) {
            let rel = file.rel.display();
            let _ = match file.kind {
                _ if unused(&file.rel) => {
                    writeln!(out, "  not used   {rel}  (another map's)")
                }
                OwnFileKind::New => writeln!(out, "  new        {rel}"),
                OwnFileKind::Replaces(below) => {
                    writeln!(out, "  replaces   {rel}  ({})", below.display())
                }
                OwnFileKind::AddsTo => writeln!(out, "  adds to    {rel}"),
                OwnFileKind::Removes => writeln!(out, "  removes    what {rel} lists"),
                OwnFileKind::NotRead => writeln!(out, "  NOT READ   {rel}"),
            };
        }
    }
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
            RaidWave::Announce { .. } => {}
        }
    }
    if !monsters.is_empty() {
        tracing::warn!(names = ?monsters, "spawns or raids name monsters that do not exist");
    }
    if !unknown_npcs.is_empty() {
        tracing::warn!(names = ?unknown_npcs, "spawns name NPCs that do not exist");
    }
}

/// How an item is sent must fit the look it has: the client reads one byte more for things that
/// stack or hold a liquid. The shipped catalog fits; checked is what own folders add or change.
fn warn_about_own_items(db: &ItemDatabase, paths: &DataPaths) -> anyhow::Result<()> {
    if paths.own_layers().is_empty() {
        return Ok(());
    }
    let shipped = ItemDatabase::load_version(paths.root(), paths.version())
        .map_err(|e| anyhow::anyhow!("items: {e}"))?;
    for (id, name, problem) in unfit_items(db, &shipped) {
        tracing::warn!(id, name, "{problem}");
    }
    Ok(())
}

/// Id, name and problem of every item in `db` that the client cannot show or misreads.
fn unfit_items(db: &ItemDatabase, shipped: &ItemDatabase) -> Vec<(u16, String, String)> {
    let kind = |t: &ItemType| (t.stackable(), t.is_splash(), t.is_fluid_container());
    let mut known: Vec<&ItemType> = shipped.items.values().collect();
    // Items may share a client id. The one that has it as its own number says what it is.
    known.sort_by_key(|t| (t.server_id != t.client_id, t.server_id));
    let mut looks: HashMap<u16, &ItemType> = HashMap::new();
    for item in known {
        looks.entry(item.client_id).or_insert(item);
    }
    let mut out = Vec::new();
    for (id, item) in &db.items {
        let before = shipped.items.get(id);
        if before.is_some_and(|b| b.client_id == item.client_id && kind(b) == kind(item)) {
            continue;
        }
        let problem = match looks.get(&item.client_id) {
            None => format!(
                "the client does not know the look {} of this item: give it the `disguise` of one \
                 it knows",
                item.client_id
            ),
            Some(look) if kind(look) != kind(item) => format!(
                "the client misreads this item: `Stackable` and the liquid kinds must be the same \
                 as on the item it looks like, {}",
                look.name
            ),
            Some(_) => continue,
        };
        out.push((id.get(), item.name.clone(), problem));
    }
    out.sort();
    out
}

/// Raid files of own folders that no list names.
fn warn_about_unlisted_raids(content: &Content, paths: &DataPaths) {
    let listed: BTreeSet<PathBuf> = content
        .raids
        .by_name
        .values()
        .map(|raid| Path::new("raids").join(&raid.filename))
        .collect();
    for own in paths.own_layers() {
        for file in paths.own_files(own) {
            let is_raid = file.rel.starts_with("raids") && file.rel != Path::new("raids/raids.xml");
            if is_raid && file.kind != OwnFileKind::NotRead && !listed.contains(&file.rel) {
                let path = own.join(&file.rel);
                tracing::warn!("{}: no raids.xml names this raid", path.display());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// New items and changed ones, whatever their id, against the catalog as shipped.
    #[test]
    fn items_the_client_cannot_show_are_found() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let own = std::env::temp_dir().join(format!("tfs-own-items-{}", std::process::id()));
        std::fs::create_dir_all(&own).expect("folder");
        let list = r#"ItemChanges(
            changed: [
                Change(id: 3264, add_flags: [Stackable]),
                Change(id: 3031, name: "coin"),
            ],
            added: [
                Item(id: 45000, name: "no look"),
                Item(id: 45001, name: "single coin", disguise: 3031),
                Item(id: 45002, name: "look of a new item", disguise: 45000),
                Item(id: 50000, name: "token", disguise: 3031, flags: [Stackable]),
            ],
        )"#;
        std::fs::write(own.join("item_changes.ron"), list).expect("items");
        for version in [
            tfs_rust_common::ProtocolVersion::V772,
            tfs_rust_common::ProtocolVersion::V860,
        ] {
            let paths = DataPaths::for_version(&data, version).with_own_layers(vec![own.clone()]);
            let db = ItemDatabase::load_paths(&paths).expect("own items");
            let shipped = ItemDatabase::load_version(&data, version).expect("items");
            let ids: Vec<u16> = unfit_items(&db, &shipped)
                .into_iter()
                .map(|p| p.0)
                .collect();
            assert_eq!(ids, [3264, 45000, 45001, 45002], "{version}");
            assert!(unfit_items(&shipped, &shipped).is_empty());
        }
        let _ = std::fs::remove_dir_all(own);
    }
}
