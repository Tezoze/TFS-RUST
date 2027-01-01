//! `store.ron`: what the Store of 10.98 offers. Only the overlay of 10.98 has the file; without
//! it there is no Store.

use std::collections::HashSet;
use std::path::Path;

use serde::Deserialize;
use tfs_rust_common::error::{Result, TfsRustError};

/// What the buyer gets.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub enum StoreGoods {
    /// Days.
    Premium(u32),
    /// Both looks, with these addons (0-3): the character may change its sex later.
    Outfit {
        male: u16,
        female: u16,
        addons: u8,
    },
    /// The number in `XML/mounts.xml`.
    Mount(u8),
    /// Goes to the Store inbox.
    Item {
        id: u16,
        count: u16,
    },
    NameChange,
    SexChange,
    /// To the temple of the character's town.
    Temple,
    /// All five that count for a death.
    Blessings,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreCategory {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Names of pictures the client loads from the web address the login gave it.
    #[serde(default)]
    pub icons: Vec<String>,
    /// The category this one stands under.
    #[serde(default)]
    pub parent: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreOffer {
    pub id: u64,
    pub category: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub price: u64,
    #[serde(default)]
    pub icons: Vec<String>,
    pub gives: StoreGoods,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename = "Store", deny_unknown_fields)]
pub struct StoreCatalogue {
    pub categories: Vec<StoreCategory>,
    pub offers: Vec<StoreOffer>,
}

impl StoreCatalogue {
    pub fn load(path: &Path) -> Result<Self> {
        let fail = |message: String| TfsRustError::Content {
            file: path.to_string_lossy().into_owned(),
            message,
        };
        let text = std::fs::read_to_string(path).map_err(|e| fail(e.to_string()))?;
        Self::parse(&text).map_err(fail)
    }

    fn parse(text: &str) -> std::result::Result<Self, String> {
        let store: Self = ron::from_str(text).map_err(|e| e.to_string())?;
        // The original client takes only a parent that came before.
        let mut names = HashSet::new();
        for category in &store.categories {
            if !category.parent.is_empty() && !names.contains(category.parent.as_str()) {
                return Err(format!(
                    "category \"{}\" stands under \"{}\", which is not listed before it",
                    category.name, category.parent
                ));
            }
            if !names.insert(category.name.as_str()) {
                return Err(format!("category \"{}\" is listed twice", category.name));
            }
        }
        let mut ids = HashSet::new();
        for offer in &store.offers {
            if !names.contains(offer.category.as_str()) {
                return Err(format!(
                    "offer {} is in \"{}\", which is no category",
                    offer.id, offer.category
                ));
            }
            if u32::try_from(offer.id).is_err() {
                return Err(format!(
                    "offer {}: the client's numbers end at {}",
                    offer.id,
                    u32::MAX
                ));
            }
            if !ids.insert(offer.id) {
                return Err(format!("offer {} is listed twice", offer.id));
            }
        }
        Ok(store)
    }

    pub fn offer(&self, id: u64) -> Option<&StoreOffer> {
        self.offers.iter().find(|o| o.id == id)
    }

    pub fn is_empty(&self) -> bool {
        self.categories.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mounts::MountDatabase;
    use crate::outfits::OutfitDatabase;

    #[test]
    fn the_store_of_10_98_offers_only_what_there_is() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/versions/1098");
        let store = StoreCatalogue::load(&folder.join("store.ron")).expect("store.ron");
        let mounts = MountDatabase::load(&folder.join("XML/mounts.xml")).expect("mounts");
        let outfits = OutfitDatabase::load(&folder.join("XML/outfits.xml")).expect("outfits");
        assert!(!store.is_empty());
        for offer in &store.offers {
            match offer.gives {
                StoreGoods::Mount(id) => {
                    assert_eq!(mounts.by_id(id).map(|m| &m.name), Some(&offer.name));
                }
                StoreGoods::Outfit { male, female, .. } => {
                    assert!(outfits.get_by_sex_looktype(1, male).is_some(), "{male}");
                    assert!(outfits.get_by_sex_looktype(0, female).is_some(), "{female}");
                }
                _ => {}
            }
        }
    }

    #[test]
    fn an_offer_needs_its_category() {
        let text = "Store(categories: [(name: \"A\")], offers: [(id: 1, category: \"B\", \
                    name: \"C\", price: 1, gives: Temple)])";
        assert!(StoreCatalogue::parse(text).is_err());
    }
}
