//! Client-id item catalog: the 7.72 base `data/items/items.ron` plus what each later version
//! changed, `data/versions/<version>/item_changes.ron` (docs/860/DATA_OVERLAYS.md).
//!
//! One row per id. `id`, `server_id`, and `client_id` are the same u16.
//! C++ reference: `src/items.cpp` `Items::loadFromOtb` + `parseItemNode` (flag bits and XML keys).
//! Pack surface: the typed fields of `data/items/items.ron`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use tfs_rust_common::error::{Result, TfsRustError};
use tfs_rust_common::{DataPaths, MechanicsVersion};

use crate::items::{ItemDatabase, apply_xml_attribute, link_bed_transforms};
use crate::otb::ItemType;

#[derive(Debug, Deserialize)]
struct ItemCatalog {
    items: Vec<RonItem>,
}

/// `data/versions/<version>/item_changes.ron`: what a version changed in the catalog below.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemChanges {
    changed: Vec<ItemChange>,
    added: Vec<RonItem>,
}

/// Declares the catalog row (`Item`), the per-version change of one row (`Change`) and the
/// names a change can `unset`, from one list of optional fields, so a new field works in all
/// three.
macro_rules! item_rows {
    ($($(#[$meta:meta])* $field:ident: $ty:ty,)*) => {
        #[derive(Debug, Deserialize)]
        #[serde(rename = "Item", deny_unknown_fields)]
        struct RonItem {
            id: u16,
            name: String,
            #[serde(default)]
            article: String,
            #[serde(default)]
            plural: String,
            #[serde(default)]
            description: String,
            #[serde(default)]
            editor_suffix: String,
            #[serde(default)]
            rune_spell_name: String,
            #[serde(default)]
            flags: Vec<RonFlag>,
            $($(#[$meta])* #[serde(default)] $field: Option<$ty>,)*
        }

        /// The fields of row `id` that differ from the layer below.
        #[derive(Debug, Deserialize)]
        #[serde(rename = "Change", deny_unknown_fields)]
        struct ItemChange {
            id: u16,
            #[serde(default)]
            name: Option<String>,
            #[serde(default)]
            article: Option<String>,
            #[serde(default)]
            plural: Option<String>,
            #[serde(default)]
            description: Option<String>,
            #[serde(default)]
            editor_suffix: Option<String>,
            #[serde(default)]
            rune_spell_name: Option<String>,
            #[serde(default)]
            add_flags: Vec<RonFlag>,
            #[serde(default)]
            remove_flags: Vec<RonFlag>,
            #[serde(default)]
            unset: Vec<UnsetField>,
            $($(#[$meta])* #[serde(default)] $field: Option<$ty>,)*
        }

        /// A field a version does not have (`unset: [vocations]`).
        #[derive(Debug, Deserialize)]
        #[allow(non_camel_case_types)] // the names are the field names of the file
        enum UnsetField {
            article,
            plural,
            description,
            editor_suffix,
            rune_spell_name,
            $($(#[$meta])* $field,)*
        }

        impl ItemChange {
            fn apply(self, row: &mut RonItem) {
                for unset in &self.unset {
                    match unset {
                        UnsetField::article => row.article.clear(),
                        UnsetField::plural => row.plural.clear(),
                        UnsetField::description => row.description.clear(),
                        UnsetField::editor_suffix => row.editor_suffix.clear(),
                        UnsetField::rune_spell_name => row.rune_spell_name.clear(),
                        $(UnsetField::$field => row.$field = None,)*
                    }
                }
                row.flags.retain(|f| !self.remove_flags.contains(f));
                for flag in self.add_flags {
                    if !row.flags.contains(&flag) {
                        row.flags.push(flag);
                    }
                }
                let texts = [
                    (&mut row.name, self.name),
                    (&mut row.article, self.article),
                    (&mut row.plural, self.plural),
                    (&mut row.description, self.description),
                    (&mut row.editor_suffix, self.editor_suffix),
                    (&mut row.rune_spell_name, self.rune_spell_name),
                ];
                for (text, new) in texts {
                    if let Some(new) = new {
                        *text = new;
                    }
                }
                $(if self.$field.is_some() {
                    row.$field = self.$field;
                })*
            }
        }
    };
}

item_rows! {
    group: ItemGroup,
    speed: u16,
    bonus_speed: i32,
    light_level: u16,
    light_color: u16,
    always_on_top_order: u8,
    weight: u32,
    container_size: u16,
    decay_to: i32,
    duration: u32,
    corpse_type: CorpseType,
    floor_change: FloorChange,
    /// 7.72 `Disguise` + `DisguiseTarget` (`objects.srv`): the client is sent this type.
    disguise: u16,
    destroy_to: u16,
    fluid_source: FluidSource,
    field: RonField,
    effect: MagicEffectName,
    #[serde(rename = "type")]
    type_name: RonType,
    weapon_type: WeaponType,
    ammo_type: AmmoType,
    shoot_type: ShootTypeName,
    slot_type: SlotType,
    attack: i32,
    defense: i32,
    armor: i32,
    charges: u32,
    range: i32,
    rotate_to: u16,
    write_once_item_id: u16,
    male_sleeper: u16,
    partner_direction: DirectionName,
    level_door: u32,
    poison_damage_cycles: u32,
    transform_equip_to: u16,
    transform_deequip_to: u16,
    max_text_len: u16,
    skill_axe: i32,
    skill_club: i32,
    skill_fist: i32,
    skill_sword: i32,
    skill_dist: i32,
    skill_shield: i32,
    magic_points: i32,
    hit_chance: i32,
    level_required: u32,
    absorb_percent_energy: i32,
    absorb_percent_fire: i32,
    absorb_percent_life_drain: i32,
    absorb_percent_magic: i32,
    absorb_percent_mana_drain: i32,
    absorb_percent_physical: i32,
    absorb_percent_poison: i32,
    absorb_percent_drown: i32,
    /// 8.1 elements (`absorbPercentEarth` / `Ice` / `Holy` / `Death`).
    absorb_percent_earth: i32,
    absorb_percent_ice: i32,
    absorb_percent_holy: i32,
    absorb_percent_death: i32,
    /// 8.1 elemental weapon damage (`elementFire` etc.).
    element: RonElement,
    extra_defense: i32,
    max_hit_chance: i32,
    show_count: bool,
    female_sleeper: u16,
    walk_stack: bool,
    suppress_drown: bool,
    field_absorb_percent_fire: i32,
    health_gain: u32,
    health_ticks: u32,
    mana_gain: u32,
    mana_ticks: u32,
    allow_dist_read: bool,
    allow_pickupable: bool,
    block_path_find: bool,
    block_projectile: bool,
    force_serialize: bool,
    force_use: bool,
    invisible: bool,
    mana_shield: bool,
    readable: bool,
    replace_magic_fields: bool,
    replaceable: bool,
    show_attributes: bool,
    show_charges: bool,
    show_duration: bool,
    special_field_block_path: bool,
    stop_duration: bool,
    suppress_drunk: bool,
    unlay: bool,
    writeable: bool,
    write_once: bool,
    /// 7.72 `Professions` with `RestrictProfession`, as vocation names (base and promoted).
    vocations: Vec<String>,
    chest: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename = "Element")]
struct RonElement {
    kind: ElementKind,
    damage: u16,
}

#[derive(Debug, Deserialize)]
enum ElementKind {
    Death,
    Earth,
    Energy,
    Fire,
    Holy,
    Ice,
}

#[derive(Debug, Deserialize)]
#[serde(rename = "Field")]
struct RonField {
    kind: FieldKind,
    #[serde(default)]
    init_damage: i32,
    #[serde(default)]
    cycles: i32,
    #[serde(default)]
    skip_peaceful: bool,
}

#[derive(Debug, Deserialize)]
enum ItemGroup {
    Container,
    Fluid,
    Ground,
    Splash,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
enum RonFlag {
    AlwaysOnTop,
    Animation,
    BlockPathFind,
    BlockProjectile,
    BlockSolid,
    Hangable,
    HasHeight,
    /// 7.72 `Light` (`objects.srv`): set even when the brightness is 0.
    Light,
    Horizontal,
    Moveable,
    Pickupable,
    Readable,
    Rotatable,
    Stackable,
    Useable,
    Vertical,
}

#[derive(Debug, Deserialize)]
enum CorpseType {
    Blood,
    Energy,
    Fire,
    Undead,
    Venom,
}

#[derive(Debug, Deserialize)]
enum FloorChange {
    Down,
    East,
    North,
    South,
    West,
    SouthAlt,
    EastAlt,
}

#[derive(Debug, Deserialize)]
enum FluidSource {
    Beer,
    Blood,
    Lemonade,
    Mud,
    Rum,
    Slime,
    Water,
    Wine,
}

#[derive(Debug, Deserialize)]
enum FieldKind {
    Energy,
    Fire,
    Poison,
}

#[derive(Debug, Deserialize)]
enum MagicEffectName {
    Bluebubble,
    Fire,
    Greenbubble,
    Poff,
    Teleport,
}

#[derive(Debug, Deserialize)]
enum RonType {
    Ammunition,
    Arrow,
    Axe,
    Backpack,
    Bed,
    Blood,
    Body,
    Bolt,
    Burstarrow,
    Club,
    Container,
    Depot,
    Distance,
    Door,
    Energy,
    Feet,
    Fire,
    Head,
    Key,
    Legs,
    Magicfield,
    Mailbox,
    Necklace,
    Poison,
    Poisonarrow,
    Powerbolt,
    Ring,
    Rune,
    Shield,
    Smallstone,
    Snowball,
    Spear,
    Sword,
    Teleport,
    Throwingknife,
    Throwingstar,
    Trashholder,
    Undead,
    Venom,
    Wand,
}

#[derive(Debug, Deserialize)]
enum WeaponType {
    Ammunition,
    Axe,
    Club,
    Distance,
    Shield,
    Sword,
    Wand,
}

#[derive(Debug, Deserialize)]
enum AmmoType {
    Arrow,
    Bolt,
}

#[derive(Debug, Deserialize)]
enum ShootTypeName {
    Arrow,
    Bolt,
    Burstarrow,
    Death,
    Energy,
    Fire,
    Poison,
    Poisonarrow,
    Enchantedspear,
    Etherealspear,
    Greenstar,
    Huntingspear,
    Infernalbolt,
    Onyxarrow,
    Piercingbolt,
    Powerbolt,
    Redstar,
    Royalspear,
    Smallstone,
    Sniperarrow,
    Snowball,
    Spear,
    Throwingknife,
    Throwingstar,
    Whirlwindaxe,
    Whirlwindclub,
    Whirlwindsword,
    // 8.1-8.60 missiles (the 8.60 client has 42).
    Ice,
    Earth,
    Holy,
    Suddendeath,
    Flasharrow,
    Flammingarrow,
    Shiverarrow,
    Energyball,
    Smallice,
    Smallholy,
    Smallearth,
    Eartharrow,
    Explosion,
    Cake,
    // 8.61-10.98 missiles (the 10.98 client has 54).
    Tarsalarrow,
    Vortexbolt,
    Prismaticbolt,
    Crystallinearrow,
    Drillbolt,
    Envenomedarrow,
    Gloothspear,
    Simplearrow,
}

#[derive(Debug, Deserialize)]
enum SlotKind {
    Backpack,
    Body,
    Feet,
    Head,
    Legs,
    Necklace,
    Ring,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum SlotType {
    Kind(SlotKind),
    Raw(String),
}

#[derive(Debug, Deserialize)]
enum DirectionName {
    East,
    North,
    South,
    West,
}

/// A version's changes to the item catalog, in its overlay folder.
const ITEM_CHANGES_FILE: &str = "item_changes.ron";

impl ItemDatabase {
    /// The 7.72 base catalog, `data/items/items.ron`.
    pub fn base_path(data_dir: &Path) -> PathBuf {
        data_dir.join("items").join("items.ron")
    }

    /// The catalog of `version`: the base plus the `item_changes.ron` of every overlay of
    /// the version ([`DataPaths::overlay_chain`]), least specific first.
    pub fn load_version(data_dir: &Path, version: impl Into<MechanicsVersion>) -> Result<Self> {
        Self::load_paths(&DataPaths::for_version(data_dir, version))
    }

    /// The catalog of `paths`: the base plus the `item_changes.ron` of every overlay.
    pub fn load_paths(paths: &DataPaths) -> Result<Self> {
        let base = Self::base_path(paths.root());
        let mut items = catalog_rows(&read(&base)?, &base)?;
        for overlay in paths.overlays() {
            let path = overlay.join(ITEM_CHANGES_FILE);
            if path.is_file() {
                apply_changes(&mut items, &read(&path)?, &path)?;
            }
        }
        Ok(Self::from_rows(items))
    }

    /// Load one whole catalog file. Refuses a duplicate `id`.
    pub fn load_ron(path: &Path) -> Result<Self> {
        Self::from_ron_str(&read(path)?, path)
    }

    pub fn from_ron_str(text: &str, path: &Path) -> Result<Self> {
        Ok(Self::from_rows(catalog_rows(text, path)?))
    }

    fn from_rows(rows: HashMap<u16, RonItem>) -> Self {
        let mut items: HashMap<u16, ItemType> = rows
            .into_iter()
            .map(|(id, row)| (id, row.into_item_type()))
            .collect();
        link_bed_transforms(&mut items);
        // Wire id → catalog id. An item that is sent as itself owns its id; otherwise the
        // lowest catalog id disguised as that wire id does (the 8.60 catalog sends 1000+
        // types under their 8.60 client ids). Ids nobody sends map to themselves.
        let mut client_to_server = HashMap::with_capacity(items.len());
        for id in items.keys() {
            client_to_server.insert(*id, *id);
        }
        let mut disguised: Vec<(u16, u16)> = items
            .values()
            .filter(|t| t.client_id != t.id)
            .map(|t| (t.client_id, t.id))
            .collect();
        disguised.sort_unstable();
        for (wire, id) in disguised.into_iter().rev() {
            let owned_by_self = items.get(&wire).is_some_and(|t| t.client_id == wire);
            if !owned_by_self {
                client_to_server.insert(wire, id);
            }
        }
        Self {
            items: crate::items::key_by_item_type_id(items),
            client_to_server,
        }
    }
}

fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| content_error(path, e.to_string()))
}

fn content_error(path: &Path, message: String) -> TfsRustError {
    TfsRustError::Content {
        file: path.to_string_lossy().into_owned(),
        message,
    }
}

fn parse<T: serde::de::DeserializeOwned>(text: &str, path: &Path) -> Result<T> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(text)
        .map_err(|e| content_error(path, e.to_string()))
}

fn catalog_rows(text: &str, path: &Path) -> Result<HashMap<u16, RonItem>> {
    let catalog: ItemCatalog = parse(text, path)?;
    let mut rows = HashMap::with_capacity(catalog.items.len());
    add_rows(&mut rows, catalog.items, path)?;
    Ok(rows)
}

fn add_rows(rows: &mut HashMap<u16, RonItem>, new: Vec<RonItem>, path: &Path) -> Result<()> {
    for row in new {
        let id = row.id;
        if rows.insert(id, row).is_some() {
            return Err(content_error(path, format!("duplicate item id {id}")));
        }
    }
    Ok(())
}

/// Put one version's changes on top of the rows below. Refuses a change to an id the
/// catalog does not have, two changes to one id, and an added id that is taken.
fn apply_changes(rows: &mut HashMap<u16, RonItem>, text: &str, path: &Path) -> Result<()> {
    let changes: ItemChanges = parse(text, path)?;
    let mut seen = HashSet::with_capacity(changes.changed.len());
    for change in changes.changed {
        let id = change.id;
        if !seen.insert(id) {
            return Err(content_error(
                path,
                format!("item id {id} is changed twice"),
            ));
        }
        let Some(row) = rows.get_mut(&id) else {
            return Err(content_error(
                path,
                format!("changes item id {id}, which the catalog below does not have"),
            ));
        };
        change.apply(row);
    }
    add_rows(rows, changes.added, path)
}

impl RonItem {
    fn into_item_type(self) -> ItemType {
        let mut item = ItemType {
            id: self.id,
            server_id: self.id,
            client_id: self.disguise.unwrap_or(self.id),
            name: self.name,
            article: self.article,
            plural_name: self.plural,
            description: self.description,
            speed: self.speed.unwrap_or(0),
            light_level: self.light_level.unwrap_or(0) as u8,
            light_color: self.light_color.unwrap_or(0) as u8,
            always_on_top_order: self.always_on_top_order.unwrap_or(0),
            distuse: false,
            ..ItemType::default()
        };
        if let Some(group) = self.group {
            item.group = match group {
                ItemGroup::Ground => ItemType::GROUP_GROUND,
                ItemGroup::Container => ItemType::GROUP_CONTAINER,
                ItemGroup::Splash => ItemType::GROUP_SPLASH,
                ItemGroup::Fluid => ItemType::GROUP_FLUID,
            };
        }
        for flag in &self.flags {
            let name = match flag {
                RonFlag::Light => {
                    item.light_flag = true;
                    continue;
                }
                RonFlag::AlwaysOnTop => "AlwaysOnTop",
                RonFlag::Animation => "Animation",
                RonFlag::BlockPathFind => "BlockPathFind",
                RonFlag::BlockProjectile => "BlockProjectile",
                RonFlag::BlockSolid => "BlockSolid",
                RonFlag::Hangable => "Hangable",
                RonFlag::HasHeight => "HasHeight",
                RonFlag::Horizontal => "Horizontal",
                RonFlag::Moveable => "Moveable",
                RonFlag::Pickupable => "Pickupable",
                RonFlag::Readable => "Readable",
                RonFlag::Rotatable => "Rotatable",
                RonFlag::Stackable => "Stackable",
                RonFlag::Useable => "Useable",
                RonFlag::Vertical => "Vertical",
            };
            if let Some(bit) = ItemType::flag_bit_from_name(name) {
                item.flags |= bit;
            }
        }
        if self.block_path_find == Some(true)
            && let Some(bit) = ItemType::flag_bit_from_name("BlockPathFind")
        {
            item.flags |= bit;
        }
        let id = item.id;
        let mut attrs: Vec<(&str, String)> = Vec::new();
        push_opt(&mut attrs, "weight", self.weight);
        push_opt(&mut attrs, "containersize", self.container_size);
        push_opt(&mut attrs, "decayto", self.decay_to);
        push_opt(&mut attrs, "duration", self.duration);
        push_opt(&mut attrs, "destroyto", self.destroy_to);
        push_opt(&mut attrs, "attack", self.attack);
        push_opt(&mut attrs, "defense", self.defense);
        push_opt(&mut attrs, "armor", self.armor);
        push_opt(&mut attrs, "charges", self.charges);
        push_opt(&mut attrs, "range", self.range);
        push_opt(&mut attrs, "rotateto", self.rotate_to);
        push_opt(&mut attrs, "writeonceitemid", self.write_once_item_id);
        push_opt(&mut attrs, "malesleeper", self.male_sleeper);
        push_opt(&mut attrs, "leveldoor", self.level_door);
        push_opt(&mut attrs, "poisondamagecycles", self.poison_damage_cycles);
        push_opt(&mut attrs, "transformequipto", self.transform_equip_to);
        push_opt(&mut attrs, "transformdeequipto", self.transform_deequip_to);
        push_opt(&mut attrs, "maxtextlen", self.max_text_len);
        push_opt(&mut attrs, "speed", self.bonus_speed);
        push_opt(&mut attrs, "skillaxe", self.skill_axe);
        push_opt(&mut attrs, "skillclub", self.skill_club);
        push_opt(&mut attrs, "skillfist", self.skill_fist);
        push_opt(&mut attrs, "skillsword", self.skill_sword);
        push_opt(&mut attrs, "skilldist", self.skill_dist);
        push_opt(&mut attrs, "skillshield", self.skill_shield);
        push_opt(&mut attrs, "magicpoints", self.magic_points);
        push_opt(&mut attrs, "hitchance", self.hit_chance);
        push_opt(&mut attrs, "levelrequired", self.level_required);
        push_opt(
            &mut attrs,
            "absorbpercentenergy",
            self.absorb_percent_energy,
        );
        push_opt(&mut attrs, "absorbpercentfire", self.absorb_percent_fire);
        push_opt(
            &mut attrs,
            "absorbpercentlifedrain",
            self.absorb_percent_life_drain,
        );
        push_opt(&mut attrs, "absorbpercentmagic", self.absorb_percent_magic);
        push_opt(
            &mut attrs,
            "absorbpercentmanadrain",
            self.absorb_percent_mana_drain,
        );
        push_opt(
            &mut attrs,
            "absorbpercentphysical",
            self.absorb_percent_physical,
        );
        push_opt(
            &mut attrs,
            "absorbpercentpoison",
            self.absorb_percent_poison,
        );
        push_opt(&mut attrs, "absorbpercentdrown", self.absorb_percent_drown);
        push_opt(&mut attrs, "absorbpercentearth", self.absorb_percent_earth);
        push_opt(&mut attrs, "absorbpercentice", self.absorb_percent_ice);
        push_opt(&mut attrs, "absorbpercentholy", self.absorb_percent_holy);
        push_opt(&mut attrs, "absorbpercentdeath", self.absorb_percent_death);
        if let Some(e) = &self.element {
            let key = match e.kind {
                ElementKind::Death => "elementdeath",
                ElementKind::Earth => "elementearth",
                ElementKind::Energy => "elementenergy",
                ElementKind::Fire => "elementfire",
                ElementKind::Holy => "elementholy",
                ElementKind::Ice => "elementice",
            };
            attrs.push((key, e.damage.to_string()));
        }
        push_opt(&mut attrs, "extradef", self.extra_defense);
        push_opt(&mut attrs, "maxhitchance", self.max_hit_chance);
        push_bool(&mut attrs, "showcount", self.show_count);
        push_opt(&mut attrs, "femalesleeper", self.female_sleeper);
        push_bool(&mut attrs, "walkstack", self.walk_stack);
        push_bool(&mut attrs, "suppressdrown", self.suppress_drown);
        push_opt(
            &mut attrs,
            "fieldabsorbpercentfire",
            self.field_absorb_percent_fire,
        );
        push_opt(&mut attrs, "healthgain", self.health_gain);
        push_opt(&mut attrs, "healthticks", self.health_ticks);
        push_opt(&mut attrs, "managain", self.mana_gain);
        push_opt(&mut attrs, "manaticks", self.mana_ticks);
        if let Some(kind) = self.corpse_type {
            attrs.push((
                "corpsetype",
                match kind {
                    CorpseType::Blood => "blood",
                    CorpseType::Energy => "energy",
                    CorpseType::Fire => "fire",
                    CorpseType::Undead => "undead",
                    CorpseType::Venom => "venom",
                }
                .to_string(),
            ));
        }
        if let Some(fc) = self.floor_change {
            attrs.push((
                "floorchange",
                match fc {
                    FloorChange::Down => "down",
                    FloorChange::East => "east",
                    FloorChange::North => "north",
                    FloorChange::South => "south",
                    FloorChange::West => "west",
                    FloorChange::SouthAlt => "southalt",
                    FloorChange::EastAlt => "eastalt",
                }
                .to_string(),
            ));
        }
        if let Some(fluid) = self.fluid_source {
            attrs.push((
                "fluidsource",
                match fluid {
                    FluidSource::Beer => "beer",
                    FluidSource::Blood => "blood",
                    FluidSource::Lemonade => "lemonade",
                    FluidSource::Mud => "mud",
                    FluidSource::Rum => "rum",
                    FluidSource::Slime => "slime",
                    FluidSource::Water => "water",
                    FluidSource::Wine => "wine",
                }
                .to_string(),
            ));
        }
        if let Some(effect) = self.effect {
            attrs.push((
                "effect",
                match effect {
                    MagicEffectName::Bluebubble => "bluebubble",
                    MagicEffectName::Fire => "fire",
                    MagicEffectName::Greenbubble => "greenbubble",
                    MagicEffectName::Poff => "poff",
                    MagicEffectName::Teleport => "teleport",
                }
                .to_string(),
            ));
        }
        if let Some(token) = self.type_name.as_ref().and_then(RonType::item_type_token) {
            attrs.push(("type", token.to_string()));
        }
        if let Some(weapon) = self.weapon_type {
            attrs.push((
                "weapontype",
                match weapon {
                    WeaponType::Ammunition => "ammunition",
                    WeaponType::Axe => "axe",
                    WeaponType::Club => "club",
                    WeaponType::Distance => "distance",
                    WeaponType::Shield => "shield",
                    WeaponType::Sword => "sword",
                    WeaponType::Wand => "wand",
                }
                .to_string(),
            ));
        }
        if let Some(ammo) = self.ammo_type {
            attrs.push((
                "ammotype",
                match ammo {
                    AmmoType::Arrow => "arrow",
                    AmmoType::Bolt => "bolt",
                }
                .to_string(),
            ));
        }
        if let Some(shoot) = self.shoot_type {
            attrs.push(("shoottype", shoot_token(shoot).to_string()));
        }
        if let Some(slot) = self.slot_type {
            attrs.push(("slottype", slot.as_token()));
        }
        if let Some(dir) = self.partner_direction {
            attrs.push((
                "partnerdirection",
                match dir {
                    DirectionName::East => "east",
                    DirectionName::North => "north",
                    DirectionName::South => "south",
                    DirectionName::West => "west",
                }
                .to_string(),
            ));
        }
        if !self.rune_spell_name.is_empty() {
            attrs.push(("runespellname", self.rune_spell_name));
        }
        push_bool(&mut attrs, "allowdistread", self.allow_dist_read);
        push_bool(&mut attrs, "allowpickupable", self.allow_pickupable);
        push_bool(&mut attrs, "blockprojectile", self.block_projectile);
        push_bool(&mut attrs, "forceserialize", self.force_serialize);
        push_bool(&mut attrs, "forceuse", self.force_use);
        push_bool(&mut attrs, "invisible", self.invisible);
        push_bool(&mut attrs, "manashield", self.mana_shield);
        push_bool(&mut attrs, "readable", self.readable);
        push_bool(&mut attrs, "replacemagicfields", self.replace_magic_fields);
        push_bool(&mut attrs, "replaceable", self.replaceable);
        push_bool(&mut attrs, "showattributes", self.show_attributes);
        push_bool(&mut attrs, "showcharges", self.show_charges);
        push_bool(&mut attrs, "showduration", self.show_duration);
        push_bool(
            &mut attrs,
            "specialfieldblockpath",
            self.special_field_block_path,
        );
        push_bool(&mut attrs, "stopduration", self.stop_duration);
        push_bool(&mut attrs, "suppressdrunk", self.suppress_drunk);
        push_bool(&mut attrs, "unlay", self.unlay);
        push_bool(&mut attrs, "writeable", self.writeable);
        push_bool(&mut attrs, "writeonce", self.write_once);
        for vocation in self.vocations.iter().flatten() {
            attrs.push(("vocation", vocation.clone()));
        }
        push_bool(&mut attrs, "chest", self.chest);
        push_bool(&mut attrs, "blockpathfind", self.block_path_find);
        for (key, value) in attrs {
            apply_xml_attribute(&mut item, key, &value, id);
        }
        if let Some(field) = self.field {
            let kind = match field.kind {
                FieldKind::Fire => "fire",
                FieldKind::Poison => "poison",
                FieldKind::Energy => "energy",
            };
            apply_xml_attribute(&mut item, "field", kind, id);
            item.xml_attributes
                .insert("field.initdamage".into(), field.init_damage.to_string());
            item.xml_attributes
                .insert("field.cycles".into(), field.cycles.to_string());
            if field.skip_peaceful {
                item.xml_attributes
                    .insert("field.skippeaceful".into(), "1".into());
            }
        }
        if !self.editor_suffix.is_empty() {
            item.xml_attributes
                .insert("editorsuffix".into(), self.editor_suffix);
        }
        item
    }
}

impl RonType {
    fn item_type_token(&self) -> Option<&'static str> {
        Some(match self {
            Self::Container => "container",
            Self::Depot => "depot",
            Self::Mailbox => "mailbox",
            Self::Trashholder => "trashholder",
            Self::Magicfield => "magicfield",
            Self::Door => "door",
            Self::Teleport => "teleport",
            Self::Bed => "bed",
            Self::Key => "key",
            Self::Rune => "rune",
            _ => return None,
        })
    }
}

impl SlotType {
    fn as_token(&self) -> String {
        match self {
            Self::Kind(SlotKind::Backpack) => "backpack".into(),
            Self::Kind(SlotKind::Body) => "body".into(),
            Self::Kind(SlotKind::Feet) => "feet".into(),
            Self::Kind(SlotKind::Head) => "head".into(),
            Self::Kind(SlotKind::Legs) => "legs".into(),
            Self::Kind(SlotKind::Necklace) => "necklace".into(),
            Self::Kind(SlotKind::Ring) => "ring".into(),
            Self::Raw(s) => s.clone(),
        }
    }
}

fn shoot_token(shoot: ShootTypeName) -> &'static str {
    match shoot {
        ShootTypeName::Arrow => "arrow",
        ShootTypeName::Bolt => "bolt",
        ShootTypeName::Burstarrow => "burstarrow",
        ShootTypeName::Death => "death",
        ShootTypeName::Energy => "energy",
        ShootTypeName::Fire => "fire",
        ShootTypeName::Poison => "poison",
        ShootTypeName::Poisonarrow => "poisonarrow",
        ShootTypeName::Enchantedspear => "enchantedspear",
        ShootTypeName::Etherealspear => "etherealspear",
        ShootTypeName::Greenstar => "greenstar",
        ShootTypeName::Huntingspear => "huntingspear",
        ShootTypeName::Infernalbolt => "infernalbolt",
        ShootTypeName::Onyxarrow => "onyxarrow",
        ShootTypeName::Piercingbolt => "piercingbolt",
        ShootTypeName::Powerbolt => "powerbolt",
        ShootTypeName::Redstar => "redstar",
        ShootTypeName::Royalspear => "royalspear",
        ShootTypeName::Smallstone => "smallstone",
        ShootTypeName::Sniperarrow => "sniperarrow",
        ShootTypeName::Snowball => "snowball",
        ShootTypeName::Spear => "spear",
        ShootTypeName::Throwingknife => "throwingknife",
        ShootTypeName::Throwingstar => "throwingstar",
        ShootTypeName::Whirlwindaxe => "whirlwindaxe",
        ShootTypeName::Whirlwindclub => "whirlwindclub",
        ShootTypeName::Whirlwindsword => "whirlwindsword",
        ShootTypeName::Ice => "ice",
        ShootTypeName::Earth => "earth",
        ShootTypeName::Holy => "holy",
        ShootTypeName::Suddendeath => "suddendeath",
        ShootTypeName::Flasharrow => "flasharrow",
        ShootTypeName::Flammingarrow => "flammingarrow",
        ShootTypeName::Shiverarrow => "shiverarrow",
        ShootTypeName::Energyball => "energyball",
        ShootTypeName::Smallice => "smallice",
        ShootTypeName::Smallholy => "smallholy",
        ShootTypeName::Smallearth => "smallearth",
        ShootTypeName::Eartharrow => "eartharrow",
        ShootTypeName::Explosion => "explosion",
        ShootTypeName::Cake => "cake",
        ShootTypeName::Tarsalarrow => "tarsalarrow",
        ShootTypeName::Vortexbolt => "vortexbolt",
        ShootTypeName::Prismaticbolt => "prismaticbolt",
        ShootTypeName::Crystallinearrow => "crystallinearrow",
        ShootTypeName::Drillbolt => "drillbolt",
        ShootTypeName::Envenomedarrow => "envenomedarrow",
        ShootTypeName::Gloothspear => "gloothspear",
        ShootTypeName::Simplearrow => "simplearrow",
    }
}

fn push_opt<T: std::fmt::Display>(
    out: &mut Vec<(&str, String)>,
    key: &'static str,
    value: Option<T>,
) {
    if let Some(value) = value {
        out.push((key, value.to_string()));
    }
}

fn push_bool(out: &mut Vec<(&str, String)>, key: &'static str, value: Option<bool>) {
    if let Some(value) = value {
        out.push((key, if value { "true" } else { "false" }.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tfs_rust_common::ItemTypeId;
    use tfs_rust_common::ProtocolVersion;

    fn data_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
    }

    fn catalog(version: impl Into<MechanicsVersion>) -> ItemDatabase {
        ItemDatabase::load_version(&data_dir(), version).expect("item catalog")
    }

    const BASE: &str = r#"ItemCatalog(items: [
        Item(id: 1, name: "sword", article: "a", flags: [Moveable, Pickupable], attack: 10,
            level_required: 8, weight: 3500),
        Item(id: 2, name: "stairs", group: Ground, floor_change: Down),
    ])"#;

    fn changed(changes: &str) -> Result<ItemDatabase> {
        let path = Path::new("item_changes.ron");
        let mut rows = catalog_rows(BASE, path)?;
        apply_changes(&mut rows, changes, path)?;
        Ok(ItemDatabase::from_rows(rows))
    }

    #[test]
    fn a_change_replaces_only_the_fields_it_names() {
        let db = changed(
            r#"ItemChanges(
                changed: [
                    Change(id: 1, name: "fire sword", attack: 24, add_flags: [Stackable],
                        remove_flags: [Pickupable], unset: [article, level_required]),
                ],
                added: [Item(id: 3, name: "potion")],
            )"#,
        )
        .expect("changes");
        let sword = &db.items[&ItemTypeId(1)];
        assert_eq!((sword.name.as_str(), sword.attack), ("fire sword", 24));
        assert!(sword.article.is_empty());
        assert!(sword.stackable() && sword.moveable() && !sword.pickupable());
        assert!(!sword.xml_attributes.contains_key("levelrequired"));
        assert_eq!(sword.weight, 3500, "a field no change names");
        // A row no change names is the base row.
        assert_ne!(db.items[&ItemTypeId(2)].floor_change, 0);
        assert_eq!(db.items[&ItemTypeId(3)].name, "potion");
    }

    #[test]
    fn a_change_that_does_not_fit_the_catalog_is_refused() {
        for (changes, why) in [
            (
                "changed: [Change(id: 9, attack: 1)], added: []",
                "changes item id 9",
            ),
            (
                "changed: [Change(id: 1, attack: 1), Change(id: 1, armor: 1)], added: []",
                "id 1 is changed twice",
            ),
            (
                r#"changed: [], added: [Item(id: 2, name: "x")]"#,
                "duplicate item id 2",
            ),
            ("changed: [Change(id: 1, atack: 1)], added: []", "atack"),
            (
                "changed: [Change(id: 1, unset: [atack])], added: []",
                "atack",
            ),
        ] {
            let Err(err) = changed(&format!("ItemChanges({changes})")) else {
                panic!("{changes} must be refused")
            };
            assert!(err.to_string().contains(why), "{err}");
        }
    }

    /// The 7.72 stairs, fires and corpses of the map (`objects.srv`) reach every version.
    #[test]
    fn base_rows_reach_every_version() {
        let base = catalog(ProtocolVersion::V772);
        for version in [
            ProtocolVersion::V800,
            ProtocolVersion::V860,
            ProtocolVersion::V1098,
        ] {
            let db = catalog(version);
            for (id, row) in &base.items {
                let other = db
                    .items
                    .get(id)
                    .unwrap_or_else(|| panic!("{version} lacks {id}"));
                assert_eq!(
                    other.floor_change, row.floor_change,
                    "{version} {id} floor change"
                );
                assert_eq!(other.group, row.group, "{version} {id} group");
                assert_eq!(
                    other.is_magic_field(),
                    row.is_magic_field(),
                    "{version} {id} field"
                );
                // Shown as another type on 7.72: shown as that type's id here too.
                if row.client_id != row.id {
                    assert_eq!(
                        db.wire_id_for_server(*id),
                        db.wire_id_for_server(ItemTypeId(row.client_id)),
                        "{version} {id} disguise"
                    );
                }
            }
        }
    }

    /// The 10.98 catalog is the 8.60 one, with nearly all of its ids, plus the types of
    /// 8.61-10.98 (`tools/items-1098`).
    #[test]
    fn catalog_1098_adds_to_8_60() {
        let old = catalog(ProtocolVersion::V860);
        let db = catalog(ProtocolVersion::V1098);
        let moved = (old.items.keys())
            .filter(|id| db.wire_id_for_server(**id) != old.wire_id_for_server(**id))
            .count();
        assert!((1..100).contains(&moved), "{moved} moved");
        // The water wheel's 8.60 id is another thing now, and has its own row.
        assert_eq!(db.wire_id_for_server(ItemTypeId(1941)), 7775);
        assert_ne!(db.server_for_wire(1941), ItemTypeId(1941));
        assert!(db.items.len() > old.items.len() + 9000);
        // Tibia.dat: 23725 items.
        for t in db.items.values() {
            assert!(t.client_id <= 23725, "{} sent as {}", t.id, t.client_id);
        }
        // The operator's ids stay free.
        assert!(!db.items.keys().any(|id| (50000..60000).contains(&id.get())));
        // 7.72 sand 130 is a market item in the client.
        assert_ne!(db.wire_id_for_server(ItemTypeId(130)), 130);
    }

    /// 7.4 throwing weapons and wands, rope spots that items block and shores that can be
    /// walked on (docs/740.md), and nothing else (kay, OTLand thread 267116 post 768, whose 7.7
    /// column is the 7.72 catalog; spear 30 also on tibiantis.info/library/trivia).
    #[test]
    fn version_740_changes_only_throwing_weapons_wands_rope_spots_and_shores() {
        const SAND_SHORES: [u16; 6] = [624, 626, 628, 629, 630, 633];
        const GRASS_SHORES: [u16; 12] =
            [696, 698, 700, 701, 702, 705, 708, 710, 712, 713, 714, 717];
        let old = catalog(MechanicsVersion::V740);
        let base = catalog(ProtocolVersion::V772);
        let stats = |db: &ItemDatabase, id: u16| {
            let row = &db.items[&ItemTypeId(id)];
            (row.attack, row.weight)
        };
        for (id, v740, v772) in [
            (1781, (20, 360), (10, 360)),   // small stone
            (3277, (30, 2000), (25, 2000)), // spear
            (3287, (25, 100), (35, 200)),   // throwing star
            (3298, (30, 210), (25, 500)),   // throwing knife
        ] {
            assert_eq!(stats(&old, id), v740, "7.4 {id}");
            assert_eq!(stats(&base, id), v772, "7.72 {id}");
        }
        // The 7.6 wands and rods were decorative wands before: no level, vocation or attack.
        for (id, v740, v772) in [
            (3065, "wooden wand", "quagmire rod"),
            (3066, "golden wand", "snakebite rod"),
            (3067, "elven wand", "tempest rod"),
            (3069, "wand of might", "volcanic rod"),
            (3070, "conjurer wand", "moonlight rod"),
            (3071, "ritual wand", "wand of inferno"),
            (3072, "green spell wand", "wand of plague"),
            (3073, "yellow spell wand", "wand of cosmic energy"),
            (3074, "blue spell wand", "wand of vortex"),
            (3075, "red spell wand", "wand of dragonbreath"),
        ] {
            let (row, before) = (&old.items[&ItemTypeId(id)], &base.items[&ItemTypeId(id)]);
            assert_eq!((row.name.as_str(), before.name.as_str()), (v740, v772));
            assert_eq!(row.weight, before.weight, "{v740}");
            // The crystal wand is decorative in both versions.
            let crystal = &base.items[&ItemTypeId(3068)];
            assert_eq!(row.weapon_type, crystal.weapon_type, "{v740}");
            assert_ne!(before.weapon_type, crystal.weapon_type, "{v772}");
        }
        for (ids, speed) in [(&SAND_SHORES[..], 160), (&GRASS_SHORES[..], 150)] {
            for id in ids {
                let (row, before) = (&old.items[&ItemTypeId(*id)], &base.items[&ItemTypeId(*id)]);
                assert!(!row.block_solid() && before.block_solid(), "shore {id}");
                assert_eq!(row.speed, speed, "shore {id}");
            }
        }
        assert_eq!(old.items.len(), base.items.len());
        // Every field; the attribute map is sorted so equal rows print the same.
        let text = |row: &ItemType| {
            let mut row = row.clone();
            let attributes: std::collections::BTreeMap<_, _> = row.xml_attributes.drain().collect();
            format!("{row:?} {attributes:?}")
        };
        let mut changed: Vec<u16> = base
            .items
            .iter()
            .filter(|(id, row)| text(row) != text(&old.items[id]))
            .map(|(id, _)| id.get())
            .collect();
        changed.sort_unstable();
        let mut expected = vec![
            386, 421, 1781, 3065, 3066, 3067, 3069, 3070, 3071, 3072, 3073, 3074, 3075, 3277, 3287,
            3298,
        ];
        expected.extend(SAND_SHORES);
        expected.extend(GRASS_SHORES);
        expected.sort_unstable();
        assert_eq!(changed, expected);
    }

    #[test]
    fn duplicate_id_is_refused() {
        let text = r#"
            ItemCatalog(
                items: [
                    Item(id: 1, name: "water"),
                    Item(id: 1, name: "wine"),
                ],
            )
        "#;
        let Err(err) = ItemDatabase::from_ron_str(text, Path::new("items.ron")) else {
            panic!("duplicate id must be refused")
        };
        let msg = err.to_string();
        assert!(msg.contains("duplicate item id 1"), "{msg}");
    }

    #[test]
    fn gold_and_sandstone_and_bare_fields() {
        let text = r#"
            ItemCatalog(
                items: [
                    Item(
                        id: 3031,
                        name: "gold coin",
                        article: "a",
                        plural: "gold coins",
                        flags: [Pickupable, Moveable, Stackable],
                        weight: 10,
                    ),
                    Item(
                        id: 425,
                        name: "sandstone floor",
                        group: Ground,
                        flags: [BlockPathFind, Animation],
                        speed: 70,
                    ),
                    Item(
                        id: 2773,
                        name: "lever",
                        article: "a",
                    ),
                ],
            )
        "#;
        let db = ItemDatabase::from_ron_str(text, Path::new("items.ron")).expect("ron");
        let gold = db.items.get(&ItemTypeId(3031)).expect("gold");
        assert_eq!(gold.client_id, 3031);
        assert_eq!(gold.server_id, 3031);
        assert!(gold.stackable());
        assert_eq!(gold.plural_name, "gold coins");
        assert_eq!(gold.weight, 10);
        let sand = db.items.get(&ItemTypeId(425)).expect("sand");
        assert_eq!(sand.speed, 70);
        assert!(sand.is_ground_tile());
        assert!(sand.block_path_find());
        let lever = db.items.get(&ItemTypeId(2773)).expect("lever");
        assert_eq!(lever.decay_time, 0);
        assert_eq!(lever.decay_to, -1);
    }

    #[test]
    fn clientid_output_ron_loads_without_duplicate_ids() {
        let db = catalog(ProtocolVersion::V772);
        assert!(db.items.len() > 4000);
        // 7.72 `objects.srv`: 425 is plain sandstone; the blocking one is 427, shown as 425.
        let sand = db.items.get(&ItemTypeId(425)).expect("sandstone");
        assert_eq!(sand.speed, 70);
        assert!(!sand.block_solid());
        assert!(!sand.is_animation());
        let blocking = db.items.get(&ItemTypeId(427)).expect("blocking sandstone");
        assert!(blocking.block_solid());
        assert_eq!(blocking.client_id, 425);
        let lever = db.items.get(&ItemTypeId(2773)).expect("lever");
        assert_eq!(lever.decay_time, 0);
        assert_eq!(lever.decay_to, -1);
        assert_eq!(sand.client_id, sand.server_id);
        let gold = db.items.get(&ItemTypeId(3031)).expect("gold");
        assert_eq!(gold.name, "gold coin");
        assert!(gold.stackable());
    }

    /// The 8.60 catalog is the 8.0 catalog sent under real 8.60 client ids
    /// (`docs/860/ITEM_IDS_860.md`).
    #[test]
    fn catalog_860_sends_8_60_client_ids() {
        let db = catalog(ProtocolVersion::V860);
        // 7.72 grass 102 is gone from the 8.60 client (102 is a flower there); it is
        // sent as the 8.60 grass, and the reverse lookup resolves that id to itself.
        assert_eq!(db.wire_id_for_server(ItemTypeId(102)), 4515);
        assert_eq!(db.server_for_wire(4515), ItemTypeId(4515));
        // Same ids where the client did not change.
        assert_eq!(db.wire_id_for_server(ItemTypeId(3031)), 3031);
        // 8.60 runes stack (the client reads a count byte for them).
        let sd = db.items.get(&ItemTypeId(3155)).expect("sudden death rune");
        assert!(sd.stackable());
        // Every type is sent as an id the 8.60 client has (Tibia.dat: 11703 items).
        for t in db.items.values() {
            assert!(t.client_id <= 11703, "{} sent as {}", t.id, t.client_id);
        }
    }

    /// The Market and the Store of 10.98 deal in things one can carry, and the Store's stand in
    /// its texts by their names.
    #[test]
    fn catalog_1098_has_what_the_market_and_the_store_trade() {
        let db = catalog(ProtocolVersion::V1098);
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/versions/1098");
        let wares = crate::market::MarketWares::load(&folder.join("market.ron")).expect("wares");
        let mut wrong: Vec<u16> = wares
            .all()
            .filter(|&ware| {
                let id = db.server_for_wire(ware);
                let it = db.items.get(&id);
                !it.is_some_and(|it| it.client_id == ware && it.pickupable())
            })
            .collect();
        wrong.sort_unstable();
        // The catalog has something else under these, so the Market does without them.
        assert_eq!(wrong, [102, 127, 130, 133, 402, 648, 3101, 7936]);
        assert_eq!(db.server_for_wire(266), ItemTypeId(20266));

        let store = crate::store::StoreCatalogue::load(&folder.join("store.ron")).expect("store");
        for offer in &store.offers {
            if let crate::store::StoreGoods::Item { id, .. } = offer.gives {
                let it = db.items.get(&ItemTypeId(id)).expect("item");
                let name = offer.name.to_lowercase();
                assert!(
                    name.ends_with(&it.name.to_lowercase()),
                    "{name}: {}",
                    it.name
                );
            }
        }
    }

    #[test]
    fn catalog_860_has_the_8_60_only_items() {
        use tfs_rust_common::enums::{CombatType, ShootEffect};
        let db = catalog(ProtocolVersion::V860);
        // 8.60 id 236 is a 7.72 ground's id in the catalog, so the potion lives at
        // 20000 + 236 and is sent and received as 236.
        let potion = db
            .items
            .get(&ItemTypeId(20236))
            .expect("strong health potion");
        assert_eq!(potion.name, "strong health potion");
        assert!(potion.stackable());
        assert_eq!(db.wire_id_for_server(ItemTypeId(20236)), 236);
        assert_eq!(db.server_for_wire(236), ItemTypeId(20236));
        // A free 8.60 id keeps its number.
        let crossbow = db.items.get(&ItemTypeId(8023)).expect("royal crossbow");
        assert_eq!(crossbow.name, "royal crossbow");
        assert_eq!(crossbow.client_id, 8023);
        assert_eq!(crossbow.shoot_range, 6);
        // 8.1 elements.
        let legs = db.items.get(&ItemTypeId(20821)).expect("magma legs");
        let fire = crate::item_abilities::combat_absorb_index(CombatType::Fire);
        let ice = crate::item_abilities::combat_absorb_index(CombatType::Ice);
        assert_eq!(legs.abilities.absorb_percent[fire], 6);
        assert_eq!(legs.abilities.absorb_percent[ice], -6);
        let rod = db.items.get(&ItemTypeId(8082)).expect("underworld rod");
        assert_eq!(rod.shoot_effect, Some(ShootEffect::Death as u8));
        // Ids inside attributes are catalog ids: the firewalker boots decay into a row
        // of the catalog.
        let boots = db.items.get(&ItemTypeId(9018)).expect("firewalker boots");
        let decay = boots.xml_attributes.get("decayto").expect("decayto");
        let decay: u16 = decay.parse().expect("id");
        assert!(
            db.items.contains_key(&ItemTypeId(decay)),
            "decays into {decay}"
        );
        // 7.72 weapons and equipment carry their 8.1-8.60 stats.
        let fire_sword = db.items.get(&ItemTypeId(3280)).expect("fire sword");
        assert_eq!(fire_sword.attack, 24);
        assert_eq!(fire_sword.extra_defense, 1);
        assert_eq!(fire_sword.abilities.element_type, Some(CombatType::Fire));
        assert_eq!(fire_sword.abilities.element_damage, 11);
        assert_eq!(db.items[&ItemTypeId(3065)].name, "terra rod");
        assert_eq!(
            db.items[&ItemTypeId(3277)].shoot_range,
            3,
            "8.1 spear range"
        );
        // 7.8-8.0 types too (found through their 8.60 id).
        assert_eq!(db.items[&ItemTypeId(7384)].name, "mystic blade");
        assert_eq!(db.items[&ItemTypeId(7384)].extra_defense, 2);
        let might = &db.items[&ItemTypeId(3048)].abilities.absorb_percent;
        let death = crate::item_abilities::combat_absorb_index(CombatType::Death);
        assert_eq!(might[death], 20);
        let db_800 = catalog(ProtocolVersion::V800);
        assert_eq!(db_800.items[&ItemTypeId(3280)].attack, 35);
        // TibiaWiki as of 8.60 wins over TFS (tools/items-860, --wiki-2010).
        assert_eq!(db.items[&ItemTypeId(3448)].attack, 22, "poison arrow");
        assert_eq!(db.items[&ItemTypeId(3059)].weight, 1800, "spellbook, 8.5");
        assert_eq!(
            db.items[&ItemTypeId(3408)].name,
            "beholder helmet",
            "bonelord is 8.61"
        );
        // TFS speed is in points; the catalog counts levels like the client.
        assert_eq!(
            db.items[&ItemTypeId(11651)].abilities.speed,
            10,
            "elite draken mail"
        );
        // Every id-valued attribute points at a catalog row.
        for t in db.items.values() {
            for key in [
                "decayto",
                "rotateto",
                "transformequipto",
                "transformdeequipto",
            ] {
                if let Some(v) = t.xml_attributes.get(key) {
                    let v: u16 = v.parse().expect("id");
                    assert!(
                        v == 0 || db.items.contains_key(&ItemTypeId(v)),
                        "{} {key} {v}",
                        t.id
                    );
                }
            }
        }
    }

    /// The potions, flasks and runes the 8.60 scripts use (data/versions/860/scripts),
    /// by catalog name, with TibiaWiki's weights and flavour texts (before 2010-08-23).
    #[test]
    fn catalog_860_potions_flasks_and_runes() {
        let db = catalog(ProtocolVersion::V860);
        let row = |id: u16| db.items.get(&ItemTypeId(id)).expect("row");
        // (id, name, weight in hundredths of an oz)
        let potions: &[(u16, &str, u32)] = &[
            (7876, "small health potion", 265),
            (20266, "health potion", 270),
            (20268, "mana potion", 270),
            (20236, "strong health potion", 290),
            (20237, "strong mana potion", 290),
            (20239, "great health potion", 310),
            (20238, "great mana potion", 310),
            (7642, "great spirit potion", 310),
            (7643, "ultimate health potion", 310),
            (7644, "antidote potion", 265),
            // small, medium and large empty flasks (1.50, 1.60, 1.80 oz)
            (20285, "empty potion flask", 150),
            (20283, "empty potion flask", 160),
            (20284, "empty potion flask", 180),
        ];
        for &(id, name, weight) in potions {
            let t = row(id);
            assert_eq!((t.name.as_str(), t.weight), (name, weight), "{id}");
            assert!(t.stackable(), "{id} stacks");
        }
        assert_eq!(
            row(20237).description,
            "This potion can only be consumed by sorcerers, druids and paladins of level 50 or higher."
        );
        assert_eq!(
            row(20238).description,
            "This potion can only be consumed by sorcerers and druids of level 80 or higher."
        );
        // Conjured supplies.
        for (id, name) in [
            (7364, "sniper arrow"),
            (7363, "piercing bolt"),
            (7367, "enchanted spear"),
            (3277, "spear"),
            (3450, "power bolt"),
            (3449, "burst arrow"),
            (3448, "poison arrow"),
            (2130, "rush wood"),
        ] {
            assert_eq!(row(id).name, name, "{id}");
        }
        // (id, name, words)
        let runes: &[(u16, &str, &str)] = &[
            (3155, "sudden death rune", "adori gran mort"),
            (3156, "wild growth rune", "adevo grav vita"),
            (3158, "icicle rune", "adori frigo"),
            (3161, "avalanche rune", "adori mas frigo"),
            (3174, "light magic missile rune", "adori min vis"),
            (3175, "stone shower rune", "adori mas tera"),
            (3179, "stalagmite rune", "adori tera"),
            (3182, "holy missile rune", "adori san"),
            (3189, "fireball rune", "adori flam"),
            (3191, "great fireball rune", "adori mas flam"),
            (3198, "heavy magic missile rune", "adori vis"),
            (3202, "thunderstorm rune", "adori mas vis"),
        ];
        for &(id, name, words) in runes {
            let t = row(id);
            assert_eq!(
                (t.name.as_str(), t.rune_spell_name.as_str()),
                (name, words),
                "{id}"
            );
            assert!(t.is_rune() && t.stackable(), "{id}");
        }
    }

    #[test]
    fn reverse_wire_map_prefers_the_type_sent_as_itself() {
        let text = r#"
            ItemCatalog(items: [
                Item(id: 200, name: "a", disguise: 300),
                Item(id: 250, name: "b", disguise: 300),
                Item(id: 300, name: "c", disguise: 400),
                Item(id: 400, name: "d"),
            ])
        "#;
        let db = ItemDatabase::from_ron_str(text, Path::new("items.ron")).expect("ron");
        // 300 is not sent as itself, so the lowest type disguised as 300 owns it.
        assert_eq!(db.server_for_wire(300), ItemTypeId(200));
        // 400 is sent as itself.
        assert_eq!(db.server_for_wire(400), ItemTypeId(400));
        // Unknown ids pass through.
        assert_eq!(db.server_for_wire(999), ItemTypeId(999));
    }

    /// Every OTB `itemflags_t` bit on the live catalog is set on the matching ron item.
    /// XML flag attributes are the same bits (`flags: [...]`), not a second copy.
    #[test]
    fn ron_keeps_every_otb_flag_bit() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/items");
        let otb_path = root.join("items.otb");
        if !otb_path.is_file() {
            return;
        }
        let otb =
            crate::items::ItemDatabase::load(&otb_path, &root.join("items.xml")).expect("otb+xml");
        let ron = ItemDatabase::load_ron(&root.join("items.ron")).expect("ron");
        const BITS: &[u32] = &[
            1 << 0,
            1 << 1,
            1 << 2,
            1 << 3,
            1 << 4,
            1 << 5,
            1 << 6,
            1 << 7,
            1 << 13,
            1 << 14,
            1 << 15,
            1 << 16,
            1 << 17,
            1 << 18,
            1 << 20,
            1 << 23,
            1 << 24,
            1 << 26,
        ];
        let known: u32 = BITS.iter().fold(0, |acc, bit| acc | bit);
        for (id, src) in &otb.items {
            let dst = ron
                .items
                .get(id)
                .unwrap_or_else(|| panic!("ron missing id {id}"));
            assert_eq!(src.flags & !known, 0, "unknown otb flag bits on {id}");
            let lost = src.flags & !dst.flags;
            assert_eq!(lost, 0, "ron dropped flag bits {lost:#x} on {id}");
            assert_eq!(src.block_solid(), dst.block_solid(), "block_solid {id}");
            assert_eq!(
                src.block_projectile(),
                dst.block_projectile(),
                "block_projectile {id}"
            );
            assert_eq!(src.moveable(), dst.moveable(), "moveable {id}");
            assert_eq!(src.pickupable(), dst.pickupable(), "pickupable {id}");
            assert_eq!(
                src.allow_dist_read(),
                dst.allow_dist_read(),
                "allow_dist_read {id}"
            );
            assert_eq!(src.force_use(), dst.force_use(), "force_use {id}");
            assert_eq!(
                src.can_read_text(),
                dst.can_read_text(),
                "can_read_text {id}"
            );
            // XML `blockpathfind="1"` on these three is stored as BlockPathFind.
            // The OTB loader keeps the attribute string and does not set the bit.
            if !matches!(id.get(), 2142 | 2143 | 2149) {
                assert_eq!(
                    src.block_path_find(),
                    dst.block_path_find(),
                    "block_path_find {id}"
                );
            }
        }
    }

    /// 800 `items.srv` types after the 772 catalog (5089), converted onto our flags.
    #[test]
    fn version_800_ron_appends_srv_types_after_772() {
        let db = catalog(ProtocolVersion::V800);
        let door = db.items.get(&ItemTypeId(5099)).expect("open door");
        assert!(door.is_door());
        assert!(door.always_on_top());
        assert!(!door.block_solid());
        let closed = db.items.get(&ItemTypeId(5098)).expect("closed door");
        assert!(closed.block_solid());
        assert!(closed.block_projectile());
        let floor = db.items.get(&ItemTypeId(17100)).expect("green floor");
        assert!(floor.is_ground_tile());
        assert_eq!(floor.speed, 150);
        assert!(!floor.block_solid());
        let sword = db.items.get(&ItemTypeId(8102)).expect("emerald sword");
        assert_eq!(sword.attack, 49);
        assert_eq!(sword.weapon_type, 1);
        let wall = db.items.get(&ItemTypeId(5630)).expect("dirt wall");
        assert!(wall.block_solid());
        assert!(wall.block_projectile(), "Unthrow is BlockProjectile");
        let hole = db.items.get(&ItemTypeId(5731)).expect("hole");
        assert!(hole.is_ground_tile());
        assert!(hole.block_path_find(), "Avoid is BlockPathFind");
        assert!(!hole.block_solid());
        let chest = db.items.get(&ItemTypeId(2472)).expect("chest");
        assert!(!chest.block_solid(), "srv chest has no Unpass");
        assert!(chest.block_path_find());
        let mountain = db.items.get(&ItemTypeId(1128)).expect("mountain");
        assert!(mountain.block_solid(), "srv mountain is Unpass");
        assert!(mountain.is_ground_tile());
        assert!(db.items.contains_key(&ItemTypeId(17161)));
        assert!(db.items.len() > 7000);
    }
}
