//! 7.72 support spells whose handlers can refuse a cast before `CheckMana`
//! (`magic.cc` `CastSpell` arms 9, 20, 38, 76, 81, 92, 94).
//!
//! In 7.72 every spell handler throws its own checks first and only then calls
//! `CheckMana`, which spends the mana and sets the exhaustion. A refused cast therefore
//! spends nothing, is not exhausted, and the words are not said (`CheckForSpell` returns
//! a negative type, so `Talk` drops the text). The TFS-style scripts for these spells ran
//! their checks inside `onCastSpell`, after Rust had already spent the mana, so a refused
//! cast cost mana and exhausted the caster.
//!
//! [`GameWorld::support_precheck_772`] runs the pre-`CheckMana` part of each handler:
//!
//! - Summon Creature (`SummonCreature`): race name, `GetRaceNoSummon`, more than one
//!   summon (`TOOMANYSLAVES`), `SearchSummonField(…, 2)` (`NOROOM`); the mana is the race's
//!   summon cost, not the spell's.
//! - Find Person (`FindPerson`): `IdentifyPlayer` (`PLAYERNOTONLINE` / `NAMEAMBIGUOUS`).
//! - Creature Illusion (`CreatureIllusion`): race name, `GetRaceNoIllusion`.
//! - Magic Rope (`MagicRope`): `ROPESPOT` on the caster's tile.
//! - Levitate (`MagicClimbing`): the climb target, see [`GameWorld::levitate_target_772`].
//! - Enchant Staff (`EnchantObject`): a staff in the right hand, else the left (`MAGICITEM`).
//! - Wild Growth (`CreateField(cr, …, 5)`): PZ, `FieldPossible`, `ThrowPossible`.
//! - Poison Storm (`MassCombat`, arm 56): `CheckAffectedPlayers`.
//! - Undead Legion (`MassRaiseDead`, arm 85): nothing before `CheckMana`.
//!
//! Summon Creature, Creature Illusion, Magic Rope, Levitate, Cancel Invisibility, Poison
//! Storm and Undead Legion then
//! run natively in [`GameWorld::cast_support_spell_772`]; the others keep their scripts.

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::{CombatType, Direction, ZoneType};

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::inventory::InventorySlot;
use crate::return_value::ReturnValue;
use crate::rune::combat_772::CombatRune;

/// `GetNewObjectType(90, 25)`, the staff Enchant Staff changes.
const STAFF: ItemTypeId = ItemTypeId(3289);
/// `EFFECT_TELEPORT`: `GraphicalEffect(x, y, z, 11)` after a rope or levitate move.
const EFFECT_TELEPORT: u8 = 11;
/// `CreatureIllusion(cr, …, 200)`: the illusion lasts 200 rounds.
const ILLUSION_SECONDS: i32 = 200;
/// `GraphicalEffect(cr, 13)` after a summon or an illusion.
const EFFECT_MAGIC_BLUE: u8 = 13;
/// `EFFECT_POISON` (wire 9), Poison Storm's circle effect.
const EFFECT_POISON_STORM: u8 = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Support {
    Summon,
    FindPerson,
    Illusion,
    Rope,
    Levitate,
    Enchant,
    WildGrowth,
    CancelInvisibility,
    PoisonStorm,
    UndeadLegion,
}

fn support_spell(words: &str) -> Option<Support> {
    let key: String = words
        .chars()
        .filter(|c| !matches!(c, ',' | ' '))
        .collect::<String>()
        .to_ascii_lowercase();
    Some(match key.as_str() {
        "utevores" => Support::Summon,
        "exiva" => Support::FindPerson,
        "utevoresina" => Support::Illusion,
        "exanitera" => Support::Rope,
        "exanihur" => Support::Levitate,
        "exetavis" => Support::Enchant,
        "exevogravvita" => Support::WildGrowth,
        "exanaina" => Support::CancelInvisibility,
        "exevogranmaspox" => Support::PoisonStorm,
        "exanamasmort" => Support::UndeadLegion,
        _ => return None,
    })
}

/// What the pre-`CheckMana` part of a support spell found.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SupportPrep772 {
    /// Mana `CheckMana` takes instead of the spell's (the summon cost).
    pub mana: Option<u32>,
    /// The handler runs natively after `CheckMana`; the script is skipped.
    pub native: bool,
    /// Where the summon or the climb goes.
    dest: Option<Position>,
}

impl SupportPrep772 {
    /// A prep that only sets the mana `CheckMana` takes (the 8.4 party spells).
    pub(crate) fn with_mana(mana: u32) -> Self {
        Self {
            mana: Some(mana),
            ..Default::default()
        }
    }
}

fn step(pos: Position, dir: Direction) -> Option<Position> {
    let (dx, dy) = match dir {
        Direction::North => (0, -1),
        Direction::East => (1, 0),
        Direction::South => (0, 1),
        Direction::West => (-1, 0),
        // `MagicClimbing` and `CreateField` switch on the four main directions only.
        Direction::SouthWest
        | Direction::SouthEast
        | Direction::NorthWest
        | Direction::NorthEast => (0, 0),
    };
    let x = u16::try_from(i32::from(pos.x) + dx).ok()?;
    let y = u16::try_from(i32::from(pos.y) + dy).ok()?;
    Some(Position::new(x, y, pos.z))
}

impl GameWorld {
    /// The pre-`CheckMana` checks of a support spell. `None` when `words` is not one of
    /// them; `Some(Err)` is the result 7.72 throws.
    pub(crate) fn support_precheck_772(
        &self,
        words: &str,
        actor: CreatureId,
        param: &str,
    ) -> Option<Result<SupportPrep772, ReturnValue>> {
        let kind = support_spell(words)?;
        let (pos, dir) = match self.creatures.get(actor) {
            Some(k) => (k.position(), k.base().direction),
            None => return Some(Err(ReturnValue::NotPossible)),
        };
        let param = param.trim().trim_matches('"').trim();
        Some(match kind {
            Support::Summon => self.summon_precheck_772(actor, pos, param),
            // From the summer 2007 update the mana goes even when the name is not online;
            // the script then says so.
            Support::FindPerson if self.mechanics.profile.spell_rules_2007 => {
                Ok(SupportPrep772::default())
            }
            Support::FindPerson => self
                .identify_player_772(param)
                .map(|_| SupportPrep772::default()),
            Support::Illusion => match self.monsters_db.get_by_name(param) {
                None => Err(ReturnValue::CreatureNameDoesNotExist),
                Some(m) if !m.flags.illusionable => Err(ReturnValue::NotPossible),
                Some(_) => Ok(SupportPrep772 {
                    native: true,
                    ..Default::default()
                }),
            },
            Support::Rope => {
                if self.coordinate_rope_spot_772(pos) {
                    let dest = Position::new(pos.x, pos.y.saturating_add(1), pos.z.wrapping_sub(1));
                    Ok(SupportPrep772 {
                        native: true,
                        dest: Some(dest),
                        ..Default::default()
                    })
                } else {
                    Err(ReturnValue::NotPossible)
                }
            }
            Support::Levitate => self
                .levitate_target_772(actor, pos, dir, param)
                .map(|dest| SupportPrep772 {
                    native: true,
                    dest: Some(dest),
                    ..Default::default()
                }),
            Support::Enchant => {
                let has_staff = |slot: InventorySlot| {
                    self.get_player_inventory_item(actor, slot as u8)
                        .and_then(|iid| self.items.get(iid))
                        .is_some_and(|item| item.item_type == STAFF)
                };
                if has_staff(InventorySlot::Right) || has_staff(InventorySlot::Left) {
                    Ok(SupportPrep772::default())
                } else {
                    Err(ReturnValue::YouNeedAMagicItemToCastSpell)
                }
            }
            // `CancelInvisibility` targets the caster's own tile: `ThrowPossible` holds.
            Support::CancelInvisibility => Ok(SupportPrep772 {
                native: true,
                ..Default::default()
            }),
            // `MassRaiseDead` on the caster's field: `ThrowPossible` holds.
            Support::UndeadLegion => Ok(SupportPrep772 {
                native: true,
                ..Default::default()
            }),
            // `MassCombat` (`magic.c`): `CheckAffectedPlayers` throws before `CheckMana`;
            // the caster's own field always passes `ThrowPossible`.
            Support::PoisonStorm => {
                if self.check_affected_players(actor, pos) {
                    Ok(SupportPrep772 {
                        native: true,
                        ..Default::default()
                    })
                } else {
                    Err(ReturnValue::TurnSecureModeToAttackUnmarkedPlayers)
                }
            }
            Support::WildGrowth => {
                let target = step(pos, dir).unwrap_or(pos);
                let in_pz = self
                    .map
                    .get_tile(target)
                    .is_some_and(|t| t.body().zone == ZoneType::Protection);
                if in_pz && self.creatures.player(actor).is_some() {
                    Err(ReturnValue::ActionNotPermittedInProtectionZone)
                } else if !self.field_possible_772(target, true) {
                    Err(ReturnValue::NotEnoughRoom)
                } else if !self.map.throw_possible(pos, target, 0) {
                    Err(ReturnValue::CannotThrow)
                } else {
                    Ok(SupportPrep772::default())
                }
            }
        })
    }

    /// `SummonCreature(cr, Mana, RaceName, false)` up to `CheckMana`.
    fn summon_precheck_772(
        &self,
        actor: CreatureId,
        pos: Position,
        race: &str,
    ) -> Result<SupportPrep772, ReturnValue> {
        let Some(mtype) = self.monsters_db.get_by_name(race) else {
            return Err(ReturnValue::CreatureNameDoesNotExist);
        };
        let can_summon_all =
            self.player_has_flag(actor, crate::player::flags::PLAYER_FLAG_CAN_SUMMON_ALL);
        if !can_summon_all && !mtype.flags.summonable {
            return Err(ReturnValue::NotPossible);
        }
        let summons = self
            .creatures
            .iter()
            .filter(|(_, k)| k.base().master == Some(actor))
            .count();
        if !can_summon_all && summons > 1 {
            return Err(ReturnValue::CannotControlMoreCreatures);
        }
        // `SearchSummonField` draws its tie-breaks whether or not the cast goes on.
        let Some(dest) = self.search_summon_field(pos, 2) else {
            return Err(ReturnValue::NotEnoughRoom);
        };
        Ok(SupportPrep772 {
            mana: Some(mtype.mana_cost),
            native: true,
            dest: Some(dest),
        })
    }

    /// `MagicClimbing` (`magic.cc`): the tile in the look direction, a floor up or down.
    ///
    /// Up: nothing may be above the caster (`BANK` or `UNPASS` at `z - 1`) and the caster
    /// must be able to stand on the target a floor up. Down: the tile ahead must be open
    /// (no `BANK`, no `UNPASS`) and the caster able to stand on the tile below it.
    fn levitate_target_772(
        &self,
        actor: CreatureId,
        pos: Position,
        dir: Direction,
        param: &str,
    ) -> Result<Position, ReturnValue> {
        let ahead = step(pos, dir).unwrap_or(pos);
        let dest = if pos.z > 0 && param.eq_ignore_ascii_case("up") {
            let above = Position::new(pos.x, pos.y, pos.z - 1);
            let dest = Position::new(ahead.x, ahead.y, pos.z - 1);
            if self.coordinate_bank_772(above) || self.coordinate_unpass_772(above) {
                return Err(ReturnValue::NotPossible);
            }
            dest
        } else if pos.z < 15 && param.eq_ignore_ascii_case("down") {
            let dest = Position::new(ahead.x, ahead.y, pos.z + 1);
            if self.coordinate_bank_772(ahead) || self.coordinate_unpass_772(ahead) {
                return Err(ReturnValue::NotPossible);
            }
            dest
        } else {
            return Err(ReturnValue::NotPossible);
        };
        // `cr->MovePossible(dx, dy, dz, Execute = true, Jump = true)`.
        let possible = match self.creatures.get(actor) {
            Some(CreatureKind::Player(_)) => {
                self.player_move_possible_push(actor, dest, pos, true)?
            }
            _ => self.base_move_possible(dest, true),
        };
        if possible {
            Ok(dest)
        } else {
            Err(ReturnValue::NotPossible)
        }
    }

    /// `CancelInvisibility(cr, cr, …, 4)` after `CheckMana`: rings 1 to 4 around the
    /// caster, skipping tiles out of sight or in a protection zone. Each invisible creature
    /// gets `SetTimer(SKILL_ILLUSION, 0, …)`, which announces its (still invisible) outfit;
    /// `Get()` is then 0, so `Outfit = OrgOutfit` is announced and nearby creatures are
    /// notified. A tile shows `EFFECT_MAGIC_BLUE` unless its creature kept an illusion,
    /// which `Get() == 0` rules out.
    fn cancel_invisibility_772(&mut self, center: Position) {
        let no_pvp = self.settings.pvp.world_type == tfs_rust_common::WorldType::NoPvp;
        for ring in crate::combat::circles::DISC_RINGS.iter().take(5).skip(1) {
            for &(dx, dy) in *ring {
                let (Ok(x), Ok(y)) = (
                    u16::try_from(i32::from(center.x) + dx),
                    u16::try_from(i32::from(center.y) + dy),
                ) else {
                    continue;
                };
                let tile = Position::new(x, y, center.z);
                // A square without a floor shows the effect as well.
                if self.tile_in_protection_zone(tile) || !self.map.throw_possible(center, tile, 0) {
                    continue;
                }
                let creatures: Vec<CreatureId> = self
                    .map
                    .get_tile(tile)
                    .map_or_default(|t| t.body().creatures().to_vec());
                for cid in creatures {
                    let invisible = self.creatures.get(cid).is_some_and(|k| {
                        k.base()
                            .active_conditions
                            .iter()
                            .any(|c| c.ctype == tfs_rust_common::enums::ConditionType::Invisible)
                    });
                    if !invisible || (no_pvp && self.creature_is_peaceful_772(cid)) {
                        continue;
                    }
                    if let Some(k) = self.creatures.get_mut(cid) {
                        k.base_mut()
                            .active_conditions
                            .retain(|c| !crate::monster::illusion::is_illusion_condition(c));
                    }
                    self.announce_player_change_visible(cid, false);
                    self.restore_illusion_outfit(cid);
                }
                self.broadcast_magic_effect(tile, EFFECT_MAGIC_BLUE);
            }
        }
    }

    /// `TCreature::IsPeaceful`: players, NPCs and a player's summons.
    /// `MassRaiseDead(cr, cr, …, 4)` (`magic.c`, arm 85) after `CheckMana`: ring by ring,
    /// each field the centre can throw to gets effect 13, then each human corpse on it
    /// (`CORPSETYPE` 1) with a free field next to it becomes a skeleton serving the caster,
    /// created without the energy effect.
    fn mass_raise_dead_772(&mut self, actor: CreatureId, center: Position) {
        let master_is_player = self.creatures.player(actor).is_some();
        for ring in crate::combat::circles::DISC_RINGS.iter().take(5) {
            for &(dx, dy) in *ring {
                let (Ok(x), Ok(y)) = (
                    u16::try_from(i32::from(center.x) + dx),
                    u16::try_from(i32::from(center.y) + dy),
                ) else {
                    continue;
                };
                let field = Position::new(x, y, center.z);
                if !self.map.throw_possible(center, field, 0) {
                    continue;
                }
                self.broadcast_magic_effect(field, EFFECT_MAGIC_BLUE);
                let items: Vec<_> = self
                    .map
                    .get_tile(field)
                    .map_or_default(|t| t.body().script_stack_item_ids().collect());
                for corpse in items {
                    let human = self
                        .items
                        .get(corpse)
                        .and_then(|i| self.corpse_type_772(i.item_type))
                        == Some(1);
                    if !human {
                        continue;
                    }
                    let spot = match self.search_free_field(field, 1) {
                        Some(p) if !self.tile_in_protection_zone(p) => p,
                        _ => continue,
                    };
                    let _ = self.remove_item_count(corpse, -1);
                    // `CreateMonster(33, …, false)`: its own `SearchFreeField(…, 2)`.
                    let place_at = self.search_free_field(spot, 2).unwrap_or(spot);
                    let _ = self.monster_create_summon_772(
                        actor,
                        master_is_player,
                        "skeleton",
                        false,
                        place_at,
                    );
                }
            }
        }
    }

    fn creature_is_peaceful_772(&self, cid: CreatureId) -> bool {
        match self.creatures.get(cid) {
            Some(CreatureKind::Player(_) | CreatureKind::Npc(_)) => true,
            Some(k) => k.base().master_is_player,
            None => false,
        }
    }

    /// `CoordinateFlag(x, y, z, BANK)`: some object on the tile is a bank.
    fn coordinate_bank_772(&self, pos: Position) -> bool {
        self.map.get_tile(pos).is_some_and(|tile| {
            tile.body()
                .ground
                .is_some_and(|g| self.items_db.is_terrain_bank(g))
        })
    }

    /// `CoordinateFlag(x, y, z, UNPASS)`: some object on the tile, a creature included, is
    /// unpassable.
    fn coordinate_unpass_772(&self, pos: Position) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        if !body.creatures().is_empty() {
            return true;
        }
        if body.ground.is_some_and(|g| self.items_db.is_unpassable(g)) {
            return true;
        }
        body.down_items()
            .iter()
            .chain(body.top_items().iter())
            .any(|&iid| {
                self.items
                    .get(iid)
                    .is_some_and(|it| self.items_db.is_unpassable(it.item_type))
            })
    }

    /// `CoordinateFlag(x, y, z, ROPESPOT)`.
    fn coordinate_rope_spot_772(&self, pos: Position) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        let rope = |type_id: ItemTypeId| self.tool_ids.rope_spots.contains(&type_id.get());
        body.ground.is_some_and(rope)
            || body
                .down_items()
                .iter()
                .chain(body.top_items().iter())
                .any(|&iid| self.items.get(iid).is_some_and(|it| rope(it.item_type)))
    }

    /// The part of a native support spell after `CheckMana`. `None` when the prep says the
    /// script runs instead.
    pub(crate) fn cast_support_spell_772(
        &mut self,
        words: &str,
        actor: CreatureId,
        param: &str,
        prep: SupportPrep772,
    ) -> Option<bool> {
        if !prep.native {
            return None;
        }
        let kind = support_spell(words)?;
        let from = self.creatures.get(actor).map(|k| k.position())?;
        match kind {
            Support::Illusion => {
                // `CreatureIllusion`: `if (Skills[SKILL_ILLUSION]->Get() == 0)` sets
                // `Outfit = GetRaceOutfit(Race)` and `SetTimer(SKILL_ILLUSION, 1, 200, 200)`.
                // `SetTimer` never touches `Act`, so `Get()` is 0 and a recast replaces a
                // running illusion; `GraphicalEffect(cr, 13)` follows.
                let race = param.trim().trim_matches('"').trim();
                let outfit = self.monsters_db.get_by_name(race).map(|m| {
                    let color = |v: i32| u8::try_from(v.clamp(0, 255)).unwrap_or(0);
                    crate::monster::illusion::IllusionOutfit {
                        look_type: m.outfit.look_type,
                        look_head: color(m.outfit.look_head),
                        look_body: color(m.outfit.look_body),
                        look_legs: color(m.outfit.look_legs),
                        look_feet: color(m.outfit.look_feet),
                        look_type_ex: u16::try_from(m.outfit.look_type_ex.max(0)).unwrap_or(0),
                    }
                });
                if let Some(outfit) = outfit {
                    self.outfit_impact_handle_creature(actor, Some(outfit), ILLUSION_SECONDS);
                }
                self.broadcast_magic_effect(from, EFFECT_MAGIC_BLUE);
                return Some(true);
            }
            Support::CancelInvisibility => {
                self.cancel_invisibility_772(from);
                return Some(true);
            }
            Support::UndeadLegion => {
                self.mass_raise_dead_772(actor, from);
                return Some(true);
            }
            Support::PoisonStorm => {
                // `case 56`: `ComputeDamage(cr, 56, 200, 50)` then `MassCombat(cr, cr, ...,
                // Damage, EFFECT 9, radius 8, DAMAGE_POISON, no animation)`: every
                // creature in the circle gets the rolled poison strength.
                let storm = CombatRune {
                    base: 200,
                    variation: 50,
                    min_multiplier: false,
                    radius: Some(8),
                    effect: EFFECT_POISON_STORM,
                    animation: 0,
                    damage_type: CombatType::PoisonPeriodic,
                };
                let damage = self.rune_compute_damage(actor, storm);
                self.rune_circle_shape(actor, from, from, storm, damage);
                return Some(true);
            }
            _ => {}
        }
        let dest = prep.dest?;
        match kind {
            Support::Summon => {
                // `CreateMonster(Race, x, y, z, 0, cr->ID, true)`, then the caster's effect.
                let race = param.trim().trim_matches('"').trim();
                let place_at = self.search_free_field(dest, 2).unwrap_or(dest);
                let summoned = self.monster_create_summon_at(actor, true, race, true, place_at);
                self.broadcast_magic_effect(from, EFFECT_MAGIC_BLUE);
                Some(summoned.is_some())
            }
            Support::Rope | Support::Levitate => {
                // `Move(0, Obj, GetMapContainer(dest), -1, false, NONE)`, then the effect on
                // the tile left behind.
                self.move_creature_772(actor, dest);
                self.broadcast_magic_effect(from, EFFECT_TELEPORT);
                Some(true)
            }
            _ => None,
        }
    }
}
