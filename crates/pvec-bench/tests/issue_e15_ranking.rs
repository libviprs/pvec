#![allow(missing_docs)]

use std::fs;
use std::path::PathBuf;

fn gate() -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/bench/DECISION-GATE.md");
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn row<'a>(text: &'a str, id: &str) -> &'a str {
    text.lines()
        .find(|l| l.starts_with(&format!("| {id} ")))
        .unwrap_or_else(|| panic!("DECISION-GATE.md has no ranking row for {id}"))
}

#[test]
fn every_candidate_has_a_row_with_a_verdict_and_a_baseline_cell() {
    let text = gate();
    let verdicts = ["runs", "runs after", "measure first", "does not run"];
    let candidates = [
        "#336",
        "#337",
        "#338",
        "#339",
        "#340",
        "#341",
        "#342",
        "#343",
        "#344",
        "#345",
        "#346",
        "#347",
        "libviprs/libviprs#1831",
        "libviprs/libviprs#1832",
        "libviprs/libviprs#1834",
    ];
    for id in candidates {
        let cells: Vec<&str> = row(&text, id).split('|').map(str::trim).collect();
        assert!(
            cells.len() >= 7,
            "{id}: a row has the candidate, primary metric, baseline, spread, armed and verdict cells"
        );
        assert!(
            verdicts.contains(&cells[cells.len() - 2]),
            "{id}: the last cell is not a verdict: {}",
            cells[cells.len() - 2]
        );
        assert!(!cells[3].is_empty(), "{id}: no baseline cell");
    }
}

#[test]
fn a_metric_the_a_a_spread_cannot_resolve_says_its_line_is_not_armed() {
    let text = gate();
    for id in ["#336", "#339", "#341"] {
        assert!(
            row(&text, id).contains("not armed"),
            "{id}: a timing read from the disturbed A/A must say not armed"
        );
    }
    for id in ["#338", "libviprs/libviprs#1832"] {
        assert!(row(&text, id).contains("armed (exact count)"), "{id}: an exact count is armed");
    }
}

#[test]
fn the_ranking_names_the_rule_the_pin_and_the_disturbance() {
    let text = gate();
    for want in ["rules.toml", "c7650a9", "disturbed", "BASELINE.md", "never traded"] {
        assert!(text.contains(want), "DECISION-GATE.md does not mention {want}");
    }
}
