#![allow(missing_docs)]

use pvec_bench::layout_bench::{INDEX_ENTRIES, INDEX_MAX_BYTES_FACTOR};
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

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.000001 * a.abs().max(b.abs()).max(1.0)
}

#[test]
fn the_thresholds_did_not_move() {
    assert_eq!(INDEX_MAX_BYTES_FACTOR, 1.25);
    assert_eq!(INDEX_ENTRIES.len(), 7);
}

#[test]
fn the_csv_has_one_row_per_index_entry_with_both_accountings_side_by_side() {
    let rows = table("docs/bench/index-accounting.csv");
    let entries: Vec<&str> = rows.iter().map(|r| r["entry"].as_str()).collect();
    assert_eq!(entries, INDEX_ENTRIES);
    for column in [
        "shipped_ranges",
        "shipped_bytes",
        "fixed_ranges",
        "fixed_bytes",
        "old_best_alt_ranges",
        "old_best_alt_bytes",
        "new_best_alt_ranges",
        "new_best_alt_bytes",
        "old_ranges_ok",
        "old_bytes_ok",
        "new_ranges_ok",
        "new_bytes_ok",
    ] {
        assert!(rows[0].contains_key(column), "{column}");
    }
}

#[test]
fn the_new_columns_are_recomputed_from_the_committed_counts() {
    let fixed_classes = ["open", "spatialdirectory", "records", "arena"];
    let real = table("docs/bench/leaf-gate-real.csv");
    let alts = table("docs/bench/leaf-gate-alts.csv");
    let classes = table("docs/bench/leaf-gate-classes.csv");
    let csv = table("docs/bench/index-accounting.csv");
    for row in &csv {
        let entry = row["entry"].as_str();
        let mid_classes: Vec<_> = classes
            .iter()
            .filter(|c| c["entry"] == entry && c["layout"] == "plain" && c["scope"] == "mid")
            .collect();
        let viewports = mid_classes
            .iter()
            .find(|c| c["class"] == "spatialdirectory")
            .map(|c| num(c, "requests"))
            .expect("one directory read per viewport");
        let fixed = |key: &str| {
            mid_classes
                .iter()
                .filter(|c| fixed_classes.contains(&c["class"].as_str()))
                .map(|c| num(c, key))
                .sum::<f64>()
                / viewports
        };
        let (fr, fb) = (fixed("requests"), fixed("bytes"));
        assert!(close(num(row, "fixed_ranges"), fr), "{entry} fixed ranges");
        assert!(close(num(row, "fixed_bytes"), fb), "{entry} fixed bytes");

        let shipped = real
            .iter()
            .find(|r| {
                r["entry"] == entry && r["layout"] == "plain" && r["gap_kib"] == "64" && r["scope"] == "mid"
            })
            .expect("shipped row");
        assert!(close(num(row, "shipped_ranges"), num(shipped, "ranges")), "{entry}");
        assert!(close(num(row, "shipped_bytes"), num(shipped, "bytes")), "{entry}");

        let arms: Vec<_> = alts
            .iter()
            .filter(|a| a["entry"] == entry && a["kind"] == "index" && a["gap_kib"] == "64")
            .collect();
        let least =
            |key: &str, add: f64| arms.iter().map(|a| num(a, key) + add).fold(f64::INFINITY, f64::min);
        assert!(close(num(row, "old_best_alt_ranges"), least("mid_ranges", 0.0)), "{entry}");
        assert!(close(num(row, "old_best_alt_bytes"), least("mid_bytes", 0.0)), "{entry}");
        assert!(close(num(row, "new_best_alt_ranges"), least("mid_ranges", fr)), "{entry}");
        assert!(close(num(row, "new_best_alt_bytes"), least("mid_bytes", fb)), "{entry}");

        for (prefix, ranges, bytes) in [
            ("old", num(row, "old_best_alt_ranges"), num(row, "old_best_alt_bytes")),
            ("new", num(row, "new_best_alt_ranges"), num(row, "new_best_alt_bytes")),
        ] {
            let ranges_ok = num(row, "shipped_ranges") <= ranges;
            let bytes_ok = num(row, "shipped_bytes") <= INDEX_MAX_BYTES_FACTOR * bytes;
            assert_eq!(row[&format!("{prefix}_ranges_ok")] == "1", ranges_ok, "{entry} {prefix}");
            assert_eq!(row[&format!("{prefix}_bytes_ok")] == "1", bytes_ok, "{entry} {prefix}");
        }
    }
}

#[test]
fn the_merged_non_hot_charge_is_recomputed_from_the_class_table() {
    let alts = table("docs/bench/leaf-gate-alts.csv");
    let classes = table("spikes/whole-chunk/results/whole-chunk-classes.csv");
    for row in table("docs/bench/index-accounting.csv") {
        let entry = row["entry"].as_str();
        let merged = num(
            classes.iter().find(|c| c["entry"] == entry && c["gap_kib"] == "64").expect("class row"),
            "ranges_other_only",
        );
        assert!(close(num(&row, "merged_fixed_ranges"), merged), "{entry}");
        assert!(num(&row, "merged_fixed_ranges") <= num(&row, "fixed_ranges"), "{entry}");
        let least = alts
            .iter()
            .filter(|a| a["entry"] == entry && a["kind"] == "index" && a["gap_kib"] == "64")
            .map(|a| num(a, "mid_ranges") + merged)
            .fold(f64::INFINITY, f64::min);
        assert!(close(num(&row, "merged_best_alt_ranges"), least), "{entry}");
        assert_eq!(row["merged_ranges_ok"] == "1", num(&row, "shipped_ranges") <= least, "{entry}");
    }
}

#[test]
fn the_adr_carries_the_addendum_that_names_what_is_counted() {
    let adr = repo_file("docs/adr/0005-spatial-index.md");
    let (_, addendum) =
        adr.split_once("## Addendum, 15 December 2026 (issue 517)").expect("the addendum heading");
    for word in ["open", "directory", "records", "arenas", "payload", "both sides", "no threshold moved"] {
        assert!(addendum.contains(word), "{word}");
    }
    assert!(addendum.contains("docs/bench/index-accounting.csv"));
}
