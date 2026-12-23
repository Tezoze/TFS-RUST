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
    non_lethal: bool,
    full_player_damage: bool,
}

impl GameWorld {
    /// C++ `ProcessSkills` — tick timer-skills for every creature (`crmain.cc:1130-1139`).
    ///
    /// Skip wild monsters / NPCs with an empty condition list: TFS timer-skills are conditions,
    /// so an empty list ≡ empty TimerList. Raid `LifeEndRound` is drained by IdleStimulus
    /// (`idle_stimulus.rs`), not ProcessSkills. Do not invent monster `SKILL_FED` regen.
    pub(crate) fn process_skills(&mut self) {
        self.scratch.creature_ids.clear();
        // `ProcessSkills` walks `CreatureList` (`crmain.cc:1130-1139`).
        let creatures = &self.creatures;
        self.scratch
            .creature_ids
            .extend(creatures.list_order().iter().copied().filter(|&id| {
                let Some(k) = creatures.get(id) else {
                    return false;
                };
                // A dead creature stays in `CreatureList` until it is removed, and
                // `ProcessSkills` still runs its timers (`crmain.cc:1130-1139`): a player
                // who dies under a Strength spell gets the skills back a round later.
                matches!(k, CreatureKind::Player(_)) || !k.base().active_conditions.is_empty()
            }));

        for cid in std::mem::take(&mut self.scratch.creature_ids) {
            let dead = self
                .creatures
                .get(cid)
                .is_none_or(|k| k.base().health <= 0 || k.base().is_dead);
            if dead {
                self.process_creature_skills(cid);
                continue;
            }
            // Fed before DoT (`crskill.cc` ProcessSkills: SKILL_FED Event then timer skills).
            self.process_player_fed_regen(cid);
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
        let mut buff_ended = false;
        let mut buff_regen = 0;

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
                        // 8.4 buff spells and 8.0 skill potions: one `Event` per round, the
                        // effect ends at `Cycle == 0` (skills, icons, speed sent then).
                        _ if matches!(cond.data, ConditionData::SpellBuff(_)) => {
                            let mut timer = cond.skill_timer();
                            match timer.process() {
                                TimerStep::Expired => remove = true,
                                TimerStep::Event => {
                                    cond.set_skill_timer(timer);
                                    if let ConditionData::SpellBuff(b) = &mut cond.data {
                                        if timer.cycle == 0 {
                                            buff_ended = true;
                                        } else if b.regen_hp > 0 {
                                            b.regen_countdown -= 1;
                                            if b.regen_countdown <= 0 {
                                                b.regen_countdown = b.regen_interval.max(1);
                                                buff_regen += b.regen_hp;
                                            }
                                        }
                                    }
                                }
                                TimerStep::Idle => cond.set_skill_timer(timer),
                            }
                        }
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
                                        non_lethal: cond.non_lethal,
                                        full_player_damage: cond.full_player_damage,
                                    });
                                }
                                TimerStep::Idle => cond.set_skill_timer(timer),
                            }
                        }
                        // 8.1 freezing, dazzled, cursed: `total_rank` hit points of ice, holy
                        // or death every `skill_max_count` rounds, `timer_rounds_left` times
                        // (`active_condition_from_apply_spec`).
                        ConditionType::Freezing
                        | ConditionType::Dazzled
                        | ConditionType::Cursed => {
                            let mut timer = cond.skill_timer();
                            match timer.process() {
                                TimerStep::Expired => {
                                    remove = true;
                                    ended_ctypes.push(cond.ctype);
                                }
                                TimerStep::Event => {
                                    cond.set_skill_timer(timer);
                                    let dmg = match cond.data {
                                        ConditionData::Damage { total_rank, .. } => total_rank,
                                        _ => 0,
                                    };
                                    let combat = match cond.ctype {
                                        ConditionType::Freezing => CombatType::Ice,
                                        ConditionType::Dazzled => CombatType::Holy,
                                        _ => CombatType::Death,
                                    };
                                    dot_events.push(DotEvent {
                                        origin: None,
                                        combat,
                                        dmg,
                                        cond_idx: None,
                                        non_lethal: cond.non_lethal,
                                        full_player_damage: cond.full_player_damage,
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
                                    non_lethal: cond.non_lethal,
                                    full_player_damage: cond.full_player_damage,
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
                        // A go-strength `MDAct` set with no timer (GM `alani fast`,
                        // `magic.cc:1505` `SetMDAct`) is not in the timer list: nothing runs.
                        ConditionType::Haste | ConditionType::Paralyze
                            if cond.timer_rounds_left.is_none() => {}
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
                            // The swords bit is `RoundNr < EarliestLogoutRound`, refreshed only
                            // by `CheckState` (`crplayer.cc:1246`), which `ProcessSkills` never
                            // calls without a skill event; `ProcessCreatures` sends it
                            // (`crmain.cc:1097-1099`). So the Infight mirror ends silently here.
                            let silent = cond.ctype == ConditionType::Infight;
                            if let Some(left) = cond.timer_rounds_left {
                                if left <= 1 {
                                    remove = true;
                                    if !silent {
                                        ended_ctypes.push(cond.ctype);
                                    }
                                } else {
                                    cond.timer_rounds_left = Some(left - 1);
                                }
                            } else if let ConditionData::Generic { ticks } = &mut cond.data {
                                if *ticks <= 0 {
                                    remove = true;
                                    if !silent {
                                        ended_ctypes.push(cond.ctype);
                                    }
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

        for mut ev in dot_events {
            if ev.dmg <= 0 {
                continue;
            }
            // A non-lethal poison (8.60 slime) stops before the hit that would kill: it
            // leaves 1 hit point and ends.
            if ev.non_lethal {
                let health = self.creatures.get(cid).map_or(0, |k| k.base().health);
                if ev.dmg >= health {
                    ev.dmg = (health - 1).max(0);
                    if let Some(k) = self.creatures.get_mut(cid) {
                        k.base_mut()
                            .active_conditions
                            .retain(|c| !(c.ctype == ConditionType::Poison && c.non_lethal));
                    }
                    ended_ctypes.push(ConditionType::Poison);
                    ev.cond_idx = None;
                    if ev.dmg == 0 {
                        continue;
                    }
                }
            }
            let damage = CombatDamage {
                primary: (ev.combat, -ev.dmg),
                secondary: (CombatType::Physical, 0),
            };
            // `TCreature::Damage` notifies inside `combat_execute_with_stimulus`.
            let params = CombatParams {
                origin: crate::combat::HitOrigin::Condition,
                full_player_damage: ev.full_player_damage,
                ..Default::default()
            };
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
                    // A script of the hit may have changed the list.
                    let same = |c: &&mut crate::ActiveCondition| {
                        matches!(
                            (ev.combat, c.ctype),
                            (CombatType::Fire, ConditionType::Fire)
                                | (CombatType::Energy, ConditionType::Energy)
                                | (CombatType::Earth, ConditionType::Poison)
                        )
                    };
                    if let Some(cond) = base.active_conditions.get_mut(idx).filter(same) {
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
        if buff_regen > 0 {
            self.spell_buff_regen(cid, buff_regen);
        }
        if buff_ended {
            self.spell_buff_changed(cid);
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
            if self.creatures.player(cid).is_some() {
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
                // The same `TSkillIllusion::Event`: the outfit, then `NotifyAllCreatures`.
                self.restore_illusion_outfit(cid);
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
        if invis_timer_spent && self.creatures.player(cid).is_some() {
            self.send_player_icons(cid);
        }
        // PC-3a Phase 4b — client notifies on expiry (icons / speed / light / invis).
        // C++ `Player::onEndCondition` + `Condition*::endCondition`; speed via
        // `crskill.cc:366,741,761` `CREATURE_SPEED_CHANGED`.
        if speed_timer_spent {
            if let Some(kind) = self.creatures.get_mut(cid) {
                Self::recompute_speed_from_conditions(kind.base_mut());
            }
            if self.creatures.player(cid).is_some() {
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
            let Some(p) = self.creatures.player_mut(cid) else {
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
        if let Some(p) = self.creatures.player_mut(cid) {
            p.message_buffer_ticks += 1000;

            // C++ `if (MessageBufferTicks >= 1500) { MessageBufferTicks = 0; addMessageBuffer(); }`
            // — `player.cpp:1315-1318`.
            if p.message_buffer_ticks >= 1500 {
                p.message_buffer_ticks = 0;
                let max_buffer = self.settings.chat.max_message_buffer as i32;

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
        if let Some(p) = self.creatures.player_mut(cid) {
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
        // `Skills[SKILL_HITPOINTS]->Change(1)`: `TSkillHitpoints::Set` sends the player
        // data and announces the health even when it is already full (`crskill.cc`).
        if hp_gain > 0 {
            let snap = self.combat_notify_snapshot(cid);
            if let Some(p) = self.creatures.player_mut(cid) {
                p.base.health = (p.base.health + hp_gain).min(p.base.max_health);
            }
            match snap {
                Some(snap) => self.notify_creature_healed(cid, snap),
                None => self.send_player_stats(cid),
            }
        }
        // `Skills[SKILL_MANA]->Change(2)`: `TSkillMana::Set` sends the player data
        // (`crskill.cc:701-711`).
        if mana_gain > 0 {
            if let Some(p) = self.creatures.player_mut(cid) {
                p.mana = (p.mana + mana_gain).min(p.max_mana);
            }
            self.send_player_stats(cid);
        }
        hp_gain > 0 || mana_gain > 0
    }
}

#[cfg(test)]
#[path = "process_skills_tests.rs"]
mod tests;
