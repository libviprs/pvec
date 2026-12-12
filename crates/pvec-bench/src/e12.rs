//! The generators of the corpus entries that are more than one seeded pass (issue pvec#332, E1.2): one complex block
//! placed many times, two revisions of a drawing, and a chain of three revisions with a key per entity. Like
//! `models`, everything goes through basic arithmetic and `round` only, so the same seed gives the same bits on
//! arm64 and on x86_64.

use crate::models::{Model, Rng, arc, circle, ellipse, line, r3, rectangle, route, shapes, spline};
use crate::shape::{Shape, SplineData};
use pvec_geometry::Transform2;
use std::collections::HashMap;
use std::f64::consts::TAU;

/// Shapes in the prototype block of `repeated-blocks`.
pub const PROTOTYPE_SHAPES: usize = 40;

/// One block and where it is placed: the prototype and the placement list vary together, and the flattened
/// entry is their product (libviprs/libviprs#1832 prices the instanced form from the two).
pub struct Blocks {
    /// The block, in its own coordinates.
    pub prototype: Vec<Shape>,
    /// One affine placement per instance, validated by `Transform2`.
    pub placements: Vec<Transform2>,
}

impl Blocks {
    /// A prototype of [`PROTOTYPE_SHAPES`] shapes in a 2 m square, and `n` placements on a grid: a quarter-turn
    /// rotation and a millimetre-rounded offset each.
    pub fn new(n: usize, seed: u64) -> Blocks {
        let mut rng = Rng(seed);
        let mut prototype = Vec::with_capacity(PROTOTYPE_SHAPES);
        prototype.push(rectangle(0.0, 0.0, 2000.0, 2000.0));
        while prototype.len() < PROTOTYPE_SHAPES {
            let (x, y) = (rng.between(100.0, 1900.0), rng.between(100.0, 1900.0));
            prototype.push(match rng.pick(&[40, 15, 15, 15, 10, 5]) {
                0 => line(x, y, x + rng.between(-400.0, 400.0), y + rng.between(-400.0, 400.0)),
                1 => route(&mut rng, x, y, (1, 4), 600.0),
                2 => circle(x, y, rng.between(30.0, 200.0)),
                3 => arc(x, y, rng.between(100.0, 500.0), 90 * rng.below(4), 90),
                4 => ellipse(
                    x,
                    y,
                    rng.between(100.0, 400.0),
                    rng.between(50.0, 200.0),
                    15 * rng.below(12),
                    0,
                    360,
                ),
                _ => spline(&mut rng, 3, (4, 3), x, y, 200.0, false),
            });
        }
        let nx = (1..).find(|k| k * k >= n).unwrap_or(1);
        const QUARTER_TURNS: [[f64; 4]; 4] =
            [[1.0, 0.0, 0.0, 1.0], [0.0, -1.0, 1.0, 0.0], [-1.0, 0.0, 0.0, -1.0], [0.0, 1.0, -1.0, 0.0]];
        let placements = (0..n)
            .map(|i| {
                let [a, b, c, d] = QUARTER_TURNS[rng.below(4) as usize];
                let tx = r3((i % nx) as f64 * 2500.0 + rng.between(0.0, 400.0));
                let ty = r3((i / nx) as f64 * 2500.0 + rng.between(0.0, 400.0));
                Transform2::new([a, b, c, d, tx, ty]).expect("a quarter turn and a translation")
            })
            .collect();
        Blocks { prototype, placements }
    }

    /// Every placement of every prototype shape, placement by placement.
    pub fn flatten(&self) -> Vec<Shape> {
        let mut out = Vec::with_capacity(self.prototype.len() * self.placements.len());
        for t in &self.placements {
            out.extend(self.prototype.iter().map(|s| place(s, t.matrix())));
        }
        out
    }
}

/// `shape` under the rotation by a multiple of a quarter turn and the translation in `m` (`[a, b, c, d, tx, ty]`).
fn place(shape: &Shape, m: [f64; 6]) -> Shape {
    let at = |p: [f64; 2]| [r3(m[0] * p[0] + m[1] * p[1] + m[4]), r3(m[2] * p[0] + m[3] * p[1] + m[5])];
    // the turn as an angle: (a, c) is the image of the x axis
    let turn = match (m[0], m[2]) {
        (1.0, _) => 0.0,
        (_, 1.0) => TAU / 4.0,
        (-1.0, _) => TAU / 2.0,
        _ => 3.0 * (TAU / 4.0),
    };
    match shape {
        Shape::Line(a, b) => Shape::Line(at(*a), at(*b)),
        Shape::Polyline(p) => Shape::Polyline(p.iter().map(|q| at(*q)).collect()),
        Shape::Arc { centre, radius, start_sweep } => Shape::Arc {
            centre: at(*centre),
            radius: *radius,
            start_sweep: [start_sweep[0] + turn, start_sweep[1]],
        },
        Shape::Ellipse { centre, radii, angles } => Shape::Ellipse {
            centre: at(*centre),
            radii: *radii,
            angles: [angles[0] + turn, angles[1], angles[2]],
        },
        Shape::Spline(s) => {
            let (x, y): (Vec<f64>, Vec<f64>) =
                s.x.iter()
                    .zip(&s.y)
                    .map(|(x, y)| {
                        let p = at([*x, *y]);
                        (p[0], p[1])
                    })
                    .unzip();
            Shape::Spline(Box::new(SplineData { x, y, ..(**s).clone() }))
        }
    }
}

/// One revision of a drawing: its shapes, a key for each, and what changed since the revision before.
#[derive(Default)]
pub struct Revision {
    /// The shapes, in drawing order.
    pub shapes: Vec<Shape>,
    /// A key per shape that names it across revisions: the source it comes from in the high bits, the part in the low 16.
    pub keys: Vec<u64>,
    /// Sources drawn in this revision.
    pub sources: u64,
    /// Sources whose geometry changed since the revision before.
    pub edited: u64,
    /// Sources the revision before had and this one does not.
    pub erased: u64,
    /// Sources this revision has and no revision before it had.
    pub added: u64,
    /// Sources erased earlier and drawn again.
    pub redrawn: u64,
    /// Derived sources whose number of parts changed.
    pub parts_changed: u64,
}

/// `n` entities at two source revisions: the second takes each entity from the first with probability 9 in 10 and
/// otherwise from a drawing of another seed, so about 90% of the entities are shared (by position, the key of
/// a drawing that is only recompiled).
pub fn two_revisions(n: usize, seed: u64) -> [Revision; 2] {
    let first = shapes(Model::Architectural, n, seed);
    let other = shapes(Model::Architectural, n, seed ^ 0x5eed);
    let mut pick = Rng(seed.wrapping_add(7));
    let second: Vec<Shape> = first
        .iter()
        .zip(&other)
        .map(|(a, b)| if pick.below(10) < 9 { a.clone() } else { b.clone() })
        .collect();
    let keys: Vec<u64> = (0..n as u64).collect();
    let changed = first.iter().zip(&second).filter(|(a, b)| a != b).count() as u64;
    let rev = |shapes: Vec<Shape>, edited| Revision {
        shapes,
        keys: keys.clone(),
        sources: n as u64,
        edited,
        ..Revision::default()
    };
    [rev(first, 0), rev(second, changed)]
}

/// `sources` sources drawn at three revisions. The second edits 1% of them, erases 1% and adds 1%. The third
/// draws the erased ones again, and changes the number of parts of 1% of the sources that are derived (hatch).
pub fn revision_chain(sources: usize, seed: u64) -> [Revision; 3] {
    let s = sources as u64;
    let hundredth = s / 100;
    // a source's own stream decides what it is, so editing one never moves another
    let stream = |id: u64| Rng(seed ^ id.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let derived = |id: u64| stream(id).below(10) >= 6;
    let mut order: Vec<u64> = (0..s).collect();
    let mut pick = Rng(seed ^ 0x51);
    for i in (1..order.len()).rev() {
        order.swap(i, pick.below(i as u64 + 1) as usize);
    }
    let edited = &order[..hundredth as usize];
    let erased = &order[hundredth as usize..2 * hundredth as usize];
    let reparted: Vec<u64> = order[2 * hundredth as usize..]
        .iter()
        .copied()
        .filter(|id| derived(*id))
        .take(hundredth as usize)
        .collect();
    let total = s + hundredth;
    // the shapes of one source: a single shape, or a hatch of 2 to 8 parts (a derived source), `extra` more of them;
    // `variant` redraws it
    let source = |id: u64, variant: u64, extra: u64| -> Vec<Shape> {
        let mut rng = stream(id);
        let parts = {
            rng.below(10);
            2 + rng.below(7)
        };
        let (x, y) = ((id % 250) as f64 * 3000.0, (id / 250) as f64 * 3000.0);
        let mut rng = Rng(rng.next() ^ variant.wrapping_mul(0xD6E8_FEB8_6659_FD93));
        let (x, y) = (x + rng.between(0.0, 1500.0), y + rng.between(0.0, 1500.0));
        if !derived(id) {
            return vec![match rng.below(3) {
                0 => rectangle(x, y, rng.between(400.0, 2400.0), rng.between(400.0, 2400.0)),
                1 => circle(x, y, rng.between(150.0, 600.0)),
                _ => line(x, y, x + rng.between(50.0, 1400.0), y + rng.between(0.0, 800.0)),
            }];
        }
        let gap = rng.between(30.0, 80.0);
        (0..parts + extra).map(|k| line(x, y + k as f64 * gap, x + 1200.0, y + k as f64 * gap)).collect()
    };
    let draw = |present: &dyn Fn(u64) -> bool, variant: &dyn Fn(u64) -> u64, extra: &dyn Fn(u64) -> u64| {
        let (mut shapes, mut keys, mut count) = (Vec::new(), Vec::new(), 0u64);
        for id in (0..total).filter(|id| present(*id)) {
            count += 1;
            for (part, shape) in source(id, variant(id), extra(id)).into_iter().enumerate() {
                shapes.push(shape);
                keys.push(id << 16 | part as u64);
            }
        }
        (shapes, keys, count)
    };
    let (s1, k1, c1) = draw(&|id| id < s, &|_| 0, &|_| 0);
    let (s2, k2, c2) = draw(&|id| !erased.contains(&id), &|id| u64::from(edited.contains(&id)), &|_| 0);
    let (s3, k3, c3) =
        draw(&|_| true, &|id| u64::from(edited.contains(&id)), &|id| u64::from(reparted.contains(&id)));
    [
        Revision { shapes: s1, keys: k1, sources: c1, ..Revision::default() },
        Revision {
            shapes: s2,
            keys: k2,
            sources: c2,
            edited: hundredth,
            erased: hundredth,
            added: hundredth,
            ..Revision::default()
        },
        Revision {
            shapes: s3,
            keys: k3,
            sources: c3,
            redrawn: hundredth,
            parts_changed: reparted.len() as u64,
            ..Revision::default()
        },
    ]
}

/// How many entities of `now` have a key of `before` and the same shape: the entities a recompile would carry over.
pub fn shared(before: &Revision, now: &Revision) -> u64 {
    let old: HashMap<u64, &Shape> = before.keys.iter().copied().zip(&before.shapes).collect();
    now.keys.iter().zip(&now.shapes).filter(|(k, s)| old.get(*k) == Some(s)).count() as u64
}
