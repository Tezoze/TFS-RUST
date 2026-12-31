//! `XML/mounts.xml`: the mounts of 9.0 and later (TFS `Mounts`, `mounts.cpp`). Only the
//! overlay of 10.98 has the file.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use std::path::Path;
use tfs_rust_common::error::{Result, TfsRustError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    /// 1-255: the number the character's storage keeps.
    pub id: u8,
    /// The look the client shows.
    pub client_id: u16,
    pub name: String,
    pub speed: i32,
    pub premium: bool,
}

/// In the order of the file, which is that of the outfit window.
#[derive(Debug, Default)]
pub struct MountDatabase {
    pub mounts: Vec<Mount>,
}

impl MountDatabase {
    pub fn load(path: &Path) -> Result<Self> {
        let fail = |message: String| TfsRustError::Content {
            file: path.to_string_lossy().into_owned(),
            message,
        };
        let xml = std::fs::read_to_string(path).map_err(|e| fail(e.to_string()))?;
        Self::parse(&xml).map_err(fail)
    }

    fn parse(xml: &str) -> std::result::Result<Self, String> {
        let mut reader = Reader::from_str(xml);
        let mut mounts: Vec<Mount> = Vec::new();
        loop {
            match reader.read_event().map_err(|e| e.to_string())? {
                Event::Start(e) | Event::Empty(e) if e.name().as_ref() == b"mount" => {
                    let mount = mount(&e)?;
                    if mounts
                        .iter()
                        .any(|m| m.id == mount.id || m.client_id == mount.client_id)
                    {
                        return Err(format!("mount {} is listed twice", mount.id));
                    }
                    mounts.push(mount);
                }
                Event::Eof => break,
                _ => {}
            }
        }
        Ok(Self { mounts })
    }

    pub fn by_id(&self, id: u8) -> Option<&Mount> {
        self.mounts.iter().find(|m| m.id == id)
    }

    pub fn by_client_id(&self, client_id: u16) -> Option<&Mount> {
        self.mounts.iter().find(|m| m.client_id == client_id)
    }

    pub fn by_name(&self, name: &str) -> Option<&Mount> {
        self.mounts
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(name))
    }
}

fn mount(e: &BytesStart) -> std::result::Result<Mount, String> {
    let value = |key: &str| -> std::result::Result<Option<String>, String> {
        let attr = e.try_get_attribute(key).map_err(|e| e.to_string())?;
        attr.map(|a| {
            let raw = String::from_utf8_lossy(&a.value);
            quick_xml::escape::unescape(&raw)
                .map(|v| v.into_owned())
                .map_err(|e| e.to_string())
        })
        .transpose()
    };
    let needed = |key: &str| value(key)?.ok_or_else(|| format!("a mount has no '{key}'"));
    let id = needed("id")?;
    let bad = |key: &str| format!("mount {id}: wrong '{key}'");
    Ok(Mount {
        id: id
            .parse()
            .ok()
            .filter(|&n| n != 0)
            .ok_or_else(|| bad("id"))?,
        client_id: needed("clientid")?.parse().map_err(|_| bad("clientid"))?,
        name: needed("name")?,
        speed: value("speed")?.map_or(Ok(0), |v| v.parse().map_err(|_| bad("speed")))?,
        premium: value("premium")?.is_some_and(|v| matches!(v.as_str(), "yes" | "true" | "1")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_mounts_of_10_98() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/versions/1098/XML/mounts.xml");
        let db = MountDatabase::load(&path).expect("mounts.xml");
        let queen = db.by_name("widow queen").expect("Widow Queen");
        assert_eq!((queen.id, queen.client_id, queen.speed), (1, 368, 20));
        assert!(queen.premium);
        assert_eq!(db.by_client_id(368), Some(queen));
        assert_eq!(db.by_id(1), Some(queen));
    }

    #[test]
    fn refuses_a_wrong_list() {
        for xml in [
            r#"<mounts><mount id="0" clientid="368" name="A"/></mounts>"#,
            r#"<mounts><mount id="1" name="A"/></mounts>"#,
            r#"<mounts><mount id="1" clientid="2" name="A"/><mount id="1" clientid="3" name="B"/></mounts>"#,
        ] {
            assert!(MountDatabase::parse(xml).is_err(), "{xml}");
        }
    }
}
