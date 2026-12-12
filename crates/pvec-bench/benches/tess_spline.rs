//! Issue #338 (E2.3), the timing check owed to #245 and #248: one spline of 10,000 control points, tessellated at one pixel of
//! a 1920 pixel view, by `tessellate` (fresh scratch and vector each call) and by `tessellate_into` (scratch and buffer kept).
//!
//!   cargo bench -p pvec-bench --bench tess_spline -- PLATFORM HOST     one CSV row per curve
//!
//! Median of 7 timings, each lasting at least 200 ms, in milliseconds a call. It is a MERCURY job (pvec-e23-spline).
#![allow(missing_docs)]

use pvec::{Curve, TessScratch, Tessellate, TessellationContext, Transform2};
use pvec_geometry::{BSpline, Point2, RationalBSpline};
use std::hint::black_box;
use std::time::Instant;

fn spline(controls: usize, degree: usize, rational: bool) -> Curve {
    let points: Vec<Point2> = (0..controls)
        .map(|i| Point2 { x: i as f64 * 5.0, y: if i % 3 == 0 { 0.0 } else { 60.0 - 7.0 * (i % 4) as f64 } })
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

fn median_ms(mut f: impl FnMut()) -> f64 {
    let mut runs: Vec<f64> = (0..7)
        .map(|_| {
            let (mut reps, start) = (0u32, Instant::now());
            while start.elapsed().as_millis() < 200 {
                f();
                reps += 1;
            }
            start.elapsed().as_secs_f64() * 1e3 / f64::from(reps)
        })
        .collect();
    runs.sort_by(f64::total_cmp);
    runs[3]
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (platform, host) =
        (a.get(1).map_or("unknown", String::as_str), a.get(2).map_or("unknown", String::as_str));
    println!("curve,platform,host,controls,vertices,tessellate_ms,tessellate_into_ms,into_over_tessellate");
    let ctx = TessellationContext {
        source_to_map: Transform2::IDENTITY,
        // 10,000 controls 5 units apart span 50,000 units: 1920 pixels across.
        map_to_screen: Transform2::scale(1920.0 / 50_000.0, 1920.0 / 50_000.0).unwrap(),
        pixel_ratio: 1.0,
        max_screen_error_px: 1.0,
        max_world_error: f64::INFINITY,
        max_segments: 1 << 20,
    };
    for (name, degree, rational) in [("cubic", 3, false), ("degree7", 7, false), ("rational-cubic", 3, true)]
    {
        let curve = spline(10_000, degree, rational);
        let vertices = curve.tessellate(&ctx).unwrap().vertices.len();
        let fresh = median_ms(|| {
            black_box(curve.tessellate(&ctx).unwrap());
        });
        let (mut scratch, mut out) = (TessScratch::default(), Vec::new());
        let kept = median_ms(|| {
            out.clear();
            black_box(curve.tessellate_into(&ctx, &mut scratch, &mut out).unwrap());
        });
        println!("{name},{platform},{host},10000,{vertices},{fresh:.4},{kept:.4},{:.3}", kept / fresh);
    }
}

[exited with code 0]
