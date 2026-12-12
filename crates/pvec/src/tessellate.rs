use crate::{Curve, CurveEval, PvecError, Transform2};
use pvec_geometry::{Curve2d, GeometryError, Point2};

/// What a tessellation claims to be. There is one value: a tessellation is an approximation for
/// display, never the curve itself. A type with a second value would let a consumer present a polyline
/// as exact geometry, so this one is closed on purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conformance {
    /// Within the stated budget on screen, for drawing. Not mathematically exact.
    DisplayFidelity,
}

/// The whole transform chain and the budget a tessellation is held to.
///
/// A point `p` of the curve is at `map_to_screen(source_to_map(p))` on screen, in CSS pixels, and
/// `pixel_ratio` device pixels make one CSS pixel. The deviation of the polyline from the exact curve is
/// measured after the chain, on screen, so a coordinate offset of 10^6 in the source costs nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TessellationContext {
    /// Source space to map (world) space.
    pub source_to_map: Transform2,
    /// Map space to screen space, in CSS pixels.
    pub map_to_screen: Transform2,
    /// Device pixels per CSS pixel. Positive.
    pub pixel_ratio: f64,
    /// The largest deviation allowed on screen, in device pixels. Positive.
    pub max_screen_error_px: f64,
    /// The largest deviation allowed in map units. Positive; `f64::INFINITY` means no world budget.
    pub max_world_error: f64,
    /// The most segments the result may have. At least 1.
    pub max_segments: usize,
}

/// A polyline standing in for a curve, for display.
#[derive(Clone, Debug, PartialEq)]
pub struct Tessellation {
    /// The vertices, in source space, in curve order. Break points of the curve are vertices.
    pub vertices: Vec<[f64; 2]>,
    /// The largest deviation found on screen, in device pixels.
    pub achieved_screen_error_px: f64,
    /// The largest deviation found in map units.
    pub achieved_world_error: f64,
    /// Always [`Conformance::DisplayFidelity`].
    pub conformance: Conformance,
}

/// What one tessellation claims, without the vertices: the count it appended and the two errors it found.
/// Grouping: the four values vary together per call, and [`Tessellation`] is this plus the vector.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TessellationReport {
    /// The number of vertices this call appended to the caller's buffer.
    pub vertices: usize,
    /// The largest deviation found on screen, in device pixels.
    pub achieved_screen_error_px: f64,
    /// The largest deviation found in map units.
    pub achieved_world_error: f64,
    /// Always [`Conformance::DisplayFidelity`].
    pub conformance: Conformance,
}

/// Working memory of the tessellator: break parameters, the spans still to measure and the Bezier control
/// points of spline spans. A call clears it on the way in and on the way out, whatever the outcome, and never
/// gives its capacity back, so one scratch serves any number of curves and the second pass allocates nothing.
/// Invariant: it is empty between calls.
#[derive(Default, Debug)]
pub struct TessScratch {
    cuts: Vec<f64>,
    points: Vec<[f64; 2]>,
    stack: Vec<Span>,
    /// The Bezier control points of the spans that have them, `degree + 1` to a slot.
    ctrl: Vec<[f64; 3]>,
    /// Slots of `ctrl` that no span holds any more.
    free: Vec<usize>,
    row: Vec<[f64; 3]>,
}

impl TessScratch {
    /// Whether nothing is held: true before the first call and after every call.
    pub fn is_empty(&self) -> bool {
        self.cuts.is_empty()
            && self.points.is_empty()
            && self.stack.is_empty()
            && self.ctrl.is_empty()
            && self.free.is_empty()
            && self.row.is_empty()
    }

    fn clear(&mut self) {
        self.cuts.clear();
        self.points.clear();
        self.stack.clear();
        self.ctrl.clear();
        self.free.clear();
        self.row.clear();
    }
}

/// Adaptive tessellation of a curve under an explicit error budget.
pub trait Tessellate {
    /// Splits the curve into segments until the deviation is inside the budget of `ctx`, at the knots
    /// and continuity breaks first. A budget that `ctx.max_segments` cannot reach is refused with
    /// [`PvecError::ErrorBudgetUnmet`], never quietly exceeded.
    fn tessellate(&self, ctx: &TessellationContext) -> Result<Tessellation, PvecError>;

    /// As [`Tessellate::tessellate`], appending the vertices to `out` (in source space) and working in
    /// `scratch`, so a caller that keeps both allocates nothing after the first calls. On an error `out` is cut
    /// back to the length it had at entry and `scratch` is empty. The default body calls `tessellate` and
    /// copies, so an implementation that only knows the old method keeps compiling.
    fn tessellate_into(
        &self,
        ctx: &TessellationContext,
        scratch: &mut TessScratch,
        out: &mut Vec<[f64; 2]>,
    ) -> Result<TessellationReport, PvecError> {
        let _ = scratch;
        let t = self.tessellate(ctx)?;
        out.extend_from_slice(&t.vertices);
        Ok(TessellationReport {
            vertices: t.vertices.len(),
            achieved_screen_error_px: t.achieved_screen_error_px,
            achieved_world_error: t.achieved_world_error,
            conformance: t.conformance,
        })
    }
}

/// The sampling margin: the deviation of a segment is found at seven interior points, and the claimed
/// bound is that measure times this, so a curve that bulges between two samples is still inside it.
const MARGIN: f64 = 1.05;

/// Where a curve is not smooth, as parameters strictly inside its domain: the interior knots of a
/// spline, the vertices of a polyline, the joints of a composite and whichever of those a trim keeps.
/// Appended to `out` in ascending order without duplicates (what was in `out` before is left alone).
fn breaks_into(curve: &Curve, out: &mut Vec<f64>) {
    let base = out.len();
    match curve {
        Curve::Polyline(p) => out.extend((1..p.vertices().len() - 1).map(|i| i as f64)),
        Curve::BSpline(b) => out.extend_from_slice(b.knots()),
        Curve::RationalBSpline(b) => out.extend_from_slice(b.knots()),
        Curve::Composite(c) => {
            for (k, seg) in c.segments().iter().enumerate() {
                let d = Curve2d::domain(seg);
                if k > 0 {
                    out.push(k as f64);
                }
                let from = out.len();
                breaks_into(seg, out);
                for u in &mut out[from..] {
                    *u = k as f64 + (*u - d.lo()) / d.width();
                }
            }
        }
        Curve::Trimmed(t) => {
            let trim = t.trim();
            let from = out.len();
            breaks_into(t.basis(), out);
            for b in &mut out[from..] {
                *b = if trim.reversed { trim.start + trim.span - *b } else { *b - trim.start };
            }
        }
        _ => {}
    }
    let d = Curve2d::domain(curve);
    let mut w = base;
    for r in base..out.len() {
        let t = out[r];
        if t > d.lo() && t < d.hi() {
            out[w] = t;
            w += 1;
        }
    }
    out.truncate(w);
    // equal under `total_cmp` means the same bits, so the unstable sort gives the stable one's result
    out[base..].sort_unstable_by(f64::total_cmp);
    let mut w = base;
    for r in base..out.len() {
        if w == base || out[r] != out[w - 1] {
            out[w] = out[r];
            w += 1;
        }
    }
    out.truncate(w);
}

/// One stretch of the curve between two parameters, with the exact points at its ends.
#[derive(Clone, Copy, Debug)]
struct Span {
    a: f64,
    b: f64,
    pa: [f64; 2],
    pb: [f64; 2],
    /// The exact points at `a + (b - a) * j / 8` for `j` in 1 to 7 that are already known: bit `j - 1` of
    /// `known_mask` says that `known[j - 1]` holds one. A half of a split span shares three of these with its
    /// parent, and the parent's middle is the split point itself.
    known: [[f64; 2]; 7],
    known_mask: u8,
    /// For a spline, the slot of `TessScratch::ctrl` that holds the Bezier control points (homogeneous:
    /// `[w x, w y, w]`) of the curve over `a` to `b`, which lie inside one knot interval. The curve is inside
    /// their hull, so a flat hull is a flat span, with no evaluation.
    ctrl: Option<usize>,
    /// For a spline, the knot interval the span lies in, whose `degree + 1` control points enclose the curve over it
    /// (a coarse test that costs nothing, made before the Bezier points are worked out).
    interval: Option<usize>,
}

/// A free slot of `ctrl`, `stride` points wide: a returned one if there is one, else a new one at the end.
/// Two callers (the first Bezier form of a span, and the right half of a split).
fn take_slot(ctrl: &mut Vec<[f64; 3]>, free: &mut Vec<usize>, stride: usize) -> usize {
    free.pop().unwrap_or_else(|| {
        let slot = ctrl.len() / stride;
        ctrl.resize(ctrl.len() + stride, [0.0; 3]);
        slot
    })
}

pub(crate) fn tessellate_with(
    curve: &Curve,
    ctx: &TessellationContext,
    split_at_breaks: bool,
    evals: &std::cell::Cell<usize>,
) -> Result<Tessellation, PvecError> {
    let mut vertices = Vec::new();
    let r =
        tessellate_into_with(curve, ctx, split_at_breaks, evals, &mut TessScratch::default(), &mut vertices)?;
    Ok(Tessellation {
        vertices,
        achieved_screen_error_px: r.achieved_screen_error_px,
        achieved_world_error: r.achieved_world_error,
        conformance: r.conformance,
    })
}

/// The one algorithm: `tessellate` is this with a fresh scratch and vector, `tessellate_into` with the caller's.
pub(crate) fn tessellate_into_with(
    curve: &Curve,
    ctx: &TessellationContext,
    split_at_breaks: bool,
    evals: &std::cell::Cell<usize>,
    scratch: &mut TessScratch,
    out: &mut Vec<[f64; 2]>,
) -> Result<TessellationReport, PvecError> {
    scratch.clear();
    let entry = out.len();
    let r = run(curve, ctx, split_at_breaks, evals, scratch, out);
    scratch.clear();
    match r {
        Ok(worst) => Ok(TessellationReport {
            vertices: out.len() - entry,
            achieved_screen_error_px: worst.0,
            achieved_world_error: worst.1,
            conformance: Conformance::DisplayFidelity,
        }),
        Err(e) => {
            out.truncate(entry);
            Err(e)
        }
    }
}

/// The worst deviation found, on screen in device pixels and in map units.
fn run(
    curve: &Curve,
    ctx: &TessellationContext,
    split_at_breaks: bool,
    evals: &std::cell::Cell<usize>,
    scratch: &mut TessScratch,
    out: &mut Vec<[f64; 2]>,
) -> Result<(f64, f64), PvecError> {
    let bad = |reason: &str| Err(PvecError::BadContext { reason: reason.to_string() });
    if ctx.max_screen_error_px.is_nan() || ctx.max_screen_error_px <= 0.0 {
        return bad("max_screen_error_px must be positive");
    }
    if ctx.max_world_error.is_nan() || ctx.max_world_error <= 0.0 {
        return bad("max_world_error must be positive");
    }
    if ctx.pixel_ratio.is_nan() || ctx.pixel_ratio <= 0.0 || ctx.pixel_ratio.is_infinite() {
        return bad("pixel_ratio must be positive and finite");
    }
    if ctx.max_segments == 0 {
        return bad("max_segments must be at least 1");
    }
    if matches!(curve, Curve::Line(_)) {
        return Err(crate::error::geometry(GeometryError::Unbounded));
    }
    let TessScratch { cuts, points, stack, ctrl, free, row } = scratch;
    let entry = out.len();
    let at = |t: f64| {
        evals.set(evals.get() + 1);
        curve.point_at(t)
    };
    let to_world = |q: [f64; 2]| ctx.source_to_map.apply_point(Point2 { x: q[0], y: q[1] });
    let to_device = |w: Point2| {
        let s = ctx.map_to_screen.apply_point(w);
        [s.x * ctx.pixel_ratio, s.y * ctx.pixel_ratio]
    };
    // The squared distance of a point from the chord (the segment `a` to `b`), so a maximum needs one square root at the end.
    let chord2 = |q: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = dx * dx + dy * dy;
        let t = if len2 == 0.0 {
            0.0
        } else {
            (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
        };
        let (ex, ey) = (q[0] - a[0] - t * dx, q[1] - a[1] - t * dy);
        ex * ex + ey * ey
    };
    // A spline over a stretch inside one of its knot intervals, as Bezier control points found by blossoming: the
    // point `j` of the Bezier form over `a` to `b` is the blossom at `d - j` copies of `a` and `j` copies of `b`.
    let spline = match curve {
        Curve::BSpline(b) if split_at_breaks => Some((b.degree(), b.control_points(), b.knots(), None)),
        Curve::RationalBSpline(b) if split_at_breaks => {
            Some((b.degree(), b.control_points(), b.knots(), Some(b.weights())))
        }
        _ => None,
    };
    // Control points of a spline span are `stride` to a slot.
    let stride = spline.map_or(1, |(d, ..)| d + 1);
    let interval = |a: f64, b: f64| -> Option<usize> {
        let (d, cps, knots, _) = spline?;
        let i = knots.partition_point(|&k| k <= a).checked_sub(1)?;
        (i >= d && i < cps.len() && b <= knots[i + 1]).then_some(i)
    };
    // The Bezier control points over `a` to `b` in a slot of their own, and its number.
    let bezier = |ctrl: &mut Vec<[f64; 3]>,
                  free: &mut Vec<usize>,
                  row: &mut Vec<[f64; 3]>,
                  i: usize,
                  a: f64,
                  b: f64| {
        let (d, cps, knots, ws) = spline?;
        let slot = take_slot(ctrl, free, stride);
        for j in 0..=d {
            row.clear();
            row.extend((i - d..=i).map(|k| {
                let w = ws.map_or(1.0, |w| w[k]);
                [w * cps[k].x, w * cps[k].y, w]
            }));
            for r in 1..=d {
                let x = if r <= d - j { a } else { b };
                for k in (i - d + r..=i).rev() {
                    let t = (x - knots[k]) / (knots[k + d + 1 - r] - knots[k]);
                    let (p, q) = (row[k - 1 - (i - d)], row[k - (i - d)]);
                    row[k - (i - d)] = [0, 1, 2].map(|m| (1.0 - t) * p[m] + t * q[m]);
                }
            }
            ctrl[slot * stride + j] = row[d];
        }
        row.clear();
        Some(slot)
    };
    // The farthest a set of points that enclose the curve over a span is from its chord, on screen in device pixels and
    // in map units. The curve is inside their hull and the distance to the chord is convex, so it is a bound.
    let spread = |s: &Span, pts: &mut dyn Iterator<Item = [f64; 2]>| -> (f64, f64) {
        let (wa, wb) = (to_world(s.pa), to_world(s.pb));
        let (da, db) = (to_device(wa), to_device(wb));
        let (px, world) = pts.fold((0.0f64, 0.0f64), |(px, world), p| {
            let q = to_world(p);
            (px.max(chord2(to_device(q), da, db)), world.max(chord2([q.x, q.y], [wa.x, wa.y], [wb.x, wb.y])))
        });
        (px.sqrt(), world.sqrt())
    };
    // The deviation of the chord of a span from the curve over it: on screen in device pixels, and in
    // map units, each times the sampling margin. A spline span is held to the farthest of its Bezier control points
    // instead (a bound, and nothing is evaluated), and a sampled span also returns its seven sample points,
    // so a split can hand them on instead of evaluating them again.
    type Measured = (f64, f64, Option<[[f64; 2]; 7]>);
    let measure = |s: &Span, held: Option<&[[f64; 3]]>| -> Result<Measured, PvecError> {
        let (wa, wb) = (to_world(s.pa), to_world(s.pb));
        let (da, db) = (to_device(wa), to_device(wb));
        let (mut px, mut world) = (0.0f64, 0.0f64);
        if let Some(held) = held {
            let (px, world) = spread(s, &mut held.iter().map(|c| [c[0] / c[2], c[1] / c[2]]));
            return Ok((px, world, None));
        }
        let mut samples = [[0.0f64; 2]; 7];
        for (i, slot) in samples.iter_mut().enumerate() {
            *slot = if (s.known_mask >> i) & 1 == 1 {
                s.known[i]
            } else {
                at(s.a + (s.b - s.a) * ((i + 1) as f64 / 8.0))?
            };
            let q = to_world(*slot);
            world = world.max(chord2([q.x, q.y], [wa.x, wa.y], [wb.x, wb.y]));
            px = px.max(chord2(to_device(q), da, db));
        }
        Ok((px.sqrt() * MARGIN, world.sqrt() * MARGIN, Some(samples)))
    };
    let within = |(px, world): (f64, f64)| px <= ctx.max_screen_error_px && world <= ctx.max_world_error;
    let unmet = |(px, world): (f64, f64)| {
        if px > ctx.max_screen_error_px {
            PvecError::ErrorBudgetUnmet { achieved: px, requested: ctx.max_screen_error_px }
        } else {
            PvecError::ErrorBudgetUnmet { achieved: world, requested: ctx.max_world_error }
        }
    };

    let d = Curve2d::domain(curve);
    cuts.push(d.lo());
    if split_at_breaks {
        breaks_into(curve, cuts);
    }
    cuts.push(d.hi());
    for t in cuts.iter() {
        points.push(at(*t)?);
    }
    // The first span is last, so the stack pops them in curve order.
    for k in (0..cuts.len() - 1).rev() {
        let (a, b) = (cuts[k], cuts[k + 1]);
        stack.push(Span {
            a,
            b,
            pa: points[k],
            pb: points[k + 1],
            known: [[0.0; 2]; 7],
            known_mask: 0,
            ctrl: None,
            interval: interval(a, b),
        });
    }
    if stack.len() > ctx.max_segments {
        // Not even the breaks fit. What the same limit gives with the spans spread evenly says how far off.
        // (An error path: it may allocate.)
        let n = ctx.max_segments;
        let even = (0..n)
            .map(|i| {
                let (a, b) = (
                    d.lo() + d.width() * i as f64 / n as f64,
                    d.lo() + d.width() * (i + 1) as f64 / n as f64,
                );
                Ok(Span {
                    a,
                    b,
                    pa: at(a)?,
                    pb: at(b)?,
                    known: [[0.0; 2]; 7],
                    known_mask: 0,
                    ctrl: None,
                    interval: None,
                })
            })
            .collect::<Result<Vec<_>, PvecError>>()?;
        let mut worst = (0.0f64, 0.0f64);
        for s in &even {
            let m = measure(s, None).map(|r| (r.0, r.1))?;
            worst = (worst.0.max(m.0), worst.1.max(m.1));
        }
        return Err(unmet(worst));
    }

    // The room is checked above, before the vector grows (the capacity overflow of issue 236).
    out.reserve(stack.len() + 1);
    out.push(points[0]);
    let mut worst = (0.0f64, 0.0f64);
    while let Some(mut span) = stack.pop() {
        // A spline span whose enclosing control points are flat already is accepted without working out its Bezier points.
        let coarse = match (spline, span.interval, span.ctrl) {
            (Some((d, cps, _, _)), Some(i), None) => {
                let (px, world) = spread(&span, &mut cps[i - d..=i].iter().map(|c| [c.x, c.y]));
                within((px, world)).then_some((px, world, None))
            }
            _ => None,
        };
        let (px, world, samples) = match coarse {
            Some(m) => m,
            None => {
                if let (None, Some(i)) = (span.ctrl, span.interval) {
                    span.ctrl = bezier(ctrl, free, row, i, span.a, span.b);
                }
                measure(&span, span.ctrl.map(|s| &ctrl[s * stride..(s + 1) * stride]))?
            }
        };
        let m = (px, world);
        if within(m) {
            out.push(span.pb);
            worst = (worst.0.max(m.0), worst.1.max(m.1));
            if let Some(slot) = span.ctrl {
                free.push(slot);
            }
            continue;
        }
        let mid = span.a + (span.b - span.a) * 0.5;
        let room = out.len() - entry - 1 + stack.len() + 2 <= ctx.max_segments;
        if !room || !(mid > span.a && mid < span.b) {
            // Nothing more can be split: the answer is the worst of what is left.
            let mut left = m;
            for s in stack.iter() {
                let o =
                    measure(s, s.ctrl.map(|c| &ctrl[c * stride..(c + 1) * stride])).map(|r| (r.0, r.1))?;
                left = (left.0.max(o.0), left.1.max(o.1));
            }
            return Err(unmet(left));
        }
        let (pm, known_l, known_r, ctrl_l, ctrl_r) = match (span.ctrl, samples) {
            (Some(slot), _) => {
                // de Casteljau at one half: the left and right edges of the triangle are the control points of the
                // halves. The left half takes the parent's slot, the right half a new one.
                let right = take_slot(ctrl, free, stride);
                row.clear();
                row.extend_from_slice(&ctrl[slot * stride..(slot + 1) * stride]);
                let (lb, rb) = (slot * stride, right * stride);
                ctrl[lb] = row[0];
                ctrl[rb + stride - 1] = row[stride - 1];
                let mut len = stride;
                for k in 1..stride {
                    for i in 0..len - 1 {
                        row[i] = [0, 1, 2].map(|m| 0.5 * (row[i][m] + row[i + 1][m]));
                    }
                    len -= 1;
                    ctrl[lb + k] = row[0];
                    ctrl[rb + stride - 1 - k] = row[len - 1];
                }
                row.clear();
                (at(mid)?, ([[0.0; 2]; 7], 0u8), ([[0.0; 2]; 7], 0u8), Some(slot), Some(right))
            }
            (None, Some(samples)) => {
                let half = |from: usize| {
                    let mut known = [[0.0; 2]; 7];
                    for k in 0..3 {
                        known[2 * k + 1] = samples[from + k];
                    }
                    (known, 0b0101010u8)
                };
                (samples[3], half(0), half(4), None, None)
            }
            (None, None) => unreachable!("a span measured by sampling returns its samples"),
        };
        stack.push(Span {
            a: mid,
            b: span.b,
            pa: pm,
            pb: span.pb,
            known: known_r.0,
            known_mask: known_r.1,
            ctrl: ctrl_r,
            interval: span.interval,
        });
        stack.push(Span {
            a: span.a,
            b: mid,
            pa: span.pa,
            pb: pm,
            known: known_l.0,
            known_mask: known_l.1,
            ctrl: ctrl_l,
            interval: span.interval,
        });
    }
    Ok(worst)
}

impl Tessellate for Curve {
    fn tessellate(&self, ctx: &TessellationContext) -> Result<Tessellation, PvecError> {
        tessellate_with(self, ctx, true, &std::cell::Cell::new(0))
    }

    fn tessellate_into(
        &self,
        ctx: &TessellationContext,
        scratch: &mut TessScratch,
        out: &mut Vec<[f64; 2]>,
    ) -> Result<TessellationReport, PvecError> {
        tessellate_into_with(self, ctx, true, &std::cell::Cell::new(0), scratch, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use pvec_geometry::{BSpline, Point2};

    /// A degree 1 B-spline with a corner at t = 0.3, which no bisection of [0, 1] lands on.
    fn corner() -> Curve {
        let p = |x: f64, y: f64| Point2 { x, y };
        Curve::BSpline(
            BSpline::new(1, vec![p(0.0, 0.0), p(300.0, 400.0), p(600.0, 0.0)], vec![0.0, 0.0, 0.3, 1.0, 1.0])
                .unwrap(),
        )
    }

    fn context() -> TessellationContext {
        TessellationContext {
            source_to_map: Transform2::IDENTITY,
            map_to_screen: Transform2::IDENTITY,
            pixel_ratio: 1.0,
            max_screen_error_px: 0.01,
            max_world_error: f64::INFINITY,
            max_segments: 8,
        }
    }

    #[test]
    fn issue_53_the_knot_break_is_a_vertex_and_two_segments_are_exact() {
        let t = tessellate_with(&corner(), &context(), true, &Default::default()).unwrap();
        assert_eq!(t.vertices.len(), 3);
        assert_eq!(t.vertices[1], [300.0, 400.0]);
    }

    /// Mutation check: with the knot-break insertion switched off, the same fixture cannot be held to
    /// its budget in the same number of segments, so the test above is the one that depends on it.
    #[test]
    fn issue_53_without_knot_break_insertion_the_c1_discontinuity_exceeds_its_budget() {
        assert!(matches!(
            tessellate_with(&corner(), &context(), false, &Default::default()),
            Err(PvecError::ErrorBudgetUnmet { .. })
        ));
    }

    /// Issue 240: a span that fails its budget is split, and its seven samples are shared with the halves, so each
    /// measured span after the first costs four evaluations and the split point costs none. The count is exact.
    #[test]
    fn issue_240_a_split_reuses_the_samples_of_its_parent() {
        let p = |x: f64, y: f64| Point2 { x, y };
        // a Bezier curve is sampled (a spline is held to its control polygon, see issue 245)
        let curve = Curve::Bezier(
            pvec_geometry::Bezier::new(vec![p(0.0, 0.0), p(900.0, 1200.0), p(-300.0, 1200.0), p(600.0, 0.0)])
                .unwrap(),
        );
        let ctx = TessellationContext { max_segments: 4096, ..context() };
        let evals = std::cell::Cell::new(0);
        let t = tessellate_with(&curve, &ctx, true, &evals).unwrap();
        let used = evals.get();
        let n = t.vertices.len() - 1;
        assert!(n >= 16, "the fixture has to need real subdivision, got {n} segments");
        // two end points, seven samples for the root, four new samples for each of the n - 1 other measured spans
        // on the way down (a binary tree with n leaves has 2n - 1 spans, n - 1 of them split)
        assert_eq!(used, 2 + 7 + 4 * (2 * n - 2), "evaluations for {n} segments");
    }

    /// A clamped cubic through `controls` zigzagging points, evaluated with the count of `tessellate_with`'s evaluations.
    /// Returns (segments, evaluations).
    fn evaluations_for_zigzag(controls: usize) -> (usize, usize) {
        let p = |x: f64, y: f64| Point2 { x, y };
        let points: Vec<Point2> =
            (0..controls).map(|i| p(i as f64 * 3.0, if i % 2 == 0 { 0.0 } else { 40.0 })).collect();
        let spans = controls - 3;
        let mut knots = vec![0.0; 4];
        knots.extend((1..spans).map(|i| i as f64 / spans as f64));
        knots.extend([1.0; 4]);
        let curve = Curve::BSpline(BSpline::new(3, points, knots).unwrap());
        let ctx = TessellationContext { max_segments: 1 << 20, max_screen_error_px: 1.0, ..context() };
        let evals = std::cell::Cell::new(0);
        let t = tessellate_with(&curve, &ctx, true, &evals).unwrap();
        (t.vertices.len() - 1, evals.get())
    }

    /// Issue 245: a curve of 10^4 control points costs 11 to 14 ms in one call, with about eight evaluations for each
    /// segment it returns. Deciding that a span is flat from the control polygon of its knot span needs about one.
    /// The bound is two evaluations for each segment, plus the end points and a small constant.
    #[test]
    fn issue_245_a_large_spline_costs_at_most_two_evaluations_for_each_segment() {
        let (n, used) = evaluations_for_zigzag(10_000);
        assert!(n >= 5_000, "the fixture has to be as heavy as the pathological one, got {n} segments");
        assert!(used <= 2 * n + 16, "{used} evaluations for {n} segments");
    }

    /// The same bound for a small curve, so it is a property of the tessellator and not of one big fixture.
    #[test]
    fn issue_245_a_small_spline_costs_at_most_two_evaluations_for_each_segment() {
        let (n, used) = evaluations_for_zigzag(40);
        assert!(n >= 16, "the fixture has to need real subdivision, got {n} segments");
        assert!(used <= 2 * n + 16, "{used} evaluations for {n} segments");
    }

    /// The control polygon bound is a bound: a rational quarter circle (weights and all) is held to its budget, the
    /// error it reports is at least the true deviation at 4000 points of the curve, and it stays close to the radius.
    #[test]
    fn issue_245_the_reported_error_of_a_rational_spline_bounds_its_true_deviation() {
        let p = |x: f64, y: f64| Point2 { x, y };
        let r = pvec_geometry::RationalBSpline::new(
            2,
            vec![p(100.0, 0.0), p(100.0, 100.0), p(0.0, 100.0)],
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            vec![1.0, std::f64::consts::FRAC_1_SQRT_2, 1.0],
        )
        .unwrap();
        let curve = Curve::RationalBSpline(r);
        let ctx = TessellationContext { max_segments: 4096, max_screen_error_px: 0.05, ..context() };
        let t = tessellate_with(&curve, &ctx, true, &Default::default()).unwrap();
        assert!(t.achieved_screen_error_px <= 0.05);
        let dist = |q: [f64; 2]| {
            t.vertices
                .windows(2)
                .map(|w| {
                    let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
                    let len2 = dx * dx + dy * dy;
                    let u = (((q[0] - w[0][0]) * dx + (q[1] - w[0][1]) * dy) / len2).clamp(0.0, 1.0);
                    (q[0] - w[0][0] - u * dx).hypot(q[1] - w[0][1] - u * dy)
                })
                .fold(f64::INFINITY, f64::min)
        };
        let worst = (0..=4000).map(|i| dist(curve.point_at(i as f64 / 4000.0).unwrap())).fold(0.0, f64::max);
        assert!(
            worst <= t.achieved_screen_error_px,
            "true deviation {worst} over the reported {}",
            t.achieved_screen_error_px
        );
        assert!(t.vertices.len() < 400, "{} vertices for a quarter circle at 0.05 px", t.vertices.len());
    }

    /// The same bound for a degree 7 rational spline that curves a lot, so the coarse test of the control points fails
    /// and the Bezier points of a sub-interval decide.
    #[test]
    fn issue_245_the_reported_error_of_a_degree_7_rational_spline_bounds_its_true_deviation() {
        let p = |x: f64, y: f64| Point2 { x, y };
        let controls = 30;
        let points: Vec<Point2> = (0..controls)
            .map(|i| p(i as f64 * 7.0, if i % 3 == 0 { 0.0 } else { 90.0 - 11.0 * (i % 5) as f64 }))
            .collect();
        let weights: Vec<f64> = (0..controls).map(|i| 0.6 + 0.2 * (i % 7) as f64).collect();
        let spans = controls - 7;
        let mut knots = vec![0.0; 8];
        knots.extend((1..spans).map(|i| i as f64 / spans as f64));
        knots.extend([1.0; 8]);
        let curve =
            Curve::RationalBSpline(pvec_geometry::RationalBSpline::new(7, points, knots, weights).unwrap());
        let ctx = TessellationContext { max_segments: 1 << 16, max_screen_error_px: 0.1, ..context() };
        let t = tessellate_with(&curve, &ctx, true, &Default::default()).unwrap();
        assert!(t.achieved_screen_error_px <= 0.1);
        let dist = |q: [f64; 2]| {
            t.vertices
                .windows(2)
                .map(|w| {
                    let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
                    let len2 = dx * dx + dy * dy;
                    let u = if len2 == 0.0 {
                        0.0
                    } else {
                        (((q[0] - w[0][0]) * dx + (q[1] - w[0][1]) * dy) / len2).clamp(0.0, 1.0)
                    };
                    (q[0] - w[0][0] - u * dx).hypot(q[1] - w[0][1] - u * dy)
                })
                .fold(f64::INFINITY, f64::min)
        };
        let worst =
            (0..=20_000).map(|i| dist(curve.point_at(i as f64 / 20_000.0).unwrap())).fold(0.0, f64::max);
        assert!(
            worst <= t.achieved_screen_error_px,
            "true deviation {worst} over the reported {}",
            t.achieved_screen_error_px
        );
        assert!(t.vertices.len() > 40, "the fixture has to need real subdivision, got {}", t.vertices.len());
    }

    /// Issue 248: a spline that is flat on screen at every knot costs one evaluation for each knot and little else.
    /// A 10^4 control point spline took 4 to 5 ms in the wasm module, several times what its evaluations cost, so the
    /// bound is a ratio (best of seven, so a busy host does not decide it) and not a number of milliseconds.
    #[test]
    fn issue_248_a_flat_spline_costs_little_more_than_its_evaluations() {
        let controls = 10_000;
        let mut seed = 12345u64;
        let mut step = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as f64 / (1u64 << 31) as f64) * 2.0 - 1.0
        };
        let (mut x, mut y) = (0.0, 0.0);
        let points: Vec<Point2> = (0..controls)
            .map(|_| {
                x += step();
                y += step();
                Point2 { x, y }
            })
            .collect();
        let spans = controls - 3;
        let mut knots = vec![0.0; 4];
        knots.extend((1..spans).map(|i| i as f64 / spans as f64));
        knots.extend([1.0; 4]);
        let curve = Curve::BSpline(BSpline::new(3, points, knots).unwrap());
        let ctx = TessellationContext {
            map_to_screen: Transform2::scale(1.0 / 52.0, 1.0 / 52.0).unwrap(),
            max_segments: 1 << 20,
            max_screen_error_px: 1.0,
            ..context()
        };
        let best = |f: &dyn Fn()| {
            (0..7)
                .map(|_| {
                    let t = std::time::Instant::now();
                    f();
                    t.elapsed()
                })
                .min()
                .unwrap()
        };
        let n = tessellate_with(&curve, &ctx, true, &Default::default()).unwrap().vertices.len() - 1;
        assert!(n >= 9_000, "the fixture has to keep a segment for each knot, got {n}");
        let whole = best(&|| {
            std::hint::black_box(tessellate_with(&curve, &ctx, true, &Default::default()).unwrap());
        });
        let evals = best(&|| {
            for i in 0..=n {
                std::hint::black_box(curve.point_at(i as f64 / n as f64).unwrap());
            }
        });
        let ratio = whole.as_secs_f64() / evals.as_secs_f64();
        eprintln!("ratio {ratio:.2} ({whole:?} over {evals:?})");
        assert!(
            ratio < 4.0,
            "tessellating took {ratio:.1} times what its {n} evaluations took ({whole:?} over {evals:?})"
        );
    }
}
