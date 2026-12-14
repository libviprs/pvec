#![allow(missing_docs)]

use pvec_checks::repo_root;
use std::fs;

fn read(path: &str) -> String {
    fs::read_to_string(repo_root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn freeze_row(doc: &str, name: &str) -> String {
    doc.lines()
        .find(|l| l.starts_with(&format!("| {name} |")))
        .unwrap_or_else(|| panic!("no {name} row"))
        .to_string()
}

#[test]
fn issue_430_the_freeze_row_says_the_gates_were_re_judged_and_failed() {
    let row = freeze_row(&read("docs/FREEZE-v1.md"), "leaf sub-blocks");
    assert!(!row.contains("are not re-judged"), "{row}");
    for needle in ["re-judged 2026-12-14", "LEAF-REJUDGE.md", "experimental", "#488", "NOT FROZEN"] {
        assert!(row.contains(needle), "the leaf sub-blocks row lacks `{needle}`");
    }
}

#[test]
fn issue_430_the_spatial_index_row_cites_the_re_judging() {
    let row = freeze_row(&read("docs/FREEZE-v1.md"), "spatial index + straddler strategy");
    assert!(row.contains("LAYOUT.md") && row.contains("LEAF-REJUDGE.md"), "{row}");
    assert!(row.ends_with("NOT FROZEN |"), "{row}");
}

#[test]
fn issue_430_tuning_has_a_measured_not_adopted_row_with_the_numbers() {
    let doc = read("docs/bench/TUNING.md");
    let section = doc
        .split("## E3.4 leaf sub-blocks")
        .nth(1)
        .expect("TUNING.md has no E3.4 leaf sub-blocks section");
    let section = section.split("\n## ").next().unwrap_or(section);
    for needle in ["measured, not adopted", "287.4%", "118.1%", "141.9%", "49.0%", "3.3x to 10.3x", "1.6x to 4.0x", "#488"] {
        assert!(section.contains(needle), "the section lacks `{needle}`");
    }
}

#[test]
fn issue_430_the_release_notes_call_sub_blocks_experimental_and_not_a_feature() {
    let doc = read("docs/RELEASE-0.2.0.md");
    let carries = doc.split("## What 0.2.0 carries").nth(1).and_then(|s| s.split("\n## ").next()).expect("carries section");
    assert!(!carries.contains("**Leaf sub-blocks.**"), "sub-blocks are still sold as a feature");
    let limits = doc.split("## Known limitations").nth(1).and_then(|s| s.split("\n## ").next()).expect("limitations section");
    for needle in ["Leaf sub-blocks", "experimental", "straddler", "#488", "#490"] {
        assert!(limits.contains(needle), "the limitations lack `{needle}`");
    }
    assert!(!doc.contains("#408, not built"), "the way back still points at #408");
}
