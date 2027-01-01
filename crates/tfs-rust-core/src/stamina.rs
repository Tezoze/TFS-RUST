//! Stamina pool for clients from protocol 780.
//!
//! C++ reference: `800src/player.h` `staminaMinutes = 3360`;
//! `800src/player.cpp` `Player::gainExperience` (a bar at 0 grants no experience);
//! `800src/luascript.cpp` `player:getStamina` / `player:setStamina`.
//!
//! That tree does not drain or regenerate. Rates come from
//! `data/formulas/<era>.lua` `experience.stamina.regenSeconds` / `drainSeconds`.
//! Rest is "not in combat": `earliest_logout_round` has expired (swords icon).

use crate::creature::CreatureKind;
use crate::formulas::StaminaRules;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;

/// Column default in `schema.sql` (`42 * 60`). Raised to the formula max on login
/// when the formula max is a different size, so an 8.0 character shows 56:00.
const SCHEMA_DEFAULT_STAMINA: u16 = 2520;

/// One creature-counter fire (`subsystem_counters.rs` `RESET_MS`).
const TICK_MS: u64 = 1000;

/// Login adjustment: lift the old 42-hour default, clamp, then apply offline rest.
pub fn stamina_after_login(
    stored: u16,
    lastlogout: u64,
    max: u16,
    regen_seconds: u32,
    rules: &StaminaRules,
) -> u16 {
    if max == 0 {
        return stored;
    }
    let minutes = if stored == SCHEMA_DEFAULT_STAMINA && max != SCHEMA_DEFAULT_STAMINA {
        max
    } else {
        stored.min(max)
    };
    if lastlogout == 0 {
        return minutes;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    offline_regen(
        minutes,
        now.saturating_sub(lastlogout),
        max,
        regen_seconds,
        rules,
    )
}

/// Stamina after `offline` seconds logged off. Nothing comes back before
/// `offline_delay_seconds`; then one minute per `regen_seconds` up to the happy-hour band
/// and one per `happy_regen_seconds` inside it (TibiaWiki `Stamina`, 2010-08-20).
pub fn offline_regen(
    minutes: u16,
    offline: u64,
    max: u16,
    regen_seconds: u32,
    rules: &StaminaRules,
) -> u16 {
    if regen_seconds == 0 || minutes >= max {
        return minutes.min(max);
    }
    let Some(mut left) = offline.checked_sub(u64::from(rules.offline_delay_seconds)) else {
        return minutes;
    };
    let band_start = max.saturating_sub(rules.happy_minutes);
    let mut minutes = minutes;
    if minutes < band_start {
        let need = u64::from(band_start - minutes);
        let gained = (left / u64::from(regen_seconds)).min(need);
        minutes += gained as u16;
        left -= gained * u64::from(regen_seconds);
        if minutes < band_start {
            return minutes;
        }
    }
    let band_rate = if rules.happy_minutes > 0 {
        rules.happy_regen_seconds
    } else {
        regen_seconds
    };
    if band_rate == 0 {
        return minutes;
    }
    let gained = (left / u64::from(band_rate)).min(u64::from(max - minutes));
    minutes + gained as u16
}

/// Stamina spent on a creature kill that gives experience (`StaminaRules::kill_minutes`).
/// TibiaWiki `Stamina` rev 321565 (2010-08-20): "Stamina is only drained when you are
/// gaining experience after killing a monster ... The minimum stamina you can lose is two
/// minutes, even if you kill just one monster", and the pool lasts "42 hours" of hunting.
/// The wiki gives no pace for a running hunt; like TFS, a kill within a minute after the
/// paid time costs one minute, any other kill `kill_minutes`, and kills inside the paid
/// time cost nothing. `paid_until_ms` is the server time the spent minutes cover.
/// Returns true when the bar changed.
pub fn spend_on_kill(
    minutes: &mut u16,
    paid_until_ms: &mut u64,
    now_ms: u64,
    kill_minutes: u16,
) -> bool {
    if kill_minutes == 0 || *minutes == 0 || (*paid_until_ms != 0 && now_ms < *paid_until_ms) {
        return false;
    }
    let hunting = *paid_until_ms != 0 && now_ms - *paid_until_ms <= 60_000;
    let spent = if hunting { 1 } else { kill_minutes };
    *minutes = minutes.saturating_sub(spent);
    *paid_until_ms = now_ms.saturating_add(u64::from(spent) * 60_000);
    true
}

impl GameWorld {
    /// Rest regen and combat drain. Called once per creature-counter fire.
    pub(crate) fn tick_stamina(&mut self) {
        let max = self.mechanics.profile.stamina_max_minutes;
        if max == 0 {
            return;
        }
        // From 8.41 stamina only comes back while logged off (`offline_regen`).
        let regen_ms = if self.mechanics.profile.stamina_rules.regen_online {
            u64::from(self.mechanics.profile.stamina_regen_seconds).saturating_mul(1000)
        } else {
            0
        };
        // With `kill_minutes` only creature kills spend stamina (`spend_on_kill`), and
        // `stamina_hunt_ms` holds the time those kills paid for.
        let kill_drain = self.mechanics.profile.stamina_rules.kill_minutes > 0;
        let drain_ms = u64::from(self.mechanics.profile.stamina_drain_seconds).saturating_mul(1000);
        let round_nr = self.clock.round_nr;
        let mut changed: Vec<CreatureId> = Vec::new();

        for (cid, kind) in self.creatures.iter_mut() {
            let CreatureKind::Player(p) = kind else {
                continue;
            };
            if p.base.health <= 0 || p.base.is_dead {
                continue;
            }
            let hunting = p.earliest_logout_round > round_nr;
            if hunting {
                p.stamina_rest_ms = 0;
                if kill_drain || drain_ms == 0 || p.stamina_minutes == 0 {
                    continue;
                }
                p.stamina_hunt_ms = p.stamina_hunt_ms.saturating_add(TICK_MS);
                if p.stamina_hunt_ms >= drain_ms {
                    p.stamina_hunt_ms -= drain_ms;
                    p.stamina_minutes -= 1;
                    changed.push(cid);
                }
            } else {
                if !kill_drain {
                    p.stamina_hunt_ms = 0;
                }
                if regen_ms == 0 || p.stamina_minutes >= max {
                    p.stamina_rest_ms = 0;
                    continue;
                }
                p.stamina_rest_ms = p.stamina_rest_ms.saturating_add(TICK_MS);
                if p.stamina_rest_ms >= regen_ms {
                    p.stamina_rest_ms -= regen_ms;
                    p.stamina_minutes = p.stamina_minutes.saturating_add(1).min(max);
                    changed.push(cid);
                }
            }
        }

        for cid in changed {
            self.send_player_stats(cid);
        }
    }

    /// `player:setStamina` — clamp to the formula max (`800src/luascript.cpp`).
    pub(crate) fn player_set_stamina_u64(&mut self, player_u64: u64, minutes: u16) -> bool {
        let Some(cid) = self.resolve_creature_u64(player_u64) else {
            return false;
        };
        let max = self.mechanics.profile.stamina_max_minutes;
        let capped = if max == 0 { minutes } else { minutes.min(max) };
        {
            let Some(p) = self.creatures.player_mut(cid) else {
                return false;
            };
            p.stamina_minutes = capped;
            p.stamina_rest_ms = 0;
            p.stamina_hunt_ms = 0;
        }
        self.send_player_stats(cid);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::CreatureKind;
    use crate::test_support::{insert_player, minimal_world, test_player};
    use tfs_rust_common::Position;

    const C: StaminaRules = StaminaRules::CLASSIC;

    #[test]
    fn login_lifts_schema_default_and_keeps_empty() {
        assert_eq!(stamina_after_login(2520, 0, 56 * 60, 180, &C), 56 * 60);
        assert_eq!(stamina_after_login(0, 0, 56 * 60, 180, &C), 0);
        assert_eq!(stamina_after_login(100, 0, 56 * 60, 180, &C), 100);
        assert_eq!(stamina_after_login(4000, 0, 56 * 60, 180, &C), 56 * 60);
        assert_eq!(stamina_after_login(2520, 0, 0, 180, &C), 2520);
    }

    #[test]
    fn login_offline_rest_uses_regen_seconds() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let last = now.saturating_sub(180 * 2);
        assert_eq!(stamina_after_login(10, last, 56 * 60, 180, &C), 12);
    }

    #[test]
    fn rest_tick_recovers_one_minute() {
        let mut world = minimal_world();
        world.mechanics.profile.stamina_rules = StaminaRules::CLASSIC;
        world.mechanics.profile.stamina_regen_seconds = 1;
        let mut player = test_player("Rest", Position::new(100, 100, 7));
        player.stamina_minutes = 10;
        player.earliest_logout_round = 0;
        let cid = insert_player(&mut world, player);
        world.clock.round_nr = 5;
        world.tick_stamina();
        let CreatureKind::Player(p) = world.creatures.get(cid).unwrap() else {
            panic!("player");
        };
        assert_eq!(p.stamina_minutes, 11);
    }

    #[test]
    fn combat_tick_spends_one_minute() {
        let mut world = minimal_world();
        world.mechanics.profile.stamina_rules = StaminaRules::CLASSIC;
        world.mechanics.profile.stamina_drain_seconds = 1;
        let mut player = test_player("Hunt", Position::new(100, 100, 7));
        player.stamina_minutes = 10;
        player.earliest_logout_round = 50;
        let cid = insert_player(&mut world, player);
        world.clock.round_nr = 5;
        world.tick_stamina();
        let CreatureKind::Player(p) = world.creatures.get(cid).unwrap() else {
            panic!("player");
        };
        assert_eq!(p.stamina_minutes, 9);
    }

    #[test]
    fn combat_860_spends_nothing_without_kills() {
        let mut world = minimal_world();
        world.mechanics.profile.stamina_drain_seconds = 1;
        world.mechanics.profile.stamina_rules = StaminaRules::for_version(860);
        let mut player = test_player("Hunt", Position::new(100, 100, 7));
        player.stamina_minutes = 10;
        player.stamina_hunt_ms = 5000;
        player.earliest_logout_round = 50;
        let cid = insert_player(&mut world, player);
        world.clock.round_nr = 5;
        for _ in 0..3 {
            world.tick_stamina();
        }
        let p = world.creatures.player(cid).unwrap();
        assert_eq!((p.stamina_minutes, p.stamina_hunt_ms), (10, 5000));
    }

    #[test]
    fn kills_spend_two_minutes_alone_then_one_per_minute() {
        let (mut m, mut paid) = (100u16, 0u64);
        // A lone kill: two minutes.
        assert!(spend_on_kill(&mut m, &mut paid, 1_000_000, 2));
        assert_eq!((m, paid), (98, 1_120_000));
        // Kills inside the paid time are free.
        assert!(!spend_on_kill(&mut m, &mut paid, 1_119_999, 2));
        assert_eq!(m, 98);
        // Hunting on: one minute per minute.
        assert!(spend_on_kill(&mut m, &mut paid, 1_150_000, 2));
        assert_eq!((m, paid), (97, 1_210_000));
        // A kill more than a minute after the paid time: two minutes again.
        assert!(spend_on_kill(&mut m, &mut paid, 1_270_001, 2));
        assert_eq!(m, 95);
        // Never below zero; off when `kill_minutes` is 0.
        let (mut one, mut p1) = (1u16, 0u64);
        assert!(spend_on_kill(&mut one, &mut p1, 5, 2));
        assert_eq!(one, 0);
        assert!(!spend_on_kill(&mut one, &mut p1, 10_000_000, 2));
        let (mut m0, mut p0) = (50u16, 0u64);
        assert!(!spend_on_kill(&mut m0, &mut p0, 5, 0));
        assert_eq!(m0, 50);
    }

    #[test]
    fn disabled_pool_does_not_move() {
        let mut world = minimal_world();
        world.mechanics.profile.stamina_max_minutes = 0;
        world.mechanics.profile.stamina_regen_seconds = 1;
        let mut player = test_player("Off", Position::new(100, 100, 7));
        player.stamina_minutes = 10;
        let cid = insert_player(&mut world, player);
        world.tick_stamina();
        let CreatureKind::Player(p) = world.creatures.get(cid).unwrap() else {
            panic!("player");
        };
        assert_eq!(p.stamina_minutes, 10);
    }

    #[test]
    fn offline_regen_860_waits_ten_minutes_then_uses_the_two_rates() {
        let r = StaminaRules::for_version(860);
        let max = 42 * 60;
        // Nothing before 10 minutes offline.
        assert_eq!(offline_regen(100, 599, max, 180, &r), 100);
        // Then 1 minute per 3 minutes below hour 40.
        assert_eq!(offline_regen(100, 600 + 180 * 7, max, 180, &r), 107);
        // Reaching 40 h, the rest goes at 1 minute per 10 minutes.
        let below = 40 * 60 - 2;
        assert_eq!(
            offline_regen(below, 600 + 2 * 180 + 3 * 600 + 599, max, 180, &r),
            40 * 60 + 3
        );
        // Never past the pool.
        assert_eq!(offline_regen(max - 1, 1_000_000, max, 180, &r), max);
        // 8.41: hour 42 only, 1 per 12 minutes.
        let r841 = StaminaRules::for_version(841);
        assert_eq!(
            offline_regen(41 * 60, 600 + 720 * 2, max, 180, &r841),
            41 * 60 + 2
        );
        assert_eq!(
            offline_regen(40 * 60, 600 + 180 * 2, max, 180, &r841),
            40 * 60 + 2
        );
    }

    #[test]
    fn classic_offline_regen_is_unchanged() {
        assert_eq!(offline_regen(10, 360, 56 * 60, 180, &C), 12);
        assert_eq!(
            offline_regen(56 * 60 - 1, 100_000, 56 * 60, 180, &C),
            56 * 60
        );
    }

    #[test]
    fn no_online_rest_regen_from_841() {
        let mut world = minimal_world();
        world.mechanics.profile.stamina_regen_seconds = 1;
        world.mechanics.profile.stamina_rules = StaminaRules::for_version(860);
        let mut player = test_player("Rest", Position::new(100, 100, 7));
        player.stamina_minutes = 10;
        player.earliest_logout_round = 0;
        let cid = insert_player(&mut world, player);
        world.clock.round_nr = 5;
        world.tick_stamina();
        let CreatureKind::Player(p) = world.creatures.get(cid).unwrap() else {
            panic!("player");
        };
        assert_eq!(p.stamina_minutes, 10);
    }
}
