//! Fixtures of issue #338 (E2.3), shared by the parity test and the golden test.
#![allow(dead_code)]

use pvec::{Curve, PvecError, Tessellation, TessellationContext, Transform2};
use pvec_geometry::{
    BSpline, Bezier, Circle, Composite, Ellipse, Line, Placement2, Point2, Polyline, RationalBSpline,
    Trimmed, Vector2,
};

pub fn p(x: f64, y: f64) -> Point2 {
    Point2 { x, y }
}

pub fn frame(x: f64, y: f64) -> Placement2 {
    Placement2::new(p(x, y), Vector2::new(1.0, 0.0)).unwrap()
}

pub fn bspline(points: &[(f64, f64)], degree: usize) -> BSpline {
    let inner = points.len() - degree - 1;
    let mut knots = vec![0.0; degree + 1];
    knots.extend((1..=inner).map(|i| i as f64 / (inner + 1) as f64));
    knots.extend(vec![1.0; degree + 1]);
    BSpline::new(degree, points.iter().map(|(x, y)| p(*x, *y)).collect(), knots).unwrap()
}

pub fn zigzag(controls: usize) -> Curve {
    let points: Vec<Point2> =
        (0..controls).map(|i| p(i as f64 * 3.0, if i % 2 == 0 { 0.0 } else { 40.0 })).collect();
    let spans = controls - 3;
    let mut knots = vec![0.0; 4];
    knots.extend((1..spans).map(|i| i as f64 / spans as f64));
    knots.extend([1.0; 4]);
    Curve::BSpline(BSpline::new(3, points, knots).unwrap())
}

pub fn rational() -> Curve {
    let controls = 30;
    let points: Vec<Point2> = (0..controls)
        .map(|i| p(i as f64 * 7.0, if i % 3 == 0 { 0.0 } else { 90.0 - 11.0 * (i % 5) as f64 }))
        .collect();
    let weights: Vec<f64> = (0..controls).map(|i| 0.6 + 0.2 * (i % 7) as f64).collect();
    let spans = controls - 7;
    let mut knots = vec![0.0; 8];
    knots.extend((1..spans).map(|i| i as f64 / spans as f64));
    knots.extend([1.0; 8]);
    Curve::RationalBSpline(RationalBSpline::new(7, points, knots, weights).unwrap())
}

/// Every kind the tessellator treats differently, with the shapes that need real subdivision.
pub fn curves() -> Vec<(&'static str, Curve)> {
    let circle = Curve::Circle(Circle::new(frame(5.0, 5.0), 500.0).unwrap());
    let line = Line::new(p(0.0, 0.0), Vector2::new(3.0, 1.0)).unwrap();
    let quarter = RationalBSpline::new(
        2,
        vec![p(100.0, 0.0), p(100.0, 100.0), p(0.0, 100.0)],
        vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        vec![1.0, std::f64::consts::FRAC_1_SQRT_2, 1.0],
    )
    .unwrap();
    vec![
        ("trimmed line", Curve::Trimmed(Trimmed::new(Curve::Line(line), 0.0, 10.0, true).unwrap())),
        (
            "polyline",
            Curve::Polyline(Polyline::new(vec![p(0.0, 0.0), p(3.0, 4.0), p(6.0, 0.5), p(9.0, 7.0)]).unwrap()),
        ),
        ("circle", circle.clone()),
        ("ellipse", Curve::Ellipse(Ellipse::new(frame(5.0, 5.0), 600.0, 200.0).unwrap())),
        ("trimmed conic", Curve::trimmed_conic(circle.clone(), 0.3, 4.0, true).unwrap()),
        ("trimmed conic reversed", Curve::trimmed_conic(circle, 0.3, 4.0, false).unwrap()),
        (
            "bezier",
            Curve::Bezier(
                Bezier::new(vec![p(0.0, 0.0), p(900.0, 1200.0), p(-300.0, 1200.0), p(600.0, 0.0)]).unwrap(),
            ),
        ),
        (
            "bspline",
            Curve::BSpline(bspline(
                &[(0.0, 0.0), (100.0, 500.0), (300.0, 700.0), (500.0, 100.0), (800.0, 600.0), (1000.0, 0.0)],
                3,
            )),
        ),
        ("big bspline", zigzag(400)),
        ("rational quarter", Curve::RationalBSpline(quarter)),
        ("rational degree 7", rational()),
        (
            "composite",
            Curve::Composite(
                Composite::new(vec![
                    Curve::Bezier(
                        Bezier::new(vec![p(0.0, 0.0), p(100.0, 300.0), p(200.0, 300.0), p(300.0, 0.0)])
                            .unwrap(),
                    ),
                    Curve::BSpline(bspline(
                        &[(300.0, 0.0), (400.0, -300.0), (600.0, -200.0), (800.0, 100.0), (900.0, 0.0)],
                        3,
                    )),
                    Curve::Polyline(
                        Polyline::new(vec![p(900.0, 0.0), p(950.0, 50.0), p(1000.0, 0.0)]).unwrap(),
                    ),
                ])
                .unwrap(),
            ),
        ),
    ]
}

pub fn contexts() -> Vec<TessellationContext> {
    let base = TessellationContext {
        source_to_map: Transform2::IDENTITY,
        map_to_screen: Transform2::IDENTITY,
        pixel_ratio: 1.0,
        max_screen_error_px: 0.25,
        max_world_error: f64::INFINITY,
        max_segments: 1 << 16,
    };
    vec![
        base,
        TessellationContext { max_screen_error_px: 0.01, ..base },
        TessellationContext { pixel_ratio: 2.0, max_screen_error_px: 0.5, max_world_error: 0.5, ..base },
        TessellationContext { map_to_screen: Transform2::scale(0.05, 0.05).unwrap(), ..base },
        // too few segments to hold the budget, and too few to hold the breaks
        TessellationContext { max_segments: 6, ..base },
        TessellationContext { max_segments: 1, ..base },
        // refused before any work
        TessellationContext { max_segments: 0, ..base },
        TessellationContext { max_screen_error_px: 0.0, ..base },
        TessellationContext { pixel_ratio: f64::NAN, ..base },
    ]
}

pub fn bits(v: &[[f64; 2]]) -> Vec<[u64; 2]> {
    v.iter().map(|q| [q[0].to_bits(), q[1].to_bits()]).collect()
}

/// FNV-1a over everything a tessellation claims (the vertex bits and the two errors), or over the error it gave.
pub fn digest(r: &Result<Tessellation, PvecError>) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    match r {
        Ok(t) => {
            eat(&(t.vertices.len() as u64).to_le_bytes());
            for v in &t.vertices {
                eat(&v[0].to_bits().to_le_bytes());
                eat(&v[1].to_bits().to_le_bytes());
            }
            eat(&t.achieved_screen_error_px.to_bits().to_le_bytes());
            eat(&t.achieved_world_error.to_bits().to_le_bytes());
        }
        Err(e) => eat(format!("{e:?}").as_bytes()),
    }
    h
}
