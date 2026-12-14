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
    for id in ["#339", "#341"] {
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

fn still_open(text: &str) -> &str {
    text.split("## Still open").nth(1).expect("a Still open section")
}

#[test]
fn the_still_open_list_no_longer_lists_the_progressive_baseline_or_the_layout_rerun() {
    let text = gate();
    let open = still_open(&text);
    assert!(!open.contains("progressive rows"), "the progressive baseline is committed: {open}");
    assert!(
        !open.contains("quiet rerun of the baseline layout"),
        "the quiet layout rerun is committed: {open}"
    );
}

#[test]
fn the_still_open_list_names_the_quiet_turn_the_walk_measurement_and_the_viewer_link() {
    let text = gate();
    let open = still_open(&text);
    for want in ["#492", "#398", "#494"] {
        assert!(open.contains(want), "the Still open section never names {want}: {open}");
    }
}

#[test]
fn the_candidates_that_ran_say_what_they_read_on_the_committed_rows() {
    let text = gate();
    for (id, needles) in [
        ("#336", vec!["option B", "1.42"]),
        ("#338", vec!["ran"]),
        ("#339", vec!["#398"]),
        ("#341", vec!["PROFILES.md"]),
        ("#342", vec!["1.114"]),
        ("#344", vec!["#488", "capability 31"]),
    ] {
        let line = row(&text, id);
        for want in &needles {
            assert!(line.contains(want), "{id}: the row never says {want}: {line}");
        }
    }
}
