#![allow(missing_docs)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use pvec_bench::harness::{LoadRun, aa_rules};

fn bench_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/bench")
}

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
    let mut stack = vec![bench_dir()];
    let mut files = Vec::new();
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap_or_else(|e| panic!("{}: {e}", d.display())) {
            let p = e.expect("entry").path();
            if p.is_dir() {
                stack.push(p);
            } else {
                files.push(p);
            }
        }
    }
    for p in files {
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
}

fn keep(old: &Path, new: &Path) -> String {
    let script = bench_dir().join("../../tools/rules-keep.sh");
    let out = Command::new("bash")
        .arg(&script)
        .arg(old)
        .arg(new)
        .output()
        .unwrap_or_else(|e| panic!("{}: {e}", script.display()));
    assert!(out.status.success(), "rules-keep.sh failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).expect("utf8")
}

#[test]
fn regenerating_the_rules_keeps_adopt_and_does_not_stack_the_marker() {
    let dir = std::env::temp_dir().join(format!("pvec-e15-keep-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("scratch dir");
    let (old, new) = (dir.join("rules.toml"), dir.join("generated.toml"));
    let marker = "# written by `harness aa-rules` from two runs of one commit";
    fs::write(&new, format!("{marker}\n[spread]\n\"m\" = 0.1000\n")).expect("generated");
    fs::copy(bench_dir().join("rules.toml"), &old).expect("the committed rules.toml");
    let adopt = table(&rules(), "adopt");
    let mut last = String::new();
    for round in 1..=3 {
        last = keep(&old, &new);
        fs::write(&old, &last).expect("rewrite");
        assert_eq!(last.matches(marker).count(), 1, "round {round}: the marker is stacked:\n{last}");
        assert_eq!(last.matches("[adopt]").count(), 1, "round {round}");
        assert_eq!(last.matches("[spread]").count(), 1, "round {round}");
        assert_eq!(table(&last, "adopt"), adopt, "round {round}: [adopt] changed");
        assert_eq!(table(&last, "spread"), [("m".to_string(), "0.1000".to_string())], "round {round}");
    }
    assert_eq!(keep(&old, &new), last, "a regeneration of a regenerated file is the same file");
    fs::remove_file(&old).expect("remove old");
    assert_eq!(
        keep(&old, &new),
        fs::read_to_string(&new).expect("generated"),
        "no rules.toml yet: the generated text alone"
    );
    fs::remove_dir_all(&dir).expect("remove scratch");
}

fn g31_pairs() -> Vec<(PathBuf, PathBuf)> {
    let aa = bench_dir().join("g31/aa");
    let mut pairs = Vec::new();
    for r in ["layout", "geometry", "progressive"] {
        let first = aa.join(format!("linux-aarch64/{r}.rows.csv"));
        if r == "progressive" && !first.exists() {
            continue;
        }
        pairs.push((first, aa.join(format!("linux-aarch64/run2/{r}.rows.csv"))));
    }
    pairs.push((aa.join("step/linux-aarch64/rows.csv"), aa.join("step/linux-aarch64/run2/rows.csv")));
    pairs
}

fn load_of(rows: &Path) -> PathBuf {
    let name = rows.file_name().and_then(|n| n.to_str()).expect("a name");
    let load = if name == "rows.csv" {
        "load.samples".to_string()
    } else {
        name.replace(".rows.csv", ".load.samples")
    };
    rows.with_file_name(load)
}

#[test]
fn issue_512_the_spread_table_is_the_widest_difference_of_quiet_g31_pairs() {
    let mut texts = Vec::new();
    for (a, b) in g31_pairs() {
        for p in [&a, &b] {
            let load = load_of(p);
            let samples = fs::read_to_string(&load).unwrap_or_else(|e| panic!("{}: {e}", load.display()));
            let run = LoadRun::parse(&samples).unwrap_or_else(|e| panic!("{}: {e}", load.display()));
            assert!(run.quiet(), "{} is not quiet, it cannot feed the margins", p.display());
        }
        let read = |p: &Path| fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        texts.push((read(&a), read(&b)));
    }
    let pairs: Vec<(&str, &str)> = texts.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let generated = aa_rules(&pairs).expect("the A/A rules");
    assert_eq!(
        table(&generated, "spread"),
        table(&rules(), "spread"),
        "rules.toml is not the G3.1 A/A spread"
    );
}

#[test]
fn issue_512_baseline_says_per_time_metric_whether_the_two_lines_are_armed() {
    let doc = fs::read_to_string(bench_dir().join("BASELINE.md")).expect("BASELINE.md");
    let section = doc.split("## G3.1").nth(1).expect("a G3.1 section in BASELINE.md");
    for word in ["bounds_ns", "step", "unarmed"] {
        assert!(section.contains(word), "the G3.1 section never says {word}");
    }
    let is_time = |m: &str| {
        [
            "_ns",
            "_ns_p95",
            "_ns_p99",
            "_ns_spread",
            "_ms",
            "_s",
            "_s_p95",
            "_s_p99",
            "_s_spread",
            "per_s",
            "_mib_s",
        ]
        .iter()
        .any(|s| m.ends_with(s))
            || m.starts_with("ns_per_")
            || m.contains("_ns_per_")
    };
    let resolve = 3.0;
    let mut seen = 0;
    for (metric, value) in table(&rules(), "spread") {
        if !is_time(&metric) {
            continue;
        }
        let spread: f64 = value.parse().expect("a spread");
        let row = section
            .lines()
            .find(|l| l.starts_with(&format!("| `{metric}` |")))
            .unwrap_or_else(|| panic!("the G3.1 section has no row for the time metric {metric}"));
        let cells: Vec<&str> = row.split('|').map(str::trim).collect();
        let armed = |line: f64| if line >= resolve * spread { "armed" } else { "not armed" };
        assert_eq!(cells[3], armed(0.15), "{metric}: 15 percent line at spread {spread}");
        assert_eq!(cells[4], armed(0.05), "{metric}: 5 percent line at spread {spread}");
        seen += 1;
    }
    assert!(seen >= 20, "only {seen} time metrics in [spread]");
}
