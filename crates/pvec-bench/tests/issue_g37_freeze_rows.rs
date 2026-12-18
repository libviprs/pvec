#![allow(missing_docs)]

use std::fs;
use std::path::PathBuf;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    fs::read_to_string(repo().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn rows() -> Vec<[String; 5]> {
    read("docs/FREEZE-v1.md")
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| Frozen artefact") && !l.starts_with("|---"))
        .filter_map(|l| {
            let cells: Vec<String> = l.trim_matches('|').split('|').map(|c| c.trim().to_string()).collect();
            <[String; 5]>::try_from(cells).ok()
        })
        .collect()
}

fn named_files(cell: &str) -> Vec<String> {
    cell.split([';', ' ', ',', '(', ')', '`'])
        .map(|f| f.trim_end_matches('.'))
        .filter(|f| {
            (f.starts_with("docs/") || f.starts_with("tests/") || f.starts_with("crates/"))
                && f.rsplit('/').next().is_some_and(|n| n.contains('.'))
        })
        .map(str::to_string)
        .collect()
}

#[test]
fn issue_515_every_freeze_row_names_a_result_file_that_exists() {
    let rows = rows();
    assert_eq!(rows.len(), 12);
    for row in rows {
        let files = named_files(&format!("{} {}", row[1], row[3]));
        assert!(!files.is_empty(), "{}: no result file named", row[0]);
        for f in files {
            assert!(repo().join(&f).exists(), "{}: {f} does not exist", row[0]);
        }
    }
}

#[test]
fn issue_515_every_freeze_row_agrees_with_the_reports_it_names() {
    for row in rows() {
        let reports: Vec<String> = named_files(&row[3])
            .into_iter()
            .filter(|f| f.starts_with("docs/bench/") && f.ends_with(".md") && !f.contains("/p8/"))
            .collect();
        if reports.is_empty() {
            continue;
        }
        let failing: Vec<&String> = reports.iter().filter(|f| read(f).contains(": FAIL")).collect();
        if row[4] == "FROZEN" {
            assert!(failing.is_empty(), "{}: frozen, but {failing:?} records a failed gate", row[0]);
        } else if row[4] == "NOT FROZEN" {
            let explained = !failing.is_empty() || reports.iter().any(|f| read(f).contains("NOT MEASURED"));
            assert!(
                explained,
                "{}: not frozen, but none of {reports:?} records a failed gate or a gate it could not measure",
                row[0]
            );
        }
    }
}

#[test]
fn issue_515_the_benchmark_rows_are_judged_on_the_release_commit_reports() {
    let doc = read("docs/FREEZE-v1.md");
    assert!(doc.contains("545cb7b"), "FREEZE-v1.md never names the release commit 545cb7b");
    assert!(doc.contains("G3.7"), "FREEZE-v1.md never says the rows come from G3.7");
    for row in rows() {
        let wants_release_reading =
            ["physical container", "internal layout", "spatial index", "progressive tiers"]
                .iter()
                .any(|a| row[0].starts_with(a));
        if wants_release_reading {
            assert!(
                row[3].contains("545cb7b"),
                "{}: the row does not quote the release-commit reading",
                row[0]
            );
        }
    }
}

#[test]
fn issue_515_the_page_has_a_before_the_v1_tag_section_and_keeps_the_index_row_accepted_red() {
    let doc = read("docs/FREEZE-v1.md");
    let section = doc.split("## Before the v1 tag").nth(1).expect("a Before the v1 tag section");
    let section = section.split("\n## ").next().expect("the section");
    assert!(section.contains("NOT FROZEN"), "the section does not list the red rows");
    assert!(section.contains("ACCEPTED RED"), "the section does not name the index outcome");
    assert!(section.contains("addendum of issue 522"), "the section does not name the addendum");
    let index = rows().into_iter().find(|r| r[0].starts_with("spatial index")).expect("the index row");
    assert_eq!(index[4], "ACCEPTED RED");
}
