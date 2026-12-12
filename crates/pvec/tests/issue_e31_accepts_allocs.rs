//! Issue #343 (E3.1): what `accepts` costs, counted and not timed. A call builds the block of one entity in a writer
//! with no codec and no integrity records; this pins the bytes a call requests, and that they do not grow with the
//! size of the curve beyond a few copies of its own points.
#![cfg(feature = "unstable-stream")]
#![allow(unsafe_code)]

use pvec::{Bounds2, Curve, Manifest, PvecWriter};
use pvec_geometry::{Circle, Placement2, Point2, Polyline, Vector2};
#[path = "../../pvec-container/tests/support/counting_alloc.rs"]
mod counting_alloc;

#[global_allocator]
static A: counting_alloc::Counting = counting_alloc::Counting;

/// Bytes requested on this thread while `f` runs.
fn bytes(f: impl FnOnce()) -> usize {
    let before = counting_alloc::requested();
    f();
    counting_alloc::requested() - before
}

#[test]
fn issue_e31_an_accepts_call_makes_a_small_fixed_number_of_allocations() {
    // measured on the first run and set above it, so a change that adds a pass over the records shows
    const BOUND: usize = 16 * 1024;
    const COPIES: usize = 40;
    let dir = std::env::temp_dir().join(format!("pvec-e31-allocs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = Manifest {
        metres_per_unit: 1.0,
        bounds: Bounds2 { min: [0.0; 2], max: [1.0; 2] },
        capabilities: Vec::new(),
        producer_id: "issue-e31".into(),
        producer_version: "1".into(),
    };
    let w = PvecWriter::new_streaming(manifest, 16, Some(0.05), &dir, 4096).unwrap();
    let line = |n: u32| {
        let pts: Vec<Point2> = (0..n).map(|i| Point2 { x: f64::from(i), y: f64::from(i % 7) }).collect();
        Curve::Polyline(Polyline::new(pts).unwrap())
    };
    let circle = Curve::Circle(
        Circle::new(Placement2::new(Point2 { x: 5.0, y: 5.0 }, Vector2::new(0.6, 0.8)).unwrap(), 3.0)
            .unwrap(),
    );
    let (short, long) = (line(2), line(2000));
    // warm up anything that allocates once
    for c in [&short, &long, &circle] {
        w.accepts(c).unwrap();
    }
    let n_short = bytes(|| w.accepts(&short).unwrap());
    let n_long = bytes(|| w.accepts(&long).unwrap());
    let n_circle = bytes(|| w.accepts(&circle).unwrap());
    eprintln!(
        "bytes requested per accepts: short polyline {n_short}, 2000-vertex polyline {n_long}, circle {n_circle}"
    );
    assert!(n_short <= BOUND && n_circle <= BOUND, "{n_short} {n_circle}");
    // the vertices are copied a few times (the writer's own box, the block, its columns), 16 bytes each, and a
    // vector that grows counts every reallocation, so the allowance is tens of copies and not a handful
    assert!(n_long <= n_short + 2000 * 16 * COPIES, "{n_short} against {n_long}");
    let _ = std::fs::remove_dir_all(&dir);
}
