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
fn the_two_sweeps_agree_on_the_id_arm_and_differ_on_the_hilbert_arm_as_the_document_says() {
    let point = rows("docs/bench/leaf-point-sweep.csv");
    let reconcile = rows("docs/bench/leaf-point-reconcile.csv");
    let value = |rows: &[Row], entry: &str, arm: &str, param: &str, metric: &str| {
        rows.iter()
            .find(|r| r.entry == entry && r.arm == arm && r.param == param && r.metric == metric)
            .and_then(|r| r.value)
            .unwrap_or_else(|| panic!("{entry} {arm} {param} {metric}"))
    };
    let id_here = value(&point, "architectural-1e5", "pack-id", "none-sub64-gap64-mid", "bytes_mean");
    let gate = repo_file("docs/bench/leaf-gate-sweep.csv");
    let gate_row = gate
        .lines()
        .find(|l| l.starts_with("architectural-1e5,id,64,64,"))
        .expect("the id arm of LEAF-GATE.md");
    let id_there: f64 = gate_row.split(',').nth(5).expect("mid_bytes").parse().expect("a number");
    assert!((id_here / id_there - 1.0).abs() < 0.001, "{id_here} against {id_there}");

    let real = repo_file("docs/bench/leaf-gate-real.csv");
    let real_line = real
        .lines()
        .find(|l| l.starts_with("spline-heavy-1e6,nas-x86_64,sb16,64,mid,"))
        .expect("the real reader row");
    let real_bytes: f64 = real_line.split(',').nth(6).expect("bytes").parse().expect("a number");
    assert_eq!(
        real_bytes,
        value(&point, "spline-heavy-1e6", "pack-id", "none-sub16-gap64-mid", "bytes_mean")
    );

    let payload =
        |entry: &str, arm: &str, sub: &str| value(&reconcile, entry, arm, sub, "payload_bytes_total");
    let other = |entry: &str, arm: &str, sub: &str| value(&reconcile, entry, arm, sub, "other_bytes_total");
    assert_eq!(payload("architectural-1e5", "pack-id", "none-sub64"), 307_439_608.0);
    assert_eq!(payload("architectural-1e5", "pack-hilbert", "none-sub64"), 279_558_736.0);
    assert_eq!(other("spline-heavy-1e6", "pack-id", "none-sub16"), 4_818_356_968.0);
    assert_eq!(other("spline-heavy-1e6", "pack-hilbert", "none-sub16"), 4_266_195_560.0);
    let floor_there = 7_632_589.0;
    let total_here = value(&point, "spline-heavy-1e6", "pack-hilbert", "none-sub16-gap64-mid", "bytes_mean");
    assert!(total_here < floor_there, "{total_here}");
}
