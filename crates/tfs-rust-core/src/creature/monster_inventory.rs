//! 772 monster spawn loot, bag/equip routing, equipment-derived combat stats, and death/hit pools.
//!
//! - `TMonster::TMonster` loot roll — `crnonpl.cc:2050-2103`.
//! - `CheckCombatValues` / `GetWeapon` / `GetArmorStrength` — `crcombat.cc:128,36,286`.
//! - `CreatePool` NOROOM / replace — `operate.cc:2596-2629`; callers `crmain.cc:216,771`.

use tfs_rust_common::Position;
use tfs_rust_common::enums::BloodType;
use tfs_rust_content::monsters::{LootBlock, MAX_LOOTCHANCE};
use tfs_rust_content::otb::ItemType;

use crate::container::Container;
use crate::creature::CreatureKind;
use crate::cylinder::CylinderFlags;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::inventory::{
    WEAPON_NONE, WEAPON_SHIELD, item_counts_as_armor_at_slot, item_fits_equipment_slot,
    slot_to_array_index,
};
use crate::item::Item;

/// Default internal bag for spawn-rolled loot. Catalog id of the old bag 1987.
pub const DEFAULT_MONSTER_BAG_TYPE: u16 = 2853;

/// Generic corpse fallback when race corpse is unset. Catalog id of the old corpse 3058.
pub const GENERIC_CORPSE_TYPE: u16 = 4240;

/// Blood/slime splash item ids. Catalog keys are the client ids (`const.h`
/// `ITEM_FULLSPLASH` / `ITEM_SMALLSPLASH`). Old server ids were 2016 and 2019.
/// `BLOOD_POOL` / `BLOOD_SPLASH` — `tibia-game-master/src/enums.hh:609`.
pub const ITEM_FULLSPLASH: u16 = 2886;
pub const ITEM_SMALLSPLASH: u16 = 2889;

/// 772 physical-hit graphical effect keyed on blood family (raw client wire effect byte).
/// C++ `TCreature::Damage` physical switch — `tibia-game-master/src/crmain.cc:709-745`; matches
/// tvp-772 `gameserver/src/game.cpp` `combatGetTypeInfo`. Values are shared 772/1098 `CONST_ME_*`.
pub(crate) fn physical_hit_effect(blood: BloodType) -> u8 {
    match blood {
        BloodType::Blood => 1,   // CONST_ME_DRAWBLOOD / EFFECT_BLOOD_HIT
        BloodType::Slime => 17,  // CONST_ME_HITBYPOISON / EFFECT_POISON_HIT
        BloodType::Bones => 10,  // CONST_ME_HITAREA / EFFECT_BONE_HIT
        BloodType::Fire => 1,    // CONST_ME_DRAWBLOOD (orange damage text in C++)
        BloodType::Energy => 12, // CONST_ME_ENERGYHIT / EFFECT_ENERGY_HIT
    }
}

/// 772 `TextualEffect` color keyed on blood family — `crmain.cc:710-737`.
/// Blood→RED(180), Slime→LIGHTGREEN(30), Bones→LIGHTGRAY(129), Fire→ORANGE(198),
/// Energy→LIGHTBLUE(35). Values from `enums.hh:119-125` `COLOR_*`. Used by the
/// animated damage text broadcast (`notify_player_combat_damage`) so non-blood
/// races show their race-keyed color instead of the hardcoded 772 red.
pub fn damage_text_color(blood: BloodType) -> u8 {
    match blood {
        BloodType::Blood => 180, // COLOR_RED — `enums.hh:124`
        BloodType::Slime => 30,  // COLOR_LIGHTGREEN — `enums.hh:121`
        BloodType::Bones => 129, // COLOR_LIGHTGRAY — `enums.hh:123`
        BloodType::Fire => 198,  // COLOR_ORANGE — `enums.hh:125`
        BloodType::Energy => 35, // COLOR_LIGHTBLUE — `enums.hh:122`
    }
}

/// Splash liquid subtype for a blood family — only BLOOD/SLIME leave a ground splash
/// (`crmain.cc:711-722`). tvp-772 `FluidTypes_t` (`gameserver/src/const.h:94`): `FLUID_BLOOD = 5`,
/// `FLUID_SLIME = 6`. The 772 codec maps these via `getLiquidColor` (5→2, 6→4).
pub(crate) fn splash_fluid(blood: BloodType) -> Option<u16> {
    match blood {
        BloodType::Blood => Some(5),
        BloodType::Slime => Some(6),
        _ => None,
    }
}

/// Spawn-rolled body items — mirror player equip + optional bag + loose body slots.
#[derive(Debug, Clone, Default)]
pub struct MonsterInventory {
    /// Player-style slots 1..=10 (`equipment[0]` = slot 1).
    pub equipment: [Option<ItemId>; 11],
    /// Internal bag item when any loot goes to bag; empty bag omitted (`crnonpl.cc:2100`).
    pub bag: Option<ItemId>,
    /// Non-bag items that filled a free body slot (`CreateAtCreature` in `crnonpl.cc:2081`).
    /// These are moved directly into the corpse on death, not wrapped in a bag.
    pub body: Vec<ItemId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LootDestination {
    Bag,
    Equip(u8),
    Body,
}

/// Whether rolled loot goes to internal bag, an equip slot, or a loose body slot.
///
/// C++ `TMonster::TMonster` only puts items into the internal bag if they are
/// weapons/shields/bows/throwables/wands or wearout/expire items (`crnonpl.cc:2071-2082`).
/// Everything else is placed on the creature via `CreateAtCreature` and later moved
/// into the corpse by `~TCreature` (`crmain.cc:267-282`).
fn loot_destination(item_type: &ItemType) -> LootDestination {
    // Weapons, shields, distance weapons, wands and ammunition go into the bag.
    if item_type.weapon_type != WEAPON_NONE {
        return LootDestination::Bag;
    }
    // Armor/accessories that fit an equipment slot are equipped.
    for slot in [1u8, 2, 4, 5, 6, 7, 8, 9, 10] {
        if item_fits_equipment_slot(slot, item_type) {
            return LootDestination::Equip(slot);
        }
    }
    // Stackable gold/worms, food, containers, etc. take a free body slot, not the bag.
    LootDestination::Body
}

fn roll_loot_count_glibc(world: &GameWorld, countmax: i32) -> u16 {
    let max = countmax.max(1);
    world.parity_random(1, max) as u16
}

fn loot_block_passes_glibc(world: &GameWorld, chance: i32) -> bool {
    // C++ `TMonster` ctor — `random(0, 999) > Probability` skip (`crnonpl.cc:2056`). The draw
    // happens for every entry, even one that always (or never) drops.
    let cip_prob = (chance * 1000) / MAX_LOOTCHANCE;
    world.parity_random(0, 999) <= cip_prob
}

fn roll_loot_block_glibc(
    world: &mut GameWorld,
    block: &LootBlock,
    registry: &mut crate::container::ContainerRegistry,
    _owner: CreatureId,
) -> Option<ItemId> {
    if !loot_block_passes_glibc(world, block.chance) {
        return None;
    }
    let server_id = block.id as u16;
    // `random(1, Maximum)` comes right after a passing roll (`crnonpl.cc:2061`).
    let count = roll_loot_count_glibc(world, block.countmax);
    if !world.items_db.items.contains_key(&server_id) {
        return None;
    }
    let item_type = world.items_db.items.get(&server_id)?;
    let mut item = Item::from_item_type(item_type, count);
    if block.sub_type != 0 {
        item.set_duration(block.sub_type);
    }
    if block.action_id != 0 {
        item.set_action_id(block.action_id as u16);
    }
    if !block.text.is_empty() {
        item.set_text(block.text.clone());
    }

    let item_id = world.items.insert(item);

    if !block.child_loot.is_empty() && world.items_db.is_container(server_id) {
        let cap = world.container_capacity(server_id);
        let mut container = Container::new(item_id, cap);
        for child in &block.child_loot {
            if let Some(child_id) = roll_loot_block_glibc(world, child, registry, _owner) {
                let _ = container.add_item(child_id);
                if let Some(ch) = registry.get_mut(child_id) {
                    ch.parent_container = Some(item_id);
                }
                if let Some(item) = world.items.get_mut(child_id) {
                    item.parent = Some(crate::cylinder::Cylinder::Container {
                        item_id,
                        index: crate::cylinder::INDEX_WHEREEVER,
                    });
                }
            }
        }
        registry.register(container);
    }

    Some(item_id)
}

/// Combat stats after equipped loot — weapon override + slot-matched armor sum.
///
/// Armor matches `GetArmorStrength` (`crcombat.cc:286-307`): `RaceData.Armor` + every
/// equipped body item with `armor > 0` at its fitting slot (C++ `CLOTHES`+`ARMOR`+`BODYPOSITION`).
pub fn effective_monster_combat_stats(
    base_skill: i32,
    base_attack: i32,
    base_armor: i32,
    inventory: &MonsterInventory,
    items: &slotmap::SlotMap<ItemId, Item>,
    items_db: &tfs_rust_content::items::ItemDatabase,
) -> (i32, i32, i32) {
    let skill = base_skill;
    let mut attack = base_attack;
    let mut armor = base_armor;

    for slot in [5u8, 6] {
        let Some(idx) = slot_to_array_index(slot) else {
            continue;
        };
        let Some(item_id) = inventory.equipment[idx] else {
            continue;
        };
        let Some(item) = items.get(item_id) else {
            continue;
        };
        let Some(it) = items_db.items.get(&item.item_type) else {
            continue;
        };
        if it.weapon_type != WEAPON_NONE && it.weapon_type != WEAPON_SHIELD {
            if it.attack > 0 {
                attack = it.attack;
            }
            break;
        }
    }

    // Full inventory scan — C++ `INVENTORY_FIRST..=INVENTORY_LAST` (`crcombat.cc:289-300`).
    for slot in 1u8..=10 {
        let Some(idx) = slot_to_array_index(slot) else {
            continue;
        };
        let Some(item_id) = inventory.equipment[idx] else {
            continue;
        };
        let Some(item) = items.get(item_id) else {
            continue;
        };
        let Some(it) = items_db.items.get(&item.item_type) else {
            continue;
        };
        // C++ `CLOTHES`+`ARMOR`+`BODYPOSITION == Position` (`crcombat.cc:295-297`).
        // Same gate as [`GameWorld::player_get_armor_strength`].
        if item_counts_as_armor_at_slot(it, slot) {
            armor = armor.saturating_add(it.armor);
        }
    }

    let _ = skill; // race melee_skill until item pack exposes weapon skill
    (skill, attack, armor)
}

impl GameWorld {
    /// Roll `MonsterType.loot` once at spawn; skip summons (`Master != 0`).
    ///
    /// C++ reference: `TMonster::TMonster` — `crnonpl.cc:2050`.
    pub fn roll_monster_spawn_loot(&mut self, monster_id: CreatureId, loot: &[LootBlock]) {
        if self
            .creatures
            .get(monster_id)
            .is_some_and(|k| k.base().master.is_some())
        {
            return;
        }
        if loot.is_empty() {
            return;
        }

        let mut rolled: Vec<(LootDestination, ItemId)> = Vec::new();

        // Phase 3: both eras use the glibc parity loot path (772 monster AI is the single system).
        {
            let mut registry = std::mem::take(&mut self.container_registry);
            // The data pack lists each race's loot last-first relative to the 7.72 `.mon`
            // `Inventory`, and the ctor rolls `Inventory` in file order (`crnonpl.cc:2054`).
            for block in loot.iter().rev() {
                let Some(item_id) = roll_loot_block_glibc(self, block, &mut registry, monster_id)
                else {
                    continue;
                };
                let dest = self
                    .items_db
                    .items
                    .get(&(block.id as u16))
                    .map(loot_destination)
                    .unwrap_or(LootDestination::Bag);
                rolled.push((dest, item_id));
            }
            self.container_registry = registry;
        }

        let mut bag_items: Vec<ItemId> = Vec::new();
        let mut equip_placements: Vec<(u8, ItemId)> = Vec::new();
        let mut body_items: Vec<ItemId> = Vec::new();

        for (dest, item_id) in rolled {
            match dest {
                LootDestination::Bag => bag_items.push(item_id),
                LootDestination::Equip(slot) => equip_placements.push((slot, item_id)),
                LootDestination::Body => body_items.push(item_id),
            }
        }

        let mut bag_id: Option<ItemId> = None;
        if !bag_items.is_empty() {
            let bag_item = self.items.insert(Item::new(DEFAULT_MONSTER_BAG_TYPE, 1));
            let cap = self.container_capacity(DEFAULT_MONSTER_BAG_TYPE);
            let mut bag = Container::new(bag_item, cap);
            let mut registry = std::mem::take(&mut self.container_registry);
            for item_id in bag_items {
                let _ = bag.add_item(item_id);
                if let Some(ch) = registry.get_mut(item_id) {
                    ch.parent_container = Some(bag_item);
                }
                if let Some(item) = self.items.get_mut(item_id) {
                    item.parent = Some(crate::cylinder::Cylinder::Container {
                        item_id: bag_item,
                        index: crate::cylinder::INDEX_WHEREEVER,
                    });
                }
            }
            registry.register(bag);
            self.container_registry = registry;
            self.refresh_container_chain(bag_item);
            bag_id = Some(bag_item);
        }

        if let Some(CreatureKind::Monster(m)) = self.creatures.get_mut(monster_id) {
            m.inventory.bag = bag_id;
            m.inventory.body = body_items;
            for (slot, item_id) in equip_placements {
                let Some(idx) = slot_to_array_index(slot) else {
                    // No valid equipment slot — treat as a loose body item, not a bag item.
                    m.inventory.body.push(item_id);
                    continue;
                };
                if m.inventory.equipment[idx].is_none() {
                    m.inventory.equipment[idx] = Some(item_id);
                } else {
                    // Slot already occupied by another rolled item; fall back to a body slot.
                    m.inventory.body.push(item_id);
                }
            }
        }
    }

    /// Recompute melee/armor from spawn inventory — `CheckCombatValues` (`crcombat.cc:128`).
    ///
    /// Uses immutable `race_*` bases so repeated calls do not double-count equipped armor.
    pub fn recompute_monster_combat_from_equipment(&mut self, monster_id: CreatureId) {
        let snapshot = self.creatures.get(monster_id).and_then(|k| {
            let CreatureKind::Monster(m) = k else {
                return None;
            };
            Some((
                m.race_melee_skill,
                m.race_melee_attack,
                m.race_armor,
                m.inventory.clone(),
            ))
        });
        let Some((base_skill, base_attack, base_armor, inventory)) = snapshot else {
            return;
        };
        let (skill, attack, armor) = effective_monster_combat_stats(
            base_skill,
            base_attack,
            base_armor,
            &inventory,
            &self.items,
            &self.items_db,
        );
        if let Some(CreatureKind::Monster(m)) = self.creatures.get_mut(monster_id) {
            m.melee_skill = skill;
            m.melee_attack = attack;
            m.armor = armor;
        }
    }

    /// 772 `GetArmorStrength` for monsters — `crcombat.cc:286-307`.
    ///
    /// `RaceData.Armor` (`race_armor`) + equipped body armor at fitting slots. Raw sum;
    /// randomization is in [`crate::combat::math::armor_reduction`].
    pub(crate) fn monster_get_armor_strength(&self, cid: CreatureId) -> i32 {
        let Some(CreatureKind::Monster(m)) = self.creatures.get(cid) else {
            return 0;
        };
        let (skill, attack, armor) = effective_monster_combat_stats(
            m.race_melee_skill,
            m.race_melee_attack,
            m.race_armor,
            &m.inventory,
            &self.items,
            &self.items_db,
        );
        let _ = (skill, attack);
        armor
    }

    /// 772 `GetDefendValue` for monsters — `crcombat.cc:191-218`.
    ///
    /// Priority: shield → close weapon → throw → missile(0) → `RaceData.Defend`.
    /// Returns `(defense_value, defense_skill)` for ProbeValue. Monsters use race fist
    /// skill for all arms (their skill table is fist-centric); players use `SkillNr`.
    pub(crate) fn monster_get_defend_value(&self, cid: CreatureId) -> (i32, i32) {
        use crate::inventory::InventorySlot;
        use crate::player::combat::values::{HandWeapon, classify_weapon};

        let Some(CreatureKind::Monster(m)) = self.creatures.get(cid) else {
            return (0, 0);
        };
        let race_def = m.race_defense;
        let race_skill = m.race_melee_skill;

        let mut shield_def: Option<i32> = None;
        let mut close_def: Option<i32> = None;
        let mut throw_def: Option<i32> = None;
        let mut has_missile = false;

        for slot in [InventorySlot::Left as u8, InventorySlot::Right as u8] {
            let Some(idx) = slot_to_array_index(slot) else {
                continue;
            };
            let Some(iid) = m.inventory.equipment[idx] else {
                continue;
            };
            let Some(item) = self.items.get(iid) else {
                continue;
            };
            let Some(it) = self.items_db.items.get(&item.item_type) else {
                continue;
            };
            match classify_weapon(it.weapon_type, it.ammo_type) {
                Some(HandWeapon::Shield) => shield_def = Some(it.defense),
                Some(HandWeapon::Close) => close_def = Some(it.defense),
                Some(HandWeapon::Throw) => throw_def = Some(it.defense),
                Some(HandWeapon::Missile) => has_missile = true,
                Some(HandWeapon::Wand) | None => {}
            }
        }

        if let Some(def) = shield_def {
            return (def, race_skill);
        }
        if let Some(def) = close_def {
            return (def, race_skill);
        }
        if let Some(def) = throw_def {
            return (def, race_skill);
        }
        if has_missile {
            return (0, race_skill);
        }
        (race_def, race_skill)
    }

    /// True when the monster holds a shield in a hand slot.
    pub(crate) fn monster_has_shield(&self, cid: CreatureId) -> bool {
        use crate::inventory::InventorySlot;
        let Some(CreatureKind::Monster(m)) = self.creatures.get(cid) else {
            return false;
        };
        for slot in [InventorySlot::Left as u8, InventorySlot::Right as u8] {
            let Some(idx) = slot_to_array_index(slot) else {
                continue;
            };
            let Some(iid) = m.inventory.equipment[idx] else {
                continue;
            };
            let Some(item) = self.items.get(iid) else {
                continue;
            };
            let Some(it) = self.items_db.items.get(&item.item_type) else {
                continue;
            };
            if it.weapon_type == WEAPON_SHIELD {
                return true;
            }
        }
        false
    }

    pub(crate) fn move_body_item_into_corpse(&mut self, corpse_id: ItemId, item_id: ItemId) {
        self.hydrate_container_if_needed(corpse_id);
        if let Some(cont) = self.container_registry.get_mut(corpse_id) {
            if cont.is_full() {
                return;
            }
            let _ = cont.add_item(item_id);
        }
        if let Some(ch) = self.container_registry.get_mut(item_id) {
            ch.parent_container = Some(corpse_id);
        }
        if let Some(item) = self.items.get_mut(item_id) {
            item.parent = Some(crate::cylinder::Cylinder::Container {
                item_id: corpse_id,
                index: crate::cylinder::INDEX_WHEREEVER,
            });
        }
        self.refresh_container_chain(corpse_id);
    }

    /// Drop race corpse with bag + equipped + body-slot loot on the death tile (772 only).
    ///
    /// C++ reference: `~TCreature` — `crmain.cc:204-290`.
    pub(crate) fn drop_monster_corpse(
        &mut self,
        pos: tfs_rust_common::Position,
        corpse_type: u16,
        blood: BloodType,
        inventory: &MonsterInventory,
    ) {
        let corpse_type = if corpse_type > 0 {
            corpse_type
        } else {
            GENERIC_CORPSE_TYPE
        };

        let corpse_id = self.items.insert(Item::new(corpse_type, 1));
        self.hydrate_container_if_needed(corpse_id);

        if let Some(bag) = inventory.bag {
            self.move_body_item_into_corpse(corpse_id, bag);
        }
        for slot_item in inventory.equipment.iter().flatten() {
            self.move_body_item_into_corpse(corpse_id, *slot_item);
        }
        for body_item in &inventory.body {
            self.move_body_item_into_corpse(corpse_id, *body_item);
        }

        // C++ `~TCreature` creates the blood/slime pool BEFORE the corpse (`crmain.cc:210-226`).
        self.create_death_blood_pool(pos, blood);

        // Phase 3: both eras use the 772 `server_ms` decay clock.
        let decay_clock = self.now_ms();
        let (deadline, replace_with) =
            item_decay_schedule(&self.items_db, corpse_type, decay_clock);
        self.decay.schedule(corpse_id, deadline, replace_with);

        if self
            .internal_add_item_to_tile(pos, corpse_id, CylinderFlags::NO_LIMIT)
            .is_err()
        {
            tracing::warn!(
                ?pos,
                corpse_type,
                "monster corpse could not be placed on tile"
            );
        }
    }

    /// Blood family of a creature — monsters carry it from their race; players and NPCs are
    /// `RACE_BLOOD` (`player.h:519` `getRace()`).
    pub(crate) fn creature_blood_type(&self, cid: CreatureId) -> BloodType {
        match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => m.blood,
            _ => BloodType::Blood,
        }
    }

    /// Death-tile blood/slime pool — C++ `~TCreature` (`crmain.cc:216-226`) before corpse.
    pub(crate) fn create_death_blood_pool(
        &mut self,
        pos: tfs_rust_common::Position,
        blood: BloodType,
    ) {
        if let Some(fluid) = splash_fluid(blood) {
            self.create_liquid_splash(pos, ITEM_FULLSPLASH, fluid);
        }
    }

    /// Create a decaying liquid splash/pool item on a tile (772 only).
    /// C++ `CreatePool(GetSpecialObject(BLOOD_SPLASH|BLOOD_POOL), liquid)` — `crmain.cc:216,771`.
    ///
    /// `CreatePool` (`operate.cc:2596-2629`) throws `NOROOM` when a non-`LIQUIDPOOL`
    /// `BOTTOM` object is on the map container; death/hit callers catch it silently
    /// (`crmain.cc:218-226`, `:766-774`). Lua `Game.createItem` is generic `Create`,
    /// not this path.
    ///
    /// The splash renders its colour from the item's `count` byte (the tile wire path encodes
    /// `Item::client_count()`, and the codec runs it through 772 `getLiquidColor` / 1098 `fluidMap`),
    /// so the fluid subtype is stored in `count`. The `fluid_type` attribute is mirrored for
    /// `Item::get_sub_type` parity on the container/query paths.
    pub(crate) fn create_liquid_splash(
        &mut self,
        pos: Position,
        splash_item_id: u16,
        fluid_subtype: u16,
    ) {
        if self.map.get_tile(pos).is_none() {
            return;
        }
        // NOROOM catch: Bottom non-pool scenery (tables, ramps, walls). Ladders/TOP
        // and corpses are not blockers — see `ItemType::is_create_pool_bottom_blocker`.
        if self.tile_has_create_pool_bottom_blocker(pos) {
            return;
        }
        // Splash replace lives in `internal_add_item_to_tile` (772 `CreatePool`
        // deletes existing `LIQUIDPOOL` then Create; ladders/TOP are not a block).
        let mut item = Item::new(splash_item_id, fluid_subtype);
        item.set_fluid_type(fluid_subtype);
        let id = self.items.insert(item);
        let clock = self.now_ms();
        let (deadline, replace_with) = item_decay_schedule(&self.items_db, splash_item_id, clock);
        self.decay.schedule(id, deadline, replace_with);
        if self
            .internal_add_item_to_tile(pos, id, CylinderFlags::NO_LIMIT)
            .is_err()
        {
            self.cancel_item_decay(id);
            self.items.remove(id);
        }
    }

    /// 772 `CreatePool` scan (`operate.cc:2611-2626`): any `BOTTOM && !LIQUIDPOOL`
    /// on the map container. Ground is `BANK`; creatures are not items.
    fn tile_has_create_pool_bottom_blocker(&self, pos: Position) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        body.top_items()
            .iter()
            .chain(body.down_items().iter())
            .copied()
            .any(|iid| {
                self.items
                    .get(iid)
                    .and_then(|it| self.items_db.items.get(&it.item_type))
                    .is_some_and(|ty| ty.is_create_pool_bottom_blocker())
            })
    }

    /// Emit the 772 physical-hit blood visual: the race-keyed hit effect plus a blood/slime
    /// small-splash on the victim's tile. C++ `TCreature::Damage` physical branch
    /// (`crmain.cc:762-775`). No PZ gate in 772 (unlike 1098). Call on physical damage that lands.
    pub(crate) fn apply_physical_hit_blood(&mut self, target: CreatureId, pos: Position) {
        let blood = self.creature_blood_type(target);
        self.broadcast_magic_effect(pos, physical_hit_effect(blood));
        if let Some(fluid) = splash_fluid(blood) {
            self.create_liquid_splash(pos, ITEM_SMALLSPLASH, fluid);
        }
    }
}

fn item_decay_schedule(
    items_db: &tfs_rust_content::items::ItemDatabase,
    server_id: u16,
    clock: u64,
) -> (u64, Option<u16>) {
    use crate::decay::decay_deadline_ms;

    let Some(it) = items_db.items.get(&server_id) else {
        return (decay_deadline_ms(clock, 600), None);
    };
    let duration_sec = if it.decay_time > 0 {
        it.decay_time
    } else {
        it.xml_attributes
            .get("duration")
            .and_then(|s| s.parse().ok())
            .unwrap_or(600)
    };
    let decayto = if it.decay_to > 0 {
        Some(it.decay_to as u16)
    } else {
        it.xml_attributes
            .get("decayto")
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|&id| id > 0)
    };
    (decay_deadline_ms(clock, duration_sec), decayto)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};
    use std::sync::Arc;

    use slotmap::SlotMap;
    use tfs_rust_common::Position;
    use tfs_rust_common::enums::{BloodType, CombatType};
    use tfs_rust_content::items::ItemDatabase;
    use tfs_rust_content::monsters::{
        LootBlock, MAX_LOOTCHANCE, MonsterDefenses, MonsterOutfit, MonsterType, MonsterTypeFlags,
    };
    use tfs_rust_content::otb::ItemType;

    use super::{
        DEFAULT_MONSTER_BAG_TYPE, ITEM_FULLSPLASH, ITEM_SMALLSPLASH, MonsterInventory,
        effective_monster_combat_stats,
    };
    use crate::combat::{CombatDamage, CombatParams};
    use crate::creature::{CreatureKind, MonsterAiConfig};
    use crate::game_world::GameWorld;
    use crate::ids::{CreatureId, ItemId};
    use crate::inventory::{SLOTP_ARMOR, SLOTP_LEFT, SLOTP_RIGHT, WEAPON_SHIELD, WEAPON_SWORD};
    use crate::item::Item;
    use crate::test_support::{bag_item_type, insert_monster, pickup_item_type};
    use crate::test_world::support::{
        ensure_walkable_tile, insert_player, minimal_world, test_player,
    };

    fn armor_item_type(server_id: u16, armor: i32) -> ItemType {
        let mut it = pickup_item_type(server_id);
        it.armor = armor;
        it.slot_position = SLOTP_ARMOR;
        it
    }

    fn sword_item_type(server_id: u16, attack: i32) -> ItemType {
        let mut it = pickup_item_type(server_id);
        it.weapon_type = WEAPON_SWORD;
        it.attack = attack;
        it
    }

    fn shield_item_type(server_id: u16, defense: i32) -> ItemType {
        let mut it = pickup_item_type(server_id);
        it.weapon_type = WEAPON_SHIELD;
        it.defense = defense;
        it.slot_position = SLOTP_LEFT | SLOTP_RIGHT;
        it
    }

    fn beat_world(items: HashMap<u16, ItemType>) -> GameWorld {
        let mut world = minimal_world();
        world.mechanics =
            crate::formulas::Mechanics::for_version(tfs_rust_common::ProtocolVersion::V772);
        world.items_db = Arc::new(ItemDatabase {
            items: items,
            client_to_server: HashMap::new(),
        });
        world
    }

    fn splash_item_type(server_id: u16) -> ItemType {
        ItemType {
            id: server_id,
            server_id,
            group: ItemType::GROUP_SPLASH,
            flags: 1 << 13,
            always_on_top_order: 2,
            ..ItemType::default()
        }
    }

    fn bottom_blocker_type(server_id: u16) -> ItemType {
        ItemType {
            id: server_id,
            server_id,
            flags: 1 << 0,
            allow_pickupable: true,
            ..ItemType::default()
        }
    }

    fn splash_world() -> GameWorld {
        let mut items = HashMap::new();
        items.insert(ITEM_FULLSPLASH, splash_item_type(ITEM_FULLSPLASH));
        items.insert(ITEM_SMALLSPLASH, splash_item_type(ITEM_SMALLSPLASH));
        beat_world(items)
    }

    #[test]
    fn item_decay_schedule_uses_seconds_to_ms_not_beat_units() {
        let mut items = HashMap::new();
        items.insert(
            1487u16,
            ItemType {
                decay_time: 200,
                decay_to: 1488,
                ..ItemType::default()
            },
        );
        let db = ItemDatabase {
            items,
            client_to_server: HashMap::new(),
        };
        let (deadline, replace) = super::item_decay_schedule(&db, 1487, 1_000);
        assert_eq!(deadline, 201_000, "200s → +200_000 ms from clock");
        assert_eq!(replace, Some(1488));

        let (missing_deadline, missing_replace) = super::item_decay_schedule(&db, 9999, 0);
        assert_eq!(missing_deadline, 600_000, "unknown type defaults to 600s");
        assert_eq!(missing_replace, None);
    }

    fn insert_test_monster(world: &mut GameWorld, pos: Position) -> CreatureId {
        ensure_walkable_tile(&mut world.map, pos, 150);
        insert_monster(world, "Rat", pos, 200)
    }

    #[test]
    fn test_e6_equipped_armor_increases_armor() {
        let mut items = HashMap::new();
        items.insert(2464u16, armor_item_type(2464, 10));
        let mut world_items = SlotMap::<ItemId, Item>::with_key();
        let mut inv = MonsterInventory::default();
        let armor_id = world_items.insert(Item::new(2464, 1));
        // Slot 4 (armor) → equipment[3]
        inv.equipment[3] = Some(armor_id);

        let items_db = ItemDatabase {
            items,
            client_to_server: HashMap::new(),
        };
        let (skill, attack, armor) =
            effective_monster_combat_stats(15, 7, 1, &inv, &world_items, &items_db);
        assert_eq!(skill, 15);
        assert_eq!(attack, 7);
        assert_eq!(armor, 11, "race armor 1 + equipped chain 10");
    }

    #[test]
    fn test_e6_weapon_overrides_attack() {
        let mut items = HashMap::new();
        items.insert(2406u16, sword_item_type(2406, 25));
        let mut world_items = SlotMap::<ItemId, Item>::with_key();
        let mut inv = MonsterInventory::default();
        let sword_id = world_items.insert(Item::new(2406, 1));
        inv.equipment[4] = Some(sword_id);

        let items_db = ItemDatabase {
            items,
            client_to_server: HashMap::new(),
        };
        let (_, attack, _) =
            effective_monster_combat_stats(15, 7, 1, &inv, &world_items, &items_db);
        assert_eq!(attack, 25);
    }

    #[test]
    fn recompute_monster_combat_does_not_double_add_armor() {
        let mut world = beat_world(HashMap::from([(2464, armor_item_type(2464, 10))]));
        let pos = Position::new(100, 100, 7);
        let monster = insert_test_monster(&mut world, pos);
        let armor_id = world.items.insert(Item::new(2464, 1));
        {
            let CreatureKind::Monster(m) = world.creatures.get_mut(monster).unwrap() else {
                panic!("expected monster");
            };
            m.race_armor = 20;
            m.armor = 20;
            m.race_defense = 5;
            m.defense = 5;
            m.race_melee_attack = 7;
            m.melee_attack = 7;
            m.race_melee_skill = 9;
            m.melee_skill = 9;
            m.inventory.equipment[3] = Some(armor_id);
        }
        world.recompute_monster_combat_from_equipment(monster);
        world.recompute_monster_combat_from_equipment(monster);
        let CreatureKind::Monster(m) = world.creatures.get(monster).unwrap() else {
            panic!("expected monster");
        };
        assert_eq!(m.race_armor, 20);
        assert_eq!(m.armor, 30, "race 20 + chain 10, not double-counted");
    }

    #[test]
    fn monster_live_armor_and_defend_match_get_armor_strength_and_get_defend_value() {
        let mut sword = sword_item_type(2406, 25);
        sword.defense = 11;
        let mut world = beat_world(HashMap::from([
            (2464, armor_item_type(2464, 10)),
            (2406, sword),
            (2511, shield_item_type(2511, 25)),
        ]));
        let pos = Position::new(100, 100, 7);
        let monster = insert_test_monster(&mut world, pos);
        {
            let CreatureKind::Monster(m) = world.creatures.get_mut(monster).unwrap() else {
                panic!("expected monster");
            };
            m.race_armor = 1;
            m.armor = 1;
            m.race_defense = 5;
            m.defense = 5;
            m.race_melee_skill = 15;
            m.melee_skill = 15;
        }

        assert_eq!(world.monster_get_armor_strength(monster), 1);
        assert_eq!(world.monster_get_defend_value(monster), (5, 15));

        let armor_id = world.items.insert(Item::new(2464, 1));
        {
            let CreatureKind::Monster(m) = world.creatures.get_mut(monster).unwrap() else {
                panic!("expected monster");
            };
            m.inventory.equipment[3] = Some(armor_id);
        }
        assert_eq!(world.monster_get_armor_strength(monster), 11);

        let sword_id = world.items.insert(Item::new(2406, 1));
        {
            let CreatureKind::Monster(m) = world.creatures.get_mut(monster).unwrap() else {
                panic!("expected monster");
            };
            // Right hand = slot 5 → equipment[4]
            m.inventory.equipment[4] = Some(sword_id);
        }
        assert_eq!(world.monster_get_defend_value(monster), (11, 15));

        let shield_id = world.items.insert(Item::new(2511, 1));
        {
            let CreatureKind::Monster(m) = world.creatures.get_mut(monster).unwrap() else {
                panic!("expected monster");
            };
            // Left hand = slot 6 → equipment[5]
            m.inventory.equipment[5] = Some(shield_id);
        }
        assert_eq!(world.monster_get_defend_value(monster), (25, 15));
        assert!(world.monster_has_shield(monster));

        let snap = world.melee_defense_snapshot_for(monster);
        assert_eq!(snap.armor, 11);
        assert_eq!(snap.defense_value, 25);
        assert_eq!(snap.defense_skill, 15);
        assert!(snap.has_shield);
    }

    fn rat_with_loot() -> MonsterType {
        MonsterType {
            name: "Rat".into(),
            filename: "rat.xml".into(),
            name_description: "a rat".into(),
            race: "blood".into(),
            experience: 5,
            speed: 27,
            health_now: 20,
            health_max: 20,
            outfit: MonsterOutfit {
                corpse_id: 2813,
                ..MonsterOutfit::default()
            },
            flags: MonsterTypeFlags::default(),
            mana_cost: 0,
            loot: vec![LootBlock {
                id: 2148,
                countmax: 4,
                chance: MAX_LOOTCHANCE,
                sub_type: 0,
                action_id: 0,
                text: String::new(),
                child_loot: Vec::new(),
            }],
            attack_spells: Vec::new(),
            defenses: MonsterDefenses {
                armor: Some(1),
                defense: Some(3),
                spells: Vec::new(),
                immunity_poison: false,
                immunity_fire: false,
                immunity_energy: false,
                immunity_life_drain: false,
                see_invisible: false,
                immunity_physical: false,
                immunity_paralyze: false,
                immunity_outfit: false,
            },
            max_summons: 0,
            summons: Vec::new(),
            talk_texts: Vec::new(),
        }
    }

    fn stackable_pickup_item_type(server_id: u16) -> ItemType {
        let mut it = pickup_item_type(server_id);
        it.flags |= 1 << 7; // ItemType::FLAG_STACKABLE
        it
    }

    #[test]
    fn test_e6_corpse_contains_spawn_loot() {
        let mut items = HashMap::new();
        items.insert(
            DEFAULT_MONSTER_BAG_TYPE,
            bag_item_type(DEFAULT_MONSTER_BAG_TYPE),
        );
        items.insert(2148u16, stackable_pickup_item_type(2148));
        items.insert(2813u16, {
            let mut c = bag_item_type(2813);
            c.xml_attributes.insert("containersize".into(), "5".into());
            c
        });
        let mut world = beat_world(items);
        world.seed_parity_rng(42);

        let pos = Position::new(100, 100, 7);
        let monster = insert_test_monster(&mut world, pos);
        if let Some(CreatureKind::Monster(m)) = world.creatures.get_mut(monster) {
            m.corpse_id = 2813;
        }

        world.roll_monster_spawn_loot(monster, &rat_with_loot().loot);

        let inventory = world
            .creatures
            .get(monster)
            .and_then(|k| match k {
                CreatureKind::Monster(m) => Some(m.inventory.clone()),
                _ => None,
            })
            .expect("monster");

        // Gold coins are stackable, not weapons — they must not create a bag.
        // In the decompile they would fill an empty hand slot via `CreateAtCreature`
        // (`crnonpl.cc:2081`) and then be moved into the corpse.
        assert!(
            inventory.bag.is_none(),
            "stackable gold loot must not create a bag"
        );
        let has_gold =
            inventory.equipment.iter().any(|s| s.is_some()) || !inventory.body.is_empty();
        assert!(
            has_gold,
            "guaranteed gold loot must be stored on the monster"
        );

        world.drop_monster_corpse(
            pos,
            2813,
            tfs_rust_common::enums::BloodType::Blood,
            &inventory,
        );

        let tile = world.map.get_tile(pos).expect("tile");
        let corpse_item_id = tile
            .body()
            .down_items()
            .iter()
            .find(|id| world.items.get(**id).is_some_and(|i| i.item_type == 2813))
            .copied()
            .expect("corpse on tile");

        let snapshot: BTreeSet<_> = inventory
            .bag
            .into_iter()
            .chain(inventory.equipment.iter().copied().flatten())
            .chain(inventory.body.iter().copied())
            .collect();

        world.hydrate_container_if_needed(corpse_item_id);
        let cont = world
            .container_registry
            .get(corpse_item_id)
            .expect("corpse container");
        let corpse_ids: BTreeSet<_> = cont.items.iter().copied().collect();
        assert_eq!(
            corpse_ids, snapshot,
            "corpse ItemIds must equal the spawn inventory snapshot (identity move, not regenerate)"
        );
    }

    #[test]
    fn test_e6_summon_spawns_without_loot() {
        let mut items = HashMap::new();
        items.insert(
            DEFAULT_MONSTER_BAG_TYPE,
            bag_item_type(DEFAULT_MONSTER_BAG_TYPE),
        );
        items.insert(2148u16, stackable_pickup_item_type(2148));
        let mut world = beat_world(items);
        world.seed_parity_rng(99);

        let pos = Position::new(100, 100, 7);
        let player = insert_player(&mut world, test_player("Hero", pos));
        let monster = insert_test_monster(&mut world, pos);
        if let Some(CreatureKind::Monster(m)) = world.creatures.get_mut(monster) {
            m.base.master = Some(player);
        }

        world.roll_monster_spawn_loot(monster, &rat_with_loot().loot);

        let m = match world.creatures.get(monster) {
            Some(CreatureKind::Monster(m)) => m,
            _ => panic!("monster"),
        };
        assert!(m.inventory.bag.is_none());
        assert!(m.inventory.equipment.iter().all(|s| s.is_none()));
        assert!(m.inventory.body.is_empty());
    }

    #[test]
    fn test_e6_rat_experience_on_death() {
        let mut world = beat_world(HashMap::new());
        let pos = Position::new(100, 100, 7);
        let player = insert_player(&mut world, test_player("Hero", pos));
        let exp_before = match world.creatures.get(player) {
            Some(CreatureKind::Player(p)) => p.experience,
            _ => 0,
        };

        let monster = insert_test_monster(&mut world, pos);
        if let Some(CreatureKind::Monster(m)) = world.creatures.get_mut(monster) {
            m.experience = 5;
        }

        let applied = world.combat_execute_with_stimulus(
            Some(player),
            monster,
            &CombatDamage {
                primary: (CombatType::Physical, -100),
                secondary: (CombatType::Physical, 0),
            },
            &CombatParams::default(),
        );
        assert!(applied > 0, "lethal hit must apply");
        world.process_creatures();
        assert!(
            world.creatures.get(monster).is_none(),
            "monster must be removed after ProcessCreatures destructor"
        );

        let exp_after = match world.creatures.get(player) {
            Some(CreatureKind::Player(p)) => p.experience,
            _ => 0,
        };
        assert_eq!(
            exp_after.saturating_sub(exp_before),
            5,
            "rat race experience=5 must grant to sole killer"
        );
    }

    /// Death pool replaces hit splatter — 772 `CreatePool` (`operate.cc:2596-2629`).
    #[test]
    fn death_pool_replaces_hit_splatter_on_tile() {
        let mut world = splash_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 100);
        let victim = insert_test_monster(&mut world, pos);

        world.apply_physical_hit_blood(victim, pos);

        let after_hit: BTreeSet<u16> = world
            .map
            .get_tile(pos)
            .into_iter()
            .flat_map(|t| {
                t.body()
                    .top_items()
                    .iter()
                    .chain(t.body().down_items().iter())
            })
            .filter_map(|&iid| world.items.get(iid).map(|it| it.item_type))
            .collect();
        assert!(
            after_hit.contains(&ITEM_SMALLSPLASH),
            "physical hit must leave small splatter"
        );
        assert!(
            !after_hit.contains(&ITEM_FULLSPLASH),
            "death pool must not exist before kill"
        );

        world.create_death_blood_pool(pos, BloodType::Blood);

        let after_death: BTreeSet<u16> = world
            .map
            .get_tile(pos)
            .into_iter()
            .flat_map(|t| {
                t.body()
                    .top_items()
                    .iter()
                    .chain(t.body().down_items().iter())
            })
            .filter_map(|&iid| world.items.get(iid).map(|it| it.item_type))
            .collect();
        assert!(
            after_death.contains(&ITEM_FULLSPLASH),
            "death pool must be placed on the tile"
        );
        assert!(
            !after_death.contains(&ITEM_SMALLSPLASH),
            "CreatePool must replace hit splatter with death pool"
        );
    }

    /// CreatePool NOROOM when a Bottom non-pool (table) occupies the tile.
    #[test]
    fn create_liquid_splash_aborts_on_bottom_non_pool() {
        let mut items = HashMap::new();
        items.insert(ITEM_SMALLSPLASH, splash_item_type(ITEM_SMALLSPLASH));
        items.insert(1622u16, bottom_blocker_type(1622));
        let mut world = beat_world(items);
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 100);
        let table_id = world.items.insert(Item::new(1622, 1));
        if let Some(tile) = world.map.get_tile_mut(pos) {
            tile.add_item(table_id);
        }
        let items_before = world.items.len();
        world.create_liquid_splash(pos, ITEM_SMALLSPLASH, 5);
        assert_eq!(world.items.len(), items_before);
        let body = world.map.get_tile(pos).unwrap().body();
        assert_eq!(body.down_items(), &[table_id]);
        assert!(body.top_items().is_empty());
    }

    #[test]
    fn create_liquid_splash_missing_tile_does_not_leak() {
        let mut world = splash_world();
        let pos = Position::new(100, 100, 7);
        let items_before = world.items.len();
        let decay_before = world.decay.live_count();
        world.create_liquid_splash(pos, ITEM_SMALLSPLASH, 5);
        assert_eq!(world.items.len(), items_before);
        assert_eq!(world.decay.live_count(), decay_before);
    }
}
