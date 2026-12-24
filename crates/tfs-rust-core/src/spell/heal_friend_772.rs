//! 7.72 Heal Friend (`exura sio "name`): `CastSpell` arm 84 rolls
//! `ComputeDamage(Actor, 84, 120, 40)` and calls `HealFriend` (`magic.cc:3576-3579`,
//! `:2193-2238`).
//!
//! `HealFriend` order:
//! 1. `IdentifyPlayer(Name, false, true)` (`crplayer.cc:1827`): `PLAYERNOTONLINE` /
//!    `NAMEAMBIGUOUS`. A name only matches by prefix when it ends in `~`.
//! 2. Same floor, `|dx| <= 7`, `|dy| <= 5`, else `OUTOFRANGE`.
//! 3. Target hit points `<= 0` → `PLAYERNOTONLINE`.
//! 4. `CheckMana(Actor, Mana, Soul, 1000)`.
//! 5. `HitPoints->Change(Amount)`; a slowing `GO_STRENGTH` (`MDAct < 0`) is ended.
//! 6. `EFFECT_MAGIC_BLUE` on the caster, then `EFFECT_MAGIC_GREEN` on the target.
//!
//! Steps 1-3 run before the mana check, so the cast path calls
//! [`GameWorld::heal_friend_check_772`] first and [`GameWorld::cast_heal_friend_772`]
//! after mana is spent. Spell flags are 10 (`magic.cc:5031`): aggressive bit off, flag 8
//! (multiplier at least 100) on.

use tfs_rust_content::spell_rule::HealFriendRule;

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::return_value::ReturnValue;

const EFFECT_MAGIC_BLUE: u8 = 13;
const EFFECT_MAGIC_GREEN: u8 = 15;
use crate::player::ACCOUNT_TYPE_GAMEMASTER;

impl GameWorld {
    /// `IdentifyPlayer(Name, ExactMatch = false, IgnoreGamemasters = true)`.
    pub(crate) fn identify_player_772(&self, name: &str) -> Result<CreatureId, ReturnValue> {
        let name = name.trim().trim_matches('"').trim();
        if name.is_empty() {
            return Err(ReturnValue::PlayerWithThisNameIsNotOnline);
        }
        let (prefix, exact) = match name.strip_suffix('~') {
            Some(p) => (p, false),
            None => (name, true),
        };
        let mut hit = None;
        let mut hits = 0;
        for (cid, kind) in self.creatures.iter() {
            let CreatureKind::Player(p) = kind else {
                continue;
            };
            let player_name = p.base.name.as_str();
            let Some(head) = player_name.get(..prefix.len()) else {
                continue;
            };
            if !head.eq_ignore_ascii_case(prefix) {
                continue;
            }
            if player_name.len() == prefix.len() {
                return Ok(cid);
            }
            if !exact {
                if p.account_type >= ACCOUNT_TYPE_GAMEMASTER {
                    continue;
                }
                hit = Some(cid);
                hits += 1;
            }
        }
        match (hits, hit) {
            (1, Some(cid)) => Ok(cid),
            (0, _) => Err(ReturnValue::PlayerWithThisNameIsNotOnline),
            _ => Err(ReturnValue::NameIsTooAmbiguous),
        }
    }

    /// Steps 1-3 of `HealFriend`.
    pub(crate) fn heal_friend_check_772(
        &self,
        actor: CreatureId,
        name: &str,
    ) -> Result<CreatureId, ReturnValue> {
        let target = self.identify_player_772(name)?;
        let from = self
            .creatures
            .get(actor)
            .map(|k| k.position())
            .ok_or(ReturnValue::NotPossible)?;
        let (to, health) = self
            .creatures
            .get(target)
            .map(|k| (k.position(), k.base().health))
            .ok_or(ReturnValue::PlayerWithThisNameIsNotOnline)?;
        if from.z != to.z
            || (i32::from(from.x) - i32::from(to.x)).abs() > 7
            || (i32::from(from.y) - i32::from(to.y)).abs() > 5
        {
            return Err(ReturnValue::DestinationOutOfReach);
        }
        // Summer 2007: no healing through walls.
        if self.mechanics.profile.spell_rules_2007 && !self.map.is_sight_clear(from, to) {
            return Err(ReturnValue::CreatureIsNotReachable);
        }
        if health <= 0 {
            return Err(ReturnValue::PlayerWithThisNameIsNotOnline);
        }
        Ok(target)
    }

    /// The `ComputeDamage` roll and steps 5-6 of `HealFriend`, after `CheckMana` spent the mana.
    pub(crate) fn cast_heal_friend_772(
        &mut self,
        heal: &HealFriendRule,
        actor: CreatureId,
        name: &str,
    ) -> bool {
        // Nothing has changed since the pre-mana check (same packet, no script between).
        let Ok(target) = self.heal_friend_check_772(actor, name) else {
            return false;
        };
        let (level, magic) = match self.creatures.player(actor) {
            Some(p) => (p.level, p.skills.maglevel),
            None => return false,
        };
        let amount = match *heal {
            HealFriendRule::PerMagicLevel { min, max } => {
                let (lo, hi) = crate::combat::math::additive_spell_range(
                    self.mechanics.profile.heal_coeff.level_div,
                    level,
                    magic,
                    f64::from(min),
                    0.0,
                    f64::from(max),
                    0.0,
                );
                self.parity_random(lo, hi)
            }
            HealFriendRule::Roll { heal, variation } => crate::combat::math::heal_damage(
                &self.mechanics.profile,
                &self.mechanics.hooks,
                level,
                magic,
                heal + self.parity_random(-variation, variation),
                false,
                true,
            ),
        };
        let amount = self.script_heal(Some(actor), target, amount);
        let health_before = self.creatures.get(target).map_or(0, |k| k.base().health);
        if self.add_health(target, amount).is_err() {
            return false;
        }
        // `HitPoints->Change` still announces the health bar when the target was already at
        // full health (no player data then); `addHealth` sends nothing without a change.
        let health_after = self.creatures.get(target).map(|k| k.base().health);
        if health_after == Some(health_before) {
            self.announce_creature_health(target);
        }
        self.clear_paralyze_after_heal_spell(target, health_before);
        let actor_pos = self.creatures.get(actor).map(|k| k.position());
        let target_pos = self.creatures.get(target).map(|k| k.position());
        if let Some(pos) = actor_pos {
            self.broadcast_magic_effect(pos, EFFECT_MAGIC_BLUE);
        }
        if let Some(pos) = target_pos {
            self.broadcast_magic_effect(pos, EFFECT_MAGIC_GREEN);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::return_value::ReturnValue;
    use crate::test_support::{insert_player, minimal_world, test_player};
    use tfs_rust_common::Position;

    #[test]
    fn prefix_match_skips_gamemaster_but_not_senior_tutor() {
        let mut world = minimal_world();
        let mut gm = test_player("Bobgm", Position::new(100, 100, 7));
        gm.account_type = crate::player::ACCOUNT_TYPE_GAMEMASTER;
        insert_player(&mut world, gm);
        assert_eq!(
            world.identify_player_772("Bob~"),
            Err(ReturnValue::PlayerWithThisNameIsNotOnline)
        );
        let mut senior = test_player("Bobst", Position::new(100, 100, 7));
        senior.account_type = 3;
        let senior = insert_player(&mut world, senior);
        assert_eq!(world.identify_player_772("Bob~"), Ok(senior));
    }
}
