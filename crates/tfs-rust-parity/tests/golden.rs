//! CI replay: run every scenario on the Rust side, diff it against the committed decompile
//! trace in `golden/`, and require the report to equal `expected/<name>.txt`.
//!
//! A change in either direction fails the test: a parity fix shrinks a divergence, a
//! regression adds one. Review the new report and commit it with
//! `PARITY_BLESS=1 cargo test -p tfs-rust-parity --test golden`.

use std::path::Path;

use tfs_rust_parity::{check, client_model, crate_dir, runner, scenario::Scenario};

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

/// Scenarios whose Rust wire stream the client model cannot apply yet.
const CLIENT_MODEL_KNOWN: &[&str] = &[];

#[test]
fn rust_traces_match_expected_divergence_reports() {
    let dir = crate_dir();
    let content = runner::Content::load(&runner::default_data_dir()).expect("load data/");
    let bless = std::env::var_os("PARITY_BLESS").is_some();
    let names = golden_names(&dir);
    assert!(!names.is_empty(), "no golden traces");

    let kinds = content.object_kinds();
    let mut failures = Vec::new();
    let mut client_problems = Vec::new();
    for name in names {
        let scenario_path = dir.join("scenarios").join(format!("{name}.scenario"));
        let (rust, report) = check(
            &content,
            &scenario_path,
            &dir.join("golden").join(format!("{name}.jsonl")),
        )
        .unwrap_or_else(|e| panic!("{name}: {e:#}"));
        // What the Rust side sent must make sense to a 7.72 client, whether or not the
        // bytes equal the decompile's.
        let players = Scenario::parse(&std::fs::read_to_string(&scenario_path).unwrap())
            .unwrap()
            .player_labels();
        let problems = client_model::check_trace(&kinds, &players, &rust);
        if !problems.is_empty() && !CLIENT_MODEL_KNOWN.contains(&name.as_str()) {
            client_problems.push(format!("{name}:\n  {}", problems.join("\n  ")));
        }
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
        client_problems.is_empty(),
        "the 7.72 client model cannot apply what Rust sent:\n{}",
        client_problems.join("\n")
    );
    assert!(
        failures.is_empty(),
        "parity reports changed (PARITY_BLESS=1 to accept):\n{}",
        failures.join("\n")
    );
}

/// The model itself is checked against the original server: every committed decompile
/// trace must replay without a problem.
#[test]
fn client_model_accepts_every_decompile_trace() {
    let dir = crate_dir();
    let content = runner::Content::load(&runner::default_data_dir()).expect("load data/");
    let kinds = content.object_kinds();
    let mut problems = Vec::new();
    for name in golden_names(&dir) {
        let scenario =
            std::fs::read_to_string(dir.join("scenarios").join(format!("{name}.scenario")))
                .unwrap();
        let players = Scenario::parse(&scenario).unwrap().player_labels();
        let golden =
            std::fs::read_to_string(dir.join("golden").join(format!("{name}.jsonl"))).unwrap();
        for problem in client_model::check_trace(&kinds, &players, &golden) {
            problems.push(format!("{name}: {problem}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The bug the model was written for: a creature the client already draws is sent as a
/// new appearance, which leaves a second body behind.
#[test]
fn client_model_reports_a_creature_added_twice() {
    let dir = crate_dir();
    let content = runner::Content::load(&runner::default_data_dir()).expect("load data/");
    let kinds = content.object_kinds();
    let golden =
        std::fs::read_to_string(dir.join("golden/floor_hole_monster_below.jsonl")).unwrap();
    let login = golden
        .lines()
        .find(|line| line.contains(r#""k":"wire""#))
        .expect("a wire line");
    // The login line is `0a <id> 3200 00 64 <x y z>`: take the player's own position and
    // add the player there again as a creature the client is already told about (0x63).
    let at = login.find(">32000064").expect("login burst") + ">32000064".len();
    let pos = &login[at..at + 10];
    let again = format!(r#"{{"b":1,"k":"wire","c":"p1","hex":"6a{pos}6300<p1>02"}}"#);
    let players = vec!["p1".to_owned()];
    assert!(client_model::check_trace(&kinds, &players, login).is_empty());
    let problems = client_model::check_trace(&kinds, &players, &format!("{login}\n{again}"));
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("already"), "{problems:?}");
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
