//! JSONL trace schema shared with the decompile oracle.
//!
//! Every line is one flat JSON object with `b` (beat, 0 = setup) and `k` (kind):
//!
//! | `k`    | level | fields                                                    |
//! |--------|-------|-----------------------------------------------------------|
//! | `meta` | -     | `side`, `scenario`, `seed`, `beat_ms` (ignored by diff)   |
//! | `ins`  | L0    | `t` heap key (ms since setup), `c` creature label         |
//! | `pop`  | L0    | `t`, `c`, `ran` (whether `Execute` did work)              |
//! | `rng`  | L0    | `v` raw glibc `rand()` value                              |
//! | `st`   | L1    | `c`, `x` `y` `z` (offset from arena centre), `d`, `hp`,   |
//! |        |       | `spd`, `tgt` (attack target label or null), `mp` (players);|
//! |        |       | or `gone`                                                 |
//! | `wire` | L2    | `c` player, `hex` bytes the server committed for it this  |
//! |        |       | beat, before framing; actor ids written as `<label>`      |
//! | `tile` | L1    | `x` `y` offset, `items` loose object types (`watch` tiles)|
//!
//! `st` lines are written at the end of setup and of each beat, only for creatures whose
//! state changed since their last line. Creatures the scenario does not name are labelled
//! `?<id>`, so any such label is a divergence on its own.

use anyhow::{Context, Result};
use serde_json::Value;

/// Which comparison stream a line belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stream {
    Heap,
    Rng,
    State,
    /// L2: plaintext server output per player per beat (scenarios with `wire`).
    Wire,
}

impl Stream {
    pub const ALL: [Stream; 4] = [Stream::Heap, Stream::Rng, Stream::State, Stream::Wire];

    pub fn name(self) -> &'static str {
        match self {
            Stream::Heap => "heap",
            Stream::Rng => "rng",
            Stream::State => "state",
            Stream::Wire => "wire",
        }
    }

    fn of(kind: &str) -> Option<Self> {
        match kind {
            "ins" | "pop" => Some(Stream::Heap),
            "rng" => Some(Stream::Rng),
            "st" | "tile" | "mi" => Some(Stream::State),
            "wire" => Some(Stream::Wire),
            _ => None,
        }
    }
}

/// One parsed trace line.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub beat: i64,
    pub stream: Stream,
    pub value: Value,
}

/// Parse a JSONL trace, dropping `meta` and unknown kinds.
pub fn parse(text: &str) -> Result<Vec<Line>> {
    let mut out = Vec::new();
    for (nr, raw) in text.lines().enumerate() {
        if raw.trim().is_empty() {
            continue;
        }
        let value: Value =
            serde_json::from_str(raw).with_context(|| format!("trace line {}", nr + 1))?;
        let kind = value.get("k").and_then(Value::as_str).unwrap_or("");
        let Some(stream) = Stream::of(kind) else {
            continue;
        };
        let beat = value.get("b").and_then(Value::as_i64).unwrap_or(-1);
        out.push(Line {
            beat,
            stream,
            value,
        });
    }
    Ok(out)
}
