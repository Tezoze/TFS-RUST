use crate::groups::GroupDatabase;
use crate::house_prices::{HousePrices, load_house_prices};
use crate::houses_xml::{HouseXmlEntry, load_houses_xml};
use crate::items::ItemDatabase;
use crate::monsters::MonsterDatabase;
use crate::mounts::MountDatabase;
use crate::otbm::{MapData, OtbmFile, OtbmLoader};
use crate::outfits::OutfitDatabase;
use crate::quests::QuestCatalog;
use crate::raids::{RaidCatalog, load_raids_in};
use crate::spawns::load_spawn_xml;
use crate::vocations::VocationRegistry;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tfs_rust_common::error::Result;
use tfs_rust_common::{DataPaths, MechanicsVersion};
use tracing::info;

pub struct Content {
    pub items: Arc<ItemDatabase>,
    pub monsters: MonsterDatabase,
    pub vocations: VocationRegistry,
    pub outfits: OutfitDatabase,
    pub mounts: MountDatabase,
    pub groups: GroupDatabase,
    pub map: MapData,
    /// Node tree + file bytes; tiles are streamed in `Map::from_otbm` (no HashMap stage).
    pub otbm: OtbmFile,
    /// `{map}-houses.xml` entries (`Houses::loadHousesXML`). Empty when the file is missing.
    pub houses: Vec<HouseXmlEntry>,
    /// `{world}/house-prices.ron` area SQM table. `None` when the file is missing.
    pub house_prices: Option<HousePrices>,
    /// `{map}-travel.ron`: NPC destinations of this map. Empty when the file is missing.
    pub travel: crate::npcs::TravelMoves,
    /// `data/raids/raids.xml` catalog. Empty when the file is missing.
    pub raids: RaidCatalog,
    /// `data/XML/quests.xml` — quest-storage toast (`800src/quests.cpp`). Empty if missing.
    pub quests: QuestCatalog,
}

/// Load server content. `map_otbm_relative` is under `data_dir` (e.g. `world/world.otbm`);
/// default for this repo’s data pack: `world/forgotten.otbm`.
///
pub async fn load_all(
    data_dir: &Path,
    map_otbm_relative: Option<&str>,
    version: MechanicsVersion,
) -> Result<Content> {
    let map = map_otbm_relative.unwrap_or("world/forgotten.otbm");
    load_paths(DataPaths::for_version(data_dir, version), map).await
}

/// Load server content through the layers of `data_paths`; `map_rel` is the map file relative
/// to a layer. The files beside the map come from [`DataPaths::folders_beside`].
pub async fn load_paths(data_paths: DataPaths, map_rel: &str) -> Result<Content> {
    info!(
        version = data_paths.version().raw(),
        "starting concurrent content pipeline"
    );

    let voc_path = data_paths.file(crate::vocations::VOCATIONS_FILE);
    let groups_path = data_paths.file("defs/groups.lua");
    let out_path = data_paths.file("XML/outfits.xml");
    let mounts_path = data_paths.file("XML/mounts.xml");
    let map_path = data_paths.file(map_rel);
    let map_path_for_task = map_path.clone();
    let map_dir = Path::new(map_rel).parent().unwrap_or_else(|| Path::new(""));
    let beside = data_paths.folders_beside(&map_path, map_dir);
    let find = |name: &str| beside.iter().map(|d| d.join(name)).find(|p| p.is_file());
    let own_map = data_paths.own_level(&map_path) > 0;
    let raids_paths = data_paths.clone();
    let quests_path = data_paths.optional_file("XML/quests.xml");

    let items_paths = data_paths.clone();
    let items_future = tokio::task::spawn_blocking(move || ItemDatabase::load_paths(&items_paths));

    let vocs_future = tokio::task::spawn_blocking(move || VocationRegistry::load(&voc_path));

    let out_future = tokio::task::spawn_blocking(move || OutfitDatabase::load(&out_path));

    let mounts_future = tokio::task::spawn_blocking(move || MountDatabase::load(&mounts_path));

    let groups_future = tokio::task::spawn_blocking(move || GroupDatabase::load(&groups_path));

    let map_future = tokio::task::spawn_blocking(move || OtbmLoader::open(&map_path_for_task));

    let (items_res, vocs_res, out_res, mounts_res, groups_res, map_res) = tokio::join!(
        items_future,
        vocs_future,
        out_future,
        mounts_future,
        groups_future,
        map_future
    );

    let items = Arc::new(items_res.unwrap()?);
    // Ground walk speed is `ItemType.speed` from the version's item catalog.
    let items_for_monsters = Arc::clone(&items);
    let monsters_future = tokio::task::spawn_blocking(move || {
        MonsterDatabase::load_paths(&data_paths, items_for_monsters.as_ref())
    });
    let monsters = monsters_future.await.unwrap()?;

    let otbm = map_res.unwrap()?;
    let mut map = otbm.map_data();
    let stem = map_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("world");
    // C++ `IOMap::loadSpawns`: the name in the OTBM (`OTBM_ATTR_EXT_SPAWN_FILE`), or
    // `{map}-spawn.xml` (`iomap.h`). In an own folder the map's own name comes first: a map
    // copied in an editor still carries the name of the map it was made from.
    let mut spawn_names: Vec<String> = map.spawn_file.clone().into_iter().collect();
    spawn_names.push(format!("{stem}-spawn.xml"));
    if own_map {
        spawn_names.reverse();
    }
    spawn_names.dedup();
    let spawn_files: Vec<PathBuf> = spawn_names.iter().filter_map(|name| find(name)).collect();
    if let [used, ignored, ..] = &spawn_files[..] {
        tracing::warn!(used = %used.display(), ignored = %ignored.display(), "the map has two spawn files");
    }
    let named = map.spawn_file.as_ref().filter(|_| !own_map);
    if let Some(name) = named.filter(|name| find(name).is_none() && !spawn_files.is_empty()) {
        tracing::warn!(otbm_spawn = %name, used = ?spawn_files, "OTBM spawn file missing; using map stem fallback");
    }
    match spawn_files.into_iter().next() {
        Some(path) => add_spawns(&mut map, &path)?,
        None => tracing::warn!(names = ?spawn_names, dirs = ?beside, "no spawn XML found for map"),
    }
    // Spawns an operator adds to a map without a copy of its spawn file. They come last, so
    // the map's own spawns keep their order.
    for dir in beside.iter().rev() {
        let path = dir.join(format!("{stem}-spawn-extra.xml"));
        if path.is_file() {
            add_spawns(&mut map, &path)?;
        }
    }

    // Associated house XML is `{mapName}-houses.xml` next to the OTBM
    // (`forgotten` → `forgotten-houses.xml`). TFS `iomap.h` uses `{map}-house.xml`;
    // OTBM `OTBM_ATTR_EXT_HOUSE_FILE` is a last-resort path.
    let house_path = resolve_house_xml_path(&beside, stem, map.house_file.as_deref());

    let houses = if let Some(house_path) = house_path {
        info!(house_file = %house_path.display(), "loading house XML");
        load_houses_xml(&house_path)?
    } else {
        Vec::new()
    };

    let house_prices = find("house-prices.ron")
        .map(|path| load_house_prices(&path))
        .transpose()?;

    let travel = match find(&format!("{stem}-travel.ron")) {
        Some(path) => crate::npcs::TravelMoves::load(&path)?,
        None => crate::npcs::TravelMoves::default(),
    };

    let raids = match load_raids_in(&raids_paths) {
        Ok(catalog) => catalog,
        Err(e) => {
            tracing::warn!(error = %e, "raid catalog load failed; continuing with empty catalog");
            RaidCatalog::default()
        }
    };

    let quests = if let Some(quests_path) = quests_path {
        match QuestCatalog::load(&quests_path) {
            Ok(catalog) => catalog,
            Err(e) => {
                tracing::warn!(error = %e, "quest catalog load failed; continuing with empty catalog");
                QuestCatalog::default()
            }
        }
    } else {
        QuestCatalog::default()
    };

    info!("Content pipeline loaded successfully.");

    Ok(Content {
        items,
        monsters,
        vocations: vocs_res.unwrap()?,
        outfits: out_res.unwrap()?,
        mounts: mounts_res.unwrap()?,
        groups: groups_res.unwrap()?,
        map,
        otbm,
        houses,
        house_prices,
        travel,
        raids,
        quests,
    })
}

fn add_spawns(map: &mut MapData, path: &Path) -> Result<()> {
    let zones = load_spawn_xml(path)?;
    info!(
        spawn_file = %path.display(),
        zones = zones.len(),
        entries = zones.iter().map(|z| z.entries.len()).sum::<usize>(),
        "loaded spawn XML"
    );
    map.spawn_zones.extend(zones);
    Ok(())
}

/// Names of the files the pipeline looks for beside the map `stem`.
pub fn names_beside_map(stem: &str, map: &MapData) -> Vec<String> {
    let mut names = house_xml_candidate_names(stem, map.house_file.as_deref());
    names.extend(map.spawn_file.clone());
    names.push("house-prices.ron".to_string());
    names.extend(
        [".otbm", "-spawn.xml", "-spawn-extra.xml", "-travel.ron"]
            .map(|end| format!("{stem}{end}")),
    );
    names
}

/// House XML next to the OTBM: `{stem}-houses.xml`, then TFS `{stem}-house.xml`, then OTBM attr.
pub(crate) fn house_xml_candidate_names(stem: &str, otbm_house: Option<&str>) -> Vec<String> {
    let mut names = vec![format!("{stem}-houses.xml"), format!("{stem}-house.xml")];
    if let Some(rel) = otbm_house.map(str::trim).filter(|s| !s.is_empty()) {
        let leaf = Path::new(rel)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(rel);
        if !names.iter().any(|n| n == leaf || n == rel) {
            names.push(rel.to_string());
        }
    }
    names
}

fn resolve_house_xml_path(
    beside: &[PathBuf],
    stem: &str,
    otbm_house: Option<&str>,
) -> Option<PathBuf> {
    let names = house_xml_candidate_names(stem, otbm_house);
    for dir in beside {
        if let Some(path) = names.iter().map(|n| dir.join(n)).find(|p| p.is_file()) {
            return Some(path);
        }
    }
    tracing::warn!(
        dirs = ?beside,
        stem,
        "no house XML found for map"
    );
    None
}

#[cfg(test)]
mod tests {
    use super::house_xml_candidate_names;

    #[test]
    fn house_xml_prefers_plural_houses_file() {
        let names = house_xml_candidate_names("forgotten", None);
        assert_eq!(names[0], "forgotten-houses.xml");
        assert_eq!(names[1], "forgotten-house.xml");
        let names = house_xml_candidate_names("map", Some("map-houses.xml"));
        assert_eq!(names[0], "map-houses.xml");
        assert!(!names.iter().skip(1).any(|n| n == "map-houses.xml"));
    }
}
