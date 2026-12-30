//! 772 monster spawn loot, bag/equip routing, equipment-derived combat stats, and death/hit pools.
//!
//! - `TMonster::TMonster` loot roll — `crnonpl.cc:2050-2103`.
//! - `CheckCombatValues` / `GetWeapon` / `GetArmorStrength` — `crcombat.cc:128,36,286`.
//! - `CreatePool` NOROOM / replace — `operate.cc:2596-2629`; callers `crmain.cc:216,771`.

use crate::refused::LogRefused;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::BloodType;

use crate::creature::CreatureKind;
use crate::cylinder::CylinderFlags;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::inventory::{WEAPON_SHIELD, item_counts_as_armor_at_slot, slot_to_array_index};
use crate::item::Item;

/// Default internal bag for spawn-rolled loot. Catalog id of the old bag 1987.
pub const DEFAULT_MONSTER_BAG_TYPE: ItemTypeId = ItemTypeId(2853);

/// Generic corpse fallback when race corpse is unset. Catalog id of the old corpse 3058.
pub const GENERIC_CORPSE_TYPE: ItemTypeId = ItemTypeId(4240);

/// Blood/slime splash item ids. Catalog keys are the client ids (`const.h`
/// `ITEM_FULLSPLASH` / `ITEM_SMALLSPLASH`). Old server ids were 2016 and 2019.
/// `BLOOD_POOL` / `BLOOD_SPLASH` — `tibia-game-master/src/enums.hh:609`.
pub const ITEM_FULLSPLASH: ItemTypeId = ItemTypeId(2886);
pub const ITEM_SMALLSPLASH: ItemTypeId = ItemTypeId(2889);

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
/// animated damage text broadcast (`damage_notify.rs`) so non-blood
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
        BloodType::Bones | BloodType::Fire | BloodType::Energy => None,
    }
}

/// The monster's body objects (`GetBodyObject`), spawn-rolled in `monster/loot_772.rs`.
#[derive(Debug, Clone, Default)]
pub struct MonsterInventory {
    /// Slots 1..=10 (`equipment[0]` = slot 1). Slot 3 holds the spawn bag, deleted when
    /// it stays empty (crnonpl.cc:2100).
    pub equipment: [Option<ItemId>; 11],
}

impl MonsterInventory {
    /// The object in the container slot (`INVENTORY_BAG`).
    pub fn bag(&self) -> Option<ItemId> {
        self.equipment[2]
    }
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
        // `GetWeapon` (crcombat.cc:36-102): only `WEAPON`/`BOW`/`THROW`/`WAND` arm the
        // monster. Ammunition (a spawn's arrows or bolts in a hand) is not a weapon.
        if matches!(
            crate::player::combat::values::classify_weapon(it.weapon_type, it.ammo_type),
            Some(
                crate::player::combat::values::HandWeapon::Close
                    | crate::player::combat::values::HandWeapon::Missile
                    | crate::player::combat::values::HandWeapon::Throw
                    | crate::player::combat::values::HandWeapon::Wand
            )
        ) {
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
        if let Some(m) = self.creatures.monster_mut(monster_id) {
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
        let Some(m) = self.creatures.monster(cid) else {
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

        let Some(m) = self.creatures.monster(cid) else {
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
        // No shield or weapon: `SKILL_FIST`, with what the monster has learned in this fight.
        // `Get()` adds `MDAct` (`crskill.cc:19-25`).
        (race_def, m.melee_skill + m.fist_mdact)
    }

    /// True when the monster holds a shield in a hand slot.
    pub(crate) fn monster_has_shield(&self, cid: CreatureId) -> bool {
        use crate::inventory::InventorySlot;
        let Some(m) = self.creatures.monster(cid) else {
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

    /// `::Move(0, Item, Corpse, -1, ...)` from `~TCreature` (crmain.cc:278): the object
    /// goes in front of the corpse's contents. `false` (and the object deleted) when the
    /// corpse is full (`CONTAINERFULL`).
    pub(crate) fn move_body_item_into_corpse(
        &mut self,
        corpse_id: ItemId,
        item_id: ItemId,
    ) -> bool {
        self.hydrate_container_if_needed(corpse_id);
        if let Some(cont) = self.container_registry.get_mut(corpse_id) {
            if cont.is_full() {
                self.delete_item_tree(item_id);
                return false;
            }
            cont.items.insert(0, item_id);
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
        true
    }

    /// Drop race corpse with bag + equipped + body-slot loot on the death tile (772 only).
    /// Returns the corpse when it landed on the tile (the pack `onDeath` corpse argument).
    ///
    /// C++ reference: `~TCreature` — `crmain.cc:204-290`.
    pub(crate) fn drop_monster_corpse(
        &mut self,
        pos: tfs_rust_common::Position,
        corpse_type: ItemTypeId,
        blood: BloodType,
        inventory: &MonsterInventory,
    ) -> Option<ItemId> {
        let corpse_type = if corpse_type > ItemTypeId(0) {
            corpse_type
        } else {
            GENERIC_CORPSE_TYPE
        };

        let corpse_id = self.items.insert(Item::new(corpse_type, 1));
        self.hydrate_container_if_needed(corpse_id);

        // `LOSE_INVENTORY_ALL`: every body object in slot order, each `Move`d in front
        // (crmain.cc:267-282). A full corpse throws, which ends the loop.
        // 8.6 (`corpse_loot_loose`): no loot bags, the spawn bag's contents lie loose in
        // the corpse (TibiaWiki Updates/8.6) and the empty bag goes away.
        let loose = self.mechanics.profile.corpse_loot_loose;
        let mut moving = true;
        for &slot_item in inventory.equipment.iter().take(10).flatten() {
            let unpack = loose
                && inventory.bag() == Some(slot_item)
                && self
                    .items
                    .get(slot_item)
                    .is_some_and(|i| i.item_type == DEFAULT_MONSTER_BAG_TYPE);
            let contents = if unpack {
                self.hydrate_container_if_needed(slot_item);
                let inside = self
                    .container_registry
                    .get_mut(slot_item)
                    .map_or_else(Vec::new, |c| std::mem::take(&mut c.items));
                self.delete_item_tree(slot_item);
                inside
            } else {
                vec![slot_item]
            };
            // Each goes in front, so the bag's last object goes first to keep its order.
            for item in contents.into_iter().rev() {
                if moving {
                    moving = self.move_body_item_into_corpse(corpse_id, item);
                } else {
                    // Left on the dead body, which goes away with it.
                    self.delete_item_tree(item);
                }
            }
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
                %corpse_type,
                "monster corpse could not be placed on tile"
            );
            return None;
        }
        Some(corpse_id)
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
            self.create_liquid_splash(pos, ITEM_FULLSPLASH.get(), fluid);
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
        if !self.clear_field_for_pool(pos) {
            return;
        }
        // Splash replace lives in `internal_add_item_to_tile` (772 `CreatePool`
        // deletes existing `LIQUIDPOOL` then Create; ladders/TOP are not a block).
        let mut item = Item::new(splash_item_id, fluid_subtype);
        item.set_fluid_type(fluid_subtype);
        let id = self.items.insert(item);
        let clock = self.now_ms();
        let (deadline, replace_with) =
            item_decay_schedule(&self.items_db, ItemTypeId(splash_item_id), clock);
        self.decay.schedule(id, deadline, replace_with);
        if self
            .internal_add_item_to_tile(pos, id, CylinderFlags::NO_LIMIT)
            .is_err()
        {
            self.cancel_item_decay(id);
            self.items.remove(id);
        }
    }

    /// 772 `CreatePool` scan (`operate.c`): walks the `Bottom` objects of the field in order,
    /// deletes the pools and stops at the first object that is not one (`NOROOM`, `false`).
    /// A pool below that object is gone by then. Ground is `BANK`; creatures are not items.
    fn clear_field_for_pool(&mut self, pos: Position) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        let mut pools = Vec::new();
        let mut free = true;
        for iid in body.top_items().iter().chain(body.down_items()).copied() {
            let Some(ty) = self
                .items
                .get(iid)
                .and_then(|it| self.items_db.items.get(&it.item_type))
            else {
                continue;
            };
            if ty.is_splash() {
                pools.push(iid);
            } else if ty.is_create_pool_bottom_blocker() {
                free = false;
                break;
            }
        }
        for iid in pools {
            self.internal_remove_item_from_tile(pos, iid, u16::MAX)
                .log_refused();
        }
        free
    }

    /// The blood or slime pool a physical hit leaves (`crmain.cc:766-773`).
    pub(crate) fn create_blood_pool(&mut self, blood: BloodType, pos: Position) {
        if let Some(fluid) = splash_fluid(blood) {
            self.create_liquid_splash(pos, ITEM_SMALLSPLASH.get(), fluid);
        }
    }
}

pub(crate) fn item_decay_schedule(
    items_db: &tfs_rust_content::items::ItemDatabase,
    server_id: ItemTypeId,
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
#[path = "monster_inventory_tests.rs"]
mod tests;
