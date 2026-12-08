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

#[derive(Clone)]
pub struct ItemDatabase {
    pub items: HashMap<u16, ItemType>,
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
        let Some(it) = self.items.get_mut(&rune.rune_id) else {
            return;
        };
        // C++ always assigns `iType.name = rune->getName()`; skip empty so XML
        // `"spell rune"` survives datapacks that only name the instant conjure spell.
        if !rune.name.is_empty() {
            it.name = rune.name.clone();
        }
        it.rune_mag_level = mag as i32;
        it.rune_level = rune.level as i32;
        it.charges = rune.charges;
    }

    /// Apply [`apply_rune_spell_registration`] for every registered rune.
    pub fn apply_rune_spell_defs(&mut self, registry: &crate::spells::SpellRegistry) {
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
    pub fn is_animation_for_server(&self, server_id: u16) -> bool {
        self.items.get(&server_id).is_some_and(|t| t.is_animation())
    }

    /// Type id the client is sent: 7.72 `DisguiseTarget` for `Disguise` types
    /// (`objects.srv`), otherwise the type itself. Unknown types and rows without a
    /// client id pass through.
    #[inline]
    pub fn wire_id_for_server(&self, server_id: u16) -> u16 {
        match self.items.get(&server_id) {
            Some(t) if t.client_id != 0 => t.client_id,
            _ => server_id,
        }
    }

    /// OTB `FLAG_STACKABLE` — `ItemType::stackable` (`src/items.cpp`).
    #[inline]
    pub fn stackable_for_server(&self, server_id: u16) -> bool {
        self.items.get(&server_id).is_some_and(|t| t.stackable())
    }

    /// Splash / fluid container group — `NetworkMessage::addItem` fluid byte (`src/networkmessage.cpp`).
    #[inline]
    pub fn is_splash_or_fluid_for_server(&self, server_id: u16) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(|t| t.is_splash() || t.is_fluid_container())
    }

    /// 772 `CHEST` flag — unlimited container capacity (`operate.cc:612`/`625`).
    #[inline]
    pub fn is_chest_for_server(&self, server_id: u16) -> bool {
        self.items.get(&server_id).is_some_and(|t| t.is_chest())
    }

    /// Whether this item behaves as a container for loot nesting (`loadLootContainer` in TFS).
    /// C++ source of truth: `ItemType::isContainer()` => `group == ITEM_GROUP_CONTAINER` (`src/items.h`).
    pub fn is_container(&self, id: u16) -> bool {
        self.items.get(&id).is_some_and(|t| t.is_container())
    }

    /// C++ `ItemType::isDepot()` — `src/items.h` (`type == ITEM_TYPE_DEPOT`).
    #[inline]
    pub fn is_depot(&self, id: u16) -> bool {
        self.items
            .get(&id)
            .is_some_and(|t| t.type_tag == ITEM_TYPE_DEPOT)
    }

    /// 772 `DISTUSE` — ranged use up to 7 tiles (`cract.cc:761` `ObjectInRange(Obj2, 7)`).
    ///
    /// OTB has no DistUse bit. Must be set by offline content prep — **not** runtime `objects.srv`.
    #[inline]
    pub fn is_distuse(&self, server_id: u16) -> bool {
        self.items.get(&server_id).is_some_and(|t| t.is_distuse())
    }

    /// Openable as a container window — normal bags or map depot lockers (`actions.cpp`).
    #[inline]
    pub fn is_openable_container(&self, id: u16) -> bool {
        self.is_container(id) || self.is_depot(id)
    }

    /// Default `subType` for loot when omitted: C++ uses `ItemType::charges` (`src/items.h`).
    pub fn charges_default(&self, id: u16) -> i32 {
        self.items.get(&id).map(|t| t.charges as i32).unwrap_or(0)
    }

    /// Per-tile terrain weight for ground BANK types — OTB `ITEM_ATTR_SPEED` (`src/items.cpp`).
    ///
    /// 1098: walk step duration (`Creature::getStepDuration`). 772: same field after optional
    /// `objects.srv` overlay — 772 `Waypoints` (`cract.cc` pathfinding + `NotifyGo`).
    /// NOT `items.xml` `"speed"` (equipment bonus = `abilities.speed`).
    #[inline]
    pub fn ground_speed_for_item(&self, server_id: u16) -> u32 {
        let raw = self.items.get(&server_id).map(|t| t.speed).unwrap_or(0);
        if raw == 0 { 150 } else { raw as u32 }
    }

    /// 772 `WAYPOINTS` for `TShortway::FillMap` — raw OTB speed; `0` is invalid (`cract.cc:95-98`).
    #[inline]
    pub fn waypoints_raw_for_item(&self, server_id: u16) -> Option<u16> {
        self.items.get(&server_id).map(|t| t.waypoints_raw())
    }

    #[inline]
    pub fn is_terrain_bank(&self, server_id: u16) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(|t| t.is_terrain_bank())
    }

    #[inline]
    pub fn is_unpassable(&self, server_id: u16) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(|t| t.is_unpassable())
    }

    /// 772 field Unpass including Bank+wp0 after cliff clear-solid (lesson 171 / 255).
    #[inline]
    pub fn is_unpassable_for_field(&self, server_id: u16) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(|t| t.is_unpassable_for_field())
    }

    #[inline]
    pub fn is_immovable(&self, server_id: u16) -> bool {
        self.items.get(&server_id).is_some_and(|t| t.is_immovable())
    }

    #[inline]
    pub fn is_avoid_hazard(&self, server_id: u16) -> bool {
        self.items
            .get(&server_id)
            .is_some_and(|t| t.is_avoid_hazard())
    }

    /// 772 `CoordinateFlag(AVOID)` — magic fields **and** furniture/terrain
    /// (`objects.srv` `Avoid` flag). Furniture (`AvoidDamageTypes=0`) maps to OTB
    /// `blockPathFind`; magic fields map to `ITEM_TYPE_MAGICFIELD`. Used by NPC/monster
    /// `MovePossible` (`crnonpl.cc:1672-1679`, `:2141-2293`) and the push AVOID gate
    /// (`operate.cc:525`).
    #[inline]
    pub fn is_avoid(&self, server_id: u16) -> bool {
        self.items.get(&server_id).is_some_and(|t| t.is_avoid())
    }

    /// 772 `ObjType.getAttribute(AVOIDDAMAGETYPES)` — the damage type a magic field inflicts
    /// (`crnonpl.cc:2263`). Resolved from the items.xml `<attribute key="field" value="…"/>`
    /// (fire/poison/energy). Returns `None` for non-fields or unknown field kinds.
    ///
    /// C++ `DamageType` values: `DAMAGE_POISON=0x2`, `DAMAGE_FIRE=0x4`, `DAMAGE_ENERGY=0x8`
    /// (`enums.hh:147`).
    #[inline]
    pub fn avoid_damage_type(&self, server_id: u16) -> Option<FieldDamageType> {
        let t = self.items.get(&server_id)?;
        if !t.is_avoid_hazard() {
            return None;
        }
        match t.xml_attributes.get("field").map(String::as_str) {
            Some("fire") => Some(FieldDamageType::Fire),
            Some("poison") | Some("earth") => Some(FieldDamageType::Poison),
            Some("energy") => Some(FieldDamageType::Energy),
            _ => None,
        }
    }

    /// Resolve `name="..."` loot references; errors if unknown or ambiguous (see `monsters.cpp` `loadLootItem`).
    pub fn item_id_by_exact_name(&self, name: &str, file: &str) -> Result<u16> {
        let lower = name.to_ascii_lowercase();
        let mut matches: Vec<u16> = self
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
            1 => Ok(matches[0]),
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
            items,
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
                Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.name().as_ref() == b"item" => {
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
                            entry.name = name.clone();
                        }
                    }
                    if let Some(a) = article {
                        for id in &current_ids {
                            let entry = items.entry(*id).or_insert_with(|| ItemType {
                                id: *id,
                                server_id: *id,
                                ..ItemType::default()
                            });
                            entry.article = a.clone();
                        }
                    }
                    if let Some(p) = plural {
                        for id in &current_ids {
                            let entry = items.entry(*id).or_insert_with(|| ItemType {
                                id: *id,
                                server_id: *id,
                                ..ItemType::default()
                            });
                            entry.plural_name = p.clone();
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
    let links: Vec<(u16, u16, u16)> = items
        .iter()
        .map(|(&id, it)| (id, it.transform_to_on_use[0], it.transform_to_on_use[1]))
        .collect();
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
    let mut guard = match warned.lock() {
        Ok(g) => g,
        Err(_) => {
            warn!(
                target: "tfs_rust_content::items",
                item_id,
                key,
                "unknown items.xml key (warning cache poisoned); key stored in xml_attributes"
            );
            return;
        }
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
mod tests {
    use super::*;
    use crate::item_abilities::{CONDITION_DRUNK, STAT_MAGICPOINTS, combat_absorb_index};
    use std::collections::HashMap;
    use std::fs;
    use tfs_rust_common::enums::{CombatType, Skill};

    #[test]
    fn runespellname_and_rune_register_patch_itemtype() {
        let mut item = ItemType {
            id: 2268,
            name: "spell rune".into(),
            type_tag: ITEM_TYPE_RUNE,
            ..Default::default()
        };
        apply_xml_attribute(&mut item, "runespellname", "adori vita vis", 2268);
        assert_eq!(item.rune_spell_name, "adori vita vis");

        let mut db = ItemDatabase {
            items: std::collections::HashMap::from([(2268, item)]),
            client_to_server: std::collections::HashMap::new(),
        };
        let rune = crate::spells::RuneSpellDef {
            rune_id: 2268,
            magic_level: 15,
            charges: 1,
            ..Default::default()
        };
        db.apply_rune_spell_registration(&rune);
        let it = db.items.get(&2268).unwrap();
        assert_eq!(it.rune_mag_level, 15);
        assert_eq!(it.charges, 1);
        assert_eq!(it.name, "spell rune"); // empty rune name keeps XML name
        assert!(it.is_rune());
    }

    #[test]
    fn applies_runtime_critical_xml_overrides() {
        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "moveable", "0", 100);
        apply_xml_attribute(&mut item, "blockprojectile", "1", 100);
        apply_xml_attribute(&mut item, "allowpickupable", "true", 100);
        apply_xml_attribute(&mut item, "storeitem", "1", 100);
        apply_xml_attribute(&mut item, "walkstack", "0", 100);
        apply_xml_attribute(&mut item, "containersize", "12", 100);

        assert_eq!(item.moveable_override, Some(false));
        assert_eq!(item.block_projectile_override, Some(true));
        assert!(item.allow_pickupable);
        assert!(item.store_item);
        assert!(!item.walk_stack);
        assert_eq!(item.max_items, 12);
    }

    #[test]
    fn itemtype_defaults_match_cpp_shoot_range_and_max_hit_chance() {
        let it = ItemType::default();
        assert_eq!(it.shoot_range, 1);
        assert_eq!(it.max_hit_chance, -1);
        assert_eq!(it.hit_chance, 0);
        assert_eq!(it.floor_change, 0);
        assert_eq!(it.charges, 0);
    }

    #[test]
    fn showcharges_showattributes_level_vocation_xml_to_itemtype() {
        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "showcharges", "1", 1);
        apply_xml_attribute(&mut item, "showattributes", "true", 1);
        apply_xml_attribute(&mut item, "levelrequired", "120", 1);
        apply_xml_attribute(&mut item, "magiclevelrequired", "15", 1);
        apply_xml_attribute(&mut item, "vocation", "Sorcerer", 1);
        apply_xml_attribute(&mut item, "vocation", "Druid", 1);

        assert!(item.show_charges);
        assert!(item.show_attributes);
        assert_eq!(item.min_req_level, 120);
        assert_eq!(item.min_req_magic_level, 15);
        assert_eq!(
            item.voc_equip_names,
            vec!["sorcerer".to_string(), "druid".to_string()]
        );
    }

    /// C++ `ITEM_PARSE_DURATION` / `DECAYTO` / `STOPDURATION` / `SHOWDURATION` — firefield-like attrs.
    #[test]
    fn decay_duration_decayto_stop_show_xml_to_itemtype() {
        let mut item = ItemType {
            id: 1487,
            ..ItemType::default()
        };
        apply_xml_attribute(&mut item, "duration", "200", 1487);
        apply_xml_attribute(&mut item, "decayto", "1488", 1487);
        apply_xml_attribute(&mut item, "showduration", "1", 1487);

        assert_eq!(item.decay_time, 200);
        assert_eq!(item.decay_to, 1488);
        assert!(item.show_duration);
        assert!(!item.stop_time);
        assert_eq!(
            item.xml_attributes.get("duration"),
            Some(&"200".to_string())
        );

        let mut lamp = ItemType {
            id: 2041,
            ..ItemType::default()
        };
        apply_xml_attribute(&mut lamp, "stopduration", "true", 2041);
        assert!(lamp.stop_time);
        assert_eq!(lamp.decay_to, -1);
    }

    #[test]
    fn itemtype_decay_defaults_match_cpp() {
        let it = ItemType::default();
        assert_eq!(it.decay_time, 0);
        assert_eq!(it.decay_to, -1);
        assert!(!it.stop_time);
        assert!(!it.show_duration);
        assert_eq!(it.destroy_to, 0);
        assert_eq!(it.fluid_source, 0);
    }

    /// E3: XML `destroyto` / `fluidsource` land on typed fields.
    /// Domain: `ITEM_PARSE_DESTROYTO` / `ITEM_PARSE_FLUIDSOURCE` (`src/items.cpp`).
    /// Outcomes: 772 sequential `FLUID_*` (`const.h:94-106`), not TFS colour-mapped ids.
    #[test]
    fn destroyto_and_fluidsource_xml_to_itemtype() {
        let mut statue = ItemType {
            id: 1442,
            ..ItemType::default()
        };
        apply_xml_attribute(&mut statue, "destroyto", "2256", 1442);
        assert_eq!(statue.destroy_to, 2256);

        let mut mud = ItemType {
            id: 355,
            ..ItemType::default()
        };
        apply_xml_attribute(&mut mud, "fluidsource", "mud", 355);
        assert_eq!(mud.fluid_source, 4); // FLUID_MUD

        let mut water = ItemType::default();
        apply_xml_attribute(&mut water, "fluidsource", "water", 1771);
        assert_eq!(water.fluid_source, 1); // FLUID_WATER

        let mut lemonade = ItemType::default();
        apply_xml_attribute(&mut lemonade, "fluidsource", "lemonade", 1772);
        assert_eq!(lemonade.fluid_source, 12); // FLUID_LEMONADE

        let mut wine = ItemType::default();
        apply_xml_attribute(&mut wine, "fluidsource", "wine", 1773);
        assert_eq!(wine.fluid_source, 2); // FLUID_WINE

        let mut beer = ItemType::default();
        apply_xml_attribute(&mut beer, "fluidsource", "beer", 1776);
        assert_eq!(beer.fluid_source, 3); // FLUID_BEER

        let mut blood = ItemType::default();
        apply_xml_attribute(&mut blood, "fluidsource", "blood", 1);
        assert_eq!(blood.fluid_source, 5); // FLUID_BLOOD

        let mut slime = ItemType::default();
        apply_xml_attribute(&mut slime, "fluidsource", "slime", 1);
        assert_eq!(slime.fluid_source, 6); // FLUID_SLIME

        let mut unknown = ItemType::default();
        apply_xml_attribute(&mut unknown, "fluidsource", "coconut", 1);
        assert_eq!(unknown.fluid_source, 0);
    }

    #[test]
    fn readable_writeable_follow_items_cpp() {
        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "readable", "true", 1);
        assert_eq!(item.can_read_text_override, Some(true));

        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "readable", "false", 1);
        assert_eq!(item.can_read_text_override, Some(false));

        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "writeable", "true", 1);
        assert!(item.can_write_text);
        assert_eq!(item.can_read_text_override, Some(true));

        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "writeable", "false", 1);
        assert!(!item.can_write_text);
        assert_eq!(item.can_read_text_override, Some(false));
    }

    #[test]
    fn forceuse_effect_writeonce_and_bed_xml_to_itemtype() {
        let mut ladder = ItemType::default();
        apply_xml_attribute(&mut ladder, "forceuse", "true", 1386);
        assert_eq!(ladder.force_use_override, Some(true));
        assert!(ladder.force_use());

        let mut portal = ItemType::default();
        apply_xml_attribute(&mut portal, "effect", "teleport", 1387);
        assert_eq!(portal.magic_effect, 11);

        let mut paper = ItemType::default();
        apply_xml_attribute(&mut paper, "writeonceitemid", "1954", 1947);
        assert_eq!(paper.write_once_item_id, 1954);

        let mut bed = ItemType {
            id: 1754,
            ..ItemType::default()
        };
        apply_xml_attribute(&mut bed, "type", "bed", 1754);
        apply_xml_attribute(&mut bed, "malesleeper", "1762", 1754);
        apply_xml_attribute(&mut bed, "partnerdirection", "south", 1754);
        assert!(bed.is_bed());
        assert_eq!(bed.bed_partner_dir, 2);
        assert_eq!(bed.transform_to_on_use[1], 1762);
        assert_eq!(bed.transform_to_on_use[0], 1762);

        let mut items = HashMap::new();
        items.insert(1754, bed);
        items.insert(
            1762,
            ItemType {
                id: 1762,
                server_id: 1762,
                ..ItemType::default()
            },
        );
        link_bed_transforms(&mut items);
        assert_eq!(items.get(&1762).map(|t| t.transform_to_free), Some(1754));
    }

    /// Pack XML actually reaches typed fields (not only `xml_attributes`).
    #[test]
    fn pack_xml_wires_forceuse_effect_writeonce_and_beds() {
        use std::path::Path;

        let ron = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/items/772/items.ron");
        let db = ItemDatabase::load_ron(&ron).expect("772 items.ron");

        let ladder = db.items.get(&1948).expect("1948");
        assert!(ladder.force_use());

        let portal = db.items.get(&1949).expect("1949");
        assert!(portal.is_teleport());
        assert_eq!(portal.magic_effect, 11);

        let paper = db.items.get(&2813).expect("2813");
        assert_eq!(paper.write_once_item_id, 2820);

        let parchment = db.items.get(&2814).expect("2814");
        assert_eq!(parchment.name, "parchment");
        assert!(parchment.can_write_text);

        let bed = db.items.get(&2487).expect("2487");
        assert!(bed.is_bed());
        assert_eq!(bed.bed_partner_dir, 2);
        assert_eq!(bed.transform_to_on_use[1], 2495);
        assert_eq!(db.items.get(&2495).map(|t| t.transform_to_free), Some(2487));
    }

    /// Pack absorb percents match 772 `objects.srv` `ProtectionDamageTypes` / `DamageReduction`
    /// (`crmain.cc` `DamageReduction`). Mask 287 = physical+poison+fire+energy+0x10+lifedrain;
    /// unnamed bit 0x10 is omitted. SSA/protection mask 17 keeps physical only.
    #[test]
    /// 772 `objects.srv` `ProtectionDamageTypes` + `DamageReduction` (`crmain.cc` absorb).
    /// Mask 287 = physical/poison/fire/energy/lifedrain (+ unused 0x10). TFS-only armor absorbs must stay 0.
    fn pack_xml_772_objects_srv_jewelry_absorbs() {
        use std::path::Path;

        let ron = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/items/772/items.ron");
        let db = ItemDatabase::load_ron(&ron).expect("772 items.ron");

        let absorb = |id: u16, ct: CombatType| -> i16 {
            db.items.get(&id).expect("item").abilities.absorb_percent[combat_absorb_index(ct)]
        };

        assert_eq!(absorb(3045, CombatType::Energy), 10);
        assert_eq!(absorb(3054, CombatType::Earth), 10);
        assert_eq!(absorb(3056, CombatType::ManaDrain), 15);
        assert_eq!(absorb(3081, CombatType::Physical), 80);
        assert_eq!(absorb(3083, CombatType::LifeDrain), 20);
        assert_eq!(absorb(3084, CombatType::Physical), 6);
        assert_eq!(absorb(3085, CombatType::Fire), 8);

        for ct in [CombatType::Energy, CombatType::Fire, CombatType::Earth] {
            assert_eq!(absorb(3048, ct), 25);
            assert_eq!(absorb(3082, ct), 10);
        }
        assert_eq!(absorb(3048, CombatType::Physical), 25);
        assert_eq!(absorb(3048, CombatType::LifeDrain), 25);
        assert_eq!(absorb(3082, CombatType::Physical), 10);
        assert_eq!(absorb(3082, CombatType::LifeDrain), 10);

        for id in [3396_u16, 3397, 3398, 3575] {
            assert_eq!(absorb(id, CombatType::Physical), 0);
            assert_eq!(absorb(id, CombatType::Earth), 0);
        }
    }

    #[test]
    fn can_read_text_xml_overrides_otb_readable_flag() {
        const FLAG_READABLE: u32 = 1 << 14;
        let mut item = ItemType {
            flags: FLAG_READABLE,
            ..ItemType::default()
        };
        assert!(item.can_read_text());
        apply_xml_attribute(&mut item, "readable", "0", 1);
        assert!(!item.can_read_text());
    }

    #[test]
    fn blocking_and_allowdistread_overrides() {
        const FLAG_BLOCK_SOLID: u32 = 1 << 0;
        const FLAG_ALLOWDISTREAD: u32 = 1 << 20;
        let mut solid = ItemType {
            flags: 0,
            ..ItemType::default()
        };
        assert!(!solid.block_solid());
        apply_xml_attribute(&mut solid, "blocking", "1", 1);
        assert!(solid.block_solid());

        let mut not_solid = ItemType {
            flags: FLAG_BLOCK_SOLID,
            ..ItemType::default()
        };
        assert!(not_solid.block_solid());
        apply_xml_attribute(&mut not_solid, "blocking", "false", 1);
        assert!(!not_solid.block_solid());

        let mut dist = ItemType {
            flags: 0,
            ..ItemType::default()
        };
        assert!(!dist.allow_dist_read());
        apply_xml_attribute(&mut dist, "allowdistread", "yes", 1);
        assert!(dist.allow_dist_read());

        let mut no_dist = ItemType {
            flags: FLAG_ALLOWDISTREAD,
            ..ItemType::default()
        };
        assert!(no_dist.allow_dist_read());
        apply_xml_attribute(&mut no_dist, "allowdistread", "0", 1);
        assert!(!no_dist.allow_dist_read());
    }

    #[test]
    fn hitchance_and_maxhitchance_clamped() {
        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "hitchance", "200", 1);
        assert_eq!(item.hit_chance, 100);
        apply_xml_attribute(&mut item, "hitchance", "-999", 1);
        assert_eq!(item.hit_chance, -100);

        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "maxhitchance", "500", 1);
        assert_eq!(item.max_hit_chance, 100);
        apply_xml_attribute(&mut item, "maxhitchance", "-3", 1);
        assert_eq!(item.max_hit_chance, 0);
    }

    #[test]
    fn unknown_xml_key_triggers_warning_path_only_for_unlisted_keys() {
        assert!(is_known_xml_key("speed"));
        assert!(!is_known_xml_key("totally_unknown_key_xyz"));
    }

    /// C++: `Items::parseItemNode` `abilities` — `src/items.cpp` ~860–1158.
    #[test]
    fn item_abilities_typed_from_xml_attributes() {
        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "speed", "20", 1);
        assert_eq!(item.abilities.speed, 20);
        assert_eq!(item.speed, 0);

        apply_xml_attribute(&mut item, "skillsword", "5", 1);
        assert_eq!(item.abilities.skills[Skill::Sword as usize], 5);

        apply_xml_attribute(&mut item, "absorbpercentenergy", "3", 1);
        apply_xml_attribute(&mut item, "absorbpercentenergy", "2", 1);
        let e = combat_absorb_index(CombatType::Energy);
        assert_eq!(item.abilities.absorb_percent[e], 5);

        apply_xml_attribute(&mut item, "absorbpercentall", "1", 1);
        assert!(item.abilities.absorb_percent.iter().all(|&v| v >= 1));

        apply_xml_attribute(&mut item, "healthgain", "7", 1);
        assert!(item.abilities.regeneration);
        assert_eq!(item.abilities.health_gain, 7);

        apply_xml_attribute(&mut item, "elementfire", "12", 1);
        assert_eq!(item.abilities.element_damage, 12);
        assert_eq!(item.abilities.element_type, Some(CombatType::Fire));

        apply_xml_attribute(&mut item, "suppressdrunk", "1", 1);
        assert!(item.abilities.condition_suppressions & CONDITION_DRUNK != 0);

        apply_xml_attribute(&mut item, "magicpoints", "2", 1);
        assert_eq!(item.abilities.stats[STAT_MAGICPOINTS], 2);
        apply_xml_attribute(&mut item, "magiclevelpoints", "3", 1);
        assert_eq!(item.abilities.stats[STAT_MAGICPOINTS], 3);
    }

    /// Corpus `DAMAGE_ENERGY/FIRE/POISON` — not TFS ice/holy/death (`items.cpp` ITEM_PARSE_ABSORBPERCENTMAGIC).
    #[test]
    fn absorbpercentmagic_is_energy_fire_earth_not_ice_holy_death() {
        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "absorbpercentmagic", "20", 1);
        let ab = &item.abilities;
        assert_eq!(
            ab.absorb_percent[combat_absorb_index(CombatType::Energy)],
            20
        );
        assert_eq!(ab.absorb_percent[combat_absorb_index(CombatType::Fire)], 20);
        assert_eq!(
            ab.absorb_percent[combat_absorb_index(CombatType::Earth)],
            20
        );
        assert_eq!(
            ab.absorb_percent[combat_absorb_index(CombatType::Physical)],
            0
        );
        assert_eq!(ab.absorb_percent[combat_absorb_index(CombatType::Ice)], 0);
        assert_eq!(ab.absorb_percent[combat_absorb_index(CombatType::Holy)], 0);
        assert_eq!(ab.absorb_percent[combat_absorb_index(CombatType::Death)], 0);
    }

    #[test]
    fn absorbpercentelements_omits_ice() {
        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "absorbpercentelements", "5", 1);
        let ab = &item.abilities;
        assert_eq!(
            ab.absorb_percent[combat_absorb_index(CombatType::Energy)],
            5
        );
        assert_eq!(ab.absorb_percent[combat_absorb_index(CombatType::Ice)], 0);
    }

    #[test]
    fn absorbpercentice_explicit_xml_still_sets_slot() {
        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "absorbpercentice", "10", 1);
        assert_eq!(
            item.abilities.absorb_percent[combat_absorb_index(CombatType::Ice)],
            10
        );
    }

    /// C++ duplicate keys: `absorbpercentearth` / `fieldabsorbpercentearth` → same as poison/earth index (`src/items.cpp`).
    #[test]
    fn absorb_earth_keys_alias_earth_combat_type_like_cpp() {
        let i = combat_absorb_index(CombatType::Earth);
        let mut a = ItemType::default();
        apply_xml_attribute(&mut a, "absorbpercentpoison", "4", 1);
        let mut b = ItemType::default();
        apply_xml_attribute(&mut b, "absorbpercentearth", "4", 1);
        assert_eq!(a.abilities.absorb_percent[i], b.abilities.absorb_percent[i]);

        let mut c = ItemType::default();
        apply_xml_attribute(&mut c, "fieldabsorbpercentpoison", "2", 1);
        let mut d = ItemType::default();
        apply_xml_attribute(&mut d, "fieldabsorbpercentearth", "2", 1);
        assert_eq!(
            c.abilities.field_absorb_percent[i],
            d.abilities.field_absorb_percent[i]
        );
    }

    #[test]
    fn slottype_single_token_sets_slot_like_cpp() {
        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "slottype", "head", 1);
        assert_ne!(item.slot_position & super::SLOTP_HEAD, 0);
    }

    #[test]
    fn slottype_pipe_not_split_unknown_like_cpp() {
        let mut item = ItemType::default();
        let before = item.slot_position;
        apply_xml_attribute(&mut item, "slottype", "head|body", 1);
        assert_eq!(item.slot_position, before);
    }

    #[test]
    fn floorchange_or_bitmask_like_cpp() {
        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "floorchange", "down", 1);
        apply_xml_attribute(&mut item, "floorchange", "north", 1);
        assert_eq!(item.floor_change, (1 << 0) | (1 << 1));
    }

    #[test]
    fn type_teleport_sets_item_type_tag() {
        let mut item = ItemType::default();
        apply_xml_attribute(&mut item, "type", "teleport", 1387);
        assert_eq!(item.type_tag, ITEM_TYPE_TELEPORT);
    }

    #[test]
    fn charges_typed_field_and_charges_default() {
        let mut items = HashMap::new();
        items.insert(
            10,
            ItemType {
                id: 10,
                server_id: 10,
                ..ItemType::default()
            },
        );
        apply_xml_attribute(items.get_mut(&10).unwrap(), "charges", "5", 10);
        let db = ItemDatabase {
            items,
            client_to_server: HashMap::new(),
        };
        assert_eq!(db.items.get(&10).unwrap().charges, 5);
        assert_eq!(db.charges_default(10), 5);
    }

    #[test]
    fn merge_xml_skips_duplicate_id_attributes_keeps_first_block() {
        let mut items = HashMap::new();
        let xml = r#"<items>
  <item fromid="100" toid="102" name="first range">
    <attribute key="weight" value="100" />
  </item>
  <item id="101" name="duplicate override">
    <attribute key="weight" value="999" />
  </item>
</items>"#;
        let path = std::env::temp_dir().join(format!(
            "items-xml-dup-range-{}-{}.xml",
            std::process::id(),
            101u16
        ));
        fs::write(&path, xml).expect("write temp xml");

        ItemDatabase::merge_xml(&mut items, &path).expect("merge xml");
        let _ = fs::remove_file(&path);

        let it = items.get(&101).expect("item 101");
        assert_eq!(it.name, "first range");
        assert_eq!(it.weight, 100);
    }

    #[test]
    fn container_truth_uses_group() {
        let mut items = HashMap::new();
        items.insert(
            100,
            ItemType {
                id: 100,
                server_id: 100,
                group: ItemType::GROUP_CONTAINER,
                ..ItemType::default()
            },
        );
        items.insert(
            101,
            ItemType {
                id: 101,
                server_id: 101,
                ..ItemType::default()
            },
        );

        let db = ItemDatabase {
            items,
            client_to_server: HashMap::new(),
        };
        assert!(db.is_container(100));
        assert!(!db.is_container(101));
    }

    #[test]
    fn nested_attribute_is_stored_with_parent_prefix() {
        let mut item = ItemType::default();
        apply_nested_xml_attribute(&mut item, "field", "ticks", "2000");
        assert_eq!(
            item.xml_attributes.get("field.ticks"),
            Some(&"2000".to_string())
        );
    }

    #[test]
    fn merge_xml_parses_non_empty_nested_attribute_block() {
        let mut items = HashMap::new();
        items.insert(
            200,
            ItemType {
                id: 200,
                server_id: 200,
                ..ItemType::default()
            },
        );

        let xml = r#"<items>
  <item id="200" name="test field">
    <attribute key="moveable" value="0" />
    <attribute key="field" value="fire">
      <attribute key="ticks" value="4000" />
      <attribute key="count" value="3" />
    </attribute>
  </item>
</items>"#;
        let path = std::env::temp_dir().join(format!(
            "items-xml-nested-{}-{}.xml",
            std::process::id(),
            200u16
        ));
        fs::write(&path, xml).expect("write temp xml");

        ItemDatabase::merge_xml(&mut items, &path).expect("merge xml");
        let _ = fs::remove_file(&path);

        let it = items.get(&200).expect("item exists");
        assert_eq!(it.moveable_override, Some(false));
        assert_eq!(it.xml_attributes.get("field"), Some(&"fire".to_string()));
        assert_eq!(
            it.xml_attributes.get("field.ticks"),
            Some(&"4000".to_string())
        );
        assert_eq!(it.xml_attributes.get("field.count"), Some(&"3".to_string()));
        assert!(it.is_magic_field());
    }

    #[test]
    fn merge_xml_applies_attributes_even_if_otb_name_exists() {
        let mut items = HashMap::new();
        items.insert(
            300,
            ItemType {
                id: 300,
                server_id: 300,
                name: "from otb".to_string(),
                ..ItemType::default()
            },
        );

        let xml = r#"<items>
  <item id="300" name="xml name">
    <attribute key="description" value="xml description" />
    <attribute key="weight" value="123" />
  </item>
</items>"#;
        let path = std::env::temp_dir().join(format!(
            "items-xml-otb-name-{}-{}.xml",
            std::process::id(),
            300u16
        ));
        fs::write(&path, xml).expect("write temp xml");

        ItemDatabase::merge_xml(&mut items, &path).expect("merge xml");
        let _ = fs::remove_file(&path);

        let it = items.get(&300).expect("item exists");
        assert_eq!(it.name, "xml name");
        assert_eq!(it.description, "xml description");
        assert_eq!(it.weight, 123);
    }

    /// XML-9 / audit: overlapping `fromid`/`toid` ranges — first block wins for ids already defined.
    #[test]
    fn merge_xml_overlapping_ranges_first_wins_for_shared_ids() {
        let mut items = HashMap::new();
        let xml = r#"<items>
  <item fromid="100" toid="105" name="first">
    <attribute key="weight" value="100" />
  </item>
  <item fromid="102" toid="110" name="second">
    <attribute key="weight" value="999" />
  </item>
</items>"#;
        let path = std::env::temp_dir().join(format!(
            "items-xml-overlap-{}-{}.xml",
            std::process::id(),
            1u8
        ));
        fs::write(&path, xml).expect("write temp xml");

        ItemDatabase::merge_xml(&mut items, &path).expect("merge xml");
        let _ = fs::remove_file(&path);

        for id in 100..=101 {
            assert_eq!(items.get(&id).map(|i| i.weight), Some(100), "id {id}");
        }
        for id in 102..=105 {
            assert_eq!(
                items.get(&id).map(|i| i.weight),
                Some(100),
                "id {id} first range"
            );
        }
        for id in 106..=110 {
            assert_eq!(
                items.get(&id).map(|i| i.weight),
                Some(999),
                "id {id} second only"
            );
        }
    }

    /// OTB-2: `client_id == 0` must not appear in `clientToServer` reverse map.
    #[test]
    fn client_id_zero_omitted_from_client_to_server_map() {
        let mut items = HashMap::new();
        items.insert(
            1,
            ItemType {
                id: 1,
                server_id: 1,
                client_id: 0,
                ..ItemType::default()
            },
        );
        items.insert(
            2,
            ItemType {
                id: 2,
                server_id: 2,
                client_id: 4242,
                ..ItemType::default()
            },
        );
        let m = ItemDatabase::build_client_to_server_map(&items);
        assert!(!m.contains_key(&0));
        assert_eq!(m.get(&4242), Some(&2));
    }

    /// C++: `Items::buildInventoryList` — `src/items.cpp` (lines 511–530).
    #[test]
    fn inventory_client_ids_matches_cpp_predicate() {
        let i = ItemType {
            id: 1,
            server_id: 1,
            client_id: 5000,
            attack: 10,
            ..Default::default()
        };
        let j = ItemType {
            id: 2,
            server_id: 2,
            client_id: 6000,
            ..Default::default()
        };
        let k = ItemType {
            id: 3,
            server_id: 3,
            client_id: 7000,
            slot_position: super::SLOTP_HEAD,
            ..Default::default()
        };
        let mut items = HashMap::new();
        items.insert(1, i);
        items.insert(2, j);
        items.insert(3, k);
        let db = ItemDatabase {
            items,
            client_to_server: HashMap::new(),
        };
        let v = db.inventory_client_ids();
        assert_eq!(v, vec![5000, 7000]);
    }

    /// OTB `ITEM_ATTR_SPEED` is the 772 `WAYPOINTS` bank attribute used by `TShortway::FillMap`.
    /// Loaded from patched `items.otb` only — no `objects.srv` overlay.
    #[test]
    fn ground_tile_speeds_come_from_otb_without_objects_srv_overlay() {
        use std::path::Path;

        let ron = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/items/772/items.ron");
        let db = ItemDatabase::load_ron(&ron).expect("772 items.ron");

        // Canonical ids from `data/items/items.xml` (not name lookup — many grass variants).
        let grass_wp = db.ground_speed_for_item(102);
        let dirt_wp = db.ground_speed_for_item(103);
        let sand_wp = db.ground_speed_for_item(104);

        assert_eq!(grass_wp, 150, "grass (102) WAYPOINTS/speed");
        assert_eq!(dirt_wp, 110, "dirt (103) WAYPOINTS/speed");
        assert_eq!(sand_wp, 160, "sand (104) WAYPOINTS/speed");
        assert!(
            sand_wp > grass_wp && grass_wp > dirt_wp,
            "relative ordering: dirt fastest, grass mid, sand slow (grass={grass_wp}, dirt={dirt_wp}, sand={sand_wp})"
        );
    }

    /// E3: known `items.xml` rows for `destroyto` / `fluidsource`.
    #[test]
    fn destroyto_and_fluidsource_match_items_xml_rows() {
        use std::path::Path;

        let ron = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/items/772/items.ron");
        let db = ItemDatabase::load_ron(&ron).expect("772 items.ron");

        let statue = db.items.get(&2025).expect("statue 2025");
        assert_eq!(statue.destroy_to, 3141);

        let mud = db.items.get(&355).expect("muddy floor 355");
        assert_eq!(mud.fluid_source, 4); // FLUID_MUD

        let water_cask = db.items.get(&2520).expect("water cask 2520");
        assert_eq!(water_cask.fluid_source, 1); // FLUID_WATER

        let lemonade_cask = db.items.get(&2521).expect("lemonade cask 2521");
        assert_eq!(lemonade_cask.fluid_source, 12); // FLUID_LEMONADE

        let wine_cask = db.items.get(&2522).expect("wine cask 2522");
        assert_eq!(wine_cask.fluid_source, 2); // FLUID_WINE

        let beer_cask = db.items.get(&2525).expect("beer cask 1776");
        assert_eq!(beer_cask.fluid_source, 3); // FLUID_BEER

        let grass = db.items.get(&102).expect("grass 102");
        assert_eq!(grass.destroy_to, 0);
        assert_eq!(grass.fluid_source, 0);
    }

    /// R1: known `items.xml` rows for `onUseQuest` found-text + capacity.
    /// Domain: `ItemType::name` / `article` / `getPluralName` / `weight` / `isContainer`.
    #[test]
    fn r1_name_article_plural_weight_container_match_items_xml_rows() {
        use std::path::Path;

        let ron = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/items/772/items.ron");
        let db = ItemDatabase::load_ron(&ron).expect("772 items.ron");

        let gold = db.items.get(&3031).expect("gold coin 3031");
        assert_eq!(gold.name, "gold coin");
        assert_eq!(gold.article, "a");
        assert_eq!(gold.get_plural_name(), "gold coins");
        assert_eq!(gold.weight, 10);
        assert!(!gold.is_container());

        let bag = db.items.get(&2853).expect("bag 2853");
        assert_eq!(bag.name, "bag");
        assert_eq!(bag.article, "a");
        assert_eq!(bag.get_plural_name(), "bags");
        assert_eq!(bag.weight, 800);
        assert!(bag.is_container());

        let grass = db.items.get(&102).expect("grass 102");
        assert_eq!(grass.name, "grass");
        assert!(grass.article.is_empty());
        assert_eq!(grass.get_plural_name(), "grass");
        assert!(!grass.is_container());
    }
}
