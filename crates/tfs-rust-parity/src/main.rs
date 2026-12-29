//! `parity` CLI.
//!
//! ```text
//! parity run   <scenario> [out.jsonl]          # Rust trace (stdout without out)
//! parity diff  <decompile.jsonl> <rust.jsonl>  # first divergence per stream
//! parity check [name...]                       # scenarios/ vs golden/, writes expected/
//! parity client <trace.jsonl>...               # replay wire streams through the client model
//! parity sim   <scenario>... [--trace out.jsonl] # check `expect` lines (8.0 / 8.60 simulations)
//! parity versus <scenario>...                  # both sides live, prints the diffs
//! parity fuzz <out dir> [seconds] [first case] [jobs] # random scenarios, both sides live
//! ```
//! `fuzz-throws`, with the same arguments, runs cases of object moves only.
//! `versus` and `fuzz` need `ORACLE` (the oracle binary) and `RUNTIME` (the directory
//! holding its `.tibia`), as `tools/regen-golden.sh` does.
//! `TFS_DATA_DIR` overrides the `data/` directory (default: this checkout's).
//! `RUST_LOG` (e.g. `chase=trace`) prints the core's tracing to stderr.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use tfs_rust_parity::{crate_dir, diff, fuzz, runner, scenario::Scenario, trace};

fn data_dir() -> PathBuf {
    std::env::var_os("TFS_DATA_DIR").map_or_else(runner::default_data_dir, PathBuf::from)
}

fn env_path(name: &str) -> Result<PathBuf> {
    let value = std::env::var_os(name).with_context(|| format!("set {name}"))?;
    PathBuf::from(value)
        .canonicalize()
        .with_context(|| format!("{name} names no file"))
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

/// The player labels of the scenario a trace's `meta` line names.
fn trace_players(trace: &str) -> Result<Vec<String>> {
    let meta: serde_json::Value =
        serde_json::from_str(trace.lines().next().unwrap_or("")).context("meta line")?;
    let name = meta
        .get("scenario")
        .and_then(serde_json::Value::as_str)
        .context("the trace's first line names no scenario")?;
    let path = crate_dir()
        .join("scenarios")
        .join(format!("{name}.scenario"));
    let text = std::fs::read_to_string(&path).with_context(|| path.display().to_string())?;
    Ok(Scenario::parse(&text)?.player_labels())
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
        Some("client") if args.len() >= 2 => {
            let content = runner::Content::load(&data_dir())?;
            let kinds = content.object_kinds();
            let mut clean = true;
            for path in &args[1..] {
                let text = std::fs::read_to_string(path).with_context(|| path.clone())?;
                let players = trace_players(&text).with_context(|| path.clone())?;
                for problem in tfs_rust_parity::client_model::check_trace(&kinds, &players, &text) {
                    clean = false;
                    println!("{path}: {problem}");
                }
            }
            Ok(if clean {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        Some("versus") if args.len() >= 2 => {
            let content = runner::Content::load(&data_dir())?;
            let dir = std::env::temp_dir().join(format!("parity-versus-{}", std::process::id()));
            let mut oracle =
                fuzz::Oracle::start(&env_path("ORACLE")?, &env_path("RUNTIME")?, &dir)?;
            let mut clean = true;
            for path in &args[1..] {
                let text = std::fs::read_to_string(path).with_context(|| path.clone())?;
                let verdict = fuzz::versus(&content, &mut oracle, &text)?;
                clean &= matches!(verdict, fuzz::Verdict::Match);
                print!("{path}: {}", verdict.render());
            }
            drop(oracle);
            std::fs::remove_dir_all(&dir)?;
            Ok(if clean {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        Some(kind @ ("fuzz" | "fuzz-throws")) if args.len() >= 2 => {
            let number = |i: usize, default: u64| -> Result<u64> {
                args.get(i)
                    .map_or(Ok(default), |v| v.parse().with_context(|| v.clone()))
            };
            let options = fuzz::Options {
                throws: kind == "fuzz-throws",
                game: env_path("ORACLE")?,
                runtime: env_path("RUNTIME")?,
                out: PathBuf::from(&args[1]),
                time: std::time::Duration::from_secs(number(2, 60)?),
                first: number(3, 1)?,
                jobs: usize::try_from(number(4, 8)?)?.max(1),
            };
            let content = runner::Content::load(&data_dir())?;
            fuzz::run(&content, &crate_dir(), &options)?;
            Ok(ExitCode::SUCCESS)
        }
        Some("sim") if args.len() >= 2 => {
            let content = runner::Content::load(&data_dir())?;
            let mut files = Vec::new();
            let mut trace_out = None;
            let mut rest = args[1..].iter();
            while let Some(a) = rest.next() {
                if a == "--trace" {
                    trace_out = Some(rest.next().context("--trace needs a file")?.clone());
                } else {
                    files.push(a.clone());
                }
            }
            let mut clean = true;
            for file in &files {
                let text = std::fs::read_to_string(file).with_context(|| file.clone())?;
                let scenario = Scenario::parse(&text).with_context(|| file.clone())?;
                let (trace, report) = runner::run_sim(&content, &scenario)?;
                print!("{}", report.render());
                clean &= report.passed();
                if let Some(out) = &trace_out {
                    std::fs::write(out, trace)?;
                }
            }
            Ok(if clean {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        _ => {
            bail!(
                "usage: parity run <scenario> [out] | diff <decompile> <rust> | check [name...] | client <trace>... | sim <scenario>... [--trace out]"
            )
        }
    }
}
