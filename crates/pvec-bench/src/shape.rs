//! The shapes the corpus generator draws, their counts by capability, and the one function that turns a list
//! of them into a `.pvec` artifact through the production writer.

use pvec_container::blocks::advanced::SplineSpec;
use pvec_container::directory::STRADDLER_CELL_FIRST;
use pvec_container::source::MemorySource;
use pvec_container::spill_writer::SpillWriter;
use pvec_container::writer::{ContainerWriter, EntityMeta, WriteError, WriterConfig, WriterOptions};
use pvec_container::{BlockId, Bounds, ContainerReader, LengthUnit, Limits, Metadata, ReaderConfig};
use pvec_entity::EntityId;
use pvec_stream::{
    Aabb, CELL_CAPACITY, EntityBox, LongEntity, PayloadRef, STRADDLER_FACTOR, Tier0Builder, Tier0Params,
    build_directory, build_straddlers, classify, payload_cells, scan_payloads, tier0_blocks,
};
use pvec_testkit::raster_file::{RasterIn, raster_file};
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::TAU;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};

/// Sub-block target a sweep pins; zero leaves the environment variable in charge.
pub static LEAF_SUBBLOCK_BYTES: AtomicU32 = AtomicU32::new(0);

/// Entity order a sweep writes in: 0 as generated, 1 Hilbert, 2 slabs.
pub static LEAF_ORDER: AtomicU8 = AtomicU8::new(0);

/// A B-spline: the numbers that vary together per curve.
#[derive(Clone, Debug, PartialEq)]
pub struct SplineData {
    /// Degree.
    pub degree: usize,
    /// Knots with multiplicities, `control points + degree + 1` of them.
    pub knots: Vec<f64>,
    /// X of each control point.
    pub x: Vec<f64>,
    /// Y of each control point.
    pub y: Vec<f64>,
    /// Weights, which makes the curve rational.
    pub weights: Option<Vec<f64>>,
}

/// One drawn entity, in the vocabulary of the hot and advanced blocks.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// A segment.
    Line([f64; 2], [f64; 2]),
    /// A polyline of at least two vertices.
    Polyline(Vec<[f64; 2]>),
    /// A circle or arc: centre, radius, start angle and signed sweep.
    Arc {
        /// Centre.
        centre: [f64; 2],
        /// Radius.
        radius: f64,
        /// Start angle and signed sweep in radians.
        start_sweep: [f64; 2],
    },
    /// An ellipse or arc of one: centre, semi-axes, rotation, start angle and signed sweep.
    Ellipse {
        /// Centre.
        centre: [f64; 2],
        /// The two semi-axes.
        radii: [f64; 2],
        /// Rotation, start angle and signed sweep in radians.
        angles: [f64; 3],
    },
    /// A B-spline, rational when it has weights.
    Spline(Box<SplineData>),
}

impl Shape {
    /// The registry capability this shape exercises: a full circle is a circle, a partial one a trimmed curve.
    pub fn capability(&self) -> &'static str {
        match self {
            Shape::Line(..) => "line",
            Shape::Polyline(_) => "polyline",
            Shape::Arc { start_sweep, .. } if start_sweep[1].abs() == TAU => "circle",
            Shape::Ellipse { angles, .. } if angles[2].abs() == TAU => "ellipse",
            Shape::Arc { .. } | Shape::Ellipse { .. } => "trimmed_curve",
            Shape::Spline(s) if s.weights.is_some() => "rational_b_spline_curve",
            Shape::Spline(_) => "b_spline_curve",
        }
    }

    /// A box that holds the shape: exact for lines and polylines, the circle's box for an arc, the box of the
    /// larger semi-axis for an ellipse, the control hull for a spline. It uses no trigonometry, so it is the
    /// same on every machine.
    pub fn bounds(&self) -> [f64; 4] {
        fn hull(pts: impl Iterator<Item = [f64; 2]>) -> [f64; 4] {
            pts.fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| {
                [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
            })
        }
        match self {
            Shape::Line(a, b) => hull([*a, *b].into_iter()),
            Shape::Polyline(p) => hull(p.iter().copied()),
            Shape::Arc { centre: c, radius: r, .. } => [c[0] - r, c[1] - r, c[0] + r, c[1] + r],
            Shape::Ellipse { centre: c, radii, .. } => {
                let m = radii[0].max(radii[1]);
                [c[0] - m, c[1] - m, c[0] + m, c[1] + m]
            }
            Shape::Spline(s) => hull(s.x.iter().zip(&s.y).map(|(x, y)| [*x, *y])),
        }
    }
}

/// Counts by capability name, and the box of everything.
pub fn summarise(shapes: &[Shape]) -> (BTreeMap<&'static str, u64>, [f64; 4]) {
    let mut counts = BTreeMap::new();
    let mut all = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for s in shapes {
        accumulate(&mut counts, &mut all, s);
    }
    (counts, all)
}

/// Adds one shape to the counts and the box of [`summarise`].
pub fn accumulate(counts: &mut BTreeMap<&'static str, u64>, all: &mut [f64; 4], s: &Shape) {
    *counts.entry(s.capability()).or_insert(0) += 1;
    let b = s.bounds();
    *all = [all[0].min(b[0]), all[1].min(b[1]), all[2].max(b[2]), all[3].max(b[3])];
}

fn eid(i: usize) -> EntityId {
    EntityId::new(u32::try_from(i).expect("fewer than 2^32 entities")).expect("an entity id")
}

fn aabb(b: [f64; 4]) -> Aabb {
    Aabb::new([b[0], b[1]], [b[2], b[3]]).expect("a box")
}

fn to_bounds(b: [f64; 4]) -> Bounds {
    Bounds { min: [b[0], b[1]], max: [b[2], b[3]] }
}

fn push(w: &mut ContainerWriter, id: usize, cell: u32, shape: &Shape) -> Result<(), WriteError> {
    let meta = EntityMeta { id: eid(id), style: 0, cell, bounds: to_bounds(shape.bounds()) };
    match shape {
        Shape::Line(a, b) => w.push_line(meta, *a, *b),
        Shape::Polyline(p) => w.push_polyline(meta, p),
        Shape::Arc { centre, radius, start_sweep } => w.push_circle_arc(meta, *centre, *radius, *start_sweep),
        Shape::Ellipse { centre, radii, angles } => w.push_ellipse_arc(meta, *centre, *radii, *angles),
        Shape::Spline(s) => {
            let spec = SplineSpec {
                degree: s.degree,
                knots: &s.knots,
                x: &s.x,
                y: &s.y,
                weights: s.weights.as_deref(),
                closed: false,
                periodic: false,
            };
            w.push_spline(meta, spec)
        }
    }
}

/// [`push`] for the spill writer, whose pushes have the same names and arguments but another type.
pub fn push_spill(w: &mut SpillWriter, id: usize, cell: u32, shape: &Shape) -> Result<(), String> {
    let meta = EntityMeta { id: eid(id), style: 0, cell, bounds: to_bounds(shape.bounds()) };
    match shape {
        Shape::Line(a, b) => w.push_line(meta, *a, *b),
        Shape::Polyline(p) => w.push_polyline(meta, p),
        Shape::Arc { centre, radius, start_sweep } => w.push_circle_arc(meta, *centre, *radius, *start_sweep),
        Shape::Ellipse { centre, radii, angles } => w.push_ellipse_arc(meta, *centre, *radii, *angles),
        Shape::Spline(s) => w.push_spline(
            meta,
            SplineSpec {
                degree: s.degree,
                knots: &s.knots,
                x: &s.x,
                y: &s.y,
                weights: s.weights.as_deref(),
                closed: false,
                periodic: false,
            },
        ),
    }
    .map_err(|e| format!("entity {id} ({}): {e}", shape.capability()))
}

/// Writes `shapes` as one artifact: ids are the indices, B-splines go to the advanced set (cell 0), everything
/// else to the hot blocks under a spatial directory, and the entities that span many cells go through the
/// straddler strategy (P5.3b: lay out once to learn the block ids, then again with the lists). With
/// `tier0_max_error` the file also carries a Tier 0 block per index leaf (P5.4b), previews held to that error
/// in source units; without it the bytes are the corpus's, unchanged.
///
/// The leaf holds `CELL_CAPACITY` entities, and the capacity is halved until no block of the file is over
/// 16 MiB, a quarter of what the browser preset of the limits allows a block. A leaf of long polylines
/// would otherwise be one block the reader's limits refuse (the container's layout rule allows one hot
/// block of a kind per cell, so a leaf cannot be cut into two). The corpus never triggers it.
pub fn artifact(
    shapes: &[Shape],
    unit: LengthUnit,
    producer: &str,
    options: WriterOptions,
    tier0_max_error: Option<f64>,
) -> Result<Vec<u8>, String> {
    artifact_with_rasters(shapes, unit, producer, options, tier0_max_error, &[])
}

/// [`artifact`] with `rasters` written after the geometry (pvec#220, the measurement of the raster plan): the
/// placement stream and the raster blocks of `pvec_testkit::raster_file`, so the file is the one the
/// reader would get from a producer. Without rasters the bytes are `artifact`'s.
pub fn artifact_with_rasters(
    shapes: &[Shape],
    unit: LengthUnit,
    producer: &str,
    options: WriterOptions,
    tier0_max_error: Option<f64>,
    rasters: &[RasterIn],
) -> Result<Vec<u8>, String> {
    const CEILING: u32 = 16 << 20;
    let mut capacity = CELL_CAPACITY;
    loop {
        let bytes = artifact_at(shapes, unit, producer, options, tier0_max_error, capacity, rasters)?;
        let config = {
            let mut built = ReaderConfig::default();
            built.limits = Limits { max_block_bytes: u32::MAX, ..Limits::DEFAULT };
            built
        };
        let r =
            ContainerReader::open(MemorySource::new(bytes.as_slice()), config).map_err(|e| e.to_string())?;
        if capacity == 1 || r.entries().iter().all(|e| e.uncompressed_length <= CEILING) {
            return Ok(bytes);
        }
        capacity /= 2;
    }
}

/// [`artifact`] at a chosen leaf capacity, without the loop that halves it for a block over the ceiling: a consumer that
/// wants a mid-sized file cut into small leaves (libviprs/maplibre-pvec#125) writes it with this.
pub fn artifact_at(
    shapes: &[Shape],
    unit: LengthUnit,
    producer: &str,
    options: WriterOptions,
    tier0_max_error: Option<f64>,
    cell_capacity: u32,
    rasters: &[RasterIn],
) -> Result<Vec<u8>, String> {
    let order = LEAF_ORDER.load(Ordering::Relaxed);
    let ordered: Vec<Shape>;
    let shapes = if order == 0 {
        shapes
    } else {
        let boxes: Vec<[f64; 4]> = shapes.iter().map(Shape::bounds).collect();
        let all = boxes
            .iter()
            .fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |u, b| {
                [u[0].min(b[0]), u[1].min(b[1]), u[2].max(b[2]), u[3].max(b[3])]
            });
        let unit = |v: f64, lo: f64, hi: f64| ((v - lo) / (hi - lo).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
        let cell = |b: &[f64; 4]| {
            let (x, y) =
                (unit((b[0] + b[2]) / 2.0, all[0], all[2]), unit((b[1] + b[3]) / 2.0, all[1], all[3]));
            ((x * 65535.0) as u32, (y * 65535.0) as u32)
        };
        let slabs = (shapes.len() as f64 / f64::from(CELL_CAPACITY)).sqrt().ceil().max(1.0) as u32;
        let mut keyed: Vec<(u64, u64, usize)> = boxes
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let (x, y) = cell(b);
                match order {
                    1 => (pvec_container::blocks::raster::hilbert_key(1 << 16, x, y), 0, i),
                    _ => (u64::from((x * slabs) >> 16), u64::from(y), i),
                }
            })
            .collect();
        keyed.sort_unstable();
        let reordered: Vec<Shape> = keyed.into_iter().map(|k| shapes[k.2].clone()).collect();
        ordered = reordered;
        ordered.as_slice()
    };
    let (_, all) = summarise(shapes);
    let config = WriterConfig {
        unit,
        metadata: Metadata {
            producer_id: "pvec-bench".into(),
            producer_version: producer.into(),
            corpus_revision: None,
        },
        bounds: Some(to_bounds(all)),
        capabilities: Vec::new(),
    };
    let hot: Vec<EntityBox> = shapes
        .iter()
        .enumerate()
        .filter(|(_, s)| !matches!(s, Shape::Spline(_)))
        .map(|(i, s)| EntityBox { id: eid(i), bounds: aabb(s.bounds()) })
        .collect();
    let classified = classify(&hot, STRADDLER_FACTOR, cell_capacity).ok().filter(|c| !c.local.is_empty());
    let (local, long) = match &classified {
        Some(c) => (c.local.as_slice(), c.long.as_slice()),
        None => (hot.as_slice(), &[][..]),
    };
    let built = build_directory(local, cell_capacity).expect("a directory");
    let leaves = match tier0_max_error {
        None => Vec::new(),
        Some(max_error) => {
            let count = u32::try_from(shapes.len()).map_err(|_| "too many entities".to_string())?;
            let mut plan = Tier0Builder::new(count, Tier0Params { max_error }).map_err(|e| e.to_string())?;
            for (i, s) in shapes.iter().enumerate() {
                let curve = crate::part21::curve(s).map_err(|e| format!("entity {i}: {e}"))?;
                plan.add_curve(eid(i), &curve).map_err(|e| format!("entity {i}: {e}"))?;
            }
            let plan = plan.finish().map_err(|e| e.to_string())?;
            tier0_blocks(&plan, local, &built.cells).map_err(|e| e.to_string())?
        }
    };
    let mut cell_of: HashMap<u32, u32> =
        local.iter().zip(&built.cells).map(|(e, c)| (e.id.index(), c.get())).collect();
    if let Some(c) = classified.as_ref().filter(|c| !c.long.is_empty()) {
        let placeholder = |e: &EntityBox| LongEntity {
            id: e.id,
            bounds: e.bounds,
            payload: PayloadRef { block_id: BlockId(0), slot: 0 },
        };
        let first: Vec<LongEntity> = long.iter().map(placeholder).collect();
        for (id, cell) in payload_cells(&c.scale, &first).expect("payload cells") {
            assert!(cell >= STRADDLER_CELL_FIRST);
            cell_of.insert(id.index(), cell);
        }
    }
    let lay_out = |lists: Option<(u32, Vec<u8>)>| -> Result<Vec<u8>, String> {
        let mut w = ContainerWriter::with_options(config.clone(), options);
        let pinned = LEAF_SUBBLOCK_BYTES.load(Ordering::Relaxed);
        let from_env =
            std::env::var("PVEC_BENCH_LEAF_SUBBLOCK_BYTES").ok().and_then(|v| v.parse::<u32>().ok());
        if let Some(bytes) = (pinned != 0).then_some(pinned).or(from_env) {
            w.leaf_subblock_bytes(bytes);
        }
        for (i, s) in shapes.iter().enumerate() {
            let cell = if matches!(s, Shape::Spline(_)) { 0 } else { cell_of[&(i as u32)] };
            push(&mut w, i, cell, s).map_err(|e| format!("entity {i} ({}): {e}", s.capability()))?;
        }
        w.set_spatial_directory(
            built.nodes,
            Bounds { min: built.bounds.min(), max: built.bounds.max() },
            built.bytes.clone(),
        )
        .expect("directory");
        for t in &leaves {
            let bounds = Bounds { min: t.bounds.min(), max: t.bounds.max() };
            w.push_tier0_leaf(t.cell.get(), t.count, bounds, t.bytes.clone()).expect("a tier 0 block");
        }
        if let Some((entries, bytes)) = lists {
            let world = long.iter().skip(1).fold(long[0].bounds, |u, e| {
                aabb([
                    u.min()[0].min(e.bounds.min()[0]),
                    u.min()[1].min(e.bounds.min()[1]),
                    u.max()[0].max(e.bounds.max()[0]),
                    u.max()[1].max(e.bounds.max()[1]),
                ])
            });
            w.set_straddler_lists(entries, Bounds { min: world.min(), max: world.max() }, bytes)
                .expect("lists");
        }
        if rasters.is_empty() {
            w.finish().map_err(|e| e.to_string())
        } else {
            Ok(raster_file(w, rasters, 1 << 20))
        }
    };
    let Some(c) = classified.as_ref().filter(|c| !c.long.is_empty()) else {
        return lay_out(None);
    };
    let first = lay_out(None)?;
    let reader =
        ContainerReader::open(MemorySource::new(first), ReaderConfig::default()).expect("first pass");
    let slots: HashMap<u32, PayloadRef> =
        scan_payloads(&reader).expect("slots").into_iter().map(|s| (s.id.index(), s.payload)).collect();
    let placed: Vec<LongEntity> = long
        .iter()
        .map(|e| LongEntity { id: e.id, bounds: e.bounds, payload: slots[&e.id.index()] })
        .collect();
    let lists = build_straddlers(&c.scale, &placed).expect("lists");
    lay_out(Some((lists.entries, lists.bytes)))
}

/// The shapes an artifact holds, in entity order, read back through the reference reader. This is how the
/// Part 21 and STEP-HDF arms get exactly the geometry the `.pvec` arm holds: every arm starts from the one
/// artifact. A composite curve is refused, since the corpus has none.
pub fn from_artifact(artifact: &[u8]) -> Result<Vec<Shape>, String> {
    use pvec_testkit::reference::{ReadEntity, read};
    let opened = read(artifact).map_err(|e| e.to_string())?;
    let mut entities: Vec<&ReadEntity> = opened.entities.iter().collect();
    entities.sort_by_key(|e| e.id());
    entities
        .into_iter()
        .map(|e| match e {
            ReadEntity::Line { a, b, .. } => Ok(Shape::Line(*a, *b)),
            ReadEntity::Polyline { x, y, .. } => {
                Ok(Shape::Polyline(x.iter().zip(y).map(|(x, y)| [*x, *y]).collect()))
            }
            ReadEntity::CircleArc { centre, radius, start_sweep, .. } => {
                Ok(Shape::Arc { centre: *centre, radius: *radius, start_sweep: *start_sweep })
            }
            ReadEntity::EllipseArc { centre, radii, angles, .. } => {
                Ok(Shape::Ellipse { centre: *centre, radii: *radii, angles: *angles })
            }
            ReadEntity::Spline { degree, knots, x, y, weights, .. } => {
                Ok(Shape::Spline(Box::new(SplineData {
                    degree: *degree,
                    knots: knots.clone(),
                    x: x.clone(),
                    y: y.clone(),
                    weights: weights.clone(),
                })))
            }
            ReadEntity::Composite { id, .. } => {
                Err(format!("entity {id}: a composite curve is not in the corpus"))
            }
        })
        .collect()
}
