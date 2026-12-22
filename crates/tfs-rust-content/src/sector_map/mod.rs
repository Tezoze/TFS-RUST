//! CipSoft sector maps (`map/*.sec`) → OTBM.
//!
//! Two sector formats are read: the 7.7 text files (`SSSS-TTTT-ZZ.sec`, [`text`]) and the
//! older binary files (`sssttt z.sec` in hex, [`binary`]) of the 7.5 server. [`clean`]
//! strips what players left on a live map, measured against a clean reference map, and
//! [`write`] and [`companions`] write the OTBM with its house and spawn files.

pub mod binary;
pub mod clean;
pub mod companions;
pub mod old;
pub mod overlay;
pub mod text;
pub mod types;
pub mod write;

use std::collections::HashMap;
use std::path::Path;

use tfs_rust_common::error::{Result, TfsRustError};

use types::ObjectTypes;

/// Side of a sector in fields.
pub const SECTOR_SIZE: u16 = 32;

/// `(x, y, z)`.
pub type Pos = (u16, u16, u8);

/// Object values a map file carries. Most objects have none, so [`Object`] boxes them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Attrs {
    /// Amount, liquid type or rune charges.
    pub subtype: Option<u8>,
    /// Raw file bytes (Latin-1), as the 7.7 conversion kept them.
    pub text: Option<Vec<u8>>,
    pub key_number: Option<u16>,
    pub keyhole_number: Option<u16>,
    pub door_level: Option<u16>,
    pub door_quest: Option<u16>,
    pub door_quest_value: Option<u16>,
    pub chest_quest: Option<u16>,
    // Values only the converted OTBM has (see `overlay`).
    pub action_id: Option<u16>,
    pub depot_id: Option<u16>,
    pub house_door: Option<u8>,
    pub destination: Option<Pos>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Object {
    pub id: u16,
    attrs: Option<Box<Attrs>>,
    pub contents: Vec<Self>,
}

impl Object {
    pub fn new(id: u16) -> Self {
        Self {
            id,
            ..Self::default()
        }
    }

    pub fn with(id: u16, attrs: Attrs) -> Self {
        let mut o = Self::new(id);
        if attrs != Attrs::default() {
            o.attrs = Some(Box::new(attrs));
        }
        o
    }

    pub fn attrs(&self) -> Option<&Attrs> {
        self.attrs.as_deref()
    }

    pub fn attrs_mut(&mut self) -> &mut Attrs {
        self.attrs.get_or_insert_default()
    }

    pub fn text(&self) -> Option<&[u8]> {
        self.attrs().and_then(|a| a.text.as_deref())
    }

    /// True when the OTBM can hold it as a bare id.
    pub fn is_plain(&self) -> bool {
        self.contents.is_empty() && self.attrs().is_none_or(|a| *a == Attrs::default())
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Field {
    pub refresh: bool,
    pub no_logout: bool,
    pub protection: bool,
    pub objects: Vec<Object>,
}

pub type SectorMap = HashMap<Pos, Field>;

pub(crate) fn content_error(file: &Path, message: impl Into<String>) -> TfsRustError {
    TfsRustError::Content {
        file: file.to_string_lossy().into_owned(),
        message: message.into(),
    }
}

pub(crate) fn read_file(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| content_error(path, e.to_string()))
}

/// Read every sector in `dir`. The file name tells the format. `conversion` is only
/// needed for binary sectors.
pub fn load_dir(
    dir: &Path,
    types: &ObjectTypes,
    conversion: &binary::Conversion,
) -> Result<SectorMap> {
    let mut map = SectorMap::new();
    let entries = std::fs::read_dir(dir).map_err(|e| content_error(dir, e.to_string()))?;
    for entry in entries {
        let path = entry.map_err(|e| content_error(dir, e.to_string()))?.path();
        let Some(stem) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".sec"))
        else {
            continue;
        };
        if let Some(sector) = text::sector_of(stem) {
            text::read_sector(&read_file(&path)?, sector, &mut map)
                .map_err(|m| content_error(&path, m))?;
        } else if let Some(sector) = binary::sector_of(stem) {
            binary::read_sector(&read_file(&path)?, sector, types, conversion, &mut map)
                .map_err(|m| content_error(&path, m))?;
        } else {
            return Err(content_error(&path, "not a sector file name"));
        }
    }
    if map.is_empty() {
        return Err(content_error(dir, "no sectors found"));
    }
    Ok(map)
}

/// Field position inside a sector → map position.
pub(crate) fn field_pos(sector: Pos, x: u16, y: u16) -> Pos {
    (
        sector.0 * SECTOR_SIZE + x,
        sector.1 * SECTOR_SIZE + y,
        sector.2,
    )
}
