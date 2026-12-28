//! Item attributes for scripts: texts, numbers and custom values of one item, and the
//! destination of a teleport. TFS `luascript.cpp` `luaItem{Get,Set,Remove}Attribute`,
//! `luaItem{Set,Remove}CustomAttribute`, `luaTeleport{Get,Set}Destination`.

use tfs_rust_common::{Position, ScriptAttrValue};
use tfs_rust_lua::ScriptResult;

use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::ItemId;
use crate::item::Item;
use crate::item::attributes::{CustomAttrValue, ItemAttrFlags, ItemAttributes};

/// Longest text a script may write on an item; a text window has to fit one packet.
const MAX_TEXT_CHARS: usize = 8192;
/// Longest name of a custom attribute.
const MAX_KEY_CHARS: usize = 255;
/// Bound for attack, defense and armor, so damage formulas cannot overflow.
const MAX_COMBAT_VALUE: i64 = 10_000;
/// Heaviest weight a script may give an item, in hundredths of an ounce, so what a player
/// carries cannot overflow.
const MAX_WEIGHT: i64 = 1_000_000;

/// Attributes that are texts.
const TEXTS: ItemAttrFlags = ItemAttrFlags::DESCRIPTION
    .union(ItemAttrFlags::TEXT)
    .union(ItemAttrFlags::WRITER)
    .union(ItemAttrFlags::NAME)
    .union(ItemAttrFlags::ARTICLE)
    .union(ItemAttrFlags::PLURAL_NAME);

/// Numbers a script may write, besides the action id and the unique id.
const NUMBERS: ItemAttrFlags = ItemAttrFlags::DATE
    .union(ItemAttrFlags::ATTACK)
    .union(ItemAttrFlags::DEFENSE)
    .union(ItemAttrFlags::EXTRA_DEFENSE)
    .union(ItemAttrFlags::ARMOR)
    .union(ItemAttrFlags::WEIGHT)
    .union(ItemAttrFlags::CHARGES);

/// The one attribute `attr_bits` names; `None` for zero, several or unknown bits.
fn single_flag(attr_bits: u32) -> Option<ItemAttrFlags> {
    (attr_bits.count_ones() == 1)
        .then(|| ItemAttrFlags::from_bits(attr_bits))
        .flatten()
}

/// Numbers that `item_get_int_attribute` does not answer itself; 0 when unset.
pub(crate) fn read_int(attrs: &ItemAttributes, attr_bits: u32) -> Option<i64> {
    Some(match single_flag(attr_bits)? {
        ItemAttrFlags::DATE => attrs.get_date(),
        ItemAttrFlags::WEIGHT => i64::from(attrs.weight_serial().unwrap_or(0)),
        ItemAttrFlags::ATTACK => i64::from(attrs.get_attack().unwrap_or(0)),
        ItemAttrFlags::DEFENSE => i64::from(attrs.get_defense().unwrap_or(0)),
        ItemAttrFlags::EXTRA_DEFENSE => i64::from(attrs.get_extra_defense().unwrap_or(0)),
        ItemAttrFlags::ARMOR => i64::from(attrs.get_armor().unwrap_or(0)),
        ItemAttrFlags::HIT_CHANCE => i64::from(attrs.get_hit_chance_attr().unwrap_or(0)),
        ItemAttrFlags::SHOOT_RANGE => i64::from(attrs.get_shoot_range_attr().unwrap_or(0)),
        ItemAttrFlags::OWNER => i64::from(attrs.get_owner()),
        ItemAttrFlags::DECAY_STATE => attrs.get_decaying() as i64,
        ItemAttrFlags::CORPSE_OWNER => i64::from(attrs.get_corpse_owner()),
        ItemAttrFlags::FLUID_TYPE => i64::from(attrs.get_fluid_type()),
        ItemAttrFlags::DECAY_TO => i64::from(attrs.get_decay_to()),
        ItemAttrFlags::WRAP_ID => i64::from(attrs.get_wrap_id()),
        ItemAttrFlags::STORE_ITEM => i64::from(attrs.is_store_item()),
        ItemAttrFlags::ATTACK_SPEED => i64::from(attrs.get_attack_speed()),
        _ => return None,
    })
}

/// An item whose last attribute went is a plain item again, equal to its untouched twin.
fn drop_empty_attributes(item: &mut Item) {
    if item.attributes.as_deref() == Some(&ItemAttributes::default()) {
        item.attributes = None;
    }
}

impl GameWorld {
    /// Text attributes; `None` for a gone item or a bit that is not a text.
    pub(crate) fn script_item_text(&self, item_u64: u64, attr_bits: u32) -> Option<String> {
        let flag = single_flag(attr_bits)?;
        let item = self.items.get(self.resolve_item_u64(item_u64)?)?;
        let attrs = item.attributes.as_deref();
        let text = match flag {
            ItemAttrFlags::DESCRIPTION => attrs.map(ItemAttributes::get_description),
            ItemAttrFlags::TEXT => attrs.map(ItemAttributes::get_text),
            ItemAttrFlags::WRITER => attrs.map(ItemAttributes::get_writer),
            ItemAttrFlags::NAME => attrs.and_then(ItemAttributes::get_name_str),
            ItemAttrFlags::ARTICLE => attrs.and_then(ItemAttributes::get_article_str),
            ItemAttrFlags::PLURAL_NAME => attrs.and_then(ItemAttributes::get_plural_name_str),
            _ => return None,
        };
        Some(text.unwrap_or("").to_string())
    }

    /// Writes a text attribute; an empty text removes it. `Ok(false)` for a gone item, a bit
    /// that is not a text, or a text that is too long.
    pub(crate) fn script_item_set_text(
        &mut self,
        item_u64: u64,
        attr_bits: u32,
        text: String,
    ) -> ScriptResult<bool> {
        let Some(flag) = single_flag(attr_bits).filter(|f| TEXTS.contains(*f)) else {
            return Ok(false);
        };
        if text.is_empty() {
            return self.script_item_remove_attribute(item_u64, attr_bits);
        }
        if text.chars().count() > MAX_TEXT_CHARS {
            return Ok(false);
        }
        let Some(attrs) = self.script_item_attrs_mut(item_u64) else {
            return Ok(false);
        };
        match flag {
            ItemAttrFlags::DESCRIPTION => attrs.set_description(text),
            ItemAttrFlags::TEXT => attrs.set_text(text),
            ItemAttrFlags::WRITER => attrs.set_writer(text),
            ItemAttrFlags::NAME => attrs.set_name(text),
            ItemAttrFlags::ARTICLE => attrs.set_article(text),
            ItemAttrFlags::PLURAL_NAME => attrs.set_plural_name(text),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Writes a number attribute, clamped to what the item can store. `Ok(false)` for a gone
    /// item or an attribute scripts may not write (a duration belongs to `item:setDecay`).
    ///
    /// Attack, defense and armor are saved and shown by look. Player combat reads the item
    /// type for those three, except that spells counting the weapon's attack use the item's.
    pub(crate) fn script_item_set_int(
        &mut self,
        item_u64: u64,
        attr_bits: u32,
        value: i64,
    ) -> ScriptResult<bool> {
        let Some(flag) = single_flag(attr_bits).filter(|f| NUMBERS.contains(*f)) else {
            return Ok(false);
        };
        if flag == ItemAttrFlags::CHARGES {
            // An item without charges is saved like one that never had its own number.
            let charges = value.clamp(1, i64::from(u16::MAX)) as u16;
            return Ok(self.script_item_set_charges(item_u64, charges));
        }
        let Some(attrs) = self.script_item_attrs_mut(item_u64) else {
            return Ok(false);
        };
        let combat = value.clamp(-MAX_COMBAT_VALUE, MAX_COMBAT_VALUE) as i32;
        match flag {
            // Saved as an unsigned 32-bit time.
            ItemAttrFlags::DATE => attrs.set_date(value.clamp(0, i64::from(u32::MAX))),
            ItemAttrFlags::ATTACK => attrs.set_attack(combat),
            ItemAttrFlags::DEFENSE => attrs.set_defense(combat),
            ItemAttrFlags::EXTRA_DEFENSE => attrs.set_extra_defense(combat),
            ItemAttrFlags::ARMOR => attrs.set_armor(combat),
            ItemAttrFlags::WEIGHT => {
                attrs.set_weight_attr(value.clamp(0, MAX_WEIGHT) as u32);
                self.weight_changed(item_u64);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Whoever carries the item carries more or less now.
    fn weight_changed(&mut self, item_u64: u64) {
        let item = self.resolve_item_u64(item_u64);
        match item.and_then(|i| self.items.get(i)?.parent) {
            Some(Cylinder::Inventory { player_id, .. }) => {
                self.recompute_player_inventory_weight(player_id);
            }
            Some(Cylinder::Container { item_id, .. }) => {
                self.notify_container_owner_carry_weight(item_id);
            }
            _ => {}
        }
    }

    /// Drops an attribute, so the item answers with its type's own value again. `Ok(false)`
    /// for a gone item or an attribute scripts may not drop.
    pub(crate) fn script_item_remove_attribute(
        &mut self,
        item_u64: u64,
        attr_bits: u32,
    ) -> ScriptResult<bool> {
        let removable = TEXTS | NUMBERS | ItemAttrFlags::ACTION_ID;
        let Some(flag) = single_flag(attr_bits).filter(|f| removable.contains(*f)) else {
            return Ok(false);
        };
        let Some(iid) = self.resolve_item_u64(item_u64) else {
            return Ok(false);
        };
        if flag == ItemAttrFlags::CHARGES
            && let Some(charges) = self.type_charges(iid)
        {
            return Ok(self.script_item_set_charges(item_u64, charges));
        }
        if let Some(item) = self.items.get_mut(iid)
            && let Some(attrs) = item.attributes.as_deref_mut()
        {
            attrs.reset(flag);
            drop_empty_attributes(item);
        }
        if flag == ItemAttrFlags::WEIGHT {
            self.weight_changed(item_u64);
        }
        Ok(true)
    }

    /// A custom attribute with the type the script gave it.
    pub(crate) fn script_item_set_custom(
        &mut self,
        item_u64: u64,
        key: String,
        value: ScriptAttrValue,
    ) -> ScriptResult<bool> {
        if key.is_empty() || key.chars().count() > MAX_KEY_CHARS {
            return Ok(false);
        }
        let value = match value {
            ScriptAttrValue::Integer(v) => CustomAttrValue::Integer(v),
            ScriptAttrValue::Float(v) => CustomAttrValue::Float(v),
            ScriptAttrValue::Boolean(v) => CustomAttrValue::Boolean(v),
            ScriptAttrValue::String(v) if v.chars().count() > MAX_TEXT_CHARS => return Ok(false),
            ScriptAttrValue::String(v) => CustomAttrValue::String(v),
        };
        let Some(attrs) = self.script_item_attrs_mut(item_u64) else {
            return Ok(false);
        };
        attrs.set_custom_attribute(key, value);
        Ok(true)
    }

    /// `Ok(true)` when the item had the custom attribute.
    pub(crate) fn script_item_remove_custom(
        &mut self,
        item_u64: u64,
        key: &str,
    ) -> ScriptResult<bool> {
        let Some(item) = self
            .resolve_item_u64(item_u64)
            .and_then(|iid| self.items.get_mut(iid))
        else {
            return Ok(false);
        };
        let had = item
            .attributes
            .as_deref_mut()
            .is_some_and(|a| a.remove_custom_attribute(key).is_some());
        if had {
            drop_empty_attributes(item);
        }
        Ok(had)
    }

    /// Where a teleport leads; `None` for another item or a teleport without destination.
    pub(crate) fn script_item_destination(&self, item_u64: u64) -> Option<Position> {
        let iid = self.resolve_item_u64(item_u64)?;
        self.is_teleport_item(iid)
            .then(|| self.items.get(iid)?.tele_dest())
            .flatten()
    }

    /// `Ok(false)` when the item is no teleport. A destination without a tile is stored, but
    /// the teleport does nothing until the tile exists (`tile_teleport_dest_and_effect`).
    pub(crate) fn script_item_set_destination(
        &mut self,
        item_u64: u64,
        dest: Position,
    ) -> ScriptResult<bool> {
        let Some(iid) = self.resolve_item_u64(item_u64) else {
            return Ok(false);
        };
        if !self.is_teleport_item(iid) {
            return Ok(false);
        }
        if self.map.get_tile(dest).is_none() {
            tracing::warn!(
                ?dest,
                "setDestination: no tile there, the teleport does nothing"
            );
        }
        let Some(item) = self.items.get_mut(iid) else {
            return Ok(false);
        };
        item.set_tele_dest(dest);
        Ok(true)
    }

    fn is_teleport_item(&self, iid: ItemId) -> bool {
        self.items
            .get(iid)
            .and_then(|i| self.items_db.items.get(&i.item_type))
            .is_some_and(|t| t.is_teleport())
    }

    fn script_item_attrs_mut(&mut self, item_u64: u64) -> Option<&mut ItemAttributes> {
        let iid = self.resolve_item_u64(item_u64)?;
        Some(self.items.get_mut(iid)?.attributes.get_or_insert_default())
    }

    /// The charges a new item of this type has; `None` when the type has no charges.
    fn type_charges(&self, iid: ItemId) -> Option<u16> {
        let it = self.items_db.items.get(&self.items.get(iid)?.item_type)?;
        (it.charges != 0).then(|| it.charges.min(u32::from(u16::MAX)) as u16)
    }

    /// A type with charges keeps its shown count in step, and viewers see the new number.
    fn script_item_set_charges(&mut self, item_u64: u64, charges: u16) -> bool {
        let Some(iid) = self.resolve_item_u64(item_u64) else {
            return false;
        };
        let Some(item) = self.items.get_mut(iid) else {
            return false;
        };
        match self.items_db.items.get(&item.item_type) {
            Some(it)
                if it.charges != 0
                    && !it.stackable()
                    && !it.is_fluid_container()
                    && !it.is_splash() =>
            {
                item.set_sub_type(it, charges);
            }
            _ => item.set_charges(charges),
        }
        if item.parent.is_some() {
            self.refresh_item_count_for_viewers(iid);
        }
        true
    }
}
