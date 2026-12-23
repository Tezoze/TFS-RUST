//! `tfs-rust --check-data`: print what is wrong with the config and the content. Exit code 0: nothing wrong. 1: warnings or errors. 2: a start would fail.

use std::io::IsTerminal;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::Context as _;
use tracing::Level;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::prelude::*;

static ERRORS: AtomicU32 = AtomicU32::new(0);
static WARNINGS: AtomicU32 = AtomicU32::new(0);

struct CountProblems;

impl<S: tracing::Subscriber> Layer<S> for CountProblems {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        let counter = match *event.metadata().level() {
            Level::ERROR => &ERRORS,
            Level::WARN => &WARNINGS,
            _ => return,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn run() -> anyhow::Result<ExitCode> {
    // The report goes to stdout and the problems to stderr. RUST_LOG=info shows every file step.
    // It never changes what is counted.
    let filter = std::env::var("RUST_LOG")
        .ok()
        .filter(|f| !f.trim().is_empty())
        .and_then(|f| tracing_subscriber::EnvFilter::try_new(f).ok())
        .unwrap_or_else(|| tracing_subscriber::EnvFilter::new("warn"));
    let lines = tracing_subscriber::fmt::layer()
        .without_time()
        .with_target(false)
        .with_ansi(std::io::stderr().is_terminal())
        .with_writer(std::io::stderr)
        .with_filter(filter);
    tracing_subscriber::registry()
        .with(CountProblems.with_filter(LevelFilter::WARN))
        .with(lines)
        .init();
    let rt = tokio::runtime::Runtime::new().context("runtime")?;
    let result = rt.block_on(tfs_rust_core::check_data());
    let errors = ERRORS.load(Ordering::Relaxed);
    let warnings = WARNINGS.load(Ordering::Relaxed);
    match result {
        Ok(report) => {
            print!("{report}");
            println!("{errors} errors, {warnings} warnings");
            Ok(ExitCode::from(u8::from(errors + warnings > 0)))
        }
        Err(e) => {
            eprintln!("The server would not start: {e:#}");
            // What stops the start is an error too, and is not logged.
            println!("{} errors, {warnings} warnings", errors + 1);
            Ok(ExitCode::from(2))
        }
    }
}
