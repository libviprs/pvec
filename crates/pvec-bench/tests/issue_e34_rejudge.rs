#![allow(missing_docs)]

use pvec_bench::harness::{PIN_COLUMNS, strip_pins};
use pvec_bench::layout_bench::{
    BLOCK_MAX_OFF_BEST, INDEX_MAX_BYTES_FACTOR, Row, Status, parse_rows, verdicts,
};
use std::fs;
use std::path::PathBuf;

const PLATFORM: &str = "linux-aarch64";
const GATES: [&str; 2] = ["index-vs-best-alternative", "block-size-within-10pct"];
fn repo_file(path: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn committed() -> Vec<Row> {
    parse_rows(&strip_pins(&repo_file("docs/bench/leaf-rejudge.csv"))).expect("rows")
}

#[test]
fn the_thresholds_are_the_ones_of_the_first_judging() {
    assert_eq!(INDEX_MAX_BYTES_FACTOR, 1.25);
    assert_eq!(BLOCK_MAX_OFF_BEST, 0.10);
}

#[test]
fn the_driver_writes_the_option_files_and_takes_its_turn_through_the_queue() {
    let driver = repo_file("tools/leaf-subblock-rejudge.sh");
    assert!(driver.contains("tools/bench-host.sh"));
    assert!(driver.contains("PVEC_BENCH_LEAF_SUBBLOCK_BYTES=$TARGET"));
    assert!(driver.contains("bench \"$sweep\""));
    assert!(driver.contains("--bench rejudge -- shipped"));
}

#[test]
fn the_document_runs_the_driver_bare_because_the_driver_queues_itself() {
    let doc = repo_file("docs/bench/LEAF-REJUDGE.md");
    assert!(!doc.contains("bench-queue.sh run"), "the driver queues in bench-host.sh, wrapping it deadlocks");
    assert!(doc.contains("\ntools/leaf-subblock-rejudge.sh pvec-e344-rejudge docs/bench/out-rejudge\n"));
}

#[test]
fn the_csv_has_the_pins_and_every_entry_read_from_a_file_with_sub_blocks() {
    let text = repo_file("docs/bench/leaf-rejudge.csv");
    let header: Vec<&str> = text.lines().next().expect("a header").split(',').collect();
    for c in PIN_COLUMNS {
        assert!(header.contains(&c), "no {c} column");
    }
    for line in text.lines().skip(1) {
        assert_eq!(line.split(',').count(), header.len(), "{line}");
        assert!(line.split(',').rev().take(PIN_COLUMNS.len()).all(|f| !f.is_empty()), "{line}");
    }
    let rows = committed();
    let entries = [
        "architectural-1e3",
        "architectural-1e5",
        "mep-1e5",
        "industrial-1e5",
        "huge-coordinate-1e5",
        "spline-heavy-1e5",
        "architectural-1e6",
        "spline-heavy-1e6",
    ];
    for e in entries {
        let of = |table: &str, param: &str, metric: &str| {
            rows.iter()
                .find(|r| {
                    r.platform == PLATFORM
                        && r.arm == "shipped"
                        && r.entry == e
                        && r.table == table
                        && r.param == param
                        && r.metric == metric
                })
                .and_then(|r| r.value)
        };
        assert!(of("block", "", "subblock_blocks").is_some_and(|n| n > 0.0), "{e}: no block of kind 18");
        assert!(of("index", "mid", "bytes_mean").is_some(), "{e}: no mid-zoom bytes");
        assert!(of("index", "all", "viewport_s_best_of_3").is_some_and(|s| s > 0.0), "{e}: no timing");
    }
}

#[test]
fn both_gates_are_judged_on_the_new_rows_and_not_left_unmeasured() {
    let judged = verdicts(&committed());
    for id in GATES {
        let v = judged
            .iter()
            .find(|v| v.id == id && v.platform == PLATFORM)
            .unwrap_or_else(|| panic!("no verdict for {id}"));
        assert_ne!(v.status, Status::NotMeasured, "{id}: {}", v.detail);
    }
}

#[test]
fn the_document_carries_both_verdicts_as_the_report_prints_them() {
    let doc = repo_file("docs/bench/LEAF-REJUDGE.md");
    assert!(!doc.contains("NOT RECORDED"), "the results are still the skeleton");
    for v in verdicts(&committed()).iter().filter(|v| GATES.contains(&v.id)) {
        let line = format!("- {} on {}: {} ({})", v.id, v.platform, v.status.label(), v.detail);
        assert!(doc.contains(&line), "the document lacks: {line}");
    }
}
