#![allow(missing_docs)]

use pvec_bench::harness::PIN_COLUMNS;
use std::fs;
use std::path::{Path, PathBuf};

fn e14() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/bench/e14")
}

fn text(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn every_committed_row_has_the_pin_columns_filled_in_at_the_pinned_commit() {
    let pin = "c7650a9461fdc03692659366e7140449bea94897";
    let p = |s: &str| e14().join(s);
    let mut v = Vec::new();
    for run in ["aa/linux-aarch64", "aa/linux-aarch64/run2", "baseline/linux-aarch64"] {
        for r in ["layout", "geometry"] {
            v.push(p(&format!("{run}/{r}.rows.csv")));
        }
    }
    for run in ["aa/linux-aarch64", "aa/linux-aarch64/run2"] {
        v.push(p(&format!("{run}/progressive.rows.csv")));
    }
    for run in ["aa/step/linux-aarch64", "aa/step/linux-aarch64/run2", "baseline/step/linux-aarch64"] {
        v.push(p(&format!("{run}/rows.csv")));
    }
    for p in v {
        let t = text(&p);
        let mut lines = t.lines();
        let header: Vec<&str> = lines.next().expect("a header").split(',').collect();
        let at: Vec<usize> = PIN_COLUMNS
            .iter()
            .map(|c| {
                header.iter().position(|h| h == c).unwrap_or_else(|| panic!("{} has no {c}", p.display()))
            })
            .collect();
        let commit = at[0];
        let mut rows = 0;
        for (n, line) in lines.enumerate() {
            let f: Vec<&str> = line.split(',').collect();
            assert!(f.len() >= header.len(), "{} line {}", p.display(), n + 2);
            for (c, i) in PIN_COLUMNS.iter().zip(&at) {
                assert!(!f[*i].is_empty(), "{} line {} has an empty {c}", p.display(), n + 2);
            }
            assert_eq!(f[commit], pin, "{} line {}", p.display(), n + 2);
            rows += 1;
        }
        assert!(rows > 0, "{} has no rows", p.display());
    }
}

#[test]
fn the_baseline_has_the_row_counts_of_its_a_a_twin() {
    let n = |s: &str| text(&e14().join(s)).lines().count();
    for r in ["layout", "geometry"] {
        assert_eq!(
            n(&format!("baseline/linux-aarch64/{r}.rows.csv")),
            n(&format!("aa/linux-aarch64/{r}.rows.csv")),
            "{r}"
        );
    }
    assert_eq!(n("baseline/step/linux-aarch64/rows.csv"), n("aa/step/linux-aarch64/rows.csv"));
}

#[test]
fn rules_toml_holds_the_adopt_table_and_the_a_a_spread_of_the_baseline_metrics() {
    let rules = text(&e14().join("../rules.toml"));
    assert!(rules.contains("[adopt]"), "no [adopt] table");
    let spread = rules.split("[spread]").nth(1).expect("a [spread] table");
    assert!(spread.lines().filter(|l| l.contains(" = ")).count() >= 90, "fewer than 90 spread metrics");
}

#[test]
fn the_report_names_the_pin_the_open_rows_and_the_disturbance() {
    let t = text(&e14().join("../BASELINE.md"));
    for want in ["c7650a9", "progressive", "disturbed", "pvec_wasm_bytes", "#433"] {
        assert!(t.contains(want), "BASELINE.md does not mention {want}");
    }
}

#[test]
fn the_report_no_longer_says_the_progressive_baseline_was_not_run_or_that_the_wasm_size_is_zero() {
    let t = text(&e14().join("../BASELINE.md"));
    assert!(!t.contains("Baseline progressive was not run"), "the progressive baseline was run");
    assert!(!t.contains("| not run |"), "the baseline progressive cell names its file");
    assert!(!t.contains("is 0 in every step row"), "the wasm size is measured in the fixed step rows");
    assert!(
        t.contains("baseline/linux-aarch64/progressive.rows.csv"),
        "the baseline progressive file is named"
    );
}
