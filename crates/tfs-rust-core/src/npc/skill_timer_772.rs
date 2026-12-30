//! 772 NPC `Poison(Cycle, Count)` / `Burning(Cycle, Count)` actions.
//!
//! `TBehaviourDatabase::react` `BEHAVIOUR_ACTION_SET_SKILL_TIMER` (`crnonpl.cc:1228-1244`):
//! when `Cycle == 0` or the player's timer is below `Cycle`, it runs
//! `SetTimer(Skill, Cycle, Count, Count, -1)` and clears the damage origin. Otherwise the
//! running timer stays.
//!
//! `TSkillBurning::Event` deals a flat 10 fire damage per event (`crskill.cc:1054`), one
//! event every `Count + 1` `ProcessSkills` rounds, `Cycle` events in all. `TSkillPoison`
//! keeps `Cycle` as its damage pool and takes `Cycle * 50 / 1000` (at least 1) per event
//! (`crskill.cc:966-1015`, `AdditionalValue -1` = factor 50). The same shapes as the field
//! arms in `idle_stimulus::damage::apply_periodic_damage_arm`.

use tfs_rust_common::enums::ConditionType;

use crate::condition::{ActiveCondition, ConditionData};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use tfs_rust_lua::ScriptResult;

/// The player's running timer value for `ctype` (`TSkill::TimerValue`, the `Cycle`).
pub(super) fn timer_value(world: &GameWorld, player: CreatureId, ctype: ConditionType) -> i32 {
    world
        .creatures
        .get(player)
        .and_then(|k| {
            k.base()
                .active_conditions
                .iter()
                .find(|c| c.ctype == ctype)
                .map(|c| match (ctype, &c.data) {
                    (ConditionType::Poison, ConditionData::Damage { total_rank, .. }) => {
                        *total_rank
                    }
                    _ => c.timer_rounds_left.unwrap_or(0),
                })
        })
        .unwrap_or(0)
}

/// `Poison(Cycle, Count)` / `Burning(Cycle, Count)` on the interlocutor.
pub(super) fn npc_set_skill_timer_772(
    world: &mut GameWorld,
    player: CreatureId,
    ctype: ConditionType,
    cycle: i32,
    count: i32,
) -> ScriptResult<()> {
    if world.creatures.player(player).is_none() {
        return Err("skill timer: player not found".into());
    }
    if cycle != 0 && timer_value(world, player, ctype) >= cycle {
        return Ok(());
    }

    // `SetTimer` starts with `DelTimer` (`crskill.cc:1215`), then the origin is cleared.
    let removed = world.creatures.get_mut(player).is_some_and(|k| {
        let base = k.base_mut();
        let before = base.active_conditions.len();
        crate::condition::del_timers(&mut base.active_conditions, |c| c.ctype == ctype);
        match ctype {
            ConditionType::Poison => base.poison_damage_origin = None,
            _ => base.fire_damage_origin = None,
        }
        before != base.active_conditions.len()
    });
    if cycle <= 0 {
        if removed {
            world.on_condition_ended(player, ctype);
        }
        return Ok(());
    }

    let cond = match ctype {
        ConditionType::Poison => ActiveCondition::new(
            0,
            0,
            ConditionType::Poison,
            ConditionData::Damage {
                total_rank: cycle,
                factor_percent: 50,
            },
            None,
        ),
        _ => ActiveCondition::new(
            0,
            0,
            ctype,
            ConditionData::Generic { ticks: 0 },
            Some(cycle),
        ),
    }
    .with_skill_timer(count, count);
    world.send_player_icons_timer_cleared(player, ctype);
    crate::combat::apply_condition(&mut world.creatures, player, cond);
    world.on_condition_started(player, ctype);
    Ok(())
}
