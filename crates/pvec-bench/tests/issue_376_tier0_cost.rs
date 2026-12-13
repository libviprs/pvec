//! Issue #376: the cost of `tier0_outcome` per curve kind is measured, not guessed. The rows come per capability with
//! the outcomes of the sample and the timing summary, and the driver script for the MERCURY job exists and parses.
#![allow(missing_docs)]

use pvec_bench::layout_bench::{HEADER, parse_rows};
use pvec_bench::shape::{Shape, SplineData};
use pvec_bench::tier0_cost::rows;
use std::process::Command;

fn shapes() -> Vec<Shape> {
    let mut v = Vec::new();
    for i in 0..6 {
        let x = f64::from(i) * 10.0;
        v.push(Shape::Line([x, 0.0], [x + 5.0, 3.0]));
        v.push(Shape::Polyline(vec![[x, 0.0], [x + 2.0, 4.0], [x + 4.0, 1.0]]));
        v.push(Shape::Arc { centre: [x, 0.0], radius: 3.0, start_sweep: [0.0, 1.5] });
        v.push(Shape::Spline(Box::new(SplineData {
            degree: 2,
            knots: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            x: vec![x, x + 30.0, x + 60.0],
            y: vec![0.0, 40.0, 0.0],
            weights: None,
        })));
    }
    v
}

fn metric(rows: &[pvec_bench::layout_bench::Row], arm: &str, metric: &str) -> f64 {
    rows.iter()
        .find(|r| r.arm == arm && r.metric == metric)
        .unwrap_or_else(|| panic!("no row {arm}/{metric}"))
        .value
        .expect("a number")
}

#[test]
fn every_capability_of_the_entry_gets_its_own_arm_with_the_timing_summary() {
    let shapes = shapes();
    let r = rows("synthetic", "test", &shapes, 0.05, 3);
    let mut arms: Vec<&str> = r.iter().map(|x| x.arm.as_str()).collect();
    arms.dedup();
    let mut want: Vec<&str> = shapes.iter().map(Shape::capability).collect();
    want.sort_unstable();
    want.dedup();
    arms.sort_unstable();
    assert_eq!(arms, want, "one arm per capability the entry draws");
    for arm in &want {
        for m in [
            "tier0_ns_per_curve",
            "tier0_ns_per_curve_p95",
            "tier0_ns_per_curve_p99",
            "tier0_ns_per_curve_spread",
        ] {
            metric(&r, arm, m);
        }
        assert!(metric(&r, arm, "tier0_ns_per_curve") > 0.0, "{arm}: a classification takes time");
    }
}

#[test]
fn the_outcomes_of_the_sample_add_up_and_the_sample_is_capped() {
    let r = rows("synthetic", "test", &shapes(), 0.05, 3);
    for arm in r.iter().map(|x| x.arm.clone()).collect::<std::collections::BTreeSet<_>>() {
        let sample = metric(&r, &arm, "sample");
        let sum: f64 =
            ["exact", "preview", "infeasible", "bad_bound"].iter().map(|m| metric(&r, &arm, m)).sum();
        assert_eq!(sum, sample, "{arm}: every sampled curve has one outcome");
        assert_eq!(metric(&r, &arm, "curves"), 6.0);
        assert!(sample <= 3.0, "{arm}: the sample is capped");
    }
}

#[test]
fn the_rows_are_in_the_layout_csv_shape_and_the_pin_step_accepts_them() {
    let r = rows("synthetic", "test", &shapes(), 0.05, 3);
    assert!(!r.is_empty(), "rows were measured");
    let csv = format!("{HEADER}\n{}\n", r.iter().map(|x| x.line()).collect::<Vec<_>>().join("\n"));
    assert_eq!(parse_rows(&csv).expect("parses").len(), r.len());
}

#[test]
fn the_driver_script_exists_runs_on_the_job_name_and_parses() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/tier0-cost-bench.sh");
    let text = std::fs::read_to_string(script).expect("tools/tier0-cost-bench.sh exists");
    assert!(text.contains("tier0_cost"), "it runs the bench");
    assert!(text.contains("bench-host.sh"), "it takes its turn through the bench host");
    assert!(text.contains("spline-heavy-1e5"), "the entry of the issue is the default");
    let ok = Command::new("bash").args(["-n", script]).status().expect("bash").success();
    assert!(ok, "bash -n accepts it");
}
