//! Issue #343 (E3.1): `PvecWriter::accepts` says whether `push` would take a curve, by the same rules, without touching
//! the writer. A producer asks first and gives dense ids only to curves that pass, so no pass over the drawing is
//! ever repeated.
//!
//! What these tests hold `accepts` to: it agrees with what a writer that is given only that curve does with it
//! (the push, then the seal), rule for rule; the answer does not depend on the id the curve would get or on what
//! the writer holds; and a curve it passes never makes `push` or the seal refuse for a rule of the curve.
#![cfg(feature = "unstable-stream")]

use pvec::{Bounds2, Curve, EntityId, Manifest, PvecError, PvecReader, PvecWriter};
use pvec_geometry::{
    BSpline, Circle, Composite, Ellipse, Line, Placement2, Point2, Polyline, Trimmed, Vector2,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const MAX_ERROR: f64 = 0.05;

fn manifest() -> Manifest {
    Manifest {
        metres_per_unit: 1.0,
        bounds: Bounds2 { min: [0.0, 0.0], max: [1.0, 1.0] },
        capabilities: Vec::new(),
        producer_id: "issue-e31".into(),
        producer_version: "1".into(),
    }
}

fn p(x: f64, y: f64) -> Point2 {
    Point2 { x, y }
}

fn id(i: u32) -> EntityId {
    EntityId::new(i).unwrap()
}

fn root(tag: &str) -> PathBuf {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "pvec-e31a-{}-{tag}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn entries(dir: &Path) -> usize {
    std::fs::read_dir(dir).map(|d| d.count()).unwrap_or(0)
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The rule of a refusal, or the whole error when it is not a `Write` one.
fn rule(e: &PvecError) -> String {
    match e {
        PvecError::Write { rule } => rule.clone(),
        other => format!("{other:?}"),
    }
}

/// The writers an answer is checked on: no index, an index and an index with a Tier 0 bound.
const KINDS: [(u32, Option<f64>); 2] = [(16, None), (16, Some(MAX_ERROR))];

fn writer(kind: (u32, Option<f64>), root: &Path) -> PvecWriter {
    PvecWriter::new_streaming(manifest(), kind.0, kind.1, root, 4096).unwrap()
}

fn anchor() -> Curve {
    Curve::Polyline(Polyline::new(vec![p(0.0, 0.0), p(3.0, 4.0)]).unwrap())
}

/// What a writer does with this curve after one sound entity: the push, then the seal. `Ok` when both took it.
fn lone(kind: (u32, Option<f64>), root: &Path, curve: &Curve) -> Result<(), String> {
    let mut w = writer(kind, root);
    // a sound entity first: a file of splines alone has no index to hold a Tier 0 bound against
    w.push(id(0), &anchor()).map_err(|e| rule(&e))?;
    w.push(id(1), curve).map_err(|e| rule(&e))?;
    w.finish_to(&mut Vec::new()).map(drop).map_err(|e| rule(&e))
}

// ------------------------------------------------------------------------------------ the curves

fn frame(x: f64, y: f64, ax: f64, ay: f64) -> Option<Placement2> {
    Placement2::new(p(x, y), Vector2::new(ax, ay)).ok()
}

/// Curves a producer may meet, the sound and the refused, with a name each. A constructor that refuses the shape is
/// skipped: what the model will not build never reaches a writer.
fn hostile() -> Vec<(String, Curve)> {
    let mut out: Vec<(String, Curve)> = Vec::new();
    let mut add = |name: &str, c: Option<Curve>| match c {
        Some(c) => out.push((name.to_string(), c)),
        None => eprintln!("hostile: the model does not build {name}"),
    };
    let poly = |pts: Vec<Point2>| Polyline::new(pts).ok().map(Curve::Polyline);
    add("polyline", poly(vec![p(0.0, 0.0), p(3.0, 4.0)]));
    add("polyline repeated vertex", poly(vec![p(5.0, 5.0), p(5.0, 5.0)]));
    add("polyline 1e-14 step", poly(vec![p(5.0, 5.0), p(5.0, 5.0 + 10f64.powi(-14))]));
    add("polyline subnormal", poly(vec![p(f64::MIN_POSITIVE * 0.0045, 0.0), p(1.0, 1.0)]));
    add("polyline 1e300", poly(vec![p(0.0, 0.0), p(10f64.powi(300), 10f64.powi(300))]));
    add("polyline 1e12", poly(vec![p(0.0, 0.0), p(1_000_000_000_000.0, 1_000_000_000_000.0)]));
    add("polyline repeated in the middle", poly(vec![p(0.0, 0.0), p(2.0, 0.0), p(2.0, 0.0), p(4.0, 1.0)]));
    add("polyline negative zero", poly(vec![p(-0.0, -0.0), p(1.0, 1.0)]));
    add(
        "polyline 5000 vertices",
        poly((0..5000).map(|i| p(f64::from(i), (f64::from(i) * 0.1).sin())).collect()),
    );
    add("unbounded line", Line::new(p(0.0, 0.0), Vector2::new(1.0, 1.0)).ok().map(Curve::Line));
    for (name, r) in [
        ("tiny", 10f64.powi(-12)),
        ("small", 0.001),
        ("unit", 1.0),
        ("large", 1_000_000_000.0),
        ("huge", 10f64.powi(300)),
    ] {
        let f = frame(10.0, 10.0, 1.0, 0.0);
        add(&format!("circle {name}"), f.and_then(|f| Circle::new(f, r).ok()).map(Curve::Circle));
        let f = frame(10.0, 10.0, 0.6, 0.8);
        add(&format!("ellipse {name}"), f.and_then(|f| Ellipse::new(f, r, r * 0.5).ok()).map(Curve::Ellipse));
    }
    let limit = 1_099_511_627_776.0; // 2^40, the largest coordinate the model takes
    let f = frame(0.9 * limit, 0.9 * limit, 1.0, 0.0);
    add("circle far from the origin", f.and_then(|f| Circle::new(f, 1.0).ok()).map(Curve::Circle));
    add(
        "circle whose box leaves the range",
        f.and_then(|f| Circle::new(f, 0.5 * limit).ok()).map(Curve::Circle),
    );
    let f = frame(0.9 * limit, 0.0, 0.6, 0.8);
    add(
        "rotated ellipse whose box leaves the range",
        f.and_then(|f| Ellipse::new(f, 0.3 * limit, 1.0).ok()).map(Curve::Ellipse),
    );
    let f = frame(0.0, 0.0, 1.0, 0.0);
    add("ellipse at the limit", f.and_then(|f| Ellipse::new(f, 0.9 * limit, 0.5).ok()).map(Curve::Ellipse));
    let joined = poly(vec![p(0.0, 0.0), p(5.0, 0.0)]).zip(poly(vec![p(5.0, 0.0), p(5.0, 5.0)]));
    add("composite", joined.and_then(|(a, b)| Composite::new(vec![a, b]).ok()).map(Curve::Composite));
    let f = frame(0.0, 0.0, 1.0, 0.0).unwrap();
    let circle = Circle::new(f, 5.0).ok().map(Curve::Circle);
    add("arc", circle.clone().and_then(|c| Trimmed::new(c, 0.25, 1.5, false).ok()).map(Curve::Trimmed));
    add("arc reversed", circle.and_then(|c| Trimmed::new(c, 0.25, 1.5, true).ok()).map(Curve::Trimmed));
    let ell = Ellipse::new(frame(0.0, 0.0, 1.0, 0.0).unwrap(), 9.0, 3.0).ok().map(Curve::Ellipse);
    add("ellipse arc", ell.and_then(|c| Trimmed::new(c, 0.1, 2.0, false).ok()).map(Curve::Trimmed));
    let seg = Line::new(p(0.0, 0.0), Vector2::new(1.0, 0.0)).ok().map(Curve::Line);
    add("segment", seg.clone().and_then(|c| Trimmed::new(c, 0.0, 10.0, false).ok()).map(Curve::Trimmed));
    add(
        "segment shorter than the tolerance",
        seg.clone().and_then(|c| Trimmed::new(c, 0.0, 10f64.powi(-15), false).ok()).map(Curve::Trimmed),
    );
    add(
        "segment of 1e300",
        seg.and_then(|c| Trimmed::new(c, 0.0, 10f64.powi(300), false).ok()).map(Curve::Trimmed),
    );
    let knots = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let spline = |scale: f64| {
        BSpline::new(2, vec![p(0.0, 0.0), p(scale, 2.0 * scale), p(2.0 * scale, 0.0)], knots.clone())
            .ok()
            .map(Curve::BSpline)
    };
    add("spline", spline(10.0));
    add("spline 1e300", spline(10f64.powi(300)));
    add("spline subnormal", spline(f64::MIN_POSITIVE * 0.0045));
    add(
        "trimmed spline",
        spline(10.0).and_then(|c| Trimmed::new(c, 0.1, 0.5, false).ok()).map(Curve::Trimmed),
    );
    out
}

/// A curve from a seed, with a scale drawn from many orders of magnitude so the numeric rules are reached.
fn generated(seed: u64) -> Option<Curve> {
    let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let scale = [
        f64::from_bits(2024),
        10f64.powi(-14),
        0.000_000_001,
        0.001,
        1.0,
        1000.0,
        1_000_000_000.0,
        300_000_000_000.0,
        600_000_000_000.0,
        1_000_000_000_000.0,
        2_000_000_000_000.0,
    ][r.below(11) as usize];
    let (x, y) = ((r.unit() - 0.5) * scale, (r.unit() - 0.5) * scale);
    let (dx, dy) = ((r.unit() - 0.5) * scale, (r.unit() - 0.5) * scale);
    match r.below(6) {
        0 => {
            Polyline::new(vec![p(x, y), p(x + dx, y + dy), p(x + 2.0 * dx, y - dy)]).ok().map(Curve::Polyline)
        }
        1 => frame(x, y, 1.0, 0.0)
            .and_then(|f| Circle::new(f, dx.abs() + scale * 0.001).ok())
            .map(Curve::Circle),
        2 => frame(x, y, 0.6, 0.8)
            .and_then(|f| Ellipse::new(f, dx.abs() + scale * 0.001, dy.abs() + scale * 0.0001).ok())
            .map(Curve::Ellipse),
        3 => {
            let c = frame(x, y, 1.0, 0.0).and_then(|f| Circle::new(f, dx.abs() + scale * 0.001).ok())?;
            Trimmed::new(Curve::Circle(c), r.unit() * 3.0, r.unit() * 3.0 + 0.1, r.below(2) == 0)
                .ok()
                .map(Curve::Trimmed)
        }
        4 => Line::new(p(x, y), Vector2::new(dx, dy))
            .ok()
            .and_then(|l| Trimmed::new(Curve::Line(l), 0.0, r.unit() * 4.0, false).ok().map(Curve::Trimmed)),
        _ => BSpline::new(
            2,
            vec![p(x, y), p(x + dx, y + 2.0 * dy), p(x + 2.0 * dx, y)],
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        )
        .ok()
        .map(Curve::BSpline),
    }
}

// ------------------------------------------------------------------------------------- agreement

#[test]
fn issue_e31_accepts_agrees_with_push_and_the_seal_on_the_hostile_set() {
    let tmp = root("hostile");
    let set = hostile();
    assert!(set.len() >= 15, "the set is built: {:?}", set.iter().map(|s| s.0.as_str()).collect::<Vec<_>>());
    let (mut taken, mut refused) = (0, 0);
    for kind in KINDS {
        let w = writer(kind, &tmp);
        for (name, curve) in &set {
            let said = w.accepts(curve).map_err(|e| rule(&e));
            let did = lone(kind, &tmp, curve);
            assert_eq!(said, did, "{name} on {kind:?}");
            if said.is_ok() { taken += 1 } else { refused += 1 }
        }
    }
    assert!(taken > 0 && refused > 0, "the set holds both: {taken} taken, {refused} refused");
    assert_eq!(entries(&tmp), 0);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn issue_e31_the_refusals_name_the_rule_of_the_curve() {
    let tmp = root("rules");
    let w = writer((16, None), &tmp);
    let by_name = |n: &str| hostile().into_iter().find(|(m, _)| m == n).unwrap().1;
    assert_eq!(rule(&w.accepts(&by_name("unbounded line")).unwrap_err()), "WRT-08");
    assert_eq!(rule(&w.accepts(&by_name("composite")).unwrap_err()), "WRT-08");
    assert_eq!(rule(&w.accepts(&by_name("circle whose box leaves the range")).unwrap_err()), "WRT-06");
    assert!(w.accepts(&by_name("polyline")).is_ok());
    assert!(w.accepts(&by_name("spline")).is_ok());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn issue_e31_accepts_agrees_with_push_on_generated_curves_of_every_scale() {
    let tmp = root("property");
    let (mut taken, mut refused) = (0u32, 0u32);
    for seed in 0..600u64 {
        let Some(curve) = generated(seed) else { continue };
        for kind in KINDS {
            let said = writer(kind, &tmp).accepts(&curve).map_err(|e| rule(&e));
            let did = lone(kind, &tmp, &curve);
            assert_eq!(said, did, "seed {seed} on {kind:?}: {curve:?}");
            if said.is_ok() { taken += 1 } else { refused += 1 }
        }
    }
    assert!(
        taken > 100 && refused > 10,
        "the generator reaches both sides: {taken} taken, {refused} refused"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn issue_e31_the_answer_is_a_function_of_the_curve_alone() {
    let tmp = root("pure");
    let curves: Vec<(String, Curve)> = hostile()
        .into_iter()
        .chain((0..300).filter_map(|s| generated(s).map(|c| (format!("seed {s}"), c))))
        .collect();
    for kind in KINDS {
        let empty = writer(kind, &tmp);
        let mut busy = writer(kind, &tmp);
        for i in 0..40u32 {
            busy.push(id(i * 3 + 1), &curves[0].1).ok();
        }
        for (name, c) in &curves {
            let a = empty.accepts(c).map_err(|e| rule(&e));
            assert_eq!(
                a,
                busy.accepts(c).map_err(|e| rule(&e)),
                "{name}: what the writer holds changes the answer"
            );
            assert_eq!(a, empty.accepts(c).map_err(|e| rule(&e)), "{name}: asking twice changes the answer");
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn issue_e31_accepts_does_not_touch_the_writer_or_the_spill() {
    let tmp = root("untouched");
    let curves = hostile();
    let build = |ask: bool| {
        let mut w = writer((16, Some(MAX_ERROR)), &tmp);
        let before = entries(&tmp);
        let mut next = 0;
        for (_, c) in &curves {
            if ask {
                let _ = w.accepts(c);
                assert_eq!(entries(&tmp), before, "accepts made or removed a file");
            }
            if w.accepts(c).is_ok() {
                w.push(id(next), c).unwrap();
                next += 1;
            }
        }
        let mut out = Vec::new();
        w.finish_to(&mut out).unwrap();
        out
    };
    assert!(build(true) == build(false), "asking changed the artifact");
    let _ = std::fs::remove_dir_all(&tmp);
}

// ------------------------------------------------------------- a producer that never has to restart

#[test]
fn issue_e31_a_producer_that_asks_first_never_sees_a_refusal_and_gets_dense_ids() {
    let tmp = root("producer");
    let mut stream: Vec<Curve> = Vec::new();
    for round in 0..3u64 {
        stream.extend(hostile().into_iter().map(|(_, c)| c));
        stream.extend((0..200).filter_map(|s| generated(round * 1000 + s)));
    }
    for kind in KINDS {
        let mut w = writer(kind, &tmp);
        let mut next = 0u32;
        let mut kept: Vec<&Curve> = Vec::new();
        for c in &stream {
            if w.accepts(c).is_ok() {
                w.push(id(next), c).expect("a push after accepts said yes");
                next += 1;
                kept.push(c);
            }
        }
        assert!(
            next > 100 && (next as usize) < stream.len(),
            "the stream has both: {next} of {}",
            stream.len()
        );
        let mut out = Vec::new();
        w.finish_to(&mut out).expect("the seal after every curve passed accepts");
        assert_eq!(entries(&tmp), 0);
        let r = PvecReader::open(out.clone()).unwrap();
        assert_eq!(r.entities().unwrap().len(), next as usize, "{kind:?}");
        // the artifact of the kept curves is the one a writer that knew its bounds gives
        let mut e = PvecWriter::new_indexed(manifest_of(&r), kind.0, kind.1).unwrap();
        for (i, c) in kept.iter().enumerate() {
            e.push(id(i as u32), c).unwrap();
        }
        assert!(e.finish().unwrap() == out, "{kind:?}: not the bytes new_indexed gives with the true bounds");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

fn manifest_of(r: &PvecReader) -> Manifest {
    Manifest { bounds: r.manifest().bounds, ..manifest() }
}

#[test]
fn issue_e31_a_curve_that_accepts_refuses_gets_no_id_and_moves_nobody() {
    let tmp = root("ids");
    let set = hostile();
    let refused = set.iter().find(|(n, _)| n == "unbounded line").unwrap().1.clone();
    let good = set.iter().find(|(n, _)| n == "polyline").unwrap().1.clone();
    let mut w = writer((16, Some(MAX_ERROR)), &tmp);
    w.push(id(0), &good).unwrap();
    assert!(w.accepts(&refused).is_err());
    // the id the refused curve would have had goes to the next curve, and the file is dense
    w.push(id(1), &good).unwrap();
    let mut out = Vec::new();
    w.finish_to(&mut out).unwrap();
    assert_eq!(PvecReader::open(out).unwrap().entities().unwrap().len(), 2);
    let _ = std::fs::remove_dir_all(&tmp);
}
