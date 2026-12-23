//! The 7.8-8.60 PvP, death and protection-zone rules of [`crate::formulas::PvpRules`].
//!
//! Every rule is off in [`crate::formulas::PvpRules::CLASSIC`], so the 7.72, 8.0 and
//! 10.98 shards keep their behaviour. Sources are in `docs/860/README.md` and on each
//! `PvpRules` field.

use std::collections::HashMap;

use tfs_rust_common::Position;
use tfs_rust_common::enums::{SkullType, WorldType};

use crate::creature::CreatureKind;
use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};

/// 8.53 stacking refusal (TibiaWiki `Updates/8.53` news 1107, quoted in
/// `docs/860/TIBIAWIKI_UPDATES_780_860.md`).
pub(crate) const TOO_CROWDED: &str = "It is too crowded here! You have to move first.";

/// 8.53 (`Stacking` rev 278999): a square takes at most this many characters.
const MAX_STACKED_CHARACTERS: usize = 9;

#[derive(Debug, Clone, Copy)]
struct LootOwner {
    owner: CreatureId,
    party: Option<u32>,
    until_ms: u64,
}

/// Per-world state of the dated PvP rules.
#[derive(Debug, Default)]
pub struct PvpState {
    /// Protected corpses (7.8).
    loot_owners: HashMap<ItemId, LootOwner>,
    /// Player -> server ms until which the 8.41 move attack delay runs.
    attack_delay_until: HashMap<CreatureId, u64>,
    /// Player -> the square of the last refused step into characters, and when (8.53).
    walk_through_bumps: HashMap<CreatureId, (Position, u64)>,
    /// Dying player -> blessings held at death, for the 8.41 item loss (the experience
    /// loss clears them before the inventory drops).
    death_blessings: HashMap<CreatureId, i32>,
}

impl GameWorld {
    // ---- 7.8 loot protection -------------------------------------------------------

    /// Protect a monster corpse for its top damage dealer (and their party).
    pub(crate) fn protect_corpse_loot(&mut self, corpse: ItemId, victim: CreatureId) {
        let ms = self.mechanics.profile.pvp_rules.loot_protection_ms;
        if ms == 0 {
            return;
        }
        let window = self.mechanics.profile.exp_attribution_rounds;
        let round_nr = self.clock.round_nr;
        let Some(top) = self
            .creatures
            .get(victim)
            .and_then(|k| k.base().damage_map.most_dangerous(round_nr, window))
        else {
            return;
        };
        let Some(owner) = self.player_responsible_for_attack(top) else {
            return;
        };
        let party = self
            .creatures
            .player(owner)
            .and_then(|p| p.party_key(false, round_nr));
        let now = self.now_ms();
        let state = &mut self.pvp_state;
        state.loot_owners.retain(|_, o| o.until_ms > now);
        state.loot_owners.insert(
            corpse,
            LootOwner {
                owner,
                party,
                until_ms: now.saturating_add(u64::from(ms)),
            },
        );
    }

    /// True when `item` is, or lies inside, a corpse `cid` may not loot yet.
    pub(crate) fn loot_protection_denies(&self, cid: CreatureId, item: ItemId) -> bool {
        if self.pvp_state.loot_owners.is_empty() {
            return false;
        }
        let now = self.now_ms();
        let round_nr = self.clock.round_nr;
        let party = self
            .creatures
            .player(cid)
            .and_then(|p| p.party_key(false, round_nr));
        let mut next = Some(item);
        // Containers nest a few levels at most; the bound only guards a broken chain.
        for _ in 0..64 {
            let Some(id) = next else {
                return false;
            };
            if let Some(o) = self.pvp_state.loot_owners.get(&id)
                && o.until_ms > now
            {
                return o.owner != cid && (o.party.is_none() || o.party != party);
            }
            next = match self.items.get(id).and_then(|i| i.parent) {
                Some(Cylinder::Container { item_id, .. }) => Some(item_id),
                _ => None,
            };
        }
        false
    }

    // ---- 8.41 blessings and item loss --------------------------------------------

    /// Remember a dying player's blessings before the death clears them.
    pub(crate) fn note_death_blessings(&mut self, cid: CreatureId) {
        if !self.mechanics.profile.pvp_rules.blessing_death_rules {
            return;
        }
        if let Some(p) = self.creatures.player(cid) {
            let n = crate::death::blessing_count(p.blessings);
            self.pvp_state.death_blessings.insert(cid, n);
        }
    }

    /// The 8.41 drop chances `(container, other)` in thousandths for a dying player, or
    /// `None` for the 7.72 roll (containers always, one in ten for the rest).
    pub(crate) fn take_death_item_loss(&mut self, cid: CreatureId) -> Option<(u32, u32)> {
        if !self.mechanics.profile.pvp_rules.blessing_death_rules {
            return None;
        }
        let n = self.pvp_state.death_blessings.remove(&cid).unwrap_or(0);
        Some(crate::death::item_loss_permille_841(n))
    }

    // ---- 8.41 attack delay after a floor change or teleport --------------------------

    /// A player changed floor or was moved more than one square: no attacks for
    /// `move_attack_delay_ms`.
    pub(crate) fn note_player_relocated(&mut self, cid: CreatureId, from: Position, to: Position) {
        let ms = self.mechanics.profile.pvp_rules.move_attack_delay_ms;
        if ms == 0 || self.creatures.player(cid).is_none() {
            return;
        }
        let jumped = from.z != to.z
            || (i32::from(from.x) - i32::from(to.x)).abs() > 1
            || (i32::from(from.y) - i32::from(to.y)).abs() > 1;
        if !jumped {
            return;
        }
        let now = self.now_ms();
        let until = now.saturating_add(u64::from(ms));
        self.pvp_state
            .attack_delay_until
            .retain(|_, &mut t| t > now);
        self.pvp_state.attack_delay_until.insert(cid, until);
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().delay_attack_ms(now, u64::from(ms));
        }
    }

    /// True while the 8.41 attack delay keeps `cid` from aggressive spells and runes.
    pub(crate) fn move_attack_delay_active(&self, cid: CreatureId) -> bool {
        self.pvp_state
            .attack_delay_until
            .get(&cid)
            .is_some_and(|&t| t > self.now_ms())
    }

    // ---- 8.5 black skull, self-defence ---------------------------------------------

    /// True when `cid` carries an active 8.5 black skull.
    pub(crate) fn player_has_black_skull(&self, cid: CreatureId) -> bool {
        self.mechanics.profile.pvp_rules.black_skull_days > 0
            && self
                .creatures
                .player(cid)
                .is_some_and(|p| p.base.skull == SkullType::Black && p.playerkiller_end != 0)
    }

    /// 8.5: a black skull may not attack an unmarked character.
    pub(crate) fn black_skull_blocks_target(
        &self,
        attacker: CreatureId,
        target: CreatureId,
    ) -> bool {
        let Some(resp) = self.player_responsible_for_attack(attacker) else {
            return false;
        };
        self.player_has_black_skull(resp)
            && self.creatures.player(target).is_some()
            && self.player_get_killing_mark(target, resp) == SkullType::None
    }

    /// Whether attacking `target` gives `attacker` a protection-zone block. Before 8.5
    /// every attack on a player does; from 8.5 on Open PvP fighting back against an
    /// attacker or hitting a party member does not.
    pub(crate) fn attack_blocks_pz(&self, attacker: CreatureId, target: CreatureId) -> bool {
        let Some(victim) = self.creatures.player(target) else {
            return false;
        };
        if !self
            .mechanics
            .profile
            .pvp_rules
            .self_defence_without_pz_block
            || self.settings.pvp.world_type != WorldType::Pvp
        {
            return true;
        }
        let Some(resp) = self.player_responsible_for_attack(attacker) else {
            return true;
        };
        let Some(atk) = self.creatures.player(resp) else {
            return true;
        };
        let round_nr = self.clock.round_nr;
        !(victim.is_attacker(resp, true, round_nr) || victim.in_party_with(atk, false, round_nr))
    }

    // ---- 8.53 stacking and Optional PvP --------------------------------------------

    /// True when `item` is a corpse.
    pub(crate) fn item_is_corpse(&self, item: ItemId) -> bool {
        self.items
            .get(item)
            .and_then(|i| self.items_db.items.get(&i.item_type))
            .is_some_and(|t| t.is_corpse())
    }

    /// The refusal for an aggressive spell or rune, or a heal of someone else, under
    /// `protectionLevel`, the 8.41 attack delay, the 8.5 black skull and the 8.53 stacking rules. `area` is a
    /// spell or rune not aimed at a creature; `target` the creature it is aimed at.
    pub(crate) fn pvp_cast_refusal(
        &self,
        cid: CreatureId,
        aggressive: bool,
        area: bool,
        target: Option<CreatureId>,
        name: &str,
    ) -> Option<crate::return_value::ReturnValue> {
        use crate::return_value::ReturnValue;
        let heals_other =
            !aggressive && (target.is_some_and(|t| t != cid) || name == "Heal Friend");
        if (aggressive || heals_other) && self.player_too_crowded(cid) {
            return Some(ReturnValue::TooCrowded);
        }
        // `protectionLevel`: an area spell goes off and passes the protected players by.
        if aggressive && !area && target.is_some_and(|t| self.protection_level_blocks(cid, t)) {
            return Some(ReturnValue::YouMayNotAttackThisPlayer);
        }
        if aggressive && self.move_attack_delay_active(cid) {
            return Some(ReturnValue::YouAreExhausted);
        }
        if self.player_has_black_skull(cid) {
            // `Skull System` rev 297293: no area spells or runes, no summons, no convince.
            let summons = matches!(
                name,
                "Summon Creature" | "Undead Legion" | "Convince Creature"
            );
            if (aggressive && area) || summons {
                return Some(ReturnValue::NotPossible);
            }
            if aggressive && target.is_some_and(|t| self.black_skull_blocks_target(cid, t)) {
                return Some(ReturnValue::YouMayNotAttackThisPlayer);
            }
        }
        None
    }

    /// 8.53: true when another character arrived on `cid`'s square first.
    pub(crate) fn player_too_crowded(&self, cid: CreatureId) -> bool {
        if !self.mechanics.profile.pvp_rules.stacking_rules {
            return false;
        }
        let Some(pos) = self.creatures.player(cid).map(|p| p.base.position) else {
            return false;
        };
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        for &other in tile.body().creatures() {
            if other == cid {
                return false;
            }
            if self.creatures.player(other).is_some_and(|p| !p.ghost_mode) {
                return true;
            }
        }
        false
    }

    /// 8.53: true when the world is Optional PvP under the 8.53 rules.
    fn optional_pvp(&self) -> bool {
        self.mechanics
            .profile
            .pvp_rules
            .optional_pvp_walk_through_ms
            > 0
            && self.settings.pvp.world_type == WorldType::NoPvp
    }

    /// 8.53/8.54: whether `mover` may walk through `subject` (a character or a summon of
    /// one, on Optional PvP). This is the creature packet's "unpassable" byte.
    pub(crate) fn creature_passable_for(&self, mover: CreatureId, subject: CreatureId) -> bool {
        if mover == subject || !self.optional_pvp() || self.creatures.player(mover).is_none() {
            return false;
        }
        match self.creatures.get(subject) {
            Some(CreatureKind::Player(_)) => true,
            Some(CreatureKind::Monster(m)) => m
                .base
                .master
                .is_some_and(|master| self.creatures.player(master).is_some()),
            _ => false,
        }
    }

    /// 8.53: a square next to (not diagonal to) a depot locker, where characters stand to
    /// open it. tibia.com news 1107 keeps the Optional PvP walk-through off there; the
    /// 2010 TibiaWiki pages (`Stacking` rev 278999, `Optional PvP` rev 310613) do not say.
    fn depot_front(&self, pos: Position) -> bool {
        [(0, -1), (1, 0), (0, 1), (-1, 0)]
            .into_iter()
            .any(|(dx, dy)| {
                let x = i32::from(pos.x) + dx;
                let y = i32::from(pos.y) + dy;
                let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) else {
                    return false;
                };
                self.map
                    .get_tile(Position::new(x, y, pos.z))
                    .is_some_and(|t| t.body().flags & crate::tile::flags::DEPOT != 0)
            })
    }

    /// 8.53 Optional PvP: a step into characters is refused once (a snap-back); a second
    /// step into the same square within `optional_pvp_walk_through_ms` walks through. Not
    /// on quest or level doors, nor in front of a depot (news 1107).
    /// Returns true when this step may ignore the creatures on `dest`.
    pub(crate) fn optional_pvp_walk_through(&mut self, cid: CreatureId, dest: Position) -> bool {
        if !self.optional_pvp() || self.creatures.player(cid).is_none() {
            return false;
        }
        let Some(tile) = self.map.get_tile(dest) else {
            return false;
        };
        let body = tile.body();
        let others: Vec<CreatureId> = body
            .creatures()
            .iter()
            .copied()
            .filter(|&c| c != cid)
            .collect();
        if others.is_empty()
            || !others.iter().all(|&c| self.creature_passable_for(cid, c))
            || others
                .iter()
                .filter(|&&c| self.creatures.player(c).is_some())
                .count()
                >= MAX_STACKED_CHARACTERS
        {
            return false;
        }
        // Not on quest and level doors (`Updates/8.53`).
        let doors = &self.door_ids;
        let on_door = body
            .top_items()
            .iter()
            .chain(body.down_items().iter())
            .filter_map(|&iid| self.items.get(iid))
            .any(|i| {
                let id = i.item_type.0;
                doors.open_quest.contains(&id) || doors.open_level.contains(&id)
            });
        if on_door || self.depot_front(dest) {
            return false;
        }
        let now = self.now_ms();
        let window = u64::from(
            self.mechanics
                .profile
                .pvp_rules
                .optional_pvp_walk_through_ms,
        );
        if let Some(&(pos, at)) = self.pvp_state.walk_through_bumps.get(&cid)
            && pos == dest
            && now.saturating_sub(at) <= window
        {
            self.pvp_state.walk_through_bumps.remove(&cid);
            return true;
        }
        self.pvp_state
            .walk_through_bumps
            .retain(|_, &mut (_, at)| now.saturating_sub(at) <= window);
        self.pvp_state.walk_through_bumps.insert(cid, (dest, now));
        false
    }
}

#[cfg(test)]
#[path = "pvp_rules_tests.rs"]
mod tests;
