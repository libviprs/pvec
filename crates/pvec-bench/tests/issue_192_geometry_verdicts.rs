#![allow(missing_docs)]

use pvec_bench::geometry_bench::{Row, Status, parse_rows, verdicts};
use pvec_bench::harness::strip_pins;
use std::fs;
use std::path::PathBuf;

fn read(path: &str) -> String {
    fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(path))
        .unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn archive_rows() -> Vec<Row> {
    parse_rows(&read("docs/bench/p8/geometry.csv")).unwrap_or_else(|e| panic!("{e}"))
}

fn pinned_rows() -> Vec<Row> {
    parse_rows(&strip_pins(&read("docs/bench/geometry.csv"))).unwrap_or_else(|e| panic!("{e}"))
}

fn status(rows: &[Row], id: &str, platform: &str) -> Status {
    verdicts(rows)
        .into_iter()
        .find(|v| v.id == id && v.platform == platform)
        .unwrap_or_else(|| panic!("no verdict {id} on {platform}"))
        .status
}

fn cubic_on_arm64(rows: &[Row], metric: &str, note_starts: &str) -> f64 {
    rows.iter()
        .find(|r| {
            r.platform == "linux-aarch64"
                && r.table == "eval"
                && r.entry == "synthetic"
                && r.curve == "bspline3"
                && r.transform == "identity"
                && r.metric == metric
                && r.note.starts_with(note_starts)
        })
        .and_then(|r| r.value)
        .unwrap_or_else(|| panic!("no {metric} row on arm64"))
}

#[test]
fn issue_192_tessellate_allocates_once_per_curve_on_both_platforms() {
    for platform in ["linux-x86_64", "linux-aarch64"] {
        assert_eq!(
            status(&archive_rows(), "tessellate-one-allocation", platform),
            Status::Pass,
            "{platform}"
        );
    }
    assert_eq!(status(&pinned_rows(), "tessellate-one-allocation", "linux-aarch64"), Status::Pass);
}

#[test]
fn issue_192_halving_a_conic_grows_it_by_at_most_one_and_a_half_on_both_platforms() {
    for platform in ["linux-x86_64", "linux-aarch64"] {
        assert_eq!(status(&archive_rows(), "conic-halving-1.5x", platform), Status::Pass, "{platform}");
    }
    assert_eq!(status(&pinned_rows(), "conic-halving-1.5x", "linux-aarch64"), Status::Pass);
}

#[test]
fn issue_192_no_tessellation_exceeds_its_budget_on_both_platforms() {
    for platform in ["linux-x86_64", "linux-aarch64"] {
        assert_eq!(
            status(&archive_rows(), "error-budget-never-exceeded", platform),
            Status::Pass,
            "{platform}"
        );
    }
    assert_eq!(status(&pinned_rows(), "error-budget-never-exceeded", "linux-aarch64"), Status::Pass);
}

#[test]
fn issue_192_the_cubic_point_at_is_not_slower_than_the_prototype_on_x64() {
    assert_eq!(status(&archive_rows(), "bspline3-point-at-150ns", "linux-x86_64"), Status::Pass);
}

#[test]
fn issue_192_the_cubic_point_at_on_arm64_is_inside_150_ns_and_within_10_percent_of_the_prototype() {
    let archive = archive_rows();
    let (ns, proto) =
        (cubic_on_arm64(&archive, "point_at_ns", ""), cubic_on_arm64(&archive, "prototype_point_at_ns", ""));
    assert!(ns <= 150.0, "{ns} ns");
    assert!(ns <= proto * 1.10, "{ns} ns against the prototype's {proto} ns");
    let pinned = pinned_rows();
    let alone = cubic_on_arm64(&pinned, "point_at_ns", "the reference cubic alone");
    let proto = cubic_on_arm64(&pinned, "prototype_point_at_ns", "");
    assert!(alone <= 150.0, "{alone} ns");
    assert!(alone <= proto * 1.10, "{alone} ns against the prototype's {proto} ns");
}
