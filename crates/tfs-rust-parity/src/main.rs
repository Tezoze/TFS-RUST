//! `parity` CLI.
//!
//! ```text
//! parity run   <scenario> [out.jsonl]          # Rust trace (stdout without out)
//! parity diff  <decompile.jsonl> <rust.jsonl>  # first divergence per stream
//! parity check [name...]                       # scenarios/ vs golden/, writes expected/
//! ```
//! `TFS_DATA_DIR` overrides the `data/` directory (default: this checkout's).
//! `RUST_LOG` (e.g. `chase=trace`) prints the core's tracing to stderr.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use tfs_rust_parity::{crate_dir, diff, runner, scenario::Scenario, trace};

fn data_dir() -> PathBuf {
    std::env::var_os("TFS_DATA_DIR").map_or_else(runner::default_data_dir, PathBuf::from)
}

fn main() -> ExitCode {
    if std::env::var_os("RUST_LOG").is_some() {
        tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .with_writer(std::io::stderr)
            .without_time()
            .init();
    }
    match real_main() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("parity: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn real_main() -> Result<ExitCode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("run") if args.len() >= 2 => {
            let text = std::fs::read_to_string(&args[1]).with_context(|| args[1].clone())?;
            let scenario = Scenario::parse(&text)?;
            let content = runner::Content::load(&data_dir())?;
            let out = runner::run(&content, &scenario)?;
            match args.get(2) {
                Some(path) => std::fs::write(path, out)?,
                None => print!("{out}"),
            }
            Ok(ExitCode::SUCCESS)
        }
        Some("diff") if args.len() == 3 => {
            let a = trace::parse(&std::fs::read_to_string(&args[1])?)?;
            let b = trace::parse(&std::fs::read_to_string(&args[2])?)?;
            let report = diff::diff(&args[1], &a, &b);
            print!("{}", report.render());
            Ok(if report.all_match() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        Some("check") => {
            let content = runner::Content::load(&data_dir())?;
            let dir = crate_dir();
            let mut names: Vec<String> = args[1..].to_vec();
            if names.is_empty() {
                for entry in std::fs::read_dir(dir.join("golden"))? {
                    let path = entry?.path();
                    if path.extension().is_some_and(|e| e == "jsonl") {
                        names.push(path.file_stem().unwrap().to_string_lossy().into_owned());
                    }
                }
                names.sort();
            }
            for name in names {
                let (_, report) = tfs_rust_parity::check(
                    &content,
                    &dir.join("scenarios").join(format!("{name}.scenario")),
                    &dir.join("golden").join(format!("{name}.jsonl")),
                )?;
                let text = report.render();
                print!("{text}");
                std::fs::write(dir.join("expected").join(format!("{name}.txt")), text)?;
            }
            Ok(ExitCode::SUCCESS)
        }
        _ => {
            bail!("usage: parity run <scenario> [out] | diff <decompile> <rust> | check [name...]")
        }
    }
}
