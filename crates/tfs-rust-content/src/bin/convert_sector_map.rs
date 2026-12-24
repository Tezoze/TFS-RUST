//! Convert a CipSoft sector map to OTBM, with its house and spawn files.
//!
//! ```text
//! convert-sector-map <runtime dir> <sector dir> <out.otbm> [options]
//!   --raw             keep everything; do not clean up after players
//!   --drop <ids>      also remove these review types (comma separated)
//!   --base <otbm>     7.7 OTBM for houses, scripts and towns (default data/world/forgotten.otbm)
//!   --log <dir>       where the change lists go (default <out>.log/ next to the map)
//!   --force           overwrite the map and the files beside it when they exist
//! ```
//!
//! `<runtime dir>` holds the 7.7 `dat/` and `origmap/`, the clean map the live one is
//! compared with. The 7.5 map is `runtime/map.bak`:
//! `convert-sector-map runtime runtime/map.bak data/world/map750-converted.otbm`.
//! `map750.otbm` itself is edited by hand and is no output of this program any more.

use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use tfs_rust_content::houses_xml::load_houses_xml;
use tfs_rust_content::otbm::OtbmLoader;
use tfs_rust_content::sector_map::clean::{Action, Change, Cleaner};
use tfs_rust_content::sector_map::companions::{
    fit_houses, fit_spawns, houses_xml, nearest_walkable, number_doors, walkable,
};
use tfs_rust_content::sector_map::old::{
    NPC_HOMES, link_beholder_lever, link_ghost_ship, old_houses, reset_levers,
};
use tfs_rust_content::sector_map::overlay::Overlay;
use tfs_rust_content::sector_map::types::ObjectTypes;
use tfs_rust_content::sector_map::write::{MapInfo, write_otbm};
use tfs_rust_content::sector_map::{binary, load_dir};

struct Args {
    runtime: PathBuf,
    sectors: PathBuf,
    out: PathBuf,
    base: PathBuf,
    log: PathBuf,
    raw: bool,
    force: bool,
    drop: HashSet<u16>,
}

/// Every file a conversion writes.
struct Outputs {
    map: PathBuf,
    spawns: PathBuf,
    houses: PathBuf,
    report: PathBuf,
    changes: PathBuf,
}

impl Outputs {
    fn new(map: &Path, log: &Path) -> Result<Self, Box<dyn Error>> {
        let stem = map
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("bad output name")?;
        Ok(Self {
            map: map.to_path_buf(),
            spawns: map.with_file_name(format!("{stem}-spawn.xml")),
            houses: map.with_file_name(format!("{stem}-houses.xml")),
            report: log.join("report.txt"),
            changes: log.join("changes.tsv"),
        })
    }

    /// The files that are already there; a link counts even when it leads nowhere.
    fn existing(&self) -> Vec<String> {
        [
            &self.map,
            &self.spawns,
            &self.houses,
            &self.report,
            &self.changes,
        ]
        .into_iter()
        .filter(|file| file.symlink_metadata().is_ok())
        .map(|file| file.display().to_string())
        .collect()
    }
}

fn args() -> Result<Args, Box<dyn Error>> {
    let world = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/world");
    let (mut paths, mut base, mut log) = (Vec::new(), world.join("forgotten.otbm"), None);
    let (mut raw, mut force, mut drop) = (false, false, HashSet::new());
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--raw" => raw = true,
            "--force" => force = true,
            "--base" => base = value()?.into(),
            "--log" => log = Some(PathBuf::from(value()?)),
            "--drop" => {
                for id in value()?.split(',') {
                    drop.insert(id.trim().parse()?);
                }
            }
            _ if a.starts_with("--") => return Err(format!("unknown option {a}").into()),
            _ => paths.push(PathBuf::from(a)),
        }
    }
    let [runtime, sectors, out] = <[PathBuf; 3]>::try_from(paths)
        .map_err(|_| "usage: convert-sector-map <runtime dir> <sector dir> <out.otbm>")?;
    let log = log.unwrap_or_else(|| out.with_extension("log"));
    Ok(Args {
        runtime,
        sectors,
        out,
        base,
        log,
        raw,
        force,
        drop,
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    convert(&args()?)
}

fn convert(args: &Args) -> Result<(), Box<dyn Error>> {
    let outputs = Outputs::new(&args.out, &args.log)?;
    let world = args.base.parent().ok_or("bad base path")?;
    let same = |a: &PathBuf, b: &PathBuf| {
        a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
    };
    if same(&args.out, &args.base) {
        return Err("the output would overwrite the base map".into());
    }
    let existing = outputs.existing();
    if !args.force && !existing.is_empty() {
        return Err(format!(
            "these files exist, choose another output or add --force to overwrite them: {}",
            existing.join(", ")
        )
        .into());
    }

    let types = ObjectTypes::load(&args.runtime.join("dat/objects.srv"))?;
    let conversion = binary::load_conversion(&args.runtime.join("dat/conversion.lst"))?;
    let mut map = load_dir(&args.sectors, &types, &conversion)?;
    let base = OtbmLoader::open(&args.base)?;
    let mut overlay = Overlay::load(&base, &types)?;
    let reference = load_dir(&args.runtime.join("origmap"), &types, &conversion)?;
    let mut entries = load_houses_xml(&world.join("forgotten-houses.xml"))?;
    let mut report = String::new();
    writeln!(report, "fields: {}", map.len())?;

    // A house rebuilt for 7.7 gets its first shape back where the map still has it.
    let mut houses_dat = String::new();
    for b in std::fs::read(args.runtime.join("dat/houses.dat"))? {
        houses_dat.push(char::from(b));
    }
    let mut rebuilt = Vec::new();
    for old in old_houses(&houses_dat) {
        let Some(h) = entries.iter_mut().find(|h| h.name.ends_with(&old.name)) else {
            continue;
        };
        let now = (h.entry.x, h.entry.y, h.entry.z);
        if walkable(&map, &types, now) || !walkable(&map, &types, old.exit) {
            continue;
        }
        (h.entry.x, h.entry.y, h.entry.z) = old.exit;
        let before = overlay.set_house(h.id, &old.fields);
        rebuilt.push((h.id, old.fields.len() as u32, before));
        writeln!(
            report,
            "{} has its old shape: {} fields, entry {:?}",
            h.name,
            old.fields.len(),
            old.exit
        )?;
    }

    let changes = if args.raw {
        Vec::new()
    } else {
        let houses = overlay.houses.keys().copied().collect();
        Cleaner {
            types: &types,
            reference: &reference,
            houses: &houses,
            drop: &args.drop,
        }
        .clean(&mut map)
    };
    summarize(&changes, &types, &mut report)?;

    let levers = reset_levers(&mut map, &reference);
    writeln!(report, "\nlever fields as on the 7.7 map: {levers:?}")?;
    let lost = overlay.apply(&mut map);
    writeln!(
        report,
        "\nscript values without their object: {}",
        lost.len()
    )?;
    for (pos, id) in &lost {
        writeln!(report, "  {pos:?} {id} {}", types.name(*id))?;
    }
    if link_ghost_ship(&mut map, &types) {
        writeln!(report, "\nghost ship exit linked")?;
    }
    if link_beholder_lever(&mut map, &types) {
        writeln!(report, "\nbeholder bridge lever linked")?;
    }
    let (houses, mut changed) = fit_houses(&map, &overlay.houses);
    changed.extend(rebuilt);
    writeln!(report, "\nhouses that lost fields: {}", changed.len())?;
    for (id, kept, before) in &changed {
        let name = entries
            .iter()
            .find(|h| h.id == *id)
            .map_or("?", |h| &h.name);
        writeln!(report, "  {id} {name}: {kept} of {before}")?;
    }
    for h in &entries {
        let at = (h.entry.x, h.entry.y, h.entry.z);
        if !walkable(&map, &types, at) && walkable(&reference, &types, at) {
            writeln!(report, "  {} {}: entry {at:?} is blocked", h.id, h.name)?;
        }
    }
    let doors = number_doors(&mut map, &types, &houses);
    writeln!(report, "\nnew house door numbers: {}", doors.len())?;
    for (pos, house, n) in &doors {
        writeln!(report, "  {pos:?} house {house} door {n}")?;
    }

    // Some 7.7 spawns sit on blocked fields already; only touch those this map breaks.
    let spawns = std::fs::read_to_string(world.join("spawns.xml"))?;
    let (spawns, moved) = fit_spawns(&spawns, |pos, npc| {
        let fine = walkable(&map, &types, pos)
            || (map.contains_key(&pos) && !walkable(&reference, &types, pos));
        if fine {
            Some(pos)
        } else if npc {
            let home = NPC_HOMES.iter().find(|(from, _)| *from == pos);
            if let Some((_, home)) = home.filter(|(_, to)| walkable(&map, &types, *to)) {
                return Some(*home);
            }
            nearest_walkable(&map, &types, pos)
        } else {
            None
        }
    })?;
    writeln!(report, "\nspawns moved or left out: {}", moved.len())?;
    for s in &moved {
        let to =
            s.to.map_or_else(|| "left out".into(), |to| format!("to {to:?}"));
        writeln!(report, "  {:?} {to}: {}", s.center, s.creatures.join(", "))?;
    }
    writeln!(report, "\ntemples:")?;
    let mut towns: Vec<_> = base.towns.values().collect();
    towns.sort_by_key(|t| t.id);
    for t in towns {
        let p = t.temple_position;
        let ok = walkable(&map, &types, (p.x, p.y, p.z));
        writeln!(
            report,
            "  {}: {}",
            t.name,
            if ok { "ok" } else { "BLOCKED" }
        )?;
    }

    let bytes = write_otbm(
        &map,
        &houses,
        &MapInfo {
            width: base.width,
            height: base.height,
            description: "Converted from CipSoft sector files.",
            spawn_file: &name_of(&outputs.spawns),
            house_file: &name_of(&outputs.houses),
            towns: &base.towns,
        },
    );
    std::fs::write(&outputs.map, bytes)?;
    std::fs::write(&outputs.spawns, spawns)?;
    std::fs::write(&outputs.houses, houses_xml(&entries, &changed))?;
    std::fs::create_dir_all(&args.log)?;
    std::fs::write(&outputs.report, &report)?;
    std::fs::write(&outputs.changes, table(&changes, &types)?)?;
    println!("{report}");
    Ok(())
}

fn name_of(file: &Path) -> String {
    file.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn summarize(
    changes: &[Change],
    types: &ObjectTypes,
    out: &mut String,
) -> Result<(), std::fmt::Error> {
    let mut counts: BTreeMap<(Action, &str), u32> = BTreeMap::new();
    let mut review: BTreeMap<u16, u32> = BTreeMap::new();
    for c in changes {
        *counts.entry((c.action, c.why)).or_default() += 1;
        if c.action == Action::Review {
            *review.entry(c.id).or_default() += 1;
        }
    }
    for ((action, why), n) in counts {
        writeln!(out, "{action:?} ({why}): {n}")?;
    }
    let mut review: Vec<_> = review.into_iter().collect();
    review.sort_by_key(|(id, n)| (std::cmp::Reverse(*n), *id));
    writeln!(out, "\nreview, by type:")?;
    for (id, n) in review {
        writeln!(out, "  {id} {} x{n}", types.name(id))?;
    }
    Ok(())
}

fn table(changes: &[Change], types: &ObjectTypes) -> Result<String, std::fmt::Error> {
    let mut out = String::from("action\twhy\tx\ty\tz\tid\tname\tdetail\n");
    for c in changes {
        let (x, y, z) = c.pos;
        let (name, detail) = (types.name(c.id), c.detail.replace('\t', " "));
        writeln!(
            out,
            "{:?}\t{}\t{x}\t{y}\t{z}\t{}\t{name}\t{detail}",
            c.action, c.why, c.id
        )?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_to_overwrite() {
        let dir = std::env::temp_dir().join(format!("convert-sector-map-{}", std::process::id()));
        for name in [
            "town.otbm",
            "town-spawn.xml",
            "town-houses.xml",
            "town.log/report.txt",
            "town.log/changes.tsv",
        ] {
            let _ = std::fs::remove_dir_all(&dir);
            let file = dir.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, "edited by hand").unwrap();
            let mut args = Args {
                runtime: dir.join("no runtime"),
                sectors: dir.join("no sectors"),
                out: dir.join("town.otbm"),
                base: dir.join("base.otbm"),
                log: dir.join("town.log"),
                raw: false,
                force: false,
                drop: HashSet::new(),
            };

            let refusal = convert(&args).unwrap_err().to_string();
            assert!(refusal.contains(name), "{refusal}");
            assert!(refusal.contains("--force"), "{refusal}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "edited by hand");

            // Only then does it look for its input, which is missing here.
            args.force = true;
            let failure = convert(&args).unwrap_err().to_string();
            assert!(!failure.contains("--force"), "{failure}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
