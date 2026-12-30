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
//! [`GameWorld::spoken_rule_precheck`] runs the pre-`CheckMana` part of each handler:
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
//! Which of them a spell runs, and with what numbers, is the `spell:rule(...)` of its file
//! (`docs/SPELLS.md`). [`GameWorld::cast_spoken_rule`] then does the rest; Find Person, Enchant
//! Staff and Wild Growth leave it to the file's `onCastSpell`.

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::{Direction, ZoneType};
use tfs_rust_content::spell_rule::SpellRule;

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::inventory::InventorySlot;
use crate::return_value::ReturnValue;

/// `GetNewObjectType(90, 25)`, the staff Enchant Staff changes.
const STAFF: ItemTypeId = ItemTypeId(3289);
/// `EFFECT_TELEPORT`: `GraphicalEffect(x, y, z, 11)` after a rope or levitate move.
const EFFECT_BLOCK_HIT: u8 = 4;
const EFFECT_TELEPORT: u8 = 11;
/// `GraphicalEffect(cr, 13)` after a summon or an illusion.
const EFFECT_MAGIC_BLUE: u8 = 13;

/// What the pre-`CheckMana` part of a support spell found.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SupportPrep772 {
    /// Mana `CheckMana` takes instead of the spell's (the summon cost).
    pub mana: Option<u32>,
    /// Where the summon or the climb goes.
    dest: Option<Position>,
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
    /// What the rule of a spoken spell does before `CheckMana`: its checks (`Err` is the result
    /// 7.72 throws), a mana cost of its own, and where the caster or the summon goes.
    pub(crate) fn spoken_rule_precheck(
        &self,
        rule: &SpellRule,
        actor: CreatureId,
        param: &str,
    ) -> Result<SupportPrep772, ReturnValue> {
        let (pos, dir) = match self.creatures.get(actor) {
            Some(k) => (k.position(), k.base().direction),
            None => return Err(ReturnValue::NotPossible),
        };
        let param = param.trim().trim_matches('"').trim();
        let go = |dest: Position| SupportPrep772 {
            dest: Some(dest),
            ..Default::default()
        };
        match rule {
            SpellRule::HealFriend(_) => {
                self.heal_friend_check_772(actor, param)?;
            }
            SpellRule::Party(party) => {
                let mana = self.party_precheck(actor, party.mana)?;
                return Ok(SupportPrep772 {
                    mana: Some(mana),
                    ..Default::default()
                });
            }
            SpellRule::Summon { max_summons } => {
                return self.summon_precheck_772(actor, pos, param, *max_summons);
            }
            // From the summer 2007 update the mana goes even when the name is not online;
            // the script then says so.
            SpellRule::FindPerson if self.mechanics.profile.spell_rules_2007 => {}
            SpellRule::FindPerson => {
                self.identify_player_772(param)?;
            }
            SpellRule::Illusion { .. } => match self.monsters_db.get_by_name(param) {
                None => return Err(ReturnValue::CreatureNameDoesNotExist),
                Some(m) if !m.flags.illusionable => return Err(ReturnValue::NotPossible),
                Some(_) => {}
            },
            SpellRule::MagicRope => {
                if !self.coordinate_rope_spot_772(pos) {
                    return Err(ReturnValue::NotPossible);
                }
                let (y, z) = (pos.y.saturating_add(1), pos.z.wrapping_sub(1));
                return Ok(go(Position::new(pos.x, y, z)));
            }
            SpellRule::Levitate => {
                return self.levitate_target_772(actor, pos, dir, param).map(go);
            }
            SpellRule::EnchantStaff => {
                let has_staff = |slot: InventorySlot| {
                    self.get_player_inventory_item(actor, slot as u8)
                        .and_then(|iid| self.items.get(iid))
                        .is_some_and(|item| item.item_type == STAFF)
                };
                if !has_staff(InventorySlot::Right) && !has_staff(InventorySlot::Left) {
                    return Err(ReturnValue::YouNeedAMagicItemToCastSpell);
                }
            }
            // `MassCombat` (`magic.c`): `CheckAffectedPlayers` throws before `CheckMana`;
            // the caster's own field always passes `ThrowPossible`.
            SpellRule::Damage(_) => {
                if !self.check_affected_players(actor, pos) {
                    return Err(ReturnValue::TurnSecureModeToAttackUnmarkedPlayers);
                }
            }
            SpellRule::WildGrowth => {
                let target = step(pos, dir).unwrap_or(pos);
                let in_pz = self
                    .map
                    .get_tile(target)
                    .is_some_and(|t| t.body().zone == ZoneType::Protection);
                if in_pz && self.creatures.player(actor).is_some() {
                    return Err(ReturnValue::ActionNotPermittedInProtectionZone);
                } else if !self.field_possible_772(target, true) {
                    return Err(ReturnValue::NotEnoughRoom);
                } else if !self.map.throw_possible(pos, target, 0) {
                    return Err(ReturnValue::CannotThrow);
                }
            }
            // The rest checks nothing. `CancelInvisibility` and `MassRaiseDead` are for the
            // caster's own field, so `ThrowPossible` holds.
            _ => {}
        }
        Ok(SupportPrep772::default())
    }

    /// `SummonCreature(cr, Mana, RaceName, false)` up to `CheckMana`.
    fn summon_precheck_772(
        &self,
        actor: CreatureId,
        pos: Position,
        race: &str,
        max_summons: u32,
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
        if !can_summon_all && summons >= max_summons as usize {
            return Err(ReturnValue::CannotControlMoreCreatures);
        }
        // `SearchSummonField` draws its tie-breaks whether or not the cast goes on.
        let Some(dest) = self.search_summon_field(pos, 2) else {
            return Err(ReturnValue::NotEnoughRoom);
        };
        Ok(SupportPrep772 {
            mana: Some(mtype.mana_cost),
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

    /// `CancelInvisibility(cr, cr, …, Radius)` after `CheckMana`: ring 1 and up around the
    /// caster (7.72: to 4), skipping tiles out of sight or in a protection zone. Each invisible creature
    /// gets `SetTimer(SKILL_ILLUSION, 0, …)`, which announces its (still invisible) outfit;
    /// `Get()` is then 0, so `Outfit = OrgOutfit` is announced and nearby creatures are
    /// notified. A tile shows `EFFECT_MAGIC_BLUE` unless its creature wears a stealth ring
    /// (`Get() > 0`) and stays invisible: that one shows `EFFECT_BLOCK_HIT`.
    fn cancel_invisibility_772(&mut self, actor: CreatureId, center: Position, radius: usize) {
        let no_pvp = self.settings.pvp.world_type == tfs_rust_common::WorldType::NoPvp;
        for ring in crate::combat::circles::DISC_RINGS
            .iter()
            .take(radius + 1)
            .skip(1)
        {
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
                let mut ring_held = false;
                for cid in creatures {
                    let invisible = self
                        .creatures
                        .get(cid)
                        .is_some_and(|k| k.base().is_invisible());
                    if !invisible
                        || (no_pvp && self.creature_is_peaceful_772(cid))
                        || self.protection_level_blocks(actor, cid)
                    {
                        continue;
                    }
                    if let Some(k) = self.creatures.get_mut(cid) {
                        crate::condition::del_timers(&mut k.base_mut().active_conditions, |c| {
                            crate::monster::illusion::is_illusion_condition(c)
                                && c.timer_rounds_left.is_some()
                        });
                    }
                    self.announce_player_change_visible(cid, false);
                    if self.wears_invisibility(cid) {
                        // A stealth ring holds, but may break where everybody may fight.
                        self.broadcast_magic_effect(tile, EFFECT_BLOCK_HIT);
                        ring_held = true;
                        self.try_break_illusion_item(cid);
                    } else {
                        self.restore_illusion_outfit(cid);
                    }
                }
                if !ring_held {
                    self.broadcast_magic_effect(tile, EFFECT_MAGIC_BLUE);
                }
            }
        }
    }

    /// `MassRaiseDead(cr, cr, …, Radius)` (`magic.c`, arm 85) after `CheckMana`: ring by ring,
    /// each field the centre can throw to gets effect 13, then each human corpse on it
    /// (`CORPSETYPE` 1) with a free field next to it becomes a monster serving the caster,
    /// created without the energy effect.
    fn mass_raise_dead_772(
        &mut self,
        actor: CreatureId,
        center: Position,
        monster: &str,
        radius: usize,
    ) {
        let master_is_player = self.creatures.player(actor).is_some();
        for ring in crate::combat::circles::DISC_RINGS.iter().take(radius + 1) {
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
                        monster,
                        false,
                        place_at,
                    );
                }
            }
        }
    }

    /// `TCreature::IsPeaceful`: players, NPCs and a player's summons.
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

    /// What the rule of a spoken spell does after `CheckMana`. `None`: only checks, the
    /// script does the rest.
    pub(crate) fn cast_spoken_rule(
        &mut self,
        rule: &SpellRule,
        actor: CreatureId,
        param: &str,
        prep: SupportPrep772,
    ) -> Option<bool> {
        if rule.only_checks() {
            return None;
        }
        let from = self.creatures.get(actor).map(|k| k.position())?;
        let param = param.trim().trim_matches('"').trim();
        let done = match rule {
            SpellRule::Haste(haste) => self.cast_haste_772(actor, haste),
            SpellRule::HealFriend(heal) => self.cast_heal_friend_772(heal, actor, param),
            SpellRule::Challenge { radius } => self.cast_challenge_772(actor, *radius),
            SpellRule::Stance(stance) => self.cast_stance(actor, stance),
            SpellRule::Party(party) => self.cast_party_buff(actor, party),
            SpellRule::Illusion { seconds } => {
                // `CreatureIllusion`: `if (Skills[SKILL_ILLUSION]->Get() == 0)` sets
                // `Outfit = GetRaceOutfit(Race)` and `SetTimer(SKILL_ILLUSION, 1, 200, 200)`.
                // `SetTimer` never touches `Act`, so `Get()` is 0 and a recast replaces a
                // running illusion; `GraphicalEffect(cr, 13)` follows.
                let outfit = self.monsters_db.get_by_name(param).map(|m| {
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
                if let Some(outfit) = outfit
                    && !self.wears_invisibility(actor)
                {
                    self.outfit_impact_handle_creature(actor, Some(outfit), *seconds);
                }
                self.broadcast_magic_effect(from, EFFECT_MAGIC_BLUE);
                true
            }
            SpellRule::CancelInvisibility { radius } => {
                self.cancel_invisibility_772(actor, from, *radius);
                true
            }
            SpellRule::RaiseDead { monster, radius } => {
                self.mass_raise_dead_772(actor, from, monster, radius.unwrap_or(0));
                true
            }
            SpellRule::Damage(damage) => {
                // `case 56` (Poison Storm): `ComputeDamage(cr, 56, 200, 50)` then
                // `MassCombat(cr, cr, ...)`: every creature in the circle gets the roll.
                let rolled = self.rune_compute_damage(actor, *damage);
                self.rune_circle_shape(actor, from, from, *damage, rolled);
                true
            }
            SpellRule::Summon { .. } => {
                // `CreateMonster(Race, x, y, z, 0, cr->ID, true)`, then the caster's effect.
                let dest = prep.dest?;
                let place_at = self.search_free_field(dest, 2).unwrap_or(dest);
                let summoned = self.monster_create_summon_at(actor, true, param, true, place_at);
                self.broadcast_magic_effect(from, EFFECT_MAGIC_BLUE);
                summoned.is_some()
            }
            SpellRule::MagicRope | SpellRule::Levitate => {
                // `Move(0, Obj, GetMapContainer(dest), -1, false, NONE)`, then the effect on
                // the tile left behind.
                self.move_creature_772(actor, prep.dest?);
                self.broadcast_magic_effect(from, EFFECT_TELEPORT);
                true
            }
            // Rune rules; `SpellRule::check_place` keeps them out of spoken spells.
            _ => return None,
        };
        Some(done)
    }
}
