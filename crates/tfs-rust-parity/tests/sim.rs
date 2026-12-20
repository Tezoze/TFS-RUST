//! Simulations: every `sim/**/*.scenario` runs on its `version` and must meet all of its
//! `expect` lines. These scenarios have no golden trace (8.0 and 8.60 have no oracle).

use std::path::{Path, PathBuf};

use tfs_rust_parity::{crate_dir, runner, scenario::Scenario};

fn sim_scenarios(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            sim_scenarios(&path, out);
        } else if path.extension().is_some_and(|e| e == "scenario") {
            out.push(path);
        }
    }
}

#[test]
fn every_simulation_meets_its_expectations() {
    let mut paths = Vec::new();
    sim_scenarios(&crate_dir().join("sim"), &mut paths);
    paths.sort();
    assert!(!paths.is_empty(), "no sim/**/*.scenario");
    let content = runner::Content::load(&runner::default_data_dir()).expect("load data/");
    let mut failures = Vec::new();
    for path in &paths {
        let name = path.display();
        let text = std::fs::read_to_string(path).expect("read scenario");
        let scenario = match Scenario::parse(&text) {
            Ok(s) => s,
            Err(e) => {
                failures.push(format!("{name}: {e:#}"));
                continue;
            }
        };
        if scenario.expects.is_empty() {
            failures.push(format!("{name}: a simulation needs at least one `expect`"));
            continue;
        }
        match runner::run_sim(&content, &scenario) {
            Ok((_, report)) if report.passed() => {}
            Ok((_, report)) => failures.push(format!("{name}:\n{}", report.render())),
            Err(e) => failures.push(format!("{name}: {e:#}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A false expectation fails the run with the line and what was seen.
#[test]
fn a_false_expectation_is_reported() {
    let content = runner::Content::load(&runner::default_data_dir()).expect("load data/");
    let scenario = Scenario::parse(
        "name sim_false\nversion 860\nbeats 2\narena 3\nplayer p1 0 0\nhp p1 50 150\n\
         expect 1 p1 hp = 51\nexpect 1 p1 hp = 50\nexpect 2 not p1 pos 0 0\n",
    )
    .expect("parse");
    let (_, report) = runner::run_sim(&content, &scenario).expect("run");
    assert!(!report.passed());
    let failed: Vec<usize> = report.failures().map(|o| o.line).collect();
    assert_eq!(failed, vec![7, 9], "{}", report.render());
    assert!(report.render().contains("Hp = 50"), "{}", report.render());
}
