//! Issue #340 (E2.5): `curve_distance` against brute force, on every curve kind, at coordinates of 0, 1e7
//! and 1e9.
//!
//! The brute force samples the curve's own parameter range densely and takes the nearest sample. That gives
//! two sides to hold the exact answer between, and the bound is written here so a consumer's differential can
//! quote it:
//!
//! * upper: `exact <= brute + slack`. The exact distance can only be smaller than the nearest sample, up to
//!   the rounding of the coordinates, which is `slack`.
//! * lower: `exact >= brute - speed * h / 2 - slack`. The true nearest point is within half a step `h` of a
//!   sample, and the curve moves at most `speed` per unit of parameter, so no sample is farther from it than
//!   that. `speed` is the largest one-sided derivative norm found at the samples and their midpoints, times
//!   1.25.
//!
//! `slack` is four times the policy's geometric tolerance (NP-04) at the feature size and the magnitude of
//! the coordinates, so it grows with the unit in the last place at 1e9 and not with a literal of mine.
#![allow(missing_docs)]

use pvec::{Curve, Point2, Side, curve_distance};
use pvec_geometry::{
    BSpline, Bezier, Circle, Composite, Curve2d, Ellipse, Line, Placement2, Polyline, RationalBSpline,
    Trimmed, Vector2,
};
use pvec_numeric::Policy;

const SAMPLES: usize = 8192;
const SIZE: f64 = 100.0;

fn pt(ox: f64, x: f64, y: f64) -> Point2 {
    Point2 { x: ox + x, y: ox + y }
}

fn placement(ox: f64, x: f64, y: f64, angle: f64) -> Placement2 {
    Placement2::new(pt(ox, x, y), Vector2::new(angle.cos(), angle.sin())).unwrap()
}

fn segment(a: Point2, b: Point2) -> Curve {
    let len = (b.x - a.x).hypot(b.y - a.y);
    let line = Line::new(a, Vector2::new(b.x - a.x, b.y - a.y)).unwrap();
    Curve::Trimmed(Trimmed::new(Curve::Line(line), 0.0, len, true).unwrap())
}

/// One curve of every kind, about `SIZE` across, translated by `(ox, ox)`.
fn corpus(ox: f64) -> Vec<(&'static str, Curve)> {
    let p = |x, y| pt(ox, x, y);
    let arc = Curve::Trimmed(Trimmed::from_bulge(p(0.0, 0.0), p(60.0, 20.0), 0.5).unwrap());
    let arc_back = Curve::Trimmed(Trimmed::from_bulge(p(60.0, 50.0), p(10.0, 70.0), -0.3).unwrap());
    vec![
        ("segment", segment(p(0.0, 0.0), p(90.0, 40.0))),
        ("circle", Curve::Circle(Circle::new(placement(ox, 40.0, 30.0, 0.0), 35.0).unwrap())),
        ("arc", arc),
        ("ellipse", Curve::Ellipse(Ellipse::new(placement(ox, 50.0, 30.0, 0.6), 45.0, 12.0).unwrap())),
        (
            "polyline",
            Curve::Polyline(
                Polyline::new(vec![p(0.0, 0.0), p(80.0, 10.0), p(70.0, 60.0), p(20.0, 50.0), p(5.0, 90.0)])
                    .unwrap(),
            ),
        ),
        (
            "bezier",
            Curve::Bezier(
                Bezier::new(vec![p(0.0, 0.0), p(30.0, 90.0), p(70.0, -40.0), p(100.0, 50.0)]).unwrap(),
            ),
        ),
        (
            "bspline",
            Curve::BSpline(
                BSpline::new(
                    2,
                    vec![p(0.0, 0.0), p(20.0, 80.0), p(60.0, 10.0), p(100.0, 70.0)],
                    vec![0.0, 0.0, 0.0, 1.0, 2.0, 2.0, 2.0],
                )
                .unwrap(),
            ),
        ),
        (
            "rational_bspline",
            Curve::RationalBSpline(
                RationalBSpline::new(
                    2,
                    vec![p(0.0, 0.0), p(50.0, 100.0), p(100.0, 0.0)],
                    vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
                    vec![1.0, 0.5, 1.0],
                )
                .unwrap(),
            ),
        ),
        (
            "composite",
            Curve::Composite(
                Composite::new(vec![
                    Curve::Trimmed(Trimmed::from_bulge(p(0.0, 0.0), p(40.0, 10.0), 0.4).unwrap()),
                    segment(p(40.0, 10.0), p(80.0, 50.0)),
                    Curve::Trimmed(Trimmed::from_bulge(p(80.0, 50.0), p(30.0, 80.0), -0.3).unwrap()),
                ])
                .unwrap(),
            ),
        ),
        ("arc_back", arc_back),
    ]
}

/// The nearest sample distance, the sample step and the speed bound of `curve`.
fn brute(curve: &Curve, q: Point2) -> (f64, f64) {
    let dom = curve.domain();
    let (lo, hi) = (dom.lo(), dom.hi());
    let h = (hi - lo) / SAMPLES as f64;
    let (mut best, mut speed) = (f64::INFINITY, 0.0f64);
    for i in 0..=2 * SAMPLES {
        let t = lo + (hi - lo) * i as f64 / (2 * SAMPLES) as f64;
        if i % 2 == 0 {
            let c = curve.eval(t).unwrap();
            best = best.min((c.x - q.x).hypot(c.y - q.y));
        }
        for side in [Side::Left, Side::Right] {
            if let Ok(d) = curve.derivative(t, 1, side) {
                speed = speed.max(d.x.hypot(d.y));
            }
        }
    }
    (best, 1.25 * speed * h / 2.0)
}

fn check(fails: &mut Vec<String>, name: &str, ox: f64, curve: &Curve, q: Point2, slack: f64) {
    let Some(exact) = curve_distance(curve, q.x, q.y) else {
        fails.push(format!("{name} at {ox}: no distance"));
        return;
    };
    let (brute, lower) = brute(curve, q);
    if exact > brute + slack {
        fails.push(format!("{name} at {ox}, q {q:?}: exact {exact} above brute {brute} + {slack}"));
    }
    if exact < brute - lower - slack {
        fails.push(format!("{name} at {ox}, q {q:?}: exact {exact} below brute {brute} - {lower} - {slack}"));
    }
}

fn run(ox: f64) {
    let slack = 4.0 * Policy::V1.tol(SIZE, ox + SIZE);
    let mut fails = Vec::new();
    // fixed offsets from the shape, spread on every side and at several ranges
    let offsets: [(f64, f64); 9] = [
        (50.0, 30.0),
        (-30.0, -60.0),
        (140.0, 20.0),
        (20.0, 150.0),
        (-90.0, 40.0),
        (33.3, -7.7),
        (71.0, 64.0),
        (5.0, 5.0),
        (400.0, -250.0),
    ];
    for (name, curve) in corpus(ox) {
        for (dx, dy) in offsets {
            check(&mut fails, name, ox, &curve, pt(ox, dx, dy), slack);
        }
        // a query on the curve is at distance zero, to within the slack
        let dom = curve.domain();
        for k in 0..=8 {
            let t = dom.lo() + (dom.hi() - dom.lo()) * f64::from(k) / 8.0;
            let on = curve.eval(t).unwrap();
            let d = curve_distance(&curve, on.x, on.y).unwrap();
            if d > slack {
                fails.push(format!("{name} at {ox}: a point of the curve is {d} away (slack {slack})"));
            }
        }
    }
    assert!(fails.is_empty(), "{} failures:\n{}", fails.len(), fails.join("\n"));
}

#[test]
fn issue_340_distance_matches_brute_force_at_the_origin() {
    run(0.0);
}

#[test]
fn issue_340_distance_matches_brute_force_at_1e7() {
    run(10_000_000.0);
}

#[test]
fn issue_340_distance_matches_brute_force_at_1e9() {
    run(1_000_000_000.0);
}
