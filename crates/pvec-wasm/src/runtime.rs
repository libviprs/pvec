use crate::abi::{
    TIER0_BOUND_NOT_MET, TIER0_CHORD_POLYLINE, TIER0_CONTROL_POLYGON, TIER0_EVALUATOR_REFUSED, TIER0_EXACT,
    TIER0_INFEASIBLE_OTHER, TIER0_VERTEX_CAP,
};
use crate::{AbiError, BufferKind, DISPLAY_FIDELITY, ElemType, Precision, View};
use pvec::unstable::{
    Aabb, Calibration, CrsKind, DefinitionFormat, Effect, FitMethod, InfeasibleReason, Limits, PixelFormat,
    Placement, PreviewForm, Provenance, RasterId, ReaderConfig, SpatialDirectory, Tier0Leaves, TileSlot,
    ViewportQuery, footprint,
};
use pvec::{
    Bounds2, Curve, CurveEval, EntityId, PvecError, PvecReader, Tessellate, TessellationContext,
    curve_distance, curve_meets_box,
};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// One entity of an open file.
struct Entity {
    id: EntityId,
    curve: Curve,
    /// `None` for a curve that has no bounds (an unbounded line), which no viewport can cull.
    bounds: Option<Bounds2>,
    style: u32,
    /// The leaf whose hot block it was read from, `None` for an advanced curve.
    cell: Option<u32>,
}

/// The spatial directory and the Tier 0 leaf table of a file that has them.
struct Index {
    dir: SpatialDirectory,
    leaves: Tier0Leaves,
}

/// The bytes a host has provided for a range-opened file, and the ranges the last call that could not
/// finish still needs. The reader's read callback and the runtime share it, so it is behind a lock
/// (contract: the callback has to be `Send + Sync`).
struct Ranges {
    len: u64,
    state: Mutex<RangeState>,
}

#[derive(Default)]
struct RangeState {
    /// Disjoint, ascending, never adjacent: provided ranges are merged.
    have: Vec<(u64, Vec<u8>)>,
    needed: Vec<(u64, u32)>,
}

impl Ranges {
    fn new(len: u64) -> Arc<Ranges> {
        Arc::new(Ranges { len, state: Mutex::new(RangeState::default()) })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, RangeState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Keeps `bytes` as the content of `offset..`, merging with whatever it overlaps or touches.
    fn provide(&self, offset: u64, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let end = offset + bytes.len() as u64;
        let mut st = self.lock();
        let (mut start, mut stop) = (offset, end);
        let mut merged: Vec<(u64, Vec<u8>)> = Vec::new();
        let mut absorbed: Vec<(u64, Vec<u8>)> = Vec::new();
        for (o, b) in st.have.drain(..) {
            if o <= end && o + b.len() as u64 >= offset {
                start = start.min(o);
                stop = stop.max(o + b.len() as u64);
                absorbed.push((o, b));
            } else {
                merged.push((o, b));
            }
        }
        let mut whole = vec![0u8; (stop - start) as usize];
        // older bytes first, so that what was just provided wins where they overlap
        for (o, b) in &absorbed {
            whole[(o - start) as usize..(o - start) as usize + b.len()].copy_from_slice(b);
        }
        whole[(offset - start) as usize..(offset - start) as usize + bytes.len()].copy_from_slice(bytes);
        merged.push((start, whole));
        merged.sort_by_key(|(o, _)| *o);
        st.have = merged;
    }

    fn covers(have: &[(u64, Vec<u8>)], offset: u64, len: u32) -> bool {
        have.iter().any(|(o, b)| *o <= offset && offset + u64::from(len) <= *o + b.len() as u64)
    }

    /// The bytes of `offset..offset + len` when they were provided. When they were not, the range is
    /// noted as needed and the read fails, which is how the reader finds out it has to stop.
    fn read(&self, offset: u64, len: u32) -> Result<Vec<u8>, String> {
        let mut st = self.lock();
        if let Some((o, b)) =
            st.have.iter().find(|(o, b)| *o <= offset && offset + u64::from(len) <= *o + b.len() as u64)
        {
            let at = (offset - o) as usize;
            return Ok(b[at..at + len as usize].to_vec());
        }
        if !st.needed.contains(&(offset, len)) {
            st.needed.push((offset, len));
        }
        Err("range not provided".to_string())
    }

    /// Drops the bytes of `offset..offset + len` from what was provided, keeping the rest of any range that held
    /// them. A tile's range goes when its handle is released (docs/WASM_ABI.md, the cache policy).
    fn forget(&self, offset: u64, len: u32) {
        let end = offset + u64::from(len);
        let mut st = self.lock();
        let mut kept: Vec<(u64, Vec<u8>)> = Vec::new();
        for (o, b) in st.have.drain(..) {
            let e = o + b.len() as u64;
            if e <= offset || o >= end {
                kept.push((o, b));
                continue;
            }
            if o < offset {
                kept.push((o, b[..(offset - o) as usize].to_vec()));
            }
            if e > end {
                kept.push((end, b[(end - o) as usize..].to_vec()));
            }
        }
        st.have = kept;
    }

    fn clear_needed(&self) {
        self.lock().needed.clear();
    }

    fn needed(&self) -> Vec<(u64, u32)> {
        self.lock().needed.clone()
    }

    /// Notes the part of `wanted` that was not provided as needed. True when something is.
    fn need_all(&self, wanted: Vec<(u64, u32)>) -> bool {
        let mut st = self.lock();
        let missing: Vec<(u64, u32)> =
            wanted.into_iter().filter(|(o, l)| !Ranges::covers(&st.have, *o, *l)).collect();
        st.needed = missing;
        !st.needed.is_empty()
    }
}

/// What a range-opened file has read so far: which leaves' hot blocks, and whether the advanced curves, are
/// in `File::entities`.
#[derive(Default)]
struct Loaded {
    cells: HashSet<u32>,
    advanced: bool,
    everything: bool,
}

/// What a file opened by ranges keeps besides its reader.
struct Ranged {
    ranges: Arc<Ranges>,
    loaded: RefCell<Loaded>,
}

/// The number and the family (0 `RASTER` or `CAL`, 1 `LIMIT`) of the rule a reader error names, when it is one of
/// those.
fn rule_number(error: &PvecError) -> Option<(u32, u32)> {
    let PvecError::Read { rule } = error else { return None };
    let (family, rest) = match rule.split_once('-')? {
        ("RASTER" | "CAL", rest) => (0, rest),
        ("LIMIT", rest) => (1, rest),
        _ => return None,
    };
    Some((rest.get(..2)?.parse().ok()?, family))
}

/// What reading the calibration gave: the calibration or none, or the rule that refused it (`None` when the error
/// names no `CAL-NN` or `LIMIT-NN` rule).
type CalibrationRead = Result<Option<Rc<Calibration>>, Option<(u32, u32)>>;

/// Reads the calibration through `reader`, once per file: at open for a file opened whole, since its reader may
/// not be kept, and at the first calibration call for one opened by ranges. `None` while a range is missing.
fn read_calibration(reader: &PvecReader, ranged: Option<&Ranged>) -> Option<CalibrationRead> {
    if let Some(r) = ranged {
        r.ranges.clear_needed();
    }
    match reader.calibration() {
        Ok(c) => Some(Ok(c.map(Rc::new))),
        Err(_) if ranged.is_some_and(|r| !r.ranges.needed().is_empty()) => None,
        Err(e) => Some(Err(rule_number(&e))),
    }
}

/// What reading the raster stream gave: the placements, no stream, or the error of a damaged one.
type Placements = Result<Option<Rc<Vec<Placement>>>, AbiError>;

/// What an open file keeps: the entities, keyed by id, and its index. A file opened from whole bytes has
/// every entity from the start; one opened by ranges has the entities of the leaves its calls have read.
/// A batch shares the entities it holds, so releasing the file does not pull the curves out from under it.
/// A directory the reader refused is kept as the error, so that only the calls that need it fail. The
/// reader is kept when a call can still read through it: the file has an index, or it is behind ranges.
struct File {
    reader: Option<PvecReader>,
    entities: RefCell<BTreeMap<u32, Rc<Entity>>>,
    /// The entities read so far by the leaf they came from (0 for the advanced curves), each list ascending by id, so a page of
    /// one leaf costs the page (issue #238).
    by_cell: RefCell<BTreeMap<u32, Vec<Rc<Entity>>>>,
    index: Result<Option<Index>, AbiError>,
    ranged: Option<Ranged>,
    /// The raster placements once read (`None` until then): the error of a damaged stream, no stream, or the placements.
    rasters: RefCell<Option<Placements>>,
    /// The rasters a call found it cannot draw, by raster id, with the rule: its number and its family (0
    /// `RASTER-NN`, 1 `LIMIT-NN`).
    skipped: RefCell<BTreeMap<u32, (u32, u32)>>,
    /// The rule that refused the whole raster stream, when it names one, in the same form.
    stream_rule: Cell<Option<(u32, u32)>>,
    /// The calibration once read (`None` until then), the manifest's unit, and whether the open skipped a
    /// calibration (`Effect::Uncalibrated`).
    calibration: RefCell<Option<CalibrationRead>>,
    metres_per_unit: f64,
    uncalibrated: bool,
}

/// What the spatial directory of a file says about itself.
#[derive(Clone, Debug, PartialEq)]
pub struct DirectoryInfo {
    /// Leaves.
    pub cells: u32,
    /// Levels of the tree; 1 for a single leaf.
    pub height: u32,
    /// Hot entities the leaves hold.
    pub entities: u32,
    /// Leaves that have a Tier 0 block.
    pub tier0_leaves: u32,
    /// The box of the whole tree.
    pub bounds: Bounds2,
    /// The box of the advanced curves (splines and composites), which no leaf holds.
    pub advanced_bounds: Option<Bounds2>,
}

/// The leaves a window touches, as parallel arrays (a `directory_query` result). Entry `i` of each of
/// `ids`, `entities`, `has_tier0` and `stored_bytes` is leaf `i`; `bounds` has four numbers per leaf.
#[derive(Clone, Debug, PartialEq)]
pub struct CellList {
    /// The cell ids, ascending.
    pub ids: Vec<u32>,
    /// Hot entities in each leaf.
    pub entities: Vec<u32>,
    /// 1 when the leaf has a Tier 0 block, else 0.
    pub has_tier0: Vec<u32>,
    /// The stored bytes of each leaf's hot blocks.
    pub stored_bytes: Vec<f64>,
    /// `min_x, min_y, max_x, max_y` of each leaf.
    pub bounds: Vec<f64>,
}

/// The Tier 0 stream of a window (a `tier0_viewport` result): one entry per hot entity of the window,
/// ascending by entity id, as parallel arrays, and the counts that make the coverage auditable.
#[derive(Clone, Debug, PartialEq)]
pub struct Tier0Stream {
    /// The entity of each entry.
    pub ids: Vec<u32>,
    /// `TIER0_*` code of each entry.
    pub codes: Vec<u32>,
    /// The declared error of each entry in world units: 0 for an exact entry, the stored bound for a
    /// preview, NaN for an entity declared infeasible.
    pub error_bounds: Vec<f64>,
    /// `entries + 1` indices into `vertices` (points, not numbers); a preview owns a range, any other entry an empty one.
    pub offsets: Vec<u32>,
    /// Interleaved `x, y` of the previews, in world space, after the stored `f32` quantisation.
    pub vertices: Vec<f64>,
    /// Entries that go out exact.
    pub exact: u32,
    /// Entries that are previews.
    pub previews: u32,
    /// Entries declared infeasible.
    pub infeasible: u32,
    /// Entities of the window that no entry covers: the advanced curves, and the hot entities of a leaf with no block.
    pub uncovered: u32,
    /// Leaves of the window whose block was read.
    pub leaves_read: u32,
    /// Leaves of the window with no Tier 0 block.
    pub leaves_without_block: u32,
    /// 1 when the bounds of the advanced curves meet the window.
    pub advanced_in_view: u32,
}

/// One row of a Tier 0 stream before it is packed: entity id, `TIER0_*` code, declared error, preview points.
type Tier0Row = (u32, u32, f64, Vec<[f64; 2]>);

/// The rows of one leaf's plan: its exact entities, its previews and the entities declared infeasible.
fn plan_rows(plan: &pvec::unstable::Tier0Plan) -> Vec<Tier0Row> {
    let mut rows: Vec<Tier0Row> =
        plan.exact_ids().map(|id| (id.index(), TIER0_EXACT, 0.0, Vec::new())).collect();
    rows.extend(plan.previews().iter().map(|p| {
        let code = match p.form() {
            PreviewForm::ControlPolygon => TIER0_CONTROL_POLYGON,
            PreviewForm::ChordPolyline => TIER0_CHORD_POLYLINE,
        };
        (p.replaces().index(), code, p.error_bound(), p.points())
    }));
    rows.extend(plan.infeasible().iter().map(|i| {
        let code = match i.reason {
            InfeasibleReason::EvaluatorRefused => TIER0_EVALUATOR_REFUSED,
            InfeasibleReason::VertexCap => TIER0_VERTEX_CAP,
            InfeasibleReason::BoundNotMet => TIER0_BOUND_NOT_MET,
            _ => TIER0_INFEASIBLE_OTHER,
        };
        (i.id.index(), code, f64::NAN, Vec::new())
    }));
    rows
}

/// Packs rows, ascending by entity id, into the parallel arrays of a [`Tier0Stream`].
fn tier0_stream(
    rows: Vec<Tier0Row>,
    uncovered: u32,
    leaves_read: u32,
    leaves_without_block: u32,
    advanced_in_view: u32,
) -> Tier0Stream {
    let mut s = Tier0Stream {
        ids: Vec::with_capacity(rows.len()),
        codes: Vec::with_capacity(rows.len()),
        error_bounds: Vec::with_capacity(rows.len()),
        offsets: vec![0],
        vertices: Vec::new(),
        exact: 0,
        previews: 0,
        infeasible: 0,
        uncovered,
        leaves_read,
        leaves_without_block,
        advanced_in_view,
    };
    for (id, code, error, points) in rows {
        match code {
            TIER0_EXACT => s.exact += 1,
            TIER0_CONTROL_POLYGON | TIER0_CHORD_POLYLINE => s.previews += 1,
            _ => s.infeasible += 1,
        }
        s.ids.push(id);
        s.codes.push(code);
        s.error_bounds.push(error);
        s.vertices.extend(points.iter().flatten());
        s.offsets.push((s.vertices.len() / 2) as u32);
    }
    s
}

fn meets(b: &Bounds2, q: &Bounds2) -> bool {
    b.min[0] <= q.max[0] && b.max[0] >= q.min[0] && b.min[1] <= q.max[1] && b.max[1] >= q.min[1]
}

fn entity(cell: Option<u32>, id: EntityId, curve: Curve, style: u32) -> (u32, Rc<Entity>) {
    (id.index(), Rc::new(Entity { id, bounds: curve.bounds().ok(), curve, style, cell }))
}

/// The spatial directory and Tier 0 leaf table of an opened reader, `Ok(None)` for a file with no directory.
/// The reader configuration of every open path: the browser limits, because the module runs in a tab where a
/// hostile file is a tab that stops responding. (Until issue 217 the module opened with `Limits::DEFAULT`.)
fn browser() -> ReaderConfig {
    ReaderConfig { limits: Limits::BROWSER, ..ReaderConfig::default() }
}

/// Adds entities to the per-leaf index, keeping each leaf's list ascending by entity id.
fn index_by_cell<'a>(
    by_cell: &mut BTreeMap<u32, Vec<Rc<Entity>>>,
    read: impl Iterator<Item = &'a Rc<Entity>>,
) {
    let mut touched = std::collections::BTreeSet::new();
    for e in read {
        let cell = e.cell.unwrap_or(0);
        by_cell.entry(cell).or_default().push(Rc::clone(e));
        touched.insert(cell);
    }
    for cell in touched {
        if let Some(list) = by_cell.get_mut(&cell) {
            list.sort_unstable_by_key(|e| e.id.index());
        }
    }
}

fn index_of(reader: &PvecReader) -> Result<Option<Index>, AbiError> {
    match reader.spatial_directory() {
        Ok(Some(dir)) => match reader.tier0_leaves(&dir) {
            Ok(leaves) => Ok(Some(Index { dir, leaves })),
            Err(_) => Err(AbiError::Read),
        },
        Ok(None) => Ok(None),
        Err(_) => Err(AbiError::Read),
    }
}

enum Vertices {
    F64(Vec<f64>),
    F32(Vec<f32>),
}

/// The four arrays of a result, and the scalars that go with them.
struct Packed {
    vertices: Vertices,
    offsets: Vec<u32>,
    ids: Vec<u32>,
    styles: Vec<u32>,
    origin: [f64; 2],
    failed: u32,
}

/// An array of a raster result, by element type.
enum RasterArray<'a> {
    U8(&'a [u8]),
    U32(&'a [u32]),
    F64(&'a [f64]),
}

enum Item {
    File(Rc<File>),
    Batch {
        picked: Vec<Rc<Entity>>,
        truncated: bool,
    },
    /// A file opened by ranges that has not finished opening: it holds the ranges provided so far.
    Opening(Arc<Ranges>),
    Tessellation(Packed),
    Cells(CellList),
    Tier0(Tier0Stream),
    /// A raster placement (`raster_placement`): the six coefficients, the numeric fields, the attribution and the digest.
    Placement {
        map: Vec<f64>,
        fields: Vec<u32>,
        attribution: Vec<u8>,
        digest: Vec<u8>,
    },
    /// The tiles of a viewport (`raster_plan`) as parallel arrays, numbered as in `docs/WASM_ABI.md`: `u32s` are
    /// arrays 0 (raster ids), 1 (levels), 2 (tile table), 3 (col, row), 4 (block ids), 6 (lengths), 7 (inline
    /// flags) and 9 (range table); `f64s` are arrays 5 (file offsets) and 8 (merged ranges).
    RasterPlan {
        u32s: [Vec<u32>; 8],
        f64s: [Vec<f64>; 2],
    },
    /// The encoded bytes of one tile and, on a range-opened file, the range to drop from the provided ones when it
    /// is released.
    Tile {
        bytes: Vec<u8>,
        forget: Option<(Arc<Ranges>, u64, u32)>,
    },
    /// A text of the calibration (`calibration_text`), as UTF-8 bytes in array 0.
    Text(Vec<u8>),
}

struct Slot {
    generation: u16,
    item: Option<Item>,
}

/// Every handle, every batch and every packed result of one module instance.
///
/// A handle is a 15 bit generation and a 16 bit index in one `u32` below 2^31, so a handle that was
/// released stays refused for the next 32,767 reuses of its slot. Nothing here is shared between threads: a module instance is one thread.
#[derive(Default)]
pub struct Runtime {
    slots: Vec<Slot>,
    /// Stands in for the size of linear memory off `wasm32`.
    #[cfg(not(target_arch = "wasm32"))]
    grown: u32,
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Runtime {{ {} slots }}", self.slots.len())
    }
}

const INDEX_BITS: u32 = 16;

impl Runtime {
    /// A runtime with nothing open.
    pub fn new() -> Runtime {
        Runtime::default()
    }

    fn insert(&mut self, item: Item) -> u32 {
        let at = match self.slots.iter().position(|s| s.item.is_none()) {
            Some(at) => at,
            None => {
                self.slots.push(Slot { generation: 0, item: None });
                self.slots.len() - 1
            }
        };
        let slot = &mut self.slots[at];
        slot.item = Some(item);
        (u32::from(slot.generation) << INDEX_BITS) | at as u32
    }

    fn get(&self, handle: u32) -> Result<&Item, AbiError> {
        let slot = self.slots.get((handle & ((1 << INDEX_BITS) - 1)) as usize).ok_or(AbiError::Released)?;
        match &slot.item {
            Some(item) if u32::from(slot.generation) == handle >> INDEX_BITS => Ok(item),
            _ => Err(AbiError::Released),
        }
    }

    fn packed(&self, handle: u32) -> Result<&Packed, AbiError> {
        match self.get(handle)? {
            Item::Tessellation(p) => Ok(p),
            _ => Err(AbiError::WrongKind),
        }
    }

    /// Opens a PVec file held in memory and returns its handle.
    pub fn open(&mut self, bytes: Vec<u8>) -> Result<u32, AbiError> {
        let read = |_: PvecError| AbiError::Read;
        let reader = PvecReader::open_with_config(bytes, browser()).map_err(read)?;
        let loaded = reader.entities_in(None, true).map_err(read)?;
        let entities: BTreeMap<u32, Rc<Entity>> =
            loaded.into_iter().map(|(cell, id, curve, style)| entity(cell, id, curve, style)).collect();
        let by_cell = RefCell::new(BTreeMap::new());
        index_by_cell(&mut by_cell.borrow_mut(), entities.values());
        let index = index_of(&reader);
        // a reader is kept when a call can still read through it: an index, or rasters
        let rasters = reader.raster_placements().map(|p| (!p.is_empty()).then_some(p));
        let calibration = read_calibration(&reader, None);
        let metres_per_unit = reader.manifest().metres_per_unit;
        let uncalibrated = reader.skipped_effects().iter().any(|(_, e)| *e == Effect::Uncalibrated);
        let reader =
            if matches!(index, Ok(None)) && matches!(rasters, Ok(None)) { None } else { Some(reader) };
        Ok(self.insert(Item::File(Rc::new(File {
            reader,
            entities: RefCell::new(entities),
            by_cell,
            index,
            ranged: None,
            stream_rule: Cell::new(rasters.as_ref().err().and_then(rule_number)),
            rasters: RefCell::new(Some(rasters.map(|p| p.map(Rc::new)).map_err(|_| AbiError::Read))),
            skipped: RefCell::default(),
            calibration: RefCell::new(calibration),
            metres_per_unit,
            uncalibrated,
        }))))
    }

    /// Starts opening a file of `len` bytes that the host serves by byte ranges, and returns a handle that
    /// becomes the file's when [`Runtime::open_poll`] succeeds. Nothing is read yet.
    pub fn open_ranged(&mut self, len: u64) -> Result<u32, AbiError> {
        if len == 0 {
            return Err(AbiError::BadArgument);
        }
        Ok(self.insert(Item::Opening(Ranges::new(len))))
    }

    fn ranges_of(&self, handle: u32) -> Result<Arc<Ranges>, AbiError> {
        match self.get(handle)? {
            Item::Opening(r) => Ok(Arc::clone(r)),
            Item::File(f) => f.ranged.as_ref().map(|r| Arc::clone(&r.ranges)).ok_or(AbiError::WrongKind),
            _ => Err(AbiError::WrongKind),
        }
    }

    /// Hands the module the bytes at `offset` of a range-opened file. It may be more than was asked for,
    /// and a later call is served from what was provided without asking again.
    pub fn provide_range(&mut self, handle: u32, offset: u64, bytes: &[u8]) -> Result<(), AbiError> {
        let ranges = self.ranges_of(handle)?;
        match offset.checked_add(bytes.len() as u64) {
            Some(end) if end <= ranges.len => {
                ranges.provide(offset, bytes);
                Ok(())
            }
            _ => Err(AbiError::BadArgument),
        }
    }

    /// The ranges the last call on `handle` that returned [`AbiError::NeedRange`] needs, in the order the
    /// reader would ask for them. The list is empty after a call that finished.
    pub fn needed(&self, handle: u32) -> Result<Vec<(u64, u32)>, AbiError> {
        Ok(self.ranges_of(handle)?.needed())
    }

    /// Tries to finish opening: it reads the header, the manifest, the block directory and the spatial
    /// directory from what was provided, and no entity. It returns the handle (now a file) or
    /// [`AbiError::NeedRange`], and may be called again after the ranges in [`Runtime::needed`] are provided.
    pub fn open_poll(&mut self, handle: u32) -> Result<u32, AbiError> {
        let ranges = match self.get(handle)? {
            Item::Opening(r) => Arc::clone(r),
            Item::File(f) if f.ranged.is_some() => return Ok(handle),
            _ => return Err(AbiError::WrongKind),
        };
        ranges.clear_needed();
        let source = Arc::clone(&ranges);
        let opened = PvecReader::open_ranges_with_config(
            ranges.len,
            move |offset, len| source.read(offset, len),
            browser(),
        );
        let reader = match opened {
            Ok(r) => r,
            Err(_) => {
                return Err(if ranges.needed().is_empty() { AbiError::Read } else { AbiError::NeedRange });
            }
        };
        let index = index_of(&reader);
        if index.is_err() && !ranges.needed().is_empty() {
            return Err(AbiError::NeedRange);
        }
        let metres_per_unit = reader.manifest().metres_per_unit;
        let uncalibrated = reader.skipped_effects().iter().any(|(_, e)| *e == Effect::Uncalibrated);
        let file = File {
            reader: Some(reader),
            entities: RefCell::new(BTreeMap::new()),
            by_cell: RefCell::default(),
            index,
            ranged: Some(Ranged { ranges, loaded: RefCell::new(Loaded::default()) }),
            rasters: RefCell::default(),
            skipped: RefCell::default(),
            stream_rule: Cell::default(),
            calibration: RefCell::default(),
            metres_per_unit,
            uncalibrated,
        };
        let at = (handle & ((1 << INDEX_BITS) - 1)) as usize;
        self.slots[at].item = Some(Item::File(Rc::new(file)));
        Ok(handle)
    }

    /// Reads the entities a window needs into a range-opened file: the hot blocks of the leaves it touches
    /// and, when their bounds can meet it, the advanced curves. Every range that is missing is named at
    /// once ([`AbiError::NeedRange`]). A file opened from whole bytes has all of them already.
    fn load(&self, file: &File, window: &Bounds2) -> Result<(), AbiError> {
        let Some(ranged) = &file.ranged else { return Ok(()) };
        let reader = file.reader.as_ref().ok_or(AbiError::Read)?;
        let (cells, advanced) = match file.index.as_ref().map_err(|e| *e)? {
            Some(index) => {
                let q = Aabb::new(window.min, window.max).map_err(|_| AbiError::BadArgument)?;
                let cells: Vec<u32> = index.dir.query(&q).map(|c| c.id.get()).collect();
                (Some(cells), index.dir.advanced_bounds().is_none_or(|a| a.intersects(&q)))
            }
            None => (None, true),
        };
        self.load_cells(file, ranged, reader, cells.as_deref(), advanced)
    }

    fn load_cells(
        &self,
        file: &File,
        ranged: &Ranged,
        reader: &PvecReader,
        cells: Option<&[u32]>,
        advanced: bool,
    ) -> Result<(), AbiError> {
        let (want_cells, want_advanced) = {
            let have = ranged.loaded.borrow();
            if have.everything {
                return Ok(());
            }
            let missing =
                cells.map(|c| c.iter().copied().filter(|c| !have.cells.contains(c)).collect::<Vec<_>>());
            (missing, advanced && !have.advanced)
        };
        if want_cells.as_ref().is_some_and(Vec::is_empty) && !want_advanced {
            return Ok(());
        }
        ranged.ranges.clear_needed();
        let wanted =
            reader.entity_ranges(want_cells.as_deref(), want_advanced).map_err(|_| AbiError::Read)?;
        if ranged.ranges.need_all(wanted) {
            return Err(AbiError::NeedRange);
        }
        let read = reader.entities_in(want_cells.as_deref(), want_advanced);
        let read = read.map_err(|_| {
            if ranged.ranges.needed().is_empty() { AbiError::Read } else { AbiError::NeedRange }
        })?;
        let mut entities = file.entities.borrow_mut();
        let mut fresh = Vec::new();
        for (cell, id, curve, style) in read {
            let (key, e) = entity(cell, id, curve, style);
            fresh.push(Rc::clone(&e));
            entities.insert(key, e);
        }
        index_by_cell(&mut file.by_cell.borrow_mut(), fresh.iter());
        let mut have = ranged.loaded.borrow_mut();
        match want_cells {
            Some(c) => have.cells.extend(c),
            None => have.everything = true,
        }
        have.advanced |= want_advanced;
        Ok(())
    }

    /// The entities of `file` whose bounds meet `bounds`, at most `budget` of them in ascending id
    /// order, as a batch handle. On a file opened by ranges it reads the leaves the window touches first,
    /// and returns [`AbiError::NeedRange`] until the host has provided them.
    pub fn query_viewport(&mut self, file: u32, bounds: Bounds2, budget: u32) -> Result<u32, AbiError> {
        let file = self.file(file)?;
        if bounds.min.iter().chain(&bounds.max).any(|v| v.is_nan()) {
            return Err(AbiError::BadArgument);
        }
        self.load(&file, &bounds)?;
        let mut picked: Vec<Rc<Entity>> = file
            .entities
            .borrow()
            .values()
            .filter(|e| e.bounds.as_ref().is_none_or(|b| meets(b, &bounds)))
            .cloned()
            .collect();
        let truncated = picked.len() > budget as usize;
        picked.truncate(budget as usize);
        Ok(self.insert(Item::Batch { picked, truncated }))
    }

    /// A page of one leaf's entities (issue #238): `count` of them from the `first`th, ascending by entity id, as a batch.
    /// Cell 0 is the advanced curves, which no leaf holds. The batch is truncated when more of the leaf remain. A page
    /// past the end is an empty batch. A file opened by ranges reads that leaf's hot blocks (or the advanced chunks) first.
    pub fn query_leaf(&mut self, file: u32, cell: u32, first: u32, count: u32) -> Result<u32, AbiError> {
        let file = self.file(file)?;
        let index = file.index.as_ref().map_err(|e| *e)?.as_ref().ok_or(AbiError::NoIndex)?;
        if cell != 0 && !index.dir.query(&index.dir.bounds()).any(|c| c.id.get() == cell) {
            return Err(AbiError::BadArgument);
        }
        if let Some(ranged) = &file.ranged {
            let reader = file.reader.as_ref().ok_or(AbiError::Read)?;
            let leaf = [cell];
            self.load_cells(&file, ranged, reader, Some(if cell == 0 { &[] } else { &leaf }), cell == 0)?;
        }
        let by_cell = file.by_cell.borrow();
        let all = by_cell.get(&cell).map_or(&[][..], Vec::as_slice);
        let start = (first as usize).min(all.len());
        let end = start.saturating_add(count as usize).min(all.len());
        let picked = all[start..end].to_vec();
        Ok(self.insert(Item::Batch { picked, truncated: end < all.len() }))
    }

    /// The exact distance in source units from `(x, y)` to the geometry of entity `entity` (issue #252), computed on
    /// the curve itself with no tessellation. Refused: a handle that is not live ([`AbiError::Released`]) or not a file
    /// ([`AbiError::WrongKind`]), a non-finite coordinate, an entity the file does not hold (on a range-opened file,
    /// one no call has read yet) and a curve with no exact distance such as an unbounded line
    /// ([`AbiError::BadArgument`]). Every entity this runtime holds is exact geometry, so there is no preview to fall
    /// back to.
    pub fn entity_distance(&self, file: u32, entity: u32, x: f64, y: f64) -> Result<f64, AbiError> {
        let file = self.file(file)?;
        if !(x.is_finite() && y.is_finite()) {
            return Err(AbiError::BadArgument);
        }
        let entities = file.entities.borrow();
        let e = entities.get(&entity).ok_or(AbiError::BadArgument)?;
        curve_distance(&e.curve, x, y).ok_or(AbiError::BadArgument)
    }

    /// Whether the geometry of entity `entity` meets `bounds`, touching included (issue #252). The refusals are those
    /// of [`Runtime::entity_distance`], with a box that is not finite or is inverted in place of the coordinates.
    pub fn entity_touches_box(&self, file: u32, entity: u32, bounds: Bounds2) -> Result<bool, AbiError> {
        let file = self.file(file)?;
        let ordered = bounds.min[0] <= bounds.max[0] && bounds.min[1] <= bounds.max[1];
        if !(bounds.min.iter().chain(&bounds.max).all(|v| v.is_finite()) && ordered) {
            return Err(AbiError::BadArgument);
        }
        let entities = file.entities.borrow();
        let e = entities.get(&entity).ok_or(AbiError::BadArgument)?;
        Ok(curve_meets_box(&e.curve, bounds.min, bounds.max))
    }

    fn file(&self, handle: u32) -> Result<Rc<File>, AbiError> {
        match self.get(handle)? {
            Item::File(f) => Ok(Rc::clone(f)),
            _ => Err(AbiError::WrongKind),
        }
    }

    /// What the spatial directory of `file` says, `None` for a file that has none. A directory the reader
    /// refused when the file was opened is [`AbiError::Read`] here.
    pub fn directory(&self, file: u32) -> Result<Option<DirectoryInfo>, AbiError> {
        let file = self.file(file)?;
        let Some(index) = file.index.as_ref().map_err(|e| *e)? else { return Ok(None) };
        let boxed = |a: Aabb| Bounds2 { min: a.min(), max: a.max() };
        let count = |n: u64| u32::try_from(n).unwrap_or(u32::MAX);
        Ok(Some(DirectoryInfo {
            cells: count(index.dir.cells() as u64),
            height: index.dir.height(),
            entities: count(index.dir.entities()),
            tier0_leaves: count(index.leaves.len() as u64),
            bounds: boxed(index.dir.bounds()),
            advanced_bounds: index.dir.advanced_bounds().map(boxed),
        }))
    }

    /// The leaves whose bounds touch `bounds`, in ascending cell id, as a handle.
    pub fn directory_query(&mut self, file: u32, bounds: Bounds2) -> Result<u32, AbiError> {
        let file = self.file(file)?;
        let index = file.index.as_ref().map_err(|e| *e)?.as_ref().ok_or(AbiError::NoIndex)?;
        let reader = file.reader.as_ref().ok_or(AbiError::Read)?;
        let q = Aabb::new(bounds.min, bounds.max).map_err(|_| AbiError::BadArgument)?;
        let mut list = CellList {
            ids: Vec::new(),
            entities: Vec::new(),
            has_tier0: Vec::new(),
            stored_bytes: Vec::new(),
            bounds: Vec::new(),
        };
        for cell in index.dir.query(&q) {
            list.ids.push(cell.id.get());
            list.entities.push(cell.entities);
            list.has_tier0.push(u32::from(index.leaves.block(cell.id).is_some()));
            list.stored_bytes.push(reader.stored_bytes(cell.blocks) as f64);
            list.bounds.extend([
                cell.bounds.min()[0],
                cell.bounds.min()[1],
                cell.bounds.max()[0],
                cell.bounds.max()[1],
            ]);
        }
        Ok(self.insert(Item::Cells(list)))
    }

    /// The cells of a `directory_query` result.
    pub fn cells(&self, result: u32) -> Result<&CellList, AbiError> {
        match self.get(result)? {
            Item::Cells(c) => Ok(c),
            _ => Err(AbiError::WrongKind),
        }
    }

    /// Array `which` of a cells result: 0 ids, 1 entities, 2 has Tier 0 (`Uint32Array`), 3 stored bytes,
    /// 4 bounds (`Float64Array`).
    pub fn cells_view(&self, result: u32, which: u32) -> Result<View, AbiError> {
        let c = self.cells(result)?;
        match which {
            0 => Ok(view_u32(&c.ids)),
            1 => Ok(view_u32(&c.entities)),
            2 => Ok(view_u32(&c.has_tier0)),
            3 => Ok(view_f64(&c.stored_bytes)),
            4 => Ok(view_f64(&c.bounds)),
            _ => Err(AbiError::BadArgument),
        }
    }

    /// The Tier 0 stream of the window: for each hot entity of the leaves it touches (and whose own bounds
    /// meet it), whether it goes out exact, as a preview with its declared error, or declared infeasible,
    /// and how many entities of the window no entry covers.
    pub fn tier0_viewport(&mut self, file: u32, bounds: Bounds2) -> Result<u32, AbiError> {
        let file = self.file(file)?;
        let index = file.index.as_ref().map_err(|e| *e)?.as_ref().ok_or(AbiError::NoIndex)?;
        let reader = file.reader.as_ref().ok_or(AbiError::Read)?;
        let q = Aabb::new(bounds.min, bounds.max).map_err(|_| AbiError::BadArgument)?;
        let touched: Vec<_> = index.dir.query(&q).collect();
        let inside = |c: &pvec::unstable::Cell| {
            c.bounds.min()[0] >= q.min()[0]
                && c.bounds.min()[1] >= q.min()[1]
                && c.bounds.max()[0] <= q.max()[0]
                && c.bounds.max()[1] <= q.max()[1]
        };
        if let Some(ranged) = &file.ranged {
            // The Tier 0 blocks of the leaves the window touches, and the hot blocks of the leaves it only
            // cuts: a leaf inside the window has all its entities in it, so its count is known without them.
            let with_block: Vec<_> =
                touched.iter().map(|c| c.id).filter(|id| index.leaves.block(*id).is_some()).collect();
            let cut: Vec<u32> = touched.iter().filter(|c| !inside(c)).map(|c| c.id.get()).collect();
            let advanced = index.dir.advanced_bounds().is_none_or(|a| a.intersects(&q));
            ranged.ranges.clear_needed();
            let mut wanted = reader.tier0_ranges(&index.leaves, &with_block).map_err(|_| AbiError::Read)?;
            let have = ranged.loaded.borrow();
            let cut_missing: Vec<u32> =
                cut.iter().copied().filter(|c| !have.cells.contains(c) && !have.everything).collect();
            let adv_missing = advanced && !have.advanced && !have.everything;
            drop(have);
            if !cut_missing.is_empty() || adv_missing {
                wanted.extend(
                    reader.entity_ranges(Some(&cut_missing), adv_missing).map_err(|_| AbiError::Read)?,
                );
            }
            if ranged.ranges.need_all(wanted) {
                return Err(AbiError::NeedRange);
            }
            self.load_cells(&file, ranged, reader, Some(&cut), advanced)?;
        }
        let ranged_counts = file.ranged.as_ref().map(|_| {
            touched
                .iter()
                .filter(|c| inside(c))
                .map(|c| (c.id.get(), c.entities))
                .collect::<BTreeMap<u32, u32>>()
        });
        let mut rows: Vec<(u32, u32, f64, Vec<[f64; 2]>)> = Vec::new();
        let (mut leaves_read, mut leaves_without_block) = (0, 0);
        for cell in index.dir.query(&q) {
            let plan = reader.tier0_plan(&index.leaves, cell.id).map_err(|_| AbiError::Read)?;
            let Some(plan) = plan else {
                leaves_without_block += 1;
                continue;
            };
            leaves_read += 1;
            rows.extend(plan_rows(&plan));
        }
        let entities = file.entities.borrow();
        // A leaf inside the window is not loaded on a file opened by ranges, and all of its entities are in the window.
        let in_window = |id: u32| match entities.get(&id) {
            Some(e) => e.bounds.as_ref().is_none_or(|b| meets(b, &bounds)),
            None => ranged_counts.is_some(),
        };
        rows.retain(|r| in_window(r.0));
        rows.sort_unstable_by_key(|r| r.0);
        let wanted = match &ranged_counts {
            None => entities.values().filter(|e| e.bounds.as_ref().is_none_or(|b| meets(b, &bounds))).count(),
            Some(inside) => {
                let whole: usize = inside.values().map(|n| *n as usize).sum();
                let cut = entities
                    .values()
                    .filter(|e| e.cell.is_none_or(|c| !inside.contains_key(&c)))
                    .filter(|e| e.bounds.as_ref().is_none_or(|b| meets(b, &bounds)))
                    .count();
                whole + cut
            }
        };
        let advanced_in_view = u32::from(index.dir.advanced_bounds().is_some_and(|a| a.intersects(&q)));
        let uncovered = wanted.saturating_sub(rows.len()) as u32;
        let s = tier0_stream(rows, uncovered, leaves_read, leaves_without_block, advanced_in_view);
        Ok(self.insert(Item::Tier0(s)))
    }

    /// The Tier 0 stream of one leaf: its own entries, ascending by entity id, with no window to cull by and no
    /// count over the file (issue #238). `uncovered` is the leaf's entities less its entries, so all of them when
    /// the leaf has no block. A file opened by ranges needs only that leaf's Tier 0 block.
    pub fn tier0_leaf(&mut self, file: u32, cell: u32) -> Result<u32, AbiError> {
        let file = self.file(file)?;
        let index = file.index.as_ref().map_err(|e| *e)?.as_ref().ok_or(AbiError::NoIndex)?;
        let reader = file.reader.as_ref().ok_or(AbiError::Read)?;
        let everything = index.dir.bounds();
        let leaf = index.dir.query(&everything).find(|c| c.id.get() == cell).ok_or(AbiError::BadArgument)?;
        let has_block = index.leaves.block(leaf.id).is_some();
        if let Some(ranged) = &file.ranged {
            ranged.ranges.clear_needed();
            let wanted = if has_block {
                reader.tier0_ranges(&index.leaves, &[leaf.id]).map_err(|_| AbiError::Read)?
            } else {
                Vec::new()
            };
            if ranged.ranges.need_all(wanted) {
                return Err(AbiError::NeedRange);
            }
        }
        let Some(plan) = reader.tier0_plan(&index.leaves, leaf.id).map_err(|_| AbiError::Read)? else {
            return Ok(self.insert(Item::Tier0(tier0_stream(Vec::new(), leaf.entities, 0, 1, 0))));
        };
        let mut rows = plan_rows(&plan);
        rows.sort_unstable_by_key(|r| r.0);
        let uncovered = leaf.entities.saturating_sub(rows.len() as u32);
        Ok(self.insert(Item::Tier0(tier0_stream(rows, uncovered, 1, 0, 0))))
    }

    /// The Tier 0 stream of a `tier0_viewport` result.
    pub fn tier0(&self, result: u32) -> Result<&Tier0Stream, AbiError> {
        match self.get(result)? {
            Item::Tier0(t) => Ok(t),
            _ => Err(AbiError::WrongKind),
        }
    }

    /// Array `which` of a Tier 0 result: 0 entity ids, 1 codes, 3 offsets (`Uint32Array`), 2 declared
    /// errors and 4 vertices (`Float64Array`).
    pub fn tier0_view(&self, result: u32, which: u32) -> Result<View, AbiError> {
        let t = self.tier0(result)?;
        match which {
            0 => Ok(view_u32(&t.ids)),
            1 => Ok(view_u32(&t.codes)),
            2 => Ok(view_f64(&t.error_bounds)),
            3 => Ok(view_u32(&t.offsets)),
            4 => Ok(view_f64(&t.vertices)),
            _ => Err(AbiError::BadArgument),
        }
    }

    /// Scalar `which` of a Tier 0 result: 0 entries, 1 exact, 2 previews, 3 infeasible, 4 uncovered,
    /// 5 leaves read, 6 leaves without a block, 7 advanced curves in view.
    pub fn tier0_stat(&self, result: u32, which: u32) -> Result<u32, AbiError> {
        let t = self.tier0(result)?;
        match which {
            0 => Ok(t.ids.len() as u32),
            1 => Ok(t.exact),
            2 => Ok(t.previews),
            3 => Ok(t.infeasible),
            4 => Ok(t.uncovered),
            5 => Ok(t.leaves_read),
            6 => Ok(t.leaves_without_block),
            7 => Ok(t.advanced_in_view),
            _ => Err(AbiError::BadArgument),
        }
    }

    /// The placements of a file, read once: `NoRaster` when it has no raster stream, `NeedRange` while a
    /// range-opened file lacks the block that holds it.
    fn placements(&self, file: &File) -> Result<Rc<Vec<Placement>>, AbiError> {
        if file.rasters.borrow().is_none() {
            let reader = file.reader.as_ref().ok_or(AbiError::Read)?;
            if let Some(ranged) = &file.ranged {
                ranged.ranges.clear_needed();
            }
            let read = match reader.raster_placements() {
                Ok(p) => Ok((!p.is_empty()).then(|| Rc::new(p))),
                Err(_) if file.ranged.as_ref().is_some_and(|r| !r.ranges.needed().is_empty()) => {
                    return Err(AbiError::NeedRange);
                }
                Err(e) => {
                    file.stream_rule.set(rule_number(&e));
                    Err(AbiError::Read)
                }
            };
            *file.rasters.borrow_mut() = Some(read);
        }
        match file.rasters.borrow().as_ref() {
            Some(Ok(Some(p))) => Ok(Rc::clone(p)),
            Some(Ok(None)) => Err(AbiError::NoRaster),
            _ => Err(AbiError::Read),
        }
    }

    /// The rasters that are not drawn, by raster id, with the number of the rule: a tile codec this build does not
    /// know (`RASTER-04`), and the rasters a call found refused.
    fn skip_list(&self, file: &File) -> Result<BTreeMap<u32, (u32, u32)>, AbiError> {
        let mut out = file.skipped.borrow().clone();
        match self.placements(file) {
            Ok(p) => out.extend(
                p.iter().enumerate().filter(|(_, p)| p.skip().is_some()).map(|(i, _)| (i as u32, (4, 0))),
            ),
            Err(AbiError::NoRaster) => {}
            Err(e) => return Err(e),
        }
        Ok(out)
    }

    /// One number about the rasters of a file: 0 rasters, 1 skipped, 2 whether the file has an image this reader
    /// cannot show (`Effect::Unrastered`), 3 whether it has a raster stream.
    pub fn raster_stat(&mut self, file: u32, which: u32) -> Result<u32, AbiError> {
        let file = self.file(file)?;
        let placed = self.placements(&file);
        if placed == Err(AbiError::NeedRange) {
            return Err(AbiError::NeedRange);
        }
        let count = placed.as_ref().map_or(0, |p| p.len() as u32);
        let skipped = self.skip_list(&file).map_or(0, |s| s.len() as u32);
        match which {
            0 => Ok(count),
            1 => Ok(skipped),
            2 => Ok(u32::from(skipped > 0 || placed == Err(AbiError::Read))),
            3 => Ok(u32::from(count > 0)),
            4 => Ok(file.stream_rule.get().map_or(0, |r| r.0)),
            5 => Ok(file.stream_rule.get().map_or(0, |r| r.1)),
            _ => Err(AbiError::BadArgument),
        }
    }

    /// The calibration of a file (ADR 0019), read once: `NeedRange` while a range-opened file lacks its block.
    fn calibration(&self, file: &File) -> Result<CalibrationRead, AbiError> {
        if file.calibration.borrow().is_none() {
            let reader = file.reader.as_ref().ok_or(AbiError::Read)?;
            let read = read_calibration(reader, file.ranged.as_ref()).ok_or(AbiError::NeedRange)?;
            *file.calibration.borrow_mut() = Some(read);
        }
        file.calibration.borrow().clone().ok_or(AbiError::Read)
    }

    /// One integer about the calibration of a file (`docs/WASM_ABI.md`, "Calibration"): 0 the records present (bit 0
    /// scale, bit 1 georeference), 1 the provenance, 2 whether an uncertainty is stated, 3 the CRS kind, 4 the method,
    /// 5 the control points, 6 the definition format, 7 the number and 8 the family (0 `CAL`, 1 `LIMIT`) of the rule
    /// that refused it, 9 whether the file carries a calibration this reader cannot show (`Effect::Uncalibrated`),
    /// 10 and 11 the plan scale's ratio. Zero for what is not there.
    pub fn calibration_stat(&mut self, file: u32, which: u32) -> Result<u32, AbiError> {
        let file = self.file(file)?;
        let read = self.calibration(&file)?;
        let c = read.as_ref().ok().cloned().flatten();
        let scale = c.as_ref().and_then(|c| c.scale.as_ref());
        let geo = c.as_ref().and_then(|c| c.georeference.as_ref());
        let rule = read.as_ref().err().copied().flatten();
        let ratio = scale.and_then(|s| match s.provenance {
            Provenance::PlanScale { numerator, denominator, .. } => Some((numerator, denominator)),
            _ => None,
        });
        Ok(match which {
            0 => u32::from(scale.is_some()) | (u32::from(geo.is_some()) << 1),
            1 => scale.map_or(0, |s| u32::from(s.provenance.word())),
            2 => u32::from(scale.is_some_and(|s| s.uncertainty.is_some())),
            3 => geo.map_or(0, |g| match g.crs_kind {
                CrsKind::Projected => 1,
                CrsKind::Geographic => 2,
                _ => 3,
            }),
            4 => geo.map_or(0, |g| match g.method {
                FitMethod::Declared => 1,
                FitMethod::Fitted => 2,
                _ => 3,
            }),
            5 => geo.map_or(0, |g| g.control_points.len() as u32),
            6 => geo.and_then(|g| g.definition.as_ref()).map_or(0, |d| match d.format {
                DefinitionFormat::Wkt2 => 1,
                DefinitionFormat::Projjson => 2,
                _ => 3,
            }),
            7 => rule.map_or(0, |r| r.0),
            8 => rule.map_or(0, |r| r.1),
            9 => u32::from(file.uncalibrated || read.is_err()),
            10 => ratio.map_or(0, |r| r.0),
            11 => ratio.map_or(0, |r| r.1),
            _ => return Err(AbiError::BadArgument),
        })
    }

    /// One float about the calibration of a file, NaN for what is not there and for an error: 0 metres per source
    /// unit, 1 the uncertainty, 2 the residual, 3 to 8 the affine `[a b c d tx ty]`, 9 the manifest's metres per unit,
    /// 10 the plan scale's paper unit, 11 to 14 the measured `p0` and `p1`, 15 the measured distance.
    pub fn calibration_number(&mut self, file: u32, which: u32) -> f64 {
        let Ok(file) = self.file(file) else { return f64::NAN };
        if which == 9 {
            return file.metres_per_unit;
        }
        let Ok(Ok(Some(c))) = self.calibration(&file) else { return f64::NAN };
        let scale = c.scale.as_ref();
        let geo = c.georeference.as_ref();
        let paper = scale.and_then(|s| match s.provenance {
            Provenance::PlanScale { paper_metres_per_unit, .. } => Some(paper_metres_per_unit),
            _ => None,
        });
        let measured = scale.and_then(|s| match s.provenance {
            Provenance::Measured { p0, p1, distance_metres } => {
                Some([p0[0], p0[1], p1[0], p1[1], distance_metres])
            }
            _ => None,
        });
        match which {
            0 => scale.map(|s| s.metres_per_source_unit),
            1 => scale.and_then(|s| s.uncertainty),
            2 => geo.map(|g| g.residual_max),
            3..=8 => geo.map(|g| g.source_to_crs[which as usize - 3]),
            10 => paper,
            11..=15 => measured.map(|m| m[which as usize - 11]),
            _ => None,
        }
        .unwrap_or(f64::NAN)
    }

    /// Coordinate `which` (0 `sx`, 1 `sy`, 2 `wx`, 3 `wy`) of control point `i`, NaN when there is none.
    pub fn calibration_point(&mut self, file: u32, i: u32, which: u32) -> f64 {
        let Ok(file) = self.file(file) else { return f64::NAN };
        let Ok(Ok(Some(c))) = self.calibration(&file) else { return f64::NAN };
        let point = c.georeference.as_ref().and_then(|g| g.control_points.get(i as usize));
        point
            .and_then(|p| [p.source[0], p.source[1], p.world[0], p.world[1]].get(which as usize).copied())
            .unwrap_or(f64::NAN)
    }

    /// Text `which` of the calibration as a result handle whose array 0 (read with the `raster_buffer_*` calls,
    /// released with `release`) holds its UTF-8 bytes: 0 the CRS id, 1 the definition, 2 the scale's note, 3 the
    /// external id. Empty when it is not there; the module never interprets any of them.
    pub fn calibration_text(&mut self, file: u32, which: u32) -> Result<u32, AbiError> {
        let file = self.file(file)?;
        let c = self.calibration(&file)?.ok().flatten();
        let geo = c.as_ref().and_then(|c| c.georeference.as_ref());
        let text = match which {
            0 => geo.map(|g| g.crs_id.clone()),
            1 => geo.and_then(|g| g.definition.as_ref()).map(|d| d.text.clone()),
            2 => c.as_ref().and_then(|c| c.scale.as_ref()).map(|s| s.note.clone()),
            3 => c.as_ref().map(|c| c.external_id.clone()),
            _ => return Err(AbiError::BadArgument),
        };
        Ok(self.insert(Item::Text(text.unwrap_or_default().into_bytes())))
    }

    /// For the `i`th skipped raster: 0 its id, 1 the number of the rule, 2 its family (0 `RASTER`, 1 `LIMIT`).
    pub fn raster_skipped(&mut self, file: u32, i: u32, which: u32) -> Result<u32, AbiError> {
        let file = self.file(file)?;
        let list = self.skip_list(&file)?;
        let (id, rule) = list.iter().nth(i as usize).ok_or(AbiError::BadArgument)?;
        match which {
            0 => Ok(*id),
            1 => Ok(rule.0),
            2 => Ok(rule.1),
            _ => Err(AbiError::BadArgument),
        }
    }

    /// The placement of raster `raster`: a result of four arrays.
    pub fn raster_placement(&mut self, file: u32, raster: u32) -> Result<u32, AbiError> {
        let file = self.file(file)?;
        let all = self.placements(&file)?;
        let p = all.get(raster as usize).ok_or(AbiError::BadArgument)?;
        let channels = match p.pixel_format {
            PixelFormat::Gray => 1,
            PixelFormat::GrayAlpha => 2,
            PixelFormat::Rgb => 3,
            _ => 4,
        };
        let fields = vec![
            p.width,
            p.height,
            p.visible_box[0],
            p.visible_box[1],
            p.visible_box[2],
            p.visible_box[3],
            u32::from(p.tile_edge),
            u32::from(p.levels),
            u32::from(p.tile_codec.word()),
            channels,
            u32::from(p.bit_depth),
            u32::from(p.opacity),
            u32::from(p.band.word()),
            p.layer_index.unwrap_or(u32::MAX),
        ];
        Ok(self.insert(Item::Placement {
            map: p.pixel_to_source.to_vec(),
            fields,
            attribution: p.attribution.clone().into_bytes(),
            digest: p.source_digest.map(|d| d.to_vec()).unwrap_or_default(),
        }))
    }

    /// Notes that `raster` is refused by the rule a reader error names (`RASTER-NN` or `LIMIT-NN`), and returns the
    /// error the call gives for it: skipped when the rule is one, a failed read otherwise.
    fn refused(file: &File, raster: u32, error: &PvecError) -> AbiError {
        match rule_number(error) {
            Some(rule) => {
                file.skipped.borrow_mut().insert(raster, rule);
                AbiError::RasterSkipped
            }
            None => AbiError::Read,
        }
    }

    /// Whether the last call on a range-opened file left ranges it still needs.
    fn waiting(file: &File) -> bool {
        file.ranged.as_ref().is_some_and(|r| !r.ranges.needed().is_empty())
    }

    /// The tiles each raster needs for `bounds` at `scale` display pixels per source unit (`pvec-stream`'s plan and
    /// nothing else). On a range-opened file the index blocks of every raster the window touches are named at once
    /// (-7); the tiles themselves are not read. A raster the limit cannot fit even at its coarsest level is left out.
    pub fn raster_plan(
        &mut self,
        file: u32,
        bounds: Bounds2,
        scale: f64,
        max_decoded: f64,
    ) -> Result<u32, AbiError> {
        let file = self.file(file)?;
        let all = self.placements(&file)?;
        let reader = file.reader.as_ref().ok_or(AbiError::Read)?;
        let max = match max_decoded {
            0.0 => None,
            m if m.is_finite() && m > 0.0 && m <= 9_007_199_254_740_992.0 => Some(m as u64),
            _ => return Err(AbiError::BadArgument),
        };
        let q = Aabb::new(bounds.min, bounds.max).map_err(|_| AbiError::BadArgument)?;
        if !(scale.is_finite() && scale > 0.0) {
            return Err(AbiError::BadArgument);
        }
        let query = ViewportQuery::new(q, scale);
        if let Some(ranged) = &file.ranged {
            ranged.ranges.clear_needed();
        }
        let skipped = self.skip_list(&file)?;
        let mut indexes = Vec::new();
        for (id, p) in all.iter().enumerate() {
            let id = id as u32;
            if skipped.contains_key(&id) || !footprint(p).is_some_and(|f| f.intersects(&q)) {
                continue;
            }
            match reader.raster_load(id) {
                Ok(()) => indexes.push((id, p)),
                Err(e) if !Self::waiting(&file) => {
                    Self::refused(&file, id, &e);
                }
                Err(_) => {}
            }
        }
        if Self::waiting(&file) {
            return Err(AbiError::NeedRange);
        }
        let (mut u32s, mut f64s): ([Vec<u32>; 8], [Vec<f64>; 2]) = Default::default();
        u32s[2].push(0);
        u32s[7].push(0);
        for (id, p) in indexes {
            let Ok(plan) = reader.raster_plan(id, p, &query, max) else { continue };
            u32s[0].push(id);
            u32s[1].push(plan.level);
            for t in &plan.tiles {
                u32s[3].extend([t.col, t.row]);
                let (block, offset, len, inline) = match t.slot {
                    TileSlot::Stored { block, offset, len } => (block.0, offset as f64, len, 0),
                    _ => (u32::MAX, 0.0, 0, 1),
                };
                u32s[4].push(block);
                f64s[0].push(offset);
                u32s[5].push(len);
                u32s[6].push(inline);
            }
            f64s[1].extend(plan.ranges.iter().flat_map(|(o, l)| [*o as f64, f64::from(*l)]));
            u32s[2].push(u32s[4].len() as u32);
            u32s[7].push((f64s[1].len() / 2) as u32);
        }
        Ok(self.insert(Item::RasterPlan { u32s, f64s }))
    }

    /// The encoded bytes of tile `(col, row)` of `level` of raster `raster`, after the index's checksum. On a
    /// range-opened file the module names the ranges in turn: the raster's index block, then the tile's own range
    /// and never the chunk around it (-7 each time).
    pub fn raster_tile(
        &mut self,
        file: u32,
        raster: u32,
        level: u32,
        col: u32,
        row: u32,
    ) -> Result<u32, AbiError> {
        let file = self.file(file)?;
        let all = self.placements(&file)?;
        let reader = file.reader.as_ref().ok_or(AbiError::Read)?;
        if raster as usize >= all.len() {
            return Err(AbiError::BadArgument);
        }
        if self.skip_list(&file)?.contains_key(&raster) {
            return Err(AbiError::RasterSkipped);
        }
        if let Some(ranged) = &file.ranged {
            ranged.ranges.clear_needed();
        }
        let slot = match reader.raster_tile_slot(raster, level, col, row) {
            Ok(Some(slot)) => slot,
            Ok(None) => return Err(AbiError::BadArgument),
            Err(_) if Self::waiting(&file) => return Err(AbiError::NeedRange),
            Err(e) => return Err(Self::refused(&file, raster, &e)),
        };
        if slot == TileSlot::NotStored {
            return Err(AbiError::TileNotStored);
        }
        let id = RasterId::new(raster).map_err(|_| AbiError::BadArgument)?;
        let bytes = match reader.raster_tile(id, level, col, row) {
            Ok(Some(b)) => b,
            Ok(None) => return Err(AbiError::TileNotStored),
            Err(_) if Self::waiting(&file) => return Err(AbiError::NeedRange),
            Err(e) => {
                let refused = Self::refused(&file, raster, &e);
                return Err(refused);
            }
        };
        let forget = match (&file.ranged, slot) {
            (Some(r), TileSlot::Stored { offset, len, .. }) => Some((Arc::clone(&r.ranges), offset, len)),
            _ => None,
        };
        Ok(self.insert(Item::Tile { bytes, forget }))
    }

    /// Array `which` of a raster result: a placement has 0 the six coefficients (`Float64Array`), 1 the fields, 2 the
    /// attribution and 3 the digest; a plan has the ten arrays of `docs/WASM_ABI.md`; a tile has array 0, the bytes.
    fn raster_array(&self, result: u32, which: u32) -> Result<RasterArray<'_>, AbiError> {
        use RasterArray::{F64, U8, U32};
        match self.get(result)? {
            Item::Placement { map, fields, attribution, digest } => match which {
                0 => Ok(F64(map)),
                1 => Ok(U32(fields)),
                2 => Ok(U8(attribution)),
                3 => Ok(U8(digest)),
                _ => Err(AbiError::BadArgument),
            },
            Item::RasterPlan { u32s, f64s } => match which {
                0..=4 => Ok(U32(&u32s[which as usize])),
                5 => Ok(F64(&f64s[0])),
                6 | 7 => Ok(U32(&u32s[which as usize - 1])),
                8 => Ok(F64(&f64s[1])),
                9 => Ok(U32(&u32s[7])),
                _ => Err(AbiError::BadArgument),
            },
            Item::Tile { bytes, .. } if which == 0 => Ok(U8(bytes)),
            Item::Tile { .. } => Err(AbiError::BadArgument),
            Item::Text(bytes) if which == 0 => Ok(U8(bytes)),
            Item::Text(_) => Err(AbiError::BadArgument),
            _ => Err(AbiError::WrongKind),
        }
    }

    /// Where array `which` of a raster result is in linear memory, and what it holds.
    pub fn raster_view(&self, result: u32, which: u32) -> Result<View, AbiError> {
        Ok(match self.raster_array(result, which)? {
            RasterArray::U8(v) => view_u8(v),
            RasterArray::U32(v) => view_u32(v),
            RasterArray::F64(v) => view_f64(v),
        })
    }

    /// Array `which` of a raster result as `u32`s, for a native caller; `WrongKind` for another element type.
    pub fn raster_u32(&self, result: u32, which: u32) -> Result<&[u32], AbiError> {
        match self.raster_array(result, which)? {
            RasterArray::U32(v) => Ok(v),
            _ => Err(AbiError::WrongKind),
        }
    }

    /// Array `which` of a raster result as `f64`s, for a native caller.
    pub fn raster_f64(&self, result: u32, which: u32) -> Result<&[f64], AbiError> {
        match self.raster_array(result, which)? {
            RasterArray::F64(v) => Ok(v),
            _ => Err(AbiError::WrongKind),
        }
    }

    /// Array `which` of a raster result as bytes, for a native caller.
    pub fn raster_u8(&self, result: u32, which: u32) -> Result<&[u8], AbiError> {
        match self.raster_array(result, which)? {
            RasterArray::U8(v) => Ok(v),
            _ => Err(AbiError::WrongKind),
        }
    }

    /// How many entities the batch holds.
    pub fn batch_len(&self, batch: u32) -> Result<u32, AbiError> {
        match self.get(batch)? {
            Item::Batch { picked, .. } => Ok(picked.len() as u32),
            _ => Err(AbiError::WrongKind),
        }
    }

    /// Whether the budget cut the batch short.
    pub fn batch_truncated(&self, batch: u32) -> Result<bool, AbiError> {
        match self.get(batch)? {
            Item::Batch { truncated, .. } => Ok(*truncated),
            _ => Err(AbiError::WrongKind),
        }
    }

    /// Tessellates the batch into four packed arrays and returns the handle of the result. An entity
    /// whose budget cannot be met gets an empty range of the offset table and is counted by
    /// [`Runtime::failed`]; the batch as a whole still succeeds.
    pub fn tessellate_batch(
        &mut self,
        batch: u32,
        ctx: &TessellationContext,
        precision: Precision,
    ) -> Result<u32, AbiError> {
        let picked = match self.get(batch)? {
            Item::Batch { picked, .. } => picked,
            _ => return Err(AbiError::WrongKind),
        };
        // 2^24 vertices: 256 MiB as f64, and the f32 form is made beside it. A batch that needs more is refused
        // instead of growing a vector past what wasm32 can address (issue #236).
        const MAX_VERTICES: usize = 1 << 24;
        let mut flat: Vec<f64> = Vec::new();
        // one scratch and one polyline buffer for the whole batch: a curve costs no allocation once they have grown
        let (mut scratch, mut poly) = (pvec::TessScratch::default(), Vec::new());
        let mut offsets = Vec::with_capacity(picked.len() + 1);
        let (mut ids, mut styles) = (Vec::with_capacity(picked.len()), Vec::with_capacity(picked.len()));
        let mut failed = 0;
        offsets.push(0u32);
        for e in picked {
            let room = MAX_VERTICES - flat.len() / 2;
            if room < 2 {
                return Err(AbiError::OutputTooLarge);
            }
            let clamped = TessellationContext { max_segments: ctx.max_segments.min(room - 1), ..*ctx };
            poly.clear();
            match e.curve.tessellate_into(&clamped, &mut scratch, &mut poly) {
                Ok(_) => flat.extend(poly.iter().flatten()),
                Err(PvecError::BadContext { .. }) => return Err(AbiError::BadArgument),
                // stopped by the bound and not by the caller's own limit
                Err(PvecError::ErrorBudgetUnmet { .. }) if clamped.max_segments < ctx.max_segments => {
                    return Err(AbiError::OutputTooLarge);
                }
                Err(_) => failed += 1,
            }
            offsets.push((flat.len() / 2) as u32);
            ids.push(e.id.index());
            styles.push(e.style);
        }
        let (vertices, origin) = match precision {
            Precision::F64 => (Vertices::F64(flat), [0.0, 0.0]),
            Precision::F32 => {
                let mut origin = [f64::INFINITY; 2];
                for p in flat.chunks_exact(2) {
                    origin = [origin[0].min(p[0]), origin[1].min(p[1])];
                }
                if flat.is_empty() {
                    origin = [0.0, 0.0];
                }
                let small = flat.iter().enumerate().map(|(i, v)| (v - origin[i % 2]) as f32).collect();
                (Vertices::F32(small), origin)
            }
        };
        Ok(self.insert(Item::Tessellation(Packed { vertices, offsets, ids, styles, origin, failed })))
    }

    /// One view.
    pub fn view(&self, tessellation: u32, kind: BufferKind) -> Result<View, AbiError> {
        let p = self.packed(tessellation)?;
        let at = |s: usize| s as u32;
        Ok(match kind {
            BufferKind::Vertices => match &p.vertices {
                Vertices::F64(v) => {
                    View { ptr: at(v.as_ptr() as usize), len: v.len() as u32, elem: ElemType::F64 }
                }
                Vertices::F32(v) => {
                    View { ptr: at(v.as_ptr() as usize), len: v.len() as u32, elem: ElemType::F32 }
                }
            },
            BufferKind::Offsets => View {
                ptr: at(p.offsets.as_ptr() as usize),
                len: p.offsets.len() as u32,
                elem: ElemType::U32,
            },
            BufferKind::EntityIds => {
                View { ptr: at(p.ids.as_ptr() as usize), len: p.ids.len() as u32, elem: ElemType::U32 }
            }
            BufferKind::StyleRefs => {
                View { ptr: at(p.styles.as_ptr() as usize), len: p.styles.len() as u32, elem: ElemType::U32 }
            }
        })
    }

    /// The four views of a packed tessellation, in [`BufferKind`] order. These four typed arrays are all
    /// the JS objects a result costs, whatever the number of entities.
    pub fn views(&self, tessellation: u32) -> Result<[View; 4], AbiError> {
        Ok([
            self.view(tessellation, BufferKind::Vertices)?,
            self.view(tessellation, BufferKind::Offsets)?,
            self.view(tessellation, BufferKind::EntityIds)?,
            self.view(tessellation, BufferKind::StyleRefs)?,
        ])
    }

    /// The vertex array as `f64`, when the result was made with [`Precision::F64`].
    pub fn vertices_f64(&self, tessellation: u32) -> Result<&[f64], AbiError> {
        match &self.packed(tessellation)?.vertices {
            Vertices::F64(v) => Ok(v),
            Vertices::F32(_) => Err(AbiError::WrongKind),
        }
    }

    /// The vertex array as `f32`, when the result was made with [`Precision::F32`].
    pub fn vertices_f32(&self, tessellation: u32) -> Result<&[f32], AbiError> {
        match &self.packed(tessellation)?.vertices {
            Vertices::F32(v) => Ok(v),
            Vertices::F64(_) => Err(AbiError::WrongKind),
        }
    }

    /// The offset table, `entities + 1` long.
    pub fn offsets(&self, tessellation: u32) -> Result<&[u32], AbiError> {
        Ok(&self.packed(tessellation)?.offsets)
    }

    /// The `EntityId` of each entity.
    pub fn entity_ids(&self, tessellation: u32) -> Result<&[u32], AbiError> {
        Ok(&self.packed(tessellation)?.ids)
    }

    /// The style reference of each entity.
    pub fn style_refs(&self, tessellation: u32) -> Result<&[u32], AbiError> {
        Ok(&self.packed(tessellation)?.styles)
    }

    /// The origin the `f32` vertices are relative to; `[0, 0]` for `f64` vertices.
    pub fn origin(&self, tessellation: u32) -> Result<[f64; 2], AbiError> {
        Ok(self.packed(tessellation)?.origin)
    }

    /// How many entities of the batch got no vertices because their budget could not be met.
    pub fn failed(&self, tessellation: u32) -> Result<u32, AbiError> {
        Ok(self.packed(tessellation)?.failed)
    }

    /// The conformance tag of the result: always [`DISPLAY_FIDELITY`]. A result cannot be made without it.
    pub fn conformance(&self, tessellation: u32) -> Result<u32, AbiError> {
        self.packed(tessellation).map(|_| DISPLAY_FIDELITY)
    }

    /// The memory epoch: it changes whenever linear memory has grown. On `wasm32` it is the size of
    /// memory 0 in pages, which only ever grows; elsewhere it counts [`Runtime::force_grow`] calls.
    pub fn memory_epoch(&self) -> u32 {
        #[cfg(target_arch = "wasm32")]
        {
            core::arch::wasm32::memory_size::<0>() as u32
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.grown
        }
    }

    /// Grows linear memory by one page, as `memory.grow` would. On `wasm32` it does; elsewhere it
    /// advances the epoch the same way.
    pub fn force_grow(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            core::arch::wasm32::memory_grow::<0>(1);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.grown += 1;
        }
    }

    /// Whether a view read at `epoch` from `handle` can still be used: the handle is live and linear
    /// memory has not grown since. `Err(StaleView)` means make the typed arrays again.
    pub fn view_current(&self, handle: u32, epoch: u32) -> Result<(), AbiError> {
        self.get(handle)?;
        if epoch == self.memory_epoch() { Ok(()) } else { Err(AbiError::StaleView) }
    }

    /// Releases a handle of any kind. A second release, and any use afterwards, is an error.
    pub fn release(&mut self, handle: u32) -> Result<(), AbiError> {
        self.get(handle)?;
        let slot = &mut self.slots[(handle & ((1 << INDEX_BITS) - 1)) as usize];
        if let Some(Item::Tile { forget: Some((ranges, offset, len)), .. }) = &slot.item {
            ranges.forget(*offset, *len);
        }
        slot.item = None;
        // 15 bits, so a handle always fits the non-negative `i32` the exports return (#203).
        slot.generation = (slot.generation + 1) & 0x7fff;
        Ok(())
    }
}

fn view_u8(v: &[u8]) -> View {
    View { ptr: v.as_ptr() as usize as u32, len: v.len() as u32, elem: ElemType::U8 }
}

fn view_u32(v: &[u32]) -> View {
    View { ptr: v.as_ptr() as usize as u32, len: v.len() as u32, elem: ElemType::U32 }
}

fn view_f64(v: &[f64]) -> View {
    View { ptr: v.as_ptr() as usize as u32, len: v.len() as u32, elem: ElemType::F64 }
}
