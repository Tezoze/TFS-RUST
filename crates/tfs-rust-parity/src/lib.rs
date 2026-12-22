//! Differential parity lab: TFS Rust against the 7.72 decompile.
//!
//! A scenario (`scenarios/*.scenario`) runs on both sides: the decompile oracle
//! (`parity_oracle.cc`, kept with the decompile and never published) and [`runner`] on a
//! headless `GameWorld`. Both write the JSONL trace described in [`trace`], and [`diff`]
//! reports the first divergence per stream. Oracle traces are committed under `golden/`,
//! so CI replays the Rust side and compares without the decompile.

pub mod client_model;
pub mod diff;
pub mod fuzz;
pub mod runner;
pub mod scenario;
pub mod sim;
pub mod trace;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// `crates/tfs-rust-parity` in this checkout.
pub fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Run one scenario on the Rust side and diff it against its golden decompile trace.
pub fn check(
    content: &runner::Content,
    scenario_path: &Path,
    golden_path: &Path,
) -> Result<(String, diff::Report)> {
    let text = std::fs::read_to_string(scenario_path)
        .with_context(|| format!("read {}", scenario_path.display()))?;
    let scenario = scenario::Scenario::parse(&text)
        .with_context(|| format!("parse {}", scenario_path.display()))?;
    let rust = runner::run(content, &scenario)?;
    let golden = std::fs::read_to_string(golden_path)
        .with_context(|| format!("read {}", golden_path.display()))?;
    let report = diff::diff(
        &scenario.name,
        &trace::parse(&golden)?,
        &trace::parse(&rust)?,
    );
    Ok((rust, report))
}
