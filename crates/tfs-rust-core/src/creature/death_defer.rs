//! Deferred death/despawn finalize — 772 ProcessCreatures destructor.
//! C++ reference: crmain.cc Death / ProcessCreatures 878-881, 1108-1125;
//! crplayer.cc TPlayer::Death; crnonpl.cc IdleStimulus 2346-2415, ~TMonster 2113;
//! cract.cc Execute 785; crmain.cc Damage IsDead 488.

use slotmap::Key;
use tfs_rust_common::Position;

use crate::creature::{CreatureKind, MonsterInventory, MonsterState};
use crate::game_world::GameWorld;
use crate::game_world::lifecycle::LogoutPossible;
use crate::ids::{CreatureId, ItemId};
use crate::player::progress::SKILL_LEVEL;
use crate::script_events::{creature_arg, item_arg};
use tfs_rust_common::script_event::CallbackKind;

/// TFS `CONST_ME_POFF` / 772 `EFFECT_POFF` — despawn puff (`crmain.cc` `~TMonster` !IsDead).
const MAGIC_EFFECT_POFF: u8 = 3;
/// `TALK_INFO_MESSAGE` (7.72 numbering; green, the 8.60 Server Log).
const LOOT_MESSAGE_CLASS: u8 = 0x16;

impl GameWorld {
    /// True when the creature is gone or `IsDead` (`crcombat.cc:643` `Target->IsDead`).
    pub(crate) fn creature_is_dead(&self, cid: CreatureId) -> bool {
        self.creatures.get(cid).is_none_or(|k| k.base().is_dead)
    }

    /// 772 `TCreature::Death` + `TPlayer::Death` + Damage lethal tail — flags only.
    ///
    /// Body stays on the map until [`Self::finalize_pending`]. Idempotent if already `is_dead`.
    pub fn mark_dead(&mut self, cid: CreatureId) {
        self.mark_dead_inner(cid, true);
    }

    /// [`Self::mark_dead`] from the lethal branch of `TCreature::Damage`, which has
    /// already sent the zero health bar (`TSkillHitpoints::Set`) and announces it
    /// once more after `Death()` (`crmain.cc:821`, `:874`); `Death()` itself sends
    /// no health bar.
    pub(crate) fn mark_dead_from_damage(&mut self, cid: CreatureId) {
        self.mark_dead_inner(cid, false);
    }

    fn mark_dead_inner(&mut self, cid: CreatureId, announce_health: bool) {
        let Some(kind) = self.creatures.get_mut(cid) else {
            return;
        };
        if kind.base().is_dead {
            return;
        }
        kind.base_mut().is_dead = true;
        kind.base_mut().logging_out = true;

        if announce_health {
            self.announce_health_zero(cid);
        }
        self.record_lethal_outcome(cid);

        let is_player = self.creatures.player(cid).is_some();
        if is_player {
            self.consume_amulet_of_loss_on_death(cid);
            // 772 `TPlayer::Death` (`crplayer.cc:328-365`): player data and the
            // message first (trailing newline is required), then the losses.
            self.send_player_stats(cid);
            self.send_player_advance_message(cid, "You are dead.\n");
            // The 8.00 client opens its "You are dead" window on `0x28`. 7.72 has no
            // such packet; the death itself stays the 772 flow on every version.
            if self.codec.version().caps().death_dialog
                && let Some(conn) = self.conn_for_creature(cid)
            {
                let dialog = if self.codec.version().raw() >= 1098 {
                    // 100: the whole death penalty, no unfair fight.
                    tfs_rust_net::outgoing_extra::send_relogin_window(100)
                } else {
                    tfs_rust_net::outgoing_extra::send_death_dialog_800()
                };
                self.enqueue_outgoing(conn, dialog.into_bytes());
            }
            // `Connection->Die()` right after the message, before `TCreature::Death`
            // and the losses: from here the connection hears no `AnnounceChangedCreature`.
            if let Some(conn) = self.conn_for_creature(cid) {
                self.sessions.dead.insert(conn);
                let is_otclient = matches!(
                    self.creatures.get(cid),
                    Some(CreatureKind::Player(p)) if p.is_otclient()
                );
                self.sessions.dead_state.insert(
                    conn,
                    crate::connections::DeadConnState {
                        last_command_round: self.clock.round_nr,
                        is_otclient,
                    },
                );
            }
            let skill_loss_fraction = matches!(
                self.creatures.get(cid),
                Some(CreatureKind::Player(p)) if p.base.skill_loss
            )
            .then(|| self.player_death_loss_fraction(cid))
            .flatten();
            // Player exp loss + PvP-enforced XP (`crplayer.cc:339-340`) — not monster XP.
            // Its victim grant sends the player data of `TSkillLevel::Decrease`
            // (`crskill.cc:328-330`).
            // The skill losses run inside, after the killers' experience and before the
            // player's own level loss (7.72 `TPlayer::Death`, `crplayer.c`).
            // Pack `onDeath` waits for the corpse in `finalize_creature_death`.
            self.note_death_blessings(cid);
            self.run_handle_creature_death(cid, false, true, None, skill_loss_fraction);
            // `TCreature::Damage` runs `BlockLogout(900)` and `RecordDeath` (murder
            // warning, skulls) only after `Death()` returns (`crmain.cc:820-870`).
            self.player_on_pvp_death_marks(cid);
        }
    }

    /// 772 `StartLogout(true, true)` + monster `State = SLEEPING` (`crnonpl.cc:2352-2415`).
    pub(crate) fn start_logout_despawn(&mut self, cid: CreatureId) {
        self.creature_begin_logout(cid, true, true);
        if let Some(m) = self.creatures.monster_mut(cid) {
            m.state = MonsterState::Sleeping;
        }
    }

    /// 772 `Kill()` — `HP Set(0); Death()` (`cr.hh:567-570`) + idle `SLEEPING`.
    pub(crate) fn kill_for_despawn(&mut self, cid: CreatureId) {
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().health = 0;
        }
        self.mark_dead(cid);
        if let Some(m) = self.creatures.monster_mut(cid) {
            m.state = MonsterState::Sleeping;
        }
    }

    /// 772 `LoggingOut && LogoutPossible == 0` → destructor / logout remove (`crmain.cc:1113-1125`).
    ///
    /// Live game calls this from [`Self::process_creatures`]. The MoveCreatures-only kite
    /// harness also calls it after `player_damage*` so JSONL `creature_death` matches C++
    /// `Damage()` (which runs `Death()` inline). Do **not** call this from `Damage` itself.
    pub fn finalize_pending(&mut self) {
        // 7.72 walks `CreatureList` and deletes in place; the deleted creature's slot then
        // holds the former last entry, which is checked next (`crmain.cc:1113-1125`).
        let mut index = 0;
        while let Some(&cid) = self.creatures.list_order().get(index) {
            let logging_out = self
                .creatures
                .get(cid)
                .is_some_and(|k| k.base().logging_out);
            if !logging_out || self.player_logout_possible(cid) != LogoutPossible::Ok {
                index += 1;
                continue;
            }
            let is_dead = self.creatures.get(cid).is_some_and(|k| k.base().is_dead);
            if is_dead {
                self.finalize_creature_death(cid);
            } else if self.creatures.player(cid).is_some() {
                let _ = self.player_try_finalize_logout(cid);
            } else {
                if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
                    self.broadcast_magic_effect(pos, MAGIC_EFFECT_POFF);
                }
                self.remove_creature(cid);
            }
            if self.creatures.list_order().get(index) == Some(&cid) {
                index += 1;
            }
        }
    }

    /// 8.55 (TibiaWiki `Updates/8.55`, `Stamina` 2010-08-20): the loot of a monster is
    /// destroyed when the player who dealt it the most damage has
    /// `stamina_rules.no_loot_minutes` of stamina or fewer.
    pub(crate) fn stamina_destroys_loot(&self, victim: CreatureId) -> bool {
        let profile = &self.mechanics.profile;
        let limit = profile.stamina_rules.no_loot_minutes;
        if limit == 0 || profile.stamina_max_minutes == 0 {
            return false;
        }
        let Some(m) = self.creatures.monster(victim) else {
            return false;
        };
        let top = m
            .base
            .damage_map
            .most_dangerous(self.clock.round_nr, profile.exp_attribution_rounds);
        top.and_then(|id| self.creatures.player(id))
            .is_some_and(|p| p.stamina_minutes <= limit)
    }

    /// The player told about a monster's loot (`profile.loot_message`): the one who dealt it
    /// the most damage, or the master of that summon.
    pub(crate) fn loot_message_owner(&self, victim: CreatureId) -> Option<CreatureId> {
        if !self.mechanics.profile.loot_message {
            return None;
        }
        let m = self.creatures.monster(victim)?;
        if m.base.master.is_some() {
            return None;
        }
        let top = m.base.damage_map.most_dangerous(
            self.clock.round_nr,
            self.mechanics.profile.exp_attribution_rounds,
        )?;
        let owner = self
            .creatures
            .get(top)
            .and_then(|k| k.base().master)
            .unwrap_or(top);
        self.creatures.player(owner).map(|_| owner)
    }

    /// "Loot of a rat: nothing" / "Loot of an orc: a sabre, 2 gold coins" in green to the
    /// owner, or to every member of the owner's party (TibiaWiki `Party Channel` rev 254560,
    /// 8.4; from 8.5 in the Server Log: "Loot of a creature killed by you or someone in your
    /// party", `Server Log Channel` rev 281228). The wiki's examples disagree on a closing
    /// full stop; this sends none.
    pub(crate) fn send_loot_message(
        &mut self,
        victim: CreatureId,
        owner: CreatureId,
        corpse: ItemId,
    ) {
        let Some(name) = self.creatures.monster(victim).map(|m| {
            self.monsters_db
                .monsters
                .get(&m.base.name.to_lowercase())
                .map(|t| t.name_description.clone())
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| m.base.name.to_lowercase())
        }) else {
            return;
        };
        let contents: Vec<String> = self
            .container_registry
            .get(corpse)
            .map_or_default(|c| c.items.clone())
            .into_iter()
            .filter_map(|id| {
                let item = self.items.get(id)?;
                let it = self.items_db.items.get(&item.item_type)?;
                Some(crate::item::look::item_get_name_description_cpp(
                    item, it, true,
                ))
            })
            .collect();
        let list = if contents.is_empty() {
            "nothing".to_string()
        } else {
            contents.join(", ")
        };
        let text = format!("Loot of {name}: {list}");
        let recipients: Vec<CreatureId> = match self.player_party_id(owner) {
            Some(id) => self
                .parties
                .get(&id)
                .map_or_else(|| vec![owner], |p| p.members.clone()),
            None => vec![owner],
        };
        for cid in recipients {
            if let Some(conn) = self.conn_for_creature(cid) {
                let msg = tfs_rust_net::outgoing_extra::send_text_message_simple(
                    LOOT_MESSAGE_CLASS,
                    &text,
                );
                self.enqueue_outgoing(conn, msg.into_bytes());
            }
        }
    }

    /// `~TCreature` / `~TMonster` — corpse, loot, monster XP, death-save, remove.
    pub(crate) fn finalize_creature_death(&mut self, victim: CreatureId) {
        if self.creatures.get(victim).is_none() {
            return;
        }
        let is_player = self.creatures.player(victim).is_some();
        let is_summon = self
            .creatures
            .get(victim)
            .is_some_and(|k| k.base().master.is_some());

        if is_player {
            // `~TPlayer` (requests, channels, `LeaveParty`, PvP marks, VIP offline) runs
            // before `~TCreature` lays the corpse and drops the inventory
            // (`crplayer.c:1115-1124`, `crmain.c:433-479`).
            self.player_destructor_teardown(victim);
            let corpse = self.player_death_drop_inventory(victim);
            // TFS `Creature::onDeath`: `dropCorpse`, then `onDeath` with the corpse and the
            // unjustified marks taken in `mark_dead` (the marks are cleared above).
            let unjustified = self
                .creatures
                .player(victim)
                .map_or_default(|p| p.death_unjustified);
            crate::death::fire_on_death(
                self,
                victim,
                crate::death::DeathEventInfo {
                    corpse,
                    unjustified,
                    ..Default::default()
                },
            );
        }

        // `~TMonster` grants experience before `~TCreature` places the corpse
        // (`crnonpl.cc:2113`). Pack `onDeath` runs after the race corpse is on the tile.
        let grant_monster_xp = !is_player && !is_summon;
        // The killer's stamina before this kill spends any (`StaminaRules::kill_minutes`).
        let loot_destroyed = self.stamina_destroys_loot(victim);
        if grant_monster_xp {
            self.run_handle_creature_death(victim, false, true, None, None);
        }

        let loot_owner = self.loot_message_owner(victim);
        let corpse_snapshot = self.creatures.get(victim).and_then(|k| {
            let CreatureKind::Monster(m) = k else {
                return None;
            };
            // ~TCreature always places pool+corpse when IsDead (`crmain.cc:207-250`).
            // `drop_loot` / LoseInventory only gates inventory transfer, not the corpse.
            let inventory = if m.base.drop_loot && !loot_destroyed {
                m.inventory.clone()
            } else {
                MonsterInventory::default()
            };
            Some((m.base.position, m.corpse_id, m.blood, inventory))
        });
        if loot_destroyed {
            let carried: Vec<_> = self.creatures.monster(victim).map_or_default(|m| {
                m.inventory
                    .equipment
                    .iter()
                    .take(10)
                    .flatten()
                    .copied()
                    .collect()
            });
            for item in carried {
                self.delete_item_tree(item);
            }
            if let Some(m) = self.creatures.monster_mut(victim) {
                m.inventory = MonsterInventory::default();
            }
        }
        let race_corpse = corpse_snapshot.is_some();
        let corpse = corpse_snapshot.and_then(|(pos, corpse_id, blood, inventory)| {
            self.drop_monster_corpse(pos, corpse_id, blood, &inventory)
        });
        if let Some(corpse) = corpse {
            self.protect_corpse_loot(corpse, victim);
            let has_loot = !loot_destroyed
                && self
                    .creatures
                    .monster(victim)
                    .is_some_and(|m| m.base.drop_loot);
            if has_loot {
                self.run_callback(
                    CallbackKind::DropLoot,
                    &[creature_arg(victim), item_arg(corpse)],
                );
            }
        }
        // A script may have taken the corpse away.
        let corpse = corpse.filter(|&c| self.items.contains_key(c));
        if let Some(corpse) = corpse
            && let Some(owner) = loot_owner
        {
            self.send_loot_message(victim, owner, corpse);
        }

        if let Some(m) = self.creatures.monster(victim) {
            let killer_id = m
                .base
                .damage_map
                .most_dangerous(
                    self.clock.round_nr,
                    self.mechanics.profile.exp_attribution_rounds,
                )
                .map_or(0, |id| id.data().as_ffi());
            tracing::trace!(
                target: "chase",
                event = "creature_death",
                tick = self.chase_trace_tick(),
                id = victim.data().as_ffi(),
                name = m.base.name.as_str(),
                killer_id,
                experience = m.experience,
                corpse_id = %m.corpse_id,
            );
        }

        if grant_monster_xp {
            let on_death = crate::death::DeathEventInfo {
                corpse,
                ..Default::default()
            };
            self.run_handle_creature_death(victim, !race_corpse, false, Some(on_death), None);
        } else if is_summon && !is_player {
            let on_death = crate::death::DeathEventInfo {
                corpse,
                ..Default::default()
            };
            crate::death::fire_on_death(self, victim, on_death);
        }

        if is_player {
            self.prepare_player_death_save(victim);
            match self.build_player_save_data(victim) {
                Ok(mut data) => {
                    let temple = self
                        .player_temple_position(victim)
                        .unwrap_or_else(|| Position::new(0, 0, 0));
                    data.player.posx = i32::from(temple.x);
                    data.player.posy = i32::from(temple.y);
                    data.player.posz = i32::from(temple.z);
                    // crplayer.cc:253-288 `~TPlayer` ResetCharacter rewrites the saved data.
                    let row = &data.player;
                    if crate::death::character_reset::character_reset_due(
                        self.mechanics.profile.death_reset_level,
                        row.vocation,
                        row.level,
                        row.healthmax,
                    ) {
                        let newbie = crate::death::character_reset::newbie_town(&self.map.towns);
                        crate::death::character_reset::apply_character_reset(&mut data, newbie);
                    }
                    self.queue_player_save(data, "death");
                }
                Err(e) => {
                    tracing::warn!(
                        ?e,
                        ?victim,
                        "build_player_save_data failed on death — body still removed"
                    );
                }
            }
        }

        let dead_conn = is_player.then(|| self.conn_for_creature(victim)).flatten();
        // A player's `~TPlayer` teardown already ran before the corpse.
        self.remove_creature_body(victim);
        if let Some(conn) = dead_conn {
            self.unregister_conn_mapping(conn);
            // `~TCreature` `Logout(30)` — not InGame for those rounds (`crmain.cc:300`).
            self.schedule_tcp_close_after(
                conn,
                crate::connection_logout::DEATH_LOGOUT_DELAY_ROUNDS,
            );
        }
    }

    pub(crate) fn announce_health_zero(&mut self, cid: CreatureId) {
        if let Some(snap) = self.combat_notify_snapshot(cid) {
            self.notify_creature_healed(cid, snap);
        }
    }

    fn run_handle_creature_death(
        &mut self,
        victim: CreatureId,
        schedule_generic_corpse: bool,
        grant_experience: bool,
        on_death: Option<crate::death::DeathEventInfo>,
        skill_loss_fraction: Option<f64>,
    ) {
        let decay_now = self.now_ms();
        let victim_active_promotion = self.player_active_promotion(victim);
        let (mut leveled, xp_grants) = crate::death::handle_creature_death(
            self,
            victim,
            decay_now,
            None,
            self.mechanics.profile.step_speed,
            schedule_generic_corpse,
            self.mechanics.profile.corpse_decay_offset_ms,
            self.settings.pvp.world_type,
            self.clock.round_nr,
            victim_active_promotion,
            grant_experience,
            on_death,
        );
        // A dead player's own losses come last: 7.72 `TPlayer::Death` (`crplayer.c`) runs
        // `DistributeExperiencePoints` (PVP_ENFORCED) first, then decreases the skills, then
        // the level (`Skills[0]`), so the killers' experience goes out first.
        // 7.72 `TSkillLevel::Increase`/`Decrease` (`crskill.cc:249-330`): `Jump` sends the
        // level message, then `SendPlayerData`; `DistributeExperiencePoints` shows the
        // exp number after `Increase` returns (`crcombat.cc:957-958`).
        // Killers first, then the dead player's own loss (`crplayer.cc:341-356`).
        let (mut xp_grants, victim_grants): (Vec<_>, Vec<_>) =
            xp_grants.into_iter().partition(|g| g.cid != victim);
        xp_grants.extend(victim_grants);
        for mut grant in xp_grants {
            if grant.cid == victim {
                if let Some(fraction) = skill_loss_fraction {
                    self.apply_player_death_skill_loss(victim, fraction);
                }
                let step_speed = self.mechanics.profile.step_speed;
                if crate::death::apply_victim_experience_loss(self, &mut grant, step_speed) {
                    leveled.push(victim);
                }
            } else if leveled.contains(&grant.cid) {
                // One killer after the other: the new speed of the second comes after the
                // experience number of the first.
                self.announce_creature_speed(grant.cid);
                self.player_check_combat_values(grant.cid);
            }
            self.script_on_advance(
                grant.cid,
                SKILL_LEVEL,
                grant.old_level.max(0).unsigned_abs(),
                grant.new_level.max(0).unsigned_abs(),
            );
            let is_player = self.creatures.player(grant.cid).is_some();
            if is_player && grant.new_level > grant.old_level {
                self.send_player_advance_message(
                    grant.cid,
                    &format!(
                        "You advanced from Level {} to Level {}.",
                        grant.old_level, grant.new_level
                    ),
                );
            } else if is_player && grant.new_level < grant.old_level {
                self.send_player_advance_message(
                    grant.cid,
                    &format!(
                        "You were downgraded from Level {} to Level {}.",
                        grant.old_level, grant.new_level
                    ),
                );
            }
            if is_player {
                self.send_player_stats(grant.cid);
            }
            if grant.amount > 0
                && let Some(pos) = self.creatures.get(grant.cid).map(|k| k.position())
            {
                self.broadcast_experience_popup(grant.cid, pos, grant.amount);
            }
        }
        if leveled.contains(&victim) {
            self.announce_creature_speed(victim);
            self.player_check_combat_values(victim);
        }
    }
}

#[cfg(test)]
mod tests {
    use tfs_rust_common::Position;
    use tfs_rust_common::enums::CombatType;

    use crate::combat::{CombatDamage, CombatParams};
    use crate::creature::CreatureKind;
    use crate::test_world::support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
        insert_player, test_player,
    };

    fn tile_has_item(world: &crate::game_world::GameWorld, pos: Position) -> bool {
        world
            .map
            .get_tile(pos)
            .is_some_and(|t| !t.body().down_items().is_empty())
    }

    #[test]
    fn death_finalizes_on_next_process_creatures() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let monster = insert_monster(&mut world, "Rat", pos, 200);
        if let Some(m) = world.creatures.monster_mut(monster) {
            m.base.health = 1;
            m.base.max_health = 1;
            m.base.drop_loot = true;
        }
        let player = insert_player(&mut world, test_player("Hero", pos));
        world.map.register_creature_at(pos, player);

        let applied = world.combat_execute_with_stimulus(
            Some(player),
            monster,
            &CombatDamage {
                primary: (CombatType::Physical, -50),
                secondary: (CombatType::Physical, 0),
            },
            &CombatParams::default(),
        );
        assert!(applied > 0);
        assert!(
            world.creatures.contains_key(monster),
            "body stays on the map until ProcessCreatures"
        );
        assert!(
            world
                .creatures
                .get(monster)
                .is_some_and(|k| k.base().is_dead && k.base().logging_out)
        );

        world.process_creatures();
        assert!(
            !world.creatures.contains_key(monster),
            "ProcessCreatures destructor removes the body"
        );
        assert!(
            tile_has_item(&world, pos),
            "corpse/pool lands on the death tile at finalize"
        );
    }

    #[test]
    fn dead_body_takes_no_damage() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let monster = insert_monster(&mut world, "Rat", pos, 200);
        world.mark_dead(monster);
        let applied = world.combat_execute_with_stimulus(
            None,
            monster,
            &CombatDamage {
                primary: (CombatType::Physical, -10),
                secondary: (CombatType::Physical, 0),
            },
            &CombatParams::default(),
        );
        assert_eq!(applied, 0, "Damage returns 0 when IsDead (`crmain.cc:488`)");
        assert!(world.creatures.contains_key(monster));
    }

    #[test]
    fn dead_body_runs_no_todo() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let monster = insert_monster(&mut world, "Rat", pos, 200);
        if let Some(k) = world.creatures.get_mut(monster) {
            k.base_mut().health = 50;
            k.base_mut().next_wakeup = Some(0);
        }
        world.mark_dead(monster);
        world.process_creature_todo(monster);
        assert!(
            world.creatures.contains_key(monster),
            "Execute is a no-op on a dead body"
        );
        assert!(
            world
                .creatures
                .get(monster)
                .is_some_and(|k| k.base().next_wakeup.is_some()),
            "wakeup must not be consumed"
        );
    }

    #[test]
    fn summon_despawns_via_idle_after_master_removed() {
        let mut world = beat_driven_test_world();
        let mpos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
        let master = insert_monster(&mut world, "Master", mpos, 200);
        let summon = insert_monster(&mut world, "Summon", mpos, 200);
        if let Some(m) = world.creatures.monster_mut(summon) {
            m.base.bind_master(master, false);
        }
        world.remove_creature(master);
        assert!(
            world.creatures.contains_key(summon),
            "remove_creature must not cascade to summons"
        );

        world.monster_idle_stimulus(summon);
        assert!(
            world.creatures.contains_key(summon),
            "Kill() leaves the summon until ProcessCreatures"
        );
        assert!(
            world
                .creatures
                .get(summon)
                .is_some_and(|k| k.base().is_dead && k.base().logging_out)
        );

        world.process_creatures();
        assert!(
            !world.creatures.contains_key(summon),
            "ProcessCreatures removes the logging-out summon"
        );
        assert!(
            tile_has_item(&world, mpos),
            "monster-master gone uses Kill → corpse (`crmain.cc:207-250`)"
        );
    }

    #[test]
    fn summon_player_master_gone_start_logout() {
        let mut world = beat_driven_test_world();
        let mpos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
        let master = insert_player(&mut world, test_player("Hero", mpos));
        world.map.register_creature_at(mpos, master);
        let summon = insert_monster(&mut world, "Summon", mpos, 200);
        if let Some(m) = world.creatures.monster_mut(summon) {
            m.base.bind_master(master, true);
        }
        world.remove_creature(master);
        world.monster_idle_stimulus(summon);
        assert!(
            world
                .creatures
                .get(summon)
                .is_some_and(|k| k.base().logging_out && !k.base().is_dead),
            "player-master gone → StartLogout (`crnonpl.cc:2388`)"
        );
        world.process_creatures();
        assert!(!world.creatures.contains_key(summon));
    }

    #[test]
    fn combat_killed_summon_leaves_empty_corpse() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let master = insert_player(&mut world, test_player("Hero", pos));
        world.map.register_creature_at(pos, master);
        let summon = insert_monster(&mut world, "Rat", pos, 200);
        if let Some(m) = world.creatures.monster_mut(summon) {
            m.base.bind_master(master, true);
            m.base.drop_loot = false;
            m.base.health = 1;
            m.base.max_health = 1;
        }
        let applied = world.combat_execute_with_stimulus(
            Some(master),
            summon,
            &CombatDamage {
                primary: (CombatType::Physical, -50),
                secondary: (CombatType::Physical, 0),
            },
            &CombatParams::default(),
        );
        assert!(applied > 0);
        assert!(world.creatures.contains_key(summon));
        world.process_creatures();
        assert!(!world.creatures.contains_key(summon));
        assert!(
            tile_has_item(&world, pos),
            "IsDead summon still gets ~TCreature corpse (`crmain.cc:207-250`)"
        );
    }

    #[test]
    fn combat_kill_grants_monster_skill_level_exp() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let kicker = insert_monster(&mut world, "Dragon", pos, 200);
        let victim = insert_monster(&mut world, "Rat", pos, 200);
        if let Some(m) = world.creatures.monster_mut(victim) {
            m.base.health = 1;
            m.base.max_health = 1;
            m.experience = 5;
        }
        let applied = world.combat_execute_with_stimulus(
            Some(kicker),
            victim,
            &CombatDamage {
                primary: (CombatType::Physical, -50),
                secondary: (CombatType::Physical, 0),
            },
            &CombatParams::default(),
        );
        assert!(applied > 0);
        world.process_creatures();
        assert!(!world.creatures.contains_key(victim));
        let got = match world.creatures.get(kicker) {
            Some(CreatureKind::Monster(m)) => m.skill_level_exp,
            _ => panic!("kicker"),
        };
        assert_eq!(
            got, 5,
            "AoE/melee Damage combat-list credit grants SKILL_LEVEL exp to the monster"
        );
    }

    #[test]
    fn logging_out_living_still_runs_todo() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let monster = insert_monster(&mut world, "Rat", pos, 200);
        if let Some(k) = world.creatures.get_mut(monster) {
            k.base_mut().health = 50;
            k.base_mut().next_wakeup = Some(0);
        }
        world.start_logout_despawn(monster);
        assert!(
            world
                .creatures
                .get(monster)
                .is_some_and(|k| k.base().logging_out && !k.base().is_dead && k.base().health > 0)
        );
        world.process_creature_todo(monster);
        let wakeup = world
            .creatures
            .get(monster)
            .and_then(|k| k.base().next_wakeup);
        assert_ne!(
            wakeup,
            Some(0),
            "Execute must run for living LoggingOut (`cract.cc:785`); skip would leave wakeup=0"
        );
        assert!(world.creatures.contains_key(monster));
    }

    /// A rat carrying one item, killed by Hero with `stamina` minutes under the 8.60 rules.
    /// Returns whether the item still exists after the death.
    fn loot_survives_kill_860(stamina: u16) -> bool {
        kill_rat_860(stamina).0
    }

    /// `loot_survives_kill_860`, plus Hero's stamina after the kill.
    fn kill_rat_860(stamina: u16) -> (bool, u16) {
        let mut world = beat_driven_test_world();
        world.mechanics.profile.stamina_max_minutes = 42 * 60;
        world.mechanics.profile.stamina_rules = crate::formulas::StaminaRules::for_version(860);
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let monster = insert_monster(&mut world, "Rat", pos, 200);
        let carried = world.items.insert(crate::item::Item::new(3031, 1));
        if let Some(m) = world.creatures.monster_mut(monster) {
            m.base.health = 1;
            m.base.max_health = 1;
            m.base.drop_loot = true;
            m.experience = 5;
            m.inventory.equipment[4] = Some(carried);
        }
        let mut hero = test_player("Hero", pos);
        hero.stamina_minutes = stamina;
        let player = insert_player(&mut world, hero);
        world.map.register_creature_at(pos, player);
        let applied = world.combat_execute_with_stimulus(
            Some(player),
            monster,
            &CombatDamage {
                primary: (CombatType::Physical, -50),
                secondary: (CombatType::Physical, 0),
            },
            &CombatParams::default(),
        );
        assert!(applied > 0);
        world.process_creatures();
        assert!(!world.creatures.contains_key(monster));
        let left = world.creatures.player(player).unwrap().stamina_minutes;
        (world.items.get(carried).is_some(), left)
    }

    /// 8.60: a creature kill that gives experience spends at least two minutes of stamina.
    #[test]
    fn a_kill_860_spends_two_minutes_of_stamina() {
        assert_eq!(kill_rat_860(20 * 60).1, 20 * 60 - 2);
    }

    #[test]
    fn no_loot_when_the_top_damage_dealer_has_14_hours_or_less() {
        assert!(!loot_survives_kill_860(14 * 60));
        assert!(!loot_survives_kill_860(0));
        assert!(loot_survives_kill_860(14 * 60 + 1));
    }

    #[test]
    fn the_800_rules_keep_the_loot() {
        let mut world = beat_driven_test_world();
        world.mechanics.profile.stamina_max_minutes = 56 * 60;
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let monster = insert_monster(&mut world, "Rat", pos, 200);
        let mut hero = test_player("Hero", pos);
        hero.stamina_minutes = 10;
        let player = insert_player(&mut world, hero);
        if let Some(m) = world.creatures.monster_mut(monster) {
            m.base.damage_map.add(player, 10, world.clock.round_nr);
        }
        assert!(!world.stamina_destroys_loot(monster));
    }

    /// 7.8 rule on 8.60: half experience at 14 hours or less (rounded down).
    #[test]
    fn last_fourteen_hours_give_half_experience() {
        let mut world = beat_driven_test_world();
        world.mechanics.profile.stamina_max_minutes = 42 * 60;
        world.mechanics.profile.stamina_rules = crate::formulas::StaminaRules::for_version(860);
        let pos = Position::new(100, 100, 7);
        let mut hero = test_player("Hero", pos);
        hero.stamina_minutes = 14 * 60;
        let hero = insert_player(&mut world, hero);
        assert_eq!(crate::death::stamina_share(&world, hero, 101), 50);
        world.creatures.player_mut(hero).unwrap().stamina_minutes = 14 * 60 + 1;
        assert_eq!(crate::death::stamina_share(&world, hero, 101), 101);
        // The 8.0 profile keeps full experience.
        world.creatures.player_mut(hero).unwrap().stamina_minutes = 60;
        world.mechanics.profile.stamina_rules = crate::formulas::StaminaRules::CLASSIC;
        assert_eq!(crate::death::stamina_share(&world, hero, 101), 101);
    }

    #[test]
    fn happy_hour_bonus_is_premium_only_and_inside_the_band() {
        let mut world = beat_driven_test_world();
        world.mechanics.profile.stamina_max_minutes = 42 * 60;
        world.mechanics.profile.stamina_rules = crate::formulas::StaminaRules::for_version(860);
        let pos = Position::new(100, 100, 7);
        let mut hero = test_player("Hero", pos);
        hero.stamina_minutes = 40 * 60 + 1;
        hero.premium_ends_at = u32::MAX;
        let hero = insert_player(&mut world, hero);
        // +50%, rounded down.
        assert_eq!(crate::death::stamina_share(&world, hero, 101), 151);
        // Hour 40 and below: no bonus.
        if let Some(p) = world.creatures.player_mut(hero) {
            p.stamina_minutes = 40 * 60;
        }
        assert_eq!(crate::death::stamina_share(&world, hero, 101), 101);
        // Free account: no bonus.
        if let Some(p) = world.creatures.player_mut(hero) {
            p.stamina_minutes = 42 * 60;
            p.premium_ends_at = 0;
        }
        assert_eq!(crate::death::stamina_share(&world, hero, 101), 101);
        // 8.0 rules: no band.
        world.mechanics.profile.stamina_rules = crate::formulas::StaminaRules::CLASSIC;
        if let Some(p) = world.creatures.player_mut(hero) {
            p.premium_ends_at = u32::MAX;
        }
        assert_eq!(crate::death::stamina_share(&world, hero, 101), 101);
    }
}
