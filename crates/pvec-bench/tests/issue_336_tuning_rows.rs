#![allow(missing_docs)]

use std::fs;
use std::path::PathBuf;

fn repo(path: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn section() -> String {
    let doc = repo("docs/bench/TUNING.md");
    let start = doc
        .find("## E2.1 decode into aligned storage")
        .expect("TUNING.md has no E2.1 decode section (pvec#336)");
    let rest = &doc[start + 3..];
    let end = rest.find("\n## ").map_or(rest.len(), |i| i + 1);
    rest[..end].to_string()
}

fn rows(text: &str) -> Vec<Vec<String>> {
    text.lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| entry") && !l.starts_with("|---"))
        .map(|l| l.trim_matches('|').split('|').map(|c| c.trim().to_string()).collect())
        .collect()
}

fn entities_per_s(csv: &str, entry: &str, arm: &str) -> f64 {
    csv.lines()
        .map(|l| l.split(',').collect::<Vec<_>>())
        .find(|c| {
            c.len() > 6
                && c[0] == "decode"
                && c[1] == entry
                && c[3] == arm
                && c[4].is_empty()
                && c[5] == "entities_per_s"
        })
        .unwrap_or_else(|| panic!("no decode entities_per_s row for {entry} {arm}"))[6]
        .parse()
        .unwrap()
}

#[test]
fn the_section_names_both_sides_of_the_ab_and_where_the_rows_are() {
    let s = section();
    for needle in [
        "c7650a9",
        "89b94b3",
        "pvec-e14-baseline-layout",
        "pvec-e21-decode-rows",
        "linux-aarch64",
        "e14/baseline-rerun/linux-aarch64/layout.rows.csv",
        "e21/linux-aarch64/layout.rows.csv",
        "E21-DECODE.md",
    ] {
        assert!(s.contains(needle), "the E2.1 section does not name {needle}");
    }
}

#[test]
fn every_entry_and_arm_has_a_before_and_an_after_row_that_matches_the_committed_csv() {
    let s = section();
    let before = repo("docs/bench/e14/baseline-rerun/linux-aarch64/layout.rows.csv");
    let after = repo("docs/bench/e21/linux-aarch64/layout.rows.csv");
    let table = rows(&s);
    let entries = ["architectural-1e5", "mep-1e5", "industrial-1e5", "spline-heavy-1e5", "architectural-1e6"];
    let arms = ["soa", "record", "aos", "arena", "variable"];
    assert_eq!(table.len(), entries.len() * arms.len(), "one row per entry and arm");
    for e in entries {
        for a in arms {
            let r =
                table.iter().find(|r| r[0] == e && r[1] == a).unwrap_or_else(|| panic!("no row for {e} {a}"));
            assert_eq!(r.len(), 7, "{e} {a}: entry | arm | A | B | B/A | p95 A | p95 B");
            let (x, y) = (entities_per_s(&before, e, a), entities_per_s(&after, e, a));
            assert_eq!(r[2], format!("{:.2}", x / 1_000_000.0), "{e} {a}: A cell");
            assert_eq!(r[3], format!("{:.2}", y / 1_000_000.0), "{e} {a}: B cell");
            assert_eq!(r[4], format!("{:.2}", y / x), "{e} {a}: ratio cell");
        }
    }
}

#[test]
fn the_verdict_is_stated_win_or_lose_with_the_rule_and_the_option_b_call() {
    let s = section();
    for needle in [
        "1.42",
        "1.13",
        "15 percent",
        "8.7 percent",
        "Option B stays",
        "unsafe count stays at three",
        "not adopted",
    ] {
        assert!(s.contains(needle), "the E2.1 section does not say {needle}");
    }
    for entry in ["mep-1e5", "industrial-1e5", "spline-heavy-1e5"] {
        let r = rows(&s);
        let arena = r.iter().find(|r| r[0] == entry && r[1] == "arena").unwrap();
        assert!(arena[4] == "1.00", "{entry} arena moved: {}", arena[4]);
    }
}

#[test]
fn the_section_says_what_it_does_not_claim() {
    let s = section();
    for needle in ["One run per side", "wasm", "disturbed"] {
        assert!(s.contains(needle), "the E2.1 section does not say {needle}");
    }
}
