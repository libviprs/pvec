#![allow(missing_docs)]

use pvec_bench::harness::strip_pins;
use pvec_bench::layout_bench::{BLOCK_MAX_OFF_BEST, INDEX_ENTRIES, INDEX_MAX_BYTES_FACTOR, parse_rows};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

fn repo_file(path: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn table(path: &str) -> Vec<BTreeMap<String, String>> {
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

fn passes_by_point() -> BTreeMap<(String, u64, u64), (u32, u32, u32)> {
    let mut points: BTreeMap<(String, u64, u64), (u32, u32, u32)> = BTreeMap::new();
    for row in table("docs/bench/leaf-gate-sweep.csv") {
        if !INDEX_ENTRIES.contains(&row["entry"].as_str()) {
            continue;
        }
        let key = (row["order"].clone(), num(&row, "sub_kib") as u64, num(&row, "gap_kib") as u64);
        let (r, b) = (row["ranges_ok"] == "1", row["bytes_ok"] == "1");
        let p = points.entry(key).or_default();
        p.0 += u32::from(r);
        p.1 += u32::from(b);
        p.2 += u32::from(r && b);
    }
    points
}

#[test]
fn the_thresholds_are_the_ones_of_the_first_judging() {
    assert_eq!(INDEX_MAX_BYTES_FACTOR, 1.25);
    assert_eq!(BLOCK_MAX_OFF_BEST, 0.10);
}

#[test]
fn the_reconciled_model_reproduces_the_committed_measurement() {
    let committed = parse_rows(&strip_pins(&repo_file("docs/bench/leaf-rejudge.csv"))).expect("rows");
    let value = |table: &str, entry: &str, param: &str, metric: &str| {
        committed
            .iter()
            .find(|r| {
                r.table == table
                    && r.entry == entry
                    && r.arm == "shipped"
                    && r.param == param
                    && r.metric == metric
            })
            .and_then(|r| r.value)
            .unwrap_or_else(|| panic!("{table} {entry} {metric}"))
    };
    let mut checked = 0;
    for row in table("docs/bench/leaf-gate-reconcile.csv") {
        if row["variant"] != "id-typed-plus-other" || row["layout"] != "sb64" {
            continue;
        }
        let entry = row["entry"].as_str();
        assert_eq!(num(&row, "real_all_bytes"), value("block", entry, "", "bytes_total"), "{entry}");
        assert!(
            (num(&row, "real_mid_bytes") - value("index", entry, "mid", "bytes_mean")).abs() < 1.0,
            "{entry}"
        );
        assert_eq!(
            (num(&row, "real_mid_ranges") * 1000.0).round(),
            (value("index", entry, "mid", "ranges_mean") * 1000.0).round(),
            "{entry}"
        );
        for (model, real) in [
            ("all_bytes", "real_all_bytes"),
            ("mid_bytes", "real_mid_bytes"),
            ("mid_ranges", "real_mid_ranges"),
        ] {
            let off = (num(&row, model) / num(&row, real) - 1.0).abs();
            assert!(off < 0.05, "{entry} {model} is {off} off the measurement");
        }
        checked += 1;
    }
    assert_eq!(checked, 8);
}

#[test]
fn no_point_of_the_sweep_passes_both_halves_on_the_seven_entries() {
    let points = passes_by_point();
    assert_eq!(points.len(), 54);
    assert_eq!(points.values().map(|p| p.2).max(), Some(0));
    assert_eq!(points.values().map(|p| p.1).max(), Some(0));
}

#[test]
fn the_document_states_what_the_sweep_gives() {
    let doc = repo_file("docs/bench/LEAF-GATE.md");
    let points = passes_by_point();
    let best_ranges = points.values().map(|p| p.0).max().expect("points");
    assert!(doc.contains("No point passes both halves"));
    assert!(doc.contains(&format!("most ranges any point passes is {best_ranges} of 7 entries")));
    assert!(doc.contains("0 of 54 points pass the bytes half on any entry"));
}
