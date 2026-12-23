//! Data-file snapshots for Lua: one struct per class, read in one call.

/// `ItemType(id)` reads (`luascript.cpp` `luaItemType*`). The default is the answer for an
/// unknown id: zeros and `false`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptItemTypeInfo {
    /// `ITEM_TYPE_*`.
    pub type_tag: u8,
    /// `ITEM_GROUP_*`.
    pub group: u8,
    pub attack: i32,
    pub defense: i32,
    pub extra_defense: i32,
    pub armor: i32,
    /// `WEAPON_*`.
    pub weapon_type: u8,
    pub shoot_range: i32,
    pub hit_chance: i32,
    pub ammo_type: u8,
    /// Slot bits, one per body slot.
    pub slot_position: u32,
    /// Next type when it decays: -1 = none, 0 = vanishes.
    pub decay_to: i32,
    /// Slots of a container.
    pub capacity: u16,
    pub min_req_level: u32,
    pub min_req_magic_level: u32,
    pub is_rune: bool,
    pub is_door: bool,
    pub is_magic_field: bool,
    pub is_pickupable: bool,
    /// Blocks walking or throwing, as TFS.
    pub is_blocking: bool,
    pub is_writable: bool,
    pub is_readable: bool,
}

/// One entry of `monsterType:getLoot()`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptLootInfo {
    pub item_id: u32,
    pub chance: i32,
    pub max_count: i32,
    pub sub_type: i32,
    pub action_id: i32,
    pub text: String,
    pub child_loot: Vec<Self>,
}

/// `MonsterType(name)` reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptMonsterTypeInfo {
    pub name_description: String,
    pub max_health: u32,
    pub experience: u32,
    /// As in the monster file: `"blood"`, `"venom"`, ...
    pub race: String,
    pub corpse_id: u16,
    pub base_speed: i32,
    pub armor: i32,
    pub defense: i32,
    pub max_summons: u32,
    pub is_hostile: bool,
    pub is_pushable: bool,
    pub look_head: i32,
    pub look_body: i32,
    pub look_legs: i32,
    pub look_feet: i32,
    pub look_addons: i32,
    pub loot: Vec<ScriptLootInfo>,
}

/// `Vocation(id)` reads, as written in `data/defs/vocations.lua`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptVocationInfo {
    pub name: String,
    pub description: String,
    pub max_soul: i32,
    pub health_gain: i32,
    pub mana_gain: i32,
    pub capacity_gain: i32,
    /// Milliseconds.
    pub attack_speed: u32,
    pub base_speed: i32,
}
