//! 772 `ProcessSkills` — creature timer-skill tick on the `SkillTimeCounter` subsystem.
//!
//! C++ reference: `crmain.cc:1130` `ProcessSkills`, `crskill.cc` `TSkill*::Event`.

use tfs_rust_common::enums::{CombatType, ConditionType};

use crate::combat::{CombatDamage, CombatParams};
use crate::condition::{ConditionData, dot_tick_for_condition};
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player::flags::PLAYER_FLAG_CANNOT_BE_MUTED;
use crate::skill_timer::{TimerStep, uses_skill_timer_process};

/// 772 `TSkillPoison::SetTimer` AdditionalValue (`crskill.cc:1001-1013`):
/// `-1` → 50, then clamp to `[10, 1000]`.
pub(crate) fn poison_factor_percent(additional_value: i32) -> i32 {
    let v = if additional_value == -1 {
        50
    } else {
        additional_value
    };
    v.clamp(10, 1000)
}

struct DotEvent {
    origin: Option<CreatureId>,
    combat: CombatType,
    dmg: i32,
    cond_idx: Option<usize>,
    field_dot: bool,
}

impl GameWorld {
    /// C++ `ProcessSkills` — tick timer-skills for every creature (`crmain.cc:1130-1139`).
    ///
    /// Skip wild monsters / NPCs with an empty condition list: TFS timer-skills are conditions,
    /// so an empty list ≡ empty TimerList. Raid `LifeEndRound` is drained by IdleStimulus
    /// (`idle_stimulus.rs`), not ProcessSkills. Do not invent monster `SKILL_FED` regen.
    pub(crate) fn process_skills(&mut self) {
        self.scratch_creature_ids.clear();
        // `ProcessSkills` walks `CreatureList` (`crmain.cc:1130-1139`).
        let creatures = &self.creatures;
        self.scratch_creature_ids
            .extend(creatures.list_order().iter().copied().filter(|&id| {
                let Some(k) = creatures.get(id) else {
                    return false;
                };
                // A dead creature stays in `CreatureList` until it is removed, and
                // `ProcessSkills` still runs its timers (`crmain.cc:1130-1139`): a player
                // who dies under a Strength spell gets the skills back a round later.
                matches!(k, CreatureKind::Player(_)) || !k.base().active_conditions.is_empty()
            }));

        for cid in std::mem::take(&mut self.scratch_creature_ids) {
            let dead = self
                .creatures
                .get(cid)
                .is_none_or(|k| k.base().health <= 0 || k.base().is_dead);
            if dead {
                self.process_creature_skills(cid);
                continue;
            }
            // Fed before DoT (`crskill.cc` ProcessSkills: SKILL_FED Event then timer skills).
            let snap = self.combat_notify_snapshot(cid);
            let hp_before = self
                .creatures
                .get(cid)
                .map(|k| k.base().health)
                .unwrap_or(0);
            if self.process_player_fed_regen(cid) {
                let hp_after = self
                    .creatures
                    .get(cid)
                    .map(|k| k.base().health)
                    .unwrap_or(0);
                if hp_after != hp_before {
                    if let Some(snap) = snap {
                        self.notify_creature_healed(cid, snap);
                    } else {
                        self.send_player_stats(cid);
                    }
                } else {
                    // Mana-only (or HP already at cap): corpus mana is SendPlayerData only.
                    self.send_player_stats(cid);
                }
            }
            self.process_creature_skills(cid);
            self.process_player_soul_regen(cid);
            // CH-5: flood protection message buffer decrement (1500ms interval).
            self.process_player_message_buffer(cid);
        }
    }

    fn process_creature_skills(&mut self, cid: CreatureId) {
        // C2 — Track which condition index fired an Event for field re-extension.
        // (origin, combat_type, dmg, condition_index_for_field_extend)
        let mut dot_events: Vec<DotEvent> = Vec::new();
        let mut ended_ctypes: Vec<ConditionType> = Vec::new();
        let mut light_event = false;
        let mut speed_ended = false;
        let mut speed_timer_spent = false;
        let mut invis_ended = false;
        let mut invis_timer_spent = false;
        let mut outfit_ended = false;
        // 772 skill numbers whose `TStrengthImpact` timer reached `Cycle == 0` this round.
        let mut strength_ended: Vec<u32> = Vec::new();

        {
            let fire_interval = self.mechanics.profile.conditions.fire.ticks.max(1);
            let energy_interval = self.mechanics.profile.conditions.energy.ticks.max(1);
            let Some(kind) = self.creatures.get_mut(cid) else {
                return;
            };
            let base = kind.base_mut();
            let fire_origin = base.fire_damage_origin;
            let energy_origin = base.energy_damage_origin;
            let poison_origin = base.poison_damage_origin;
            let mut drunkenness = base.drunkenness;

            // 772 `TSkillBase::ProcessSkills` (`crskill.cc:1190-1203`): a spent timer is
            // swap-and-popped out at once and the slot it leaves is processed next.
            let mut idx = 0;
            while idx < base.active_conditions.len() {
                let mut remove = false;
                'body: {
                    let cond = &mut base.active_conditions[idx];
                    match cond.ctype {
                        ConditionType::Fire | ConditionType::Energy => {
                            let interval = if cond.ctype == ConditionType::Fire {
                                fire_interval
                            } else {
                                energy_interval
                            };
                            if cond.skill_max_count <= 0 {
                                cond.skill_max_count = interval;
                                cond.skill_count = interval;
                                if cond.timer_rounds_left.is_none() {
                                    cond.timer_rounds_left = Some(interval);
                                }
                                break 'body;
                            }
                            let mut timer = cond.skill_timer();
                            match timer.process() {
                                TimerStep::Expired => {
                                    remove = true;
                                    ended_ctypes.push(cond.ctype);
                                }
                                TimerStep::Event => {
                                    cond.set_skill_timer(timer);
                                    let combat = if cond.ctype == ConditionType::Fire {
                                        CombatType::Fire
                                    } else {
                                        CombatType::Energy
                                    };
                                    let origin = if cond.ctype == ConditionType::Fire {
                                        fire_origin
                                    } else {
                                        energy_origin
                                    };
                                    // Damage filled after this borrow (needs FormulaHooks).
                                    dot_events.push(DotEvent {
                                        origin,
                                        combat,
                                        dmg: 0,
                                        cond_idx: Some(idx),
                                        field_dot: cond.field_dot,
                                    });
                                }
                                TimerStep::Idle => cond.set_skill_timer(timer),
                            }
                        }
                        ConditionType::Poison => {
                            if cond.skill_max_count <= 0 {
                                cond.skill_max_count = 3;
                                cond.skill_count = 3;
                                break 'body;
                            }
                            let pool = match cond.data {
                                ConditionData::Damage { total_rank, .. } => total_rank,
                                _ => 0,
                            };
                            if pool <= 0 {
                                remove = true;
                                ended_ctypes.push(cond.ctype);
                                break 'body;
                            }
                            if cond.skill_count > 0 {
                                cond.skill_count -= 1;
                                break 'body;
                            }
                            cond.skill_count = cond.skill_max_count;
                            if let ConditionData::Damage {
                                total_rank,
                                factor_percent,
                            } = &mut cond.data
                            {
                                let fp = poison_factor_percent(*factor_percent);
                                let mut range = (*total_rank * fp) / 1000;
                                if range == 0 {
                                    range = if *total_rank > 0 { 1 } else { -1 };
                                }
                                *total_rank -= range;
                                dot_events.push(DotEvent {
                                    origin: poison_origin,
                                    combat: CombatType::Earth,
                                    dmg: range.abs(),
                                    cond_idx: Some(idx),
                                    field_dot: cond.field_dot,
                                });
                            }
                        }
                        // `TStrengthImpact` skill timers (`magic.cc:338`): `TSkill::Process`, and
                        // `TSkillProbe::Event` at `Cycle == 0` (`crskill.cc:641-658`).
                        ConditionType::Attributes => {
                            let mut timer = cond.skill_timer();
                            match timer.process() {
                                TimerStep::Expired => remove = true,
                                TimerStep::Event => {
                                    cond.set_skill_timer(timer);
                                    if timer.cycle == 0 {
                                        strength_ended.push(cond.sub_id);
                                    }
                                }
                                TimerStep::Idle => cond.set_skill_timer(timer),
                            }
                        }
                        ctype if uses_skill_timer_process(ctype) => {
                            let mut timer = cond.skill_timer();
                            match timer.process() {
                                TimerStep::Expired => {
                                    if ctype == ConditionType::Drunk {
                                        drunkenness = 0;
                                    }
                                    remove = true;
                                    if ctype == ConditionType::Invisible {
                                        // `TSkill::Process` on a spent illusion only runs
                                        // `CheckState`; `Event` already restored the outfit.
                                        invis_timer_spent = true;
                                    } else if matches!(
                                        ctype,
                                        ConditionType::Haste | ConditionType::Paralyze
                                    ) {
                                        // The speed was announced at the last `Event`
                                        // (`TSkillGoStrength::Event`, `crskill.cc:742-759`); the
                                        // spent timer only runs `CheckState` (`crskill.cc:3-8`).
                                        speed_timer_spent = true;
                                    } else {
                                        ended_ctypes.push(ctype);
                                    }
                                }
                                TimerStep::Event => {
                                    cond.set_skill_timer(timer);
                                    match ctype {
                                        ConditionType::Light => {
                                            if let ConditionData::Light { level, .. } =
                                                &mut cond.data
                                            {
                                                *level = timer.cycle.max(0) as u8;
                                            }
                                            light_event = true;
                                        }
                                        ConditionType::Haste | ConditionType::Paralyze
                                            if timer.cycle == 0 =>
                                        {
                                            speed_ended = true;
                                        }
                                        ConditionType::Invisible if timer.cycle == 0 => {
                                            invis_ended = true;
                                        }
                                        ConditionType::Drunk => {
                                            drunkenness = timer.cycle.max(0) as u32;
                                        }
                                        _ => {}
                                    }
                                }
                                TimerStep::Idle => cond.set_skill_timer(timer),
                            }
                        }
                        // `TSkillIllusion` from a `TOutfitImpact` (`crskill.cc:948-962`): the
                        // `Cycle` 1 -> 0 `Event` restores `OrgOutfit`; the spent timer is dropped
                        // without a packet.
                        ConditionType::Outfit if cond.skill_max_count > 0 => {
                            let mut timer = cond.skill_timer();
                            match timer.process() {
                                TimerStep::Expired => remove = true,
                                TimerStep::Event => {
                                    cond.set_skill_timer(timer);
                                    if timer.cycle == 0 {
                                        outfit_ended = true;
                                    }
                                }
                                TimerStep::Idle => cond.set_skill_timer(timer),
                            }
                        }
                        ConditionType::Outfit | ConditionType::Infight => {
                            if let Some(left) = cond.timer_rounds_left {
                                if left <= 1 {
                                    remove = true;
                                    ended_ctypes.push(cond.ctype);
                                } else {
                                    cond.timer_rounds_left = Some(left - 1);
                                }
                            } else if let ConditionData::Generic { ticks } = &mut cond.data {
                                if *ticks <= 0 {
                                    remove = true;
                                    ended_ctypes.push(cond.ctype);
                                } else {
                                    *ticks = (*ticks).saturating_sub(1000);
                                }
                            }
                        }
                        ConditionType::YellTicks
                        | ConditionType::Muted
                        | ConditionType::ChannelMutedTicks => {
                            if let Some(left) = cond.timer_rounds_left.as_mut() {
                                *left -= 1;
                            } else if let ConditionData::Generic { ticks } = &mut cond.data {
                                *ticks = (*ticks).saturating_sub(1000);
                            }
                        }
                        _ => {}
                    }
                }
                if remove {
                    base.active_conditions.swap_remove(idx);
                } else {
                    idx += 1;
                }
            }
            base.drunkenness = drunkenness;
        }

        let profile = self.mechanics.profile;
        for ev in &mut dot_events {
            if ev.combat != CombatType::Fire && ev.combat != CombatType::Energy {
                continue;
            }
            let ctype = if ev.combat == CombatType::Fire {
                ConditionType::Fire
            } else {
                ConditionType::Energy
            };
            let interval = if ctype == ConditionType::Fire {
                profile.conditions.fire.ticks
            } else {
                profile.conditions.energy.ticks
            }
            .max(1);
            let round = self
                .creatures
                .get(cid)
                .and_then(|k| {
                    k.base().active_conditions.iter().find_map(|c| {
                        if c.ctype == ctype {
                            c.timer_rounds_left.map(|t| interval - t)
                        } else {
                            None
                        }
                    })
                })
                .unwrap_or(0);
            if let Some((computed, _)) =
                dot_tick_for_condition(&profile, &self.mechanics.hooks, ctype, round)
            {
                ev.dmg = computed;
            }
        }

        for ev in dot_events {
            if ev.dmg <= 0 {
                continue;
            }
            let damage = CombatDamage {
                primary: (ev.combat, -ev.dmg),
                secondary: (CombatType::Physical, 0),
            };
            let params = CombatParams {
                skip_pvp_half: ev.field_dot,
                ..CombatParams::default()
            };
            // `TCreature::Damage` notifies inside `combat_execute_with_stimulus`.
            self.combat_execute_with_stimulus(ev.origin, cid, &damage, &params);

            // C2 — Field re-extension: 772 `TSkillPoison/Burning/Energy::Event` scans the
            // creature's tile for a matching AVOID field and increments `Cycle += 1`
            // (`crskill.cc:1030-1045,1062-1077,1088-1103`). C++ does this after Damage with
            // no survival check; later ProcessSkills ticks skip `is_dead` bodies.
            //
            // `Cycle` maps to different Rust fields per condition type:
            // - Poison: `ConditionData::Damage::total_rank` (the damage pool — `crskill.cc:983`)
            // - Fire/Energy: `ActiveCondition::timer_rounds_left` (tick countdown — `crskill.cc:187`)
            if let Some(idx) = ev.cond_idx
                && self.creatures.get(cid).is_some()
            {
                let field_kind = match ev.combat {
                    CombatType::Fire => Some(tfs_rust_content::items::FieldDamageType::Fire),
                    CombatType::Energy => Some(tfs_rust_content::items::FieldDamageType::Energy),
                    CombatType::Earth => Some(tfs_rust_content::items::FieldDamageType::Poison),
                    _ => None,
                };
                if let Some(kind) = field_kind
                    && self.creature_standing_on_field(cid, kind)
                    && let Some(kind) = self.creatures.get_mut(cid)
                {
                    let base = kind.base_mut();
                    if let Some(cond) = base.active_conditions.get_mut(idx) {
                        match cond.ctype {
                            ConditionType::Poison => {
                                // Poison `Cycle` = damage pool (`total_rank`).
                                if let ConditionData::Damage { total_rank, .. } = &mut cond.data {
                                    *total_rank += 1;
                                }
                            }
                            _ => {
                                // Fire/Energy `Cycle` = tick countdown.
                                if let Some(left) = cond.timer_rounds_left.as_mut() {
                                    *left += 1;
                                }
                            }
                        }
                    }
                }
            }
        }

        for skill in strength_ended {
            self.strength_timer_ended(cid, skill);
        }
        if light_event {
            self.sync_internal_light_from_conditions(cid);
            self.change_creature_light(cid);
        }
        if speed_ended {
            if let Some(kind) = self.creatures.get_mut(cid) {
                Self::recompute_speed_from_conditions(kind.base_mut());
            }
            // `TSkillGoStrength::Event` at `Cycle == 0`: `MDAct = 0`, `CheckState`, then
            // the speed (`crskill.cc:742-759`).
            if matches!(
                self.creatures.get(cid),
                Some(crate::creature::CreatureKind::Player(_))
            ) {
                self.send_player_icons(cid);
            }
            self.announce_creature_speed(cid);
        }
        if invis_ended {
            let (ghost, still_invisible) = match self.creatures.get(cid) {
                Some(crate::creature::CreatureKind::Player(p)) => {
                    (p.ghost_mode, p.base.is_invisible())
                }
                Some(kind) => (false, kind.base().is_invisible()),
                None => (false, false),
            };
            if !ghost && !still_invisible {
                self.announce_player_change_visible(cid, true);
            }
        }

        if let Some(kind) = self.creatures.get_mut(cid) {
            let base = kind.base_mut();
            // Remove expired `ConditionGeneric` (YellTicks, Muted, ChannelMutedTicks) after tick-down.
            base.active_conditions.retain(|c| {
                !matches!(
                    (c.ctype, &c.data),
                    (
                        ConditionType::YellTicks
                            | ConditionType::Muted
                            | ConditionType::ChannelMutedTicks,
                        ConditionData::Generic { ticks: 0 }
                    )
                )
            });
        }
        if outfit_ended {
            self.restore_illusion_outfit(cid);
        }
        if invis_timer_spent
            && matches!(
                self.creatures.get(cid),
                Some(crate::creature::CreatureKind::Player(_))
            )
        {
            self.send_player_icons(cid);
        }
        // PC-3a Phase 4b — client notifies on expiry (icons / speed / light / invis).
        // C++ `Player::onEndCondition` + `Condition*::endCondition`; speed via
        // `crskill.cc:366,741,761` `CREATURE_SPEED_CHANGED`.
        if speed_timer_spent {
            if let Some(kind) = self.creatures.get_mut(cid) {
                Self::recompute_speed_from_conditions(kind.base_mut());
            }
            if matches!(
                self.creatures.get(cid),
                Some(crate::creature::CreatureKind::Player(_))
            ) {
                self.send_player_icons(cid);
            }
        }
        ended_ctypes.sort_unstable_by_key(|c| *c as u8);
        ended_ctypes.dedup();
        for ctype in ended_ctypes {
            self.on_condition_ended(cid, ctype);
        }
    }

    /// 772 `TSkillSoulpoints` Process/Event — +1 soul per Interval (`crskill.cc:796-807`,
    /// `crcombat.cc:938-955` arm).
    fn process_player_soul_regen(&mut self, cid: CreatureId) {
        let gained = {
            let Some(CreatureKind::Player(p)) = self.creatures.get_mut(cid) else {
                return;
            };
            if p.soul_max_count <= 0 || p.soul_cycle <= 0 {
                return;
            }
            if p.soul_count > 0 {
                p.soul_count -= 1;
                return;
            }
            // Event — Change(1), then Count = MaxCount, Cycle -= 1.
            let soul_max = p.vocation_profile.soul_max.max(0);
            p.economy.soul = (p.economy.soul + 1).min(soul_max);
            p.soul_count = p.soul_max_count;
            p.soul_cycle -= 1;
            if p.soul_cycle <= 0 {
                p.soul_cycle = 0;
                p.soul_count = 0;
                p.soul_max_count = 0;
            }
            true
        };
        if gained {
            self.send_player_stats(cid);
        }
    }

    /// Keep `base.speed` aligned with vocation GoStrength after haste/paralyze changes.
    /// Effective walk/wire speed is `base_speed + var_speed + ConditionData::Speed`
    /// ([`crate::walk::walk_timing`] `creature_effective_speed_for_step`) — do not bake
    /// condition deltas into `base.speed` or they double-count.
    pub(crate) fn recompute_speed_from_conditions(base: &mut crate::creature::CreatureBase) {
        base.speed = base.base_speed;
    }

    /// C++ `Player::onThink` message buffer tick — `player.cpp:1314-1318`.
    ///
    /// Accumulates the `ProcessSkills` interval (1000ms) and calls `addMessageBuffer`
    /// every 1500ms to decrement the flood protection buffer count.
    fn process_player_message_buffer(&mut self, cid: CreatureId) {
        let has_cannot_be_muted_flag = self.player_has_flag(cid, PLAYER_FLAG_CANNOT_BE_MUTED);

        // C++ `MessageBufferTicks += interval;` — `player.cpp:1314`.
        // `ProcessSkills` fires every ~1000ms, so we add 1000ms per tick.
        if let Some(CreatureKind::Player(p)) = self.creatures.get_mut(cid) {
            p.message_buffer_ticks += 1000;

            // C++ `if (MessageBufferTicks >= 1500) { MessageBufferTicks = 0; addMessageBuffer(); }`
            // — `player.cpp:1315-1318`.
            if p.message_buffer_ticks >= 1500 {
                p.message_buffer_ticks = 0;
                let max_buffer = self.chat_config.max_message_buffer as i32;

                // C++ `if (MessageBufferCount > 0 && g_config.getNumber(ConfigManager::MAX_MESSAGEBUFFER) != 0 && !hasFlag(PlayerFlag_CannotBeMuted))`
                // — `player.cpp:1352`.
                if !has_cannot_be_muted_flag && max_buffer != 0 && p.message_buffer_count > 0 {
                    p.message_buffer_count -= 1;
                }
            }
        }
    }

    /// 772 `TSkillFed` (`crskill.cc:819-877`): decrement Cycle first; PZ skips Event
    /// (no HP/mana) but the timer still drains. Returns `true` when an HP or mana
    /// grant was due (even if already at cap — corpus still `SendPlayerData`).
    fn process_player_fed_regen(&mut self, cid: CreatureId) -> bool {
        let (food_remaining, pos) = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => (p.food_remaining, p.base.position),
            _ => return false,
        };
        // Food-remaining gate — `SKILL_FED` inactive (`crskill.cc:180`).
        if food_remaining == 0 {
            return false;
        }

        // `TSkill::Process` decrements `Cycle` then calls `Event` (`crskill.cc:186-191`).
        let timer = food_remaining - 1;
        if let Some(CreatureKind::Player(p)) = self.creatures.get_mut(cid) {
            p.food_remaining = timer;
        }

        // PZ gate — `crskill.cc:819` (Event only; Cycle already decremented).
        if self.tile_in_protection_zone(pos) {
            return false;
        }

        // `GetActiveProfession` — a free account on a promoted row uses the base vocation.
        let voc_id = self.player_active_vocation_id(cid).unwrap_or(0);
        let (hp_ticks, hp_amount, mana_ticks, mana_amount) =
            self.vocations.fed_regen_params(voc_id);

        let hp_gain = if hp_ticks > 0 && timer % hp_ticks == 0 {
            hp_amount
        } else {
            0
        };
        let mana_gain = if mana_ticks > 0 && timer % mana_ticks == 0 {
            mana_amount
        } else {
            0
        };
        if hp_gain == 0 && mana_gain == 0 {
            return false;
        }

        if let Some(CreatureKind::Player(p)) = self.creatures.get_mut(cid) {
            if hp_gain > 0 {
                p.base.health = (p.base.health + hp_gain).min(p.base.max_health);
            }
            if mana_gain > 0 {
                p.mana = (p.mana + mana_gain).min(p.max_mana);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::poison_factor_percent;

    use tfs_rust_common::enums::ConditionType;
    use tfs_rust_common::{ConnId, Position, ZoneType};

    use tfs_rust_content::vocations::{VocationDef, VocationRegistry};

    use crate::combat::{CombatParams, apply_condition};
    use crate::condition::{
        ActiveCondition, ConditionData, DRINK_DRUNK_INTERVAL, add_condition_merge,
        apply_drink_drunk_stack,
    };
    use crate::creature::CreatureKind;
    use crate::map::Map;
    use crate::test_world::support::{
        beat_driven_test_world, ensure_walkable_tile, insert_player, test_player,
    };
    use crate::tile::{Tile, TileBody};

    #[test]
    fn fire_condition_ticks_damage_and_expires() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let player = insert_player(&mut world, test_player("Pyro", pos));

        apply_condition(
            &mut world.creatures,
            player,
            ActiveCondition {
                id: 1,
                sub_id: 0,
                ctype: ConditionType::Fire,
                data: ConditionData::Damage {
                    total_rank: 10,
                    factor_percent: 0,
                },
                // Count=0 MaxCount=1 → Event every ProcessSkills (fast unit test).
                timer_rounds_left: Some(2),
                skill_count: 0,
                skill_max_count: 1,
                field_dot: false,
            },
        );

        world.process_skills();
        let hp1 = world.creatures.get(player).unwrap().base().health;
        assert!(hp1 < 150, "fire tick should deal damage");

        world.process_skills(); // Count 1 → 0
        world.process_skills(); // second Event
        let hp2 = world.creatures.get(player).unwrap().base().health;
        assert!(hp2 < hp1, "second fire tick should deal more damage");

        world.process_skills();
        let has_fire = world.creatures.get(player).is_some_and(|k| {
            k.base()
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::Fire)
        });
        assert!(!has_fire, "fire condition should expire after ticks");
    }

    /// Fire DoT Events only every `MaxCount` ProcessSkills rounds (772 `crskill.cc:186-193`).
    #[test]
    fn fire_condition_respects_skill_max_count_interval() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let player = insert_player(&mut world, test_player("Smolder", pos));

        apply_condition(
            &mut world.creatures,
            player,
            ActiveCondition {
                id: 1,
                sub_id: 0,
                ctype: ConditionType::Fire,
                data: ConditionData::Damage {
                    total_rank: 10,
                    factor_percent: 0,
                },
                timer_rounds_left: Some(3),
                skill_count: 2,
                skill_max_count: 2,
                field_dot: false,
            },
        );

        let hp0 = world.creatures.get(player).unwrap().base().health;
        world.process_skills(); // count 2→1
        assert_eq!(
            world.creatures.get(player).unwrap().base().health,
            hp0,
            "no damage while Count > 0"
        );
        world.process_skills(); // count 1→0
        assert_eq!(
            world.creatures.get(player).unwrap().base().health,
            hp0,
            "still no damage on final countdown"
        );
        world.process_skills(); // Count<=0 → Event
        let hp1 = world.creatures.get(player).unwrap().base().health;
        assert!(hp1 < hp0, "damage on Event when Count hits 0");
    }

    #[test]
    fn fire_icon_clears_one_tick_after_last_hit() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let player = insert_player(&mut world, test_player("Ember", pos));

        apply_condition(
            &mut world.creatures,
            player,
            ActiveCondition {
                id: 1,
                sub_id: 0,
                ctype: ConditionType::Fire,
                data: ConditionData::Damage {
                    total_rank: 10,
                    factor_percent: 0,
                },
                timer_rounds_left: Some(1),
                skill_count: 0,
                skill_max_count: 1,
                field_dot: false,
            },
        );

        world.process_skills(); // Event, Cycle 1→0, still listed (L11)
        let still = world.creatures.get(player).is_some_and(|k| {
            k.base()
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::Fire)
        });
        assert!(still, "fire stays one tick after last Event");
        world.process_skills(); // Expired
        let gone = world.creatures.get(player).is_some_and(|k| {
            k.base()
                .active_conditions
                .iter()
                .all(|c| c.ctype != ConditionType::Fire)
        });
        assert!(gone, "fire removed the tick after last Event");
    }

    #[test]
    fn manashield_icon_off_at_202() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let player = insert_player(&mut world, test_player("Shield", pos));
        apply_condition(
            &mut world.creatures,
            player,
            ActiveCondition {
                id: 0,
                sub_id: 0,
                ctype: ConditionType::ManaShield,
                data: ConditionData::Generic { ticks: 200_000 },
                timer_rounds_left: Some(1),
                skill_count: 200,
                skill_max_count: 200,
                field_dot: false,
            },
        );
        let has_shield = |world: &crate::game_world::GameWorld| {
            world.creatures.get(player).is_some_and(|k| {
                k.base()
                    .active_conditions
                    .iter()
                    .any(|c| c.ctype == ConditionType::ManaShield)
            })
        };
        for _ in 0..201 {
            world.process_skills();
        }
        assert!(
            has_shield(&world),
            "manashield still listed at last Event (icon on)"
        );
        world.process_skills(); // 202 Expired / CheckState
        assert!(!has_shield(&world), "manashield gone at 202 (icon off)");
    }

    #[test]
    fn utevo_lux_radius_drops_at_tick_84() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let player = insert_player(&mut world, test_player("Lux", pos));
        let t = crate::skill_timer::light_timer(6, &world.mechanics.profile.skill_timers);
        apply_condition(
            &mut world.creatures,
            player,
            ActiveCondition {
                id: 0,
                sub_id: 0,
                ctype: ConditionType::Light,
                data: ConditionData::Light {
                    level: t.cycle as u8,
                    color: 215,
                },
                timer_rounds_left: Some(t.cycle),
                skill_count: t.count,
                skill_max_count: t.max_count,
                field_dot: false,
            },
        );
        world.on_condition_started(player, ConditionType::Light);
        let level = |world: &crate::game_world::GameWorld| match world.creatures.get(player) {
            Some(CreatureKind::Player(p)) => p.internal_light.level,
            _ => 0,
        };
        assert_eq!(level(&world), 6);
        for _ in 0..83 {
            world.process_skills();
        }
        assert_eq!(level(&world), 6, "no shrink while Count > 0");
        world.process_skills(); // Event at tick 84
        assert_eq!(level(&world), 5);
    }

    #[test]
    fn poison_drains_pool_by_factor_percent_per_event() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let player = insert_player(&mut world, test_player("Snake", pos));

        let mut conds = vec![ActiveCondition {
            id: 1,
            sub_id: 0,
            ctype: ConditionType::Poison,
            data: ConditionData::Damage {
                total_rank: 20,
                factor_percent: 50,
            },
            timer_rounds_left: None,
            skill_count: 0,
            skill_max_count: 1, // Event every ProcessSkills for this unit test
            field_dot: false,
        }];
        add_condition_merge(
            &mut conds,
            ActiveCondition {
                id: 1,
                sub_id: 0,
                ctype: ConditionType::Poison,
                data: ConditionData::Damage {
                    total_rank: 20,
                    factor_percent: 50,
                },
                timer_rounds_left: None,
                skill_count: 0,
                skill_max_count: 1,
                field_dot: false,
            },
        );
        if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(player) {
            p.base.active_conditions = conds;
        }

        world.process_skills();
        let rank = world
            .creatures
            .get(player)
            .and_then(|k| {
                k.base().active_conditions.iter().find_map(|c| {
                    if c.ctype == ConditionType::Poison {
                        if let ConditionData::Damage { total_rank, .. } = c.data {
                            Some(total_rank)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                })
            })
            .unwrap_or(0);
        // 772 `TSkillPoison::Process` (`crskill.cc:977`): `Range = (Cycle * 50) / 1000 = 1`.
        // Pool drains by exactly the damage dealt: 20 - 1 = 19.
        assert_eq!(
            rank, 19,
            "poison pool drains by 5% per Event (factor_percent=50, /1000)"
        );
    }

    #[test]
    fn poison_factor_percent_minus_one_is_50_then_clamped() {
        assert_eq!(poison_factor_percent(-1), 50);
        assert_eq!(poison_factor_percent(0), 10);
        assert_eq!(poison_factor_percent(9), 10);
        assert_eq!(poison_factor_percent(10), 10);
        assert_eq!(poison_factor_percent(50), 50);
        assert_eq!(poison_factor_percent(1000), 1000);
        assert_eq!(poison_factor_percent(1001), 1000);
    }

    fn none_vocation_db() -> Arc<VocationRegistry> {
        let mut vocations = HashMap::new();
        vocations.insert(
            0u16,
            VocationDef {
                id: 0,
                client_id: 0,
                name: "None".into(),
                description: "none".into(),
                from_vocation: 0,
                gain_cap: 10,
                gain_hp: 5,
                gain_mana: 5,
                gain_hp_ticks: 6,
                gain_hp_amount: 1,
                gain_mana_ticks: 6,
                gain_mana_amount: 2,
                mana_multiplier: 4.0,
                attack_speed_ms: 2000,
                base_speed: 70,
                soul_max: 100,
                gain_soul_ticks: 120,
                allow_pvp: false,
                base_hp: 150,
                base_mana: 0,
                base_cap: 400,
                formula: tfs_rust_content::vocations::VocationFormula::default(),
                skill_multipliers: [1.5, 2.0, 2.0, 2.0, 2.0, 1.5, 1.1],
            },
        );
        Arc::new(VocationRegistry { vocations })
    }

    /// Build a `VocationRegistry` with a single knight vocation (id=4) matching
    /// `data/XML/vocations.xml`: `gainhpticks=6 gainhpamount=1 gainmanaticks=6 gainmanaamount=2`.
    fn knight_vocation_db() -> Arc<VocationRegistry> {
        let mut vocations = HashMap::new();
        vocations.insert(
            4u16,
            VocationDef {
                id: 4,
                client_id: 1,
                name: "Knight".into(),
                description: "a knight".into(),
                from_vocation: 4,
                gain_cap: 25,
                gain_hp: 15,
                gain_mana: 5,
                gain_hp_ticks: 6,
                gain_hp_amount: 1,
                gain_mana_ticks: 6,
                gain_mana_amount: 2,
                mana_multiplier: 3.0,
                attack_speed_ms: 2000,
                base_speed: 70,
                soul_max: 100,
                gain_soul_ticks: 120,
                allow_pvp: false,
                base_hp: 150,
                base_mana: 0,
                base_cap: 400,
                formula: tfs_rust_content::vocations::VocationFormula::default(),
                skill_multipliers: [1.1, 1.1, 1.1, 1.1, 1.4, 1.1, 1.1],
            },
        );
        Arc::new(VocationRegistry { vocations })
    }

    /// Knight (id 4, HP every 6) and elite knight (id 8, HP every 4).
    fn knight_and_elite_db() -> Arc<VocationRegistry> {
        let mut vocations = HashMap::new();
        vocations.insert(
            4u16,
            VocationDef {
                id: 4,
                client_id: 1,
                name: "Knight".into(),
                description: "a knight".into(),
                from_vocation: 4,
                gain_cap: 25,
                gain_hp: 15,
                gain_mana: 5,
                gain_hp_ticks: 6,
                gain_hp_amount: 1,
                gain_mana_ticks: 6,
                gain_mana_amount: 2,
                mana_multiplier: 3.0,
                attack_speed_ms: 2000,
                base_speed: 70,
                soul_max: 100,
                gain_soul_ticks: 120,
                allow_pvp: false,
                base_hp: 150,
                base_mana: 0,
                base_cap: 400,
                formula: tfs_rust_content::vocations::VocationFormula::default(),
                skill_multipliers: [1.1, 1.1, 1.1, 1.1, 1.4, 1.1, 1.1],
            },
        );
        vocations.insert(
            8u16,
            VocationDef {
                id: 8,
                client_id: 1,
                name: "Elite Knight".into(),
                description: "an elite knight".into(),
                from_vocation: 4,
                gain_cap: 25,
                gain_hp: 15,
                gain_mana: 5,
                gain_hp_ticks: 4,
                gain_hp_amount: 1,
                gain_mana_ticks: 6,
                gain_mana_amount: 2,
                mana_multiplier: 3.0,
                attack_speed_ms: 2000,
                base_speed: 70,
                soul_max: 200,
                gain_soul_ticks: 15,
                allow_pvp: false,
                base_hp: 150,
                base_mana: 0,
                base_cap: 400,
                formula: tfs_rust_content::vocations::VocationFormula::default(),
                skill_multipliers: [1.1, 1.1, 1.1, 1.1, 1.4, 1.1, 1.1],
            },
        );
        Arc::new(VocationRegistry { vocations })
    }

    /// Insert a protection-zone ground tile at `pos` (mirrors `ensure_walkable_tile`
    /// but with `ZoneType::Protection` — `crskill.cc:819` PZ gate).
    fn ensure_pz_tile(map: &mut Map, pos: Position, ground_type: u16) {
        map.insert_tile(
            pos,
            Tile::Normal(TileBody {
                ground: Some(ground_type),

                ground_item: None,
                stacks: None,
                flags: 0,
                zone: ZoneType::Protection,
            }),
        );
    }

    /// F3: `TSkillFed::Event` regen reads `gainhpticks`/`gainmanaticks`/amounts from
    /// `vocations.lua` (via `VocationRegistry`), keys the modulo off the decrementing
    /// food counter, and regenerates HP/mana while food remains (`crskill.cc:812-885`).
    #[test]
    fn fed_regen_uses_vocation_xml_params_and_food_counter() {
        let mut world = beat_driven_test_world();
        world.vocations = knight_vocation_db();

        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);

        let mut player = test_player("Knight", pos);
        player.vocation_id = 4;
        player.base.health = 90;
        player.base.max_health = 100;
        player.mana = 40;
        player.max_mana = 50;
        player.food_remaining = 12;
        let pid = insert_player(&mut world, player);

        // 12 ticks: regen fires at food_remaining=6 and =0 (knight 6/6 cadence),
        // giving +2 HP / +4 mana, and the food counter drains to 0.
        for _ in 0..12 {
            world.process_skills();
        }
        let p = world.creatures.get(pid).unwrap();
        assert_eq!(
            p.base().health,
            92,
            "knight should gain 2 HP over 12 fed ticks"
        );
        let CreatureKind::Player(p) = world.creatures.get(pid).unwrap() else {
            panic!("not a player");
        };
        assert_eq!(p.mana, 44, "knight should gain 4 mana over 12 fed ticks");
        assert_eq!(p.food_remaining, 0, "food counter should drain to 0");

        // Food exhausted ⇒ `SKILL_FED` inactive ⇒ no further regen (`crskill.cc:180`).
        for _ in 0..6 {
            world.process_skills();
        }
        let p = world.creatures.get(pid).unwrap();
        assert_eq!(p.base().health, 92, "no regen after food runs out");
    }

    /// Free-account promotion uses the base vocation's fed ticks (`GetActiveProfession`).
    #[test]
    fn fed_regen_free_promoted_uses_base_vocation() {
        let mut world = beat_driven_test_world();
        world.vocations = knight_and_elite_db();

        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);

        let mut player = test_player("Elite", pos);
        player.vocation_id = 8;
        player.premium_ends_at = 0;
        player.base.health = 90;
        player.base.max_health = 100;
        player.food_remaining = 12;
        let pid = insert_player(&mut world, player);

        for _ in 0..12 {
            world.process_skills();
        }
        let health = world.creatures.get(pid).unwrap().base().health;
        // Knight cadence (6): grants at food 6 and 0 → +2. Elite cadence (4) would be +3.
        assert_eq!(health, 92, "free elite knight regenerates as a knight");

        let mut premium = beat_driven_test_world();
        premium.vocations = knight_and_elite_db();
        let prem_pos = Position::new(110, 100, 7);
        ensure_walkable_tile(&mut premium.map, prem_pos, 150);
        let mut player = test_player("Prem", prem_pos);
        player.vocation_id = 8;
        player.premium_ends_at = u32::MAX;
        player.base.health = 90;
        player.base.max_health = 100;
        player.food_remaining = 12;
        let pid = insert_player(&mut premium, player);
        for _ in 0..12 {
            premium.process_skills();
        }
        assert_eq!(
            premium.creatures.get(pid).unwrap().base().health,
            93,
            "premium elite knight keeps the promoted cadence"
        );
    }

    /// `TSkillFed::Event` grants 2 mana for profession 0 (`crskill.cc:880-882`).
    #[test]
    fn fed_regen_no_profession_grants_two_mana() {
        let mut world = beat_driven_test_world();
        world.vocations = none_vocation_db();

        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let mut player = test_player("Rook", pos);
        player.vocation_id = 0;
        player.base.health = 90;
        player.base.max_health = 100;
        player.mana = 40;
        player.max_mana = 50;
        // timer = food_remaining - 1; 1 → 0, and 0 % 6 == 0.
        player.food_remaining = 1;
        let pid = insert_player(&mut world, player);
        world.process_skills();
        let CreatureKind::Player(p) = world.creatures.get(pid).unwrap() else {
            panic!("not a player");
        };
        assert_eq!(p.mana, 42, "profession none mana Change(2)");
        assert_eq!(p.base.health, 91, "profession none still gains 1 HP");
    }

    /// F3: `TSkillFed::Event` returns early inside a protection zone (`crskill.cc:819`).
    #[test]
    fn fed_regen_skipped_in_protection_zone() {
        let mut world = beat_driven_test_world();
        world.vocations = knight_vocation_db();

        let pos = Position::new(100, 100, 7);
        ensure_pz_tile(&mut world.map, pos, 150);

        let mut player = test_player("PzKnight", pos);
        player.vocation_id = 4;
        player.base.health = 90;
        player.base.max_health = 100;
        player.mana = 40;
        player.max_mana = 50;
        player.food_remaining = 12;
        let pid = insert_player(&mut world, player);

        for _ in 0..12 {
            world.process_skills();
        }
        let p = world.creatures.get(pid).unwrap();
        assert_eq!(p.base().health, 90, "no HP regen inside a protection zone");
        let CreatureKind::Player(p) = world.creatures.get(pid).unwrap() else {
            panic!("not a player");
        };
        assert_eq!(p.mana, 40, "no mana regen inside a protection zone");
        assert_eq!(
            p.food_remaining, 0,
            "PZ skips Event but Cycle still decrements (`crskill.cc:186-191`)"
        );
    }

    /// F3: food Cycle still drains in PZ even when Event is skipped.
    #[test]
    fn fed_timer_drains_in_pz_without_regen() {
        let mut world = beat_driven_test_world();
        world.vocations = knight_vocation_db();

        let pos = Position::new(100, 100, 7);
        ensure_pz_tile(&mut world.map, pos, 150);

        let mut player = test_player("PzDrain", pos);
        player.vocation_id = 4;
        player.base.health = 90;
        player.base.max_health = 100;
        player.mana = 40;
        player.max_mana = 50;
        player.food_remaining = 12;
        let pid = insert_player(&mut world, player);

        world.process_skills();
        let CreatureKind::Player(p) = world.creatures.get(pid).unwrap() else {
            panic!("not a player");
        };
        assert_eq!(p.food_remaining, 11);
        assert_eq!(p.base.health, 90);
        assert_eq!(p.mana, 40);
    }

    /// H2: HP/mana grant enqueues stats (and health bar on HP gain).
    #[test]
    fn fed_regen_enqueues_stats_packet() {
        let mut world = beat_driven_test_world();
        world.vocations = knight_vocation_db();

        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);

        let mut player = test_player("StatsKnight", pos);
        player.vocation_id = 4;
        player.base.health = 90;
        player.base.max_health = 100;
        player.mana = 40;
        player.max_mana = 50;
        player.food_remaining = 7; // decrement → 6, 6 % 6 == 0
        let pid = insert_player(&mut world, player);
        let conn = ConnId(1);
        world.register_conn_mapping(conn, pid);

        world.process_skills();
        assert!(
            world
                .pending_outgoing
                .get(&conn)
                .is_some_and(|p| !p.is_empty()),
            "fed HP/mana grant must enqueue stats (and health bar)"
        );
        let CreatureKind::Player(p) = world.creatures.get(pid).unwrap() else {
            panic!("not a player");
        };
        assert_eq!(p.base.health, 91);
        assert_eq!(p.mana, 42);
    }

    #[test]
    fn fed_regen_enqueues_stats_at_cap() {
        let mut world = beat_driven_test_world();
        world.vocations = knight_vocation_db();

        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);

        let mut player = test_player("FullKnight", pos);
        player.vocation_id = 4;
        player.base.health = 100;
        player.base.max_health = 100;
        player.mana = 50;
        player.max_mana = 50;
        player.food_remaining = 7;
        let pid = insert_player(&mut world, player);
        let conn = ConnId(1);
        world.register_conn_mapping(conn, pid);

        world.process_skills();
        assert!(
            world
                .pending_outgoing
                .get(&conn)
                .is_some_and(|p| !p.is_empty()),
            "due grant at cap still SendPlayerData"
        );
    }

    /// H2 / L12: fed Event runs before fire DoT so 1 HP + due regen survives lethal fire.
    #[test]
    fn fed_regen_runs_before_dot_tick() {
        let mut world = beat_driven_test_world();
        world.vocations = knight_vocation_db();
        world.mechanics.profile.conditions.fire.dmg = 1;

        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);

        let mut player = test_player("FedFirst", pos);
        player.vocation_id = 4;
        player.base.health = 1;
        player.base.max_health = 100;
        player.mana = 40;
        player.max_mana = 50;
        player.food_remaining = 7; // due +1 HP this tick
        let pid = insert_player(&mut world, player);

        apply_condition(
            &mut world.creatures,
            pid,
            ActiveCondition {
                id: 1,
                sub_id: 0,
                ctype: ConditionType::Fire,
                data: ConditionData::Damage {
                    total_rank: 10,
                    factor_percent: 0,
                },
                timer_rounds_left: Some(2),
                skill_count: 0,
                skill_max_count: 1,
                field_dot: false,
            },
        );

        world.process_skills();
        let hp = world.creatures.get(pid).unwrap().base().health;
        assert!(
            hp > 0,
            "fed +1 before 1-dmg fire must leave the player alive, got {hp}"
        );
        assert_eq!(hp, 1, "1 HP + 1 regen − 1 fire");
    }

    /// F3: with no food remaining, `SKILL_FED` is inactive and no regen occurs
    /// (`crskill.cc:180`, `crskill.cc:877`).
    #[test]
    fn fed_regen_skipped_when_food_exhausted() {
        let mut world = beat_driven_test_world();
        world.vocations = knight_vocation_db();

        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);

        let mut player = test_player("Hungry", pos);
        player.vocation_id = 4;
        player.base.health = 90;
        player.base.max_health = 100;
        player.mana = 40;
        player.max_mana = 50;
        player.food_remaining = 0;
        let pid = insert_player(&mut world, player);

        for _ in 0..12 {
            world.process_skills();
        }
        let p = world.creatures.get(pid).unwrap();
        assert_eq!(p.base().health, 90, "no regen with food_remaining = 0");
        let CreatureKind::Player(p) = world.creatures.get(pid).unwrap() else {
            panic!("not a player");
        };
        assert_eq!(p.mana, 40, "no mana regen with food_remaining = 0");
    }

    /// G1 — soul regen armed when exp share ≥ attacker level (`crcombat.cc:938-955`).
    #[test]
    fn soul_regen_armed_when_exp_at_least_level() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let mut player = test_player("Soulful", pos);
        player.level = 8;
        player.vocation_profile.gain_soul_ticks = 120;
        player.economy.soul = 0;
        player.vocation_profile.soul_max = 100;
        assert_eq!(player.soul_cycle, 0);
        player.arm_soul_regen_timer();
        assert_eq!(player.soul_max_count, 120);
        assert_eq!(player.soul_cycle, 240 / 120);
        assert_eq!(player.soul_count, 120);

        // Promoted interval.
        player.vocation_profile.gain_soul_ticks = 15;
        player.soul_cycle = 0;
        player.soul_count = 0;
        player.soul_max_count = 0;
        player.arm_soul_regen_timer();
        assert_eq!(player.soul_max_count, 15);
        assert_eq!(player.soul_cycle, 240 / 15);
    }

    /// B7 — weaker poison stimulates but does not re-arm (`crmain.cc:586-590`).
    #[test]
    fn weaker_poison_does_not_override_stronger() {
        use crate::combat::CombatDamage;
        use tfs_rust_common::enums::CombatType;

        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let victim = insert_player(&mut world, test_player("Poisoned", pos));
        let attacker = insert_player(
            &mut world,
            test_player("Spider", Position::new(101, 100, 7)),
        );
        ensure_walkable_tile(&mut world.map, Position::new(101, 100, 7), 150);

        let _ = world.combat_execute_with_stimulus(
            Some(attacker),
            victim,
            &CombatDamage {
                primary: (CombatType::PoisonPeriodic, -50),
                secondary: (CombatType::Undefined, 0),
            },
            &CombatParams::default(),
        );
        let rank_before = world
            .creatures
            .get(victim)
            .unwrap()
            .base()
            .active_conditions
            .iter()
            .find_map(|c| match (&c.ctype, &c.data) {
                (ConditionType::Poison, ConditionData::Damage { total_rank, .. }) => {
                    Some(*total_rank)
                }
                _ => None,
            })
            .expect("strong poison armed");
        assert_eq!(rank_before, 50);

        let _ = world.combat_execute_with_stimulus(
            Some(attacker),
            victim,
            &CombatDamage {
                primary: (CombatType::PoisonPeriodic, -10),
                secondary: (CombatType::Undefined, 0),
            },
            &CombatParams::default(),
        );
        let rank_after = world
            .creatures
            .get(victim)
            .unwrap()
            .base()
            .active_conditions
            .iter()
            .find_map(|c| match (&c.ctype, &c.data) {
                (ConditionType::Poison, ConditionData::Damage { total_rank, .. }) => {
                    Some(*total_rank)
                }
                _ => None,
            })
            .expect("poison still present");
        assert_eq!(rank_after, 50, "weaker poison must not override");
    }

    /// B7 — fire periodic always re-arms Cycle (`crmain.cc:596-603`).
    #[test]
    fn fire_periodic_rearms_unconditionally() {
        use crate::combat::CombatDamage;
        use tfs_rust_common::enums::CombatType;

        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let victim = insert_player(&mut world, test_player("Burning", pos));

        let _ = world.combat_execute_with_stimulus(
            None,
            victim,
            &CombatDamage {
                primary: (CombatType::FirePeriodic, -20), // Cycle = 2
                secondary: (CombatType::Undefined, 0),
            },
            &CombatParams::default(),
        );
        let cycle1 = world
            .creatures
            .get(victim)
            .unwrap()
            .base()
            .active_conditions
            .iter()
            .find(|c| c.ctype == ConditionType::Fire)
            .and_then(|c| c.timer_rounds_left)
            .expect("fire armed");
        assert_eq!(cycle1, 2);

        let _ = world.combat_execute_with_stimulus(
            None,
            victim,
            &CombatDamage {
                primary: (CombatType::FirePeriodic, -80), // Cycle = 8
                secondary: (CombatType::Undefined, 0),
            },
            &CombatParams::default(),
        );
        let cycle2 = world
            .creatures
            .get(victim)
            .unwrap()
            .base()
            .active_conditions
            .iter()
            .find(|c| c.ctype == ConditionType::Fire)
            .and_then(|c| c.timer_rounds_left)
            .expect("fire re-armed");
        assert_eq!(cycle2, 8, "fire must re-arm unconditionally");
    }

    /// B7 — PvP halving excludes `*_PERIODIC` arming hits (`crmain.cc:497-502`).
    #[test]
    fn pvp_periodic_damage_not_halved() {
        use crate::combat::CombatDamage;
        use tfs_rust_common::enums::CombatType;

        let mut world = beat_driven_test_world();
        let a_pos = Position::new(100, 100, 7);
        let b_pos = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, a_pos, 150);
        ensure_walkable_tile(&mut world.map, b_pos, 150);
        let attacker = insert_player(&mut world, test_player("A", a_pos));
        let victim = insert_player(&mut world, test_player("B", b_pos));

        let _ = world.combat_execute_with_stimulus(
            Some(attacker),
            victim,
            &CombatDamage {
                primary: (CombatType::PoisonPeriodic, -40),
                secondary: (CombatType::Undefined, 0),
            },
            &CombatParams::default(),
        );
        let rank = world
            .creatures
            .get(victim)
            .unwrap()
            .base()
            .active_conditions
            .iter()
            .find_map(|c| match (&c.ctype, &c.data) {
                (ConditionType::Poison, ConditionData::Damage { total_rank, .. }) => {
                    Some(*total_rank)
                }
                _ => None,
            })
            .expect("poison armed at full strength");
        assert_eq!(rank, 40, "periodic arming must not be PvP-halved");
    }

    /// B7 — DoT Event ticks credit stored origin on the damage map (`crskill.cc` Events).
    #[test]
    fn dot_kill_credits_origin() {
        use crate::combat::CombatDamage;
        use tfs_rust_common::enums::CombatType;

        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let mut victim_p = test_player("Victim", pos);
        victim_p.base.health = 1;
        victim_p.base.max_health = 1;
        let victim = insert_player(&mut world, victim_p);
        let attacker = insert_player(
            &mut world,
            test_player("Origin", Position::new(101, 100, 7)),
        );
        ensure_walkable_tile(&mut world.map, Position::new(101, 100, 7), 150);

        let _ = world.combat_execute_with_stimulus(
            Some(attacker),
            victim,
            &CombatDamage {
                primary: (CombatType::PoisonPeriodic, -30),
                secondary: (CombatType::Undefined, 0),
            },
            &CombatParams::default(),
        );
        assert_eq!(
            world
                .creatures
                .get(victim)
                .unwrap()
                .base()
                .poison_damage_origin,
            Some(attacker)
        );

        // Force an immediate poison Event (Count already 0).
        if let Some(kind) = world.creatures.get_mut(victim) {
            if let Some(cond) = kind
                .base_mut()
                .active_conditions
                .iter_mut()
                .find(|c| c.ctype == ConditionType::Poison)
            {
                cond.skill_count = 0;
                cond.skill_max_count = 3;
            }
        }
        world.process_skills();
        let map_dmg = world
            .creatures
            .get(victim)
            .map(|k| k.base().damage_map.damage_by(attacker))
            .unwrap_or(0);
        if world.creatures.contains_key(victim) {
            assert!(map_dmg > 0, "poison Event must credit poison_damage_origin");
        }
    }

    /// C1 — 772 `TSkillPoison::Process` (`crskill.cc:977`): `Range = (Cycle * 50) / 1000`.
    /// Strength 100 → first Event deals 5, pool → 95.
    #[test]
    fn poison_event_deals_five_percent_of_pool() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let mut p = test_player("Pool", pos);
        p.base.health = 1000;
        p.base.max_health = 1000;
        let player = insert_player(&mut world, p);

        if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(player) {
            p.base.active_conditions.push(ActiveCondition {
                id: 1,
                sub_id: 0,
                ctype: ConditionType::Poison,
                data: ConditionData::Damage {
                    total_rank: 100,
                    factor_percent: 50,
                },
                timer_rounds_left: None,
                skill_count: 0,
                skill_max_count: 1, // Event every ProcessSkills
                field_dot: false,
            });
        }
        let hp_before = world.creatures.get(player).unwrap().base().health;
        world.process_skills();
        let hp_after = world.creatures.get(player).unwrap().base().health;
        assert_eq!(
            hp_before - hp_after,
            5,
            "first Event deals 5% of pool (100 * 50 / 1000)"
        );

        let rank = world
            .creatures
            .get(player)
            .and_then(|k| {
                k.base().active_conditions.iter().find_map(|c| {
                    if c.ctype == ConditionType::Poison {
                        if let ConditionData::Damage { total_rank, .. } = c.data {
                            Some(total_rank)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                })
            })
            .unwrap_or(0);
        assert_eq!(
            rank, 95,
            "pool drains by exactly the damage dealt: 100 - 5 = 95"
        );
    }

    /// C1 — Total lifetime damage equals the initial poison strength.
    /// Strength 100 → sum of all Events == 100 (±1 from the `Range == 0 → 1` floor).
    #[test]
    fn poison_total_lifetime_damage_equals_initial_strength() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let mut p = test_player("Lifetime", pos);
        p.base.health = 10000;
        p.base.max_health = 10000;
        let player = insert_player(&mut world, p);

        if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(player) {
            p.base.active_conditions.push(ActiveCondition {
                id: 1,
                sub_id: 0,
                ctype: ConditionType::Poison,
                data: ConditionData::Damage {
                    total_rank: 100,
                    factor_percent: 50,
                },
                timer_rounds_left: None,
                skill_count: 0,
                skill_max_count: 1, // Event every ProcessSkills
                field_dot: false,
            });
        }
        let hp_start = world.creatures.get(player).unwrap().base().health;
        // Tick until the poison condition is removed (pool exhausted).
        for _ in 0..200 {
            world.process_skills();
            let still_poisoned = world
                .creatures
                .get(player)
                .map(|k| {
                    k.base()
                        .active_conditions
                        .iter()
                        .any(|c| c.ctype == ConditionType::Poison)
                })
                .unwrap_or(false);
            if !still_poisoned {
                break;
            }
        }
        let hp_end = world.creatures.get(player).unwrap().base().health;
        let total_damage = hp_start - hp_end;
        // 772: total lifetime damage == initial strength (pool drains by exactly the damage dealt).
        // The `Range == 0 → 1` floor can cause ±1 drift when the pool reaches very small values.
        assert!(
            (total_damage - 100).abs() <= 1,
            "total lifetime damage ~100 (got {total_damage})"
        );
    }

    /// C2 — Standing on a fire field extends the burning DoT cycle.
    /// 772 `TSkillBurning::Event` scans the tile for AVOID+DAMAGE_FIRE and does
    /// `Cycle += 1` (`crskill.cc:1062-1077`). Without re-extension, the fire condition
    /// expires after the initial cycle count; with it, the creature keeps burning while
    /// standing on the field.
    #[test]
    fn standing_on_fire_field_extends_burning_cycle() {
        use std::sync::Arc;
        use tfs_rust_content::otb::ItemType;

        let mut world = beat_driven_test_world();
        // Register a fire field item type (1487 = fire field in stock data).
        let mut db = (*world.items_db).clone();
        let mut it = ItemType::default();
        it.server_id = 1487;
        it.type_tag = 6; // ITEM_TYPE_MAGICFIELD
        it.xml_attributes.insert("field".into(), "fire".into());
        it.xml_attributes
            .insert("field.initdamage".into(), "0".into());
        // Damage 20 → Cycle 2 (`SetTimer(SKILL_BURNING, Damage/10)`).
        it.xml_attributes.insert("field.cycles".into(), "20".into());
        it.xml_attributes
            .insert("replacemagicfields".into(), "true".into());
        db.items.insert(1487, it);
        world.items_db = Arc::new(db);

        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let mut p = test_player("Pyro", pos);
        p.base.health = 10000;
        p.base.max_health = 10000;
        let player = insert_player(&mut world, p);
        world.map.register_creature_at(pos, player);

        // Place the fire field — apply_magic_field_to_tile_creatures arms the DoT.
        let iid = world.items.insert(crate::item::Item::new_single(1487));
        world
            .internal_add_item_to_tile(pos, iid, crate::cylinder::CylinderFlags::NONE)
            .expect("place fire field");

        // DoT should be armed.
        let cond = world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .active_conditions
            .iter()
            .find(|c| c.ctype == ConditionType::Fire)
            .expect("fire condition armed");
        let initial_cycle = cond.timer_rounds_left.expect("cycle set");

        // Tick enough times to exhaust the initial cycle (2 ticks).
        // Each process_skills with skill_count=0 fires an Event.
        for _ in 0..10 {
            world.process_skills();
        }

        // Without C2, the fire condition would have expired.
        // With C2, the creature is still burning because the field re-extends the cycle.
        let still_burning = world.creatures.get(player).is_some_and(|k| {
            k.base()
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::Fire)
        });
        assert!(
            still_burning,
            "fire condition must persist while standing on a fire field (C2 re-extension)"
        );

        // Verify the cycle was extended beyond the initial value.
        let cond = world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .active_conditions
            .iter()
            .find(|c| c.ctype == ConditionType::Fire)
            .expect("fire still active");
        let current_cycle = cond.timer_rounds_left.expect("cycle still set");
        assert!(
            current_cycle >= initial_cycle,
            "cycle must not decrease below initial while on field (got {current_cycle}, initial {initial_cycle})"
        );
    }

    /// C2 — After stepping off a fire field, the DoT expires normally.
    /// Re-extension only happens while standing on the field.
    #[test]
    fn fire_dot_expires_after_leaving_field() {
        use std::sync::Arc;
        use tfs_rust_content::otb::ItemType;

        let mut world = beat_driven_test_world();
        let mut db = (*world.items_db).clone();
        let mut it = ItemType::default();
        it.server_id = 1487;
        it.type_tag = 6; // ITEM_TYPE_MAGICFIELD
        it.xml_attributes.insert("field".into(), "fire".into());
        it.xml_attributes
            .insert("field.initdamage".into(), "0".into());
        // Damage 20 → Cycle 2 (`SetTimer(SKILL_BURNING, Damage/10)`).
        it.xml_attributes.insert("field.cycles".into(), "20".into());
        it.xml_attributes
            .insert("replacemagicfields".into(), "true".into());
        db.items.insert(1487, it);
        world.items_db = Arc::new(db);

        let pos = Position::new(100, 100, 7);
        let away = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        ensure_walkable_tile(&mut world.map, away, 150);
        let mut p = test_player("Pyro", pos);
        p.base.health = 10000;
        p.base.max_health = 10000;
        let player = insert_player(&mut world, p);
        world.map.register_creature_at(pos, player);

        // Place the fire field and arm the DoT.
        let iid = world.items.insert(crate::item::Item::new_single(1487));
        world
            .internal_add_item_to_tile(pos, iid, crate::cylinder::CylinderFlags::NONE)
            .expect("place fire field");

        // Tick once to confirm DoT is active.
        world.process_skills();
        assert!(
            world
                .creatures
                .get(player)
                .unwrap()
                .base()
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::Fire)
        );

        // Remove the field — simulate it expiring or being cleared.
        let _ = world.internal_remove_item_from_tile(pos, iid, u16::MAX);

        // Tick enough times — the DoT should expire without re-extension.
        let mut expired = false;
        for _ in 0..20 {
            world.process_skills();
            let still_burning = world.creatures.get(player).is_some_and(|k| {
                k.base()
                    .active_conditions
                    .iter()
                    .any(|c| c.ctype == ConditionType::Fire)
            });
            if !still_burning {
                expired = true;
                break;
            }
        }
        assert!(
            expired,
            "fire DoT must expire after the field is removed (no re-extension)"
        );
    }

    /// Stock energy field `cycles=25` is the 772 `Damage` argument (`crmain.cc:610`
    /// `SetTimer(SKILL_ENERGY, Damage/20)`), not 25 Events. Cycle must be 1.
    #[test]
    fn energy_field_cycles_25_is_one_event_not_twenty_five() {
        use std::sync::Arc;
        use tfs_rust_content::otb::ItemType;

        let mut world = beat_driven_test_world();
        let mut db = (*world.items_db).clone();
        let mut it = ItemType::default();
        it.server_id = 1491;
        it.type_tag = 6;
        it.xml_attributes.insert("field".into(), "energy".into());
        it.xml_attributes
            .insert("field.initdamage".into(), "0".into());
        it.xml_attributes.insert("field.cycles".into(), "25".into());
        it.xml_attributes
            .insert("replacemagicfields".into(), "true".into());
        db.items.insert(1491, it);
        world.items_db = Arc::new(db);

        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let mut p = test_player("Volt", pos);
        p.base.health = 10000;
        p.base.max_health = 10000;
        let player = insert_player(&mut world, p);
        world.map.register_creature_at(pos, player);

        let iid = world.items.insert(crate::item::Item::new_single(1491));
        world
            .internal_add_item_to_tile(pos, iid, crate::cylinder::CylinderFlags::NONE)
            .expect("place energy field");

        let cycle = world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .active_conditions
            .iter()
            .find(|c| c.ctype == ConditionType::Energy)
            .and_then(|c| c.timer_rounds_left)
            .expect("energy condition armed");
        assert_eq!(
            cycle, 1,
            "cycles=25 must arm Cycle=1 (Damage/20), not 25 Events"
        );
    }

    /// After the energy field is gone, the DoT expires after its one Event
    /// (`crskill.cc:186-193`). Must not keep ticking like cycles-as-Event-count.
    #[test]
    fn energy_dot_expires_after_leaving_field() {
        use std::sync::Arc;
        use tfs_rust_content::otb::ItemType;

        let mut world = beat_driven_test_world();
        let mut db = (*world.items_db).clone();
        let mut it = ItemType::default();
        it.server_id = 1491;
        it.type_tag = 6;
        it.xml_attributes.insert("field".into(), "energy".into());
        it.xml_attributes
            .insert("field.initdamage".into(), "0".into());
        it.xml_attributes.insert("field.cycles".into(), "25".into());
        it.xml_attributes
            .insert("replacemagicfields".into(), "true".into());
        db.items.insert(1491, it);
        world.items_db = Arc::new(db);

        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let mut p = test_player("Volt", pos);
        p.base.health = 10000;
        p.base.max_health = 10000;
        let player = insert_player(&mut world, p);
        world.map.register_creature_at(pos, player);

        let iid = world.items.insert(crate::item::Item::new_single(1491));
        world
            .internal_add_item_to_tile(pos, iid, crate::cylinder::CylinderFlags::NONE)
            .expect("place energy field");

        let _ = world.internal_remove_item_from_tile(pos, iid, u16::MAX);

        let mut expired = false;
        for _ in 0..40 {
            world.process_skills();
            let still = world.creatures.get(player).is_some_and(|k| {
                k.base()
                    .active_conditions
                    .iter()
                    .any(|c| c.ctype == ConditionType::Energy)
            });
            if !still {
                expired = true;
                break;
            }
        }
        assert!(
            expired,
            "energy DoT must expire after the field is removed (Cycle=1, no re-extension)"
        );
    }

    /// C2 — Standing on a poison field extends the poison damage pool (`total_rank`),
    /// not `timer_rounds_left`. 772 `TSkillPoison::Event` does `this->Cycle += 1`
    /// (`crskill.cc:1039`) where `Cycle` is the damage pool. The bug was that the
    /// Rust code always incremented `timer_rounds_left`, which is `None` for poison —
    /// a silent no-op. The fix increments `total_rank` for poison instead.
    #[test]
    fn standing_on_poison_field_extends_damage_pool() {
        use std::sync::Arc;
        use tfs_rust_content::otb::ItemType;

        let mut world = beat_driven_test_world();
        // Register a poison field item type (1490 = poison field in stock data).
        let mut db = (*world.items_db).clone();
        let mut it = ItemType::default();
        it.server_id = 1490;
        it.type_tag = 6; // ITEM_TYPE_MAGICFIELD
        it.xml_attributes.insert("field".into(), "poison".into());
        it.xml_attributes
            .insert("field.initdamage".into(), "0".into());
        it.xml_attributes.insert("field.cycles".into(), "5".into());
        it.xml_attributes
            .insert("replacemagicfields".into(), "true".into());
        db.items.insert(1490, it);
        world.items_db = Arc::new(db);

        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let mut p = test_player("Venom", pos);
        p.base.health = 10000;
        p.base.max_health = 10000;
        let player = insert_player(&mut world, p);
        world.map.register_creature_at(pos, player);

        // Place the poison field — apply_magic_field arms the DoT.
        let iid = world.items.insert(crate::item::Item::new_single(1490));
        world
            .internal_add_item_to_tile(pos, iid, crate::cylinder::CylinderFlags::NONE)
            .expect("place poison field");

        // Poison condition should be armed with a damage pool.
        let initial_rank = world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .active_conditions
            .iter()
            .find_map(|c| {
                if c.ctype == ConditionType::Poison {
                    if let ConditionData::Damage { total_rank, .. } = c.data {
                        return Some(total_rank);
                    }
                }
                None
            })
            .expect("poison condition armed with damage pool");

        // Tick once — the Event fires and C2 re-extension should add +1 to total_rank.
        // With skill_max_count=3, we need 3 ticks to fire one Event (Count/MaxCount=3).
        for _ in 0..3 {
            world.process_skills();
        }

        let current_rank = world
            .creatures
            .get(player)
            .and_then(|k| {
                k.base().active_conditions.iter().find_map(|c| {
                    if c.ctype == ConditionType::Poison {
                        if let ConditionData::Damage { total_rank, .. } = c.data {
                            return Some(total_rank);
                        }
                    }
                    None
                })
            })
            .unwrap_or(0);

        // Without the fix, total_rank would have decreased (pool drained by Event damage)
        // and the field re-extension would be a no-op (timer_rounds_left is None for poison).
        // With the fix, total_rank += 1 from C2 re-extension partially offsets the drain.
        // The pool drains by ~5% per Event, then +1 from the field. For a small initial
        // pool, the +1 should be visible. For a large pool, the drain may exceed +1.
        // Key assertion: the condition is still active (pool > 0) after one Event.
        assert!(
            current_rank > 0,
            "poison pool must be non-zero after one Event + field re-extension \
             (initial={initial_rank}, current={current_rank})"
        );

        // Tick many more times — the poison should persist while on the field.
        for _ in 0..60 {
            world.process_skills();
        }
        let still_poisoned = world.creatures.get(player).is_some_and(|k| {
            k.base()
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::Poison)
        });
        assert!(
            still_poisoned,
            "poison condition must persist while standing on a poison field (C2 re-extension)"
        );
    }

    /// 772 `TPlayer::DamageStimulus` (`crplayer.cc:382-385`): stepping on a field
    /// calls `Damage(NULL, PERIODIC, …)` then `BlockLogout(60, false)` — swords icon.
    #[test]
    fn stepping_on_poison_field_applies_infight() {
        use tfs_rust_content::otb::ItemType;

        let mut world = beat_driven_test_world();
        let mut db = (*world.items_db).clone();
        let mut it = ItemType::default();
        it.server_id = 1490;
        it.type_tag = 6;
        it.xml_attributes.insert("field".into(), "poison".into());
        it.xml_attributes
            .insert("field.initdamage".into(), "0".into());
        it.xml_attributes
            .insert("field.cycles".into(), "100".into());
        db.items.insert(1490, it);
        world.items_db = Arc::new(db);

        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let player = insert_player(&mut world, test_player("Walker", pos));
        world.register_conn_mapping(tfs_rust_common::ConnId(1), player);
        world.map.register_creature_at(pos, player);

        let iid = world.items.insert(crate::item::Item::new_single(1490));
        world
            .internal_add_item_to_tile(pos, iid, crate::cylinder::CylinderFlags::NONE)
            .expect("place poison field");

        let has_infight = world.creatures.get(player).is_some_and(|k| {
            k.base()
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::Infight)
        });
        assert!(
            has_infight,
            "field step-in must apply Infight (swords) even with no field owner"
        );
    }

    /// E8: beer stack Cycle 1–5 × Count=120; after 120 ProcessSkills rounds, level −1.
    /// 772 `moveuse.cc:1776-1782`, `crskill.cc:176-193`.
    #[test]
    fn e8_drink_drunk_stack_and_process_skills_interval() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let player = insert_player(&mut world, test_player("Beer", pos));

        let drunk_state = |world: &crate::game_world::GameWorld| {
            world.creatures.get(player).map(|k| {
                let b = k.base();
                let cond = b
                    .active_conditions
                    .iter()
                    .find(|c| c.ctype == ConditionType::Drunk);
                (
                    b.drunkenness,
                    cond.map(|c| (c.skill_count, c.skill_max_count)),
                )
            })
        };

        if let Some(kind) = world.creatures.get_mut(player) {
            let base = kind.base_mut();
            apply_drink_drunk_stack(&mut base.active_conditions, &mut base.drunkenness);
        }
        assert_eq!(drunk_state(&world), Some((1, Some((120, 120)))));

        if let Some(kind) = world.creatures.get_mut(player) {
            let base = kind.base_mut();
            apply_drink_drunk_stack(&mut base.active_conditions, &mut base.drunkenness);
        }
        assert_eq!(drunk_state(&world), Some((2, Some((120, 120)))));

        for _ in 0..4 {
            if let Some(kind) = world.creatures.get_mut(player) {
                let base = kind.base_mut();
                apply_drink_drunk_stack(&mut base.active_conditions, &mut base.drunkenness);
            }
        }
        assert_eq!(drunk_state(&world).map(|s| s.0), Some(5));
        if let Some(kind) = world.creatures.get_mut(player) {
            let base = kind.base_mut();
            assert!(!apply_drink_drunk_stack(
                &mut base.active_conditions,
                &mut base.drunkenness
            ));
        }
        assert_eq!(drunk_state(&world).map(|s| s.0), Some(5));

        // Reset to level 2 / Count=120 for the interval assertion.
        if let Some(kind) = world.creatures.get_mut(player) {
            let base = kind.base_mut();
            base.drunkenness = 0;
            base.active_conditions.clear();
            apply_drink_drunk_stack(&mut base.active_conditions, &mut base.drunkenness);
            apply_drink_drunk_stack(&mut base.active_conditions, &mut base.drunkenness);
        }

        for _ in 0..DRINK_DRUNK_INTERVAL {
            world.process_skills();
        }
        assert_eq!(
            drunk_state(&world),
            Some((2, Some((0, 120)))),
            "120 rounds leave Count=0"
        );
        world.process_skills();
        assert_eq!(
            drunk_state(&world),
            Some((1, Some((120, 120)))),
            "Event at MaxCount+1 (121) ticks, level −1"
        );
    }
}
