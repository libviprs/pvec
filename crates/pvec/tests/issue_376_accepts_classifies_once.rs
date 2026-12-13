#![allow(missing_docs)]
#![cfg(feature = "unstable-stream")]

use pvec::{Bounds2, Curve, EntityId, Manifest, PvecWriter};
use pvec_geometry::{BSpline, Point2};
use pvec_stream::classifications;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

fn p(x: f64, y: f64) -> Point2 {
    Point2 { x, y }
}

fn spline(x0: f64) -> Curve {
    Curve::BSpline(
        BSpline::new(
            2,
            vec![p(x0, 0.0), p(x0 + 30.0, 40.0), p(x0 + 60.0, 0.0)],
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        )
        .unwrap(),
    )
}

fn scratch() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "pvec-376-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn manifest() -> Manifest {
    Manifest {
        metres_per_unit: 1.0,
        bounds: Bounds2 { min: [0.0; 2], max: [1.0; 2] },
        capabilities: Vec::new(),
        producer_id: "issue-376".into(),
        producer_version: "1".into(),
    }
}

fn writer(dir: &std::path::Path, bound: Option<f64>) -> PvecWriter {
    PvecWriter::new_streaming(manifest(), 16, bound, dir, 4096).unwrap()
}

fn run(curves: &[Curve], ask: bool) -> (Vec<u8>, u64) {
    let dir = scratch();
    let before = classifications();
    let mut w = writer(&dir, Some(0.05));
    for (i, c) in curves.iter().enumerate() {
        if ask {
            w.accepts(c).unwrap();
        }
        w.push(EntityId::new(i as u32).unwrap(), c).unwrap();
    }
    let bytes = w.finish().unwrap();
    let n = classifications() - before;
    let _ = std::fs::remove_dir_all(&dir);
    (bytes, n)
}

#[test]
fn issue_376_a_push_after_accepts_does_not_classify_the_curve_again() {
    let curves: Vec<Curve> = (0..20).map(|i| spline(f64::from(i) * 100.0)).collect();
    let (_, n) = run(&curves, true);
    assert_eq!(n, 20, "one classification per curve, accepts and push together");
}

#[test]
fn issue_376_a_push_with_no_accepts_classifies_once() {
    let curves: Vec<Curve> = (0..20).map(|i| spline(f64::from(i) * 100.0)).collect();
    let (_, n) = run(&curves, false);
    assert_eq!(n, 20);
}

#[test]
fn issue_376_the_artifact_is_the_same_with_and_without_accepts() {
    let curves: Vec<Curve> = (0..20).map(|i| spline(f64::from(i) * 100.0)).collect();
    assert_eq!(run(&curves, true).0, run(&curves, false).0);
}

#[test]
fn issue_376_an_accepted_curve_is_not_reused_for_a_different_push() {
    let dir = scratch();
    let (a, b) = (spline(0.0), spline(500.0));
    let mut w = writer(&dir, Some(0.05));
    let before = classifications();
    w.accepts(&a).unwrap();
    w.push(EntityId::new(0).unwrap(), &b).unwrap();
    assert_eq!(classifications() - before, 2);
    let with_ask = w.finish().unwrap();
    let dir2 = scratch();
    let mut w2 = writer(&dir2, Some(0.05));
    w2.push(EntityId::new(0).unwrap(), &b).unwrap();
    assert_eq!(with_ask, w2.finish().unwrap());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn issue_376_one_accepts_serves_one_push() {
    let dir = scratch();
    let a = spline(0.0);
    let mut w = writer(&dir, Some(0.05));
    let before = classifications();
    w.accepts(&a).unwrap();
    w.push(EntityId::new(0).unwrap(), &a).unwrap();
    w.push(EntityId::new(1).unwrap(), &a).unwrap();
    assert_eq!(classifications() - before, 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn issue_376_accepts_alone_classifies_each_curve_once() {
    let dir = scratch();
    let w = writer(&dir, Some(0.05));
    let before = classifications();
    for i in 0..20 {
        w.accepts(&spline(f64::from(i) * 100.0)).unwrap();
    }
    assert_eq!(classifications() - before, 20);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn issue_376_accepts_with_no_tier0_bound_classifies_nothing() {
    let dir = scratch();
    let mut w = writer(&dir, None);
    let before = classifications();
    for i in 0..20 {
        let c = spline(f64::from(i) * 100.0);
        w.accepts(&c).unwrap();
        w.push(EntityId::new(i as u32).unwrap(), &c).unwrap();
    }
    assert_eq!(classifications() - before, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

fn indexed() -> PvecWriter {
    PvecWriter::new_indexed(manifest(), 16, Some(0.05)).unwrap()
}

fn run_indexed(curves: &[Curve], ask: bool) -> (Vec<u8>, u64) {
    let mut w = indexed();
    let before = classifications();
    for (i, c) in curves.iter().enumerate() {
        if ask {
            w.accepts(c).unwrap();
        }
        w.push(EntityId::new(i as u32).unwrap(), c).unwrap();
    }
    let bytes = w.finish().unwrap();
    (bytes, classifications() - before)
}

#[test]
fn issue_376_the_in_memory_writer_classifies_each_curve_once_with_accepts() {
    let curves: Vec<Curve> = (0..20).map(|i| spline(f64::from(i) * 100.0)).collect();
    let (_, n) = run_indexed(&curves, true);
    assert_eq!(n, 20);
}

#[test]
fn issue_376_the_in_memory_writer_classifies_once_at_the_seal_without_accepts() {
    let curves: Vec<Curve> = (0..20).map(|i| spline(f64::from(i) * 100.0)).collect();
    let (_, n) = run_indexed(&curves, false);
    assert_eq!(n, 20);
}

#[test]
fn issue_376_the_in_memory_artifact_is_the_same_with_and_without_accepts() {
    let curves: Vec<Curve> = (0..20).map(|i| spline(f64::from(i) * 100.0)).collect();
    assert_eq!(run_indexed(&curves, true).0, run_indexed(&curves, false).0);
}

#[test]
fn issue_376_the_in_memory_writer_does_not_reuse_an_outcome_for_a_different_curve() {
    let (a, b) = (spline(0.0), spline(500.0));
    let mut w = indexed();
    let before = classifications();
    w.accepts(&a).unwrap();
    w.push(EntityId::new(0).unwrap(), &b).unwrap();
    let bytes = w.finish().unwrap();
    assert_eq!(classifications() - before, 2);
    let mut plain = indexed();
    plain.push(EntityId::new(0).unwrap(), &b).unwrap();
    assert_eq!(bytes, plain.finish().unwrap());
}

#[test]
fn issue_376_in_memory_one_accepts_serves_one_push() {
    let a = spline(0.0);
    let mut w = indexed();
    let before = classifications();
    w.accepts(&a).unwrap();
    w.push(EntityId::new(0).unwrap(), &a).unwrap();
    w.push(EntityId::new(1).unwrap(), &a).unwrap();
    w.finish().unwrap();
    assert_eq!(classifications() - before, 2);
}
