//! Issue #338 (E2.3): after one warm-up call for each curve kind, tessellating 10,000 curves into a reused
//! scratch and buffer allocates nothing, counted by a global allocator on this thread.
#![allow(unsafe_code)]

use pvec::{Curve, TessScratch, Tessellate, TessellationContext, Transform2};
use pvec_geometry::{
    BSpline, Bezier, Circle, Composite, Ellipse, Placement2, Point2, Polyline, RationalBSpline, Trimmed,
    Vector2,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: every call is forwarded unchanged to the system allocator; the only addition is a thread-local
// counter increment, which does not allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn allocations_in(f: impl FnOnce()) -> usize {
    let before = COUNT.with(Cell::get);
    f();
    COUNT.with(Cell::get) - before
}

fn p(x: f64, y: f64) -> Point2 {
    Point2 { x, y }
}

fn frame(x: f64, y: f64) -> Placement2 {
    Placement2::new(p(x, y), Vector2::new(1.0, 0.0)).unwrap()
}

fn spline(controls: usize, degree: usize, rational: bool, k: usize) -> Curve {
    let points: Vec<Point2> = (0..controls)
        .map(|i| {
            p(i as f64 * 5.0 + k as f64, if (i + k) % 3 == 0 { 0.0 } else { 60.0 - 7.0 * (i % 4) as f64 })
        })
        .collect();
    let spans = controls - degree;
    let mut knots = vec![0.0; degree + 1];
    knots.extend((1..spans).map(|i| i as f64 / spans as f64));
    knots.extend(vec![1.0; degree + 1]);
    if rational {
        let weights = (0..controls).map(|i| 0.7 + 0.1 * (i % 5) as f64).collect();
        Curve::RationalBSpline(RationalBSpline::new(degree, points, knots, weights).unwrap())
    } else {
        Curve::BSpline(BSpline::new(degree, points, knots).unwrap())
    }
}

/// The curve kinds of the geometry benchmark, each as a few variants of the same weight.
fn kinds() -> Vec<(&'static str, Vec<Curve>)> {
    let variants = |make: &dyn Fn(usize) -> Curve| (0..4).map(make).collect::<Vec<_>>();
    let circle = |k: usize| Curve::Circle(Circle::new(frame(k as f64, 5.0), 400.0 + k as f64).unwrap());
    vec![
        (
            "line",
            variants(&|k| {
                let l = pvec_geometry::Line::new(p(0.0, k as f64), Vector2::new(3.0, 1.0)).unwrap();
                Curve::Trimmed(Trimmed::new(Curve::Line(l), 0.0, 100.0, true).unwrap())
            }),
        ),
        (
            "polyline",
            variants(&|k| {
                let kf = k as f64;
                Curve::Polyline(
                    Polyline::new(vec![p(0.0, kf), p(30.0, 40.0), p(60.0, 5.0), p(90.0, 70.0), p(120.0, kf)])
                        .unwrap(),
                )
            }),
        ),
        ("circle", variants(&circle)),
        (
            "ellipse",
            variants(&|k| {
                Curve::Ellipse(Ellipse::new(frame(k as f64, 5.0), 600.0, 200.0 + k as f64).unwrap())
            }),
        ),
        ("trimmed conic", variants(&|k| Curve::trimmed_conic(circle(k), 0.3, 4.0, true).unwrap())),
        (
            "bezier",
            variants(&|k| {
                let kf = k as f64;
                Curve::Bezier(
                    Bezier::new(vec![p(0.0, 0.0), p(900.0 + kf, 1200.0), p(-300.0, 1200.0), p(600.0, kf)])
                        .unwrap(),
                )
            }),
        ),
        ("bspline", variants(&|k| spline(60, 3, false, k))),
        ("rational bspline", variants(&|k| spline(40, 5, true, k))),
        (
            "composite",
            variants(&|k| {
                Curve::Composite(
                    Composite::new(vec![
                        Curve::Bezier(
                            Bezier::new(vec![p(0.0, 0.0), p(100.0, 300.0), p(200.0, 300.0), p(300.0, 0.0)])
                                .unwrap(),
                        ),
                        {
                            let pts: Vec<Point2> = [
                                (300.0, 0.0),
                                (400.0 + k as f64, -300.0),
                                (600.0, -200.0),
                                (800.0, 100.0),
                                (900.0, 0.0),
                            ]
                            .iter()
                            .map(|&(x, y)| p(x, y))
                            .collect();
                            let knots = vec![0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0];
                            Curve::BSpline(BSpline::new(3, pts, knots).unwrap())
                        },
                        Curve::Polyline(
                            Polyline::new(vec![p(900.0, 0.0), p(950.0, 50.0), p(1000.0, 0.0)]).unwrap(),
                        ),
                    ])
                    .unwrap(),
                )
            }),
        ),
    ]
}

fn ctx() -> TessellationContext {
    TessellationContext {
        source_to_map: Transform2::IDENTITY,
        map_to_screen: Transform2::IDENTITY,
        pixel_ratio: 1.0,
        max_screen_error_px: 0.25,
        max_world_error: f64::INFINITY,
        max_segments: 1 << 16,
    }
}

#[test]
fn issue_338_tessellate_still_allocates_so_the_count_below_means_something() {
    let (_, curves) = kinds().into_iter().find(|(n, _)| *n == "bspline").unwrap();
    let n = allocations_in(|| {
        std::hint::black_box(curves[0].tessellate(&ctx()).unwrap());
    });
    assert!(n > 0);
}

#[test]
fn issue_338_a_second_pass_over_ten_thousand_curves_allocates_nothing() {
    let ctx = ctx();
    for (name, curves) in kinds() {
        let mut scratch = TessScratch::default();
        let mut out: Vec<[f64; 2]> = Vec::new();
        // one warm-up call for the kind, on each of its (equally heavy) variants, so the buffers hold their size
        for c in &curves {
            out.clear();
            c.tessellate_into(&ctx, &mut scratch, &mut out).unwrap();
        }
        let mut vertices = 0;
        let allocs = allocations_in(|| {
            for i in 0..10_000 {
                out.clear();
                let r = curves[i % curves.len()].tessellate_into(&ctx, &mut scratch, &mut out).unwrap();
                vertices += r.vertices;
            }
        });
        assert!(vertices > 0, "{name}");
        assert_eq!(allocs, 0, "{name}: {allocs} allocations over 10,000 curves");
        assert!(scratch.is_empty(), "{name}");
    }
}
