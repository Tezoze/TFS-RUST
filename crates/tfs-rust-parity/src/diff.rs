//! First-divergence diff of two traces, one result per stream.
//!
//! Streams are compared independently so an early RNG drift does not hide a later
//! scheduler or state difference. The report is plain text and stable, so it can be
//! committed as the expected result of a scenario and checked in CI.

use std::fmt::Write as _;

use crate::trace::{Line, Stream};

#[derive(Debug, Clone, PartialEq)]
pub enum StreamResult {
    Match {
        lines: usize,
    },
    Diverged {
        index: usize,
        beat: i64,
        decompile: Option<String>,
        rust: Option<String>,
        decompile_lines: usize,
        rust_lines: usize,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub scenario: String,
    pub streams: Vec<(Stream, StreamResult)>,
}

impl Report {
    pub fn all_match(&self) -> bool {
        self.streams
            .iter()
            .all(|(_, r)| matches!(r, StreamResult::Match { .. }))
    }

    /// Earliest beat at which any stream diverges.
    pub fn first_divergent_beat(&self) -> Option<i64> {
        self.streams
            .iter()
            .filter_map(|(_, r)| match r {
                StreamResult::Diverged { beat, .. } => Some(*beat),
                StreamResult::Match { .. } => None,
            })
            .min()
    }

    pub fn render(&self) -> String {
        let mut out = format!("scenario {}\n", self.scenario);
        for (stream, result) in &self.streams {
            match result {
                StreamResult::Match { lines } => {
                    let _ = writeln!(out, "{}: match ({lines} lines)", stream.name());
                }
                StreamResult::Diverged {
                    index,
                    beat,
                    decompile,
                    rust,
                    decompile_lines,
                    rust_lines,
                } => {
                    let _ = writeln!(
                        out,
                        "{}: diverges at line {} (beat {beat}); decompile {decompile_lines} lines, rust {rust_lines} lines",
                        stream.name(),
                        index + 1,
                    );
                    let _ = writeln!(
                        out,
                        "  decompile: {}",
                        decompile.as_deref().unwrap_or("<end of trace>")
                    );
                    let _ = writeln!(
                        out,
                        "  rust:      {}",
                        rust.as_deref().unwrap_or("<end of trace>")
                    );
                }
            }
        }
        out
    }
}

/// Compare the decompile trace (reference) with the Rust trace.
pub fn diff(scenario: &str, decompile: &[Line], rust: &[Line]) -> Report {
    let streams = Stream::ALL
        .iter()
        // The wire stream is opt-in: leave it out when neither side traced it.
        .filter(|&&stream| {
            stream != Stream::Wire
                || decompile
                    .iter()
                    .chain(rust)
                    .any(|l| l.stream == Stream::Wire)
        })
        .map(|&stream| {
            let a: Vec<&Line> = decompile.iter().filter(|l| l.stream == stream).collect();
            let b: Vec<&Line> = rust.iter().filter(|l| l.stream == stream).collect();
            (stream, diff_stream(&a, &b))
        })
        .collect();
    Report {
        scenario: scenario.to_string(),
        streams,
    }
}

fn diff_stream(a: &[&Line], b: &[&Line]) -> StreamResult {
    let n = a.len().max(b.len());
    for i in 0..n {
        let (x, y) = (a.get(i), b.get(i));
        if x.map(|l| &l.value) != y.map(|l| &l.value) {
            let beat = x.or(y).map_or(-1, |l| l.beat);
            let (decompile, rust) = match (x, y) {
                (Some(x), Some(y)) if x.stream == Stream::Wire => wire_excerpts(&x.value, &y.value),
                _ => (
                    x.map(|l| l.value.to_string()),
                    y.map(|l| l.value.to_string()),
                ),
            };
            return StreamResult::Diverged {
                index: i,
                beat,
                decompile,
                rust,
                decompile_lines: a.len(),
                rust_lines: b.len(),
            };
        }
    }
    StreamResult::Match { lines: n }
}

/// Wire lines are long: show who and where they first differ, and a window of hex.
fn wire_excerpts(a: &serde_json::Value, b: &serde_json::Value) -> (Option<String>, Option<String>) {
    let field = |v: &serde_json::Value, k: &str| {
        v.get(k)
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let (ha, hb) = (field(a, "hex"), field(b, "hex"));
    let at = ha
        .bytes()
        .zip(hb.bytes())
        .position(|(p, q)| p != q)
        .unwrap_or_else(|| ha.len().min(hb.len()));
    let window = |h: &str| {
        let from = at.saturating_sub(24);
        let to = (at + 56).min(h.len());
        format!(
            "{} hex[{}] ({} chars): ...{}...",
            field(a, "c"),
            at,
            h.len(),
            h.get(from..to).unwrap_or("")
        )
    };
    (Some(window(&ha)), Some(window(&hb)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::parse;

    #[test]
    fn reports_first_divergence_per_stream() {
        let a = parse(
            "{\"b\":0,\"k\":\"meta\"}\n{\"b\":1,\"k\":\"ins\",\"t\":1,\"c\":\"p1\"}\n\
             {\"b\":1,\"k\":\"rng\",\"v\":5}\n{\"b\":2,\"k\":\"st\",\"c\":\"p1\",\"x\":1}\n",
        )
        .unwrap();
        let b = parse(
            "{\"b\":1,\"k\":\"ins\",\"t\":1,\"c\":\"p1\"}\n\
             {\"b\":1,\"k\":\"rng\",\"v\":6}\n{\"b\":2,\"k\":\"st\",\"c\":\"p1\",\"x\":1}\n\
             {\"b\":3,\"k\":\"pop\",\"t\":1,\"c\":\"p1\",\"ran\":true}\n",
        )
        .unwrap();
        let r = diff("t", &a, &b);
        assert!(!r.all_match());
        assert_eq!(r.first_divergent_beat(), Some(1));
        let text = r.render();
        assert!(text.contains("heap: diverges at line 2 (beat 3)"), "{text}");
        assert!(text.contains("rng: diverges at line 1 (beat 1)"), "{text}");
        assert!(text.contains("state: match (1 lines)"), "{text}");
    }
}
