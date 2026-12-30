//! PC-1 — Player attack/defend/armor value resolution.
//!
//! Returns **raw unscaled** values — the item/skill number before fight-mode scaling and probe
//! rolls, matching `GetAttackValue`/`GetDefendValue`/`GetArmorStrength` in the C++ reference
//! (which return `WEAPONATTACKVALUE`/`SHIELDDEFENDVALUE`/`ARMORVALUE` before `GetAttackDamage`/
//! `GetDefendDamage`/`Damage(PHYSICAL)` apply mode + probe). The downstream consumers that apply
//! era-tunable multipliers already exist in `combat::math` and read from `MechanicsProfile` /
//! `data/formulas/772.lua` (`apply_attack_mode`, `apply_defense_mode`, `probe_value`,
//! `armor_reduction`). PC-1 adds no new `772.lua` keys and hardcodes no fight-mode multipliers or
//! probe constants.
//!
//! C++ reference (mechanics, `tibia-game-master/src/crcombat.cc`):
//! - `TCombat::GetAttackValue` — `:164-189`.
//! - `TCombat::GetDefendValue` — `:191-218`.
//! - `TCombat::GetArmorStrength` — `:286-307`.
//! - `WeaponTypeToSkill` — `:150-162`.
//! - `TCombat::GetWeapon` (hand-slot scan) — `:36-102`.
//! - `TCombat::GetAmmo` (ammo resolution) — `:104-126`.
//!
//! C++ reference (race data): `runtime/mon/human.mon` `Attack=7`, `Defend=5`, `Armor=0`.

use crate::creature::{CreatureKind, PlayerSkills};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::inventory::{
    PLAYER_INVENTORY_SLOT_FIRST, PLAYER_INVENTORY_SLOT_LAST, WEAPON_AMMO, WEAPON_AXE, WEAPON_CLUB,
    WEAPON_DISTANCE, WEAPON_SHIELD, WEAPON_SWORD, item_counts_as_armor_at_slot,
};
use tfs_rust_common::enums::CombatType;

/// Skill index used by `ProbeValue` — C++ `SKILL_*` (`enums.hh:555-566`).
///
/// Maps 1:1 to `WeaponTypeToSkill` (`crcombat.cc:150-162`): `WEAPON_NONE`→`Fist`,
/// `WEAPON_SWORD`→`Sword`, `WEAPON_CLUB`→`Club`, `WEAPON_AXE`→`Axe`,
/// `WEAPON_SHIELD`→`Shielding`, `WEAPON_AMMO`/`WEAPON_THROW`→`Distance`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillNr {
    Fist,
    Club,
    Sword,
    Axe,
    Distance,
    Shielding,
    /// Not used by weapon resolution; used by skill-tries / death loss (PC-5).
    Fishing,
}

impl SkillNr {
    /// TFS `skills_t` id (`enums.h` `SKILL_FIST`…`SKILL_FISHING`) → [`SkillNr`].
    /// `SKILL_MAGLEVEL` / `SKILL_LEVEL` are not combat-skill indices (`None`).
    pub fn from_tfs_skill_id(id: i32) -> Option<Self> {
        match id {
            0 => Some(Self::Fist),
            1 => Some(Self::Club),
            2 => Some(Self::Sword),
            3 => Some(Self::Axe),
            4 => Some(Self::Distance),
            5 => Some(Self::Shielding),
            6 => Some(Self::Fishing),
            _ => None,
        }
    }

    /// C++ `WeaponTypeToSkill` — `crcombat.cc:150-162`.
    pub fn from_weapon_type(weapon_type: u8) -> Self {
        match weapon_type {
            WEAPON_SWORD => Self::Sword,
            WEAPON_CLUB => Self::Club,
            WEAPON_AXE => Self::Axe,
            WEAPON_SHIELD => Self::Shielding,
            // `WEAPON_AMMO` falls through to `Distance` (`crcombat.cc:158-159`).
            WEAPON_DISTANCE | WEAPON_AMMO => Self::Distance,
            // `WEAPON_NONE`, `WEAPON_WAND` → `SKILL_FIST` (`crcombat.cc:153,179-181`).
            _ => Self::Fist,
        }
    }

    /// Resolve to the player's current skill level — C++ `Master->Skills[SkillNr]`.
    pub fn level(self, skills: &PlayerSkills) -> i32 {
        match self {
            Self::Fist => skills.fist,
            Self::Club => skills.club,
            Self::Sword => skills.sword,
            Self::Axe => skills.axe,
            Self::Distance => skills.dist,
            Self::Shielding => skills.shielding,
            Self::Fishing => skills.fishing,
        }
    }

    /// 772 `getSkillName` — `tools.cpp:764-796` (used in "You advanced in …").
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Fist => "fist fighting",
            Self::Club => "club fighting",
            Self::Sword => "sword fighting",
            Self::Axe => "axe fighting",
            Self::Distance => "distance fighting",
            Self::Shielding => "shielding",
            Self::Fishing => "fishing",
        }
    }

    /// All combat skills that take death try-loss (fist..fishing).
    pub const COMBAT_ALL: [Self; 7] = [
        Self::Fist,
        Self::Club,
        Self::Sword,
        Self::Axe,
        Self::Distance,
        Self::Shielding,
        Self::Fishing,
    ];
}

/// Per-hand-slot weapon categorization — mirrors C++ `GetWeapon` flag checks (`crcombat.cc:78-100`).
#[derive(Debug, Clone, Copy)]
pub(crate) enum HandWeapon {
    /// `SHIELD` flag → `this->Shield`.
    Shield,
    /// `WEAPON` flag → `this->Close`.
    Close,
    /// `BOW` flag → `this->Missile` (distance weapon requiring ammo).
    Missile,
    /// `THROW` flag → `this->Throw` (distance weapon without ammo).
    Throw,
    /// `WAND` flag → `this->Wand`.
    Wand,
}

pub(crate) fn classify_weapon(weapon_type: u8, ammo_type: u8) -> Option<HandWeapon> {
    match weapon_type {
        WEAPON_SHIELD => Some(HandWeapon::Shield),
        WEAPON_SWORD | WEAPON_CLUB | WEAPON_AXE => Some(HandWeapon::Close),
        WEAPON_DISTANCE => {
            if ammo_type != 0 {
                Some(HandWeapon::Missile)
            } else {
                Some(HandWeapon::Throw)
            }
        }
        // `WEAPON_WAND` — wands aren't wired in `ItemType` yet (§0.7); classified here for parity.
        _ if weapon_type == crate::inventory::WEAPON_WAND => Some(HandWeapon::Wand),
        _ => None,
    }
}

/// 772 `TCombat` weapon fields — `crcombat.cc:19-25`, filled by `GetWeapon` (`:36-102`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CombatWeapons {
    pub shield: Option<crate::ids::ItemId>,
    pub close: Option<crate::ids::ItemId>,
    pub missile: Option<crate::ids::ItemId>,
    pub throw_: Option<crate::ids::ItemId>,
    pub wand: Option<crate::ids::ItemId>,
    pub ammo: Option<crate::ids::ItemId>,
    /// `true` until a WEAPON/BOW/THROW/WAND clears it — SHIELD never clears Fist.
    pub fist: bool,
}

impl Default for CombatWeapons {
    fn default() -> Self {
        Self {
            shield: None,
            close: None,
            missile: None,
            throw_: None,
            wand: None,
            ammo: None,
            fist: true,
        }
    }
}

impl GameWorld {
    /// 772 `TCombat::GetAttackValue` — `crcombat.cc:164-189`.
    ///
    /// Priority: `Close` → `Missile` (ammo attack) → `Throw` → `Wand` (0) → fist race attack.
    /// Returns `(max_value, SkillNr)` — the raw unscaled attack value and its skill index.
    pub fn player_get_attack_value(&self, cid: CreatureId) -> (i32, SkillNr) {
        let fist_attack = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.fist_attack,
            _ => return (0, SkillNr::Fist),
        };

        let weapons = self.player_resolve_combat_weapons(cid);

        if let Some(iid) = weapons.close {
            let Some(item) = self.items.get(iid) else {
                return (fist_attack, SkillNr::Fist);
            };
            let Some(it) = self.items_db.items.get(&item.item_type) else {
                return (fist_attack, SkillNr::Fist);
            };
            let attack = self.player_under_level_attack(cid, &[Some(iid)], it.attack);
            return (attack, SkillNr::from_weapon_type(it.weapon_type));
        }
        if weapons.missile.is_some() {
            // Bow without ammo: attack 0, still `WEAPON_AMMO` → Distance (`crcombat.cc:171-174`).
            let attack = weapons
                .ammo
                .and_then(|aid| self.items.get(aid))
                .and_then(|i| self.items_db.items.get(&i.item_type))
                .map_or(0, |it| it.attack);
            let attack =
                self.player_under_level_attack(cid, &[weapons.missile, weapons.ammo], attack);
            return (attack, SkillNr::Distance);
        }
        if let Some(iid) = weapons.throw_ {
            let Some(item) = self.items.get(iid) else {
                return (fist_attack, SkillNr::Fist);
            };
            let Some(it) = self.items_db.items.get(&item.item_type) else {
                return (fist_attack, SkillNr::Fist);
            };
            let attack = self.player_under_level_attack(cid, &[Some(iid)], it.attack);
            return (attack, SkillNr::Distance);
        }
        if weapons.wand.is_some() {
            // Wand attack value is 0; skill maps via `WEAPON_NONE` → Fist (`crcombat.cc:180-181`).
            return (0, SkillNr::Fist);
        }
        (fist_attack, SkillNr::Fist)
    }

    /// 8.0 weapon level requirements (`weapon_under_level_percent`): `attack` scaled down
    /// when the player is below the required level of any of `items` (a weapon and its
    /// ammunition). News 536: "your attack value will decrease". Unchanged before 8.0, where
    /// such a weapon is not used at all ([`Self::combat_weapon_passes_restrict_gates`]).
    pub(crate) fn player_under_level_attack(
        &self,
        cid: CreatureId,
        items: &[Option<crate::ids::ItemId>],
        attack: i32,
    ) -> i32 {
        let percent = self.mechanics.profile.weapon_under_level_percent;
        if percent == 0 {
            return attack;
        }
        let Some(CreatureKind::Player(p)) = self.creatures.get(cid) else {
            return attack;
        };
        let level = p.level.max(0) as u32;
        let under = items.iter().flatten().any(|&iid| {
            self.items
                .get(iid)
                .and_then(|i| self.items_db.items.get(&i.item_type))
                .is_some_and(|it| level < it.min_req_level)
        });
        if under {
            attack * i32::from(percent) / 100
        } else {
            attack
        }
    }

    /// 772 `TCombat::GetDefendValue` — `crcombat.cc:191-218`.
    ///
    /// Priority: `Shield` → `Close` → `Throw` → `Missile`(0) → fist race defend.
    pub fn player_get_defend_value(&self, cid: CreatureId) -> (i32, SkillNr) {
        let (value, skill) = self.player_get_defend_value_base(cid);
        (value + self.player_weapon_extra_defense(cid), skill)
    }

    /// Weapon extra defense ("Def: 20 +1"), added to whichever defend value is used
    /// (TFS 8.60 `Player::getDefense`). 0 before 8.0 (`weapon_extra_defense`, news 536).
    fn player_weapon_extra_defense(&self, cid: CreatureId) -> i32 {
        if !self.mechanics.profile.weapon_extra_defense {
            return 0;
        }
        let weapons = self.player_resolve_combat_weapons(cid);
        weapons
            .close
            .or(weapons.throw_)
            .and_then(|iid| self.items.get(iid))
            .and_then(|item| {
                let it = self.items_db.items.get(&item.item_type)?;
                Some(
                    item.attributes
                        .as_ref()
                        .and_then(|a| a.get_extra_defense())
                        .unwrap_or(it.extra_defense),
                )
            })
            .unwrap_or(0)
    }

    /// 8.1 elemental melee weapon: `(element, element attack value)` of the wielded close
    /// weapon, or `None` (no element, or before 8.1: `weapon_element_damage`).
    pub(crate) fn player_weapon_element(&self, cid: CreatureId) -> Option<(CombatType, i32)> {
        if !self.mechanics.profile.weapon_element_damage {
            return None;
        }
        let iid = self.player_resolve_combat_weapons(cid).close?;
        let it = self.items_db.items.get(&self.items.get(iid)?.item_type)?;
        let element = it.abilities.element_type?;
        let damage = i32::from(it.abilities.element_damage);
        let damage = self.player_under_level_attack(cid, &[Some(iid)], damage);
        (damage > 0).then_some((element, damage))
    }

    fn player_get_defend_value_base(&self, cid: CreatureId) -> (i32, SkillNr) {
        let fist_defense = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.fist_defense,
            _ => return (0, SkillNr::Fist),
        };

        let weapons = self.player_resolve_combat_weapons(cid);

        if let Some(iid) = weapons.shield {
            let def = self
                .items
                .get(iid)
                .and_then(|i| self.items_db.items.get(&i.item_type))
                .map_or(0, |it| it.defense);
            return (def, SkillNr::Shielding);
        }
        if let Some(iid) = weapons.close {
            let Some(item) = self.items.get(iid) else {
                return (fist_defense, SkillNr::Fist);
            };
            let Some(it) = self.items_db.items.get(&item.item_type) else {
                return (fist_defense, SkillNr::Fist);
            };
            return (it.defense, SkillNr::from_weapon_type(it.weapon_type));
        }
        if let Some(iid) = weapons.throw_ {
            let def = self
                .items
                .get(iid)
                .and_then(|i| self.items_db.items.get(&i.item_type))
                .map_or(0, |it| it.defense);
            return (def, SkillNr::Distance);
        }
        if weapons.missile.is_some() {
            return (0, SkillNr::Distance);
        }
        (fist_defense, SkillNr::Fist)
    }

    /// 772 `TCombat::GetArmorStrength` — `crcombat.cc:286-307`.
    ///
    /// Sums `ARMORVALUE` of equipped CLOTHES+ARMOR at correct `BODYPOSITION`, adds
    /// `RaceData[Race].Armor`, and returns the **raw** sum (the `(A/2)+rand%(A/2)` randomization
    /// is applied by `combat::math::armor_reduction`, the downstream consumer).
    pub fn player_get_armor_strength(&self, cid: CreatureId) -> i32 {
        match self.creatures.get(cid) {
            Some(CreatureKind::Player(_)) => (),
            _ => return 0,
        };

        let mut armor = 0i32;
        for slot in PLAYER_INVENTORY_SLOT_FIRST..=PLAYER_INVENTORY_SLOT_LAST {
            let Some(iid) = self.get_player_inventory_item(cid, slot) else {
                continue;
            };
            let Some(item) = self.items.get(iid) else {
                continue;
            };
            let Some(it) = self.items_db.items.get(&item.item_type) else {
                continue;
            };
            // C++ checks `CLOTHES` + `ARMOR` flags + `BODYPOSITION == Position` (`crcombat.cc:295-297`).
            if item_counts_as_armor_at_slot(it, slot) {
                armor += it.armor;
            }
        }

        // `RaceData[human].Armor = 0` (`human.mon:15`).
        armor
    }

    /// 772 `TCombat::GetDistance` — `crcombat.cc:309-319`.
    ///
    /// Categorical weapon distance: Close/Fist → 1, Throw → 2, Missile/Wand → 3.
    /// Item `shoot_range` is **not** returned here — use [`Self::player_weapon_max_range`].
    pub fn player_weapon_distance(&self, cid: CreatureId) -> i32 {
        let w = self.player_get_combat_weapons(cid);
        if w.close.is_some() || w.fist {
            1
        } else if w.throw_.is_some() {
            2
        } else if w.missile.is_some() || w.wand.is_some() {
            3
        } else {
            0
        }
    }

    /// Per-weapon max range for in-strike `TARGETOUTOFRANGE` (`BOWRANGE` / `THROWRANGE` /
    /// per-type `WANDRANGE` from `items.xml` `range` → `ItemType.shoot_range`).
    /// Not used at Attack() arm time — that uses categorical distance + viewport.
    pub fn player_weapon_max_range(&self, cid: CreatureId) -> i32 {
        let w = self.player_get_combat_weapons(cid);
        // Same lookup for bows, throws, and wands (`crcombat.cc:706,762,775`).
        if let Some(iid) = w.missile.or(w.throw_).or(w.wand) {
            return self.item_shoot_range(iid);
        }
        1
    }

    /// `BOWRANGE` / `THROWRANGE` / `WANDRANGE` of one weapon.
    pub(crate) fn item_shoot_range(&self, iid: crate::ids::ItemId) -> i32 {
        self.items
            .get(iid)
            .and_then(|i| self.items_db.items.get(&i.item_type))
            .map_or(1, |it| it.shoot_range.max(1))
    }

    /// Deprecated name for categorical distance — prefer [`Self::player_weapon_distance`].
    /// Call sites that meant item range should migrate to [`Self::player_weapon_max_range`].
    pub fn player_weapon_range(&self, cid: CreatureId) -> i32 {
        self.player_weapon_distance(cid)
    }
}

#[cfg(test)]
#[path = "values_tests.rs"]
mod tests;
