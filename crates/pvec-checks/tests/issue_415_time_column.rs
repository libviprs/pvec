#![allow(missing_docs)]

use pvec_checks::repo_root;
use std::fs;

fn adr() -> String {
    fs::read_to_string(repo_root().join("docs/adr/0017-instance-and-transform-storage.md")).expect("ADR 0017")
}

fn amendment() -> String {
    let text = adr();
    let from =
        text.find("## Amendment 2026-12-14: the time column, priced").expect("the time column amendment");
    let rest = &text[from + 3..];
    let to = rest.find("\n## ").map_or(rest.len(), |i| i + 3);
    text[from..from + to].to_string()
}

#[test]
fn issue_415_the_time_column_has_a_row_for_every_curve_type() {
    let a = amendment();
    for curve in [
        "line",
        "polyline",
        "circle",
        "ellipse",
        "trimmed",
        "composite",
        "bezier",
        "bspline3",
        "bspline7",
        "nurbs",
    ] {
        assert!(a.contains(&format!("| {curve} | ")), "no row for {curve}");
    }
}

#[test]
fn issue_415_the_amendment_prices_decode_and_the_transform_and_names_its_sources() {
    let a = amendment();
    for needle in
        ["docs/bench/geometry.csv", "docs/bench/PROFILES.md", "48 bytes", "1.7 bytes", "rotation-scale"]
    {
        assert!(a.contains(needle), "the amendment does not mention {needle}");
    }
}

#[test]
fn issue_415_the_amendment_decides() {
    let a = amendment();
    assert!(a.contains("The Decision stands"), "no decision");
    assert!(a.contains("#415"), "no pointer to the issue");
}
