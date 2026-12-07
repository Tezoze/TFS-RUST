//! CI replay: run every scenario on the Rust side, diff it against the committed decompile
//! trace in `golden/`, and require the report to equal `expected/<name>.txt`.
//!
//! A change in either direction fails the test: a parity fix shrinks a divergence, a
//! regression adds one. Review the new report and commit it with
//! `PARITY_BLESS=1 cargo test -p tfs-rust-parity --test golden`.

use std::path::Path;

use tfs_rust_parity::{check, crate_dir, runner, scenario::Scenario};

fn golden_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.join("golden"))
        .expect("golden/")
        .filter_map(|e| {
            let path = e.ok()?.path();
            (path.extension()? == "jsonl")
                .then(|| path.file_stem().unwrap().to_string_lossy().into_owned())
        })
        .collect();
    names.sort();
    names
}

#[test]
fn rust_traces_match_expected_divergence_reports() {
    let dir = crate_dir();
    let content = runner::Content::load(&runner::default_data_dir()).expect("load data/");
    let bless = std::env::var_os("PARITY_BLESS").is_some();
    let names = golden_names(&dir);
    assert!(!names.is_empty(), "no golden traces");

    let mut failures = Vec::new();
    for name in names {
        let (_, report) = check(
            &content,
            &dir.join("scenarios").join(format!("{name}.scenario")),
            &dir.join("golden").join(format!("{name}.jsonl")),
        )
        .unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let got = report.render();
        let expected_path = dir.join("expected").join(format!("{name}.txt"));
        if bless {
            std::fs::write(&expected_path, &got).expect("write expected");
            continue;
        }
        let want = std::fs::read_to_string(&expected_path).unwrap_or_default();
        if got != want {
            failures.push(format!("--- expected {name}\n{want}+++ got\n{got}"));
        }
    }
    assert!(
        failures.is_empty(),
        "parity reports changed (PARITY_BLESS=1 to accept):\n{}",
        failures.join("\n")
    );
}

#[test]
fn every_scenario_has_a_golden_trace() {
    let dir = crate_dir();
    let golden = golden_names(&dir);
    for entry in std::fs::read_dir(dir.join("scenarios")).expect("scenarios/") {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&path).unwrap();
        Scenario::parse(&text).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert!(golden.contains(&name), "{name} has no golden/{name}.jsonl");
    }
}

#[test]
fn rust_runs_are_deterministic() {
    let dir = crate_dir();
    let content = runner::Content::load(&runner::default_data_dir()).expect("load data/");
    let text =
        std::fs::read_to_string(dir.join("scenarios/attack_while_walking.scenario")).unwrap();
    let scenario = Scenario::parse(&text).unwrap();
    let a = runner::run(&content, &scenario).unwrap();
    let b = runner::run(&content, &scenario).unwrap();
    assert_eq!(a, b);
}
