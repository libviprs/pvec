//! The container reader.

use crate::blocks::AlignedBytes;
use crate::blocks::advanced::{AdvancedCurveRecord, AdvancedView, BlockSlices, CurveView};
use crate::blocks::arena::ArenaError;
use crate::blocks::hot::{HotBlockView, HotError};
use crate::blocks::raster::{IndexError, RasterIndex, Tile};
use crate::blocks::sniff::{TileRefusal, max_tile_bytes, sniff_tile};
use crate::compress::CodecError;
use crate::directory::BlockEntry;
use crate::directory::DirectoryError;
use crate::engine::{Core, DigestCheck, Need, OpenOptions, Opening, Validation};
use crate::identity::{
    IDENTITY_HEADER_KIND, IDENTITY_IDS_KIND, IDENTITY_INDEX_KIND, IDENTITY_LOOKUP_KIND, IDENTITY_MAP_KIND,
    IDS_PER_PAGE, IdentityError, IdentityHeader, IdentityTable, Resolution, assemble_map, decode_header,
    decode_ids_page, decode_index, decode_lookup_page, entity_count, pick_stable_ids, plan_stable_ids,
};
use crate::integrity::{DigestStatus, IntegrityError};
use crate::limits::{Accountant, ByteClass, LimitExceeded, LimitKind, Limits, LimitsError, Reservation};
use crate::negotiate::{PartialOpen, ReaderCapabilities, Refusal};
use crate::source::{AsyncBlockSource, BlockSource, Bytes, SourceError};
use crate::spill_writer::ByteSink;
use crate::{ContainerError, Header, Manifest};
use pvec_capabilities::{Reader, Registry};
use pvec_components::{
    CALIBRATION_KIND, Calibration, CalibrationError, Placement, RasterError, RasterRead, RasterSkip,
    SOURCE_REVISION_KIND, SourceRevision, SourceRevisionError, StreamError, decode_calibration,
    decode_source_revision, read_rasters, read_streams,
};
use pvec_entity::{EntityId, StableId};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// A block, by its position in the directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub u32);

/// One range to fetch, and the blocks it covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeRequest {
    /// First byte.
    pub offset: u64,
    /// Bytes.
    pub len: u32,
    /// The blocks inside it, in file order.
    pub blocks: Vec<BlockId>,
}

/// How a reader is configured.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReaderConfig {
    /// The ceilings a file is held to.
    pub limits: Limits,
    /// The bytes of decoded blocks the cache may hold. Zero turns the cache off.
    pub cache_bytes: u64,
    /// Blocks whose gap is at most this many bytes are fetched in one request, reading the gap too.
    pub gap_threshold: u32,
    /// The most bytes one coalesced request may span.
    pub max_request_bytes: u32,
    /// What this reader supports, which the file's manifest is negotiated against.
    pub capabilities: ReaderCapabilities,
    /// Refuse a file that carries no block checksum table or no artifact digest.
    pub require_integrity: bool,
    /// The bytes of evicted blocks' storage the reader keeps to decode the next blocks into, and the largest scratch buffer it keeps between decompressions.
    pub recycle_bytes: u64,
}

impl Default for ReaderConfig {
    fn default() -> ReaderConfig {
        ReaderConfig {
            limits: Limits::DEFAULT,
            cache_bytes: 64 << 20,
            gap_threshold: 64 << 10,
            max_request_bytes: 16 << 20,
            capabilities: ReaderCapabilities::v1(),
            require_integrity: false,
            recycle_bytes: 0,
        }
    }
}

/// Why a read was refused. Every variant names a rule ([`ReadError::rule`]).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ReadError {
    /// The source failed or answered short.
    Source(SourceError),
    /// A limit was exceeded.
    Limit(LimitExceeded),
    /// The configured limits are not usable.
    BadLimits(LimitsError),
    /// The header or the manifest was refused.
    Container(ContainerError),
    /// The block directory was refused.
    Directory(DirectoryError),
    /// A hot block was refused.
    Hot(HotError),
    /// An advanced block was refused.
    Arena(ArenaError),
    /// The component stream set was refused.
    Stream(StreamError),
    /// The layout of the file is not the canonical one (`LAYOUT-nn`), or the blocks and the directory disagree (`CONSIST-nn`).
    Layout {
        /// The rule.
        rule: &'static str,
        /// What was wrong.
        detail: String,
    },
    /// A block would not decompress, or decompressed to the wrong length.
    Codec(CodecError),
    /// A checksum or the artifact digest did not match.
    Integrity(IntegrityError),
    /// A required capability is not supported.
    Negotiation(Refusal),
    /// A raster was refused (`RASTER-nn`, or `LIMIT-14`).
    Raster(IndexError),
    /// A tile the sniffer refuses (`RASTER-03`, `RASTER-04`): the raster's other tiles and the file read.
    Tile(TileRefusal),
    /// The raster placement stream is damaged or refused (`RASTER-nn`, `COMP-nn`).
    Placement(RasterError),
    /// The calibration is refused (`CAL-nn`, `docs/CALIBRATION.md`). The calibration is, the file is not.
    Calibration(CalibrationError),
    /// The source revision record is refused (`SRC-nn`, `LIMIT-19`). The record is, the file is not.
    SourceRevision(SourceRevisionError),
    /// The identity section is refused (`IDENT-nn`, LIMIT-20, `docs/IDENTITY.md`). The section is, the file is not.
    Identity(IdentityError),
    /// The block was skipped when the file was opened, so its payload is not read.
    Skipped {
        /// The block.
        id: u32,
    },
    /// A block id that is not in the directory.
    NoSuchBlock {
        /// The id asked for.
        id: u32,
        /// How many blocks there are.
        blocks: usize,
    },
}

impl ReadError {
    /// The rule a refusal is pinned by: the variant name for a header or manifest refusal, `DIR-nn`, `HOT-nn`, `ARN-nn`, `STREAM-nn`, `LIMIT-nn`, `LAYOUT-nn` or `CONSIST-nn`.
    pub fn rule(&self) -> String {
        match self {
            ReadError::Source(_) => "SOURCE".to_string(),
            ReadError::Limit(l) => l.limit.rule().to_string(),
            ReadError::BadLimits(_) => "LIMITS".to_string(),
            ReadError::Container(e) => e.rule().to_string(),
            ReadError::Directory(e) => e.rule().to_string(),
            ReadError::Hot(e) => e.rule().to_string(),
            ReadError::Arena(e) => e.rule().to_string(),
            ReadError::Stream(e) => e.rule().to_string(),
            ReadError::Layout { rule, .. } => (*rule).to_string(),
            ReadError::NoSuchBlock { .. } => "BLOCK-ID".to_string(),
            ReadError::Codec(e) => e.rule().to_string(),
            ReadError::Integrity(e) => e.rule().to_string(),
            ReadError::Negotiation(r) => r.rule().to_string(),
            ReadError::Raster(e) => e.rule().to_string(),
            ReadError::Tile(e) => e.rule().to_string(),
            ReadError::Placement(e) => e.rule().to_string(),
            ReadError::Calibration(e) => e.rule().to_string(),
            ReadError::SourceRevision(e) => e.rule().to_string(),
            ReadError::Identity(e) => e.rule().to_string(),
            ReadError::Skipped { .. } => "SKIPPED".to_string(),
        }
    }

    /// The limit, when the refusal is one.
    pub fn limit(&self) -> Option<&LimitExceeded> {
        match self {
            ReadError::Limit(l) => Some(l),
            _ => None,
        }
    }
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Source(e) => write!(f, "source: {e}"),
            ReadError::Limit(e) => write!(f, "{e}"),
            ReadError::BadLimits(e) => write!(f, "limits: {e}"),
            ReadError::Container(e) => write!(f, "{e}"),
            ReadError::Directory(e) => write!(f, "{e}"),
            ReadError::Hot(e) => write!(f, "{e}"),
            ReadError::Arena(e) => write!(f, "{e}"),
            ReadError::Stream(e) => write!(f, "{e}"),
            ReadError::Layout { rule, detail } => write!(f, "{rule}: {detail}"),
            ReadError::NoSuchBlock { id, blocks } => write!(f, "no block {id} in a directory of {blocks}"),
            ReadError::Codec(e) => write!(f, "{e}"),
            ReadError::Integrity(e) => write!(f, "{e}"),
            ReadError::Negotiation(e) => write!(f, "{e}"),
            ReadError::Raster(e) => write!(f, "{e}"),
            ReadError::Tile(e) => write!(f, "{e}"),
            ReadError::Placement(e) => write!(f, "{e}"),
            ReadError::Calibration(e) => write!(f, "{e}"),
            ReadError::SourceRevision(e) => write!(f, "{e}"),
            ReadError::Identity(e) => write!(f, "{e}"),
            ReadError::Skipped { id } => write!(f, "block {id} was skipped when the file was opened"),
        }
    }
}

impl std::error::Error for ReadError {}

impl From<SourceError> for ReadError {
    fn from(e: SourceError) -> ReadError {
        ReadError::Source(e)
    }
}

impl From<IdentityError> for ReadError {
    fn from(e: IdentityError) -> ReadError {
        ReadError::Identity(e)
    }
}

impl From<LimitExceeded> for ReadError {
    fn from(e: LimitExceeded) -> ReadError {
        ReadError::Limit(e)
    }
}

/// A block as it is decoded: aligned bytes whose size is held against the allocation budget until the block is dropped.
#[derive(Debug)]
pub struct DecodedBlock {
    id: BlockId,
    entry: BlockEntry,
    bytes: AlignedBytes,
    _reservation: Reservation,
}

impl DecodedBlock {
    pub(crate) fn new(
        id: BlockId,
        entry: BlockEntry,
        bytes: AlignedBytes,
        reservation: Reservation,
    ) -> DecodedBlock {
        DecodedBlock { id, entry, bytes, _reservation: reservation }
    }

    pub(crate) fn into_parts(self) -> (AlignedBytes, Reservation) {
        (self.bytes, self._reservation)
    }

    /// Where the block is in the directory.
    pub fn id(&self) -> BlockId {
        self.id
    }

    /// Its directory entry.
    pub fn entry(&self) -> &BlockEntry {
        &self.entry
    }

    /// The decoded bytes, starting on an 8-byte boundary.
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes.as_bytes()
    }

    /// Parses the block as a hot geometry block, in place.
    pub fn hot(&self) -> Result<HotBlockView<'_>, ReadError> {
        HotBlockView::parse(self.bytes.as_bytes()).map_err(ReadError::Hot)
    }
}

/// The record block and the five arenas of the advanced curves, decoded.
#[derive(Debug)]
pub struct AdvancedSet {
    blocks: [Arc<DecodedBlock>; 6],
    limits: Limits,
}

impl AdvancedSet {
    /// Parses the six blocks and checks the nesting of the composites against the reader's ceiling before any segment is resolved.
    pub fn view(&self) -> Result<CheckedView<'_>, ReadError> {
        let b = &self.blocks;
        let view = AdvancedView::parse(BlockSlices {
            records: b[0].as_bytes(),
            knots: b[1].as_bytes(),
            weights: b[2].as_bytes(),
            control_points: b[3].as_bytes(),
            segments: b[4].as_bytes(),
            trims: b[5].as_bytes(),
        })
        .map_err(ReadError::Arena)?;
        crate::engine::check_nesting(&view, self.limits.max_nesting_depth as usize)?;
        Ok(CheckedView { view, limits: self.limits })
    }
}

/// The advanced curves of a file, read under the reader's limits: a curve whose offset-table entries declare more control points or knots than the ceiling is refused as a limit before anything is read out of the arenas.
#[derive(Clone, Copy, Debug)]
pub struct CheckedView<'a> {
    view: AdvancedView<'a>,
    limits: Limits,
}

impl<'a> CheckedView<'a> {
    /// Number of records.
    pub fn len(&self) -> usize {
        self.view.len()
    }

    /// Whether there are no records (a parsed block never has none).
    pub fn is_empty(&self) -> bool {
        self.view.is_empty()
    }

    /// Record `index`, in ascending entity id order.
    pub fn record(&self, index: usize) -> Option<AdvancedCurveRecord> {
        self.view.record(index)
    }

    /// The curve at record `index`, borrowed from the arenas.
    pub fn curve(&self, index: usize) -> Result<CurveView<'a>, ReadError> {
        crate::engine::checked_curve(&self.view, &self.limits, index)
    }

    /// The unchecked view, for a caller that applies its own limits.
    pub fn as_view(&self) -> &AdvancedView<'a> {
        &self.view
    }
}

/// Counters a reader keeps about itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReadStats {
    /// Range requests issued to the source.
    pub requests: u64,
    /// Bytes asked of the source.
    pub bytes: u64,
    /// Blocks served from the cache.
    pub cache_hits: u64,
    /// Blocks that had to be fetched.
    pub cache_misses: u64,
    /// Cache entries dropped to make room.
    pub evictions: u64,
    /// Bytes of decoded blocks as they were stored, once they reached the decoder.
    pub stored_bytes: u64,
    /// Bytes of those blocks after the codec (equal to `stored_bytes` for a block stored as it is).
    pub decoded_bytes: u64,
    /// Bytes copied out of the source: every range fetched after open, since every source copies (ADR 0016).
    pub copied_source: u64,
    /// Bytes copied after the codec ran, into the block's aligned storage.
    pub copied_decode: u64,
    /// Buffers the reader allocated for blocks: one per fetch, one per decompression whose scratch had to grow, one per aligned block that did not land on recycled storage.
    pub buffers: u64,
    /// Blocks decoded into storage recycled from an evicted block.
    pub recycled: u64,
}

/// What a full validation found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Validated {
    /// Blocks in the directory.
    pub blocks: usize,
    /// Entities: hot entities and advanced records.
    pub entities: u64,
    /// The capability ids of the component streams, ascending.
    pub stream_capabilities: Vec<u32>,
    /// The blocks that were skipped and never read (P4.7).
    pub skipped: Vec<BlockId>,
}

#[derive(Default)]
struct Counters {
    requests: AtomicU64,
    bytes: AtomicU64,
    hits: AtomicU64,
    misses: AtomicU64,
    evictions: AtomicU64,
    stored_bytes: AtomicU64,
    decoded_bytes: AtomicU64,
    copied_source: AtomicU64,
    copied_decode: AtomicU64,
    buffers: AtomicU64,
    recycled: AtomicU64,
}

struct CacheEntry {
    block: Arc<DecodedBlock>,
    tick: u64,
}

struct Cache {
    map: HashMap<BlockId, CacheEntry>,
    order: BTreeMap<u64, BlockId>,
    bytes: u64,
    budget: u64,
    tick: u64,
    pool: Vec<(AlignedBytes, Reservation)>,
    pool_bytes: u64,
    recycle_budget: u64,
}

impl Cache {
    fn new(budget: u64, recycle_budget: u64) -> Cache {
        Cache {
            map: HashMap::new(),
            order: BTreeMap::new(),
            bytes: 0,
            budget,
            tick: 0,
            pool: Vec::new(),
            pool_bytes: 0,
            recycle_budget,
        }
    }

    fn pool_push(&mut self, bytes: AlignedBytes, room: Reservation) -> bool {
        let len = bytes.len() as u64;
        if self.pool_bytes + len > self.recycle_budget {
            return false;
        }
        self.pool_bytes += len;
        self.pool.push((bytes, room));
        true
    }

    fn take_recycled(&mut self, len: usize) -> Option<(AlignedBytes, Reservation)> {
        let at = (0..self.pool.len())
            .filter(|i| self.pool[*i].0.fits(len))
            .min_by_key(|i| self.pool[*i].0.len())?;
        let taken = self.pool.swap_remove(at);
        self.pool_bytes -= taken.0.len() as u64;
        Some(taken)
    }

    fn release_pool(&mut self) -> bool {
        self.pool_bytes = 0;
        !std::mem::take(&mut self.pool).is_empty()
    }

    fn get(&mut self, id: BlockId) -> Option<Arc<DecodedBlock>> {
        self.tick += 1;
        let tick = self.tick;
        let e = self.map.get_mut(&id)?;
        self.order.remove(&e.tick);
        e.tick = tick;
        self.order.insert(tick, id);
        Some(Arc::clone(&e.block))
    }

    fn cost(block: &DecodedBlock) -> u64 {
        block.as_bytes().len() as u64
    }

    fn remove(&mut self, id: BlockId) -> u64 {
        let Some(e) = self.map.remove(&id) else { return 0 };
        self.order.remove(&e.tick);
        let cost = Cache::cost(&e.block);
        self.bytes -= cost;
        match Arc::try_unwrap(e.block) {
            Ok(block) => {
                let (bytes, room) = block.into_parts();
                if self.pool_push(bytes, room) { 0 } else { cost }
            }
            Err(_) => 0,
        }
    }

    fn shrink(&mut self, budget: u64) -> (u64, u64) {
        self.budget = budget;
        let (mut freed, mut evicted) = (0, 0);
        while self.bytes > self.budget {
            let Some(victim) = self.order.values().next().copied() else { break };
            freed += self.remove(victim);
            evicted += 1;
        }
        (freed, evicted)
    }

    fn evict_oldest(&mut self) -> bool {
        let Some(victim) = self.order.values().next().copied() else { return false };
        self.remove(victim);
        true
    }

    fn evict_unreferenced(&mut self) -> bool {
        let victim = self
            .order
            .values()
            .find(|id| self.map.get(*id).is_some_and(|e| Arc::strong_count(&e.block) == 1))
            .copied();
        match victim {
            Some(id) => {
                self.remove(id);
                true
            }
            None => false,
        }
    }

    fn insert(&mut self, block: Arc<DecodedBlock>) -> u64 {
        let cost = Cache::cost(&block);
        if cost > self.budget {
            return 0;
        }
        let mut evicted = 0;
        self.remove(block.id());
        while self.bytes + cost > self.budget && self.evict_oldest() {
            evicted += 1;
        }
        self.tick += 1;
        self.bytes += cost;
        self.order.insert(self.tick, block.id());
        self.map.insert(block.id(), CacheEntry { block, tick: self.tick });
        evicted
    }
}

struct Shared {
    core: Core,
    config: ReaderConfig,
    acct: Accountant,
    cache: Mutex<Cache>,
    counters: Counters,
    scratch: Mutex<Vec<u8>>,
    rasters: Mutex<HashMap<u32, (Arc<RasterIndex>, Reservation)>>,
    placements: Mutex<Option<Result<Arc<Vec<Placement>>, ReadError>>>,
}

struct LookupDir {
    index: BlockId,
    pages: Vec<(usize, u32)>,
    entities: u64,
}

fn lookup_wanted(firsts: &[u64], ids: &[StableId]) -> BTreeMap<usize, Vec<usize>> {
    let mut wanted: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (n, id) in ids.iter().enumerate() {
        if let Some(p) = firsts.partition_point(|f| *f <= id.get()).checked_sub(1) {
            wanted.entry(p).or_default().push(n);
        }
    }
    wanted
}

fn lookup_pick(
    raw: &[u8],
    count: u32,
    first: u64,
    entities: u64,
    ids: &[StableId],
    slots: &[usize],
    out: &mut [Option<EntityId>],
) -> Result<(), ReadError> {
    let bad = ReadError::Identity;
    let rows = decode_lookup_page(raw, count, first, entities).map_err(bad)?;
    for n in slots {
        if let Ok(r) = rows.binary_search_by_key(&ids[*n].get(), |r| r.0) {
            out[*n] = Some(EntityId::new(rows[r].1).map_err(|_| bad(IdentityError::Pages))?);
        }
    }
    Ok(())
}

enum TilePlan {
    NotStored,
    Inline(Tile, Bytes),
    Range { tile: Tile, offset: u64, len: u32 },
}

impl Shared {
    fn new(core: Core, config: ReaderConfig, counters: Counters, acct: Accountant) -> Shared {
        Shared {
            cache: Mutex::new(Cache::new(config.cache_bytes, config.recycle_bytes)),
            scratch: Mutex::new(Vec::new()),
            core,
            config,
            counters,
            acct,
            rasters: Mutex::new(HashMap::new()),
            placements: Mutex::new(None),
        }
    }

    fn identity_header_block(&self) -> Result<Option<BlockId>, ReadError> {
        let entries = &self.core.entries;
        let mut headers = entries.iter().enumerate().filter(|(_, e)| e.kind == IDENTITY_HEADER_KIND);
        let Some((i, e)) = headers.next() else {
            return Ok(None);
        };
        if headers.next().is_some() || e.cell != 0 || e.subtype != 0 || e.flags != 0 {
            return Err(ReadError::Identity(IdentityError::Directory));
        }
        let id = BlockId(i as u32);
        if self.core.partial.as_ref().is_some_and(|p| p.blocks.iter().any(|b| b.block == id)) {
            return Ok(None);
        }
        self.config
            .limits
            .check(LimitKind::IdentityHeaderBytes, u64::from(e.stored_length.max(e.uncompressed_length)))?;
        Ok(Some(id))
    }

    fn lookup_dir(&self) -> Result<Option<LookupDir>, ReadError> {
        let entries = &self.core.entries;
        let bad = ReadError::Identity;
        let mut indexes = entries.iter().enumerate().filter(|(_, e)| e.kind == IDENTITY_INDEX_KIND);
        let pages: Vec<(usize, &BlockEntry)> =
            entries.iter().enumerate().filter(|(_, e)| e.kind == IDENTITY_LOOKUP_KIND).collect();
        let Some((ii, ie)) = indexes.next() else {
            return if pages.is_empty() { Ok(None) } else { Err(bad(IdentityError::Directory)) };
        };
        if indexes.next().is_some()
            || ie.cell != 0
            || ie.subtype != 0
            || ie.flags != 0
            || pages.iter().any(|(_, e)| e.subtype != 0 || e.flags != 0)
        {
            return Err(bad(IdentityError::Directory));
        }
        let index = BlockId(ii as u32);
        if self.core.partial.as_ref().is_some_and(|p| p.blocks.iter().any(|b| b.block == index)) {
            return Ok(None);
        }
        let entities = entity_count(entries);
        let mut total = 0u64;
        for (i, (_, e)) in pages.iter().enumerate() {
            let last = i + 1 == pages.len();
            if e.cell as usize != i
                || e.count == 0
                || e.count > IDS_PER_PAGE
                || (e.count != IDS_PER_PAGE && !last)
            {
                return Err(bad(IdentityError::Pages));
            }
            total += u64::from(e.count);
        }
        if total != entities {
            return Err(bad(IdentityError::Pages));
        }
        Ok(Some(LookupDir { index, pages: pages.iter().map(|(i, e)| (*i, e.count)).collect(), entities }))
    }

    fn placements_cached(&self) -> Option<Result<Arc<Vec<Placement>>, ReadError>> {
        self.placements.lock().ok()?.clone()
    }

    fn components_block(&self) -> Option<BlockId> {
        self.core
            .entries
            .iter()
            .position(|e| e.block_kind() == Some(crate::directory::BlockKind::Components))
            .map(|i| BlockId(i as u32))
    }

    fn placements_parsed(&self, block: Option<&DecodedBlock>) -> Result<Arc<Vec<Placement>>, ReadError> {
        let parsed = match block {
            None => Ok(Vec::new()),
            Some(b) => {
                let registry = Registry::v1();
                let reader = Reader {
                    version: pvec_capabilities::FORMAT_VERSION,
                    implemented: registry.entries().iter().map(|c| c.id).collect(),
                };
                read_streams(b.as_bytes(), &registry, &reader).map_err(ReadError::Stream).and_then(|opened| {
                    match read_rasters(&opened) {
                        RasterRead::Absent => Ok(Vec::new()),
                        RasterRead::Present(p) => Ok(p),
                        RasterRead::Damaged(e) => Err(ReadError::Placement(e)),
                    }
                })
            }
        }
        .map(Arc::new);
        if let Ok(mut slot) = self.placements.lock() {
            *slot = Some(parsed.clone());
        }
        parsed
    }

    fn raster_cached(&self, raster: u32) -> Option<Arc<RasterIndex>> {
        self.rasters.lock().ok()?.get(&raster).map(|(i, _)| Arc::clone(i))
    }

    fn raster_index_id(&self, raster: u32) -> Result<BlockId, ReadError> {
        let id =
            self.core.raster_index_block(raster).ok_or(ReadError::Raster(IndexError::NoIndex { raster }))?;
        let entry = self.core.check_readable(id)?;
        if entry.codec != crate::directory::CODEC_NONE {
            return Err(ReadError::Raster(IndexError::Block { raster, subtype: 0 }));
        }
        Ok(id)
    }

    fn raster_parsed(
        &self,
        raster: u32,
        block: &DecodedBlock,
        placement: &Placement,
    ) -> Result<Arc<RasterIndex>, ReadError> {
        if let Some(index) = self.raster_cached(raster) {
            return Ok(index);
        }
        let ceiling = u64::from(self.config.limits.max_raster_tiles);
        let limit =
            |declared| LimitExceeded { limit: crate::limits::LimitKind::RasterTiles, declared, ceiling };
        let held = |m: &HashMap<u32, (Arc<RasterIndex>, Reservation)>| -> u64 {
            m.values().map(|(i, _)| i.tiles().len() as u64).sum()
        };
        let before = self.rasters.lock().map(|m| held(&m)).unwrap_or_default();
        let index =
            RasterIndex::parse(block.as_bytes(), ceiling.saturating_sub(before)).map_err(|e| match e {
                IndexError::TooManyTiles { declared, .. } => ReadError::Limit(limit(before + declared)),
                other => ReadError::Raster(other),
            })?;
        if index.levels().len() != usize::from(placement.levels) {
            return Err(ReadError::Raster(IndexError::Grid { level: index.levels().len() as u32 }));
        }
        index
            .check_grid(placement.width, placement.height, u32::from(placement.tile_edge))
            .map_err(ReadError::Raster)?;
        self.core.check_raster_blocks(raster, &index).map_err(ReadError::Raster)?;
        let room = (core::mem::size_of_val(index.tiles()) + block.as_bytes().len()) as u64;
        let reservation = self.reserve(room)?;
        let index = Arc::new(index);
        let Ok(mut map) = self.rasters.lock() else { return Ok(index) };
        if let Some((existing, _)) = map.get(&raster) {
            return Ok(Arc::clone(existing));
        }
        let total = held(&map) + index.tiles().len() as u64;
        if total > ceiling {
            return Err(ReadError::Limit(limit(total)));
        }
        map.insert(raster, (Arc::clone(&index), reservation));
        Ok(index)
    }

    fn tile_admitted(&self, placement: &Placement, tile: &Tile) -> Result<(), ReadError> {
        if let Some(RasterSkip::UnknownCodec(id)) = placement.skip() {
            return Err(ReadError::Tile(TileRefusal::UnknownCodec { id }));
        }
        let ceiling = max_tile_bytes(u32::from(placement.tile_edge), self.config.limits.max_tile_bytes);
        if u64::from(tile.length) > ceiling {
            return Err(ReadError::Limit(LimitExceeded {
                limit: crate::limits::LimitKind::TileBytes,
                declared: u64::from(tile.length),
                ceiling,
            }));
        }
        Ok(())
    }

    fn tile_plan(
        &self,
        raster: u32,
        index: &RasterIndex,
        placement: &Placement,
        (level, col, row): (u32, u32, u32),
    ) -> Result<TilePlan, ReadError> {
        let Some(tile) = index.tile(level, col, row).copied() else {
            return Err(ReadError::Raster(IndexError::Tile { level, col, row }));
        };
        if !tile.is_stored() {
            return Ok(TilePlan::NotStored);
        }
        self.tile_admitted(placement, &tile)?;
        if tile.is_inline() {
            let bytes =
                index.inline_bytes(&tile).ok_or(ReadError::Raster(IndexError::Tile { level, col, row }))?;
            let _room = self.admit_gap(tile.length)?;
            return Ok(TilePlan::Inline(tile, Bytes::new(bytes.to_vec())));
        }
        let chunk = self
            .core
            .raster_chunk_block(raster, level, tile.chunk)
            .ok_or(ReadError::Raster(IndexError::Chunk { level, chunk: tile.chunk }))?;
        let entry = self.core.check_readable(chunk)?;
        let end = u64::from(tile.offset) + u64::from(tile.length);
        if end > u64::from(entry.stored_length) {
            return Err(ReadError::Raster(IndexError::Chunk { level, chunk: tile.chunk }));
        }
        Ok(TilePlan::Range { tile, offset: entry.offset + u64::from(tile.offset), len: tile.length })
    }

    fn tile_verified(
        &self,
        raster: u32,
        placement: &Placement,
        (level, col, row): (u32, u32, u32),
        tile: &Tile,
        bytes: Bytes,
    ) -> Result<Bytes, ReadError> {
        let found = crate::integrity::block_checksum(&bytes);
        if found != tile.xxh3 {
            return Err(ReadError::Integrity(IntegrityError::TileChecksum {
                raster,
                level,
                col,
                row,
                expected: tile.xxh3,
                found,
            }));
        }
        sniff_tile(placement, self.config.limits.max_tile_bytes, &bytes).map_err(ReadError::Tile)?;
        Ok(bytes)
    }

    fn note_request(&self, len: u32) {
        self.counters.requests.fetch_add(1, Ordering::Relaxed);
        self.counters.bytes.fetch_add(u64::from(len), Ordering::Relaxed);
    }

    fn note_copied(&self, bytes: &Bytes) {
        self.counters.copied_source.fetch_add(bytes.as_slice().len() as u64, Ordering::Relaxed);
        self.counters.buffers.fetch_add(1, Ordering::Relaxed);
    }

    fn cached(&self, id: BlockId) -> Option<Arc<DecodedBlock>> {
        let hit = self.cache.lock().ok().and_then(|mut c| c.get(id));
        let counter = if hit.is_some() { &self.counters.hits } else { &self.counters.misses };
        counter.fetch_add(1, Ordering::Relaxed);
        hit
    }

    fn reserve(&self, bytes: u64) -> Result<Reservation, ReadError> {
        self.reserve_as(ByteClass::Decoded, bytes)
    }

    fn reserve_as(&self, class: ByteClass, bytes: u64) -> Result<Reservation, ReadError> {
        loop {
            match self.acct.reserve_as(class, bytes) {
                Ok(r) => return Ok(r),
                Err(e) => {
                    let evicted = self
                        .cache
                        .lock()
                        .map(|mut c| c.release_pool() || c.evict_unreferenced())
                        .unwrap_or(false);
                    if !evicted {
                        return Err(ReadError::Limit(e));
                    }
                    self.counters.evictions.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }

    fn admit(&self, id: BlockId) -> Result<(Reservation, Reservation), ReadError> {
        let entry = self.core.check_readable(id)?;
        self.acct.charge_work(u64::from(entry.stored_length) + u64::from(entry.uncompressed_length))?;
        let decoded = self.reserve(u64::from(entry.uncompressed_length))?;
        let in_flight = self.core.in_flight(entry);
        let transient = self.reserve_as(ByteClass::Encoded, in_flight)?;
        Ok((decoded, transient))
    }

    fn finish_block(
        &self,
        id: BlockId,
        stored: &[u8],
        decoded: Reservation,
    ) -> Result<Arc<DecodedBlock>, ReadError> {
        let wanted = self.core.check_readable(id)?.uncompressed_length as usize;
        let pooled = self.cache.lock().ok().and_then(|mut c| c.take_recycled(wanted));
        let (mut recycled, held) = match pooled {
            Some((bytes, room)) => (Some(bytes), Some(room)),
            None => (None, None),
        };
        let used = recycled.is_some();
        let keep = self.config.recycle_bytes as usize;
        let mut scratch = if keep > 0 {
            self.scratch.lock().map(|mut s| std::mem::take(&mut *s)).unwrap_or_default()
        } else {
            Vec::new()
        };
        let decoded_block = self.core.decode(id, stored, decoded, &mut recycled, &mut scratch);
        if keep > 0 && scratch.capacity() <= keep {
            if let Ok(mut s) = self.scratch.lock() {
                *s = scratch;
            }
        }
        if let (Some(bytes), Some(room)) = (recycled, held) {
            if let Ok(mut c) = self.cache.lock() {
                c.pool_push(bytes, room);
            }
        }
        let (block, copied, fresh) = decoded_block?;
        let c = &self.counters;
        c.stored_bytes.fetch_add(stored.len() as u64, Ordering::Relaxed);
        c.decoded_bytes.fetch_add(block.as_bytes().len() as u64, Ordering::Relaxed);
        c.copied_decode.fetch_add(copied, Ordering::Relaxed);
        c.buffers.fetch_add(fresh, Ordering::Relaxed);
        if used {
            c.recycled.fetch_add(1, Ordering::Relaxed);
        }
        let block = Arc::new(block);
        if let Ok(mut c) = self.cache.lock() {
            let evicted = c.insert(Arc::clone(&block));
            self.counters.evictions.fetch_add(evicted, Ordering::Relaxed);
        }
        Ok(block)
    }

    fn stats(&self) -> ReadStats {
        let c = &self.counters;
        ReadStats {
            requests: c.requests.load(Ordering::Relaxed),
            bytes: c.bytes.load(Ordering::Relaxed),
            cache_hits: c.hits.load(Ordering::Relaxed),
            cache_misses: c.misses.load(Ordering::Relaxed),
            evictions: c.evictions.load(Ordering::Relaxed),
            stored_bytes: c.stored_bytes.load(Ordering::Relaxed),
            decoded_bytes: c.decoded_bytes.load(Ordering::Relaxed),
            copied_source: c.copied_source.load(Ordering::Relaxed),
            copied_decode: c.copied_decode.load(Ordering::Relaxed),
            buffers: c.buffers.load(Ordering::Relaxed),
            recycled: c.recycled.load(Ordering::Relaxed),
        }
    }

    fn advanced_set(&self, blocks: Vec<Arc<DecodedBlock>>) -> Result<AdvancedSet, ReadError> {
        let blocks: [Arc<DecodedBlock>; 6] = blocks.try_into().map_err(|_| ReadError::Layout {
            rule: "CONSIST-04",
            detail: "the advanced set is not six blocks".into(),
        })?;
        Ok(AdvancedSet { blocks, limits: self.config.limits })
    }

    fn admit_gap(&self, len: u32) -> Result<Reservation, ReadError> {
        self.acct.charge_work(u64::from(len))?;
        self.reserve(u64::from(len))
    }

    fn admit_request(&self, request: &RangeRequest) -> Result<(Vec<Reservation>, Reservation), ReadError> {
        let mut decoded = Vec::with_capacity(request.blocks.len());
        let mut decoder_room = 0u64;
        for id in &request.blocks {
            let entry = self.core.check_readable(*id)?;
            decoder_room = decoder_room.max(self.core.in_flight(entry) - u64::from(entry.stored_length));
            self.acct.charge_work(u64::from(entry.stored_length) + u64::from(entry.uncompressed_length))?;
            decoded.push(self.reserve(u64::from(entry.uncompressed_length))?);
        }
        let transient = self.reserve_as(ByteClass::Encoded, u64::from(request.len) + decoder_room)?;
        Ok((decoded, transient))
    }
}

fn open_options(config: &ReaderConfig) -> OpenOptions<'_> {
    OpenOptions {
        limits: &config.limits,
        capabilities: &config.capabilities,
        require_integrity: config.require_integrity,
    }
}

fn checked(bytes: Bytes, len: u32) -> Result<Bytes, ReadError> {
    if bytes.len() as u64 == u64::from(len) {
        Ok(bytes)
    } else {
        Err(ReadError::Source(SourceError::Short { wanted: u64::from(len), got: bytes.len() as u64 }))
    }
}

macro_rules! accessors {
    () => {
        /// The source the reader reads from.
        pub fn source(&self) -> &S {
            &self.source
        }

        /// The header.
        pub fn header(&self) -> &Header {
            &self.shared.core.header
        }

        /// The manifest.
        pub fn manifest(&self) -> &Manifest {
            &self.shared.core.manifest
        }

        /// The block directory, in file order.
        pub fn entries(&self) -> &[BlockEntry] {
            &self.shared.core.entries
        }

        /// The configuration.
        pub fn config(&self) -> &ReaderConfig {
            &self.shared.config
        }

        /// Evicts least recently used blocks until the cache holds at most `bytes`, and keeps that as the cache's budget.
        pub fn set_cache_bytes(&self, bytes: u64) -> u64 {
            let (freed, evicted) = self.shared.cache.lock().map(|mut c| c.shrink(bytes)).unwrap_or((0, 0));
            self.shared.counters.evictions.fetch_add(evicted, Ordering::Relaxed);
            freed
        }

        /// The accountant: live bytes, the peak and the work done.
        pub fn accountant(&self) -> &Accountant {
            &self.shared.acct
        }

        /// Requests, bytes and cache counters so far.
        pub fn stats(&self) -> ReadStats {
            self.shared.stats()
        }

        /// What the open left out because this reader does not support it, or `None` when it left out nothing.
        pub fn partial_open(&self) -> Option<&PartialOpen> {
            self.shared.core.partial.as_ref()
        }

        /// Whether block `id` is in the decoded-block cache right now.
        pub fn is_cached(&self, id: BlockId) -> bool {
            self.shared.cache.lock().map(|c| c.map.contains_key(&id)).unwrap_or(false)
        }

        /// The requests that would fetch `ids`, coalescing blocks whose gap is within the configured threshold and never spanning more than the configured request size.
        pub fn plan(&self, ids: &[BlockId]) -> Result<Vec<RangeRequest>, ReadError> {
            self.shared.core.plan(ids, self.shared.config.gap_threshold, self.shared.config.max_request_bytes)
        }
    };
}

/// The blocking reader.
pub struct ContainerReader<S: BlockSource> {
    source: S,
    shared: Shared,
}

impl<S: BlockSource> ContainerReader<S> {
    /// Opens an artifact: the first 4 KiB (header and, when it fits, the manifest), the manifest when it did not, and the directory.
    pub fn open(source: S, config: ReaderConfig) -> Result<ContainerReader<S>, ReadError> {
        let acct = Accountant::new(&config.limits);
        ContainerReader::open_with(source, config, acct)
    }

    /// As [`ContainerReader::open`], counting against `acct`, which may carry a host budget ([`Accountant::with_host`]) and may be shared with other readers.
    pub fn open_with(
        source: S,
        config: ReaderConfig,
        acct: Accountant,
    ) -> Result<ContainerReader<S>, ReadError> {
        config.limits.validate().map_err(ReadError::BadLimits)?;
        acct.check_budgets(&config.limits)?;
        let counters = Counters::default();
        let mut opening = Opening::new(BlockSource::len(&source), &open_options(&config), &acct)?;
        while let Some((offset, len)) = opening.request() {
            counters.requests.fetch_add(1, Ordering::Relaxed);
            counters.bytes.fetch_add(u64::from(len), Ordering::Relaxed);
            let bytes = checked(BlockSource::read_range(&source, offset, len)?, len)?;
            opening.feed(&bytes)?;
        }
        let core = opening.finish()?;
        Ok(ContainerReader { source, shared: Shared::new(core, config, counters, acct) })
    }

    accessors!();

    fn fetch(&self, offset: u64, len: u32) -> Result<Bytes, ReadError> {
        self.shared.note_request(len);
        let bytes = checked(BlockSource::read_range(&self.source, offset, len)?, len)?;
        self.shared.note_copied(&bytes);
        Ok(bytes)
    }

    /// One block, decoded and cached.
    pub fn read_block(&self, id: BlockId) -> Result<Arc<DecodedBlock>, ReadError> {
        self.shared.core.check_readable(id)?;
        if let Some(block) = self.shared.cached(id) {
            return Ok(block);
        }
        let (offset, len) = self.shared.core.range_of(id)?;
        let (decoded, _in_flight) = self.shared.admit(id)?;
        let stored = self.fetch(offset, len)?;
        self.shared.finish_block(id, &stored, decoded)
    }

    /// Several blocks, fetched through [`ContainerReader::plan`]: blocks close together arrive in one request.
    pub fn read_blocks(&self, ids: &[BlockId]) -> Result<Vec<Arc<DecodedBlock>>, ReadError> {
        let mut found: HashMap<BlockId, Arc<DecodedBlock>> = HashMap::new();
        let mut missing: Vec<BlockId> = Vec::new();
        for id in ids {
            self.shared.core.check_readable(*id)?;
            match self.shared.cached(*id) {
                Some(b) => {
                    found.insert(*id, b);
                }
                None => missing.push(*id),
            }
        }
        for request in self.plan(&missing)? {
            let (decoded, _in_flight) = self.shared.admit_request(&request)?;
            let bytes = self.fetch(request.offset, request.len)?;
            for (id, room) in request.blocks.iter().zip(decoded) {
                let stored = self.shared.core.slice_of(*id, request.offset, &bytes)?;
                found.insert(*id, self.shared.finish_block(*id, stored, room)?);
            }
        }
        ids.iter()
            .map(|id| {
                found
                    .get(id)
                    .cloned()
                    .ok_or(ReadError::NoSuchBlock { id: id.0, blocks: self.entries().len() })
            })
            .collect()
    }

    /// How many chunks the advanced curves are in (0 when the file has none).
    pub fn advanced_chunk_count(&self) -> Result<usize, ReadError> {
        self.shared.core.advanced_chunks().map(|c| c.len())
    }

    /// The record block of each chunk of the advanced curves, in chunk order: the `block_id` of a `PayloadRef` to a row of that chunk.
    pub fn advanced_record_blocks(&self) -> Result<Vec<BlockId>, ReadError> {
        self.shared.core.advanced_chunks().map(|c| c.iter().map(|six| six[0]).collect())
    }

    /// The six blocks of each of `chunks` (the record block, then the five arenas), chunk after chunk in the order given.
    pub fn advanced_chunk_blocks(&self, chunks: &[usize]) -> Result<Vec<BlockId>, ReadError> {
        let all = self.shared.core.advanced_chunks()?;
        let mut out = Vec::with_capacity(chunks.len() * 6);
        for &c in chunks {
            let six = all.get(c).ok_or(ReadError::NoSuchBlock { id: c as u32, blocks: all.len() })?;
            out.extend_from_slice(six);
        }
        Ok(out)
    }

    /// Chunk `chunk` of the advanced curves (its record block and five arenas, one range when they are adjacent), or `None` when the file has no such chunk.
    pub fn advanced(&self, chunk: usize) -> Result<Option<AdvancedSet>, ReadError> {
        let chunks = self.shared.core.advanced_chunks()?;
        let Some(ids) = chunks.get(chunk) else { return Ok(None) };
        let blocks = self.read_blocks(ids)?;
        self.shared.advanced_set(blocks).map(Some)
    }

    /// Hashes the whole artifact in bounded chunks and compares it with the digest in the manifest.
    pub fn verify_artifact_digest(&self) -> Result<DigestStatus, ReadError> {
        let mut check = DigestCheck::new(&self.shared.core);
        while let Some((offset, len)) = check.request() {
            let _room = self.shared.admit_gap(len)?;
            let bytes = self.fetch(offset, len)?;
            check.feed(&bytes);
        }
        check.finish()
    }

    /// The bytes of a block as they are stored, undecoded and unchecked, for a tool that carries a block it does not understand.
    pub fn read_stored(&self, id: BlockId) -> Result<Bytes, ReadError> {
        let (offset, len) = self.shared.core.range_of(id)?;
        let _room = self.shared.admit_gap(len)?;
        self.fetch(offset, len)
    }

    /// The rasters the directory names, by any kind 9 or kind 10 block, ascending.
    pub fn rasters(&self) -> Vec<u32> {
        self.shared.core.raster_ids()
    }

    /// The calibration of the file (kind 11, capability 22, ADR 0019): `None` when the file has none or this reader skipped it at open.
    pub fn calibration(&self) -> Result<Option<Calibration>, ReadError> {
        let entries = self.entries();
        let mut kind_11 = entries.iter().enumerate().filter(|(_, e)| e.kind == CALIBRATION_KIND);
        let Some((i, e)) = kind_11.next() else {
            return Ok(None);
        };
        if kind_11.next().is_some() || e.cell != 0 || e.subtype != 0 || e.flags != 0 {
            return Err(ReadError::Calibration(CalibrationError::Directory));
        }
        let id = BlockId(i as u32);
        if self.partial_open().is_some_and(|p| p.blocks.iter().any(|b| b.block == id)) {
            return Ok(None);
        }
        let limits = &self.shared.config.limits;
        limits.check(LimitKind::CalibrationBytes, u64::from(e.stored_length.max(e.uncompressed_length)))?;
        let block = self.read_block(id)?;
        decode_calibration(block.as_bytes()).map(Some).map_err(ReadError::Calibration)
    }

    /// The source revision record of the file (kind 12, capability 29, issue 346): `None` when the file has none or this reader skipped it at open.
    pub fn source_revision(&self) -> Result<Option<SourceRevision>, ReadError> {
        let entries = self.entries();
        let mut kind_12 = entries.iter().enumerate().filter(|(_, e)| e.kind == SOURCE_REVISION_KIND);
        let Some((i, e)) = kind_12.next() else {
            return Ok(None);
        };
        if kind_12.next().is_some() || e.cell != 0 || e.subtype != 0 || e.flags != 0 {
            return Err(ReadError::SourceRevision(SourceRevisionError::Directory));
        }
        let id = BlockId(i as u32);
        if self.partial_open().is_some_and(|p| p.blocks.iter().any(|b| b.block == id)) {
            return Ok(None);
        }
        let limits = &self.shared.config.limits;
        limits
            .check(LimitKind::SourceRevisionBytes, u64::from(e.stored_length.max(e.uncompressed_length)))?;
        let block = self.read_block(id)?;
        decode_source_revision(block.as_bytes()).map(Some).map_err(ReadError::SourceRevision)
    }

    /// The identity header of the file (kind 13, capability 30, issue 347): `None` when the file has none or this reader skipped it at open.
    pub fn identity(&self) -> Result<Option<IdentityHeader>, ReadError> {
        let Some(id) = self.shared.identity_header_block()? else {
            return Ok(None);
        };
        let block = self.read_block(id)?;
        decode_header(block.as_bytes()).map(Some).map_err(ReadError::Identity)
    }

    /// The stable id and revision of last change of every entity (issue 347): the header and, from the second revision of the lineage, every id page, checked against the file (IDENT-01 to IDENT-04).
    pub fn identity_table(&self) -> Result<Option<IdentityTable>, ReadError> {
        let Some(header) = self.identity()? else {
            return Ok(None);
        };
        let entries = self.entries();
        for e in entries.iter().filter(|e| e.kind == IDENTITY_LOOKUP_KIND || e.kind == IDENTITY_INDEX_KIND) {
            if e.subtype != 0 || e.flags != 0 || (e.kind == IDENTITY_INDEX_KIND && e.cell != 0) {
                return Err(ReadError::Identity(IdentityError::Directory));
            }
        }
        let count = entity_count(entries);
        self.shared.config.limits.check(LimitKind::EntitiesPerArtifact, count)?;
        let mut pages = Vec::new();
        for (i, e) in entries.iter().enumerate().filter(|(_, e)| e.kind == IDENTITY_IDS_KIND) {
            if e.subtype != 0 || e.flags != 0 {
                return Err(ReadError::Identity(IdentityError::Directory));
            }
            pages.push((i, e.cell, e.count));
        }
        let table = if header.ordinal == 0 {
            if !pages.is_empty() {
                return Err(ReadError::Identity(IdentityError::Pages));
            }
            IdentityTable::first(header, u32::try_from(count).map_err(|_| IdentityError::Pages)?)
                .map_err(ReadError::Identity)?
        } else {
            let room = self.shared.reserve(count.saturating_mul(16))?;
            let rows = pages.iter().map(|(i, cell, n)| -> Result<_, ReadError> {
                Ok((*cell, *n, self.read_block(BlockId(*i as u32))?))
            });
            IdentityTable::from_pages(header, count, rows, |b: &Arc<DecodedBlock>| b.as_bytes())?
                .with_room(room)
        };
        let flags = table.header.flags;
        if flags & 6 == 0 {
            return Ok(Some(table));
        }
        let Some(index) = entries.iter().position(|e| e.kind == IDENTITY_INDEX_KIND) else {
            return Err(ReadError::Identity(IdentityError::Directory));
        };
        let lookups = entries.iter().filter(|e| e.kind == IDENTITY_LOOKUP_KIND).count();
        let index = decode_index(self.read_block(BlockId(index as u32))?.as_bytes(), lookups)
            .map_err(ReadError::Identity)?;
        let weak = index.weak_ids(&table.header).map_err(ReadError::Identity)?;
        let table = if flags & 2 == 0 {
            table
        } else {
            let records = index.successors.iter().map(|(r, l)| (StableId::new(*r), StableId::new(*l)));
            table.with_successors(records.collect()).map_err(ReadError::Identity)?
        };
        table.with_weak(weak).map(Some).map_err(ReadError::Identity)
    }

    /// The weak ids of the file, ascending, read from the index block: `None` when the file has no identity.
    pub fn identity_weak(&self) -> Result<Option<Vec<StableId>>, ReadError> {
        let Some(header) = self.identity()? else {
            return Ok(None);
        };
        let Some(dir) = self.shared.lookup_dir()?.filter(|_| header.flags & 1 != 0) else {
            return match header.flags & 4 {
                0 => Ok(Some(Vec::new())),
                _ => Err(ReadError::Identity(IdentityError::Directory)),
            };
        };
        let index = decode_index(self.read_block(dir.index)?.as_bytes(), dir.pages.len())
            .map_err(ReadError::Identity)?;
        let weak = index.weak_ids(&header).map_err(ReadError::Identity)?;
        if !weak.is_empty() && self.entities_in(&dir, &index.firsts, &weak)?.contains(&None) {
            return Err(ReadError::Identity(IdentityError::Weak));
        }
        Ok(Some(weak))
    }

    /// The entity that holds each stable id, read from the index block and at most one lookup page for each distinct page the ids fall in.
    pub fn identity_entities(&self, ids: &[StableId]) -> Result<Option<Vec<Option<EntityId>>>, ReadError> {
        let Some(dir) = self.shared.lookup_dir()? else {
            return Ok(None);
        };
        if ids.is_empty() {
            return Ok(Some(Vec::new()));
        }
        let index = self.read_block(dir.index)?;
        let firsts = decode_index(index.as_bytes(), dir.pages.len()).map_err(ReadError::Identity)?.firsts;
        self.entities_in(&dir, &firsts, ids).map(Some)
    }

    fn entities_in(
        &self,
        dir: &LookupDir,
        firsts: &[u64],
        ids: &[StableId],
    ) -> Result<Vec<Option<EntityId>>, ReadError> {
        let mut out = vec![None; ids.len()];
        for (p, slots) in lookup_wanted(firsts, ids) {
            let (block, count) = dir.pages[p];
            let bytes = self.read_block(BlockId(block as u32))?;
            lookup_pick(bytes.as_bytes(), count, firsts[p], dir.entities, ids, &slots, &mut out)?;
        }
        Ok(out)
    }

    /// The stable id and the revision of last change of each entity, read from the header and one id page for each distinct page the entities fall in: `None` when the file has no identity, `None` in the slot of an entity past the count.
    #[allow(clippy::type_complexity)]
    pub fn identity_stable_ids(
        &self,
        entities: &[EntityId],
    ) -> Result<Option<Vec<Option<(StableId, u32)>>>, ReadError> {
        let Some(header) = self.identity()? else {
            return Ok(None);
        };
        let (mut out, reads) = plan_stable_ids(&header, self.entries(), entities)?;
        for read in &reads {
            let block = self.read_block(BlockId(read.block as u32))?;
            pick_stable_ids(&header, block.as_bytes(), read, &mut out)?;
        }
        Ok(Some(out))
    }

    /// Writes the id map kept in the artifact (kind 17, bit 3 of the identity header) to `out` one page at a time and returns its length in bytes, or `None` when the artifact keeps none. The bytes are the map the header names by its SHA-256 (IDENT-12 when they are not), and `out` gets nothing from a page before that page's cell, count and length are checked. A failure of `out` is returned as an I/O source error with its message.
    pub fn identity_map_to(&self, out: &mut dyn ByteSink) -> Result<Option<u64>, ReadError> {
        let Some(header) = self.identity()? else {
            return Ok(None);
        };
        let entries = self.entries();
        let bad = |e: IdentityError| ReadError::Identity(e);
        let pages: Vec<(usize, &BlockEntry)> =
            entries.iter().enumerate().filter(|(_, e)| e.kind == IDENTITY_MAP_KIND).collect();
        if header.flags & 8 == 0 {
            return if pages.is_empty() { Ok(None) } else { Err(bad(IdentityError::Directory)) };
        }
        if pages.iter().any(|(_, e)| e.subtype != 0 || e.flags != 0) {
            return Err(bad(IdentityError::Directory));
        }
        let entities = entity_count(entries);
        let mut written = 0u64;
        let mut failed = None;
        let rows = pages.iter().map(|(i, e)| -> Result<(u32, u32, Vec<u8>), IdentityError> {
            let block = self.read_block(BlockId(*i as u32)).map_err(|_| IdentityError::EmbeddedMap)?;
            Ok((e.cell, e.count, block.as_bytes().to_vec()))
        });
        assemble_map(&header, entities, rows, |bytes| match out.put(bytes) {
            Ok(()) => {
                written += bytes.len() as u64;
                Ok(())
            }
            Err(e) => {
                failed = Some(e.to_string());
                Err(IdentityError::EmbeddedMap)
            }
        })
        .map_err(|e| failed.take().map_or_else(|| bad(e), |io| ReadError::Source(SourceError::Io(io))))?;
        Ok(Some(written))
    }

    /// What became of `id` read at revision `seen` of `lineage`, from the header, the index, one lookup page and one id page; `None` when there are no lookup pages.
    pub fn identity_resolution(
        &self,
        lineage: &[u8; 16],
        seen: u32,
        id: StableId,
    ) -> Result<Option<Resolution>, ReadError> {
        let bad = ReadError::Identity;
        let Some(header) = self.identity()? else {
            return Ok(Some(Resolution::Unknown));
        };
        if !header.admits(lineage, seen, id) {
            return Ok(Some(Resolution::Unknown));
        }
        if header.ordinal == 0 || header.flags & 1 == 0 {
            return Ok(None);
        }
        let Some(found) = self.identity_entities(&[id])? else {
            return Ok(None);
        };
        let entries = self.entries();
        if let Some(entity) = found[0] {
            let cell = entity.index() / IDS_PER_PAGE;
            let (block, e) = entries
                .iter()
                .enumerate()
                .find(|(_, e)| e.kind == IDENTITY_IDS_KIND && e.cell == cell)
                .ok_or(bad(IdentityError::Pages))?;
            let bytes = self.read_block(BlockId(block as u32))?;
            let (ids, changed) =
                decode_ids_page(header.page_encoding, bytes.as_bytes(), e.count as usize).map_err(bad)?;
            let row = (entity.index() % IDS_PER_PAGE) as usize;
            if ids.get(row) != Some(&id.get()) {
                return Err(bad(IdentityError::Pages));
            }
            return Ok(Some(if changed[row] <= seen {
                Resolution::Exact(entity)
            } else {
                Resolution::Changed(entity)
            }));
        }
        if header.flags & 2 == 0 {
            return Ok(Some(Resolution::Gone));
        }
        let Some(index) = entries.iter().position(|e| e.kind == IDENTITY_INDEX_KIND) else {
            return Err(bad(IdentityError::Directory));
        };
        let lookups = entries.iter().filter(|e| e.kind == IDENTITY_LOOKUP_KIND).count();
        let records = decode_index(self.read_block(BlockId(index as u32))?.as_bytes(), lookups)
            .map_err(bad)?
            .successors;
        let Ok(at) = records.binary_search_by_key(&id.get(), |r| r.0) else {
            return Ok(Some(Resolution::Gone));
        };
        let live = StableId::new(records[at].1);
        match self.identity_entities(&[live])? {
            Some(held) if held[0].is_some() => Ok(Some(Resolution::Successor(live))),
            _ => Err(bad(IdentityError::Successor)),
        }
    }

    /// The stored checksum (XXH3-64) of block `block` from the checksum table: one range of eight bytes, issued through the counted request path so [`ReadStats`] sees it.
    pub fn block_checksum(&self, block: u32) -> Option<u64> {
        let table = self.manifest().block_checksums?;
        let at = u64::from(block).checked_mul(8)?;
        if at.checked_add(8)? > table.length {
            return None;
        }
        let bytes = self.fetch(table.offset.checked_add(at)?, 8).ok()?;
        Some(u64::from_le_bytes(bytes.as_slice().try_into().ok()?))
    }

    /// The index of `raster`, read when it is first asked for and kept: the kind 9 block through [`ContainerReader::read_block`] (its accounting, its checksum), parsed and checked against the directory.
    pub fn raster_index(&self, raster: u32) -> Result<Arc<RasterIndex>, ReadError> {
        if let Some(index) = self.shared.raster_cached(raster) {
            return Ok(index);
        }
        let placement = self.raster_placement(raster)?;
        let block = self.read_block(self.shared.raster_index_id(raster)?)?;
        self.shared.raster_parsed(raster, &block, &placement)
    }

    /// The placements of the raster stream of the component set, in `RasterId` order, read when first asked for.
    pub fn raster_placements(&self) -> Result<Arc<Vec<Placement>>, ReadError> {
        if let Some(p) = self.shared.placements_cached() {
            return p;
        }
        let block = match self.shared.components_block() {
            Some(id) => Some(self.read_block(id)?),
            None => None,
        };
        self.shared.placements_parsed(block.as_deref())
    }

    /// The placement of `raster`; a raster the stream does not place is `RASTER-06`.
    pub fn raster_placement(&self, raster: u32) -> Result<Placement, ReadError> {
        let all = self.raster_placements()?;
        all.get(raster as usize).cloned().ok_or(ReadError::Raster(IndexError::NoPlacement { raster }))
    }

    /// The encoded bytes of tile `(col, row)` of `level` of `raster`, after the index's XXH3-64 has been checked against them, whether or not the file carries a checksum table.
    pub fn read_raster_tile(
        &self,
        raster: u32,
        level: u32,
        col: u32,
        row: u32,
    ) -> Result<Option<Bytes>, ReadError> {
        let placement = self.raster_placement(raster)?;
        let index = self.raster_index(raster)?;
        let at = (level, col, row);
        match self.shared.tile_plan(raster, &index, &placement, at)? {
            TilePlan::NotStored => Ok(None),
            TilePlan::Inline(t, bytes) => {
                self.shared.tile_verified(raster, &placement, at, &t, bytes).map(Some)
            }
            TilePlan::Range { tile, offset, len } => {
                let _room = self.shared.admit_gap(len)?;
                let bytes = self.fetch(offset, len)?;
                self.shared.tile_verified(raster, &placement, at, &tile, bytes).map(Some)
            }
        }
    }

    /// Everything about one raster that full validation can say: its index, the chunk blocks against it, and every stored tile against its checksum, each chunk read whole once.
    pub fn validate_raster(&self, raster: u32) -> Result<(), ReadError> {
        let placement = self.raster_placement(raster)?;
        let index = self.raster_index(raster)?;
        for l in 0..index.levels().len() as u32 {
            let mut current: Option<(u32, Arc<DecodedBlock>)> = None;
            for t in index.level_tiles(l).into_iter().flatten().filter(|t| t.is_stored()) {
                let bytes = if t.is_inline() {
                    let tile = IndexError::Tile { level: l, col: t.col, row: t.row };
                    index.inline_bytes(t).ok_or(ReadError::Raster(tile))?.to_vec()
                } else {
                    if current.as_ref().is_none_or(|(c, _)| *c != t.chunk) {
                        let missing = IndexError::Chunk { level: l, chunk: t.chunk };
                        let id = self
                            .shared
                            .core
                            .raster_chunk_block(raster, l, t.chunk)
                            .ok_or(ReadError::Raster(missing))?;
                        current = Some((t.chunk, self.read_block(id)?));
                    }
                    let chunk = IndexError::Chunk { level: l, chunk: t.chunk };
                    let block = current.as_ref().map(|(_, b)| b).ok_or(ReadError::Raster(chunk.clone()))?;
                    let range = t.offset as usize..t.offset as usize + t.length as usize;
                    block.as_bytes().get(range).ok_or(ReadError::Raster(chunk))?.to_vec()
                };
                self.shared.tile_admitted(&placement, t)?;
                self.shared.tile_verified(raster, &placement, (l, t.col, t.row), t, Bytes::new(bytes))?;
            }
        }
        Ok(())
    }

    /// Reads and checks the whole file: everything `open` checks, the bytes between blocks, and every block against the parsers, the directory and each other.
    pub fn validate(&self) -> Result<Validated, ReadError> {
        let mut v = Validation::new(&self.shared.core, &self.shared.config.limits, &self.shared.acct)?;
        while let Some(need) = v.next_need() {
            match need {
                Need::Gap { offset, len } => {
                    let _room = self.shared.admit_gap(len)?;
                    let bytes = self.fetch(offset, len)?;
                    v.feed_gap(offset, &bytes)?;
                }
                Need::Block(id) => {
                    let block = self.read_block(id)?;
                    v.feed_block(block)?;
                }
            }
        }
        v.finish()
    }
}

/// The async reader: the same code as [`ContainerReader`], with the fetches awaited.
pub struct AsyncContainerReader<S: AsyncBlockSource> {
    source: S,
    shared: Shared,
}

impl<S: AsyncBlockSource> AsyncContainerReader<S> {
    /// As [`ContainerReader::open`].
    pub async fn open(source: S, config: ReaderConfig) -> Result<AsyncContainerReader<S>, ReadError> {
        let acct = Accountant::new(&config.limits);
        AsyncContainerReader::open_with(source, config, acct).await
    }

    /// As [`ContainerReader::open_with`].
    pub async fn open_with(
        source: S,
        config: ReaderConfig,
        acct: Accountant,
    ) -> Result<AsyncContainerReader<S>, ReadError> {
        config.limits.validate().map_err(ReadError::BadLimits)?;
        acct.check_budgets(&config.limits)?;
        let counters = Counters::default();
        let mut opening = Opening::new(AsyncBlockSource::len(&source), &open_options(&config), &acct)?;
        while let Some((offset, len)) = opening.request() {
            counters.requests.fetch_add(1, Ordering::Relaxed);
            counters.bytes.fetch_add(u64::from(len), Ordering::Relaxed);
            let bytes = checked(AsyncBlockSource::read_range(&source, offset, len).await?, len)?;
            opening.feed(&bytes)?;
        }
        let core = opening.finish()?;
        Ok(AsyncContainerReader { source, shared: Shared::new(core, config, counters, acct) })
    }

    accessors!();

    async fn fetch(&self, offset: u64, len: u32) -> Result<Bytes, ReadError> {
        self.shared.note_request(len);
        let bytes = checked(AsyncBlockSource::read_range(&self.source, offset, len).await?, len)?;
        self.shared.note_copied(&bytes);
        Ok(bytes)
    }

    /// As [`ContainerReader::read_block`].
    pub async fn read_block(&self, id: BlockId) -> Result<Arc<DecodedBlock>, ReadError> {
        self.shared.core.check_readable(id)?;
        if let Some(block) = self.shared.cached(id) {
            return Ok(block);
        }
        let (offset, len) = self.shared.core.range_of(id)?;
        let (decoded, _in_flight) = self.shared.admit(id)?;
        let stored = self.fetch(offset, len).await?;
        self.shared.finish_block(id, &stored, decoded)
    }

    /// As [`ContainerReader::read_blocks`].
    pub async fn read_blocks(&self, ids: &[BlockId]) -> Result<Vec<Arc<DecodedBlock>>, ReadError> {
        let mut found: HashMap<BlockId, Arc<DecodedBlock>> = HashMap::new();
        let mut missing: Vec<BlockId> = Vec::new();
        for id in ids {
            self.shared.core.check_readable(*id)?;
            match self.shared.cached(*id) {
                Some(b) => {
                    found.insert(*id, b);
                }
                None => missing.push(*id),
            }
        }
        for request in self.plan(&missing)? {
            let (decoded, _in_flight) = self.shared.admit_request(&request)?;
            let bytes = self.fetch(request.offset, request.len).await?;
            for (id, room) in request.blocks.iter().zip(decoded) {
                let stored = self.shared.core.slice_of(*id, request.offset, &bytes)?;
                found.insert(*id, self.shared.finish_block(*id, stored, room)?);
            }
        }
        ids.iter()
            .map(|id| {
                found
                    .get(id)
                    .cloned()
                    .ok_or(ReadError::NoSuchBlock { id: id.0, blocks: self.entries().len() })
            })
            .collect()
    }

    /// As [`ContainerReader::advanced_chunk_count`].
    pub fn advanced_chunk_count(&self) -> Result<usize, ReadError> {
        self.shared.core.advanced_chunks().map(|c| c.len())
    }

    /// As [`ContainerReader::advanced`].
    pub async fn advanced(&self, chunk: usize) -> Result<Option<AdvancedSet>, ReadError> {
        let chunks = self.shared.core.advanced_chunks()?;
        let Some(ids) = chunks.get(chunk) else { return Ok(None) };
        let blocks = self.read_blocks(ids).await?;
        self.shared.advanced_set(blocks).map(Some)
    }

    /// As [`ContainerReader::verify_artifact_digest`].
    pub async fn verify_artifact_digest(&self) -> Result<DigestStatus, ReadError> {
        let mut check = DigestCheck::new(&self.shared.core);
        while let Some((offset, len)) = check.request() {
            let _room = self.shared.admit_gap(len)?;
            let bytes = self.fetch(offset, len).await?;
            check.feed(&bytes);
        }
        check.finish()
    }

    /// As [`ContainerReader::identity`].
    pub async fn identity(&self) -> Result<Option<IdentityHeader>, ReadError> {
        let Some(id) = self.shared.identity_header_block()? else {
            return Ok(None);
        };
        let block = self.read_block(id).await?;
        decode_header(block.as_bytes()).map(Some).map_err(ReadError::Identity)
    }

    /// As [`ContainerReader::identity_weak`].
    pub async fn identity_weak(&self) -> Result<Option<Vec<StableId>>, ReadError> {
        let Some(header) = self.identity().await? else {
            return Ok(None);
        };
        let Some(dir) = self.shared.lookup_dir()?.filter(|_| header.flags & 1 != 0) else {
            return match header.flags & 4 {
                0 => Ok(Some(Vec::new())),
                _ => Err(ReadError::Identity(IdentityError::Directory)),
            };
        };
        let index = self.read_block(dir.index).await?;
        let index = decode_index(index.as_bytes(), dir.pages.len()).map_err(ReadError::Identity)?;
        let weak = index.weak_ids(&header).map_err(ReadError::Identity)?;
        if !weak.is_empty() && self.entities_in(&dir, &index.firsts, &weak).await?.contains(&None) {
            return Err(ReadError::Identity(IdentityError::Weak));
        }
        Ok(Some(weak))
    }

    /// As [`ContainerReader::identity_stable_ids`].
    #[allow(clippy::type_complexity)]
    pub async fn identity_stable_ids(
        &self,
        entities: &[EntityId],
    ) -> Result<Option<Vec<Option<(StableId, u32)>>>, ReadError> {
        let Some(header) = self.identity().await? else {
            return Ok(None);
        };
        let (mut out, reads) = plan_stable_ids(&header, self.entries(), entities)?;
        for read in &reads {
            let block = self.read_block(BlockId(read.block as u32)).await?;
            pick_stable_ids(&header, block.as_bytes(), read, &mut out)?;
        }
        Ok(Some(out))
    }

    /// As [`ContainerReader::identity_entities`], the distinct lookup pages fetched through [`AsyncContainerReader::read_blocks`].
    pub async fn identity_entities(
        &self,
        ids: &[StableId],
    ) -> Result<Option<Vec<Option<EntityId>>>, ReadError> {
        let Some(dir) = self.shared.lookup_dir()? else {
            return Ok(None);
        };
        if ids.is_empty() {
            return Ok(Some(Vec::new()));
        }
        let index = self.read_block(dir.index).await?;
        let firsts = decode_index(index.as_bytes(), dir.pages.len()).map_err(ReadError::Identity)?.firsts;
        self.entities_in(&dir, &firsts, ids).await.map(Some)
    }

    async fn entities_in(
        &self,
        dir: &LookupDir,
        firsts: &[u64],
        ids: &[StableId],
    ) -> Result<Vec<Option<EntityId>>, ReadError> {
        let wanted = lookup_wanted(firsts, ids);
        let blocks: Vec<BlockId> = wanted.keys().map(|p| BlockId(dir.pages[*p].0 as u32)).collect();
        let mut out = vec![None; ids.len()];
        for ((p, slots), bytes) in wanted.iter().zip(self.read_blocks(&blocks).await?) {
            lookup_pick(bytes.as_bytes(), dir.pages[*p].1, firsts[*p], dir.entities, ids, slots, &mut out)?;
        }
        Ok(out)
    }

    /// As [`ContainerReader::identity_resolution`].
    pub async fn identity_resolution(
        &self,
        lineage: &[u8; 16],
        seen: u32,
        id: StableId,
    ) -> Result<Option<Resolution>, ReadError> {
        Ok(self.identity_resolutions(lineage, seen, &[id]).await?.map(|v| v[0]))
    }

    /// What became of each of `ids` read at revision `seen` of `lineage`, from the header, the index and each distinct lookup page and id page the ids sit on, each fetched once; `None` when there are no lookup pages.
    pub async fn identity_resolutions(
        &self,
        lineage: &[u8; 16],
        seen: u32,
        ids: &[StableId],
    ) -> Result<Option<Vec<Resolution>>, ReadError> {
        let bad = ReadError::Identity;
        let mut out = vec![Resolution::Unknown; ids.len()];
        let Some(header) = self.identity().await? else {
            return Ok(Some(out));
        };
        let admitted: Vec<usize> = (0..ids.len()).filter(|n| header.admits(lineage, seen, ids[*n])).collect();
        if admitted.is_empty() {
            return Ok(Some(out));
        }
        if header.ordinal == 0 || header.flags & 1 == 0 {
            return Ok(None);
        }
        let asked: Vec<StableId> = admitted.iter().map(|n| ids[*n]).collect();
        let Some(found) = self.identity_entities(&asked).await? else {
            return Ok(None);
        };
        let held: Vec<EntityId> = found.iter().flatten().copied().collect();
        let (mut rows, reads) = plan_stable_ids(&header, self.entries(), &held)?;
        let blocks: Vec<BlockId> = reads.iter().map(|r| BlockId(r.block as u32)).collect();
        for (read, block) in reads.iter().zip(self.read_blocks(&blocks).await?) {
            pick_stable_ids(&header, block.as_bytes(), read, &mut rows)?;
        }
        let mut rows = rows.into_iter();
        let mut retired = Vec::new();
        for (n, entity) in admitted.iter().zip(&found) {
            if entity.is_none() {
                retired.push(*n);
                continue;
            }
            let (row_id, changed) = rows.next().flatten().ok_or(bad(IdentityError::Pages))?;
            if row_id != ids[*n] {
                return Err(bad(IdentityError::Pages));
            }
            let entity = entity.ok_or(bad(IdentityError::Pages))?;
            out[*n] = if changed <= seen { Resolution::Exact(entity) } else { Resolution::Changed(entity) };
        }
        if retired.is_empty() {
            return Ok(Some(out));
        }
        for n in &retired {
            out[*n] = Resolution::Gone;
        }
        if header.flags & 2 == 0 {
            return Ok(Some(out));
        }
        let entries = self.entries();
        let Some(index) = entries.iter().position(|e| e.kind == IDENTITY_INDEX_KIND) else {
            return Err(bad(IdentityError::Directory));
        };
        let lookups = entries.iter().filter(|e| e.kind == IDENTITY_LOOKUP_KIND).count();
        let index = self.read_block(BlockId(index as u32)).await?;
        let records = decode_index(index.as_bytes(), lookups).map_err(bad)?.successors;
        let linked: Vec<(usize, StableId)> = retired
            .iter()
            .filter_map(|n| {
                let at = records.binary_search_by_key(&ids[*n].get(), |r| r.0).ok()?;
                Some((*n, StableId::new(records[at].1)))
            })
            .collect();
        let lives: Vec<StableId> = linked.iter().map(|(_, live)| *live).collect();
        let Some(held) = self.identity_entities(&lives).await? else {
            return if lives.is_empty() { Ok(Some(out)) } else { Err(bad(IdentityError::Successor)) };
        };
        for ((n, live), entity) in linked.iter().zip(held) {
            if entity.is_none() {
                return Err(bad(IdentityError::Successor));
            }
            out[*n] = Resolution::Successor(*live);
        }
        Ok(Some(out))
    }

    /// As [`ContainerReader::read_stored`].
    pub async fn read_stored(&self, id: BlockId) -> Result<Bytes, ReadError> {
        let (offset, len) = self.shared.core.range_of(id)?;
        let _room = self.shared.admit_gap(len)?;
        self.fetch(offset, len).await
    }

    /// The rasters the directory names, by any kind 9 or kind 10 block, ascending.
    pub fn rasters(&self) -> Vec<u32> {
        self.shared.core.raster_ids()
    }

    /// The index of `raster`, read when it is first asked for and kept: the kind 9 block through [`AsyncContainerReader::read_block`] (its accounting, its checksum), parsed and checked against the directory.
    pub async fn raster_index(&self, raster: u32) -> Result<Arc<RasterIndex>, ReadError> {
        if let Some(index) = self.shared.raster_cached(raster) {
            return Ok(index);
        }
        let placement = self.raster_placement(raster).await?;
        let block = self.read_block(self.shared.raster_index_id(raster)?).await?;
        self.shared.raster_parsed(raster, &block, &placement)
    }

    /// As [`ContainerReader::raster_placements`].
    pub async fn raster_placements(&self) -> Result<Arc<Vec<Placement>>, ReadError> {
        if let Some(p) = self.shared.placements_cached() {
            return p;
        }
        let block = match self.shared.components_block() {
            Some(id) => Some(self.read_block(id).await?),
            None => None,
        };
        self.shared.placements_parsed(block.as_deref())
    }

    /// As [`ContainerReader::raster_placement`].
    pub async fn raster_placement(&self, raster: u32) -> Result<Placement, ReadError> {
        let all = self.raster_placements().await?;
        all.get(raster as usize).cloned().ok_or(ReadError::Raster(IndexError::NoPlacement { raster }))
    }

    /// The encoded bytes of tile `(col, row)` of `level` of `raster`, after the index's XXH3-64 has been checked against them, whether or not the file carries a checksum table.
    pub async fn read_raster_tile(
        &self,
        raster: u32,
        level: u32,
        col: u32,
        row: u32,
    ) -> Result<Option<Bytes>, ReadError> {
        let placement = self.raster_placement(raster).await?;
        let index = self.raster_index(raster).await?;
        let at = (level, col, row);
        match self.shared.tile_plan(raster, &index, &placement, at)? {
            TilePlan::NotStored => Ok(None),
            TilePlan::Inline(t, bytes) => {
                self.shared.tile_verified(raster, &placement, at, &t, bytes).map(Some)
            }
            TilePlan::Range { tile, offset, len } => {
                let _room = self.shared.admit_gap(len)?;
                let bytes = self.fetch(offset, len).await?;
                self.shared.tile_verified(raster, &placement, at, &tile, bytes).map(Some)
            }
        }
    }

    /// Everything about one raster that full validation can say: its index, the chunk blocks against it, and every stored tile against its checksum, each chunk read whole once.
    pub async fn validate_raster(&self, raster: u32) -> Result<(), ReadError> {
        let placement = self.raster_placement(raster).await?;
        let index = self.raster_index(raster).await?;
        for l in 0..index.levels().len() as u32 {
            let mut current: Option<(u32, Arc<DecodedBlock>)> = None;
            for t in index.level_tiles(l).into_iter().flatten().filter(|t| t.is_stored()) {
                let bytes = if t.is_inline() {
                    let tile = IndexError::Tile { level: l, col: t.col, row: t.row };
                    index.inline_bytes(t).ok_or(ReadError::Raster(tile))?.to_vec()
                } else {
                    if current.as_ref().is_none_or(|(c, _)| *c != t.chunk) {
                        let missing = IndexError::Chunk { level: l, chunk: t.chunk };
                        let id = self
                            .shared
                            .core
                            .raster_chunk_block(raster, l, t.chunk)
                            .ok_or(ReadError::Raster(missing))?;
                        current = Some((t.chunk, self.read_block(id).await?));
                    }
                    let chunk = IndexError::Chunk { level: l, chunk: t.chunk };
                    let block = current.as_ref().map(|(_, b)| b).ok_or(ReadError::Raster(chunk.clone()))?;
                    let range = t.offset as usize..t.offset as usize + t.length as usize;
                    block.as_bytes().get(range).ok_or(ReadError::Raster(chunk))?.to_vec()
                };
                self.shared.tile_admitted(&placement, t)?;
                self.shared.tile_verified(raster, &placement, (l, t.col, t.row), t, Bytes::new(bytes))?;
            }
        }
        Ok(())
    }

    /// As [`ContainerReader::validate`].
    pub async fn validate(&self) -> Result<Validated, ReadError> {
        let mut v = Validation::new(&self.shared.core, &self.shared.config.limits, &self.shared.acct)?;
        while let Some(need) = v.next_need() {
            match need {
                Need::Gap { offset, len } => {
                    let _room = self.shared.admit_gap(len)?;
                    let bytes = self.fetch(offset, len).await?;
                    v.feed_gap(offset, &bytes)?;
                }
                Need::Block(id) => {
                    let block = self.read_block(id).await?;
                    v.feed_block(block)?;
                }
            }
        }
        v.finish()
    }
}

/// `docs/READER.md`, rendered from the constants and the rule table.
pub fn render_markdown() -> String {
    crate::engine::render_reader_doc()
}

/// The refusals of this module that are not the parsers' own, for the document.
pub const READER_RULES: &[(&str, &str)] = crate::engine::READER_RULES;
