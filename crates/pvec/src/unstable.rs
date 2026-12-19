//! Viewport streaming, behind the `unstable-stream` feature. It can change without a major version.
//!
//! Besides the re-exports, this file holds what the facade adds on top of the stream crate: an indexed
//! writer, which lays a spatial directory (P5.1) and one Tier 0 block per leaf (P5.4b) into the file, and
//! the reader accessors that give them back.

use crate::spill_fs::FsStore;
use crate::writer::refused;
use crate::{Bounds2, CapabilityId, Curve, EntityId, PvecError, PvecReader, PvecWriter};
use pvec_capabilities::{Registry, Version};
use pvec_components::{RASTER_CAPABILITY, encode_rasters};
use pvec_container::Bounds;
use pvec_container::compress::CodecPolicy;
use pvec_container::integrity::Integrity;
use pvec_container::source::MemorySource;
use pvec_container::spill::{ExternalSorter, SpillError};
use pvec_container::spill_writer::{ByteSink, FinishError, HotRecord, IdSummary, SpillWriter};
use pvec_container::writer::{ContainerWriter, EntityMeta, WriterConfig, WriterOptions};
use pvec_stream::{
    DirectoryBuilder, DirectoryError, EntityBox, Tier0Builder, Tier0Error, Tier0Outcome, Tier0Params,
    build_directory, entity_key, tier0_blocks, tier0_outcome,
};
use std::collections::HashMap;

/// Moved to the crate root, where it needs no feature. This path stays for one release and is removed in 0.3.0.
///
/// A `#[deprecated]` on a `pub use` is ignored by the compiler, so the old path is a function that forwards to the
/// new one, and using it warns:
///
/// ```compile_fail
/// #![deny(deprecated)]
/// use pvec::unstable::curve_distance;
/// ```
#[deprecated(since = "0.2.0", note = "use `pvec::curve_distance`, which needs no feature; removed in 0.3.0")]
pub fn curve_distance(curve: &Curve, x: f64, y: f64) -> Option<f64> {
    crate::hit::curve_distance(curve, x, y)
}

/// Moved to the crate root, where it needs no feature. This path stays for one release and is removed in 0.3.0.
///
/// ```compile_fail
/// #![deny(deprecated)]
/// use pvec::unstable::curve_meets_box;
/// ```
#[deprecated(since = "0.2.0", note = "use `pvec::curve_meets_box`, which needs no feature; removed in 0.3.0")]
pub fn curve_meets_box(curve: &Curve, min: [f64; 2], max: [f64; 2]) -> bool {
    crate::hit::curve_meets_box(curve, min, max)
}
pub use crate::reader::LoadedEntity;
pub use crate::{ArtifactDescriptor, SourceRevision};
pub use pvec_components::{Band, PixelFormat, Placement, RasterId, TileCodec};
pub use pvec_components::{
    Calibration, ControlPoint, CrsDefinition, CrsKind, DefinitionFormat, FitMethod, Georeference, Provenance,
    ScaleClaim,
};
pub use pvec_container::blocks::raster::TileIn;
pub use pvec_container::identity::Previous;
use pvec_container::identity::{
    IdMap, IdentityError, IdentityHeader, IdentityTable, Keyed, MAX_KEY_BYTES, carry, prove_successors,
};
use pvec_container::identity_spill::{CarryError, MapRead, SpillCarry};
use pvec_container::integrity::sha256;
pub use pvec_container::limits::{Accountant, ByteClass, HostBudget, Limits};
pub use pvec_container::negotiate::{Effect, ReaderCapabilities};
pub use pvec_container::reader::ReaderConfig;
pub use pvec_stream::{
    Aabb, BlockRange, CELL_CAPACITY, CancelToken, Cell, CellId, Fidelity, Generation, GenerationClock,
    InfeasibleReason, PREVIEW_BUDGET_PX, PlannedTile, Preview, PreviewForm, PreviewStyle, RasterPlan,
    RasterPlanError, ReadPlan, Scene, SpatialDirectory, Tier0Entry, Tier0Leaves, Tier0Plan, TileSlot,
    ViewportQuery, footprint, reported_extent,
};

#[derive(Debug)]
pub(crate) enum Op {
    Curve(EntityId, Curve),
    Composite { id: EntityId, segments: Vec<EntityId>, bounds: Bounds2, closed: bool },
    Components(crate::components::Stream),
    Raster(RasterId, Vec<TileIn>),
    Calibration(Box<Calibration>),
    SourceRevision(SourceRevision),
}

#[derive(Debug)]
pub(crate) struct Indexing {
    config: WriterConfig,
    capacity: u32,
    tier0_max_error: Option<f64>,
    pub(crate) log: Vec<Op>,
    accepted: std::sync::Mutex<Option<(Curve, Vec<u8>)>>,
    outcomes: HashMap<u32, Vec<u8>>,
}

fn write_error(rule: &'static str) -> PvecError {
    PvecError::Write { rule: rule.to_string() }
}

fn read_error(rule: &'static str) -> PvecError {
    PvecError::Read { rule: rule.to_string() }
}

impl Indexing {
    pub(crate) fn keep_accepted(&mut self, id: EntityId, curve: &Curve) {
        let held = self.accepted.get_mut().ok().and_then(|h| h.take());
        if let Some((_, bytes)) = held.filter(|(c, _)| c == curve) {
            self.outcomes.insert(id.index(), bytes);
        }
    }

    fn tier0_plan(&self, max_error: f64) -> Result<Tier0Plan, PvecError> {
        let count = self
            .log
            .iter()
            .filter_map(|op| match op {
                Op::Curve(id, _) | Op::Composite { id, .. } => Some(id.index() + 1),
                Op::Components(_) | Op::Raster(..) | Op::Calibration(_) | Op::SourceRevision(_) => None,
            })
            .max()
            .unwrap_or(0);
        let mut plan =
            Tier0Builder::new(count, Tier0Params { max_error }).map_err(|e| write_error(e.rule()))?;
        for op in &self.log {
            match op {
                Op::Curve(id, curve) => match self.outcomes.get(&id.index()) {
                    Some(bytes) => {
                        Tier0Outcome::from_bytes(*id, bytes).and_then(|o| plan.add_outcome(*id, o))
                    }
                    None => plan.add_curve(*id, curve),
                },
                Op::Composite { id, .. } => plan.add_exact(*id),
                Op::Components(_) | Op::Raster(..) | Op::Calibration(_) | Op::SourceRevision(_) => Ok(()),
            }
            .map_err(|e| write_error(e.rule()))?;
        }
        plan.finish().map_err(|e| write_error(e.rule()))
    }

    pub(crate) fn lay_out(
        self,
        first: ContainerWriter,
        identity: Option<IdentityTable>,
    ) -> Result<Vec<u8>, PvecError> {
        let boxes = first.hot_boxes();
        if boxes.is_empty() {
            if let Some(max_error) = self.tier0_max_error {
                self.tier0_plan(max_error)?;
            }
            return first.finish().map_err(refused);
        }
        let entities = boxes
            .iter()
            .map(|(id, b)| {
                Ok(EntityBox { id: *id, bounds: Aabb::new(b.min, b.max).map_err(|e| write_error(e.rule()))? })
            })
            .collect::<Result<Vec<_>, PvecError>>()?;
        let built = build_directory(&entities, self.capacity).map_err(|e| write_error(e.rule()))?;
        let blocks = match self.tier0_max_error {
            None => Vec::new(),
            Some(max_error) => {
                let plan = self.tier0_plan(max_error)?;
                tier0_blocks(&plan, &entities, &built.cells).map_err(|e| write_error(e.rule()))?
            }
        };
        let cell_of: HashMap<u32, u32> =
            entities.iter().zip(&built.cells).map(|(e, c)| (e.id.index(), c.get())).collect();
        let to_bounds = |a: Aabb| Bounds { min: a.min(), max: a.max() };
        let mut w = ContainerWriter::new(self.config);
        if let Some(t) = identity {
            w.identity(t).map_err(refused)?;
        }
        for op in self.log {
            match op {
                Op::Curve(id, curve) => {
                    w.push_curve(id, 0, cell_of.get(&id.index()).copied().unwrap_or(0), &curve)
                }
                Op::Composite { id, segments, bounds, closed } => {
                    let meta = EntityMeta {
                        id,
                        style: 0,
                        cell: 0,
                        bounds: Bounds { min: bounds.min, max: bounds.max },
                    };
                    w.push_composite(meta, &segments, None, closed)
                }
                Op::Components(stream) => w.push_stream(stream),
                Op::Raster(id, tiles) => w.push_raster_tiles(id, tiles),
                Op::Calibration(c) => w.calibration(&c),
                Op::SourceRevision(r) => w.source_revision(&r),
            }
            .map_err(refused)?;
        }
        w.set_spatial_directory(built.nodes, to_bounds(built.bounds), built.bytes).map_err(refused)?;
        for t in blocks {
            w.push_tier0_leaf(t.cell.get(), t.count, to_bounds(t.bounds), t.bytes).map_err(refused)?;
        }
        w.finish().map_err(refused)
    }
}

impl PvecWriter {
    /// Starts a file that carries a spatial directory over its hot entities (segments, polylines, circles,
    /// ellipses and arcs of either), cut into leaves of at most `cell_capacity` entities
    /// ([`CELL_CAPACITY`] is the default size), and, when `tier0_max_error` is a bound in world units, one
    /// Tier 0 block per leaf whose previews stay within it (`PREVIEW_BUDGET_PX * extent / 1920` is the
    /// budget of the benchmarks). Entities pushed afterwards are placed when [`PvecWriter::finish`] runs, so
    /// an error that only the index can raise (a capacity of 0, a Tier 0 bound that is not finite and above
    /// zero) shows there. Splines and composites are the advanced curves: they stay in no leaf. The
    /// writer keeps every push until `finish`, which is the cost of placing them (use [`PvecWriter::with_spill`] to keep them in files instead). A Tier 0 bound needs the entity ids to be dense, 0 to n-1 with none missing or repeated, or `finish` refuses with the Tier 0 coverage rule (`TIER0-01`). The result is
    /// deterministic, like the plain writer's.
    pub fn new_indexed(
        manifest: crate::Manifest,
        cell_capacity: u32,
        tier0_max_error: Option<f64>,
    ) -> Result<PvecWriter, PvecError> {
        let config = manifest.config()?;
        let mut writer = PvecWriter::new(manifest)?;
        writer.index = Some(Indexing {
            config,
            capacity: cell_capacity,
            tier0_max_error,
            log: Vec::new(),
            accepted: std::sync::Mutex::new(None),
            outcomes: HashMap::new(),
        });
        Ok(writer)
    }
}

impl PvecWriter {
    /// [`PvecWriter::new_indexed`] over a spill (see [`PvecWriter::with_spill`]) for a producer that cannot give the
    /// drawing's bounds before the first push. `manifest.bounds` is ignored: the writer tracks the union of what is
    /// pushed, and the sealed manifest carries it. The spill holds the records as they arrive, and `finish_to` reads
    /// it once more to key each entity by its centre on the grid over the finished box and sort it into runs, so the
    /// budget and the fan-in of the merge are what they are for any spilled writer.
    ///
    /// For the same entities in the same order the artifact is the one `new_indexed` gives with the true bounds,
    /// byte for byte, whatever the budget. Ask [`PvecWriter::accepts`] before a push to know that a curve will not
    /// be refused, and give ids only to the curves that pass: ids stay dense and nothing needs a second pass.
    pub fn new_streaming(
        manifest: crate::Manifest,
        cell_capacity: u32,
        tier0_max_error: Option<f64>,
        root: &std::path::Path,
        budget: u64,
    ) -> Result<PvecWriter, PvecError> {
        let mut writer = PvecWriter::new_indexed(manifest, cell_capacity, tier0_max_error)?;
        writer.config.bounds = None;
        writer.with_spill(root, budget)
    }

    /// Whether [`PvecWriter::push`] would take `curve`, and the seal would not refuse it for a rule of the curve,
    /// without touching the writer: the same rules, in the order they fire (the push's own, then the Tier 0 bound
    /// when the writer has one, then the rules of the block the curve is stored in), as an error with the rule that
    /// refuses it. The answer is a function of the curve and the writer's Tier 0 bound, and does not depend on the
    /// id the curve would get or on anything already pushed. What it cannot say is what needs the whole file: ids
    /// used twice or with a gap under a Tier 0 bound, the entity count and the ceilings of a block, which still
    /// fail at the seal with nothing published. It builds the block of one entity in a writer with no codec and no
    /// checksum or digest and drops it: the rules of the curve fire where the block is built, before the codec and
    /// the integrity records, and a block of one entity is far under every ceiling a codec could change, so the
    /// answer is the same and the cost is the block build alone. A composite is not a curve here: it is refused, as it is by
    /// [`PvecWriter::push`].
    pub fn accepts(&self, curve: &Curve) -> Result<(), PvecError> {
        let first = EntityId::new(0).map_err(|_| write_error("WRT-07"))?;
        let options = WriterOptions { integrity: Integrity::None, codecs: CodecPolicy::NONE };
        let mut lone =
            ContainerWriter::with_options(WriterConfig { bounds: None, ..self.config.clone() }, options);
        lone.push_curve(first, 0, 0, curve).map_err(refused)?;
        let outcome = match self.index.as_ref().and_then(|i| i.tier0_max_error) {
            Some(max_error) => {
                Some(tier0_outcome(first, curve, &Tier0Params { max_error }).map_err(tier0_error)?)
            }
            None => None,
        };
        lone.finish().map(drop).map_err(refused)?;
        let slot = match (&self.spill, &self.index) {
            (Some(spill), _) => Some(&spill.accepted),
            (None, Some(index)) => Some(&index.accepted),
            (None, None) => None,
        };
        if let (Some(outcome), Some(slot)) = (outcome, slot)
            && let Ok(mut held) = slot.lock()
        {
            *held = Some((curve.clone(), outcome.to_bytes()));
        }
        Ok(())
    }
}

impl PvecReader {
    /// The spatial directory of the file, `None` when it has none. A directory the reader refuses is an
    /// error here and nowhere else: the entities do not depend on it.
    pub fn spatial_directory(&self) -> Result<Option<SpatialDirectory>, PvecError> {
        SpatialDirectory::open(&self.inner).map_err(|e| read_error(e.rule()))
    }

    /// The Tier 0 blocks of the file's leaves, checked against `directory`. A file with none gives an empty set.
    pub fn tier0_leaves(&self, directory: &SpatialDirectory) -> Result<Tier0Leaves, PvecError> {
        Tier0Leaves::new(self.inner.entries(), directory).map_err(|e| read_error(e.rule()))
    }

    /// The Tier 0 plan of one leaf: one block read. `None` when the leaf has no block.
    pub fn tier0_plan(&self, leaves: &Tier0Leaves, leaf: CellId) -> Result<Option<Tier0Plan>, PvecError> {
        leaves.tier0(&self.inner, leaf).map_err(|e| read_error(e.rule()))
    }

    /// The bytes the blocks of `blocks` take in the file as stored, which is what a range request for
    /// them costs.
    pub fn stored_bytes(&self, blocks: BlockRange) -> u64 {
        let first = blocks.first.0 as usize;
        self.inner
            .entries()
            .get(first..first.saturating_add(blocks.count as usize))
            .map_or(0, |run| run.iter().map(|e| u64::from(e.stored_length)).sum())
    }
}

impl PvecReader {
    /// The byte ranges that reading the Tier 0 blocks of `cells` costs, as `(offset, length)`: blocks close
    /// together in one range, the way the reader asks for them, and a block it already holds left out. Nothing
    /// is read. A host that serves the file by ranges (`http`) fetches these before it makes the call.
    pub fn tier0_ranges(&self, leaves: &Tier0Leaves, cells: &[CellId]) -> Result<Vec<(u64, u32)>, PvecError> {
        let ids: Vec<_> = cells.iter().filter_map(|c| leaves.block(*c)).collect();
        self.ranges_of(&ids)
    }

    /// The byte ranges that [`PvecReader::entities_in`] would read, as above.
    pub fn entity_ranges(&self, cells: Option<&[u32]>, advanced: bool) -> Result<Vec<(u64, u32)>, PvecError> {
        let mut ids: Vec<_> = (0..self.inner.entries().len() as u32)
            .map(pvec_container::reader::BlockId)
            .filter(|id| {
                let e = &self.inner.entries()[id.0 as usize];
                e.block_kind() == Some(pvec_container::directory::BlockKind::Hot)
                    && e.cell < pvec_container::directory::STRADDLER_CELL_FIRST
                    && cells.is_none_or(|c| c.contains(&e.cell))
            })
            .collect();
        if advanced {
            let chunks = self.inner.advanced_chunk_count().map_err(|e| PvecError::Read { rule: e.rule() })?;
            let all: Vec<usize> = (0..chunks).collect();
            ids.extend(
                self.inner.advanced_chunk_blocks(&all).map_err(|e| PvecError::Read { rule: e.rule() })?,
            );
        }
        self.ranges_of(&ids)
    }

    fn ranges_of(&self, ids: &[pvec_container::reader::BlockId]) -> Result<Vec<(u64, u32)>, PvecError> {
        let missing: Vec<_> = ids.iter().copied().filter(|id| !self.inner.is_cached(*id)).collect();
        let plan = self.inner.plan(&missing).map_err(|e| PvecError::Read { rule: e.rule() })?;
        Ok(plan.into_iter().map(|r| (r.offset, r.len)).collect())
    }

    /// The entities of the hot blocks of `cells` (all of them when `None`) and, when `advanced`, of the
    /// advanced curves, each with the cell it was read from (`None` for an advanced curve) and its style
    /// reference, in ascending entity id order. It reads only those blocks, which is what makes a
    /// viewport cost its own leaves when the file is behind ranges.
    pub fn entities_in(&self, cells: Option<&[u32]>, advanced: bool) -> Result<Vec<LoadedEntity>, PvecError> {
        self.scan(cells, advanced)
    }
}

impl PvecReader {
    /// Opens a file with `config`: the capabilities the reader implements, the limits it holds the file to
    /// and the rest of the container's reader configuration. This is how a host checks what an older build
    /// would show (a capability the reader lacks is skipped and not refused when the file declares it
    /// optional, see [`PvecReader::skipped_effects`]) and how it applies the browser limits.
    ///
    /// `ReaderConfig` is `#[non_exhaustive]`, so a struct literal does not compile outside the crate that defines it:
    ///
    /// ```compile_fail
    /// use pvec::unstable::{Limits, ReaderConfig};
    /// let config = ReaderConfig { limits: Limits::BROWSER, ..ReaderConfig::default() };
    /// ```
    pub fn open_with_config(bytes: Vec<u8>, config: ReaderConfig) -> Result<PvecReader, PvecError> {
        PvecReader::from_source(crate::reader::Source::Memory(MemorySource::new(bytes)), config)
    }

    /// [`PvecReader::open_ranges`] with `config`, which is how a host that serves byte ranges applies the
    /// browser limits. Behind the `http` feature.
    #[cfg(feature = "http")]
    pub fn open_ranges_with_config(
        len: u64,
        read: impl Fn(u64, u32) -> Result<Vec<u8>, String> + Send + Sync + 'static,
        config: ReaderConfig,
    ) -> Result<PvecReader, PvecError> {
        PvecReader::from_source(crate::reader::Source::Callback { len, read: Box::new(read) }, config)
    }

    /// What the open left undone, one entry per skipped capability in ascending id order, or nothing when
    /// the file was read whole. A viewer turns `Effect::Unrastered` into "this file has an image your reader
    /// cannot show".
    pub fn skipped_effects(&self) -> Vec<(CapabilityId, Effect)> {
        self.inner
            .partial_open()
            .map(|p| p.capabilities.iter().map(|c| (c.id, c.effect)).collect())
            .unwrap_or_default()
    }
}

impl PvecWriter {
    /// Attaches the raster stream (capability 21): the placements, in `RasterId` order, that the tiles of
    /// [`PvecWriter::raster_tiles`] are placed by. A placement the rules refuse (`RASTER-01`, `04`, `05`, `07`,
    /// `LIMIT-13`) is an error here and not at `finish`.
    pub fn rasters(&mut self, placements: &[Placement]) -> Result<(), PvecError> {
        let payload = encode_rasters(placements).map_err(|e| write_error(e.rule()))?;
        let version = Registry::v1().get(RASTER_CAPABILITY).map_or(Version::new(1, 0, 0), |c| c.version);
        self.components(crate::components::Stream { capability: RASTER_CAPABILITY, version, payload })
    }

    /// Adds the encoded tiles of raster `raster` (PNG, JPEG or WebP, stored as they are), each with its level,
    /// column and row. A tile with no bytes is a tile that is not stored. The tiles of one raster can come in
    /// any number of calls and any order, and the file does not depend on either. What the container cannot
    /// store is refused by `finish`, with the rule of the refusal.
    pub fn raster_tiles(&mut self, raster: RasterId, tiles: Vec<TileIn>) -> Result<(), PvecError> {
        self.touched = true;
        if let Some(spill) = &mut self.spill {
            return spill.push_raster_tiles(raster, tiles);
        }
        if let Some(index) = &mut self.index {
            index.log.push(Op::Raster(raster, tiles.clone()));
        }
        self.inner.push_raster_tiles(raster, tiles).map_err(refused)
    }
}

impl PvecReader {
    /// The raster placements of the file, in `RasterId` order: empty when the file has none, and an error when
    /// the stream is damaged (the geometry does not depend on it).
    pub fn raster_placements(&self) -> Result<Vec<Placement>, PvecError> {
        self.inner.raster_placements().map(|p| p.to_vec()).map_err(|e| PvecError::Read { rule: e.rule() })
    }

    /// The encoded bytes of tile `(col, row)` of `level` of raster `raster`, after the index's checksum has been
    /// checked against them: `None` for a tile that is not stored, and an error for a raster the file does not
    /// have or one it refuses (the file and the other rasters are unaffected).
    pub fn raster_tile(
        &self,
        raster: RasterId,
        level: u32,
        col: u32,
        row: u32,
    ) -> Result<Option<Vec<u8>>, PvecError> {
        self.inner
            .read_raster_tile(raster.index(), level, col, row)
            .map(|t| t.map(|b| b.as_slice().to_vec()))
            .map_err(|e| PvecError::Read { rule: e.rule() })
    }
}

impl PvecReader {
    /// The rasters the directory names, ascending.
    pub fn rasters(&self) -> Vec<u32> {
        self.inner.rasters()
    }

    /// Reads the index block of `raster` and keeps it, which a plan or a tile call then finds. On a file behind
    /// ranges it is the call that names the block's range; a host that plans for several rasters loads each first
    /// so that every missing range is named at once.
    pub fn raster_load(&self, raster: u32) -> Result<(), PvecError> {
        self.inner.raster_index(raster).map(drop).map_err(crate::reader::container)
    }

    /// The tiles of `raster` that `query` needs: `pvec_stream::plan_placed` over this reader's directory and
    /// limits, with `LIMIT-16` replaced by `max_decoded` when given. It reads the index block when it has not
    /// (see [`PvecReader::raster_load`]) and no tile.
    pub fn raster_plan(
        &self,
        raster: u32,
        placement: &Placement,
        query: &ViewportQuery,
        max_decoded: Option<u64>,
    ) -> Result<RasterPlan, PvecError> {
        let index = self.inner.raster_index(raster).map_err(crate::reader::container)?;
        let mut config = self.inner.config().clone();
        if let Some(max) = max_decoded {
            config.limits.max_plan_decoded_bytes = max;
        }
        pvec_stream::plan_placed(&self.inner, raster, placement, &index, query, &config).map_err(|e| {
            read_error(match e {
                RasterPlanError::OverBudget => "LIMIT-16",
                RasterPlanError::Skipped => "RASTER-04",
                _ => "RASTER-05",
            })
        })
    }

    /// Where tile `(level, col, row)` of `raster` is: the range of its chunk a host would fetch, inline in the
    /// index block, or not stored. `None` for an address outside the pyramid.
    pub fn raster_tile_slot(
        &self,
        raster: u32,
        level: u32,
        col: u32,
        row: u32,
    ) -> Result<Option<TileSlot>, PvecError> {
        let index = self.inner.raster_index(raster).map_err(crate::reader::container)?;
        Ok(index
            .tile(level, col, row)
            .map(|_| pvec_stream::tile_slots(&self.inner, raster, &index)(level, col, row)))
    }
}

fn io_error(stage: &'static str, e: std::io::Error) -> PvecError {
    PvecError::Io { stage, error: e.into() }
}

fn spill_error(stage: &'static str, e: SpillError) -> PvecError {
    let source = e.into_source();
    io_error(
        stage,
        match source.downcast::<std::io::Error>() {
            Ok(e) => *e,
            Err(other) => std::io::Error::new(std::io::ErrorKind::InvalidData, other),
        },
    )
}

fn finish_error(e: FinishError) -> PvecError {
    match e {
        FinishError::Write(w) => refused(w),
        FinishError::Spill(e) => spill_error("spill", e),
        FinishError::Output(e) => spill_error("output", e),
        other => PvecError::Write { rule: other.to_string() },
    }
}

/// The previous revision's id map as a stream: its header, its artifact digest and the map, read front to back once.
pub struct PreviousStream {
    /// The previous artifact's header.
    pub header: IdentityHeader,
    /// The previous artifact's digest, which becomes the parent of this one.
    pub artifact_digest: [u8; 32],
    /// The previous id map.
    pub map: Box<dyn std::io::Read + Send>,
}

struct IoRead(Box<dyn std::io::Read + Send>);

impl MapRead for IoRead {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, SpillError> {
        loop {
            match self.0.read(out) {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                other => return other.map_err(SpillError::new),
            }
        }
    }
}

struct IoSink<'a, W: std::io::Write + ?Sized>(&'a mut W);

impl<W: std::io::Write + ?Sized> ByteSink for IoSink<'_, W> {
    fn put(&mut self, bytes: &[u8]) -> Result<(), SpillError> {
        self.0.write_all(bytes).map_err(SpillError::new)
    }
}

fn tier0_error(e: Tier0Error) -> PvecError {
    write_error(e.rule())
}

fn directory_error(e: DirectoryError) -> PvecError {
    write_error(e.rule())
}

#[derive(Debug)]
pub(crate) struct Spill {
    writer: SpillWriter,
    tier0: Option<Tier0Params>,
    classify: Option<Tier0Error>,
    accepted: std::sync::Mutex<Option<(Curve, Vec<u8>)>>,
}

impl Spill {
    pub(crate) fn push(&mut self, id: EntityId, curve: &Curve) -> Result<(), PvecError> {
        let Spill { writer, tier0, classify, accepted } = self;
        let held = accepted.get_mut().ok().and_then(|h| h.take()).filter(|(c, _)| c == curve);
        let mut held = held.map(|(_, bytes)| bytes);
        let mut tag = || match tier0 {
            Some(_) if held.is_some() => held.take().unwrap_or_default(),
            Some(params) => match tier0_outcome(id, curve, params) {
                Ok(outcome) => outcome.to_bytes(),
                Err(e) => {
                    classify.get_or_insert(e);
                    Vec::new()
                }
            },
            None => Vec::new(),
        };
        writer.push_curve(id, 0, 0, curve, &mut tag).map_err(finish_error)
    }

    pub(crate) fn push_composite(
        &mut self,
        meta: EntityMeta,
        segments: &[EntityId],
        closed: bool,
    ) -> Result<(), PvecError> {
        self.writer.push_composite(meta, segments, None, closed).map_err(finish_error)
    }

    pub(crate) fn push_stream(&mut self, stream: &crate::components::Stream) -> Result<(), PvecError> {
        self.writer.push_stream(stream).map_err(finish_error)
    }

    pub(crate) fn push_raster_tiles(
        &mut self,
        raster: RasterId,
        tiles: Vec<TileIn>,
    ) -> Result<(), PvecError> {
        self.writer.push_raster_tiles(raster, tiles).map_err(finish_error)
    }

    pub(crate) fn calibration(&mut self, calibration: &Calibration) -> Result<(), PvecError> {
        self.writer.calibration(calibration).map_err(finish_error)
    }

    pub(crate) fn source_revision(&mut self, revision: &SourceRevision) -> Result<(), PvecError> {
        self.writer.source_revision(revision).map_err(finish_error)
    }
}

impl PvecWriter {
    /// Makes the writer keep its pushes in files under `root` and build the file from them, inside about
    /// `budget` bytes of memory, plus the entities of the biggest block it has to build (a leaf of an indexed
    /// writer, or every entity of one geometry type when the writer is not indexed: use
    /// [`PvecWriter::new_indexed`] for a bound that does not grow with the drawing).
    ///
    /// `root` must be a directory that exists. The writer makes one directory in it for its files, and removes
    /// it when it finishes, fails or is dropped; nothing is written next to the output or anywhere else. It has to
    /// be called before the first push (`Write` error `SPILL-01` after), and an error making the directory is an
    /// [`PvecError::Io`] with stage `"spill"`. [`PvecWriter::finish_to`] is where the file is built; the file is
    /// the one the writer would have returned without this call, byte for byte, whatever the budget.
    pub fn with_spill(mut self, root: &std::path::Path, budget: u64) -> Result<PvecWriter, PvecError> {
        if self.touched || self.spill.is_some() {
            return Err(write_error("SPILL-01"));
        }
        if !self.keys.links.is_empty() || !self.keys.weak.is_empty() {
            return Err(write_error("IDENT-08"));
        }
        let budget = usize::try_from(budget).unwrap_or(usize::MAX);
        let store = FsStore::create(root).map_err(|e| io_error("spill", e))?;
        let writer = SpillWriter::new(self.config.clone(), std::sync::Arc::new(store), budget)
            .map_err(|e| spill_error("spill", e))?;
        let tier0 =
            self.index.as_ref().and_then(|i| i.tier0_max_error).map(|max_error| Tier0Params { max_error });
        self.spill =
            Some(Box::new(Spill { writer, tier0, classify: None, accepted: std::sync::Mutex::new(None) }));
        Ok(self)
    }

    /// Seals the file and writes it to `out`, returning the number of bytes written. `out` needs no `Seek`, and
    /// receives nothing unless the whole file was built: an error from the build (a rule, or a spill file that
    /// cannot be read or written) leaves it untouched, and an error from `out` itself comes back as
    /// [`PvecError::Io`] with stage `"output"` and the `std::io::Error` as its source.
    ///
    /// On a writer made with [`PvecWriter::with_spill`] the build stays inside its budget. On any other it is
    /// [`PvecWriter::finish`] and one write.
    pub fn finish_to(self, out: &mut impl std::io::Write) -> Result<u64, PvecError> {
        if self.spill.is_none() {
            let bytes = self.finish()?;
            out.write_all(&bytes).map_err(|e| io_error("output", e))?;
            out.flush().map_err(|e| io_error("output", e))?;
            return Ok(bytes.len() as u64);
        }
        let Some(spill) = self.spill else { unreachable!("checked above") };
        let Spill { writer, tier0, classify, .. } = *spill;
        let mut sink = IoSink(out);
        let written = match self.index {
            None => writer.finish_to(&mut sink).map_err(finish_error),
            Some(index) => index.lay_out_spilled(writer, tier0, classify, &mut sink),
        }?;
        out.flush().map_err(|e| io_error("output", e))?;
        Ok(written)
    }
}

impl Indexing {
    fn lay_out_spilled(
        self,
        mut w: SpillWriter,
        tier0: Option<Tier0Params>,
        classify: Option<Tier0Error>,
        out: &mut dyn ByteSink,
    ) -> Result<u64, PvecError> {
        if w.hot_count() == 0 {
            if let Some(params) = tier0 {
                let summary = w.id_summary().map_err(finish_error)?;
                tier0_refusals(params, classify, summary.max.map_or(0, |m| m + 1), &summary)?;
            }
            return w.finish_to(out).map_err(finish_error);
        }
        let build = |reason| directory_error(DirectoryError::Build { reason });
        let spill = |e| spill_error("spill", e);
        if self.capacity == 0 {
            return Err(build("a leaf holds no entity"));
        }
        let (store, budget) = (w.store(), w.budget());
        let mut world: Option<Aabb> = None;
        let mut ids = ExternalSorter::new(&store, budget / 4);
        let mut hot = 0usize;
        for rec in w.hot_records().map_err(spill)? {
            let rec = rec.map_err(spill)?;
            let m = rec.meta();
            let b = Aabb::new(m.bounds.min, m.bounds.max).map_err(|e| write_error(e.rule()))?;
            world = Some(world.map_or(b, |x| x.union(&b)));
            ids.push(u128::from(m.id.index()), Vec::new()).map_err(spill)?;
            hot += 1;
        }
        if hot > pvec_numeric::MAX_ENTITIES {
            return Err(build("more entities than NP-18 allows"));
        }
        let mut previous = None;
        for rec in ids.finish().map_err(spill)? {
            let (id, _) = rec.map_err(spill)?;
            if previous == Some(id) {
                return Err(build("an entity id is used twice"));
            }
            previous = Some(id);
        }
        let Some(world) = world else { return w.finish_to(out).map_err(finish_error) };
        let summary = w.id_summary().map_err(finish_error)?;
        let count = summary.max.map_or(0, |m| m + 1);
        if let Some(params) = tier0 {
            tier0_refusals(params, classify, count, &summary)?;
        }
        let mut sorter = ExternalSorter::new(&store, budget);
        for rec in w.hot_records().map_err(spill)? {
            let rec = rec.map_err(spill)?;
            let m = rec.meta();
            let b = Aabb::new(m.bounds.min, m.bounds.max).map_err(|e| write_error(e.rule()))?;
            let key = u128::from(entity_key(&world, &b)) << 32 | u128::from(m.id.index());
            sorter.push(key, rec.encode()).map_err(spill)?;
        }
        let mut cells = DirectoryBuilder::new(self.capacity).map_err(directory_error)?;
        let mut group = Vec::new();
        let mut open: Option<(u32, Aabb)> = None;
        for item in sorter.finish().map_err(spill)? {
            let (_, bytes) = item.map_err(spill)?;
            let rec = HotRecord::decode(&bytes).map_err(spill)?;
            let m = rec.meta();
            let b = Aabb::new(m.bounds.min, m.bounds.max).map_err(|e| write_error(e.rule()))?;
            let cell = cells.push(&b).map_err(directory_error)?.get();
            match &mut open {
                Some((c, bounds)) if *c == cell => *bounds = bounds.union(&b),
                _ => {
                    if let Some((c, bounds)) = open.take() {
                        place_cell(&mut w, c, bounds, std::mem::take(&mut group), tier0.is_some(), count)?;
                    }
                    open = Some((cell, b));
                }
            }
            group.push(rec);
        }
        if let Some((c, bounds)) = open.take() {
            place_cell(&mut w, c, bounds, group, tier0.is_some(), count)?;
        }
        let built = cells.finish().map_err(directory_error)?;
        let bounds = Bounds { min: built.bounds.min(), max: built.bounds.max() };
        w.set_spatial_directory(built.nodes, bounds, built.bytes).map_err(refused)?;
        w.finish_to(out).map_err(finish_error)
    }
}

fn tier0_refusals(
    params: Tier0Params,
    classify: Option<Tier0Error>,
    count: u32,
    summary: &IdSummary,
) -> Result<(), PvecError> {
    Tier0Builder::new(count, params).map_err(tier0_error)?;
    if let Some(e) = classify {
        return Err(tier0_error(e));
    }
    let entity = |i: u32| EntityId::new(i).map_err(|_| tier0_error(Tier0Error::Limit));
    if let Some(i) = summary.duplicate {
        return Err(tier0_error(Tier0Error::Duplicate(entity(i)?)));
    }
    if let Some(i) = summary.first_gap {
        return Err(tier0_error(Tier0Error::Gap(entity(i)?)));
    }
    Ok(())
}

fn place_cell(
    w: &mut SpillWriter,
    cell: u32,
    bounds: Aabb,
    records: Vec<HotRecord>,
    tier0: bool,
    count: u32,
) -> Result<(), PvecError> {
    if tier0 {
        let mut outcomes = Vec::with_capacity(records.len());
        for r in &records {
            let id = r.meta().id;
            outcomes.push((id, Tier0Outcome::from_bytes(id, &r.tag).map_err(tier0_error)?));
        }
        let bytes = Tier0Plan::leaf(count, outcomes).map_err(tier0_error)?.encode();
        let to = Bounds { min: bounds.min(), max: bounds.max() };
        w.push_tier0_leaf(cell, records.len() as u32, to, bytes).map_err(finish_error)?;
    }
    w.emit_hot_cell(cell, records).map_err(finish_error)
}

/// The scale a reader should use, never a bare number: the calibration's claim with where it came from when the file
/// carries a scale record, the manifest's unit otherwise (ADR 0019). Nothing is applied to coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum EffectiveScale {
    /// The calibration's scale record.
    Calibration {
        /// What one source unit stands for in the world, in metres.
        metres_per_source_unit: f64,
        /// Where the claim came from, with its evidence.
        provenance: Provenance,
        /// The relative uncertainty, when one was stated.
        uncertainty: Option<f64>,
    },
    /// The manifest's unit: what one coordinate unit is, from the drawing header.
    Manifest {
        /// Metres in one source unit.
        metres_per_unit: f64,
    },
}

impl PvecWriter {
    /// Sets the source revision of the file (capability 29, issue 346): what it was compiled from, written as one
    /// small block after the calibration. A record the rules refuse is an error here with its `SRC-NN` rule, and
    /// not at `finish`.
    pub fn source_revision(&mut self, revision: &SourceRevision) -> Result<(), PvecError> {
        pvec_components::encode_source_revision(revision).map_err(|e| write_error(e.rule()))?;
        self.touched = true;
        if let Some(spill) = &mut self.spill {
            return spill.source_revision(revision);
        }
        if let Some(index) = &mut self.index {
            index.log.push(Op::SourceRevision(revision.clone()));
        }
        self.inner.source_revision(revision).map_err(refused)
    }

    /// Sets the calibration of the file (capability 22, ADR 0019): a scale, a georeference or both, written after
    /// the rasters. A calibration the rules refuse is an error here with its `CAL-NN` rule, and not at `finish`.
    pub fn calibration(&mut self, calibration: &Calibration) -> Result<(), PvecError> {
        pvec_components::encode_calibration(calibration).map_err(|e| write_error(e.rule()))?;
        self.touched = true;
        if let Some(spill) = &mut self.spill {
            return spill.calibration(calibration);
        }
        if let Some(index) = &mut self.index {
            index.log.push(Op::Calibration(Box::new(calibration.clone())));
        }
        self.inner.calibration(calibration).map_err(refused)
    }
}

impl PvecReader {
    /// The calibration of the file: `None` when it has none, or when this reader was configured without
    /// capability 22 (the open reports `Effect::Uncalibrated` then). A refused calibration is an error with its
    /// `CAL-NN` or `LIMIT-17` rule; the geometry does not depend on it.
    pub fn calibration(&self) -> Result<Option<Calibration>, PvecError> {
        self.inner.calibration().map_err(|e| PvecError::Read { rule: e.rule() })
    }

    /// The georeference record of the calibration, when there is one.
    pub fn georeference(&self) -> Result<Option<Georeference>, PvecError> {
        Ok(self.calibration()?.and_then(|c| c.georeference))
    }

    /// The calibration's scale with its provenance when the file carries a scale record, the manifest's unit
    /// otherwise. Both stay readable on their own: this is the one a viewer that wants a single answer uses.
    pub fn effective_scale(&self) -> Result<EffectiveScale, PvecError> {
        Ok(match self.calibration()?.and_then(|c| c.scale) {
            Some(s) => EffectiveScale::Calibration {
                metres_per_source_unit: s.metres_per_source_unit,
                provenance: s.provenance,
                uncertainty: s.uncertainty,
            },
            None => EffectiveScale::Manifest { metres_per_unit: self.manifest().metres_per_unit },
        })
    }
}

/// The artifact `bytes` with its calibration set, replaced, or removed for `None` (ADR 0019): a canonical rewrite in
/// which every other block is copied as it is stored, so the result is byte for byte what writing the same content
/// with [`PvecWriter::calibration`] gives. A calibration the rules refuse is a `Write` error with its `CAL-NN` rule;
/// a file that does not open or whose blocks fail their checksums is a `Read` error.
pub fn recalibrate(bytes: &[u8], calibration: Option<&Calibration>) -> Result<Vec<u8>, PvecError> {
    use pvec_container::writer::RecalibrateError;
    pvec_container::writer::recalibrate(bytes, calibration).map_err(|e| match &e {
        RecalibrateError::Read(_) => PvecError::Read { rule: e.rule() },
        _ => PvecError::Write { rule: e.rule() },
    })
}

/// [`recalibrate`] on a file: the new bytes go to a new temporary file in the same directory (made new, so it never
/// truncates another writer's), which is synced, given the old file's permissions and renamed over it, and the
/// directory is synced where the platform allows it. A reader sees the old file or the new one and never half of
/// either, and a reader that kept the old file open keeps reading the old bytes. A symbolic link is followed, so
/// the file it names is replaced and the link stays. Nothing is written when the calibration or the file is
/// refused, and the temporary file is removed when the write fails. An I/O error is [`PvecError::Io`] with stage
/// `"recalibrate"`.
pub fn recalibrate_file(path: &std::path::Path, calibration: Option<&Calibration>) -> Result<(), PvecError> {
    use std::io::Write as _;
    let io = |e| io_error("recalibrate", e);
    let path = std::fs::canonicalize(path).map_err(io)?;
    let old = std::fs::read(&path).map_err(io)?;
    let new = recalibrate(&old, calibration)?;
    let name = path.file_name().map_or_else(|| "artifact".into(), |n| n.to_string_lossy().into_owned());
    let nanos =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    let temp = path.with_file_name(format!(".{name}.recalibrate-{}-{nanos}.tmp", std::process::id()));
    let written = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp).and_then(|mut f| {
        f.write_all(&new)?;
        f.sync_all()?;
        std::fs::set_permissions(&temp, std::fs::metadata(&path)?.permissions())
    });
    match written.and_then(|()| std::fs::rename(&temp, &path)) {
        Ok(()) => {
            if let Some(dir) = path.parent().and_then(|d| std::fs::File::open(d).ok()) {
                let _ = dir.sync_all();
            }
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&temp);
            Err(io(e))
        }
    }
}

struct Lineage {
    scheme: u16,
    seed: Vec<u8>,
    previous: Option<(IdentityHeader, [u8; 32], Vec<u8>)>,
    stream: Option<PreviousStream>,
}

#[derive(Default)]
pub(crate) struct Keys {
    lineage: Option<Lineage>,
    rows: Vec<(u32, Vec<u8>, u64)>,
    spilled: Option<SpillCarry>,
    embed: bool,
    links: Vec<(Vec<u8>, Vec<u8>)>,
    weak: Vec<Vec<u8>>,
    pub(crate) pushed: u32,
}

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keys").field("rows", &self.rows.len()).field("pushed", &self.pushed).finish()
    }
}

fn carry_error(e: CarryError) -> PvecError {
    match e {
        CarryError::Identity(e) => write_error(e.rule()),
        CarryError::NotDense => write_error("IDENT-08"),
        CarryError::Spill(e) => spill_error("spill", e),
        CarryError::Map(e) => spill_error("id map", e),
    }
}

impl Keys {
    fn table(&self) -> Result<Option<(IdentityTable, Vec<u8>)>, PvecError> {
        let Some(lineage) = &self.lineage else {
            return if self.rows.is_empty() && self.links.is_empty() && self.weak.is_empty() {
                Ok(None)
            } else {
                Err(write_error("IDENT-08"))
            };
        };
        let mut rows: Vec<&(u32, Vec<u8>, u64)> = self.rows.iter().collect();
        rows.sort_by_key(|r| r.0);
        if rows.len() != self.pushed as usize || rows.iter().enumerate().any(|(i, r)| r.0 as usize != i) {
            return Err(write_error("IDENT-08"));
        }
        let keyed: Vec<Keyed<'_>> = rows.iter().map(|r| Keyed { key: &r.1, digest: r.2 }).collect();
        let previous = lineage.previous.as_ref().map(|(header, artifact_digest, map)| Previous {
            header,
            artifact_digest: *artifact_digest,
            map,
        });
        let (mut table, map) =
            carry(lineage.scheme, &lineage.seed, previous, &keyed).map_err(|e| write_error(e.rule()))?;
        if !self.links.is_empty() {
            let Some((_, _, parent_map)) = &lineage.previous else {
                return Err(write_error(IdentityError::Successor.rule()));
            };
            let links: Vec<(&[u8], &[u8])> =
                self.links.iter().map(|(old, new)| (old.as_slice(), new.as_slice())).collect();
            let records = prove_successors(parent_map, &map, &links).map_err(|e| write_error(e.rule()))?;
            table = table.with_successors(records).map_err(|e| write_error(e.rule()))?;
        }
        if !self.weak.is_empty() {
            let current = IdMap::decode(&map).map_err(|e| write_error(e.rule()))?;
            let mut ids = Vec::with_capacity(self.weak.len());
            for key in &self.weak {
                ids.push(current.get(key).ok_or_else(|| write_error(IdentityError::Weak.rule()))?.id);
            }
            ids.sort_unstable_by_key(|id| id.get());
            table = table.with_weak(ids).map_err(|e| write_error(e.rule()))?;
        }
        Ok(Some((table, map)))
    }
}

impl PvecWriter {
    /// Names the lineage this file belongs to: `scheme` is the producer's key scheme, `seed` starts a new lineage, and
    /// `previous` is the revision this one is compiled from (its header, its artifact digest and its id map). Every
    /// entity then comes in through [`PvecWriter::push_keyed`], and [`PvecWriter::finish_with_id_map`] seals the file
    /// and hands back the map the next revision needs. A previous map that is not the parent's is refused at the seal as
    /// `IDENT-07`. A writer that keeps its pushes in files (`with_spill`) carries it in files too (`docs/IDENTITY.md` section 11), and
    /// [`PvecWriter::finish_to_with_id_map`] is the call that keeps the map out of memory as well.
    pub fn identity(
        &mut self,
        scheme: u16,
        seed: &[u8],
        previous: Option<Previous<'_>>,
    ) -> Result<(), PvecError> {
        self.keys.lineage = Some(Lineage {
            scheme,
            seed: seed.to_vec(),
            previous: previous.map(|p| (p.header.clone(), p.artifact_digest, p.map.to_vec())),
            stream: None,
        });
        Ok(())
    }

    /// [`PvecWriter::identity`] with the previous id map as a stream, read front to back once: a writer made with [`PvecWriter::with_spill`] joins it with the keys without holding it, so the compile stays inside its budget at any number of entities. Any other writer reads it whole here, and a failure of the stream is [`PvecError::Io`] with stage `"id map"`.
    pub fn identity_streamed(
        &mut self,
        scheme: u16,
        seed: &[u8],
        previous: Option<PreviousStream>,
    ) -> Result<(), PvecError> {
        let Some(p) = previous else {
            return self.identity(scheme, seed, None);
        };
        if self.spill.is_some() {
            self.keys.lineage =
                Some(Lineage { scheme, seed: seed.to_vec(), previous: None, stream: Some(p) });
            return Ok(());
        }
        let mut map = Vec::new();
        let PreviousStream { header, artifact_digest, map: mut reader } = p;
        reader.read_to_end(&mut map).map_err(|e| io_error("id map", e))?;
        self.identity(scheme, seed, Some(Previous { header: &header, artifact_digest, map: &map }))
    }

    /// Names the keys whose entity went away and the key that took its place; the seal proves each link against the maps (IDENT-05).
    pub fn successors(&mut self, links: &[(&[u8], &[u8])]) -> Result<(), PvecError> {
        if self.spill.is_some() {
            return Err(write_error("IDENT-08"));
        }
        self.keys.links = links.iter().map(|(old, new)| (old.to_vec(), new.to_vec())).collect();
        Ok(())
    }

    /// Names the keys whose ids the producer does not trust to name the same entity next time (IDENT-13 at the seal when a key is not in this revision or is given twice).
    pub fn weak(&mut self, keys: &[&[u8]]) -> Result<(), PvecError> {
        if self.spill.is_some() {
            return Err(write_error("IDENT-08"));
        }
        self.keys.weak = keys.iter().map(|k| k.to_vec()).collect();
        Ok(())
    }

    /// Keeps the id map in the file as well as returning it (kind 17, bit 3 of the identity header, `docs/IDENTITY.md` section 10), so the next revision can be compiled from the artifact alone. Call it before the first [`PvecWriter::push_keyed`].
    pub fn identity_embed_map(&mut self) {
        self.keys.embed = true;
    }

    /// Adds an entity under a key that names it across revisions (1 to 1,024 bytes, never repeated in one file, else
    /// `IDENT-06`). The content digest that tells an edit from no change is taken from the curve's canonical encoding.
    /// With an identity, every entity of the file must come in this way and the ids must run from 0 to n-1, or the
    /// seal refuses with `IDENT-08`.
    pub fn push_keyed(&mut self, id: EntityId, key: &[u8], curve: &Curve) -> Result<(), PvecError> {
        if key.is_empty() || key.len() > MAX_KEY_BYTES {
            return Err(write_error(IdentityError::Key.rule()));
        }
        let zero = EntityId::new(0).expect("zero is an entity id");
        let encoded = pvec_codec::encode(&[(zero, curve.clone())])
            .map_err(|e| PvecError::Write { rule: e.to_string() })?;
        let digest = u64::from_le_bytes(sha256(&encoded.bytes)[..8].try_into().expect("eight bytes"));
        self.push(id, curve)?;
        if let (Some(spill), Some(lineage)) = (&self.spill, &mut self.keys.lineage) {
            if self.keys.spilled.is_none() {
                let previous = match lineage.stream.take() {
                    Some(p) => Some(p),
                    None => lineage.previous.take().map(|(header, artifact_digest, map)| PreviousStream {
                        header,
                        artifact_digest,
                        map: Box::new(std::io::Cursor::new(map)),
                    }),
                }
                .map(|p| pvec_container::identity_spill::PreviousStream {
                    header: p.header,
                    artifact_digest: p.artifact_digest,
                    map: Box::new(IoRead(p.map)),
                });
                self.keys.spilled = Some(SpillCarry::new(
                    spill.writer.store(),
                    spill.writer.budget(),
                    lineage.scheme,
                    &lineage.seed,
                    previous,
                    self.keys.embed,
                ));
            }
            if let Some(carry) = &mut self.keys.spilled {
                carry.push(id, key, digest).map_err(carry_error)?;
            }
            return Ok(());
        }
        self.keys.rows.push((id.index(), key.to_vec(), digest));
        Ok(())
    }

    /// Seals the file and returns its bytes with the id map of this revision, which the next revision's
    /// [`Previous`] carries. The map is empty when the file has no identity.
    pub fn finish_with_id_map(mut self) -> Result<(Vec<u8>, Vec<u8>), PvecError> {
        if self.spill.is_some() {
            let (mut out, mut map) = (Vec::new(), Vec::new());
            self.finish_to_with_id_map(&mut out, &mut map)?;
            return Ok((out, map));
        }
        let (table, map) = match self.keys.table()? {
            Some((table, map)) => (Some(table), map),
            None => (None, Vec::new()),
        };
        let kept = if self.index.is_some() { table.clone() } else { None };
        if let Some(t) = table {
            self.inner.identity(t).map_err(refused)?;
            if self.keys.embed {
                self.inner.identity_map(map.clone());
            }
        }
        let bytes = match self.index {
            Some(index) => index.lay_out(self.inner, kept)?,
            None => self.inner.finish().map_err(refused)?,
        };
        Ok((bytes, map))
    }

    /// [`PvecWriter::finish_to`] with the id map of this revision written to `map_out` as it is built. On a writer made with [`PvecWriter::with_spill`] the keys are joined with the previous map in files, so neither the keys nor the map are ever held whole and the compile stays inside its budget at any number of entities. The map is the one [`PvecWriter::finish_with_id_map`] returns, and the file the one it returns. A failure of `map_out` is [`PvecError::Io`] with stage `"id map"`.
    pub fn finish_to_with_id_map(
        mut self,
        out: &mut impl std::io::Write,
        map_out: &mut dyn std::io::Write,
    ) -> Result<u64, PvecError> {
        let Some(spill) = self.spill.as_mut() else {
            let (bytes, map) = self.finish_with_id_map()?;
            map_out.write_all(&map).map_err(|e| io_error("id map", e))?;
            out.write_all(&bytes).map_err(|e| io_error("output", e))?;
            out.flush().map_err(|e| io_error("output", e))?;
            return Ok(bytes.len() as u64);
        };
        match self.keys.spilled.take() {
            Some(carry) => {
                let identity = carry.finish(&mut IoSink(&mut *map_out)).map_err(carry_error)?;
                map_out.flush().map_err(|e| io_error("id map", e))?;
                if identity.entities != u64::from(self.keys.pushed) {
                    return Err(write_error("IDENT-08"));
                }
                spill.writer.identity_spilled(identity);
            }
            None if !self.keys.rows.is_empty() => return Err(write_error("IDENT-08")),
            None => {}
        }
        self.finish_to(out)
    }
}
