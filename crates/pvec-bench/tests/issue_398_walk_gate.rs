#![allow(missing_docs)]

use pvec_bench::geometry_bench::{BUILD_KINDS, Row, Status, WALK_MIN_SHARE, verdicts};
use std::fs;
use std::path::PathBuf;

const A: &str = "linux-aarch64";
const ID: &str = "walk-build-share-15pct";
const CONICS: [&str; 3] = ["circle", "ellipse", "trimmed"];
const SPLINES: [&str; 4] = ["bezier", "bspline3", "bspline7", "nurbs"];

fn row(table: &str, curve: &str, budget: Option<f64>, metric: &str, value: f64) -> Row {
    Row {
        table: table.into(),
        entry: "synthetic".into(),
        platform: A.into(),
        curve: curve.into(),
        transform: "identity".into(),
        budget_px: budget,
        metric: metric.into(),
        value: Some(value),
        note: String::new(),
    }
}

fn rows_with_share(conic: f64, spline: f64) -> Vec<Row> {
    let tess = 1000.0;
    let mut rows = Vec::new();
    for (kinds, share) in [(CONICS.as_slice(), conic), (SPLINES.as_slice(), spline)] {
        for kind in kinds {
            let build = tess * share / (1.0 - share);
            rows.push(row("build", kind, None, "curve_build_ns", build));
            rows.push(row("build", kind, None, "curve_build_allocs", 3.0));
            for budget in [0.1, 0.25, 0.5, 1.0] {
                rows.push(row("tess", kind, Some(budget), "ns_per_tess", tess));
            }
        }
    }
    rows
}

fn status(rows: &[Row]) -> Option<Status> {
    verdicts(rows).into_iter().find(|v| v.id == ID && v.platform == A).map(|v| v.status)
}

#[test]
fn the_walk_is_built_only_if_both_the_conic_and_the_spline_median_reach_fifteen_percent() {
    assert_eq!(WALK_MIN_SHARE, 0.15);
    assert_eq!(status(&rows_with_share(0.15, 0.15)), Some(Status::Pass), "exactly 15 percent passes");
    assert_eq!(status(&rows_with_share(0.40, 0.40)), Some(Status::Pass));
    assert_eq!(status(&rows_with_share(0.14, 0.40)), Some(Status::Fail), "the conics alone are short");
    assert_eq!(status(&rows_with_share(0.40, 0.14)), Some(Status::Fail), "the splines alone are short");
    assert_eq!(status(&rows_with_share(0.01, 0.01)), Some(Status::Fail));
}

#[test]
fn the_share_is_build_over_build_plus_tessellate_and_the_detail_names_both_medians() {
    let v = verdicts(&rows_with_share(0.30, 0.10)).into_iter().find(|v| v.id == ID).expect("a verdict");
    assert!(v.detail.contains("conic median 30.0%"), "{}", v.detail);
    assert!(v.detail.contains("spline median 10.0%"), "{}", v.detail);
}

#[test]
fn without_build_rows_there_is_no_walk_verdict_and_with_tessellation_missing_it_is_not_measured() {
    let no_build: Vec<Row> = rows_with_share(0.5, 0.5).into_iter().filter(|r| r.table != "build").collect();
    assert_eq!(status(&no_build), None);
    let no_tess: Vec<Row> = rows_with_share(0.5, 0.5).into_iter().filter(|r| r.table != "tess").collect();
    assert_eq!(status(&no_tess), Some(Status::NotMeasured));
}

#[test]
fn the_build_kinds_are_the_conic_and_spline_kinds_and_the_harness_emits_both_metrics_for_each() {
    let mut want: Vec<&str> = CONICS.iter().chain(SPLINES.iter()).copied().collect();
    want.sort_unstable();
    let mut have = BUILD_KINDS.to_vec();
    have.sort_unstable();
    assert_eq!(have, want);
    let bench = fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("benches/geometry.rs"))
        .expect("benches/geometry.rs");
    for needle in ["BUILD_KINDS", "\"curve_build_ns\"", "\"curve_build_allocs\"", "fn build_table"] {
        assert!(bench.contains(needle), "the geometry harness never says {needle}");
    }
}
