//! Issue #376: what `tier0_outcome` costs per curve kind, the number the decision between a cheaper spline
//! classification and a cached one rests on. Rows are tidy (`table,entry,platform,arm,param,metric,value,note`),
//! one number per row, and the arm is the shape's capability name.

use crate::harness::measure;
use crate::layout_bench::Row;
use crate::part21::curve;
use crate::shape::Shape;
use pvec_entity::EntityId;
use pvec_stream::{Tier0Outcome, Tier0Params, tier0_outcome};
use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::Instant;

/// The rows for `shapes` (the entry `entry`): per capability, the curves drawn, the sample (every k-th curve of
/// that capability, at most `sample` of them), the outcomes of the sample, and the nanoseconds a classification of
/// one curve takes (median, p95, p99 and spread of the thirty kept passes over the sample).
pub fn rows(entry: &str, platform: &str, shapes: &[Shape], max_error: f64, sample: usize) -> Vec<Row> {
    let mut by_kind: BTreeMap<&str, Vec<&Shape>> = BTreeMap::new();
    for s in shapes {
        by_kind.entry(s.capability()).or_default().push(s);
    }
    let params = Tier0Params { max_error };
    let mut out = Vec::new();
    for (kind, all) in by_kind {
        let step = all.len().div_ceil(sample.max(1));
        let curves: Vec<_> = all.iter().step_by(step).map(|s| curve(s).expect("the corpus curve")).collect();
        let id = |i: usize| EntityId::new(u32::try_from(i).expect("a sample index")).expect("an id");
        let (mut exact, mut preview, mut infeasible, mut bad_bound) = (0u32, 0u32, 0u32, 0u32);
        for (i, c) in curves.iter().enumerate() {
            match tier0_outcome(id(i), c, &params) {
                Ok(Tier0Outcome::Exact) => exact += 1,
                Ok(Tier0Outcome::Preview(_)) => preview += 1,
                Ok(Tier0Outcome::Infeasible(_)) => infeasible += 1,
                Err(_) => bad_bound += 1,
            }
        }
        let ns = measure(|| {
            let start = Instant::now();
            for (i, c) in curves.iter().enumerate() {
                black_box(tier0_outcome(id(i), black_box(c), &params).is_ok());
            }
            start.elapsed().as_secs_f64() * 1_000_000_000.0 / curves.len() as f64
        });
        let mut row = |metric: &str, value: f64| {
            out.push(Row {
                table: "tier0_cost".into(),
                entry: entry.into(),
                platform: platform.into(),
                arm: kind.into(),
                param: format!("max_error={max_error}"),
                metric: metric.into(),
                value: Some(value),
                note: "tier0_outcome on one curve, counted over the sample".into(),
            });
        };
        row("curves", all.len() as f64);
        row("sample", curves.len() as f64);
        for (name, n) in
            [("exact", exact), ("preview", preview), ("infeasible", infeasible), ("bad_bound", bad_bound)]
        {
            row(name, f64::from(n));
        }
        for (metric, v) in ns.metrics("tier0_ns_per_curve") {
            row(&metric, v);
        }
    }
    out
}
