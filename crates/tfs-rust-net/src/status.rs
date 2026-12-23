//! The status query of server lists: a client sends `FF FF "info"` and gets an XML text back.
// C++ reference: TFS `protocolstatus.cpp` `ProtocolStatus::sendStatusString`.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::net::IpAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// One answer per address in this time (TFS `statusQueryTimeout`).
const QUERY_PAUSE: Duration = Duration::from_secs(5);

/// The body of the query, after the two length bytes.
const QUERY: &[u8] = b"\xFF\xFFinfo";

/// Is this first packet a status query? A login packet is far longer.
pub fn is_query(body: &[u8]) -> bool {
    body == QUERY
}

/// What does not change while the server runs.
#[derive(Debug, Clone, Default)]
pub struct StatusInfo {
    pub server_name: String,
    pub ip: String,
    pub login_port: u16,
    /// Like `8.60`.
    pub client: String,
    pub motd: String,
    pub max_players: u32,
    pub map_name: String,
    pub map_width: u32,
    pub map_height: u32,
    pub rate_exp: f64,
    pub rate_skill: f64,
    pub rate_loot: f64,
    pub rate_magic: f64,
    pub rate_spawn: f64,
}

/// Creature counts, which the game thread writes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StatusCounts {
    pub players: u32,
    /// Most players online ever.
    pub record: u32,
    pub monsters: u32,
    pub npcs: u32,
}

/// Answers status queries. The game thread and the network threads share one.
#[derive(Debug)]
pub struct StatusService {
    info: StatusInfo,
    started: Instant,
    players: AtomicU32,
    record: AtomicU32,
    monsters: AtomicU32,
    npcs: AtomicU32,
    answered: Mutex<HashMap<IpAddr, Instant>>,
}

impl StatusService {
    pub fn new(info: StatusInfo) -> Self {
        Self {
            info,
            started: Instant::now(),
            players: AtomicU32::new(0),
            record: AtomicU32::new(0),
            monsters: AtomicU32::new(0),
            npcs: AtomicU32::new(0),
            answered: Mutex::default(),
        }
    }

    pub fn set_counts(&self, counts: StatusCounts) {
        self.players.store(counts.players, Ordering::Relaxed);
        self.record.store(counts.record, Ordering::Relaxed);
        self.monsters.store(counts.monsters, Ordering::Relaxed);
        self.npcs.store(counts.npcs, Ordering::Relaxed);
    }

    /// The answer for `peer`, or `None` when it asked less than [`QUERY_PAUSE`] ago. This
    /// computer itself may always ask.
    pub fn answer(&self, peer: IpAddr, now: Instant) -> Option<String> {
        if !peer.is_loopback() {
            let mut answered = self.answered.lock().unwrap_or_else(PoisonError::into_inner);
            answered.retain(|_, at| now.saturating_duration_since(*at) < QUERY_PAUSE);
            if answered.contains_key(&peer) {
                return None;
            }
            answered.insert(peer, now);
        }
        Some(self.xml(now.saturating_duration_since(self.started)))
    }

    fn xml(&self, uptime: Duration) -> String {
        let i = &self.info;
        let count = |n: &AtomicU32| n.load(Ordering::Relaxed);
        let mut out = String::from("<?xml version=\"1.0\"?><tsqp version=\"1.0\">");
        let _ = write!(
            out,
            "<serverinfo uptime=\"{}\" ip=\"{}\" servername=\"{}\" port=\"{}\" location=\"\" \
             url=\"\" server=\"TFS Rust\" version=\"{}\" client=\"{}\"/>\
             <owner name=\"\" email=\"\"/>",
            uptime.as_secs(),
            escape(&i.ip),
            escape(&i.server_name),
            i.login_port,
            env!("CARGO_PKG_VERSION"),
            escape(&i.client),
        );
        let _ = write!(
            out,
            "<players online=\"{}\" max=\"{}\" peak=\"{}\"/>\
             <monsters total=\"{}\"/><npcs total=\"{}\"/>",
            count(&self.players),
            i.max_players,
            count(&self.record),
            count(&self.monsters),
            count(&self.npcs),
        );
        let _ = write!(
            out,
            "<rates experience=\"{}\" skill=\"{}\" loot=\"{}\" magic=\"{}\" spawn=\"{}\"/>\
             <map name=\"{}\" author=\"\" width=\"{}\" height=\"{}\"/><motd>{}</motd></tsqp>",
            i.rate_exp,
            i.rate_skill,
            i.rate_loot,
            i.rate_magic,
            i.rate_spawn,
            escape(&i.map_name),
            i.map_width,
            i.map_height,
            escape(&i.motd),
        );
        out
    }
}

/// Text for XML. Control characters are not allowed there at all, except line ends and tabs.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' | '\r' | '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
#[path = "status_tests.rs"]
mod tests;
