#![allow(missing_docs)]

use pvec_bench::harness::strip_pins;
use pvec_bench::layout_bench::{BLOCK_MAX_OFF_BEST, INDEX_MAX_BYTES_FACTOR, Row, parse_rows};
use std::fs;
use std::path::PathBuf;

const ENTRIES: [&str; 7] = [
    "architectural-1e5",
    "mep-1e5",
    "industrial-1e5",
    "huge-coordinate-1e5",
    "spline-heavy-1e5",
    "architectural-1e6",
    "spline-heavy-1e6",
];

fn repo_file(path: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn rows(path: &str) -> Vec<Row> {
    parse_rows(&strip_pins(&repo_file(path))).expect("rows")
}

#[test]
fn the_thresholds_did_not_move() {
    assert_eq!(INDEX_MAX_BYTES_FACTOR, 1.25);
    assert_eq!(BLOCK_MAX_OFF_BEST, 0.10);
    assert!(
        repo_file("crates/pvec-bench/src/layout_bench.rs").contains("INDEX_MAX_BYTES_FACTOR: f64 = 1.25")
    );
}

#[test]
fn the_sweep_carries_every_point_losers_included() {
    let sweep = rows("docs/bench/leaf-point-sweep.csv");
    for entry in ENTRIES {
        for order in ["id", "hilbert", "str"] {
            for sub in [16, 32, 64, 128] {
                for gap in [64, 128, 256] {
                    let param = format!("none-sub{sub}-gap{gap}-mid");
                    let n = sweep
                        .iter()
                        .filter(|r| r.entry == entry && r.arm == format!("pack-{order}") && r.param == param)
                        .count();
                    assert_eq!(n, 2, "{entry} {order} {param}: ranges_mean and bytes_mean");
                }
            }
        }
    }
}

#[test]
fn no_point_passes_both_halves_of_the_gate_on_all_seven_entries() {
    let sweep = rows("docs/bench/leaf-point-sweep.csv");
    let judged = rows("docs/bench/leaf-rejudge.csv");
    let best = |entry: &str, metric: &str| {
        judged
            .iter()
            .filter(|r| {
                r.table == "index"
                    && r.entry == entry
                    && r.arm != "shipped"
                    && r.param == "mid"
                    && r.metric == metric
            })
            .filter_map(|r| r.value)
            .fold(f64::INFINITY, f64::min)
    };
    let value = |entry: &str, arm: &str, param: &str, metric: &str| {
        sweep
            .iter()
            .find(|r| r.entry == entry && r.arm == arm && r.param == param && r.metric == metric)
            .and_then(|r| r.value)
            .unwrap_or_else(|| panic!("{entry} {arm} {param} {metric}"))
    };
    let mut points = 0;
    for order in ["id", "hilbert", "str"] {
        for sub in [16, 32, 64, 128] {
            for gap in [64, 128, 256] {
                let param = format!("none-sub{sub}-gap{gap}-mid");
                let arm = format!("pack-{order}");
                let passes = ENTRIES.iter().all(|e| {
                    value(e, &arm, &param, "ranges_mean") <= best(e, "ranges_mean")
                        && value(e, &arm, &param, "bytes_mean")
                            <= INDEX_MAX_BYTES_FACTOR * best(e, "bytes_mean")
                });
                points += 1;
                assert!(!passes, "{arm} {param} passes on all seven entries: the verdict has to change");
            }
        }
    }
    assert_eq!(points, 36);
}

#[test]
fn the_reconciliation_splits_the_gap_between_the_model_and_the_reader() {
    let rec = rows("docs/bench/leaf-point-reconcile.csv");
    for entry in ["architectural-1e5", "architectural-1e6"] {
        for metric in ["payload_bytes_total", "other_bytes_total"] {
            assert!(
                rec.iter().any(|r| r.entry == entry
                    && r.param == "deflate6-sub64"
                    && r.arm == "pack-id"
                    && r.metric == metric),
                "{entry} {metric}"
            );
        }
    }
    let doc = repo_file("docs/bench/LEAF-POINT.md");
    for needle in ["99,851,628", "356,510,472", "codec", "gap"] {
        assert!(doc.contains(needle), "{needle}");
    }
}

#[test]
fn the_addendum_and_the_freeze_record_say_the_same_thing() {
    let adr = repo_file("docs/adr/0024-leaf-subblocks.md");
    let (_, addendum) = adr.split_once("## Addendum (issue 488)").expect("the addendum");
    assert!(addendum.contains("withdrawn"));
    assert!(addendum.contains("write-disabled"));
    assert!(addendum.contains("docs/bench/LEAF-POINT.md"));
    let freeze = repo_file("docs/FREEZE-v1.md");
    let line = freeze.lines().find(|l| l.starts_with("| leaf sub-blocks")).expect("the row");
    assert!(line.contains("withdrawn"));
    assert!(line.contains("ADR 0024 addendum"));
}
