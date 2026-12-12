//! Issue E1.5 (pvec#335): `docs/bench/rules.toml` holds the adoption rule every candidate of EPIC E is judged by, and
//! the A/A spread of every metric the rule can name. The file is read as lines: the tables are flat, so no TOML
//! crate is pulled in for it.
#![allow(missing_docs)]

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

fn bench_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/bench")
}

/// The `key = value` lines of table `[name]`, in order, with the value text as written.
fn table(text: &str, name: &str) -> Vec<(String, String)> {
    let mut in_table = false;
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') {
            in_table = line == format!("[{name}]");
        } else if in_table {
            if let Some((k, v)) = line.split_once('=') {
                out.push((k.trim().trim_matches('"').to_string(), v.trim().to_string()));
            }
        }
    }
    out
}

fn rules() -> String {
    let p = bench_dir().join("rules.toml");
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn the_adopt_table_has_the_four_numbers_and_the_hard_list() {
    let text = rules();
    let adopt = table(&text, "adopt");
    let get = |k: &str| {
        adopt
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| panic!("[adopt] has no {k}"))
    };
    for (k, want) in [("primary_gain", 0.15), ("max_regression", 0.05), ("resolve", 3.0)] {
        let v: f64 = get(k).parse().unwrap_or_else(|_| panic!("[adopt] {k} is not a number"));
        assert_eq!(v, want, "[adopt] {k}");
    }
    let hard = get("hard");
    for h in ["conformance", "hostile", "limits", "fidelity", "identity"] {
        assert!(hard.contains(&format!("\"{h}\"")), "[adopt] hard does not name {h}: {hard}");
    }
    assert_eq!(hard.matches('"').count(), 10, "[adopt] hard names something besides the five: {hard}");
}

#[test]
fn every_spread_metric_is_a_metric_of_some_report() {
    let text = rules();
    let mut ids = BTreeSet::new();
    for e in fs::read_dir(bench_dir()).expect("docs/bench") {
        let p = e.expect("entry").path();
        if p.extension().is_none_or(|x| x != "csv") {
            continue;
        }
        let csv = fs::read_to_string(&p).expect("a report CSV");
        let mut lines = csv.lines();
        let header: Vec<&str> = lines.next().unwrap_or("").split(',').collect();
        ids.extend(header.iter().map(|h| h.to_string()));
        if let Some(m) = header.iter().position(|h| *h == "metric") {
            ids.extend(lines.filter_map(|l| l.split(',').nth(m)).map(String::from));
        }
    }
    for (metric, value) in table(&text, "spread") {
        assert!(ids.contains(&metric), "[spread] names {metric}, which no report CSV has");
        let s: f64 = value.parse().unwrap_or_else(|_| panic!("[spread] {metric} is not a number"));
        assert!(s.is_finite() && s >= 0.0, "[spread] {metric} = {s}");
    }
}

#[test]
fn the_adopt_table_comes_first_so_a_regenerated_spread_table_cannot_replace_it() {
    let text = rules();
    let a = text.find("[adopt]").expect("an [adopt] table");
    if let Some(s) = text.find("[spread]") {
        assert!(a < s, "[adopt] must come before [spread]");
    }
    assert_eq!(text.matches("[adopt]").count(), 1);
    assert!(
        fs::read_to_string(bench_dir().join("../../tools/aa-rules.sh"))
            .expect("aa-rules.sh")
            .contains("[adopt]"),
        "tools/aa-rules.sh must keep the [adopt] table when it rewrites rules.toml"
    );
}
