//! Death: loot, XP from damage map, events, corpse decay placeholder.
//! C++ reference: `Creature::dropCorpse`, `Game::playerDeath`, `combat.cpp`;
//! 772 player death — `crmain.cc:790+` (AoL), `crplayer.cc:324` `TPlayer::Death` (skill/exp loss);
//! monster XP share — `crcombat.cc:908-958` `DistributeExperiencePoints` (any living attacker).

use crate::combat::{distribute_experience, pvp_kill_experience_amount};
use crate::config::ConfigManager;
use crate::creature::CreatureKind;
use crate::formulas::{MechanicsProfile, StepSpeedModel};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::party::split_shared_experience;
use tfs_rust_common::script_event::{CallbackKind, EventArg};

use tfs_rust_common::enums::WorldType;

/// Whether the last hit / the most damage was an unjustified player attack, decided at
/// the moment of death (`TCreature::Damage` before `RecordMurder`). TFS passes these to
/// `onDeath` as `lastHitUnjustified` / `mostDamageUnjustified` (`creature.cpp` `onDeath`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeathUnjustified {
    pub last_hit: bool,
    pub most_damage: bool,
}

/// What the native death already decided for the pack `onDeath` call
/// (TFS `CreatureEvent::executeOnDeath`, `creatureevent.cpp`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeathEventInfo {
    /// Corpse on the death tile, if one was laid.
    pub corpse: Option<ItemId>,
    pub unjustified: DeathUnjustified,
    /// Who did the most damage; filled in by [`fire_on_death`].
    pub most_damage_killer: Option<CreatureId>,
}

/// Count of the five standard blessings (bits 0–4). Twist of fate is bit 5.
#[inline]
pub fn blessing_count(blessings: i8) -> i32 {
    (0..5).filter(|i| blessings & (1 << i) != 0).count() as i32
}

/// Whether twist of fate (bit 5) is set.
#[inline]
pub fn has_twist_of_fate(blessings: i8) -> bool {
    blessings & (1 << 5) != 0
}

/// Clear blessings after death — TFS `player.cpp:2142-2150`.
///
/// With twist of fate: PvP last-hit clears only twist; PvE clears all five and keeps twist.
/// Without twist: clear all.
pub fn clear_blessings_on_death(blessings: i8, last_hit_by_player: bool) -> i8 {
    if has_twist_of_fate(blessings) {
        if last_hit_by_player {
            blessings & !(1 << 5)
        } else {
            1 << 5
        }
    } else {
        0
    }
}

fn default_death_loss_fraction(level: i32, experience: u64) -> f64 {
    // C++ ref: `Player::getLostPercent` (`src/player.cpp` ~4057+), without promotion/blessing reduction.
    if level >= 25 && experience > 0 {
        let tmp_level = f64::from(level);
        let loss_percent =
            ((tmp_level + 50.0) * 50.0 * (tmp_level * tmp_level - 5.0 * tmp_level + 8.0))
                / experience as f64;
        loss_percent / 100.0
    } else {
        0.10
    }
}

/// TFS-domain `Player::getLostPercent` with blessing reduction (PC-5).
///
/// Config `deathLosePercent != -1`: `(percent - bless_count).max(0) / 100`.
/// Else: base curve × `(1 - bless_count * 8%)`.
pub fn death_loss_fraction(
    config: &ConfigManager,
    level: i32,
    experience: u64,
    blessings: i8,
) -> f64 {
    let bless = blessing_count(blessings);
    let raw = config.death_lose_percent().unwrap_or(-1);
    if raw != -1 {
        return f64::from((raw.max(0) - bless).max(0)) / 100.0;
    }
    let base = default_death_loss_fraction(level, experience);
    let reduction = f64::from(bless) * 0.08;
    (base * (1.0 - reduction).max(0.0)).clamp(0.0, 1.0)
}

/// 8.41 death loss (TibiaWiki `Death` rev 315355, `Blessings` rev 317823): the level
/// curve (10% up to level 24), times 0.7 for a promotion and 0.92 for each blessing.
pub fn death_loss_fraction_841(level: i32, experience: u64, blessings: i8, promoted: bool) -> f64 {
    let mut fraction = default_death_loss_fraction(level, experience);
    if promoted {
        fraction *= 0.7;
    }
    fraction *= tfs_rust_common::powi(0.92, blessing_count(blessings));
    fraction.clamp(0.0, 1.0)
}

/// 8.41 item loss (`Death` rev 315355): with `blessings` blessings, the chance in
/// thousandths that a container and that any other equipped item drops.
pub fn item_loss_permille_841(blessings: i32) -> (u32, u32) {
    match blessings {
        i32::MIN..=0 => (1000, 100),
        1 => (700, 70),
        2 => (450, 45),
        3 => (250, 25),
        4 => (100, 10),
        _ => (0, 0),
    }
}

/// Points lost at death. A whole-percent fraction (7.72's `Percent`) uses the integer
/// form of `TPlayer::Death` (`crplayer.c`: `Exp * Percent / 100`), which a float product
/// can miss by one; other fractions (the 10.98 curve) keep the float floor.
pub fn death_loss_amount(total: u64, fraction: f64) -> u64 {
    let percent = (fraction * 100.0).round();
    if (percent / 100.0 - fraction).abs() < 1e-12 && percent >= 0.0 {
        let p = percent as u128;
        u64::try_from(u128::from(total) * p / 100).unwrap_or(u64::MAX)
    } else {
        ((total as f64) * fraction).floor() as u64
    }
}

/// Era-aware death loss fraction — M6.
///
/// 772 (`Flat`): flat `(promoted ? 7 : 10) - blessings` percent from
/// `profile.death_penalty` (`crplayer.cc:344-360`).
/// 1098 (`Curve`): TFS curve via [`death_loss_fraction`].
pub fn death_loss_fraction_for_profile(
    profile: &MechanicsProfile,
    config: &ConfigManager,
    level: i32,
    experience: u64,
    blessings: i8,
    promoted: bool,
) -> f64 {
    match profile.death_penalty_model {
        crate::formulas::DeathPenaltyModel::Flat => profile
            .death_penalty
            .loss_fraction(promoted, blessing_count(blessings))
            .clamp(0.0, 1.0),
        crate::formulas::DeathPenaltyModel::Curve
            if profile.pvp_rules.blessing_death_rules
                && config.death_lose_percent().unwrap_or(-1) == -1 =>
        {
            death_loss_fraction_841(level, experience, blessings, promoted)
        }
        crate::formulas::DeathPenaltyModel::Curve => {
            death_loss_fraction(config, level, experience, blessings)
        }
    }
}

/// One player who received a positive XP share from a death.
#[derive(Debug, Clone, Copy)]
pub struct XpShareGrant {
    pub cid: CreatureId,
    pub amount: u64,
    pub old_level: i32,
    pub new_level: i32,
    /// Experience the player victim still has to lose. 7.72 `TPlayer::Death` (`crplayer.c`)
    /// decreases the level last, after every skill, so the caller applies it with
    /// [`apply_victim_experience_loss`] at that point. Zero for killers.
    pub victim_exp_loss: u64,
}

/// Applies a player victim's pending experience loss (`Skills[0]->Decrease`, the last loss in
/// 7.72 `TPlayer::Death`). Returns true when the level changed.
pub fn apply_victim_experience_loss(
    world: &mut GameWorld,
    grant: &mut XpShareGrant,
    step_speed_model: StepSpeedModel,
) -> bool {
    let lose = std::mem::take(&mut grant.victim_exp_loss);
    let lose = world.script_lose_experience(grant.cid, lose);
    let Some(v) = world.creatures.player_mut(grant.cid) else {
        return false;
    };
    grant.old_level = v.level;
    let leveled = lose > 0 && v.remove_experience(lose, step_speed_model);
    grant.new_level = v.level;
    leveled
}

/// Apply death for a creature: distribute XP, fire events, schedule corpse decay item.
/// Caller must remove `victim` from the world after this returns.
///
/// When `schedule_generic_corpse` is false (772 race corpse already placed on tile), skip the
/// generic item 3058 insert. `on_death` fires the victim's `onDeath` scripts when set.
///
/// Skill-try loss is applied by [`GameWorld::apply_player_death_penalties`] before this
/// (needs `FormulaHooks` on the world). This function handles exp loss + bless clear + XP share.
///
/// Returns `(leveled, xp_grants)`:
/// - `leveled` — creature IDs whose level (and thus speed) changed
/// - `xp_grants` — killers with positive XP (white popup; player stats) **and** the player victim
///   (always, so `sendStats` runs after blessing clear even when exp loss is 0)
// C++ reference: `Creature::onDeath` chain; monster XP — `crcombat.cc:908-958`
// (`Increase` + `TextualEffect` are not player-gated); player kill XP —
// `crplayer.cc:339-340` (OE only) + `crcombat.cc:922-934`.
#[allow(clippy::too_many_arguments)]
pub fn handle_creature_death(
    world: &mut GameWorld,
    victim: CreatureId,
    decay_now: u64,
    party_size_for_xp: Option<usize>,
    step_speed_model: StepSpeedModel,
    schedule_generic_corpse: bool,
    corpse_decay_offset_ms: u64,
    world_type: WorldType,
    round_nr: u32,
    victim_active_promotion: bool,
    grant_experience: bool,
    on_death: Option<DeathEventInfo>,
) -> (Vec<CreatureId>, Vec<XpShareGrant>) {
    if matches!(
        world.creatures.get(victim),
        Some(CreatureKind::Npc(_)) | None
    ) {
        return (Vec::new(), Vec::new());
    }

    let damage_map = match world.creatures.get(victim) {
        Some(CreatureKind::Player(p)) => p.base.damage_map.clone(),
        Some(CreatureKind::Monster(m)) => m.base.damage_map.clone(),
        Some(CreatureKind::Npc(_)) | None => return (Vec::new(), Vec::new()),
    };

    let last_hit_by_player = damage_map
        .keys()
        .any(|id| world.creatures.player(id).is_some());

    let mut leveled_killers: Vec<CreatureId> = Vec::new();
    let mut xp_grants: Vec<XpShareGrant> = Vec::new();

    // 772 PvP pool uses pre-death Exp (`crplayer.cc:340` Exp/20) — capture before loss.
    let (pvp_victim_level, pvp_pool) = match world.creatures.get(victim) {
        // 8.53 Hardcore PvP: no experience from player kills (`Hardcore PvP` rev 286592).
        Some(CreatureKind::Player(p))
            if world_type == WorldType::PvpEnforced
                && !world.mechanics.profile.pvp_rules.hardcore_pvp_rules =>
        {
            (Some(p.level.max(1)), Some(p.experience / 20))
        }
        Some(CreatureKind::Player(p)) => (Some(p.level.max(1)), Some(0)),
        _ => (None, None),
    };
    let is_pvp_kill = pvp_pool.is_some();

    if grant_experience {
        // Player victim: experience loss with bless reduction (PC-5 M7, M6 era-gated).
        // 772 uses flat `(promoted ? 7 : 10) - blessings` percent; 1098 uses TFS curve.
        // Skill try loss is applied earlier via `GameWorld::apply_player_death_penalties`.
        if let Some(v) = world.creatures.player_mut(victim) {
            let promoted = victim_active_promotion;
            if matches!(
                world.mechanics.profile.death_penalty_model,
                crate::formulas::DeathPenaltyModel::Flat
            ) {
                let storage = v.persist.as_ref().map(|b| b.storage.clone());
                if let Some(storage) = storage {
                    v.blessings = crate::blessing::fold_quest_blessings(v.blessings, &storage);
                }
            }
            let frac = death_loss_fraction_for_profile(
                &world.mechanics.profile,
                &world.config,
                v.level,
                v.experience,
                v.blessings,
                promoted,
            )
            .clamp(0.0, 1.0);
            let lose = death_loss_amount(v.experience, frac);
            let old_level = v.level;
            // Always refresh victim stats after death — TFS `Player::death` calls `sendStats()`
            // after blessing clear even when `deathLosePercent` yields zero exp loss
            // (`player.cpp:2153`). Skipping this when `lose == 0` left blessings cleared
            // server-side with no client `0xA0` until next login.
            // The loss itself is deferred: see `XpShareGrant::victim_exp_loss`.
            xp_grants.push(XpShareGrant {
                cid: victim,
                amount: 0, // loss path — no floating “+exp” popup
                old_level,
                new_level: old_level,
                victim_exp_loss: lose,
            });
            if matches!(
                world.mechanics.profile.death_penalty_model,
                crate::formulas::DeathPenaltyModel::Flat
            ) {
                crate::blessing::consume_counted_blessings(v);
            } else {
                v.blessings = clear_blessings_on_death(v.blessings, last_hit_by_player);
                crate::blessing::clear_quests_for_missing_bits(v);
            }
        }

        let exp_reward: u64 = match world.creatures.get(victim) {
            Some(CreatureKind::Monster(m)) => u64::from(m.experience),
            Some(CreatureKind::Player(_)) => pvp_pool.unwrap_or(0),
            _ => 0,
        };

        // In the order of the combat list, the first attacker first (`crcombat.c`
        // `DistributeExperiencePoints`).
        let killer_entries: Vec<(CreatureId, u64)> = damage_map
            .iter_active()
            .map(|(id, dmg, _)| (id, dmg))
            .collect();

        let shares: Vec<u64> = killer_entries.iter().map(|(_, dmg)| *dmg).collect();
        // M8 — Use the monotonic `CombatDamage` accumulator as the denominator (C++
        // `DistributeExperiencePoints` `crcombat.cc:906-921`), not the re-sumed surviving ring.
        // This includes damage from evicted/dead attackers, so payout can be < 100% of Exp.
        let combat_damage = damage_map.combat_damage;
        let grants = distribute_experience(exp_reward, &shares, Some(combat_damage));
        let mut killer_grants: Vec<(CreatureId, u64)> = killer_entries
            .iter()
            .map(|(id, _)| *id)
            .zip(grants)
            .collect();
        if !is_pvp_kill {
            killer_grants = pool_shared_experience(world, killer_grants, exp_reward);
        }

        for (killer_id, share) in &killer_grants {
            let share = *share;
            // C++ `GetCreature == NULL || IsDead` → skip (`crcombat.cc:916-918`).
            if world
                .creatures
                .get(*killer_id)
                .is_none_or(|k| k.base().is_dead)
            {
                continue;
            }

            if world.creatures.player(*killer_id).is_some() {
                let share = if is_pvp_kill {
                    share
                } else if let Some(n) = party_size_for_xp.filter(|&n| n > 1) {
                    split_shared_experience(share, n)
                } else {
                    share
                };
                let share = if is_pvp_kill {
                    // 772 `InPartyWith(..., true)` — live or former party within +5 rounds.
                    let same_party = match world.creatures.get(victim) {
                        Some(CreatureKind::Player(v)) => match world.creatures.get(*killer_id) {
                            Some(CreatureKind::Player(k)) => v.in_party_with(k, true, round_nr),
                            _ => false,
                        },
                        _ => false,
                    };
                    if same_party {
                        0
                    } else if let (Some(vic_lvl), Some(CreatureKind::Player(k))) =
                        (pvp_victim_level, world.creatures.get(*killer_id))
                    {
                        pvp_kill_experience_amount(
                            &world.mechanics.profile,
                            vic_lvl,
                            k.level,
                            share,
                        )
                    } else {
                        0
                    }
                } else {
                    share
                };

                let rate_exp = match world.creatures.get(*killer_id) {
                    Some(CreatureKind::Player(k)) => world
                        .config
                        .experience_rate_for_level(k.level)
                        .unwrap_or(1.0)
                        .max(0.0),
                    _ => 1.0,
                };
                let raw_share = share;
                let share = ((share as f64) * rate_exp).floor() as u64;
                // Stamina on creature kills (`StaminaRules`): half experience in the last
                // 14 hours (7.8), the 8.41 / 8.55 premium bonus in the top band.
                let share = if is_pvp_kill {
                    share
                } else {
                    stamina_share(world, *killer_id, share)
                };
                // `800src/player.cpp` `gainExperience`: a bar at 0 grants nothing.
                let has_stamina = world.mechanics.profile.stamina_max_minutes == 0
                    || world
                        .creatures
                        .player(*killer_id)
                        .is_some_and(|k| k.stamina_minutes > 0);
                if share > 0 && has_stamina {
                    // 8.60: experience from a creature is what spends stamina.
                    if !is_pvp_kill && let Some(k) = world.creatures.player_mut(*killer_id) {
                        crate::stamina::spend_on_kill(
                            &mut k.stamina_minutes,
                            &mut k.stamina_hunt_ms,
                            decay_now,
                            world.mechanics.profile.stamina_rules.kill_minutes,
                        );
                    }
                    let gained =
                        world.script_gain_experience(*killer_id, Some(victim), share, raw_share);
                    if !world.creature_lives(*killer_id) {
                        continue;
                    }
                    let Some(k) = world.creatures.player_mut(*killer_id) else {
                        continue;
                    };
                    let old_level = k.level;
                    if k.add_experience(gained, step_speed_model) {
                        leveled_killers.push(*killer_id);
                    }
                    world.analytics.note_experience(*killer_id, gained);
                    // 772 soul regen on exp (`crcombat.cc:938-955`): Amount >= AttackerLevel.
                    if share >= old_level as u64 {
                        k.arm_soul_regen_timer();
                    }
                    xp_grants.push(XpShareGrant {
                        cid: *killer_id,
                        amount: gained,
                        old_level,
                        new_level: k.level,
                        victim_exp_loss: 0,
                    });
                }
            } else if share > 0 {
                // `Skills[SKILL_LEVEL]->Increase` + white `TextualEffect` — not player-gated
                // (`crcombat.cc:957-958`). PvP 11/10 cap is player-vs-player only (`:922`).
                if let Some(m) = world.creatures.monster_mut(*killer_id) {
                    m.skill_level_exp = m.skill_level_exp.saturating_add(share);
                }
                xp_grants.push(XpShareGrant {
                    cid: *killer_id,
                    amount: share,
                    old_level: 0,
                    new_level: 0,
                    victim_exp_loss: 0,
                });
            }
            // A party member who only got a shared part did not kill the creature.
            if !killer_entries.iter().any(|(id, _)| id == killer_id) {
                continue;
            }
            let names = world.script_event_names(*killer_id);
            if !names.is_empty() {
                crate::lua::lend::with_script_world(world, |events| {
                    events.on_kill(*killer_id, victim, &names);
                });
            }
        }
    }

    let Some(info) = on_death else {
        return (leveled_killers, xp_grants);
    };
    fire_on_death(world, victim, info);

    if schedule_generic_corpse {
        let corpse_id = world.items.insert(Item::new(3058, 1));
        world.decay.schedule(
            corpse_id,
            decay_now.saturating_add(corpse_decay_offset_ms),
            None,
        );
    }

    (leveled_killers, xp_grants)
}

/// `share` after the killer's stamina (TibiaWiki `Stamina`, rev 321565, 2010-08-20):
/// "the last 14 hours of hunting will only yield half the experience" (`half_exp_minutes`,
/// rounded down), and "Within the first two hours (hour 42 and 41), premium players will
/// receive an experience bonus of 50% ... rounded down" (`happy_minutes`). A bar at 0 gives
/// nothing; the caller skips it.
pub(crate) fn stamina_share(world: &GameWorld, killer: CreatureId, share: u64) -> u64 {
    let profile = &world.mechanics.profile;
    let rules = profile.stamina_rules;
    if profile.stamina_max_minutes == 0 {
        return share;
    }
    let Some(p) = world.creatures.player(killer) else {
        return share;
    };
    if rules.half_exp_minutes > 0 && p.stamina_minutes <= rules.half_exp_minutes {
        return share / 2;
    }
    if rules.happy_minutes == 0 || rules.happy_exp_percent == 0 {
        return share;
    }
    let band_start = profile
        .stamina_max_minutes
        .saturating_sub(rules.happy_minutes);
    if p.stamina_minutes <= band_start || !world.player_is_premium(killer) {
        return share;
    }
    share.saturating_mul(100 + u64::from(rules.happy_exp_percent)) / 100
}

/// 8.1 shared experience (`SharedExpRules`). The shares of the killers whose party shares
/// experience right now go into one pool per party, with the 8.4 bonus when the creature
/// gives more than `bonus_above_exp`; every member then gets an even part, rounded up
/// (TibiaWiki `Party` rev 230370: "6300 experience points divided equally among the party
/// members. In a party with 8 members that will be 787.5 experience points each ... it will
/// round up to 788"). Summons keep their own share ("summons will receive their part of the
/// experience before shared experience is calculated", `Updates/8.10` rev 282785).
pub(crate) fn pool_shared_experience(
    world: &mut GameWorld,
    grants: Vec<(CreatureId, u64)>,
    creature_exp: u64,
) -> Vec<(CreatureId, u64)> {
    let rules = world.mechanics.profile.shared_exp;
    if !rules.enabled {
        return grants;
    }
    let mut kept = Vec::with_capacity(grants.len());
    let mut pools: Vec<(u32, u64)> = Vec::new();
    for (cid, share) in grants {
        let party = world
            .player_party_id(cid)
            .filter(|&id| world.party_shares_experience(id));
        match party {
            Some(id) => match pools.iter_mut().find(|(p, _)| *p == id) {
                Some((_, total)) => *total += share,
                None => pools.push((id, share)),
            },
            None => kept.push((cid, share)),
        }
    }
    for (party_id, total) in pools {
        let args = [EventArg::Party(party_id), EventArg::Number(total as f64)];
        let total = world
            .run_callback(CallbackKind::ShareExperience, &args)
            .amount_or(total);
        let members: Vec<CreatureId> = world
            .parties
            .get(&party_id)
            .map_or_default(|p| p.members.clone());
        if members.is_empty() {
            continue;
        }
        let percent = if rules.bonus_percent > 0 && creature_exp > u64::from(rules.bonus_above_exp)
        {
            100 + u64::from(rules.bonus_percent)
        } else {
            100
        };
        let divisor = 100 * members.len() as u64;
        let each = (total.saturating_mul(percent)).div_ceil(divisor);
        kept.extend(members.into_iter().map(|m| (m, each)));
    }
    kept
}

/// Pack `onDeath` for the victim's registered events, after the native death
/// (TFS `Creature::onDeath`: `dropCorpse`, then `executeOnDeath` with the corpse).
pub(crate) fn fire_on_death(world: &mut GameWorld, victim: CreatureId, info: DeathEventInfo) {
    let names = world.script_event_names(victim);
    if names.is_empty() {
        return;
    }
    // A creature that left the world since its hit is no argument for a script.
    let present = |id: &CreatureId| world.creatures.contains_key(*id);
    let base = world.creatures.get(victim).map(|k| k.base());
    let killer = base.and_then(|b| b.last_hit_by).filter(present);
    let most_damage_killer = base
        .and_then(|b| b.damage_map.iter_active().max_by_key(|&(_, dmg, _)| dmg))
        .map(|(id, ..)| id)
        .filter(present);
    let info = DeathEventInfo {
        most_damage_killer,
        ..info
    };
    crate::lua::lend::with_script_world(world, |events| {
        events.on_death(victim, killer, info, &names);
    });
}

#[path = "death_character_reset.rs"]
pub(crate) mod character_reset;

#[cfg(test)]
#[path = "death_tests.rs"]
mod tests;
