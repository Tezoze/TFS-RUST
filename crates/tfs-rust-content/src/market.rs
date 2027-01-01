//! `market.ron`: what the Market of 9.4 and later trades. Only the overlay of 10.98 has the file.

use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;
use tfs_rust_common::error::{Result, TfsRustError};

/// Item type to the type it is traded as (TFS `ItemType::wareId`).
#[derive(Debug, Default)]
pub struct MarketWares {
    ware_of: HashMap<u16, u16>,
}

#[derive(Deserialize)]
#[serde(rename = "Market", deny_unknown_fields)]
struct File {
    wares: Vec<u16>,
    counts_as: Vec<(u16, u16)>,
}

impl MarketWares {
    pub fn load(path: &Path) -> Result<Self> {
        let fail = |message: String| TfsRustError::Content {
            file: path.to_string_lossy().into_owned(),
            message,
        };
        let text = std::fs::read_to_string(path).map_err(|e| fail(e.to_string()))?;
        Self::parse(&text).map_err(fail)
    }

    fn parse(text: &str) -> std::result::Result<Self, String> {
        let file: File = ron::from_str(text).map_err(|e| e.to_string())?;
        let mut ware_of: HashMap<u16, u16> = file.wares.iter().map(|&id| (id, id)).collect();
        for (id, ware) in file.counts_as {
            if ware_of.get(&ware) != Some(&ware) {
                return Err(format!("item {id} counts as {ware}, which is not a ware"));
            }
            if ware_of.insert(id, ware).is_some() {
                return Err(format!("item {id} is listed twice"));
            }
        }
        Ok(Self { ware_of })
    }

    /// What `id` is traded as; `None` when the Market does not take it.
    pub fn ware_of(&self, id: u16) -> Option<u16> {
        self.ware_of.get(&id).copied()
    }

    /// Everything traded as itself.
    pub fn all(&self) -> impl Iterator<Item = u16> + '_ {
        let own = self.ware_of.iter().filter(|(id, ware)| id == ware);
        own.map(|(&id, _)| id)
    }

    pub fn is_empty(&self) -> bool {
        self.ware_of.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_wares_of_10_98() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/versions/1098/market.ron");
        let wares = MarketWares::load(&path).expect("market.ron");
        // A magic sword is itself, a burning torch no ware, a worn garlic necklace a new one.
        assert_eq!(wares.ware_of(3288), Some(3288));
        assert_eq!(wares.ware_of(2921), None);
        assert_eq!(wares.ware_of(3230), Some(3229));
        assert_eq!(wares.ware_of.len(), 2570);
    }

    #[test]
    fn refuses_a_wrong_list() {
        for text in [
            "Market(wares: [1], counts_as: [(3, 2)])",
            "Market(wares: [1], counts_as: [(3, 1), (3, 1)])",
        ] {
            assert!(MarketWares::parse(text).is_err(), "{text}");
        }
    }
}
