//! What scripts read about creatures, players, monsters and the world. Backs the one-line
//! [`ScriptContext`](tfs_rust_common::ScriptContext) methods in `game_world/script.rs`.

use slotmap::Key;
use tfs_rust_common::enums::ConditionType;
use tfs_rust_common::{
    Position, ScriptCreatureCounts, ScriptDamageEntry, ScriptPlayerStat, ScriptSpectatorQuery,
};
use tfs_rust_content::npcs::Blessing;

use crate::creature::{ChaseMode, CreatureBase, CreatureKind, Player};
use crate::game_state::GameState;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player::combat::SkillNr;

/// TFS `SKILL_MAGLEVEL` (`enums.h:294`).
const SKILL_MAGLEVEL: i32 = 7;
/// Above this many squares a spectator search walks the creature list instead of the map.
const SECTOR_SEARCH_MAX: u16 = 64;

impl GameWorld {
    fn script_base(&self, creature_u64: u64) -> Option<&CreatureBase> {
        let cid = self.resolve_creature_u64(creature_u64)?;
        self.creatures.get(cid).map(CreatureKind::base)
    }

    fn script_player(&self, creature_u64: u64) -> Option<&Player> {
        let cid = self.resolve_creature_u64(creature_u64)?;
        self.creatures.player(cid)
    }

    /// A stored target that is still in the world and alive.
    fn script_living_target(&self, target: Option<CreatureId>) -> Option<u64> {
        let target = target?;
        let alive = !self.creatures.get(target)?.base().is_dead;
        alive.then(|| target.data().as_ffi())
    }

    pub(crate) fn script_creature_is_dead(&self, creature_u64: u64) -> Option<bool> {
        self.script_base(creature_u64).map(|b| b.is_dead)
    }

    pub(crate) fn script_creature_can_see_position(
        &self,
        creature_u64: u64,
        pos: Position,
    ) -> bool {
        self.resolve_creature_u64(creature_u64)
            .is_some_and(|cid| self.can_see_position(cid, pos))
    }

    pub(crate) fn script_creature_base_speed(&self, creature_u64: u64) -> Option<i32> {
        self.script_base(creature_u64).map(|b| b.base_speed)
    }

    pub(crate) fn script_creature_has_condition(
        &self,
        creature_u64: u64,
        ctype: i32,
        sub_id: Option<u32>,
    ) -> bool {
        let ctype = match ctype {
            0x1000 => ConditionType::ExhaustWeapon,
            0x2000 => ConditionType::Regeneration,
            other => crate::game_world::chat::condition_type_from_lua(other),
        };
        // A type this server does not have.
        if ctype == ConditionType::None {
            return false;
        }
        self.script_base(creature_u64).is_some_and(|b| {
            b.active_conditions.iter().any(|c| {
                c.ctype == ctype
                    && sub_id.is_none_or(|sub_id| c.sub_id == sub_id)
                    // A timer whose last event ran stays listed until the next round.
                    && c.skill_effect_active()
            })
        })
    }

    /// A monster keeps its target in `follow_target`; for a summon that may be its master, which
    /// it only follows. A player who follows somebody has him in both fields.
    pub(crate) fn script_creature_target(&self, creature_u64: u64) -> Option<u64> {
        let cid = self.resolve_creature_u64(creature_u64)?;
        let kind = self.creatures.get(cid)?;
        let base = kind.base();
        let target = match kind {
            CreatureKind::Monster(_) if base.follow_target == base.master => None,
            CreatureKind::Monster(_) => base.follow_target,
            CreatureKind::Player(_) if base.follow_target.is_some() => None,
            CreatureKind::Player(_) | CreatureKind::Npc(_) => base.attack_target,
        };
        self.script_living_target(target)
    }

    pub(crate) fn script_creature_follow(&self, creature_u64: u64) -> Option<u64> {
        self.script_living_target(self.script_base(creature_u64)?.follow_target)
    }

    pub(crate) fn script_creature_damage_map(
        &self,
        creature_u64: u64,
    ) -> Option<Vec<ScriptDamageEntry>> {
        let now = self.clock.round_nr;
        Some(
            self.script_base(creature_u64)?
                .damage_map
                .iter_active()
                .map(|(attacker, total, round)| ScriptDamageEntry {
                    attacker: attacker.data().as_ffi(),
                    total,
                    // A round is a second.
                    age_ms: u64::from(now.saturating_sub(round)) * 1000,
                })
                .collect(),
        )
    }

    pub(crate) fn script_player_stat(
        &self,
        creature_u64: u64,
        stat: ScriptPlayerStat,
    ) -> Option<u64> {
        let p = self.script_player(creature_u64)?;
        let positive = |n: i32| u64::try_from(n).unwrap_or(0);
        Some(match stat {
            ScriptPlayerStat::MaxMana => positive(p.effective_max_mana()),
            ScriptPlayerStat::ManaSpent => p.skills.manaspent,
            ScriptPlayerStat::MaxSoul => positive(p.vocation_profile.soul_max),
            ScriptPlayerStat::FightMode => positive(p.attack_mode.code()),
            ScriptPlayerStat::ChaseMode => u64::from(p.base.chase_mode == ChaseMode::Close),
            ScriptPlayerStat::SecureMode => u64::from(p.secure_mode),
        })
    }

    pub(crate) fn script_player_skill_tries(&self, creature_u64: u64, skill: i32) -> Option<u64> {
        let p = self.script_player(creature_u64)?;
        if skill == SKILL_MAGLEVEL {
            return Some(p.skills.manaspent);
        }
        SkillNr::from_tfs_skill_id(skill).map(|s| s.tries(&p.skills))
    }

    pub(crate) fn script_player_skill_percent(&self, creature_u64: u64, skill: i32) -> Option<u8> {
        let p = self.script_player(creature_u64)?;
        let (profile, hooks) = (&self.mechanics.profile, &self.mechanics.hooks);
        if skill == SKILL_MAGLEVEL {
            return Some(p.magic_percent(profile, hooks));
        }
        SkillNr::from_tfs_skill_id(skill).map(|s| p.skill_percent(s, profile, hooks))
    }

    /// The gates of a cast (`player_say_spell`) without the learned one.
    pub(crate) fn script_player_can_learn_spell(&self, creature_u64: u64, name: &str) -> bool {
        let Some(spell) = crate::spell::learn::instant_named(&self.spells, name) else {
            return false;
        };
        let Some(cid) = self.resolve_creature_u64(creature_u64) else {
            return false;
        };
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        if self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_IGNORE_SPELL_CHECK) {
            return true;
        }
        i64::from(p.level) >= i64::from(spell.level)
            && i64::from(p.skills.maglevel) >= i64::from(spell.magic_level)
            && (spell.vocations.is_empty() || self.has_vocation(cid, &spell.vocations))
    }

    /// A blessing counts as a bit or as its 7.72 quest value, like at login.
    pub(crate) fn script_player_has_blessing(&self, creature_u64: u64, index: i32) -> bool {
        let (Some(p), Some(blessing)) = (
            self.script_player(creature_u64),
            Blessing::from_index(index),
        ) else {
            return false;
        };
        let bits = p.persist.as_ref().map_or(p.blessings, |persist| {
            crate::blessing::fold_quest_blessings(p.blessings, &persist.storage)
        });
        bits & blessing.mask() != 0
    }

    pub(crate) fn script_monster_spawn_position(&self, creature_u64: u64) -> Option<Position> {
        let cid = self.resolve_creature_u64(creature_u64)?;
        self.creatures.monster(cid).map(|m| m.spawn_position)
    }

    pub(crate) fn script_monster_is_idle(&self, creature_u64: u64) -> Option<bool> {
        let cid = self.resolve_creature_u64(creature_u64)?;
        self.creatures.monster(cid).map(|m| m.is_idle)
    }

    pub(crate) fn script_monster_by_name(&self, name: &str) -> Option<u64> {
        self.script_find_by_name(name, |k| matches!(k, CreatureKind::Monster(_)))
    }

    pub(crate) fn script_npc_by_name(&self, name: &str) -> Option<u64> {
        self.script_find_by_name(name, |k| matches!(k, CreatureKind::Npc(_)))
    }

    fn script_find_by_name(&self, name: &str, is_kind: fn(&CreatureKind) -> bool) -> Option<u64> {
        self.creatures.iter().find_map(|(cid, kind)| {
            let base = kind.base();
            (is_kind(kind) && !base.is_dead && base.name.eq_ignore_ascii_case(name))
                .then(|| cid.data().as_ffi())
        })
    }

    /// The box is the same squares on every floor.
    pub(crate) fn script_find_spectators(&self, query: ScriptSpectatorQuery) -> Vec<u64> {
        let c = query.center;
        // The map has floors 0 to 15.
        if c.z > 15 {
            return Vec::new();
        }
        let floors = Self::spectator_z_range(c.z, query.multifloor);
        let range_x = query.min_x.max(query.max_x);
        let range_y = query.min_y.max(query.max_y);
        let mut ids: Vec<CreatureId> = Vec::new();
        if range_x.max(range_y) > SECTOR_SEARCH_MAX {
            ids.extend(self.creatures.iter().map(|(cid, _)| cid));
        } else {
            self.map
                .grid
                .collect_spectators(c.x, c.y, c.z, range_x, range_y, &mut ids);
        }
        let xs = c.x.saturating_sub(query.min_x)..=c.x.saturating_add(query.max_x);
        let ys = c.y.saturating_sub(query.min_y)..=c.y.saturating_add(query.max_y);
        ids.retain(|&cid| {
            self.creatures.get(cid).is_some_and(|k| {
                let pos = k.position();
                !k.base().is_dead
                    && (!query.only_players || matches!(k, CreatureKind::Player(_)))
                    && floors.contains(&pos.z)
                    && xs.contains(&pos.x)
                    && ys.contains(&pos.y)
            })
        });
        let mut ids: Vec<u64> = ids.into_iter().map(|cid| cid.data().as_ffi()).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    pub(crate) fn script_creature_counts(&self) -> ScriptCreatureCounts {
        let players = self.creatures.player_ids().len();
        let npcs = self.creatures.npc_ids().len();
        ScriptCreatureCounts {
            players,
            monsters: self.creatures.len().saturating_sub(players + npcs),
            npcs,
        }
    }

    pub(crate) fn script_list_town_ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self.map.towns.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// The numbers `Game.setGameState` takes.
    pub(crate) fn script_game_state(&self) -> Option<i32> {
        Some(match self.game_state {
            GameState::Normal => 2,
            GameState::Closed => 3,
            GameState::Shutdown => 4,
        })
    }

    pub(crate) fn script_waypoint_position(&self, name: &str) -> Option<Position> {
        self.map.waypoints.get(name).copied()
    }

    pub(crate) fn script_party_invitees(&self, party_id: u32) -> Vec<u64> {
        self.parties.get(&party_id).map_or_default(|party| {
            party
                .invited
                .iter()
                .filter(|cid| self.creatures.contains_key(**cid))
                .map(|cid| cid.data().as_ffi())
                .collect()
        })
    }
}
