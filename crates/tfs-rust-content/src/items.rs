//! Item database loaders for OTB + items.xml.
//! C++ reference: `src/items.cpp` (`Items::loadFromXml`, `Items::parseItemNode`), `src/items.h` (`ItemType`).

use crate::item_abilities::apply_ability_attribute;
use crate::items_xml_keys::is_known_xml_key;
use crate::otb::{ItemType, OtbLoader};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::error::{Result, TfsRustError};
use tracing::{info, warn};

static UNKNOWN_XML_KEYS_WARNED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

/// C++ `ItemTypes_t` — `src/items.h`.
pub const ITEM_TYPE_NONE: u8 = 0;
pub const ITEM_TYPE_DEPOT: u8 = 1;
pub const ITEM_TYPE_MAILBOX: u8 = 2;
pub const ITEM_TYPE_TRASHHOLDER: u8 = 3;
pub const ITEM_TYPE_CONTAINER: u8 = 4;
/// C++ `ItemTypes_t::ITEM_TYPE_DOOR` — `src/items.h`.
pub const ITEM_TYPE_DOOR: u8 = 5;
/// C++ `ItemTypes_t::ITEM_TYPE_MAGICFIELD` — `src/items.h`.
pub const ITEM_TYPE_MAGICFIELD: u8 = 6;

/// 772 magic-field damage kind — `ObjType.getAttribute(AVOIDDAMAGETYPES)` (`crnonpl.cc:2263`,
/// `enums.hh:147`). Used by `MovePossible` to decide whether a race's `NoPoison`/`NoBurning`/
/// `NoEnergy` flag ignores the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldDamageType {
    /// `DAMAGE_POISON = 0x2` — `RaceData[Race].NoPoison` ignores.
    Poison,
    /// `DAMAGE_FIRE = 0x4` — `RaceData[Race].NoBurning` ignores.
    Fire,
    /// `DAMAGE_ENERGY = 0x8` — `RaceData[Race].NoEnergy` ignores.
    Energy,
}
/// C++ `ItemTypes_t::ITEM_TYPE_TELEPORT` — `src/items.h`.
pub const ITEM_TYPE_TELEPORT: u8 = 7;
/// C++ `ItemTypes_t::ITEM_TYPE_BED` — `src/items.h`.
pub const ITEM_TYPE_BED: u8 = 8;
/// C++ `ItemTypes_t::ITEM_TYPE_KEY` — `src/items.h`.
pub const ITEM_TYPE_KEY: u8 = 9;
/// C++ `ItemTypes_t::ITEM_TYPE_RUNE` — `src/items.h`.
pub const ITEM_TYPE_RUNE: u8 = 10;

/// Key a freshly loaded item table by [`ItemTypeId`].
pub fn key_by_item_type_id(items: HashMap<u16, ItemType>) -> HashMap<ItemTypeId, ItemType> {
    items
        .into_iter()
        .map(|(id, item)| (ItemTypeId(id), item))
        .collect()
}

#[derive(Clone)]
pub struct ItemDatabase {
    pub items: HashMap<ItemTypeId, ItemType>,
    /// C++ `clientIdToServerIdMap` — first server id wins for duplicate client ids (`src/items.cpp` `loadFromOtb`).
    pub client_to_server: HashMap<u16, u16>,
}

fn extract_attribute_key_value(elem: &BytesStart<'_>) -> Option<(String, String)> {
    let mut key: Option<String> = None;
    let mut value: Option<String> = None;
    for attr in elem.attributes() {
        let Ok(attr) = attr else {
            return None;
        };
        match attr.key.as_ref() {
            b"key" => key = Some(String::from_utf8_lossy(attr.value.as_ref()).into_owned()),
            b"value" => value = Some(String::from_utf8_lossy(attr.value.as_ref()).into_owned()),
            _ => {}
        }
    }
    match (key, value) {
        (Some(k), Some(v)) => Some((k, v)),
        _ => None,
    }
}

impl ItemDatabase {
    /// C++ `luaSpellRegister` rune arm — `luascript.cpp:15889–15895`.
    /// Patches `ItemType` name / rune levels / charges so look text and defaults match.
    pub fn apply_rune_spell_registration(&mut self, rune: &crate::spells::RuneSpellDef) {
        if rune.rune_id == 0 {
            return;
        }
        let mag = if rune.magic_level != 0 {
            rune.magic_level
        } else {
            rune.rune_magic_level
        };
        if mag == 0 && rune.level == 0 {
            return;
        }
        let Some(it) = self.items.get_mut(&ItemTypeId(rune.rune_id)) else {
            return;
        };
        if it.before_rune.is_none() {
            it.before_rune = Some(Box::new(crate::otb::BeforeRune {
                name: it.name.clone(),
                rune_level: it.rune_level,
                rune_mag_level: it.rune_mag_level,
                charges: it.charges,
            }));
        }
        // C++ always assigns `iType.name = rune->getName()`; skip empty so XML
        // `"spell rune"` survives datapacks that only name the instant conjure spell.
        if !rune.name.is_empty() {
            it.name.clone_from(&rune.name);
        }
        it.rune_mag_level = mag as i32;
        it.rune_level = rune.level as i32;
        it.charges = rune.charges;
    }

    /// Apply [`apply_rune_spell_registration`] for every registered rune. Items that an
    /// earlier call changed get their own data back first.
    pub fn apply_rune_spell_defs(&mut self, registry: &crate::spells::SpellRegistry) {
        for it in self.items.values_mut() {
            if let Some(before) = it.before_rune.take() {
                it.name = before.name;
                it.rune_level = before.rune_level;
                it.rune_mag_level = before.rune_mag_level;
                it.charges = before.charges;
            }
        }
        for rune in registry.runes_by_id.values() {
            self.apply_rune_spell_registration(rune);
        }
    }

    /// C++ `Items::buildInventoryList` — `src/items.cpp` (lines 511–530): `clientId`s for equipment-relevant
    /// item types (weapon, ammo, attack/defense, armor, certain slot bits). Sorted ascending (no dedup: matches C++ push order + `std::sort`).
    pub fn inventory_client_ids(&self) -> Vec<u16> {
        let mut v: Vec<u16> = self
            .items
            .values()
            .filter(|t| {
                t.weapon_type != 0
                    || t.ammo_type != 0
                    || t.attack != 0
                    || t.defense != 0
                    || t.extra_defense != 0
                    || t.armor != 0
                    || (t.slot_position
                        & (SLOTP_NECKLACE
                            | SLOTP_RING
                            | SLOTP_AMMO
                            | SLOTP_FEET
                            | SLOTP_HEAD
                            | SLOTP_ARMOR
                            | SLOTP_LEGS))
                        != 0
            })
            .map(|t| t.client_id)
            .collect();
        v.sort_unstable();
        v
    }

    /// OTB `FLAG_ANIMATION` — extra `0xFE` before duration in `addItem` (`src/networkmessage.cpp`).
    #[inline]
    pub fn is_animation_for_server(&self, server_id: ItemTypeId) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(super::otb::ItemType::is_animation)
    }

    /// Type id the client is sent: 7.72 `DisguiseTarget` for `Disguise` types
    /// (`objects.srv`), otherwise the type itself. Unknown types and rows without a
    /// client id pass through.
    /// Catalog type for an id the client sent (`wire_id_for_server` reversed). Unknown ids
    /// pass through.
    #[inline]
    pub fn server_for_wire(&self, wire_id: u16) -> ItemTypeId {
        ItemTypeId(
            self.client_to_server
                .get(&wire_id)
                .copied()
                .unwrap_or(wire_id),
        )
    }

    #[inline]
    pub fn wire_id_for_server(&self, server_id: ItemTypeId) -> u16 {
        match self.items.get(&server_id) {
            Some(t) if t.client_id != 0 => t.client_id,
            _ => server_id.get(),
        }
    }

    /// OTB `FLAG_STACKABLE` — `ItemType::stackable` (`src/items.cpp`).
    #[inline]
    pub fn stackable_for_server(&self, server_id: ItemTypeId) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(super::otb::ItemType::stackable)
    }

    /// Splash / fluid container group — `NetworkMessage::addItem` fluid byte (`src/networkmessage.cpp`).
    #[inline]
    pub fn is_splash_or_fluid_for_server(&self, server_id: ItemTypeId) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(|t| t.is_splash() || t.is_fluid_container())
    }

    /// 772 `CHEST` flag — unlimited container capacity (`operate.cc:612`/`625`).
    #[inline]
    pub fn is_chest_for_server(&self, server_id: ItemTypeId) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(super::otb::ItemType::is_chest)
    }

    /// Whether this item behaves as a container for loot nesting (`loadLootContainer` in TFS).
    /// C++ source of truth: `ItemType::isContainer()` => `group == ITEM_GROUP_CONTAINER` (`src/items.h`).
    pub fn is_container(&self, id: ItemTypeId) -> bool {
        self.items
            .get(&id)
            .is_some_and(super::otb::ItemType::is_container)
    }

    /// C++ `ItemType::isDepot()` — `src/items.h` (`type == ITEM_TYPE_DEPOT`).
    #[inline]
    pub fn is_depot(&self, id: ItemTypeId) -> bool {
        self.items
            .get(&id)
            .is_some_and(|t| t.type_tag == ITEM_TYPE_DEPOT)
    }

    /// 772 `DISTUSE` — ranged use up to 7 tiles (`cract.cc:761` `ObjectInRange(Obj2, 7)`).
    ///
    /// OTB has no DistUse bit. Must be set by offline content prep — **not** runtime `objects.srv`.
    #[inline]
    pub fn is_distuse(&self, server_id: ItemTypeId) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(super::otb::ItemType::is_distuse)
    }

    /// Openable as a container window — normal bags or map depot lockers (`actions.cpp`).
    #[inline]
    pub fn is_openable_container(&self, id: ItemTypeId) -> bool {
        self.is_container(id) || self.is_depot(id)
    }

    /// Default `subType` for loot when omitted: C++ uses `ItemType::charges` (`src/items.h`).
    pub fn charges_default(&self, id: ItemTypeId) -> i32 {
        self.items.get(&id).map_or(0, |t| t.charges as i32)
    }

    /// Per-tile terrain weight for ground BANK types — OTB `ITEM_ATTR_SPEED` (`src/items.cpp`).
    ///
    /// 1098: walk step duration (`Creature::getStepDuration`). 772: same field after optional
    /// `objects.srv` overlay — 772 `Waypoints` (`cract.cc` pathfinding + `NotifyGo`).
    /// NOT `items.xml` `"speed"` (equipment bonus = `abilities.speed`).
    #[inline]
    pub fn ground_speed_for_item(&self, server_id: ItemTypeId) -> u32 {
        let raw = self.items.get(&server_id).map_or(0, |t| t.speed);
        if raw == 0 { 150 } else { u32::from(raw) }
    }

    /// 772 `WAYPOINTS` for `TShortway::FillMap` — raw OTB speed; `0` is invalid (`cract.cc:95-98`).
    #[inline]
    pub fn waypoints_raw_for_item(&self, server_id: ItemTypeId) -> Option<u16> {
        self.items
            .get(&server_id)
            .map(super::otb::ItemType::waypoints_raw)
    }

    #[inline]
    pub fn is_terrain_bank(&self, server_id: ItemTypeId) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(super::otb::ItemType::is_terrain_bank)
    }

    #[inline]
    pub fn is_unpassable(&self, server_id: ItemTypeId) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(super::otb::ItemType::is_unpassable)
    }

    /// 772 field Unpass including Bank+wp0 after cliff clear-solid (lesson 171 / 255).
    #[inline]
    pub fn is_unpassable_for_field(&self, server_id: ItemTypeId) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(super::otb::ItemType::is_unpassable_for_field)
    }

    #[inline]
    pub fn is_immovable(&self, server_id: ItemTypeId) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(super::otb::ItemType::is_immovable)
    }

    #[inline]
    pub fn is_avoid_hazard(&self, server_id: ItemTypeId) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(super::otb::ItemType::is_avoid_hazard)
    }

    /// 772 `CoordinateFlag(AVOID)` — magic fields **and** furniture/terrain
    /// (`objects.srv` `Avoid` flag). Furniture (`AvoidDamageTypes=0`) maps to OTB
    /// `blockPathFind`; magic fields map to `ITEM_TYPE_MAGICFIELD`. Used by NPC/monster
    /// `MovePossible` (`crnonpl.cc:1672-1679`, `:2141-2293`) and the push AVOID gate
    /// (`operate.cc:525`).
    #[inline]
    pub fn is_avoid(&self, server_id: ItemTypeId) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(super::otb::ItemType::is_avoid)
    }

    /// 772 `ObjType.getAttribute(AVOIDDAMAGETYPES)` — the damage type a magic field inflicts
    /// (`crnonpl.cc:2263`). Resolved from the items.xml `<attribute key="field" value="…"/>`
    /// (fire/poison/energy). Returns `None` for non-fields or unknown field kinds.
    ///
    /// C++ `DamageType` values: `DAMAGE_POISON=0x2`, `DAMAGE_FIRE=0x4`, `DAMAGE_ENERGY=0x8`
    /// (`enums.hh:147`).
    #[inline]
    pub fn avoid_damage_type(&self, server_id: ItemTypeId) -> Option<FieldDamageType> {
        let t = self.items.get(&server_id)?;
        if !t.is_avoid_hazard() {
            return None;
        }
        match t.xml_attributes.get("field").map(String::as_str) {
            Some("fire") => Some(FieldDamageType::Fire),
            Some("poison" | "earth") => Some(FieldDamageType::Poison),
            Some("energy") => Some(FieldDamageType::Energy),
            _ => None,
        }
    }

    /// Resolve `name="..."` loot references; errors if unknown or ambiguous (see `monsters.cpp` `loadLootItem`).
    pub fn item_id_by_exact_name(&self, name: &str, file: &str) -> Result<u16> {
        let lower = name.to_ascii_lowercase();
        let mut matches: Vec<ItemTypeId> = self
            .items
            .iter()
            .filter(|(_, it)| !it.name.is_empty() && it.name.to_ascii_lowercase() == lower)
            .map(|(&id, _)| id)
            .collect();
        matches.sort_unstable();
        match matches.len() {
            0 => Err(TfsRustError::Content {
                file: file.to_string(),
                message: format!("unknown loot item name \"{name}\""),
            }),
            1 => Ok(matches[0].get()),
            _ => Err(TfsRustError::Content {
                file: file.to_string(),
                message: format!("non-unique loot item name \"{name}\""),
            }),
        }
    }

    pub fn load(otb_path: &Path, xml_path: &Path) -> Result<Self> {
        info!("Loading OTB from {:?}", otb_path);
        let mut items = OtbLoader::load_from_file(otb_path)?;

        info!("Merging items.xml from {:?}", xml_path);
        Self::merge_xml(&mut items, xml_path)?;

        let client_to_server = Self::build_client_to_server_map(&items);
        Ok(Self {
            items: key_by_item_type_id(items),
            client_to_server,
        })
    }

    /// C++ `clientIdToServerIdMap` — `src/items.cpp` `loadFromOtb` emplaces every `clientId` including `0`.
    /// We skip `client_id == 0` so the map has no useless entries; see `tasks/items-parsing-audit.md` OTB-2.
    /// C++ `loadFromOtb` emplaces `clientId == 0`; reverse lookup would be useless, so we omit those entries.
    fn build_client_to_server_map(items: &HashMap<u16, ItemType>) -> HashMap<u16, u16> {
        let mut m = HashMap::new();
        for (&sid, it) in items {
            if it.client_id != 0 {
                m.entry(it.client_id).or_insert(sid);
            }
        }
        m
    }

    fn merge_xml(items: &mut HashMap<u16, ItemType>, xml_path: &Path) -> Result<()> {
        let xml_str = std::fs::read_to_string(xml_path).map_err(|e| TfsRustError::Content {
            file: xml_path.to_string_lossy().into(),
            message: e.to_string(),
        })?;

        let mut reader = Reader::from_str(&xml_str);
        reader.config_mut().trim_text(true);
        let mut buf = Vec::new();
        let mut current_ids: Vec<u16> = Vec::new();
        let mut xml_defined_ids: HashSet<u16> = HashSet::new();

        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e) | Event::Empty(e)) if e.name().as_ref() == b"item" => {
                    current_ids.clear();
                    let mut id: Option<u16> = None;
                    let mut from_id: Option<u16> = None;
                    let mut to_id: Option<u16> = None;
                    let mut name: Option<String> = None;
                    let mut article: Option<String> = None;
                    let mut plural: Option<String> = None;

                    for attr in e.attributes() {
                        let attr = attr.map_err(|err| TfsRustError::Content {
                            file: xml_path.to_string_lossy().into_owned(),
                            message: err.to_string(),
                        })?;
                        let key = attr.key.as_ref();
                        let value = String::from_utf8_lossy(attr.value.as_ref()).into_owned();
                        match key {
                            b"id" => {
                                id = Some(parse_u16_attr(xml_path, "id", &value)?);
                            }
                            b"fromid" => {
                                from_id = Some(parse_u16_attr(xml_path, "fromid", &value)?);
                            }
                            b"toid" => {
                                to_id = Some(parse_u16_attr(xml_path, "toid", &value)?);
                            }
                            b"name" => name = Some(value),
                            b"article" => article = Some(value),
                            b"plural" => plural = Some(value),
                            _ => {}
                        }
                    }

                    if let Some(single) = id {
                        current_ids.push(single);
                    } else if let (Some(start), Some(end)) = (from_id, to_id) {
                        if start > end {
                            return Err(TfsRustError::Content {
                                file: xml_path.to_string_lossy().into_owned(),
                                message: format!("invalid item range: fromid {start} > toid {end}"),
                            });
                        }
                        current_ids.extend(start..=end);
                    } else {
                        return Err(TfsRustError::Content {
                            file: xml_path.to_string_lossy().into_owned(),
                            message: "item entry missing required id/fromid+toid".to_string(),
                        });
                    }

                    current_ids.retain(|item_id| {
                        let duplicate = !xml_defined_ids.insert(*item_id);
                        if duplicate {
                            warn!(
                                target: "tfs_rust_content::items",
                                item_id,
                                "duplicate item definition in items.xml (C++ warns and keeps first definition)"
                            );
                        }
                        !duplicate
                    });

                    if let Some(name) = name {
                        for id in &current_ids {
                            let entry = items.entry(*id).or_insert_with(|| ItemType {
                                id: *id,
                                server_id: *id,
                                ..ItemType::default()
                            });
                            entry.name.clone_from(&name);
                        }
                    }
                    if let Some(a) = article {
                        for id in &current_ids {
                            let entry = items.entry(*id).or_insert_with(|| ItemType {
                                id: *id,
                                server_id: *id,
                                ..ItemType::default()
                            });
                            entry.article.clone_from(&a);
                        }
                    }
                    if let Some(p) = plural {
                        for id in &current_ids {
                            let entry = items.entry(*id).or_insert_with(|| ItemType {
                                id: *id,
                                server_id: *id,
                                ..ItemType::default()
                            });
                            entry.plural_name.clone_from(&p);
                        }
                    }
                }
                Ok(Event::Empty(e)) if e.name().as_ref() == b"attribute" => {
                    Self::apply_attribute_event(items, &current_ids, &e, xml_path);
                }
                Ok(Event::Start(e)) if e.name().as_ref() == b"attribute" => {
                    let parent = Self::apply_attribute_event(items, &current_ids, &e, xml_path);
                    let parent_key = parent.as_ref().map(|(k, _)| k.clone());
                    let mut depth = 1usize;
                    while depth > 0 {
                        match reader.read_event_into(&mut buf) {
                            Ok(Event::Start(inner)) if inner.name().as_ref() == b"attribute" => {
                                depth += 1;
                                let child = extract_attribute_key_value(&inner);
                                if depth == 2
                                    && let (Some(parent_key), Some((child_key, child_value))) =
                                        (&parent_key, child)
                                {
                                    for id in &current_ids {
                                        let entry = items.entry(*id).or_insert_with(|| ItemType {
                                            id: *id,
                                            server_id: *id,
                                            ..ItemType::default()
                                        });
                                        apply_nested_xml_attribute(
                                            entry,
                                            parent_key,
                                            &child_key,
                                            &child_value,
                                        );
                                    }
                                }
                            }
                            Ok(Event::Empty(inner)) if inner.name().as_ref() == b"attribute" => {
                                let child = extract_attribute_key_value(&inner);
                                if depth == 1
                                    && let (Some(parent_key), Some((child_key, child_value))) =
                                        (&parent_key, child)
                                {
                                    for id in &current_ids {
                                        let entry = items.entry(*id).or_insert_with(|| ItemType {
                                            id: *id,
                                            server_id: *id,
                                            ..ItemType::default()
                                        });
                                        apply_nested_xml_attribute(
                                            entry,
                                            parent_key,
                                            &child_key,
                                            &child_value,
                                        );
                                    }
                                }
                            }
                            Ok(Event::End(inner)) if inner.name().as_ref() == b"attribute" => {
                                depth = depth.saturating_sub(1);
                            }
                            Ok(Event::Eof) => break,
                            Err(err) => {
                                return Err(TfsRustError::Content {
                                    file: xml_path.to_string_lossy().into_owned(),
                                    message: err.to_string(),
                                });
                            }
                            _ => {}
                        }
                        buf.clear();
                    }
                }
                Ok(Event::End(e)) if e.name().as_ref() == b"item" => {
                    for &id in &current_ids {
                        if let Some(it) = items.get(&id) {
                            warn_bed_type_mismatch(id, it);
                        }
                    }
                    current_ids.clear();
                }
                Ok(Event::Eof) => break,
                Err(err) => {
                    return Err(TfsRustError::Content {
                        file: xml_path.to_string_lossy().into_owned(),
                        message: err.to_string(),
                    });
                }
                _ => {}
            }
            buf.clear();
        }

        link_bed_transforms(items);
        Ok(())
    }

    fn apply_attribute_event(
        items: &mut HashMap<u16, ItemType>,
        current_ids: &[u16],
        elem: &BytesStart<'_>,
        xml_path: &Path,
    ) -> Option<(String, String)> {
        if current_ids.is_empty() {
            return None;
        }

        let Some((key, value)) = extract_attribute_key_value(elem) else {
            warn!(
                target: "tfs_rust_content::items",
                file = %xml_path.display(),
                "invalid xml attribute encoding in items.xml"
            );
            return None;
        };
        for id in current_ids {
            let entry = items.entry(*id).or_insert_with(|| ItemType {
                id: *id,
                server_id: *id,
                ..ItemType::default()
            });
            apply_xml_attribute(entry, &key, &value, *id);
        }

        Some((key, value))
    }
}

fn parse_u16_attr(path: &Path, name: &str, value: &str) -> Result<u16> {
    value.parse::<u16>().map_err(|err| TfsRustError::Content {
        file: path.to_string_lossy().into_owned(),
        message: format!("invalid {name} '{value}': {err}"),
    })
}

/// `SlotPositionBits` — `src/items.h`
const SLOTP_HEAD: u32 = 1 << 0;
const SLOTP_NECKLACE: u32 = 1 << 1;
const SLOTP_BACKPACK: u32 = 1 << 2;
const SLOTP_ARMOR: u32 = 1 << 3;
const SLOTP_RIGHT: u32 = 1 << 4;
const SLOTP_LEFT: u32 = 1 << 5;
const SLOTP_LEGS: u32 = 1 << 6;
const SLOTP_FEET: u32 = 1 << 7;
const SLOTP_RING: u32 = 1 << 8;
const SLOTP_AMMO: u32 = 1 << 9;
const SLOTP_TWO_HAND: u32 = 1 << 11;
const SLOTP_HAND: u32 = SLOTP_LEFT | SLOTP_RIGHT;

/// C++ `TileStatesMap` / `TILESTATE_FLOORCHANGE_*` — `src/items.cpp` ~154–162, `src/tile.h`.
fn floorchange_token_bit(tok: &str) -> Option<u8> {
    match tok {
        "down" => Some(1 << 0),
        "north" => Some(1 << 1),
        "south" => Some(1 << 2),
        "east" => Some(1 << 3),
        "west" => Some(1 << 4),
        "southalt" => Some(1 << 5),
        "eastalt" => Some(1 << 6),
        _ => None,
    }
}

/// C++ `ITEM_PARSE_SLOTTYPE` — single token only (`src/items.cpp` ~740–769). Returns `true` if recognized.
fn apply_slot_type_token(item: &mut ItemType, tok: &str) -> bool {
    match tok {
        "head" => {
            item.slot_position |= SLOTP_HEAD;
            true
        }
        "body" => {
            item.slot_position |= SLOTP_ARMOR;
            true
        }
        "legs" => {
            item.slot_position |= SLOTP_LEGS;
            true
        }
        "feet" => {
            item.slot_position |= SLOTP_FEET;
            true
        }
        "backpack" => {
            item.slot_position |= SLOTP_BACKPACK;
            true
        }
        "two-handed" => {
            item.slot_position |= SLOTP_TWO_HAND;
            true
        }
        "right-hand" => {
            item.slot_position &= !SLOTP_LEFT;
            true
        }
        "left-hand" => {
            item.slot_position &= !SLOTP_RIGHT;
            true
        }
        "necklace" => {
            item.slot_position |= SLOTP_NECKLACE;
            true
        }
        "ring" => {
            item.slot_position |= SLOTP_RING;
            true
        }
        "ammo" => {
            item.slot_position |= SLOTP_AMMO;
            true
        }
        "hand" => {
            item.slot_position |= SLOTP_HAND;
            true
        }
        _ => false,
    }
}

fn parse_xml_bool(value: &str) -> Option<bool> {
    let v = value.to_ascii_lowercase();
    match v.as_str() {
        "1" | "true" | "yes" => Some(true),
        "0" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// C++ `getMagicEffect` names used by items.xml — 772 `CONST_ME_*` wire bytes
/// (`tools.cpp` `magicEffectNames`; `const.h:11-35`). Names beyond the 772 client
/// range are dropped.
fn parse_item_magic_effect(value: &str) -> Option<u8> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "redspark" => 1,
        "bluebubble" => 2,
        "poff" => 3,
        "yellowspark" => 4,
        "explosionarea" => 5,
        "explosion" => 6,
        "firearea" => 7,
        "yellowbubble" => 8,
        "greenbubble" => 9,
        "blackspark" => 10,
        "teleport" => 11,
        "energy" => 12,
        "blueshimmer" => 13,
        "redshimmer" => 14,
        "greenshimmer" => 15,
        "fire" => 16,
        "greenspark" => 17,
        "mortarea" => 18,
        "greennote" => 19,
        "rednote" => 20,
        "poison" => 21,
        "yellownote" => 22,
        "purplenote" => 23,
        "bluenote" => 24,
        "whitenote" => 25,
        _ => return None,
    })
}

/// C++ `getDirection` — `tools.cpp`. Unknown tokens stay `DIRECTION_NORTH` (0).
fn parse_partner_direction(value: &str) -> u8 {
    match value.trim().to_ascii_lowercase().as_str() {
        "east" => 1,
        "south" => 2,
        "west" => 3,
        "southwest" | "south-west" => 4,
        "southeast" | "south-east" => 5,
        "northwest" | "north-west" => 6,
        "northeast" | "north-east" => 7,
        _ => 0,
    }
}

/// C++ `ITEM_PARSE_MALETRANSFORMTO` / `FEMALETRANSFORMTO` other-type `transformToFree` link
/// (`src/items.cpp`). Runs after the full XML merge so destination types exist.
pub(crate) fn link_bed_transforms(items: &mut HashMap<u16, ItemType>) {
    let mut links: Vec<(u16, u16, u16)> = items
        .iter()
        .map(|(&id, it)| (id, it.transform_to_on_use[0], it.transform_to_on_use[1]))
        .collect();
    // Beds that share a sleeper: the lowest id wins on every boot, as in TFS file order.
    links.sort_unstable();
    for (id, female, male) in links {
        for dest in [female, male] {
            if dest == 0 {
                continue;
            }
            let other = items.entry(dest).or_insert_with(|| ItemType {
                id: dest,
                server_id: dest,
                ..ItemType::default()
            });
            if other.transform_to_free == 0 {
                other.transform_to_free = id;
            }
        }
    }
}

/// C++ `getShootType` — `src/items.cpp` ~846 (`ITEM_PARSE_SHOOTTYPE`).
/// Maps `items.xml` `shoottype` string → `ShootEffect` byte (`const.h` `ShootType_t`).
/// Returns `None` for unknown values (C++ warns and leaves `SHOOT_NONE`).
fn parse_shoot_type(value: &str) -> Option<u8> {
    use tfs_rust_common::enums::ShootEffect;
    let v = value.to_ascii_lowercase();
    Some(match v.as_str() {
        "spear" => ShootEffect::Spear as u8,
        "bolt" => ShootEffect::Bolt as u8,
        "arrow" => ShootEffect::Arrow as u8,
        "fire" => ShootEffect::Fire as u8,
        "energy" => ShootEffect::Energy as u8,
        "poisonarrow" | "poison_arrow" => ShootEffect::PoisonArrow as u8,
        "burstarrow" | "burst_arrow" => ShootEffect::BurstArrow as u8,
        "throwingstar" | "throwing_star" => ShootEffect::ThrowingStar as u8,
        "throwingknife" | "throwing_knife" => ShootEffect::ThrowingKnife as u8,
        "smallstone" | "small_stone" => ShootEffect::SmallStone as u8,
        "death" => ShootEffect::Death as u8,
        "largerock" | "large_rock" => ShootEffect::LargeRock as u8,
        "snowball" => ShootEffect::Snowball as u8,
        "powerbolt" | "power_bolt" => ShootEffect::PowerBolt as u8,
        "poison" => ShootEffect::Poison as u8,
        // 8.0 `shootTypeNames` (`tools.cpp`). 772 `AnimationType` stops at poison.
        "infernalbolt" => ShootEffect::InfernalBolt as u8,
        "huntingspear" => ShootEffect::HuntingSpear as u8,
        "enchantedspear" => ShootEffect::EnchantedSpear as u8,
        "redstar" => ShootEffect::RedStar as u8,
        "greenstar" => ShootEffect::GreenStar as u8,
        "royalspear" => ShootEffect::RoyalSpear as u8,
        "sniperarrow" => ShootEffect::SniperArrow as u8,
        "onyxarrow" => ShootEffect::OnyxArrow as u8,
        "piercingbolt" => ShootEffect::PiercingBolt as u8,
        "whirlwindsword" => ShootEffect::WhirlwindSword as u8,
        "whirlwindaxe" => ShootEffect::WhirlwindAxe as u8,
        // 8.0 `tools.cpp` spells this one `whirldwindclub`.
        "whirlwindclub" | "whirldwindclub" => ShootEffect::WhirlwindClub as u8,
        "etherealspear" => ShootEffect::EtherealSpear as u8,
        "ice" => ShootEffect::Ice as u8,
        "earth" => ShootEffect::Earth as u8,
        "holy" => ShootEffect::Holy as u8,
        "suddendeath" => ShootEffect::SuddenDeath as u8,
        "flasharrow" => ShootEffect::FlashArrow as u8,
        "flammingarrow" => ShootEffect::FlammingArrow as u8,
        "shiverarrow" => ShootEffect::ShiverArrow as u8,
        "energyball" => ShootEffect::EnergyBall as u8,
        "smallice" => ShootEffect::SmallIce as u8,
        "smallholy" => ShootEffect::SmallHoly as u8,
        "smallearth" => ShootEffect::SmallEarth as u8,
        "eartharrow" => ShootEffect::EarthArrow as u8,
        "explosion" => ShootEffect::Explosion as u8,
        "cake" => ShootEffect::Cake as u8,
        "tarsalarrow" => ShootEffect::TarsalArrow as u8,
        "vortexbolt" => ShootEffect::VortexBolt as u8,
        "prismaticbolt" => ShootEffect::PrismaticBolt as u8,
        "crystallinearrow" => ShootEffect::CrystallineArrow as u8,
        "drillbolt" => ShootEffect::DrillBolt as u8,
        "envenomedarrow" => ShootEffect::EnvenomedArrow as u8,
        "gloothspear" => ShootEffect::GloothSpear as u8,
        "simplearrow" => ShootEffect::SimpleArrow as u8,
        _ => return None,
    })
}

/// C++ `FluidTypesMap` names (`src/items.cpp` ~182) mapped to **772 sequential**
/// `FLUID_*` (`const.h:94-106`), not TFS 1.4.2 colour-mapped subtypes.
/// Unknown names leave `FLUID_NONE` (C++ warns in `ITEM_PARSE_FLUIDSOURCE`).
fn parse_fluid_source(value: &str) -> Option<u8> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "none" => 0,                // FLUID_NONE
        "water" => 1,               // FLUID_WATER
        "wine" => 2,                // FLUID_WINE
        "beer" => 3,                // FLUID_BEER
        "mud" => 4,                 // FLUID_MUD
        "blood" => 5,               // FLUID_BLOOD
        "slime" => 6,               // FLUID_SLIME
        "oil" => 7,                 // FLUID_OIL
        "urine" => 8,               // FLUID_URINE
        "milk" => 9,                // FLUID_MILK
        "mana" | "manafluid" => 10, // FLUID_MANAFLUID
        "life" | "lifefluid" => 11, // FLUID_LIFEFLUID
        "lemonade" => 12,           // FLUID_LEMONADE
        "rum" => 13,                // sequential fluid after lemonade (`items.srv` TypeID 13)
        _ => return None,
    })
}

fn apply_nested_xml_attribute(item: &mut ItemType, parent_key: &str, key: &str, value: &str) {
    let composite = format!(
        "{}.{}",
        parent_key.to_ascii_lowercase(),
        key.to_ascii_lowercase()
    );
    item.xml_attributes.insert(composite, value.to_string());
}

/// C++: end of `Items::parseItemNode` — `src/items.cpp` (lines 1381–1383). Uses `xml_attributes` until
/// `ItemType` has `type` + transform fields like C++.
fn warn_bed_type_mismatch(item_id: u16, item: &ItemType) {
    if item.is_bed() {
        return;
    }
    let tfree = item.transform_to_free;
    let m = item.transform_to_on_use[1];
    let f = item.transform_to_on_use[0];
    if tfree == 0 && m == 0 && f == 0 {
        return;
    }
    warn!(
        target: "tfs_rust_content::items",
        item_id,
        "item is not set as a bed-type (C++: Items::parseItemNode bed check)"
    );
}

fn warn_unknown_xml_key_once(item_id: u16, key: &str) {
    let warned = UNKNOWN_XML_KEYS_WARNED.get_or_init(|| Mutex::new(HashSet::new()));
    let Ok(mut guard) = warned.lock() else {
        warn!(
            target: "tfs_rust_content::items",
            item_id,
            key,
            "unknown items.xml key (warning cache poisoned); key stored in xml_attributes"
        );
        return;
    };

    if guard.insert(key.to_string()) {
        warn!(
            target: "tfs_rust_content::items",
            item_id,
            key,
            "unknown items.xml key (first occurrence; key stored in xml_attributes)"
        );
    }
}

pub(crate) fn apply_xml_attribute(item: &mut ItemType, key: &str, value: &str, item_id: u16) {
    let k = key.to_ascii_lowercase();
    item.xml_attributes.insert(k.clone(), value.to_string());
    if apply_ability_attribute(&mut item.abilities, k.as_str(), value) {
        return;
    }
    match k.as_str() {
        "type" => {
            let type_value = value.to_ascii_lowercase();
            match type_value.as_str() {
                "container" => {
                    item.group = ItemType::GROUP_CONTAINER;
                    item.type_tag = ITEM_TYPE_CONTAINER;
                }
                "depot" => item.type_tag = ITEM_TYPE_DEPOT,
                "mailbox" => item.type_tag = ITEM_TYPE_MAILBOX,
                "trashholder" => item.type_tag = ITEM_TYPE_TRASHHOLDER,
                "magicfield" => item.type_tag = ITEM_TYPE_MAGICFIELD,
                "door" => item.type_tag = ITEM_TYPE_DOOR,
                "teleport" => item.type_tag = ITEM_TYPE_TELEPORT,
                "bed" => item.type_tag = ITEM_TYPE_BED,
                "key" => item.type_tag = ITEM_TYPE_KEY,
                "rune" => item.type_tag = ITEM_TYPE_RUNE,
                _ => {
                    warn!(
                        target: "tfs_rust_content::items",
                        item_id,
                        key = "type",
                        value,
                        "unknown item type token in items.xml (C++ warns)"
                    );
                }
            }
        }
        "description" => item.description = value.to_string(),
        // 772 `ELEVATION` attribute (`enums.hh:760`) — used by `GetHeight` (`info.cc:689`).
        "elevation" => {
            if let Ok(v) = value.parse::<i32>() {
                item.elevation = v;
            }
        }
        "weight" => {
            if let Ok(v) = value.parse::<u32>() {
                item.weight = v;
            }
        }
        "rotateto" => {
            if let Ok(v) = value.parse::<u16>() {
                item.rotate_to = v;
            }
        }
        // C++ `ITEM_PARSE_FIELD` — `it.type = ITEM_TYPE_MAGICFIELD` (`src/items.cpp` ~1160–1162).
        "field" => item.type_tag = ITEM_TYPE_MAGICFIELD,
        // C++ `ITEM_PARSE_FLOORCHANGE` — `it.floorChange |=` bitmask (`src/items.cpp` ~670–678).
        "floorchange" => {
            let tok = value.trim().to_ascii_lowercase();
            if tok.is_empty() {
                warn!(
                    target: "tfs_rust_content::items",
                    item_id,
                    key = "floorchange",
                    "unknown floorChange in items.xml (empty token; C++ warns)"
                );
            } else if let Some(bit) = floorchange_token_bit(tok.as_str()) {
                item.floor_change |= bit;
            } else {
                warn!(
                    target: "tfs_rust_content::items",
                    item_id,
                    key = "floorchange",
                    value = %value,
                    "unknown floorChange in items.xml (C++ warns)"
                );
            }
        }
        // C++ `ITEM_PARSE_CHARGES` — `src/items.cpp` (`it.charges`).
        "charges" => {
            if let Ok(v) = value.parse::<u32>() {
                item.charges = v;
            }
        }
        // C++ `ITEM_PARSE_SLOTTYPE` — one string only; `head|body` is unknown (`src/items.cpp` ~740–769).
        "slottype" => {
            let tok = value.trim().to_ascii_lowercase();
            if tok.is_empty() || !apply_slot_type_token(item, tok.as_str()) {
                warn!(
                    target: "tfs_rust_content::items",
                    item_id,
                    key = "slottype",
                    value = %value,
                    "unknown slotType in items.xml (C++ warns)"
                );
            }
        }
        "weapontype" => {
            let w = value.to_ascii_lowercase();
            match w.as_str() {
                "sword" => item.weapon_type = 1,
                "club" => item.weapon_type = 2,
                "axe" => item.weapon_type = 3,
                "shield" => item.weapon_type = 4,
                "distance" => item.weapon_type = 5,
                "wand" => item.weapon_type = 6,
                "ammunition" => item.weapon_type = 7,
                _ => {
                    // C++: `src/items.cpp` (Unknown weaponType) — leaves `weaponType` unchanged on unknown.
                    warn!(
                        target: "tfs_rust_content::items",
                        item_id,
                        key = "weapontype",
                        value,
                        "unknown weaponType in items.xml (C++ warns)"
                    );
                }
            }
        }
        "attack" => {
            if let Ok(v) = value.parse::<i32>() {
                item.attack = v;
            }
        }
        "defense" => {
            if let Ok(v) = value.parse::<i32>() {
                item.defense = v;
            }
        }
        "extradef" | "extradefense" => {
            if let Ok(v) = value.parse::<i32>() {
                item.extra_defense = v;
            }
        }
        "moveable" | "movable" => {
            item.moveable_override = parse_xml_bool(value);
        }
        // C++ `ITEM_PARSE_BLOCKING` — `src/items.cpp` ~1346 (`it.blockSolid = value`).
        "blocking" => {
            item.block_solid_override = parse_xml_bool(value);
        }
        "blockprojectile" => {
            item.block_projectile_override = parse_xml_bool(value);
        }
        "allowpickupable" | "pickupable" => {
            item.allow_pickupable = parse_xml_bool(value).unwrap_or(false);
        }
        "forceserialize" | "forcesave" => {
            item.force_serialize = parse_xml_bool(value).unwrap_or(false);
        }
        "replaceable" => {
            item.replaceable = parse_xml_bool(value).unwrap_or(item.replaceable);
        }
        "walkstack" => {
            item.walk_stack = parse_xml_bool(value).unwrap_or(item.walk_stack);
        }
        "storeitem" => {
            item.store_item = parse_xml_bool(value).unwrap_or(false);
        }
        // 772 `CHEST` flag — unlimited container capacity (`operate.cc:612`/`625`).
        "chest" => {
            item.is_chest = parse_xml_bool(value).unwrap_or(false);
        }
        // 772 `UNLAY` flag — objects cannot be laid on this tile object (`enums.hh:239`).
        "unlay" => {
            item.unlay = parse_xml_bool(value).unwrap_or(false);
        }
        // C++ `ITEM_PARSE_READABLE` — `src/items.cpp` ~709 (`it.canReadText = value`).
        "readable" => {
            if let Some(v) = parse_xml_bool(value) {
                item.can_read_text_override = Some(v);
            }
        }
        // C++ `ITEM_PARSE_WRITEABLE` — `src/items.cpp` ~713–716 (`canWriteText` + `canReadText = canWriteText`).
        "writeable" => {
            if let Some(v) = parse_xml_bool(value) {
                item.can_write_text = v;
                item.can_read_text_override = Some(v);
            }
        }
        // 7.72 `WRITEONCE` flag (`objects.srv`): text can be written while there is none.
        "writeonce" => {
            if let Some(v) = parse_xml_bool(value) {
                item.write_once = v;
                if v {
                    item.can_read_text_override = Some(true);
                }
            }
        }
        "maxtextlen" => {
            if let Ok(v) = value.parse::<u16>() {
                item.max_text_len = v;
            }
        }
        // Pack-only: TFS has no `ITEM_PARSE_FORCEUSE`; 772 `FLAG_FORCEUSE` (`operate.cc:368`).
        "forceuse" => {
            item.force_use_override = parse_xml_bool(value);
        }
        // C++ `ITEM_PARSE_EFFECT` — `src/items.cpp` (`it.magicEffect = getMagicEffect`).
        "effect" => {
            if let Some(fx) = parse_item_magic_effect(value) {
                item.magic_effect = fx;
            } else {
                warn!(
                    target: "tfs_rust_content::items",
                    item_id,
                    key = "effect",
                    value,
                    "unknown effect in items.xml (C++ warns)"
                );
            }
        }
        // C++ `ITEM_PARSE_WRITEONCEITEMID` — `src/items.cpp`.
        "writeonceitemid" => {
            if let Ok(v) = value.parse::<u16>() {
                item.write_once_item_id = v;
            }
        }
        // C++ `ITEM_PARSE_PARTNERDIRECTION` — `src/items.cpp`.
        "partnerdirection" => {
            item.bed_partner_dir = parse_partner_direction(value);
        }
        // C++ `ITEM_PARSE_MALETRANSFORMTO` / `malesleeper` alias.
        "maletransformto" | "malesleeper" => {
            if let Ok(v) = value.parse::<u16>() {
                item.transform_to_on_use[tfs_rust_common::PlayerSex::Male as usize] = v;
                if item.transform_to_on_use[tfs_rust_common::PlayerSex::Female as usize] == 0 {
                    item.transform_to_on_use[tfs_rust_common::PlayerSex::Female as usize] = v;
                }
            }
        }
        // C++ `ITEM_PARSE_FEMALETRANSFORMTO` / `femalesleeper` alias.
        "femaletransformto" | "femalesleeper" => {
            if let Ok(v) = value.parse::<u16>() {
                item.transform_to_on_use[tfs_rust_common::PlayerSex::Female as usize] = v;
                if item.transform_to_on_use[tfs_rust_common::PlayerSex::Male as usize] == 0 {
                    item.transform_to_on_use[tfs_rust_common::PlayerSex::Male as usize] = v;
                }
            }
        }
        // C++ `ITEM_PARSE_TRANSFORMTO` — bed `transformToFree` (`src/items.cpp`).
        // Equip uses `transformequipto` / `transformdeequipto`, not this key.
        "transformto" => {
            if let Ok(v) = value.parse::<u16>() {
                item.transform_to_free = v;
            }
        }
        "containersize" => {
            if let Ok(v) = value.parse::<u16>() {
                item.max_items = v;
            }
        }
        "showcount" => {
            let v = value.to_ascii_lowercase();
            item.show_count = !(v == "0" || v == "false");
        }
        "ammotype" => {
            let v = value.to_ascii_lowercase();
            let parsed = match v.as_str() {
                "arrow" => Some(1u8),
                "bolt" => Some(2),
                "spear" | "huntingspear" | "hunting" => Some(3),
                "throwingstar" | "throwing star" => Some(4),
                "throwingknife" | "throwing knife" => Some(5),
                "stone" => Some(6),
                "snowball" => Some(7),
                _ => None,
            };
            if let Some(n) = parsed {
                item.ammo_type = n;
            } else {
                // C++: `getAmmoType` + warn when `AMMO_NONE` — `src/items.cpp` (Unknown ammoType).
                item.ammo_type = 0;
                warn!(
                    target: "tfs_rust_content::items",
                    item_id,
                    key = "ammotype",
                    value,
                    "unknown ammoType in items.xml (C++ warns)"
                );
            }
        }
        "armor" => {
            if let Ok(v) = value.parse::<i32>() {
                item.armor = v;
            }
        }
        "attackspeed" => {
            if let Ok(v) = value.parse::<u32>() {
                item.attack_speed = if v > 0 && v < 100 { 100 } else { v };
            }
        }
        "range" => {
            if let Ok(v) = value.parse::<i32>() {
                item.shoot_range = v;
            }
        }
        // C++ `ITEM_PARSE_SHOOTTYPE` — `src/items.cpp` ~846 (`shootType` → `ShootType_t`).
        // 772 `AMMOMISSILE`/`THROWMISSILE`/`WANDMISSILE` resolve to the same projectile enum
        // (`crcombat.cc:768,781,716`). PC-3: ranged strike projectile animation.
        "shoottype" => {
            item.shoot_effect = parse_shoot_type(value);
        }
        // 772 `AMMOSPECIALEFFECT` / `AMMOEFFECTSTRENGTH` / `THROWSPECIALEFFECT` /
        // `THROWEFFECTSTRENGTH` — `crcombat.cc:770-784` (player combat audit G6/G7).
        "ammospecialeffect" => {
            if let Ok(v) = value.parse::<u8>() {
                item.ammo_special_effect = v;
            }
        }
        "ammoeffectstrength" => {
            if let Ok(v) = value.parse::<i32>() {
                item.ammo_effect_strength = v;
            }
        }
        "throwspecialeffect" => {
            if let Ok(v) = value.parse::<u8>() {
                item.throw_special_effect = v;
            }
        }
        "throweffectstrength" => {
            if let Ok(v) = value.parse::<i32>() {
                item.throw_effect_strength = v;
            }
        }
        // C++ `ITEM_PARSE_HITCHANCE` — `src/items.cpp` ~851 (`hitChance` clamped to `[-100, 100]`).
        "hitchance" => {
            if let Ok(v) = value.parse::<i16>() {
                item.hit_chance = v.clamp(-100, 100) as i8;
            }
        }
        // C++ `ITEM_PARSE_MAXHITCHANCE` — `src/items.cpp` ~856 (`maxHitChance` capped at 100).
        "maxhitchance" => {
            if let Ok(v) = value.parse::<i32>() {
                item.max_hit_chance = v.clamp(0, 100);
            }
        }
        // C++ `ITEM_PARSE_SHOWCHARGES` / `ITEM_PARSE_SHOWATTRIBUTES` / `ITEM_PARSE_LEVELREQUIRED` /
        // `ITEM_PARSE_MAGICLEVELREQUIRED` / `ITEM_PARSE_VOCATION` — `src/items.cpp`.
        "showcharges" => {
            item.show_charges = parse_xml_bool(value).unwrap_or(false);
        }
        "showattributes" => {
            item.show_attributes = parse_xml_bool(value).unwrap_or(false);
        }
        // C++ `ITEM_PARSE_DURATION` / `ITEM_PARSE_DECAYTO` / `ITEM_PARSE_STOPDURATION` /
        // `ITEM_PARSE_SHOWDURATION` — `src/items.cpp` (~787–817).
        "duration" => {
            if let Ok(v) = value.parse::<u32>() {
                item.decay_time = v;
            }
        }
        "decayto" => {
            if let Ok(v) = value.parse::<i32>() {
                item.decay_to = v;
                if v >= 0 && v as u16 == item.id {
                    warn!(
                        target: "tfs_rust_content::items",
                        item_id,
                        decay_to = v,
                        "Item is decaying to itself (C++ Items::parseItemNode warning)"
                    );
                }
            }
        }
        "stopduration" => {
            item.stop_time = parse_xml_bool(value).unwrap_or(false);
        }
        "showduration" => {
            item.show_duration = parse_xml_bool(value).unwrap_or(false);
        }
        // C++ `ITEM_PARSE_DESTROYTO` — `src/items.cpp` (~1299); `ItemType::destroyTo`.
        "destroyto" => {
            if let Ok(v) = value.parse::<u16>() {
                item.destroy_to = v;
            }
        }
        // C++ `ITEM_PARSE_FLUIDSOURCE` — `src/items.cpp` (~697); names → 772 sequential fluids.
        "fluidsource" => match parse_fluid_source(value) {
            Some(v) => item.fluid_source = v,
            None => {
                warn!(
                    target: "tfs_rust_content::items",
                    item_id,
                    value,
                    "unknown fluidSource in items.xml (C++ Items::parseItemNode warning)"
                );
            }
        },
        // C++ `ITEM_PARSE_RUNESPELLNAME` — `src/items.cpp` (~602); look text `("words")`.
        "runespellname" => {
            item.rune_spell_name = value.to_string();
        }
        "levelrequired" => {
            if let Ok(v) = value.parse::<u32>() {
                item.min_req_level = v;
            }
        }
        "magiclevelrequired" => {
            if let Ok(v) = value.parse::<u32>() {
                item.min_req_magic_level = v;
            }
        }
        "vocation" => {
            item.voc_equip_names.push(value.trim().to_ascii_lowercase());
        }
        // C++ `ITEM_PARSE_ALLOWDISTREAD` — `src/items.cpp` ~1351 (`it.allowDistRead`).
        "allowdistread" => {
            item.allow_dist_read_override = parse_xml_bool(value);
        }
        _ => {
            if !is_known_xml_key(&k) {
                warn_unknown_xml_key_once(item_id, &k);
            }
        }
    }
}

#[cfg(test)]
#[path = "items_tests.rs"]
mod tests;
