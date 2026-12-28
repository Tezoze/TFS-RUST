//! `tfs-rust --backup` and `tfs-rust --restore <file>`.

use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;

use anyhow::Context;

/// Problems and progress go to stderr, the result to stdout.
fn runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .without_time()
        .with_target(false)
        .with_ansi(std::io::stderr().is_terminal())
        .with_writer(std::io::stderr)
        .with_env_filter(filter)
        .init();
    tokio::runtime::Runtime::new().context("runtime")
}

pub fn copy() -> anyhow::Result<ExitCode> {
    let file = runtime()?.block_on(tfs_rust_core::backup_now())?;
    println!("The database was copied to {}", file.display());
    Ok(ExitCode::SUCCESS)
}

pub fn restore(file: &str) -> anyhow::Result<ExitCode> {
    runtime()?.block_on(tfs_rust_core::restore_backup(Path::new(file)))?;
    println!("The database has everything from {file}. Start the server to use it.");
    Ok(ExitCode::SUCCESS)
}
