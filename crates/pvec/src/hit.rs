//! Exact nearest-point queries on curves (issue P7.5), with no tessellation anywhere.
//!
//! A curve is split into pieces. Lines, polyline segments and circular arcs have a closed form. Every
//! other piece (an ellipse, a Bezier curve, one knot span of a B-spline or a rational B-spline) is
//! refined adaptively: an interval `[a, b]` of speed bound `L` whose midpoint is `d` away from the query
//! point cannot hold a point nearer than `d - L (b - a) / 2`, so it is dropped when that is no better than
//! the best distance found, and split otherwise. The speed bound comes from the control points (the
//! derivative of a B-spline is a B-spline on the differences), so the pruning is a proof and not a
//! sampling guess. A Newton step on `(C(t) - p) . C'(t)` then polishes the parameter.

use pvec_geometry::{Curve, Curve2d, Placement2, Point2, Side};
use pvec_numeric::{HIT_BUDGET, HIT_MAX_LEAVES, Policy};

/// The nearest point of a curve: its distance and its parameter under the curve's own domain.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Nearest {
    pub(crate) distance: f64,
    pub(crate) param: f64,
}

/// Maps a piece's own parameter to the entity curve's parameter: `top = offset + scale * own`.
#[derive(Clone, Copy)]
struct Map {
    offset: f64,
    scale: f64,
}

impl Map {
    const IDENTITY: Map = Map { offset: 0.0, scale: 1.0 };
    fn apply(self, t: f64) -> f64 {
        self.offset + self.scale * t
    }
    /// `self` after `inner`.
    fn after(self, inner: Map) -> Map {
        Map { offset: self.offset + self.scale * inner.offset, scale: self.scale * inner.scale }
    }
}

enum Piece<'a> {
    /// The straight segment `a..b`, own parameter `s0..s1`.
    Segment { a: Point2, b: Point2, s0: f64, s1: f64, map: Map },
    /// The arc `lo..hi` of a circle (own parameter is the angle).
    Arc { frame: &'a Placement2, radius: f64, lo: f64, hi: f64, map: Map },
    /// Anything refined adaptively.
    Smooth { curve: &'a Curve, lo: f64, hi: f64, speed: f64, map: Map },
}

fn dist(a: Point2, b: Point2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// Appends the pieces of `curve` restricted to its own parameter range `range` (its whole domain when
/// `None`).
fn pieces<'a>(curve: &'a Curve, range: Option<(f64, f64)>, map: Map, out: &mut Vec<Piece<'a>>) {
    let (dlo, dhi) = (curve.domain().lo(), curve.domain().hi());
    let (lo, hi) = range.map_or((dlo, dhi), |(a, b)| (a.max(dlo), b.min(dhi)));
    match curve {
        Curve::Line(l) => {
            let (o, d) = (l.origin(), l.direction());
            let at = |s: f64| Point2::new(o.x + s * d.x, o.y + s * d.y);
            out.push(Piece::Segment { a: at(lo), b: at(hi), s0: lo, s1: hi, map });
        }
        Curve::Circle(c) => {
            out.push(Piece::Arc { frame: c.placement(), radius: c.radius(), lo, hi, map });
        }
        Curve::Ellipse(e) => {
            let speed = e.semi_axis_1().max(e.semi_axis_2());
            out.push(Piece::Smooth { curve, lo, hi, speed, map });
        }
        Curve::Polyline(p) => {
            for (i, w) in p.vertices().windows(2).enumerate() {
                let s0 = i as f64;
                out.push(Piece::Segment { a: w[0], b: w[1], s0, s1: s0 + 1.0, map });
            }
        }
        Curve::Trimmed(t) => {
            let tr = t.trim();
            let inner = if tr.reversed {
                Map { offset: tr.start + tr.span, scale: -1.0 }
            } else {
                Map { offset: -tr.start, scale: 1.0 }
            };
            // `inner` takes the basis parameter to the trimmed parameter; the entity map sees that one.
            pieces(t.basis(), Some((tr.start, tr.start + tr.span)), map.after(inner), out);
        }
        Curve::Composite(c) => {
            for (k, seg) in c.segments().iter().enumerate() {
                let d = seg.domain();
                let w = d.width();
                // composite parameter u = k + (s - lo) / w
                let inner = Map { offset: k as f64 - d.lo() / w, scale: 1.0 / w };
                pieces(seg, None, map.after(inner), out);
            }
        }
        Curve::Bezier(b) => {
            let cps = b.control_points();
            let speed = b.degree() as f64 * cps.windows(2).map(|w| dist(w[0], w[1])).fold(0.0, f64::max);
            out.push(Piece::Smooth { curve, lo, hi, speed, map });
        }
        Curve::BSpline(s) => {
            spans(curve, s.degree(), s.knots(), s.control_points(), None, (lo, hi), map, out)
        }
        Curve::RationalBSpline(s) => {
            spans(curve, s.degree(), s.knots(), s.control_points(), Some(s.weights()), (lo, hi), map, out);
        }
        // The curve enum is non-exhaustive; a kind added later has no hit test until it gets one, and
        // is then never picked rather than picked wrongly.
        _ => {}
    }
}

/// One `Smooth` piece per non-empty knot span, each with the speed bound of its own control points.
#[allow(clippy::too_many_arguments)]
fn spans<'a>(
    curve: &'a Curve,
    p: usize,
    knots: &[f64],
    cps: &[Point2],
    weights: Option<&[f64]>,
    (lo, hi): (f64, f64),
    map: Map,
    out: &mut Vec<Piece<'a>>,
) {
    for k in p..cps.len() {
        let (a, b) = (knots[k].max(lo), knots[k + 1].min(hi));
        if knots[k] >= knots[k + 1] || a >= b {
            continue;
        }
        // The derivative control points of the span: i = k-p ..= k-1, over knot gaps U[i+p+1] - U[i+1].
        // Rational bound: measured from the span's first control point, so a drawing far from the origin gets the
        // same bound as the same drawing at the origin (the derivative of a curve does not depend on where it is).
        let r = cps[k - p];
        let (mut dp, mut dw, mut wmin, mut pmax) = (0.0f64, 0.0f64, f64::INFINITY, 0.0f64);
        for i in (k - p)..k {
            let gap = knots[i + p + 1] - knots[i + 1];
            if gap <= 0.0 {
                continue;
            }
            let f = p as f64 / gap;
            match weights {
                None => dp = dp.max(f * dist(cps[i], cps[i + 1])),
                Some(w) => {
                    let (dx, dy) = (
                        w[i + 1] * (cps[i + 1].x - r.x) - w[i] * (cps[i].x - r.x),
                        w[i + 1] * (cps[i + 1].y - r.y) - w[i] * (cps[i].y - r.y),
                    );
                    dp = dp.max(f * dx.hypot(dy));
                    dw = dw.max(f * (w[i + 1] - w[i]).abs());
                }
            }
        }
        let speed = match weights {
            None => dp,
            Some(w) => {
                for j in (k - p)..=k {
                    wmin = wmin.min(w[j]);
                    pmax = pmax.max((cps[j].x - r.x).hypot(cps[j].y - r.y));
                }
                (dp + pmax * dw) / wmin
            }
        };
        out.push(Piece::Smooth { curve, lo: a, hi: b, speed, map });
    }
}

struct Best {
    distance: f64,
    param: f64,
}

fn closest_on_segment(p: Point2, a: Point2, b: Point2) -> (f64, f64) {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    let u = if len2 > 0.0 { (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (dist(p, Point2::new(a.x + u * dx, a.y + u * dy)), u)
}

/// The nearest point of `curve` to `p` at or under `cutoff`, or `None` when nothing is that close.
/// `scale` is a length of the order of the curve's size, which sets the absolute accuracy.
pub(crate) fn nearest(curve: &Curve, p: Point2, cutoff: f64, scale: f64) -> Option<Nearest> {
    let mut all = Vec::new();
    pieces(curve, None, Map::IDENTITY, &mut all);
    // Newton squares the error of a leaf, so a leaf of the square root of the policy's relative tolerance
    // is polished to the policy tolerance itself.
    // The query's distance is measured from the middle of the curve's box, not from the origin: a drawing at
    // 1e9 would otherwise make the leaf as wide as the whole curve and Newton would settle on the wrong vertex.
    let centre = curve.bounds().map_or(Point2::new(0.0, 0.0), |b| {
        Point2::new(0.5 * (b.min().x + b.max().x), 0.5 * (b.min().y + b.max().y))
    });
    let leaf_eps = Policy::V1.rel.sqrt() * (scale + dist(p, centre));
    let mut best = Best { distance: cutoff, param: f64::NAN };
    let mut found = false;
    let mut budget = HIT_BUDGET;
    for piece in &all {
        match *piece {
            Piece::Segment { a, b, s0, s1, map } => {
                let (d, u) = closest_on_segment(p, a, b);
                if d <= best.distance && (!found || d < best.distance) {
                    best = Best { distance: d, param: map.apply(s0 + u * (s1 - s0)) };
                    found = true;
                }
            }
            Piece::Arc { frame, radius, lo, hi, map } => {
                let (d, s) = closest_on_arc(p, frame, radius, lo, hi);
                if d <= best.distance && (!found || d < best.distance) {
                    best = Best { distance: d, param: map.apply(s) };
                    found = true;
                }
            }
            Piece::Smooth { curve, lo, hi, speed, map } => {
                refine(curve, p, (lo, hi), speed, map, leaf_eps, &mut budget, &mut best, &mut found);
            }
        }
    }
    found.then_some(Nearest { distance: best.distance, param: best.param })
}

/// The exact distance from the point `(x, y)` to `curve`, with no tessellation and no feature needed.
///
/// The contract, which a consumer can rely on:
///
/// * Everything is `f64`, in and out, in the source space of the curve. Nothing is narrowed and no unit is
///   converted.
/// * The result is `None` exactly when the curve has no finite distance to offer: a curve kind added after this
///   release (it has no hit test yet, and is never picked rather than picked wrongly), or one that cannot be
///   measured, such as an unbounded line. Every bounded curve of this release gives `Some`.
/// * The accuracy is the numeric policy's geometric tolerance at the curve's own size and the magnitude of the
///   coordinates (`Policy::V1.tol`, NP-04). Ellipses and splines are refined by branch and bound that stops
///   at `sqrt(Policy::V1.rel)` of the curve size plus the query's distance from the middle of the curve's box, and spends at most
///   `HIT_BUDGET` midpoint evaluations and polishes at most `HIT_MAX_LEAVES` leaves per query. A piece that runs
///   out of budget returns the best distance found, never an error.
///
/// `docs/NUMERIC_POLICY.md` has the table of constants a consumer should read instead of keeping its own.
///
/// ```
/// use pvec::{Curve, Point2, curve_distance};
/// use pvec_geometry::Polyline;
/// use pvec_numeric::{HIT_BUDGET, HIT_MAX_LEAVES, Policy};
///
/// // the constants the contract names
/// let (abs, rel, ulp) = (Policy::V1.abs, Policy::V1.rel, Policy::V1.ulp);
/// assert!(abs > 0.0 && rel > abs && ulp > 0);
/// assert!(Policy::V1.tol(100.0, 1.0e9 + 0.0) >= f64::from(ulp) * pvec_numeric::ulp_of(1.0e9 + 0.0));
/// assert!(rel.sqrt() > rel);
/// assert!(HIT_MAX_LEAVES < HIT_BUDGET);
/// assert!(pvec_numeric::MAX_ABS_COORD > 1_000_000_000.0);
///
/// let line = Curve::Polyline(Polyline::new(vec![Point2 { x: 0.0, y: 0.0 }, Point2 { x: 10.0, y: 0.0 }]).unwrap());
/// assert_eq!(curve_distance(&line, 5.0, 3.0), Some(3.0));
/// ```
pub fn curve_distance(curve: &Curve, x: f64, y: f64) -> Option<f64> {
    let scale = curve.bounds().map_or(1.0, |b| b.diagonal());
    nearest(curve, Point2::new(x, y), f64::INFINITY, scale).map(|n| n.distance)
}

/// Whether `curve` meets the box `min..max` (touching counts). Segments are clipped exactly. An arc or a smooth
/// piece is refined by the same speed-bound proof as [`curve_distance`]: an interval whose midpoint is `g` from the box
/// cannot reach it when `g` exceeds the speed bound times the half width, and one that narrows below the policy
/// tolerance with the box still in reach counts as touching. A piece that spends the whole budget counts as touching
/// too, so a pick errs towards finding the entity. The units, the `f64` types and the policy constants are those of
/// [`curve_distance`]; the stop is `Policy::V1.rel` of the curve size plus the box diagonal.
pub fn curve_meets_box(curve: &Curve, min: [f64; 2], max: [f64; 2]) -> bool {
    let gap = |q: Point2| {
        (min[0] - q.x).max(0.0).max(q.x - max[0]).hypot((min[1] - q.y).max(0.0).max(q.y - max[1]))
    };
    let extent = (max[0] - min[0]).hypot(max[1] - min[1]);
    let eps = Policy::V1.rel * (curve.bounds().map_or(1.0, |b| b.diagonal()) + extent);
    let mut all = Vec::new();
    pieces(curve, None, Map::IDENTITY, &mut all);
    let mut budget = HIT_BUDGET;
    // refines one curved piece over `lo..hi` with the speed bound `speed`
    let mut curved = |eval: &dyn Fn(f64) -> Option<Point2>, lo: f64, hi: f64, speed: f64| {
        let mut stack = vec![(lo, hi)];
        while let Some((a, b)) = stack.pop() {
            if budget == 0 {
                return true;
            }
            budget -= 1;
            let m = 0.5 * (a + b);
            let Some(q) = eval(m) else { continue };
            let g = gap(q);
            if g == 0.0 {
                return true;
            }
            let half = 0.5 * (b - a);
            if g - speed * half > 0.0 {
                continue;
            }
            if speed * half <= eps || m <= a || m >= b {
                return true;
            }
            stack.push((a, m));
            stack.push((m, b));
        }
        false
    };
    all.iter().any(|piece| match *piece {
        Piece::Segment { a, b, .. } => {
            // Liang-Barsky: clip the parameter range [0, 1] against the four sides
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let (mut t0, mut t1) = (0.0f64, 1.0f64);
            for (p, q) in [(-dx, a.x - min[0]), (dx, max[0] - a.x), (-dy, a.y - min[1]), (dy, max[1] - a.y)] {
                if p == 0.0 {
                    if q < 0.0 {
                        return false;
                    }
                } else if p < 0.0 {
                    t0 = t0.max(q / p);
                } else {
                    t1 = t1.min(q / p);
                }
            }
            t0 <= t1
        }
        Piece::Arc { frame, radius, lo, hi, .. } => {
            let (o, x, y) = (frame.origin(), frame.x_axis(), frame.y_axis());
            let at = move |s: f64| {
                let (sn, cs) = s.sin_cos();
                Some(Point2::new(o.x + radius * (cs * x.x + sn * y.x), o.y + radius * (cs * x.y + sn * y.y)))
            };
            curved(&at, lo, hi, radius)
        }
        Piece::Smooth { curve, lo, hi, speed, .. } => curved(&|t| curve.eval(t).ok(), lo, hi, speed),
    })
}

fn closest_on_arc(p: Point2, f: &Placement2, r: f64, lo: f64, hi: f64) -> (f64, f64) {
    use core::f64::consts::TAU;
    let (o, x, y) = (f.origin(), f.x_axis(), f.y_axis());
    let (vx, vy) = (p.x - o.x, p.y - o.y);
    let (lx, ly) = (vx * x.x + vy * x.y, vx * y.x + vy * y.y);
    let rho = lx.hypot(ly);
    let at = |s: f64| {
        let (sn, cs) = s.sin_cos();
        Point2::new(o.x + r * (cs * x.x + sn * y.x), o.y + r * (cs * x.y + sn * y.y))
    };
    if rho == 0.0 {
        return (r, lo);
    }
    let offset = (ly.atan2(lx) - lo).rem_euclid(TAU);
    if offset <= hi - lo {
        return ((rho - r).abs(), lo + offset);
    }
    let (d0, d1) = (dist(p, at(lo)), dist(p, at(hi)));
    if d0 <= d1 { (d0, lo) } else { (d1, hi) }
}

/// Branch and bound over `[lo, hi]` of one smooth piece.
///
/// An interval is dropped when its lower bound `d - speed * half` cannot beat the best distance. One whose
/// bound is already within `leaf_eps` is not split further (near a smooth minimum the linear bound would
/// keep splitting without end) but kept as a leaf. The leaves that can still win are then polished by
/// Newton steps, which converge in a few evaluations because a leaf is tiny.
#[allow(clippy::too_many_arguments)]
fn refine(
    curve: &Curve,
    p: Point2,
    (lo, hi): (f64, f64),
    speed: f64,
    map: Map,
    leaf_eps: f64,
    budget: &mut usize,
    best: &mut Best,
    found: &mut bool,
) {
    // The ends of the piece first: a nearest point at an end (a far query point) is not a smooth minimum, so no
    // Newton step reaches it and a leaf midpoint would stop short by the leaf width.
    for t in [lo, hi] {
        if let Ok(q) = curve.eval(t) {
            let d = dist(p, q);
            if d <= best.distance && (!*found || d < best.distance) {
                *best = Best { distance: d, param: map.apply(t) };
                *found = true;
            }
        }
    }
    // (lower bound, interval start, interval end, midpoint, midpoint distance)
    let mut leaves: Vec<(f64, f64, f64, f64, f64)> = Vec::new();
    let mut stack = vec![(lo, hi)];
    while let Some((a, b)) = stack.pop() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let m = 0.5 * (a + b);
        let Ok(q) = curve.eval(m) else { continue };
        let d = dist(p, q);
        if d <= best.distance && (!*found || d < best.distance) {
            *best = Best { distance: d, param: map.apply(m) };
            *found = true;
        }
        let half = 0.5 * (b - a);
        let lower = d - speed * half;
        if lower >= best.distance {
            continue;
        }
        if speed * half <= leaf_eps || m <= a || m >= b {
            leaves.push((lower, a, b, m, d));
            continue;
        }
        stack.push((a, m));
        stack.push((m, b));
    }
    leaves.sort_by(|x, y| x.0.total_cmp(&y.0));
    for &(lower, a, b, m, d) in leaves.iter().take(HIT_MAX_LEAVES) {
        if lower >= best.distance {
            break;
        }
        let (t, nd) = polish(curve, p, m, a, b, d);
        if nd < best.distance || (!*found && nd <= best.distance) {
            *best = Best { distance: nd, param: map.apply(t) };
            *found = true;
        }
    }
}

/// A few Newton steps on `(C(t) - p) . C'(t) = 0`, kept inside `[lo, hi]` and only accepted when the
/// distance goes down.
fn polish(curve: &Curve, p: Point2, mut t: f64, lo: f64, hi: f64, mut d: f64) -> (f64, f64) {
    for _ in 0..8 {
        let (Ok(c), Ok(d1), Ok(d2)) =
            (curve.eval(t), curve.derivative(t, 1, Side::Both), curve.derivative(t, 2, Side::Both))
        else {
            break;
        };
        let (rx, ry) = (c.x - p.x, c.y - p.y);
        let g = rx * d1.x + ry * d1.y;
        let h = d1.x * d1.x + d1.y * d1.y + rx * d2.x + ry * d2.y;
        if h <= 0.0 || !g.is_finite() {
            break;
        }
        let next = (t - g / h).clamp(lo, hi);
        let Ok(q) = curve.eval(next) else { break };
        let nd = dist(p, q);
        if nd < d {
            t = next;
            d = nd;
        } else {
            break;
        }
    }
    (t, d)
}

/// The nearest point of the polyline `pts` (a Tier 0 preview) to `p`, at or under `cutoff`.
pub(crate) fn nearest_on_polyline(pts: &[[f64; 2]], p: Point2, cutoff: f64) -> Option<f64> {
    let q = |i: usize| Point2::new(pts[i][0], pts[i][1]);
    let d = if pts.len() == 1 {
        dist(p, q(0))
    } else {
        (0..pts.len() - 1).map(|i| closest_on_segment(p, q(i), q(i + 1)).0).fold(f64::INFINITY, f64::min)
    };
    (d <= cutoff).then_some(d)
}
