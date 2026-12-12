//! Issue #333 (E1.3): allocation calls per curve kind for the facade's `Tessellate::tessellate`, recorded today so
//! that #338 (E2.3) has a before. The existing `tessellate-one-allocation` verdict covers the MVT tessellator only.
//!
//! Counts are exact, taken on the calling thread with the counting allocator the container tests share. No
//! timing: times are #334's. `TODAY` is what one call allocates now, reallocations included, at 0.25 px on a
//! 40x zoom; a change that allocates more or fewer turns the test red and the table is updated in the same PR.
#![allow(missing_docs, unsafe_code)]

#[path = "../../pvec-container/tests/support/counting_alloc.rs"]
mod counting_alloc;

use pvec::{Curve, Tessellate, TessellationContext, Transform2};
use pvec_geometry::{
    BSpline, Bezier, Circle, Composite, Ellipse, Line, Placement2, Point2, Polyline, RationalBSpline, Trimmed,
    Vector2,
};

#[global_allocator]
static A: counting_alloc::Counting = counting_alloc::Counting;

fn p(x: f64, y: f64) -> Point2 {
    Point2 { x, y }
}

fn frame(x: f64, y: f64) -> Placement2 {
    Placement2::new(p(x, y), Vector2::new(1.0, 0.0)).unwrap()
}

fn bspline(points: &[(f64, f64)], degree: usize) -> BSpline {
    let n = points.len();
    let inner = n - degree - 1;
    let mut knots = vec![0.0; degree + 1];
    knots.extend((1..=inner).map(|i| i as f64 / (inner + 1) as f64));
    knots.extend(vec![1.0; degree + 1]);
    BSpline::new(degree, points.iter().map(|(x, y)| p(*x, *y)).collect(), knots).unwrap()
}

/// One curve of each of the nine kinds the profile has.
fn profile() -> Vec<(&'static str, Curve)> {
    let circle = Curve::Circle(Circle::new(frame(5.0, 5.0), 5.0).unwrap());
    let ellipse = Curve::Ellipse(Ellipse::new(frame(5.0, 5.0), 6.0, 2.0).unwrap());
    let line = Line::new(p(0.0, 0.0), Vector2::new(3.0, 1.0)).unwrap();
    vec![
        ("line", Curve::Trimmed(Trimmed::new(Curve::Line(line), 0.0, 10.0, true).unwrap())),
        (
            "polyline",
            Curve::Polyline(Polyline::new(vec![p(0.0, 0.0), p(3.0, 4.0), p(6.0, 0.5), p(9.0, 7.0)]).unwrap()),
        ),
        ("circle", circle.clone()),
        ("ellipse", ellipse),
        ("trimmed", Curve::trimmed_conic(circle, 0.3, 4.0, true).unwrap()),
        (
            "composite",
            Curve::Composite(
                Composite::new(vec![
                    Curve::Bezier(
                        Bezier::new(vec![p(0.0, 0.0), p(1.0, 3.0), p(2.0, 3.0), p(3.0, 0.0)]).unwrap(),
                    ),
                    Curve::BSpline(bspline(
                        &[(3.0, 0.0), (4.0, -3.0), (6.0, -2.0), (8.0, 1.0), (9.0, 0.0)],
                        3,
                    )),
                ])
                .unwrap(),
            ),
        ),
        (
            "bezier",
            Curve::Bezier(Bezier::new(vec![p(0.0, 0.0), p(2.0, 9.0), p(7.0, -4.0), p(10.0, 5.0)]).unwrap()),
        ),
        (
            "bspline",
            Curve::BSpline(bspline(
                &[(0.0, 0.0), (1.0, 5.0), (3.0, 7.0), (5.0, 1.0), (8.0, 6.0), (10.0, 0.0)],
                3,
            )),
        ),
        (
            "rational",
            Curve::RationalBSpline(
                RationalBSpline::new(
                    2,
                    vec![p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)],
                    vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
                    vec![1.0, std::f64::consts::FRAC_1_SQRT_2, 1.0],
                )
                .unwrap(),
            ),
        ),
    ]
}


/// Allocation calls of one tessellation of each kind, as measured on this commit.
const TODAY: [(&str, usize); 9] = [
    ("line", 5),
    ("polyline", 6),
    ("circle", 268),
    ("ellipse", 163),
    ("trimmed", 139),
    ("composite", 105),
    ("bezier", 108),
    ("bspline", 515),
    ("rational", 330),
];

#[test]
fn issue_333_tessellate_allocations_per_curve_kind_are_the_recorded_ones() {
    let ctx = TessellationContext {
        source_to_map: Transform2::IDENTITY,
        map_to_screen: Transform2::scale(40.0, 40.0).unwrap(),
        pixel_ratio: 1.0,
        max_screen_error_px: 0.25,
        max_world_error: f64::INFINITY,
        max_segments: 200_000,
    };
    let kinds = profile();
    assert_eq!(kinds.len(), TODAY.len());
    let mut found = Vec::new();
    for (name, curve) in &kinds {
        let _warm = curve.tessellate(&ctx).expect("tessellates");
        let before = counting_alloc::calls();
        let t = curve.tessellate(&ctx).expect("tessellates");
        let calls = counting_alloc::calls() - before;
        drop(t);
        found.push((*name, calls));
    }
    assert_eq!(found, TODAY.to_vec(), "allocation calls per tessellation");
}
