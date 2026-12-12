//! Issue #343 (E3.1): a writer that takes its bounds from what is pushed. `PvecWriter::new_streaming` is
//! `new_indexed` over a spill, with the manifest's bounds ignored and the union of the pushed entities sealed in
//! their place. For the same entities in the same order the artifact is the one `new_indexed` gives with the
//! true bounds, byte for byte, whatever the budget, and no spill file outlives the writer.
#![cfg(feature = "unstable-stream")]

use pvec::{Bounds2, Curve, CurveRef, EntityId, Manifest, PvecError, PvecReader, PvecWriter};
use pvec_container::writer::{ContainerWriter, WriterConfig};
use pvec_geometry::{BSpline, Circle, Ellipse, Line, Placement2, Point2, Polyline, Trimmed, Vector2};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const MAX_ERROR: f64 = 0.05;
const BUDGETS: [u64; 3] = [1, 4096, 1 << 30];

/// The manifest the caller has to give before it knows the drawing. Its box is wrong on purpose: it is ignored.
fn manifest(bounds: Bounds2) -> Manifest {
    Manifest {
        metres_per_unit: 1.0,
        bounds,
        capabilities: Vec::new(),
        producer_id: "issue-e31".into(),
        producer_version: "1".into(),
    }
}

fn wrong() -> Bounds2 {
    Bounds2 { min: [0.0, 0.0], max: [1.0, 1.0] }
}

fn p(x: f64, y: f64) -> Point2 {
    Point2 { x, y }
}

fn id(i: u32) -> EntityId {
    EntityId::new(i).unwrap()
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

fn root(tag: &str) -> PathBuf {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "pvec-e31-{}-{tag}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn entries(dir: &Path) -> usize {
    std::fs::read_dir(dir).map(|d| d.count()).unwrap_or(0)
}

/// The curve of entity `i` of a drawing. It depends on the id and the seed only, never on the push order.
/// Entities `n - 3` and `n - 2` are the two splines a composite names when `composite` is set.
fn curve_of(i: u32, n: u32, seed: u64, composite: bool) -> Curve {
    let mut r = Rng(u64::from(i).wrapping_mul(0x2545_f491_4f6c_dd1d) ^ seed | 1);
    let (x, y, k) = (r.unit() * 900.0 + 50.0, r.unit() * 900.0 + 50.0, r.below(1000));
    let spline = |x0: f64, y0: f64| {
        Curve::BSpline(
            BSpline::new(
                2,
                vec![p(x0, y0), p(x0 + 30.0, y0 + 40.0), p(x0 + 60.0, y0)],
                vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            )
            .unwrap(),
        )
    };
    if composite && n >= 4 && i == n - 3 {
        return spline(100.0, 100.0);
    }
    if composite && n >= 4 && i == n - 2 {
        return spline(160.0, 100.0);
    }
    let frame = |ax: f64, ay: f64| Placement2::new(p(x, y), Vector2::new(ax, ay)).unwrap();
    match k % 8 {
        0..=2 => Curve::Polyline(Polyline::new(vec![p(x, y), p(x + 4.0, y + 3.0)]).unwrap()),
        3 => {
            let wave: Vec<Point2> = (0..70 + k as u32 % 40)
                .map(|j| p(x + f64::from(j) * 0.5, y + (f64::from(j) * 0.2).sin() * 9.0))
                .collect();
            Curve::Polyline(Polyline::new(wave).unwrap())
        }
        4 => Curve::Circle(Circle::new(frame(1.0, 0.0), 3.0 + (k % 7) as f64).unwrap()),
        5 => {
            let c = Curve::Circle(Circle::new(frame(1.0, 0.0), 8.0).unwrap());
            Curve::Trimmed(Trimmed::new(c, 0.25, 2.0 + (k % 3) as f64, true).unwrap())
        }
        6 => Curve::Ellipse(Ellipse::new(frame(0.6, 0.8), 20.0, 6.0).unwrap()),
        _ => {
            let l = Line::new(p(x, y), Vector2::new(1.0, 0.5)).unwrap();
            Curve::Trimmed(Trimmed::new(Curve::Line(l), 0.0, 5.0 + (k % 5) as f64, true).unwrap())
        }
    }
}

/// Pushes entities `0..n` in the order a seeded shuffle gives. With `composite` the last entity is a composite of
/// the two splines before it.
fn push_drawing(w: &mut PvecWriter, n: u32, seed: u64, composite: bool) {
    let mut rng = Rng(seed | 1);
    let mut order: Vec<u32> = (0..n).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, rng.below(i as u64 + 1) as usize);
    }
    for i in order {
        if composite && n >= 4 && i == n - 1 {
            let bounds = Bounds2 { min: [100.0, 100.0], max: [220.0, 140.0] };
            let segs = [CurveRef { entity: id(n - 3) }, CurveRef { entity: id(n - 2) }];
            w.push_composite(id(i), &segs, bounds, false).unwrap();
        } else {
            w.push(id(i), &curve_of(i, n, seed, composite)).unwrap();
        }
    }
}

/// The union of what the writer derives for the entities, which the sealed manifest has to carry: found with a plain
/// container writer that is given no bounds, so it does not share a line with the code under test.
fn true_bounds(n: u32, seed: u64, composite: bool) -> Bounds2 {
    let config = WriterConfig {
        unit: pvec_container::LengthUnit::Metre,
        metadata: pvec_container::Metadata {
            producer_id: "oracle".into(),
            producer_version: "1".into(),
            corpus_revision: None,
        },
        bounds: None,
        capabilities: Vec::new(),
    };
    let mut w = ContainerWriter::new(config);
    for i in 0..n {
        if composite && n >= 4 && i == n - 1 {
            continue;
        }
        w.push_curve(id(i), 0, 0, &curve_of(i, n, seed, composite)).unwrap();
    }
    let r = PvecReader::open(w.finish().unwrap()).unwrap();
    r.manifest().bounds
}

#[derive(Clone, Copy, Debug)]
struct Shape {
    capacity: u32,
    tier0: Option<f64>,
    n: u32,
    composite: bool,
}

fn shapes() -> Vec<Shape> {
    let mut out = Vec::new();
    for (capacity, tier0) in [(16, None), (16, Some(MAX_ERROR)), (3, Some(MAX_ERROR))] {
        for (n, composite) in [(1, false), (40, false), (240, true)] {
            out.push(Shape { capacity, tier0, n, composite });
        }
    }
    out
}

fn streaming(shape: Shape, root: &Path, budget: u64) -> PvecWriter {
    PvecWriter::new_streaming(manifest(wrong()), shape.capacity, shape.tier0, root, budget).unwrap()
}

// ------------------------------------------------------------------ the artifact is the same bytes

#[test]
fn issue_e31_streaming_gives_the_bytes_new_indexed_gives_with_the_true_bounds_for_three_budgets() {
    let tmp = root("identity");
    for shape in shapes() {
        for seed in [7u64] {
            let bounds = true_bounds(shape.n, seed, shape.composite);
            let mut reference =
                PvecWriter::new_indexed(manifest(bounds), shape.capacity, shape.tier0).unwrap();
            push_drawing(&mut reference, shape.n, seed, shape.composite);
            let expect = reference.finish().unwrap();
            for budget in BUDGETS {
                let mut w = streaming(shape, &tmp, budget);
                push_drawing(&mut w, shape.n, seed, shape.composite);
                let mut out = Vec::new();
                let n = w.finish_to(&mut out).unwrap();
                assert_eq!(
                    n as usize,
                    out.len(),
                    "{shape:?} budget {budget}: the count is the bytes written"
                );
                assert!(out == expect, "{shape:?} seed {seed} budget {budget}: differs from new_indexed");
                assert_eq!(entries(&tmp), 0, "{shape:?} budget {budget}: the spill is gone after finish_to");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn issue_e31_the_sealed_manifest_carries_the_union_and_not_the_box_the_caller_gave() {
    let tmp = root("union");
    let shape = Shape { capacity: 16, tier0: Some(MAX_ERROR), n: 240, composite: true };
    for given in [
        wrong(),
        Bounds2 { min: [-5_000_000.0, -5_000_000.0], max: [5_000_000.0, 5_000_000.0] },
        Bounds2 { min: [f64::NAN; 2], max: [1.0; 2] },
    ] {
        let mut w =
            PvecWriter::new_streaming(manifest(given), shape.capacity, shape.tier0, &tmp, 4096).unwrap();
        push_drawing(&mut w, shape.n, 5, true);
        let mut out = Vec::new();
        w.finish_to(&mut out).unwrap();
        let r = PvecReader::open(out).unwrap();
        assert_eq!(r.manifest().bounds, true_bounds(shape.n, 5, true), "given {given:?}");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn issue_e31_the_streamed_artifact_reads_back() {
    let tmp = root("reads");
    let shape = Shape { capacity: 16, tier0: Some(MAX_ERROR), n: 240, composite: true };
    let mut w = streaming(shape, &tmp, 4096);
    push_drawing(&mut w, shape.n, 3, true);
    let mut out = Vec::new();
    w.finish_to(&mut out).unwrap();
    let r = PvecReader::open(out).unwrap();
    assert_eq!(r.entities().unwrap().len(), 240);
    assert!(r.spatial_directory().unwrap().expect("a directory").cells() > 1);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Memory tests of the issue need the writer to be fed one entity at a time with nothing held by the caller.
#[test]
fn issue_e31_a_generator_can_feed_the_writer_one_entity_at_a_time() {
    let tmp = root("generator");
    let n = 5000u32;
    let mut w = PvecWriter::new_streaming(manifest(wrong()), 64, Some(MAX_ERROR), &tmp, 1 << 16).unwrap();
    for i in 0..n {
        w.push(id(i), &curve_of(i, n, 9, false)).unwrap();
    }
    let mut out = Vec::new();
    w.finish_to(&mut out).unwrap();
    assert_eq!(PvecReader::open(out).unwrap().entities().unwrap().len(), n as usize);
    let _ = std::fs::remove_dir_all(&tmp);
}

// ----------------------------------------------------------------------------- the refusals are alike

fn outcome(w: PvecWriter) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    w.finish_to(&mut out).map(|_| out).map_err(|e| format!("{e:?}"))
}

#[test]
fn issue_e31_the_refusals_are_the_ones_new_indexed_gives() {
    let tmp = root("refusals");
    // nothing pushed, a leaf of no entity, a repeated id, a gap under a Tier 0 bound
    let cases: [(&str, u32, Option<f64>, Vec<u32>); 4] = [
        ("empty", 16, None, vec![]),
        ("capacity 0", 0, None, vec![0, 1]),
        ("repeated id", 16, None, vec![0, 1, 1]),
        ("gap", 16, Some(MAX_ERROR), vec![0, 2]),
    ];
    for (name, capacity, tier0, ids) in cases {
        let fill = |w: &mut PvecWriter| {
            for i in &ids {
                w.push(id(*i), &curve_of(*i, 8, 1, false)).unwrap();
            }
        };
        let mut a =
            PvecWriter::new_indexed(manifest(Bounds2 { min: [0.0; 2], max: [1000.0; 2] }), capacity, tier0)
                .unwrap()
                .with_spill(&tmp, 4096)
                .unwrap();
        fill(&mut a);
        let mut b = PvecWriter::new_streaming(manifest(wrong()), capacity, tier0, &tmp, 4096).unwrap();
        fill(&mut b);
        let (a, b) = (outcome(a), outcome(b));
        assert!(a.is_err() && b.is_err(), "{name}: both refuse");
        assert_eq!(a, b, "{name}: with the same rule");
        assert_eq!(entries(&tmp), 0, "{name}: nothing left behind");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

// --------------------------------------------------------------------------------------- cleanup

#[test]
fn issue_e31_the_spill_is_removed_on_success_on_error_and_on_drop() {
    let tmp = root("cleanup");
    let shape = Shape { capacity: 16, tier0: None, n: 60, composite: false };

    let mut w = streaming(shape, &tmp, 512);
    push_drawing(&mut w, shape.n, 2, false);
    assert!(entries(&tmp) > 0, "the pushes are in files under the root");
    w.finish_to(&mut Vec::new()).unwrap();
    assert_eq!(entries(&tmp), 0, "success");

    struct Full;
    impl Write for Full {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("full"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut w = streaming(shape, &tmp, 512);
    push_drawing(&mut w, shape.n, 2, false);
    let e = w.finish_to(&mut Full).unwrap_err();
    assert!(matches!(e, PvecError::Io { stage: "output", .. }), "{e:?}");
    assert_eq!(entries(&tmp), 0, "a sink that fails");

    let mut w = streaming(shape, &tmp, 512);
    push_drawing(&mut w, shape.n, 2, false);
    drop(w);
    assert_eq!(entries(&tmp), 0, "drop");

    let w = streaming(shape, &tmp, 512);
    drop(w);
    assert_eq!(entries(&tmp), 0, "drop before the first push");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn issue_e31_a_root_that_does_not_exist_is_a_typed_io_error_at_once() {
    let missing = std::env::temp_dir().join("pvec-e31-no-such-root-343");
    let e = PvecWriter::new_streaming(manifest(wrong()), 16, None, &missing, 4096).unwrap_err();
    assert!(matches!(e, PvecError::Io { stage: "spill", .. }), "{e:?}");
}

#[test]
fn issue_e31_a_refused_build_writes_nothing_to_the_sink_and_leaves_no_file() {
    let tmp = root("refused-sink");
    let shape = Shape { capacity: 16, tier0: Some(MAX_ERROR), n: 40, composite: false };
    // a gap under Tier 0 refuses the build: the sink must have got nothing
    let mut w = streaming(shape, &tmp, 512);
    for i in [0u32, 1, 3] {
        w.push(id(i), &curve_of(i, 40, 2, false)).unwrap();
    }
    let mut out = Vec::new();
    assert!(w.finish_to(&mut out).is_err());
    assert!(out.is_empty());
    assert_eq!(entries(&tmp), 0);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// The one million entity identity the issue asks for. It takes minutes, so it runs on request:
/// `cargo test -p pvec-facade --features unstable-stream --release --test issue_e31_streaming_bounds -- --ignored`.
#[test]
#[ignore = "one million entities"]
fn issue_e31_identity_holds_at_one_million_entities() {
    let tmp = root("million");
    let n = 1_000_000u32;
    let bounds = true_bounds(n, 4, false);
    let mut reference = PvecWriter::new_indexed(manifest(bounds), 32_768, Some(MAX_ERROR))
        .unwrap()
        .with_spill(&tmp, 64 << 20)
        .unwrap();
    let mut w =
        PvecWriter::new_streaming(manifest(wrong()), 32_768, Some(MAX_ERROR), &tmp, 64 << 20).unwrap();
    for i in 0..n {
        let c = curve_of(i, n, 4, false);
        reference.push(id(i), &c).unwrap();
        w.push(id(i), &c).unwrap();
    }
    assert!(outcome(reference).unwrap() == outcome(w).unwrap());
    let _ = std::fs::remove_dir_all(&tmp);
}
