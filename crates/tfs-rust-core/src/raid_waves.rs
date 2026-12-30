//! ProcessMonsterRaids — RoundNr AttackWaveQueue.
//! C++ reference: crmain.cc ProcessMonsterRaids / LoadMonsterRaids
//! Pack surface: TFS `data/raids/*.xml` + `Game.startRaid` (`raids.cpp` / `luascript.cpp`).

use std::time::{SystemTime, UNIX_EPOCH};

use tfs_rust_common::Position;
use tfs_rust_content::raids::{RaidCatalog, RaidDefinition, RaidWave};
use tfs_rust_net::outgoing_extra::send_text_message_simple;

use crate::attack_wave_queue::AttackWaveQueue;
use crate::game_world::GameWorld;
use crate::return_value::ReturnValue;

/// TFS `MESSAGE_EVENT_ADVANCE` / 772 event announce (`const.h`).
const MESSAGE_EVENT_ADVANCE: u8 = 0x13;
/// TFS `MESSAGE_STATUS_WARNING` — matches 772 `TALK_ADMIN_MESSAGE` (`enums.hh`).
const MESSAGE_STATUS_WARNING: u8 = 18;
const MESSAGE_STATUS_SMALL: u8 = 20;
const MESSAGE_STATUS_DEFAULT: u8 = 21;
const MESSAGE_INFO_DESCR: u8 = 22;
const MESSAGE_STATUS_CONSOLE_BLUE: u8 = 4;
const MESSAGE_STATUS_CONSOLE_RED: u8 = 17;

/// One AttackWaveQueue entry — `crmain.cc:2021` keyed by ExecutionRound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttackWave {
    pub execution_round: u32,
    pub message: Option<String>,
    pub message_class: u8,
    pub center: Position,
    pub spread: u16,
    pub monster_name: Option<String>,
    pub min_count: u16,
    pub max_count: u16,
    pub lifetime_rounds: u32,
    /// `TAttackWave::Radius` — copied onto the creature (`crmain.cc:1760`, `:2061`).
    /// Default `i32::MAX`. Distinct from `spread` (spawn scatter).
    pub radius: i32,
    /// The name and the text of a Lua file with `onRaid()` (TFS `ScriptEvent`).
    pub script: Option<(String, String)>,
}

/// Catalog + priority queue + TFS `AnotherRaidIsAlreadyExecuting` latch.
#[derive(Debug, Clone, Default)]
pub struct RaidScheduler {
    pub catalog: RaidCatalog,
    queue: AttackWaveQueue<AttackWave>,
    /// Set by [`GameWorld::schedule_raid_now`] (`Raids::running`).
    pub executing: Option<String>,
}

impl RaidScheduler {
    pub fn from_catalog(catalog: RaidCatalog) -> Self {
        Self {
            catalog,
            queue: AttackWaveQueue::default(),
            executing: None,
        }
    }

    pub fn push_wave(&mut self, wave: AttackWave) {
        self.queue.insert(wave.execution_round, wave);
    }

    /// Fire while ExecutionRound <= RoundNr (`crmain.cc` ProcessMonsterRaids).
    pub fn drain_due(&mut self, round_nr: u32) -> Vec<AttackWave> {
        let mut due = Vec::new();
        while self.queue.min_key().is_some_and(|round| round <= round_nr) {
            if let Some((_, wave)) = self.queue.pop() {
                due.push(wave);
            }
        }
        if self.queue.is_empty() {
            self.executing = None;
        }
        due
    }

    fn enqueue_definition(&mut self, def: &RaidDefinition, start_round: u32) {
        for wave in &def.waves {
            enqueue_xml_wave(&mut self.queue, wave, start_round);
        }
    }
}

fn ms_to_rounds(ms: u32) -> u32 {
    ms / 1000
}

/// Corpus default wave lifetime when unset (`crmain.cc:1922`).
const DEFAULT_WAVE_LIFETIME_SECS: u32 = 3600;

/// Max wave end in seconds — `Delay + (Lifetime != 0 ? Lifetime : 3600)` (`crmain.cc:1922-1925`).
pub(crate) fn raid_duration_secs(def: &RaidDefinition) -> u32 {
    def.waves.iter().map(wave_end_secs).max().unwrap_or(0)
}

fn wave_end_secs(wave: &RaidWave) -> u32 {
    match wave {
        RaidWave::Announce { delay_ms, .. }
        | RaidWave::SingleSpawn { delay_ms, .. }
        | RaidWave::Script { delay_ms, .. } => delay_ms / 1000 + DEFAULT_WAVE_LIFETIME_SECS,
        RaidWave::AreaSpawn {
            delay_ms,
            lifetime_ms,
            ..
        } => {
            delay_ms / 1000
                + if *lifetime_ms > 0 {
                    lifetime_ms / 1000
                } else {
                    DEFAULT_WAVE_LIFETIME_SECS
                }
        }
    }
}

/// Interval start draw `RoundNr + random(0, SecondsToReboot - Duration)` (`crmain.cc:1997`, `:2014`).
fn interval_start_round(
    round_nr: u32,
    seconds_to_reboot: u32,
    duration: u32,
    random: &impl Fn(i32, i32) -> i32,
) -> u32 {
    let window = seconds_to_reboot.saturating_sub(duration);
    let jitter = random(0, window as i32).max(0) as u32;
    round_nr.saturating_add(jitter)
}

/// Boot raid plan in scan order — `LoadMonsterRaids` (`crmain.cc:1958-2016`).
///
/// Small raids are queued as their roll passes. Big raids that pass draw
/// `TieBreaker = random(0, 99)`; the strictly highest is queued after the scan. A dated big
/// raid inside the window sets the tie breaker to 100, so no interval big raid can win.
pub(crate) fn plan_boot_raids<'a>(
    defs: &[&'a RaidDefinition],
    now_unix: i64,
    round_nr: u32,
    seconds_to_reboot: u32,
    random: impl Fn(i32, i32) -> i32,
) -> Vec<(&'a RaidDefinition, u32)> {
    let mut planned = Vec::new();
    // (winner, duration), tie breaker — `BigRaidName` / `BigRaidDuration` / `BigRaidTieBreaker`.
    let mut big_winner: Option<(&RaidDefinition, u32)> = None;
    let mut big_tie_breaker = -1;
    for &def in defs {
        if let Some(date) = def.date_unix {
            let window_end = now_unix.saturating_add(i64::from(seconds_to_reboot));
            if now_unix <= date && date <= window_end {
                let delta = (date - now_unix).clamp(0, i64::from(u32::MAX)) as u32;
                planned.push((def, round_nr.saturating_add(delta)));
                if def.big {
                    big_winner = None;
                    big_tie_breaker = 100;
                }
            }
            continue;
        }
        let Some(interval) = def.interval_secs.filter(|s| *s > 0) else {
            continue;
        };
        let duration = raid_duration_secs(def);
        if duration > seconds_to_reboot {
            continue;
        }
        let interval_hi = interval.saturating_sub(1).min(i32::MAX as u32) as i32;
        if random(0, interval_hi) >= seconds_to_reboot as i32 {
            continue;
        }
        if !def.big {
            planned.push((
                def,
                interval_start_round(round_nr, seconds_to_reboot, duration, &random),
            ));
            continue;
        }
        let tie_breaker = random(0, 99);
        if tie_breaker > big_tie_breaker {
            big_winner = Some((def, duration));
            big_tie_breaker = tie_breaker;
        }
    }
    if let Some((def, duration)) = big_winner {
        planned.push((
            def,
            interval_start_round(round_nr, seconds_to_reboot, duration, &random),
        ));
    }
    planned
}

fn announce_message_class(announce_type: &str) -> u8 {
    match announce_type.trim().to_ascii_lowercase().as_str() {
        "warning" => MESSAGE_STATUS_WARNING,
        "event" => MESSAGE_EVENT_ADVANCE,
        "default" => MESSAGE_STATUS_DEFAULT,
        "description" => MESSAGE_INFO_DESCR,
        "smallstatus" => MESSAGE_STATUS_SMALL,
        "blueconsole" => MESSAGE_STATUS_CONSOLE_BLUE,
        "redconsole" => MESSAGE_STATUS_CONSOLE_RED,
        _ => MESSAGE_EVENT_ADVANCE,
    }
}

fn queue_push(queue: &mut AttackWaveQueue<AttackWave>, wave: AttackWave) {
    queue.insert(wave.execution_round, wave);
}

fn enqueue_xml_wave(queue: &mut AttackWaveQueue<AttackWave>, wave: &RaidWave, start_round: u32) {
    match wave {
        RaidWave::Announce {
            delay_ms,
            announce_type,
            message,
        } => {
            queue_push(
                queue,
                AttackWave {
                    execution_round: start_round.saturating_add(ms_to_rounds(*delay_ms)),
                    message: Some(message.clone()),
                    message_class: announce_message_class(announce_type),
                    center: Position::default(),
                    spread: 0,
                    monster_name: None,
                    min_count: 0,
                    max_count: 0,
                    lifetime_rounds: 0,
                    radius: i32::MAX,
                    script: None,
                },
            );
        }
        RaidWave::AreaSpawn {
            delay_ms,
            lifetime_ms,
            radius,
            center,
            monsters,
        } => {
            let exec = start_round.saturating_add(ms_to_rounds(*delay_ms));
            let lifetime_rounds = ms_to_rounds(*lifetime_ms);
            for m in monsters {
                queue_push(
                    queue,
                    AttackWave {
                        execution_round: exec,
                        message: None,
                        message_class: MESSAGE_EVENT_ADVANCE,
                        center: *center,
                        spread: *radius,
                        monster_name: Some(m.name.clone()),
                        min_count: m.min_amount,
                        max_count: m.max_amount,
                        lifetime_rounds,
                        radius: i32::MAX,
                        script: None,
                    },
                );
            }
        }
        RaidWave::Script {
            delay_ms,
            file,
            text,
        } => {
            queue_push(
                queue,
                AttackWave {
                    execution_round: start_round.saturating_add(ms_to_rounds(*delay_ms)),
                    message: None,
                    message_class: MESSAGE_EVENT_ADVANCE,
                    center: Position::default(),
                    spread: 0,
                    monster_name: None,
                    min_count: 0,
                    max_count: 0,
                    lifetime_rounds: 0,
                    radius: i32::MAX,
                    script: Some((file.clone(), text.clone())),
                },
            );
        }
        RaidWave::SingleSpawn {
            delay_ms,
            name,
            position,
        } => {
            queue_push(
                queue,
                AttackWave {
                    execution_round: start_round.saturating_add(ms_to_rounds(*delay_ms)),
                    message: None,
                    message_class: MESSAGE_EVENT_ADVANCE,
                    center: *position,
                    spread: 0,
                    monster_name: Some(name.clone()),
                    min_count: 1,
                    max_count: 1,
                    lifetime_rounds: 0,
                    radius: i32::MAX,
                    script: None,
                },
            );
        }
    }
}

fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// TFS `RETURNVALUE_*` integers for `Game.startRaid` (`constants.rs`).
pub(crate) fn raid_return_to_lua_i32(rv: ReturnValue) -> i32 {
    match rv {
        ReturnValue::NoError => 0,
        ReturnValue::NoSuchRaidExists => 61,
        ReturnValue::AnotherRaidIsAlreadyExecuting => 62,
        _ => 1,
    }
}

impl GameWorld {
    /// `Game.startRaid(name)` — queue waves at `round_nr + delay_rounds`.
    pub fn schedule_raid_now(&mut self, name: &str) -> Result<(), ReturnValue> {
        let Some(def) = self.raids.catalog.get(name).cloned() else {
            return Err(ReturnValue::NoSuchRaidExists);
        };
        if self.raids.executing.is_some() {
            return Err(ReturnValue::AnotherRaidIsAlreadyExecuting);
        }
        self.raids.executing = Some(def.name.clone());
        self.raids.enqueue_definition(&def, self.clock.round_nr);
        Ok(())
    }

    /// Queue one attack wave due this round (`AttackWaveQueue.insert(RoundNr, ..)`),
    /// for the parity lab.
    pub fn queue_attack_wave_now(&mut self, mut wave: AttackWave) {
        wave.execution_round = self.clock.round_nr;
        self.raids.push_wave(wave);
    }

    /// Boot interval / dated raids gated by `SecondsToReboot`, one big raid at most
    /// (`crmain.cc:1958-2016` `LoadMonsterRaids`).
    pub fn schedule_interval_raids_at_boot(&mut self) {
        let round_nr = self.clock.round_nr;
        let now = unix_now_secs();
        let seconds_to_reboot = self.server_save.seconds_until_fire(now);
        let planned: Vec<(RaidDefinition, u32)> = {
            // The corpus scans `readdir` order; name order keeps the RNG draws reproducible.
            let mut defs: Vec<&RaidDefinition> = self.raids.catalog.by_name.values().collect();
            defs.sort_unstable_by(|a, b| a.name.cmp(&b.name));
            plan_boot_raids(&defs, now, round_nr, seconds_to_reboot, |lo, hi| {
                self.parity_random(lo, hi)
            })
            .into_iter()
            .map(|(def, start)| (def.clone(), start))
            .collect()
        };
        for (def, start) in &planned {
            self.raids.enqueue_definition(def, *start);
        }
    }

    /// C++ `ProcessMonsterRaids` — drain due waves after ProcessMonsterhomes (`main.cc:355`).
    /// Corpus only *sets* `LifeEndRound` at spawn; `IdleStimulus` drains it (`crnonpl.cc:2352`).
    pub fn process_monster_raids(&mut self) {
        let due = self.raids.drain_due(self.clock.round_nr);
        for wave in due {
            if let Some(ref text) = wave.message
                && !text.is_empty()
            {
                self.broadcast_raid_announce(wave.message_class, text);
            }
            if wave.monster_name.is_some() {
                self.spawn_raid_wave(&wave);
            }
            if let Some((file, text)) = &wave.script {
                let chunk = format!("{text}\nonRaid()\nonRaid = nil");
                if let Err(error) = crate::lua::scope::run_lua_chunk(self, file, &chunk) {
                    tracing::warn!(file, error, "the script of a raid failed");
                }
            }
        }
    }

    fn broadcast_raid_announce(&mut self, msg_class: u8, text: &str) {
        let conns = self.broadcast_recipient_conns();
        let pkt = send_text_message_simple(msg_class, text).into_bytes();
        for conn in conns {
            self.enqueue_outgoing(conn, pkt.clone());
        }
    }

    fn spawn_raid_wave(&mut self, wave: &AttackWave) {
        let Some(ref name) = wave.monster_name else {
            return;
        };
        let min = i32::from(wave.min_count);
        let max = i32::from(wave.max_count.max(wave.min_count));
        let cap = self.mechanics.profile.raid_wave_max_count.max(1);
        let count = (self.parity_random(min, max).max(0) as u32).min(cap);
        let life_end = if wave.lifetime_rounds > 0 {
            Some(self.clock.round_nr.saturating_add(wave.lifetime_rounds))
        } else {
            None
        };
        for _ in 0..count {
            let pos = self.raid_spawn_position(wave);
            let Some(pos) = self.search_free_field(pos, 1) else {
                continue;
            };
            if self.tile_in_protection_zone(pos) {
                continue;
            }
            // `CreateMonster(Race, x, y, z, 0, 0, true)`: the teleport effect (11) after it
            // appears (`crnonpl.c:2196`).
            match self.lua_script_create_monster(name, pos.x, pos.y, pos.z, true, true, 11) {
                Ok(Some(id_bits)) => {
                    set_monster_raid_spawn(self, id_bits, life_end, wave.radius);
                }
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!(monster = %name, error = %e, "raid spawn failed");
                }
            }
        }
    }

    /// `random(-Spread, Spread)` for x then y (`crmain.c:1594-1595`); a spread of 0 still
    /// draws, as `random(0, 0)` calls `rand()`.
    fn raid_spawn_position(&self, wave: &AttackWave) -> Position {
        let spread = i32::from(wave.spread);
        let dx = self.parity_random(-spread, spread);
        let dy = self.parity_random(-spread, spread);
        let x = (i32::from(wave.center.x) + dx).clamp(0, i32::from(u16::MAX)) as u16;
        let y = (i32::from(wave.center.y) + dy).clamp(0, i32::from(u16::MAX)) as u16;
        Position {
            x,
            y,
            z: wave.center.z,
        }
    }
}

/// `crmain.cc:2061` — `Creature->Radius = Wave->Radius`, then optional `LifeEndRound`.
fn set_monster_raid_spawn(
    world: &mut GameWorld,
    id_bits: u64,
    life_end_round: Option<u32>,
    radius: i32,
) {
    let Some(cid) = world.resolve_creature_u64(id_bits) else {
        return;
    };
    if let Some(m) = world.creatures.monster_mut(cid) {
        m.radius = radius;
        m.start_position = m.base.position;
        if let Some(end) = life_end_round {
            m.life_end_round = Some(end);
        }
    }
}

#[cfg(test)]
#[path = "raid_waves_tests.rs"]
mod tests;
