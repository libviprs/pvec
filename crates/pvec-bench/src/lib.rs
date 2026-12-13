//! The benchmark corpus of phase 8 (issue P8.1): a fixed, named set of `.pvec` artifacts that every
//! later phase 8 benchmark measures on, with a lock file that pins each one.
//!
//! An entry is either one of the `r0-open` known-truth fixtures run through the P2.4 generator, or a
//! synthetic drawing from [`models`] and a seed. Nothing is stored: the vendored bundle and the seeds
//! are the corpus, and [`build`] rebuilds any entry from them with no converter, no network and no
//! process. `benches/corpus/CORPUS.md` says what each class is, and `benches/corpus/corpus.lock.json`
//! pins every entry by digest.

pub mod dump;
pub mod e12;
pub mod geometry_bench;
pub mod harness;
pub mod layout_bench;
pub mod lock;
pub mod models;
pub mod part21;
pub mod prefetch_bench;
pub mod progressive_bench;
pub mod raster_bench;
pub mod shape;
pub mod step_bench;
pub mod tier0_cost;

use e12::{Blocks, PROTOTYPE_SHAPES, Revision, revision_chain, two_revisions};
use models::Model;
use pvec_container::Metadata;
use pvec_container::integrity::Sha256;
use pvec_container::source::BlockSource;
use pvec_container::spill::{SpillError, Store};
use pvec_container::spill_writer::{ByteSink, SpillWriter};
use pvec_container::writer::WriterConfig;
use pvec_container::writer::WriterOptions;
use pvec_container::{Bounds, ContainerReader, LengthUnit, ReadError};
use pvec_corpus::sha256::hex_digest;
use pvec_corpus::{Bundle, CorpusError};
use pvec_stream::CELL_CAPACITY;
use pvec_testkit::generate::{generate_all, generate_all_with};
use pvec_testkit::reference::{ReadEntity, read};
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::sync::Arc;

/// The generator's version. Change it when a model changes, so a stale lock cannot match.
pub const GENERATOR: &str = "pvec-bench-corpus/1";

/// The twelve corpus classes, by the name the lock file and `CORPUS.md` use.
pub const CLASSES: [&str; 12] = [
    "synthetic-known-truth",
    "pathological",
    "architectural",
    "mep",
    "industrial",
    "huge-coordinate",
    "spline-heavy",
    "hatch-text",
    "raster-mix",
    "repeated-blocks",
    "synthetic-scale",
    "revisions",
];

/// Viewports recorded per entry.
pub const VIEWPORTS: usize = 200;

/// Fetches the advanced `chunks` a viewport needs and walks their curves, returning how many it saw. The
/// blocks of up to 16 MiB of chunks go to one `read_blocks` call, so the planner coalesces neighbouring
/// chunks into the same ranges (the request cap is 16 MiB anyway), and each chunk is then opened from the cache.
pub fn read_advanced<S: BlockSource>(r: &ContainerReader<S>, chunks: &[usize]) -> Result<usize, ReadError> {
    const BATCH: u64 = 16 << 20;
    let (mut seen, mut batch, mut ids, mut stored) = (0, Vec::new(), Vec::new(), 0u64);
    for (i, &c) in chunks.iter().enumerate() {
        let six = r.advanced_chunk_blocks(&[c])?;
        stored += six.iter().map(|id| u64::from(r.entries()[id.0 as usize].stored_length)).sum::<u64>();
        ids.extend(six);
        batch.push(c);
        if stored >= BATCH || i + 1 == chunks.len() {
            r.read_blocks(&ids)?;
            for c in batch.drain(..) {
                if let Some(set) = r.advanced(c)? {
                    seen += set.view()?.len();
                }
            }
            ids.clear();
            stored = 0;
        }
    }
    Ok(seen)
}

/// One synthetic entry: what to draw, how many, from which seed.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// The entry name, which names its file `<name>.pvec`.
    pub name: &'static str,
    /// The class name, one of [`CLASSES`].
    pub class: &'static str,
    /// What the generator draws.
    pub model: Model,
    /// How many entities.
    pub entities: usize,
    /// The splitmix64 seed.
    pub seed: u64,
    /// Generated on demand and never stored or checked by the default tests (the 10^7 case).
    pub on_demand: bool,
}

/// The synthetic entries. The first column of the ladder is the architectural plan at 10^3, 10^5, 10^6
/// and 10^7 entities; the other classes have their own sizes.
pub const SPECS: [Spec; 16] = [
    Spec {
        name: "pathological-1e3",
        class: "pathological",
        model: Model::Pathological,
        entities: 1_000,
        seed: 0x0b01,
        on_demand: false,
    },
    Spec {
        name: "architectural-1e3",
        class: "architectural",
        model: Model::Architectural,
        entities: 1_000,
        seed: 0xa103,
        on_demand: false,
    },
    Spec {
        name: "architectural-1e5",
        class: "architectural",
        model: Model::Architectural,
        entities: 100_000,
        seed: 0xa105,
        on_demand: false,
    },
    Spec {
        name: "architectural-1e6",
        class: "architectural",
        model: Model::Architectural,
        entities: 1_000_000,
        seed: 0xa106,
        on_demand: false,
    },
    Spec {
        name: "architectural-1e7",
        class: "architectural",
        model: Model::Architectural,
        entities: 10_000_000,
        seed: 0xa107,
        on_demand: true,
    },
    Spec {
        name: "mep-1e5",
        class: "mep",
        model: Model::Mep,
        entities: 100_000,
        seed: 0x3e05,
        on_demand: false,
    },
    Spec {
        name: "industrial-1e5",
        class: "industrial",
        model: Model::Industrial,
        entities: 100_000,
        seed: 0x1d05,
        on_demand: false,
    },
    Spec {
        name: "huge-coordinate-1e5",
        class: "huge-coordinate",
        model: Model::HugeCoordinate,
        entities: 100_000,
        seed: 0x4c05,
        on_demand: false,
    },
    Spec {
        name: "spline-heavy-1e5",
        class: "spline-heavy",
        model: Model::SplineHeavy,
        entities: 100_000,
        seed: 0x5b05,
        on_demand: false,
    },
    Spec {
        name: "spline-heavy-1e6",
        class: "spline-heavy",
        model: Model::SplineHeavy,
        entities: 1_000_000,
        seed: 0x5b06,
        on_demand: false,
    },
    Spec {
        name: "hatch-text-1e5",
        class: "hatch-text",
        model: Model::HatchText,
        entities: 100_000,
        seed: 0x7e05,
        on_demand: false,
    },
    Spec {
        name: "raster-mix",
        class: "raster-mix",
        model: Model::RasterMix,
        entities: 100_000,
        seed: 0xa5a5,
        on_demand: false,
    },
    Spec {
        name: "repeated-blocks-1e5",
        class: "repeated-blocks",
        model: Model::RepeatedBlocks,
        entities: 100_000,
        seed: 0x2b05,
        on_demand: false,
    },
    Spec {
        name: "synthetic-1e8",
        class: "synthetic-scale",
        model: Model::Synthetic,
        entities: 100_000_000,
        seed: 0x5e08,
        on_demand: true,
    },
    Spec {
        name: "two-revisions",
        class: "revisions",
        model: Model::TwoRevisions,
        entities: 100_000,
        seed: 0xe201,
        on_demand: false,
    },
    Spec {
        name: "revision-chain",
        class: "revisions",
        model: Model::RevisionChain,
        entities: 30_000,
        seed: 0xe203,
        on_demand: false,
    },
];

impl Spec {
    /// The entry with this name.
    pub fn named(name: &str) -> Option<&'static Spec> {
        SPECS.iter().find(|s| s.name == name)
    }

    /// The unit the artifact declares: the huge-coordinate class is in metres (UTM-scale offsets with
    /// millimetre detail), everything else in millimetres.
    pub fn unit(&self) -> LengthUnit {
        if self.model == Model::HugeCoordinate { LengthUnit::Metre } else { LengthUnit::Millimetre }
    }

    /// The shapes this entry draws. For an entry with revisions, those of the last one.
    pub fn shapes(&self) -> Vec<shape::Shape> {
        match self.model {
            Model::RepeatedBlocks => self.blocks().expect("blocks").flatten(),
            Model::TwoRevisions | Model::RevisionChain => {
                self.revisions().and_then(|mut r| r.pop()).expect("a revision").shapes
            }
            _ => models::shapes(self.model, self.entities, self.seed),
        }
    }

    /// Counts by capability name and the box of everything, without holding the shapes of an entry that is drawn
    /// one at a time (the 10^7 and 10^8 entries).
    pub fn summary(&self) -> (BTreeMap<&'static str, u64>, [f64; 4]) {
        if matches!(self.model, Model::RepeatedBlocks | Model::TwoRevisions | Model::RevisionChain) {
            return shape::summarise(&self.shapes());
        }
        let (mut counts, mut all) =
            (BTreeMap::new(), [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY]);
        models::for_each_shape(self.model, self.entities, self.seed, &mut |s| {
            shape::accumulate(&mut counts, &mut all, &s)
        });
        (counts, all)
    }

    /// The prototype and the placements of a repeated-blocks entry: one block per 40 entities.
    pub fn blocks(&self) -> Option<Blocks> {
        (self.model == Model::RepeatedBlocks)
            .then(|| Blocks::new(self.entities / PROTOTYPE_SHAPES, self.seed))
    }

    /// Every revision of a two-revisions or revision-chain entry, oldest first.
    pub fn revisions(&self) -> Option<Vec<Revision>> {
        match self.model {
            Model::TwoRevisions => Some(two_revisions(self.entities, self.seed).into()),
            Model::RevisionChain => Some(revision_chain(self.entities, self.seed).into()),
            _ => None,
        }
    }

    /// The artifact of one revision's shapes, its producer string naming the revision.
    pub fn revision_artifact(
        &self,
        i: usize,
        r: &Revision,
        options: WriterOptions,
    ) -> Result<Vec<u8>, String> {
        let producer = format!("{GENERATOR}/{}/{:#x}/r{i}", self.name, self.seed);
        shape::artifact(&r.shapes, self.unit(), &producer, options, None)
    }

    /// Whether the entry is only ever written (the spill writer), never built in memory or read whole.
    pub fn writer_only(&self) -> bool {
        self.model == Model::Synthetic
    }

    /// The artifact bytes, with the writer's default options.
    pub fn artifact(&self) -> Result<Vec<u8>, String> {
        self.artifact_with(WriterOptions::default())
    }

    /// The artifact bytes with the writer set to compress and seal as `options` say.
    pub fn artifact_with(&self, options: WriterOptions) -> Result<Vec<u8>, String> {
        if let Some(mut revisions) = self.revisions() {
            let last = revisions.len() - 1;
            return self.revision_artifact(last, &revisions.remove(last), options);
        }
        if self.model == Model::RasterMix {
            let shapes = self.shapes();
            let (_, all) = shape::summarise(&shapes);
            let raster = raster_bench::scan(all, &raster_bench::scan_tiles());
            let producer = format!("{GENERATOR}/{}/{:#x}", self.name, self.seed);
            return shape::artifact_with_rasters(&shapes, self.unit(), &producer, options, None, &[raster]);
        }
        let producer = format!("{GENERATOR}/{}/{:#x}", self.name, self.seed);
        shape::artifact(&self.shapes(), self.unit(), &producer, options, None)
    }
}

/// The `r0-open` fixtures the P2.4 generator can hold, as `(name, artifact)`, and the ones it cannot, as
/// `(name, kind, reason)`.
pub type KnownTruth = (Vec<(String, Vec<u8>)>, Vec<(String, &'static str, String)>);

/// Runs every vendored `r0-open` fixture through the production generator.
pub fn known_truth() -> Result<KnownTruth, CorpusError> {
    use pvec_testkit::generate::Cause;
    let (mut built, mut refused) = (Vec::new(), Vec::new());
    for o in generate_all(&Bundle::vendored()?)? {
        match o.result {
            Ok(a) => built.push((o.fixture, a.bytes)),
            Err(r) => {
                let kind = match r.cause {
                    Cause::Quarantined => "QUARANTINED",
                    Cause::NotEmitted => "NOT_EMITTED",
                    Cause::MissingCapability { .. } => "MISSING_CAPABILITY",
                    _ => "REFUSED",
                };
                refused.push((o.fixture, kind, r.to_string()));
            }
        }
    }
    Ok((built, refused))
}

/// The artifact bytes of one corpus entry, rebuilt from the generator or the vendored bundle.
pub fn build(name: &str) -> Result<Vec<u8>, String> {
    build_with(name, WriterOptions::default())
}

/// [`build`] with the writer set to compress and seal as `options` say.
pub fn build_with(name: &str, options: WriterOptions) -> Result<Vec<u8>, String> {
    if let Some(spec) = Spec::named(name) {
        return spec.artifact_with(options);
    }
    let outcomes = generate_all_with(&Bundle::vendored().map_err(|e| e.to_string())?, options)
        .map_err(|e| e.to_string())?;
    outcomes
        .into_iter()
        .find(|o| o.fixture == name)
        .ok_or_else(|| format!("{name}: not a corpus entry"))?
        .result
        .map(|a| a.bytes)
        .map_err(|r| r.to_string())
}

/// What a writer-only run produced: the SHA-256 of the artifact and its length.
pub struct Written {
    /// Lowercase hex digest of the whole artifact.
    pub sha256: String,
    /// Length in bytes.
    pub bytes: u64,
}

/// Files of the spill writer, the same ones the facade's bounded-memory writer uses.
#[path = "../../pvec/src/spill_fs.rs"]
mod spill_fs;

/// The sink of a writer-only run: it hashes what the writer lays out, counts it, and copies it to a file when asked.
struct HashSink {
    sha: Sha256,
    bytes: u64,
    tee: Option<std::io::BufWriter<std::fs::File>>,
}

impl ByteSink for HashSink {
    fn put(&mut self, bytes: &[u8]) -> Result<(), SpillError> {
        self.sha.update(bytes);
        self.bytes += bytes.len() as u64;
        match &mut self.tee {
            Some(f) => std::io::Write::write_all(f, bytes).map_err(SpillError::new),
            None => Ok(()),
        }
    }
}

/// Writes a writer-only entry through the spill writer, one shape at a time: nothing but the writer's own
/// bounded state is held, whatever the entry's size. The spill files go in a fresh directory under `scratch` and are
/// removed when the writer is dropped. With `tee` the artifact is also written to that file.
pub fn writer_only(
    name: &str,
    scratch: &std::path::Path,
    tee: Option<&std::path::Path>,
) -> Result<Written, String> {
    let spec = Spec::named(name)
        .filter(|s| s.writer_only())
        .ok_or_else(|| format!("{name}: not a writer-only entry"))?;
    write_streamed(spec, scratch, tee)
}

/// [`writer_only`] for any spec, so a test can write the same stream at a size it can afford.
pub fn write_streamed(
    spec: &Spec,
    scratch: &std::path::Path,
    tee: Option<&std::path::Path>,
) -> Result<Written, String> {
    /// What the sorter and the block builder may hold, a quarter of it each.
    const SPILL_BUDGET: usize = 256 << 20;
    let store: Store = Arc::new(spill_fs::FsStore::create(scratch).map_err(|e| e.to_string())?);
    let config = WriterConfig {
        unit: spec.unit(),
        metadata: Metadata {
            producer_id: "pvec-bench".into(),
            producer_version: format!("{GENERATOR}/{}/{:#x}", spec.name, spec.seed),
            corpus_revision: None,
        },
        bounds: None,
        capabilities: Vec::new(),
    };
    let mut w = SpillWriter::new(config, store, SPILL_BUDGET).map_err(|e| e.to_string())?;
    let (mut i, mut failed) = (0usize, None);
    models::for_each_shape(spec.model, spec.entities, spec.seed, &mut |s| {
        if failed.is_none() {
            let cell =
                if matches!(s, shape::Shape::Spline(_)) { 0 } else { (i / CELL_CAPACITY as usize) as u32 };
            failed = shape::push_spill(&mut w, i, cell, &s).err();
        }
        i += 1;
    });
    if let Some(why) = failed {
        return Err(why);
    }
    let tee = match tee {
        Some(p) => Some(std::io::BufWriter::new(std::fs::File::create(p).map_err(|e| e.to_string())?)),
        None => None,
    };
    let mut sink = HashSink { sha: Sha256::new(), bytes: 0, tee };
    w.finish_to(&mut sink).map_err(|e| e.to_string())?;
    if let Some(f) = &mut sink.tee {
        std::io::Write::flush(f).map_err(|e| e.to_string())?;
    }
    Ok(Written {
        sha256: sink.sha.finalize().iter().map(|b| format!("{b:02x}")).collect(),
        bytes: sink.bytes,
    })
}

/// Every revision of a multi-revision entry, oldest first.
pub fn build_revisions(name: &str) -> Result<Vec<Vec<u8>>, String> {
    let spec = Spec::named(name).ok_or_else(|| format!("{name}: not a corpus entry"))?;
    let revisions = spec.revisions().ok_or_else(|| format!("{name}: not a multi-revision entry"))?;
    revisions
        .iter()
        .enumerate()
        .map(|(i, r)| spec.revision_artifact(i, r, WriterOptions::default()))
        .collect()
}

/// Entity counts by capability name, read back from the artifact through the reference reader.
pub fn counts(artifact: &[u8]) -> Result<BTreeMap<String, u64>, String> {
    let opened = read(artifact).map_err(|e| e.to_string())?;
    let mut counts = BTreeMap::new();
    for e in &opened.entities {
        let name = match e {
            ReadEntity::Line { .. } => "line",
            ReadEntity::Polyline { .. } => "polyline",
            ReadEntity::CircleArc { start_sweep, .. } if start_sweep[1].abs() == TAU => "circle",
            ReadEntity::EllipseArc { angles, .. } if angles[2].abs() == TAU => "ellipse",
            ReadEntity::CircleArc { .. } | ReadEntity::EllipseArc { .. } => "trimmed_curve",
            ReadEntity::Spline { weights: Some(_), .. } => "rational_b_spline_curve",
            ReadEntity::Spline { .. } => "b_spline_curve",
            ReadEntity::Composite { .. } => "composite_curve",
        };
        *counts.entry(name.to_string()).or_insert(0) += 1;
    }
    Ok(counts)
}

/// The artifact's declared source bounds `[min_x, min_y, max_x, max_y]`.
pub fn bounds(artifact: &[u8]) -> Result<[f64; 4], String> {
    let Bounds { min, max } = read(artifact).map_err(|e| e.to_string())?.manifest.bounds;
    Ok([min[0], min[1], max[0], max[1]])
}

/// The 200 recorded viewports of one entry, each `[x0, y0, x1, y1]` inside `bounds`. The first is the whole
/// drawing (a cold open); the rest cycle through a half, a quarter, an eighth and a thirty-second of each
/// side, at positions drawn from a stream seeded by the entry name. Coordinates are rounded to three
/// decimals, so the CSV that records them round-trips exactly.
pub fn viewports(name: &str, bounds: [f64; 4]) -> Vec<[f64; 4]> {
    const SIDES: [f64; 4] = [0.5, 0.25, 0.125, 0.03125];
    let digest = hex_digest(name.as_bytes());
    let mut state = u64::from_str_radix(&digest[..16], 16).expect("hex");
    let mut unit = move || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    let round = |v: f64| (v * 1000.0).round() / 1000.0;
    let (w, h) = (bounds[2] - bounds[0], bounds[3] - bounds[1]);
    let mut out = vec![bounds];
    for i in 1..VIEWPORTS {
        let side = SIDES[i % SIDES.len()];
        let (vw, vh) = (w * side, h * side);
        let x = bounds[0] + unit() * (w - vw);
        let y = bounds[1] + unit() * (h - vh);
        out.push([round(x), round(y), round(x + vw), round(y + vh)]);
    }
    out
}
