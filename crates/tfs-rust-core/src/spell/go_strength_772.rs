//! 7.72 haste spells: `CastSpell` arms 6 (`utani hur`) and 39 (`utani gran hur`), both
//! `MagicGoStrength(Actor, Actor, ...)` (`magic.cc:3430-3433`, `:3500-3503`, `:2258`).
//!
//! The caller has already run `CheckMana` (mana, soul and the spell clock). This is the
//! rest of `MagicGoStrength`: `SetMDAct`, `SetTimer(SKILL_GO_STRENGTH, Duration, 10, 10,
//! -1)` (its `Event` sends the icons, then the speed), then the green effect on the actor
//! and the red effect on the target.

use tfs_rust_common::enums::ConditionType;
use tfs_rust_content::spell_rule::HasteRule;

use crate::condition::{ActiveCondition, ConditionData};
use crate::creature::{CreatureKind, speed_mdact, spell_speed_flat_delta};
use crate::formulas::StepSpeedModel;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;

const EFFECT_MAGIC_RED: u8 = 14;
const EFFECT_MAGIC_GREEN: u8 = 15;

impl GameWorld {
    /// What one point of GoStrength is in the creature's `base_speed`: 1, but 2 for the players
    /// of 10.98, who hold the finished speed (`2 * GoStrength + 80`).
    pub(crate) fn speed_points(&self, cid: CreatureId) -> i32 {
        let finished = self.mechanics.profile.step_speed == StepSpeedModel::TfsLog
            && matches!(self.creatures.get(cid), Some(CreatureKind::Player(_)));
        if finished { 2 } else { 1 }
    }

    /// The creature's GoStrength without spells and equipment.
    fn go_strength_act(&self, cid: CreatureId) -> i32 {
        let base = self.creatures.get(cid).map_or(0, |k| k.base().base_speed);
        match self.speed_points(cid) {
            1 => base,
            points => (base - 80) / points,
        }
    }

    /// `SetMDAct` for a percentage of the creature's GoStrength, in the units of `base_speed`.
    pub(crate) fn speed_change(&self, cid: CreatureId, percent: i32) -> i32 {
        speed_mdact(self.go_strength_act(cid), percent) * self.speed_points(cid)
    }

    /// Puts the change of speed into a haste or paralyze condition that holds the raw `param`.
    pub(crate) fn set_condition_speed(
        &self,
        cid: CreatureId,
        cond: &mut ActiveCondition,
        param: i32,
    ) {
        if matches!(cond.ctype, ConditionType::Haste | ConditionType::Paralyze)
            && let ConditionData::Speed { flat_delta } = &mut cond.data
        {
            *flat_delta =
                spell_speed_flat_delta(self.go_strength_act(cid), param) * self.speed_points(cid);
        }
    }

    /// `MagicGoStrength(Actor, Actor, ManaPoints, SoulPoints, Percent, Duration)`.
    pub(crate) fn cast_haste_772(&mut self, cid: CreatureId, haste: &HasteRule) -> bool {
        if self.creatures.get(cid).is_none() {
            return false;
        }
        let go_act = self.go_strength_act(cid);
        // 8.60 haste: `BaseSpeed * 1.3 - 24` and `BaseSpeed * 1.7 - 56` (TibiaWiki
        // "Formulae" rev 322095, 2010-08-22). The wiki's BaseSpeed is the speed the client
        // shows, `2 * GoStrength + 80` (`sending.cc:265`), so the offsets are taken off in
        // those units and the change is halved back into GoStrength.
        let of_version = self.mechanics.profile.haste_speed_offsets;
        let offset = haste.offset.or_else(|| {
            of_version.map(|(normal, strong)| if haste.speed < 60 { normal } else { strong })
        });
        let delta = match offset {
            None | Some(0) => speed_mdact(go_act, haste.speed),
            Some(offset) => ((2 * go_act + 80) * haste.speed / 100 - offset) / 2,
        };
        let timer = crate::skill_timer::speed_timer(haste.seconds);
        let delta = delta.max(0) * self.speed_points(cid);
        self.apply_go_strength(cid, delta, timer.cycle, timer.count);
        true
    }

    /// `SetTimer(SKILL_GO_STRENGTH, Duration, ticks, ticks)` with a flat speed change, the
    /// icons, the speed and the green and red effects of a self-cast haste.
    pub(crate) fn apply_go_strength(
        &mut self,
        cid: CreatureId,
        flat_delta: i32,
        duration: i32,
        ticks: i32,
    ) {
        let cond = ActiveCondition {
            id: 0,
            sub_id: 0,
            ctype: ConditionType::Haste,
            data: ConditionData::Speed { flat_delta },
            timer_rounds_left: Some(duration),
            skill_count: ticks,
            skill_max_count: ticks,
            non_lethal: false,
            full_player_damage: false,
        };
        // One go-strength timer: a new one replaces haste or paralysis.
        if let Some(kind) = self.creatures.get_mut(cid) {
            kind.base_mut()
                .active_conditions
                .retain(|c| !matches!(c.ctype, ConditionType::Haste | ConditionType::Paralyze));
        }
        crate::combat::apply_condition(&mut self.creatures, cid, cond);
        if let Some(kind) = self.creatures.get_mut(cid) {
            Self::recompute_speed_from_conditions(kind.base_mut());
        }
        if self.creatures.player(cid).is_some() {
            self.send_player_icons(cid);
        }
        self.announce_creature_speed(cid);
        if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
            self.broadcast_magic_effect(pos, EFFECT_MAGIC_GREEN);
            self.broadcast_magic_effect(pos, EFFECT_MAGIC_RED);
        }
    }
}
