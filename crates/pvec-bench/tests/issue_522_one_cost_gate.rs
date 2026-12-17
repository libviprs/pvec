#![allow(missing_docs)]

use pvec_bench::harness::strip_pins;
use pvec_bench::layout_bench::{INDEX_ENTRIES, Row, Status, parse_rows, verdicts};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

const LINKS: [(&str, f64, f64); 3] =
    [("5mbit-100ms", 5.0, 0.100), ("25mbit-50ms", 25.0, 0.050), ("100mbit-20ms", 100.0, 0.020)];
const FACTOR: f64 = 1.25;
const RANGES_MODEL_ERROR: f64 = 0.039;
const BYTES_MODEL_ERROR: f64 = 0.023;
const GATE: &str = "index-vs-best-alternative";

type Csv = Vec<BTreeMap<String, String>>;

fn repo_file(path: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn table(path: &str) -> Csv {
    let text = repo_file(path);
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().expect("a header").split(',').collect();
    lines
        .map(|l| {
            let cells: Vec<&str> = l.split(',').collect();
            assert_eq!(cells.len(), header.len(), "{l}");
            header.iter().zip(cells).map(|(h, c)| (h.to_string(), c.to_string())).collect()
        })
        .collect()
}

fn num(row: &BTreeMap<String, String>, key: &str) -> f64 {
    row[key].parse().unwrap_or_else(|_| panic!("{key} of {row:?}"))
}

fn cost(ranges: f64, bytes: f64, mbit: f64, rtt_s: f64) -> f64 {
    ranges * rtt_s + bytes * 8.0 / (mbit * 1_000_000.0)
}

fn row(entry: &str, arm: &str, metric: &str, value: f64) -> Row {
    Row {
        table: "index".into(),
        entry: entry.into(),
        platform: "counted".into(),
        arm: arm.into(),
        param: "mid".into(),
        metric: metric.into(),
        value: Some(value),
        note: String::new(),
    }
}

struct Point {
    candidate: String,
    sub_kib: String,
    gap_kib: String,
    rows: Vec<Row>,
    worst_ratio: f64,
    worst_ratio_with_model_error: f64,
}

fn points() -> Vec<Point> {
    let sweep = table("spikes/whole-chunk/results/last-spike-sweep.csv");
    let alts = table("docs/bench/leaf-gate-alts.csv");
    let classes = table("spikes/whole-chunk/results/whole-chunk-classes.csv");
    let accounting = table("docs/bench/index-accounting.csv");
    let mut keys: Vec<(String, String, String)> = Vec::new();
    for r in &sweep {
        let key = (r["candidate"].clone(), r["sub_kib"].clone(), r["gap_kib"].clone());
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys.into_iter()
        .map(|(candidate, sub_kib, gap_kib)| {
            let mut rows = Vec::new();
            let (mut worst, mut worst_with_error) = (0.0f64, 0.0f64);
            for entry in INDEX_ENTRIES {
                let s = sweep
                    .iter()
                    .find(|r| {
                        r["entry"] == entry
                            && r["candidate"] == candidate
                            && r["sub_kib"] == sub_kib
                            && r["gap_kib"] == gap_kib
                    })
                    .expect("the sweep row");
                let (ranges, bytes) = (num(s, "mid_ranges"), num(s, "mid_bytes"));
                rows.push(row(entry, "shipped", "ranges_mean", ranges));
                rows.push(row(entry, "shipped", "bytes_mean", bytes));
                let merged_other = num(
                    classes
                        .iter()
                        .find(|c| c["entry"] == entry && c["gap_kib"] == gap_kib)
                        .expect("the class row"),
                    "ranges_other_only",
                );
                let fixed_bytes =
                    num(accounting.iter().find(|a| a["entry"] == entry).expect("accounting"), "fixed_bytes");
                let arms: Vec<(f64, f64)> = alts
                    .iter()
                    .filter(|a| a["entry"] == entry && a["kind"] == "index" && a["gap_kib"] == gap_kib)
                    .map(|a| (num(a, "mid_ranges") + merged_other, num(a, "mid_bytes") + fixed_bytes))
                    .collect();
                assert!(!arms.is_empty(), "{entry} {gap_kib}");
                for (i, a) in alts
                    .iter()
                    .filter(|a| a["entry"] == entry && a["kind"] == "index" && a["gap_kib"] == gap_kib)
                    .enumerate()
                {
                    rows.push(row(entry, &a["arm"], "ranges_mean", arms[i].0));
                    rows.push(row(entry, &a["arm"], "bytes_mean", arms[i].1));
                }
                for (_, mbit, rtt) in LINKS {
                    let cheapest =
                        arms.iter().map(|a| cost(a.0, a.1, mbit, rtt)).fold(f64::INFINITY, f64::min);
                    worst = worst.max(cost(ranges, bytes, mbit, rtt) / cheapest);
                    worst_with_error = worst_with_error.max(
                        cost(
                            ranges * (1.0 + RANGES_MODEL_ERROR),
                            bytes * (1.0 + BYTES_MODEL_ERROR),
                            mbit,
                            rtt,
                        ) / cheapest,
                    );
                }
            }
            Point {
                candidate,
                sub_kib,
                gap_kib,
                rows,
                worst_ratio: worst,
                worst_ratio_with_model_error: worst_with_error,
            }
        })
        .collect()
}

fn gate(rows: &[Row]) -> (Status, String) {
    let v = verdicts(rows)
        .into_iter()
        .find(|v| v.id == GATE && v.platform == "counted")
        .expect("the index verdict");
    (v.status, v.detail)
}

#[test]
fn the_constant_is_renamed_and_the_rules_file_did_not_move() {
    let src = repo_file("crates/pvec-bench/src/layout_bench.rs");
    assert!(src.contains("INDEX_MAX_COST_FACTOR: f64 = 1.25"));
    assert!(!src.contains("INDEX_MAX_BYTES_FACTOR"));
    let rules = repo_file("docs/bench/rules.toml");
    assert!(!rules.contains("INDEX_MAX") && !rules.contains("cost_factor"));
}

#[test]
fn the_sweep_has_48_points_each_judged_on_seven_entries() {
    let all = points();
    assert_eq!(all.len(), 48);
    for p in &all {
        assert_eq!(p.rows.iter().filter(|r| r.metric == "ranges_mean" && r.arm == "shipped").count(), 7);
    }
}

#[test]
fn the_gate_judges_one_cost_per_entry_and_link_for_every_point_of_the_last_sweep() {
    for p in points() {
        let (status, detail) = gate(&p.rows);
        let want = if p.worst_ratio <= FACTOR { Status::Pass } else { Status::Fail };
        assert_eq!(
            status, want,
            "{} {} KiB runs {} KiB gap: worst cost ratio {:.4}: {detail}",
            p.candidate, p.sub_kib, p.gap_kib, p.worst_ratio
        );
    }
}

#[test]
fn the_shipped_arm_is_red_under_the_one_cost_gate_and_the_detail_keeps_both_halves() {
    let all = points();
    let shipped = all.iter().find(|p| p.candidate == "shipped-model" && p.gap_kib == "64").expect("shipped");
    let (status, detail) = gate(&shipped.rows);
    assert_eq!(status, Status::Fail, "{detail}");
    assert!(shipped.worst_ratio > 3.5 && shipped.worst_ratio < 3.8, "{}", shipped.worst_ratio);
    for needle in ["architectural-1e6", "5mbit-100ms", "ranges", "bytes"] {
        assert!(detail.contains(needle), "{needle}: {detail}");
    }
}

#[test]
fn the_judged_outcome_is_that_no_point_is_inside_by_the_model_error() {
    let all = points();
    let inside = all.iter().filter(|p| p.worst_ratio <= FACTOR).count();
    let by_model_error = all.iter().filter(|p| p.worst_ratio_with_model_error <= FACTOR).count();
    assert_eq!((inside, by_model_error), (15, 0));
    let best = all
        .iter()
        .filter(|p| p.candidate != "shipped-model")
        .min_by(|a, b| a.worst_ratio_with_model_error.total_cmp(&b.worst_ratio_with_model_error))
        .expect("a best point");
    assert_eq!(
        (best.candidate.as_str(), best.sub_kib.as_str(), best.gap_kib.as_str()),
        ("tables-one-read+runs-across-leaves", "8", "64")
    );
    assert!(best.worst_ratio_with_model_error > FACTOR && best.worst_ratio_with_model_error < 1.26);
}

#[test]
fn the_committed_layout_csv_is_judged_on_one_cost_and_the_detail_names_the_entries_over_it() {
    let committed = parse_rows(&strip_pins(&repo_file("docs/bench/layout.csv"))).expect("rows");
    let v = verdicts(&committed)
        .into_iter()
        .find(|v| v.id == GATE && v.platform == "linux-aarch64")
        .expect("the verdict on arm64");
    assert_eq!(v.status, Status::Fail);
    for entry in INDEX_ENTRIES {
        let value = |arm: &str, metric: &str| {
            committed
                .iter()
                .find(|r| {
                    r.platform == "linux-aarch64"
                        && r.table == "index"
                        && r.entry == entry
                        && r.arm == arm
                        && r.param == "mid"
                        && r.metric == metric
                })
                .and_then(|r| r.value)
        };
        let arms: Vec<&str> = [
            "quadtree",
            "rtree-512-64",
            "rtree-64-32",
            "rtree-1024",
            "rtree-256",
            "rtree-64",
            "rtree-16",
            "cells-ref12",
            "cells-ref28",
            "buckets-7",
            "buckets-8",
        ]
        .into_iter()
        .filter(|a| value(a, "ranges_mean").is_some())
        .collect();
        let (sr, sb) = (value("shipped", "ranges_mean").unwrap(), value("shipped", "bytes_mean").unwrap());
        let over = LINKS.iter().any(|(_, mbit, rtt)| {
            let cheapest = arms
                .iter()
                .map(|a| cost(value(a, "ranges_mean").unwrap(), value(a, "bytes_mean").unwrap(), *mbit, *rtt))
                .fold(f64::INFINITY, f64::min);
            cost(sr, sb, *mbit, *rtt) > FACTOR * cheapest
        });
        assert_eq!(v.detail.contains(entry), over, "{entry}: {}", v.detail);
    }
}

#[test]
fn the_adr_carries_a_second_addendum_for_issue_522_with_the_judged_outcome() {
    let adr = repo_file("docs/adr/0005-spatial-index.md");
    let (_, addendum) = adr
        .split_once("## Addendum, 17 December 2026 (issue 522): the index gate asks for one viewport cost")
        .expect("the second addendum of issue 522");
    let body = addendum.split("\n## ").next().unwrap();
    for phrase in [
        "5 Mbit/s at 100 ms, 25 at 50, 100 at 20",
        "1.25 times the lowest cost of any single alternative",
        "INDEX_MAX_COST_FACTOR",
        "merged",
        "The two halves stay in the detail line",
        "The reversal threshold does not apply",
        "one entry of seven",
        "0 of 48",
        "15 of 48",
        "tables-one-read",
        "the red is accepted for v1",
        "no further layout is tried",
        "NOT FROZEN",
        "ACCEPTED RED",
        "docs/bench/rules.toml",
        "On the raw rows of `docs/bench/layout.csv` the alternatives carry no non-hot reads",
        "prints the shipped layout red on 7 of 7 (4.61 times on architectural-1e6 at 5 Mbit/s, 5.57 at most)",
        "the numbers below are under the merged accounting of `docs/bench/index-accounting.csv`",
    ] {
        assert!(body.contains(phrase), "the addendum lacks `{phrase}`");
    }
    assert!(!body.contains("capability 32"));
}

#[test]
fn the_release_notes_and_the_freeze_row_say_the_same_judged_thing() {
    let release = repo_file("docs/RELEASE-0.2.0.md");
    for phrase in [
        "The last spike (#522) passed nothing under the gate's two halves",
        "ADR 0005 now judges one viewport cost on three links",
        "no further layout is tried and the red is accepted for v1 as well",
    ] {
        assert!(release.contains(phrase), "RELEASE-0.2.0.md lacks `{phrase}`");
    }
    assert!(!release.contains("it is owed before the v1 tag, not before this release"));
    let freeze = repo_file("docs/FREEZE-v1.md");
    let line = freeze.lines().find(|l| l.starts_with("| spatial index")).expect("the index row");
    assert!(line.ends_with("| ACCEPTED RED |"), "{line}");
    for phrase in [
        "addendum of issue 522",
        "the red is accepted for v1",
        "pvec#522",
        "under the merged accounting of docs/bench/index-accounting.csv",
        "on the raw rows of docs/bench/layout.csv it is red on 7 of 7 (4.61x on architectural-1e6 at 5 Mbit/s, 5.57x at most)",
    ] {
        assert!(line.contains(phrase), "{phrase}");
    }
    assert!(!line.contains("what is next is pvec#522"));
}
