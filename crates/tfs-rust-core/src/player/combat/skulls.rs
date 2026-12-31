//! 772 player-killing marks — AttackedPlayers / Aggressor / skulls / murders.
//!
//! Domain: TFS-shaped player combat marks (secure mode, skull wire).
//! Outcomes: `crplayer.cc` `IsAttackJustified` / `RecordAttack` / `RecordMurder` /
//! `CheckPlayerkilling` / `ClearPlayerkillingMarks` / `GetPlayerkillingMark`;
//! timer `crmain.cc:1102`; kill logout `crmain.cc:822`; wire `sending.cc:1045`.

use tfs_rust_common::Position;
use tfs_rust_common::WorldType;
use tfs_rust_common::enums::SkullType;
use tfs_rust_net::outgoing::send_text_message;
use tfs_rust_net::outgoing_extra::{
    UnjustifiedPoints, send_creature_shield, send_creature_skull, send_unjustified_points,
};

use crate::creature::CreatureKind;
use crate::creature::Player;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::login_out::creature_wire_id;

/// 772 former-mark / former-party justification window (`crplayer.cc:1421`, `1434`, `1679`).
const FORMER_MARK_ROUNDS: u32 = 5;

/// 772 `TALK_ADMIN_MESSAGE` (`enums.hh`) — murder warning text class.
const TALK_ADMIN_MESSAGE: u8 = 18;

/// 772 `CheckPlayerkilling` result: 0 = ok, 1 = red skull, 2 = ban.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlayerkillingVerdict {
    None = 0,
    RedSkull = 1,
    Banishment = 2,
}

impl Player {
    /// 772 `TPlayer::IsAttacker` — `crplayer.cc:1414–1430`.
    pub(crate) fn is_attacker(
        &self,
        victim: CreatureId,
        check_former: bool,
        round_nr: u32,
    ) -> bool {
        if self.attacked_players.contains(&victim) {
            return true;
        }
        if check_former
            && self.former_logout_round.saturating_add(FORMER_MARK_ROUNDS) >= round_nr
            && self.former_attacked_players.contains(&victim)
        {
            return true;
        }
        false
    }

    /// 772 `TPlayer::IsAggressor` — `crplayer.cc:1432–1436`.
    pub(crate) fn is_aggressor(&self, check_former: bool, round_nr: u32) -> bool {
        self.aggressor
            || (check_former
                && self.former_aggressor
                && self.former_logout_round.saturating_add(FORMER_MARK_ROUNDS) >= round_nr)
    }

    /// 772 `TPlayer::GetPartyLeader` key — `crplayer.cc:1678–1684` (party id stand-in).
    pub(crate) fn party_key(&self, check_former: bool, round_nr: u32) -> Option<u32> {
        if self.social.party_leaving_round == 0 {
            return self.social.party_id.filter(|&id| id != 0);
        }
        if !check_former {
            return None;
        }
        if self
            .social
            .party_leaving_round
            .saturating_add(FORMER_MARK_ROUNDS)
            >= round_nr
        {
            return self
                .social
                .former_party_id
                .or(self.social.party_id)
                .filter(|&id| id != 0);
        }
        None
    }

    /// 772 `TPlayer::InPartyWith` — `crplayer.cc:1686–1694`.
    pub(crate) fn in_party_with(&self, other: &Self, check_former: bool, round_nr: u32) -> bool {
        let (Some(a), Some(b)) = (
            self.party_key(check_former, round_nr),
            other.party_key(check_former, round_nr),
        ) else {
            return false;
        };
        // 7.72 compares the leaders: a party disbanded and founded again by the same leader
        // is the same one.
        match (self.social.party_leader, other.social.party_leader) {
            (Some(a), Some(b)) => a == b,
            _ => a == b,
        }
    }

    /// Mark party leave for CheckFormer window — `crplayer.cc:1701–1703`.
    pub(crate) fn leave_party_marks(&mut self, round_nr: u32) {
        if let Some(pid) = self.social.party_id {
            self.social.former_party_id = Some(pid);
        }
        self.social.party_leaving_round = round_nr;
        self.social.party_id = None;
    }

    /// Join / rejoin clears leave window — `crplayer.cc:1696–1699`.
    pub(crate) fn join_party_marks(&mut self, party_id: u32, leader: Option<u32>) {
        self.social.party_leader = leader;
        self.social.party_id = Some(party_id);
        self.social.party_leaving_round = 0;
        self.social.former_party_id = None;
    }

    /// 772 `TPlayer::CheckPlayerkilling` — `crplayer.cc:1551–1584`.
    pub(crate) fn check_playerkilling(
        &self,
        now: i64,
        day_secs: u32,
        week_secs: u32,
        month_secs: u32,
        day_red: u32,
        week_red: u32,
        month_red: u32,
        day_ban: u32,
        week_ban: u32,
        month_ban: u32,
    ) -> PlayerkillingVerdict {
        let mut last_day = 0u32;
        let mut last_week = 0u32;
        let mut last_month = 0u32;
        for &ts in &self.murder_timestamps {
            if ts == 0 {
                continue;
            }
            let age = now.saturating_sub(ts);
            if age < i64::from(day_secs) {
                last_day += 1;
            }
            if age < i64::from(week_secs) {
                last_week += 1;
            }
            if age < i64::from(month_secs) {
                last_month += 1;
            }
        }
        if last_day >= day_ban || last_week >= week_ban || last_month >= month_ban {
            PlayerkillingVerdict::Banishment
        } else if last_day >= day_red || last_week >= week_red || last_month >= month_red {
            PlayerkillingVerdict::RedSkull
        } else {
            PlayerkillingVerdict::None
        }
    }

    /// `spans`: for day, week and month its seconds and the kills that make a red skull.
    fn unjustified_points(&self, now: i64, spans: [(u32, u32); 3]) -> UnjustifiedPoints {
        let small = |n: u32| u8::try_from(n).unwrap_or(u8::MAX);
        let kills = |secs: u32| {
            let recent = |&&ts: &&i64| ts != 0 && now.saturating_sub(ts) < i64::from(secs);
            self.murder_timestamps.iter().filter(recent).count() as u32
        };
        let skull_secs = u64::try_from(self.playerkiller_end.saturating_sub(now)).unwrap_or(0);
        UnjustifiedPoints {
            spans: spans.map(|(secs, red)| {
                let kills = kills(secs).min(red);
                (
                    small((kills * 100).checked_div(red).unwrap_or(0)),
                    small(red - kills),
                )
            }),
            skull_days: u8::try_from(skull_secs.div_ceil(86_400)).unwrap_or(u8::MAX),
        }
    }

    /// Shift murder ring left and push `now` — `crplayer.cc:1512–1515`.
    pub(crate) fn push_murder_timestamp(&mut self, now: i64) {
        self.murder_timestamps.rotate_left(1);
        if let Some(last) = self.murder_timestamps.last_mut() {
            *last = now;
        }
    }
}

/// Encode murder timestamps for DB (≤20, drop older than 30 days).
pub fn encode_murder_timestamps(timestamps: &[i64; 20], now: i64) -> String {
    const MONTH: i64 = 30 * 24 * 60 * 60;
    timestamps
        .iter()
        .copied()
        .filter(|&ts| ts != 0 && (now - ts) < MONTH)
        .map(|ts| ts.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// Decode CSV murder timestamps into a 20-slot ring (oldest → newest, right-aligned).
pub fn decode_murder_timestamps(csv: &str) -> [i64; 20] {
    let mut out = [0i64; 20];
    let parsed: Vec<i64> = csv
        .split(',')
        .filter_map(|s| {
            let t = s.trim();
            if t.is_empty() { None } else { t.parse().ok() }
        })
        .collect();
    let take = parsed.len().min(20);
    let start = 20 - take;
    out[start..].copy_from_slice(&parsed[parsed.len() - take..]);
    out
}

impl GameWorld {
    /// 772 `TPlayer::IsAttackJustified` — `crplayer.cc:1438–1460`.
    pub(crate) fn player_is_attack_justified(
        &self,
        attacker: CreatureId,
        victim: CreatureId,
    ) -> bool {
        let Some(vic) = self.creatures.player(victim) else {
            return true;
        };
        if self.settings.pvp.world_type == WorldType::PvpEnforced || vic.playerkiller_end != 0 {
            return true;
        }
        let round_nr = self.clock.round_nr;
        if vic.is_aggressor(true, round_nr) {
            return true;
        }
        let Some(atk) = self.creatures.player(attacker) else {
            return false;
        };
        if vic.in_party_with(atk, true, round_nr) {
            return true;
        }
        vic.is_attacker(attacker, true, round_nr)
    }

    /// 772 `TPlayer::GetPlayerkillingMark` — `crplayer.cc:1650–1676`.
    pub(crate) fn player_get_killing_mark(
        &self,
        subject: CreatureId,
        observer: CreatureId,
    ) -> SkullType {
        if self.settings.pvp.world_type != WorldType::Pvp {
            return SkullType::None;
        }
        let Some(subj) = self.creatures.player(subject) else {
            return SkullType::None;
        };
        let Some(obs) = self.creatures.player(observer) else {
            return SkullType::None;
        };
        if subj.playerkiller_end != 0 {
            if subj.base.skull == SkullType::Black
                && self.mechanics.profile.pvp_rules.black_skull_days > 0
            {
                return SkullType::Black;
            }
            return SkullType::Red;
        }
        if subj.aggressor {
            return SkullType::White;
        }
        if subj.in_party_with(obs, false, self.clock.round_nr) {
            return SkullType::Green;
        }
        if subj.is_attacker(observer, false, self.clock.round_nr) {
            return SkullType::Yellow;
        }
        SkullType::None
    }

    /// 772 `TPlayer::RecordAttack` — `crplayer.cc:1462–1490`.
    pub(crate) fn player_record_attack(&mut self, attacker: CreatureId, victim: CreatureId) {
        if self.settings.pvp.world_type != WorldType::Pvp || attacker == victim {
            return;
        }
        if !self.creatures.player(victim).is_some() {
            return;
        }
        if !self.creatures.player(attacker).is_some() {
            return;
        }

        let round_nr = self.clock.round_nr;
        let skip_yellow = {
            let Some(vic) = self.creatures.player(victim) else {
                return;
            };
            let Some(atk) = self.creatures.player(attacker) else {
                return;
            };
            vic.in_party_with(atk, true, round_nr)
                || vic.is_attacker(attacker, true, round_nr)
                || atk.is_attacker(victim, false, round_nr)
        };

        let mut send_yellow_to_victim = false;
        if !skip_yellow
            && let Some(atk) = self.creatures.player_mut(attacker)
            && !atk.attacked_players.contains(&victim)
        {
            atk.attacked_players.push(victim);
            send_yellow_to_victim = true;
        }
        // The victim's skull packet goes out before `Aggressor` is set
        // (`crplayer.cc:1493-1505`), so it still shows the yellow skull.
        if send_yellow_to_victim {
            self.send_creature_skull_to_conn(attacker, victim);
        }

        let unjustified = !self.player_is_attack_justified(attacker, victim);
        let mut became_aggressor = false;
        if unjustified
            && let Some(atk) = self.creatures.player_mut(attacker)
            && !atk.aggressor
        {
            atk.aggressor = true;
            became_aggressor = true;
        }

        if became_aggressor {
            self.announce_creature_skull(attacker);
        }
    }

    /// [`Self::settle_murder`], and what it leaves of the points of 10.98.
    pub(crate) fn player_record_murder(
        &mut self,
        attacker: CreatureId,
        victim: CreatureId,
    ) -> bool {
        let banished = self.settle_murder(attacker, victim);
        self.send_unjustified_points(attacker);
        banished
    }

    /// 0xB7: how many unjustified kills are left until a red skull.
    pub(crate) fn send_unjustified_points(&mut self, cid: CreatureId) {
        if !self.codec.caps().unjustified_points {
            return;
        }
        let (Some(conn), Some(p)) = (self.conn_for_creature(cid), self.creatures.player(cid))
        else {
            return;
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let cfg = self.settings.pvp;
        let points = p.unjustified_points(
            now,
            [
                (cfg.unjust_day_secs, cfg.kills_day_red),
                (cfg.unjust_week_secs, cfg.kills_week_red),
                (cfg.unjust_month_secs, cfg.kills_month_red),
            ],
        );
        self.enqueue_outgoing(conn, send_unjustified_points(points).into_bytes());
    }

    /// 772 `TPlayer::RecordMurder` — `crplayer.cc:1492–1535`.
    fn settle_murder(&mut self, attacker: CreatureId, victim: CreatureId) -> bool {
        if self.settings.pvp.world_type != WorldType::Pvp || attacker == victim {
            return false;
        }
        if self.player_is_attack_justified(attacker, victim) {
            return false;
        }
        let victim_name = match self.creatures.get(victim) {
            Some(CreatureKind::Player(p)) => p.base.name.clone(),
            _ => return false,
        };
        if !self.creatures.player(attacker).is_some() {
            return false;
        }

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let cfg = self.settings.pvp;

        let (old_end, verdict) = {
            let Some(atk) = self.creatures.player_mut(attacker) else {
                return false;
            };
            atk.push_murder_timestamp(now);
            let verdict = atk.check_playerkilling(
                now,
                cfg.unjust_day_secs,
                cfg.unjust_week_secs,
                cfg.unjust_month_secs,
                cfg.kills_day_red,
                cfg.kills_week_red,
                cfg.kills_month_red,
                cfg.kills_day_ban,
                cfg.kills_week_ban,
                cfg.kills_month_ban,
            );
            let old_end = atk.playerkiller_end;
            (old_end, verdict)
        };

        if let Some(conn) = self.conn_for_creature(attacker) {
            let msg = format!("Warning! The murder of {victim_name} was not justified.");
            self.enqueue_outgoing(
                conn,
                send_text_message(TALK_ADMIN_MESSAGE, &msg).into_bytes(),
            );
        }

        if verdict == PlayerkillingVerdict::None {
            return false;
        }

        // 8.5 (`Skull System` rev 297293): twice the red-skull frags give a black skull
        // for `black_skull_days` instead of a banishment.
        let black_days = self.mechanics.profile.pvp_rules.black_skull_days;
        if verdict == PlayerkillingVerdict::Banishment && black_days > 0 {
            let was_black = self.player_has_black_skull(attacker);
            if let Some(atk) = self.creatures.player_mut(attacker) {
                atk.base.skull = SkullType::Black;
                atk.playerkiller_end =
                    now.saturating_add(i64::from(black_days).saturating_mul(86_400));
            }
            if !was_black {
                self.announce_creature_skull(attacker);
            }
            return false;
        }

        if let Some(atk) = self.creatures.player_mut(attacker) {
            // `max` keeps a longer black-skull end; a red end only ever grows.
            atk.playerkiller_end = atk
                .playerkiller_end
                .max(now.saturating_add(i64::from(cfg.red_skull_duration_secs)));
        }
        if old_end == 0 {
            self.announce_creature_skull(attacker);
        }

        if verdict == PlayerkillingVerdict::Banishment {
            self.enqueue_unjust_kill_banishment(attacker);
            return true;
        }
        false
    }

    /// Minimal `PunishmentOrder` for excessive unjust kills — `crplayer.cc:1528–1533`.
    fn enqueue_unjust_kill_banishment(&mut self, killer: CreatureId) {
        let Some(p) = self.creatures.player(killer) else {
            return;
        };
        let account_id = p.account_id as i32;
        let guid = p.guid.get() as i32;
        let ban_secs = i64::from(self.settings.pvp.ban_days_length).saturating_mul(86_400);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let expires = now.saturating_add(ban_secs);
        let reason = "Exceeding the limit of unjustified kills by 100%.".to_string();
        let db = self.db.clone();
        crate::persistence::db_writer::submit(async move {
            if let Err(e) = tfs_rust_db::player::PlayerStore::new(&db)
                .insert_account_ban(account_id, &reason, now, expires, guid)
                .await
            {
                tracing::error!(?e, account_id, "unjust-kill account ban insert failed");
            }
        });
        if let Some(conn) = self.conn_for_creature(killer) {
            self.sessions.idle_kicks.push((conn, true));
            tracing::warn!(
                ?killer,
                account_id,
                "excessive unjust kills — account banned and kicked"
            );
        }
    }

    /// 772 `CheckAffectedPlayers` — `magic.cc:708–728`.
    pub(crate) fn check_affected_players(&self, caster: CreatureId, pos: Position) -> bool {
        if self.settings.pvp.world_type != WorldType::Pvp {
            return true;
        }
        let secure = matches!(
            self.creatures.get(caster),
            Some(CreatureKind::Player(p)) if p.secure_mode
        );
        if !secure {
            return true;
        }
        let Some(tile) = self.map.get_tile(pos) else {
            return true;
        };
        for &cid in tile.body().creatures() {
            if cid == caster {
                continue;
            }
            if !self.creatures.player(cid).is_some() {
                continue;
            }
            // The spell passes them by (`protectionLevel`), so they are not affected.
            if self.protection_level_blocks(caster, cid) {
                continue;
            }
            if !self.player_is_attack_justified(caster, cid) {
                return false;
            }
        }
        true
    }

    /// RecordDeath + BlockLogout(900) arms for a player victim — `crmain.cc:822–870`;
    /// second record goes to `GetMostDangerousAttacker` only if it is a player (`crmain.cc:862-869`).
    pub(crate) fn player_on_pvp_death_marks(&mut self, victim: CreatureId) {
        if !self.creatures.player(victim).is_some() {
            return;
        }
        let last_hit = self
            .creatures
            .get(victim)
            .and_then(|k| k.base().last_hit_by);
        // `GetMostDangerousAttacker` (`crcombat.cc:895-906`) picks over every creature; only
        // then does `crmain.cc:862-869` require a player — a monster top damager blocks it.
        let window = self.mechanics.profile.exp_attribution_rounds;
        let most_dangerous = self.creatures.get(victim).and_then(|k| {
            k.base()
                .damage_map
                .most_dangerous(self.clock.round_nr, window)
        });

        let attacker = last_hit;
        let responsible = attacker.and_then(|a| self.player_responsible_for_attack(a));

        // 8.5 kill credit (`Updates/8.50` rev 320162): every player who damaged the victim
        // within the attribution window counts as a killer. Taken before the marks change.
        let credited: Vec<CreatureId> = if self
            .mechanics
            .profile
            .pvp_rules
            .kill_credit_all_damage_dealers
        {
            let round_nr = self.clock.round_nr;
            let mut out: Vec<CreatureId> = Vec::new();
            if let Some(k) = self.creatures.get(victim) {
                for (id, _, at) in k.base().damage_map.iter_active() {
                    if round_nr.wrapping_sub(at) >= window {
                        continue;
                    }
                    if let Some(p) = self.player_responsible_for_attack(id)
                        && !out.contains(&p)
                    {
                        out.push(p);
                    }
                }
            }
            out
        } else {
            Vec::new()
        };

        if let Some(atk) = attacker {
            // 8.5: killing in self-defence or a party member gives no protection-zone block.
            let block_pz = self.attack_blocks_pz(atk, victim);
            self.player_block_logout_white_skull(atk, block_pz);
            if let Some(resp) = responsible
                && resp != atk
            {
                self.player_block_logout_white_skull(resp, block_pz);
            }
        }

        let murderer = responsible.filter(|&id| self.creatures.player(id).is_some());
        if let Some(m) = murderer {
            self.player_record_murder(m, victim);
        }

        if let Some(md) = most_dangerous
            && Some(md) != murderer
            && self.creatures.player(md).is_some()
        {
            self.player_record_murder(md, victim);
        }

        for p in credited {
            if Some(p) != murderer && Some(p) != most_dangerous {
                self.player_record_murder(p, victim);
            }
        }
    }

    /// 772 `TPlayer::ClearAttacker` — `crplayer.cc:1586–1609`.
    pub(crate) fn player_clear_attacker(&mut self, subject: CreatureId, cleared: CreatureId) {
        let removed = if let Some(p) = self.creatures.player_mut(subject) {
            if let Some(idx) = p.attacked_players.iter().position(|&id| id == cleared) {
                p.attacked_players.swap_remove(idx);
                true
            } else {
                false
            }
        } else {
            false
        };
        if removed {
            self.send_creature_skull_to_conn(subject, cleared);
        }
    }

    /// 772 `TPlayer::ClearPlayerkillingMarks` — `crplayer.cc:1611–1648`.
    pub(crate) fn clear_playerkilling_marks(&mut self, cid: CreatureId) {
        let Some(p) = self.creatures.player(cid) else {
            return;
        };
        let was_aggressor = p.aggressor;
        let former_victims: Vec<CreatureId> = p.attacked_players.clone();

        if let Some(p) = self.creatures.player_mut(cid) {
            p.former_attacked_players.clone_from(&former_victims);
            p.attacked_players.clear();
            p.former_aggressor = was_aggressor;
            p.former_logout_round = self.clock.round_nr;
            p.aggressor = false;
        }

        if was_aggressor {
            self.announce_creature_skull(cid);
        } else {
            for victim in &former_victims {
                self.send_creature_skull_to_conn(cid, *victim);
            }
        }

        // Players only, in the order a walk over every creature met them.
        let others: Vec<CreatureId> = self
            .creatures
            .player_ids()
            .iter()
            .copied()
            .filter(|&id| id != cid)
            .collect();
        for other in others {
            self.player_clear_attacker(other, cid);
        }
    }

    /// 772 `TPlayer::GetPartyMark` — `crplayer.cc:1714-1739`.
    pub(crate) fn player_get_party_mark(&self, subject: CreatureId, observer: CreatureId) -> u8 {
        use crate::party::PartyShield;

        let Some(_) = self.creatures.player(subject) else {
            return PartyShield::None.into();
        };
        let Some(_) = self.creatures.player(observer) else {
            return PartyShield::None.into();
        };

        // 8.1: a fellow member's shield shows the shared-experience state.
        if let Some(shield) = self.party_shared_exp_shield(subject, observer) {
            return shield.into();
        }
        if self.player_party_leader_cid(observer, false) == Some(subject) {
            return PartyShield::Leader.into();
        }
        if self.player_in_party_with(subject, observer, false) {
            return PartyShield::Member.into();
        }
        if self.player_is_party_leader(observer) && self.is_invited_to_party(subject, observer) {
            return PartyShield::Guest.into();
        }
        if self.player_is_party_leader(subject) && self.is_invited_to_party(observer, subject) {
            return PartyShield::Host.into();
        }
        PartyShield::None.into()
    }

    /// 772 `SendCreatureParty` — `sending.cc:1062-1077` (opcode `0x91`).
    pub(crate) fn send_creature_shield_to_conn(
        &mut self,
        subject: CreatureId,
        observer: CreatureId,
    ) {
        let Some(obs_conn) = self.sessions.creature_to_conn.get(&observer).copied() else {
            return;
        };
        let wire_id = match self.creatures.get(subject) {
            Some(k) => creature_wire_id(subject, k),
            None => return,
        };
        let known = self
            .sessions
            .known_creatures
            .get(&obs_conn)
            .is_some_and(|table| table.contains(wire_id));
        if !known {
            return;
        }
        let mark = self.player_get_party_mark(subject, observer);
        self.enqueue_outgoing(obs_conn, send_creature_shield(wire_id, mark).into_bytes());
    }

    /// 772 `SendCreatureSkull` to one observer connection — `sending.cc:1045–1060`.
    pub(crate) fn send_creature_skull_to_conn(
        &mut self,
        subject: CreatureId,
        observer: CreatureId,
    ) {
        let Some(obs_conn) = self.sessions.creature_to_conn.get(&observer).copied() else {
            return;
        };
        let wire_id = match self.creatures.get(subject) {
            Some(k) => creature_wire_id(subject, k),
            None => return,
        };
        let known = self
            .sessions
            .known_creatures
            .get(&obs_conn)
            .is_some_and(|table| table.is_up_to_date(wire_id));
        if !known {
            return;
        }
        let mark = self.player_get_killing_mark(subject, observer) as u8;
        self.enqueue_outgoing(obs_conn, send_creature_skull(wire_id, mark).into_bytes());
    }

    /// 772 `AnnounceChangedCreature(CREATURE_SKULL_CHANGED)` — per-observer mark.
    pub(crate) fn announce_creature_skull(&mut self, cid: CreatureId) {
        let Some(pos) = self.creatures.get(cid).map(|k| k.position()) else {
            return;
        };
        let wire_id = match self.creatures.get(cid) {
            Some(k) => creature_wire_id(cid, k),
            None => return,
        };
        self.mark_outdated_where_unseen(cid);
        let conns = self.spectator_conns(pos);
        let mut packets: Vec<(tfs_rust_common::ConnId, Vec<u8>)> = Vec::new();
        for conn in conns {
            // `AnnounceChangedCreature` skips connections not in game state
            // (`operate.cc:72`): a victim who just died hears no skull change.
            if self.sessions.dead.contains(&conn) {
                continue;
            }
            let Some(observer) = self.sessions.conn_to_creature.get(&conn).copied() else {
                continue;
            };
            let known = self
                .sessions
                .known_creatures
                .get(&conn)
                .is_some_and(|table| table.contains(wire_id));
            if !known {
                continue;
            }
            let mark = self.player_get_killing_mark(cid, observer) as u8;
            packets.push((conn, send_creature_skull(wire_id, mark).into_bytes()));
        }
        for (conn, pkt) in packets {
            self.enqueue_outgoing(conn, pkt);
        }
    }

    /// Apply FormerParty window when a player leaves a party — `crplayer.cc:1701`.
    pub(crate) fn player_leave_party(&mut self, cid: CreatureId) {
        let round_nr = self.clock.round_nr;
        if let Some(p) = self.creatures.player_mut(cid) {
            p.leave_party_marks(round_nr);
        }
    }

    /// Assign live party id and clear FormerParty window — `crplayer.cc:1696`.
    pub(crate) fn player_join_party(&mut self, cid: CreatureId, party_id: u32) {
        let leader = self
            .parties
            .get(&party_id)
            .and_then(|party| self.creatures.player(party.leader))
            .map(|p| p.guid.get());
        if let Some(p) = self.creatures.player_mut(cid) {
            p.join_party_marks(party_id, leader);
        }
    }

    /// Resolve responsible player for RecordAttack on the damage path (summon → master).
    pub(crate) fn player_responsible_for_attack(&self, attacker: CreatureId) -> Option<CreatureId> {
        match self.creatures.get(attacker) {
            Some(CreatureKind::Player(_)) => Some(attacker),
            Some(k) => k
                .base()
                .master
                .filter(|&m| self.creatures.player(m).is_some()),
            None => None,
        }
    }
}

#[cfg(test)]
#[path = "skulls_tests.rs"]
mod tests;
