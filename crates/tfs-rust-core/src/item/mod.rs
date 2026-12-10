//! World `Item` node with full attribute system.
//! C++ reference: `src/item.h` (Item class); 772 parent chain via `TObject::Container` (`map.hh`).

pub mod attributes;
pub(crate) mod blob;
pub(crate) mod constants;
pub(crate) mod delete;
pub(crate) mod look;
pub(crate) mod regen;

use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::otb::ItemType;
use tfs_rust_db::ItemRecord;

use crate::cylinder::Cylinder;
use crate::ids::ItemId;
use crate::item::attributes::{DecayState, ItemAttributes};

/// Runtime item instance with unique ID and attributes
// C++ ref: `src/item.h` Item class (composition of ItemAttributes)
#[derive(Debug, Clone)]
pub struct Item {
    /// Item type ID (from items.xml/OTB - the client-visible sprite ID)
    pub item_type: u16,
    /// Stack count (for stackable items like gold coins, runes)
    pub count: u16,
    /// Full attribute system (actionId, uniqueId, text, duration, etc.)
    /// Heap-allocated only if the item possesses specific attributes.
    pub attributes: Option<Box<ItemAttributes>>,
    /// Live cylinder parent — O(1) resolve for decay/Lua (772 `TObject::Container` outcome).
    /// Maintained only by place/remove hubs; `None` while detached or before first place.
    pub parent: Option<Cylinder>,
}

impl Item {
    /// Create a new item with the given type and count
    pub fn new(item_type: u16, count: u16) -> Self {
        Self {
            item_type,
            count,
            attributes: None,
            parent: None,
        }
    }

    /// Create a new item with default count of 1
    pub fn new_single(item_type: u16) -> Self {
        Self::new(item_type, 1)
    }

    /// TFS `Item::CreateItem` + 772 `TotalUses` → `RemainingUses` (`map.cc:1973`).
    ///
    /// Chargeable non-stackable jewelry (might ring) with `count` 0 or 1 gets
    /// [`ItemType::charges`], not a dummy 1. Explicit `count >= 2` is remaining uses.
    pub fn from_item_type(it: &ItemType, count: u16) -> Self {
        let type_id = Self::catalog_type_id(it);
        if it.stackable() {
            return Self::new(type_id, count.clamp(1, 100));
        }
        if it.is_fluid_container() || it.is_splash() {
            let mut item = Self::new(type_id, count);
            if count > 0 {
                item.set_fluid_type(count);
            }
            return item;
        }
        if it.charges != 0 {
            let charges = if count <= 1 {
                it.charges.min(u16::MAX as u32) as u16
            } else {
                count
            };
            // A rune's count mirrors its charges: the use path spends `count`, the look
            // and later protocols show it (`UseMagicItem` `DeleteRune`, `magic.cc`).
            let count = if it.is_rune() { charges.max(1) } else { 1 };
            let mut item = Self::new(type_id, count);
            item.set_charges(charges);
            return item;
        }
        Self::new(type_id, count.max(1))
    }

    /// Catalog key. RON rows set `id`; synthetic fixtures often set only `server_id`.
    fn catalog_type_id(it: &ItemType) -> u16 {
        if it.id != 0 { it.id } else { it.server_id }
    }

    /// Seed `RemainingUses` when the blob/create path never wrote `ITEM_ATTRIBUTE_CHARGES`.
    pub fn seed_charges_from_type_if_missing(&mut self, it: &ItemType) {
        if it.charges == 0 || it.stackable() {
            return;
        }
        if self.attributes.as_deref().is_some_and(|a| a.has_charges()) {
            return;
        }
        self.set_charges(it.charges.min(u16::MAX as u32) as u16);
    }

    /// 772 `SplitObject` → `CopyObject` — copies all attributes before setting the new count.
    pub fn clone_for_split(&self, count: u16) -> Self {
        let mut copy = self.clone();
        copy.count = count;
        copy.parent = None;
        copy
    }

    // === Convenience accessors for common attributes ===

    pub fn action_id(&self) -> u16 {
        self.attributes
            .as_deref()
            .map(|a| a.get_action_id())
            .unwrap_or(0)
    }

    pub fn set_action_id(&mut self, value: u16) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_action_id(value);
    }

    pub fn unique_id(&self) -> u16 {
        self.attributes
            .as_deref()
            .map(|a| a.get_unique_id())
            .unwrap_or(0)
    }

    pub fn set_unique_id(&mut self, value: u16) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_unique_id(value);
    }

    pub fn text(&self) -> &str {
        self.attributes
            .as_deref()
            .map(|a| a.get_text())
            .unwrap_or("")
    }

    pub fn set_text(&mut self, value: impl Into<String>) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_text(value);
    }

    pub fn reset_text(&mut self) {
        if let Some(attrs) = self.attributes.as_mut() {
            attrs.reset_text();
        }
    }

    pub fn writer(&self) -> &str {
        self.attributes
            .as_deref()
            .map(|a| a.get_writer())
            .unwrap_or("")
    }

    pub fn set_writer(&mut self, value: impl Into<String>) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_writer(value);
    }

    pub fn reset_writer(&mut self) {
        if let Some(attrs) = self.attributes.as_mut() {
            attrs.reset_writer();
        }
    }

    pub fn written_date(&self) -> i64 {
        self.attributes
            .as_deref()
            .map(|a| a.get_date())
            .unwrap_or(0)
    }

    pub fn set_written_date(&mut self, value: i64) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_date(value);
    }

    pub fn reset_written_date(&mut self) {
        if let Some(attrs) = self.attributes.as_mut() {
            attrs.reset_date();
        }
    }
}

/// `800src/tools.cpp` `formatDateShort`: `%d %b %Y` (11 characters, local time).
/// Zero means the item has no date (`sendTextWindow` writes an empty string).
pub fn format_written_date(unix_secs: i64) -> Option<String> {
    if unix_secs == 0 {
        return None;
    }
    let dt = chrono::DateTime::from_timestamp(unix_secs, 0)?;
    Some(
        dt.with_timezone(&chrono::Local)
            .format("%d %b %Y")
            .to_string(),
    )
}

impl Item {
    pub fn sleeper_guid(&self) -> u32 {
        self.attributes
            .as_deref()
            .map(|a| a.sleeper_guid())
            .unwrap_or(0)
    }

    pub fn set_sleeper_guid(&mut self, value: u32) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_sleeper_guid(value);
    }

    pub fn sleep_start(&self) -> u32 {
        self.attributes
            .as_deref()
            .map(|a| a.sleep_start())
            .unwrap_or(0)
    }

    pub fn set_sleep_start(&mut self, value: u32) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_sleep_start(value);
    }

    pub fn tele_dest(&self) -> Option<tfs_rust_common::Position> {
        self.attributes.as_deref().and_then(|a| a.tele_dest())
    }

    /// TFS `Teleport::setDestPos` — not an `itemAttrTypes` bit (`teleport.h`).
    pub fn set_tele_dest(&mut self, dest: tfs_rust_common::Position) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_tele_dest(dest);
    }

    pub fn description(&self) -> &str {
        self.attributes
            .as_deref()
            .map(|a| a.get_description())
            .unwrap_or("")
    }

    pub fn set_description(&mut self, value: impl Into<String>) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_description(value);
    }

    pub fn charges(&self) -> u16 {
        self.attributes
            .as_deref()
            .map(|a| a.get_charges())
            .unwrap_or(0)
    }

    pub fn set_charges(&mut self, value: u16) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_charges(value);
    }

    pub fn duration(&self) -> i32 {
        self.attributes
            .as_deref()
            .map(|a| a.get_duration())
            .unwrap_or(0)
    }

    pub fn set_duration(&mut self, value: i32) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_duration(value);
    }

    pub fn set_decay_to(&mut self, value: u32) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_decay_to(value);
    }

    pub fn decaying(&self) -> DecayState {
        self.attributes
            .as_deref()
            .map(|a| a.get_decaying())
            .unwrap_or(DecayState::False)
    }

    pub fn set_decaying(&mut self, state: DecayState) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_decaying(state);
    }

    pub fn fluid_type(&self) -> u16 {
        self.attributes
            .as_deref()
            .map(|a| a.get_fluid_type())
            .unwrap_or(0)
    }

    pub fn set_fluid_type(&mut self, value: u16) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_fluid_type(value);
    }

    pub fn depot_id(&self) -> u16 {
        self.attributes
            .as_deref()
            .map(|a| a.get_depot_id())
            .unwrap_or(0)
    }

    pub fn set_depot_id(&mut self, value: u16) {
        self.attributes
            .get_or_insert_with(|| Box::new(ItemAttributes::new()))
            .set_depot_id(value);
    }

    /// Check if this item has a specific attribute set
    pub fn has_attribute(&self, flag: crate::item::attributes::ItemAttrFlags) -> bool {
        self.attributes.as_deref().is_some_and(|a| {
            crate::item::attributes::ItemAttrFlags::from_bits_truncate(a.attribute_bits())
                .contains(flag)
        })
    }

    /// Get the client-visible count (for stackable items)
    pub fn client_count(&self) -> u8 {
        // Client expects count as u8, capped at 255
        self.count.min(255) as u8
    }

    /// Stack count or fluid subtype byte for `NetworkMessage::addItem`.
    /// Fluids/splashes may be `0` (empty); stacks are at least `1`.
    pub fn wire_count_byte(&self, it: &ItemType) -> u8 {
        if it.is_fluid_container() || it.is_splash() {
            self.get_sub_type(it).min(255) as u8
        } else {
            self.client_count().max(1)
        }
    }

    /// TFS `Item::setSubType` — `item.cpp` ~367–379.
    /// Fluid/splash `0` is empty (`FLUID_NONE`); do not clamp to `1` (that is water).
    pub fn set_sub_type(&mut self, it: &ItemType, n: u16) {
        if it.is_fluid_container() || it.is_splash() {
            self.set_fluid_type(n);
            self.count = n;
        } else if it.stackable() {
            self.count = n.clamp(1, 100);
        } else if it.charges != 0 {
            self.set_charges(n);
            self.count = n.max(1);
        } else {
            self.count = n.max(1);
        }
    }

    pub fn total_weight_oz(&self, type_weight: u32, stackable: bool) -> u32 {
        let w = self
            .attributes
            .as_deref()
            .map(|a| a.base_weight_oz(type_weight))
            .unwrap_or(type_weight);
        if stackable {
            w.saturating_mul(self.count.max(1) as u32)
        } else {
            w
        }
    }

    /// Load from DB row (`IOLoginData::loadItems` — `src/iologindata.cpp`).
    pub fn from_player_item_record(
        _id: ItemId, // Kept for API compatibility, though no longer stored in Item
        rec: &ItemRecord,
        items_db: &ItemDatabase,
    ) -> tfs_rust_common::Result<Self> {
        let count = rec.count.clamp(0, 10000) as u16;
        let mut item = Item::new(rec.itemtype, count);
        let is_container = items_db.is_container(rec.itemtype);
        if !rec.attributes.is_empty() {
            match crate::item::blob::parse_item_blob(&rec.attributes, is_container) {
                Ok(p) => {
                    item.attributes = Some(Box::new(p.attrs));
                    if let Some(st) = p.subtype_override {
                        let is_fluid = items_db
                            .items
                            .get(&rec.itemtype)
                            .is_some_and(|t| t.is_fluid_container() || t.is_splash());
                        if is_fluid {
                            item.count = u16::from(st);
                            item.set_fluid_type(u16::from(st));
                        } else {
                            item.count = u16::from(st).max(1);
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!(?e, itemtype = rec.itemtype, "item blob parse failed");
                }
            }
        }
        if let Some(it) = items_db.items.get(&rec.itemtype) {
            item.seed_charges_from_type_if_missing(it);
        }
        Ok(item)
    }

    /// Check if this item is stackable based on count > 1
    pub fn is_stack(&self) -> bool {
        self.count > 1
    }

    #[inline]
    pub fn is_store_item(&self) -> bool {
        self.attributes
            .as_deref()
            .is_some_and(|a| a.is_store_item())
    }

    /// TFS `Item::getSubType` — `item.cpp` ~341–352.
    ///
    /// Fluid/splash: prefer `ITEM_ATTRIBUTE_FLUIDTYPE`. When the attr was never set
    /// (OTBM/DB only wrote `ATTR_COUNT` into [`Self::count`]), fall back to `count` so
    /// look / scripts still see manafluid etc.
    pub fn get_sub_type(&self, it: &ItemType) -> u16 {
        if it.is_fluid_container() || it.is_splash() {
            if self
                .attributes
                .as_deref()
                .is_some_and(|a| a.has_fluid_type())
            {
                self.fluid_type()
            } else {
                self.count
            }
        } else if it.stackable() {
            self.count
        } else if it.charges != 0 {
            self.charges()
        } else {
            self.count
        }
    }

    /// TFS `Item::countByType` — `item.h` ~981–987.
    pub fn count_by_type(&self, it: &ItemType, sub_type: i32) -> u32 {
        if sub_type == -1 || sub_type == i32::from(self.get_sub_type(it)) {
            u32::from(self.count.max(1))
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_item_creation() {
        let item = Item::new_single(100);
        assert_eq!(item.item_type, 100);
        assert_eq!(item.count, 1);
    }

    #[test]
    fn test_item_with_count() {
        let item = Item::new(100, 100);
        assert_eq!(item.count, 100);
        assert_eq!(item.client_count(), 100);
    }

    #[test]
    fn test_item_attributes() {
        let mut item = Item::new_single(100);

        item.set_action_id(123);
        assert_eq!(item.action_id(), 123);

        item.set_unique_id(456);
        assert_eq!(item.unique_id(), 456);

        item.set_text("Hello");
        assert_eq!(item.text(), "Hello");

        item.set_charges(10);
        assert_eq!(item.charges(), 10);
    }

    #[test]
    fn test_item_stack() {
        let single = Item::new_single(100);
        assert!(!single.is_stack());

        let stack = Item::new(100, 5);
        assert!(stack.is_stack());
    }

    #[test]
    fn count_by_type_matches_sub_type() {
        let it = ItemType::default();
        let item = Item::new(100, 42);
        assert_eq!(item.count_by_type(&it, 42), 42);
        assert_eq!(item.count_by_type(&it, 41), 0);
        assert_eq!(item.count_by_type(&it, -1), 42);
    }

    /// TFS `Item::setSubType` for fluids allows `0` (`FLUID_NONE`). Clamping to `1` is water.
    #[test]
    fn empty_fluid_subtype_is_zero_not_water() {
        let it = ItemType {
            group: ItemType::GROUP_FLUID,
            ..ItemType::default()
        };
        let mut item = Item::new(2006, 10);
        item.set_fluid_type(10);
        item.set_sub_type(&it, 0);
        assert_eq!(item.get_sub_type(&it), 0);
        assert_eq!(item.wire_count_byte(&it), 0);
        assert_eq!(item.count, 0);
        assert_eq!(item.fluid_type(), 0);
    }

    #[test]
    fn from_item_type_seeds_jewelry_charges() {
        let it = ItemType {
            id: 2164,
            charges: 20,
            ..Default::default()
        };
        let item = Item::from_item_type(&it, 1);
        assert_eq!(item.charges(), 20);
        let explicit = Item::from_item_type(&it, 7);
        assert_eq!(explicit.charges(), 7);
    }

    #[test]
    fn written_date_zero_is_absent_and_a_stamp_is_eleven_chars() {
        assert_eq!(format_written_date(0), None);
        let formatted = format_written_date(1_760_169_600).expect("date");
        assert_eq!(formatted.len(), 11, "{formatted}");
    }
}
