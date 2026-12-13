//! The checks of the reader, sans IO (issue P4.5).
//!
//! Nothing here reads a file or awaits anything. Each piece says which range it needs next and is fed the
//! bytes that came back, so the blocking reader and the async reader are the same loop around this code
//! and the checks exist exactly once:
//!
//! * [`Opening`] fetches the first 4 KiB (header, and the manifest when it fits), the manifest when it
//!   did not, the block checksum table and the block directory (one request, since the table is right
//!   before the directory), and checks each against the artifact length and the limits before the next
//!   range is asked for. It then negotiates the manifest against what the reader supports (P4.7);
//! * [`Core`] is what opening produces: the checked layout, with the range of a block, the read plan and
//!   the decoding of one block;
//! * [`Validation`] is the whole-file check: the bytes between blocks and every block against the parsers,
//!   the directory and each other;
//! * [`DigestCheck`] hashes the whole file in bounded chunks and compares it with the manifest's digest.

use crate::blocks::AlignedBytes;
use crate::blocks::advanced::{AdvancedView, BlockSlices, CurveView};
use crate::blocks::arena::ArenaError;
use crate::blocks::raster;
use crate::compress::{Codec, decompress_into};
use crate::directory::{BLOCK_ENTRY_FIELDS, BlockEntry, BlockKind, ENTRY_LEN, parse_directory_checked};
use crate::header::Header;
use crate::integrity::{DigestStatus, DigestStream, IntegrityError, block_checksum};
use crate::limits::{Accountant, LimitExceeded, LimitKind, Limits, Reservation};
use crate::manifest::{ByteRange, DirectoryPointer, Manifest};
use crate::negotiate::{Outcome, PartialOpen, ReaderCapabilities, negotiate};
use crate::reader::{BlockId, DecodedBlock, RangeRequest, ReadError, Validated};
use crate::spec::m;
use pvec_capabilities::{Reader, Registry, Version};
use pvec_components::read_streams;
use std::sync::Arc;

/// The first fetch: the most a header may be, which also holds the manifest of any ordinary file.
const PREFIX_LEN: u64 = Header::MAX_LEN as u64;
/// The most bytes of padding one fetch reads during a full validation.
const GAP_CHUNK: u64 = 1 << 20;
/// The most bytes one fetch reads while the artifact digest is verified.
pub(crate) const DIGEST_CHUNK: u64 = 1 << 20;

fn layout<T>(rule: &'static str, detail: impl Into<String>) -> Result<T, ReadError> {
    Err(ReadError::Layout { rule, detail: detail.into() })
}

/// What opening has fetched so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Prefix,
    Manifest,
    /// The checksum table and the directory, in one request: the table is right before the directory.
    Tail,
    /// The checksum table alone, when it is somewhere else.
    Table,
    Directory,
    Done,
}

/// What opening is told: the ceilings, what the reader supports, and whether to require integrity.
pub(crate) struct OpenOptions<'a> {
    pub limits: &'a Limits,
    pub capabilities: &'a ReaderCapabilities,
    pub require_integrity: bool,
}

/// The opening sequence: header prefix, manifest, directory. See the module documentation.
pub(crate) struct Opening {
    limits: Limits,
    capabilities: ReaderCapabilities,
    require_integrity: bool,
    acct: Accountant,
    artifact_len: u64,
    stage: Stage,
    header: Option<Header>,
    manifest: Option<Manifest>,
    directory: Option<ByteRange>,
    table: Option<ByteRange>,
    table_bytes: Vec<u8>,
    entries: Vec<BlockEntry>,
    checksums: Option<Vec<u64>>,
    partial: Option<PartialOpen>,
    held: Option<Reservation>,
}

impl Opening {
    /// Starts an opening of an artifact of `artifact_len` bytes. An artifact over the ceiling is refused
    /// before anything is asked of the source.
    pub fn new(
        artifact_len: u64,
        options: &OpenOptions<'_>,
        acct: &Accountant,
    ) -> Result<Opening, ReadError> {
        options.limits.check(LimitKind::ArtifactBytes, artifact_len)?;
        Ok(Opening {
            limits: *options.limits,
            capabilities: options.capabilities.clone(),
            require_integrity: options.require_integrity,
            acct: acct.clone(),
            artifact_len,
            stage: Stage::Prefix,
            header: None,
            manifest: None,
            directory: None,
            table: None,
            table_bytes: Vec::new(),
            entries: Vec::new(),
            checksums: None,
            partial: None,
            held: None,
        })
    }

    /// The next range to fetch, or `None` when the opening is complete.
    pub fn request(&self) -> Option<(u64, u32)> {
        match self.stage {
            Stage::Prefix => Some((0, self.artifact_len.min(PREFIX_LEN) as u32)),
            Stage::Manifest => {
                let h = self.header.as_ref()?;
                Some((h.manifest_offset, h.manifest_length as u32))
            }
            Stage::Directory => {
                let d = self.directory?;
                Some((d.offset, d.length as u32))
            }
            Stage::Table => {
                let t = self.table?;
                Some((t.offset, t.length as u32))
            }
            Stage::Tail => {
                let (t, d) = (self.table?, self.directory?);
                Some((t.offset, (t.length + d.length) as u32))
            }
            Stage::Done => None,
        }
    }

    /// Takes the bytes of the range [`Opening::request`] named.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), ReadError> {
        self.acct.charge_work(bytes.len() as u64)?;
        match self.stage {
            Stage::Prefix => {
                let _transient = self.acct.reserve(bytes.len() as u64)?;
                let header = Header::parse(bytes, self.artifact_len).map_err(ReadError::Container)?;
                if header.manifest_offset != u64::from(header.header_len) {
                    return layout(
                        "LAYOUT-01",
                        format!(
                            "the manifest starts at {}, not straight after the header",
                            header.manifest_offset
                        ),
                    );
                }
                let end = header.manifest_offset + header.manifest_length;
                if end <= bytes.len() as u64 {
                    let at = header.manifest_offset as usize;
                    self.after_header(header, &bytes[at..end as usize])
                } else {
                    self.stage = Stage::Manifest;
                    self.header = Some(header);
                    Ok(())
                }
            }
            Stage::Manifest => {
                let _transient = self.acct.reserve(bytes.len() as u64)?;
                let header = self.header.take().ok_or_else(internal)?;
                self.after_header(header, bytes)
            }
            Stage::Directory => self.directory_fed(bytes),
            Stage::Table => {
                let _transient = self.acct.reserve(bytes.len() as u64)?;
                self.table_bytes = bytes.to_vec();
                self.stage = Stage::Directory;
                Ok(())
            }
            Stage::Tail => {
                let split = self.table.ok_or_else(internal)?.length as usize;
                if bytes.len() < split {
                    return Err(internal());
                }
                self.table_bytes = bytes[..split].to_vec();
                self.directory_fed(&bytes[split..])
            }
            Stage::Done => Ok(()),
        }
    }

    fn after_header(&mut self, header: Header, manifest_bytes: &[u8]) -> Result<(), ReadError> {
        let manifest =
            Manifest::parse(manifest_bytes, &header, self.artifact_len).map_err(ReadError::Container)?;
        if manifest.directories.len() != 1 || manifest.directories[0].kind != DirectoryPointer::KIND_BLOCK {
            return layout(
                "LAYOUT-03",
                format!("expected one block directory pointer, got {:?}", manifest.directories),
            );
        }
        if manifest.capabilities.windows(2).any(|w| w[0].id >= w[1].id) {
            return layout("LAYOUT-02", "capabilities are not strictly ascending by id");
        }
        let ptr = manifest.directories[0];
        if ptr.offset.checked_add(ptr.length) != Some(self.artifact_len) {
            return layout(
                "LAYOUT-03",
                format!(
                    "the directory ends at {}, the file at {}",
                    ptr.offset.saturating_add(ptr.length),
                    self.artifact_len
                ),
            );
        }
        // the directory is fetched whole, so its size is bounded before it is asked for
        let entries = ptr.length / ENTRY_LEN as u64;
        self.limits.check(LimitKind::Blocks, entries)?;
        if ptr.length > u64::from(u32::MAX) {
            // a range request is 32 bits long, whatever the configured ceiling on blocks says
            return Err(ReadError::Limit(LimitExceeded {
                limit: LimitKind::Blocks,
                declared: entries,
                ceiling: u64::from(u32::MAX) / ENTRY_LEN as u64,
            }));
        }
        if self.require_integrity
            && (manifest.block_checksums.is_none() || manifest.artifact_digest.is_none())
        {
            return Err(ReadError::Integrity(IntegrityError::NotWritten));
        }
        let bad = |reason| Err(ReadError::Integrity(IntegrityError::BadTable { reason }));
        let mut stage = Stage::Directory;
        if let Some(t) = manifest.block_checksums {
            if t.length % 8 != 0 {
                return bad("is not a whole number of 8 byte sums");
            }
            // the table is fetched whole, so it is bounded like the directory
            self.limits.check(LimitKind::Blocks, t.length / 8)?;
            if t.length.saturating_add(ptr.length) > u64::from(u32::MAX) {
                return Err(ReadError::Limit(LimitExceeded {
                    limit: LimitKind::Blocks,
                    declared: t.length / 8,
                    ceiling: u64::from(u32::MAX) / (8 + ENTRY_LEN as u64),
                }));
            }
            match t.offset.checked_add(t.length) {
                Some(end) if end <= ptr.offset => {
                    stage = if end == ptr.offset { Stage::Tail } else { Stage::Table };
                }
                _ => return bad("runs into the directory"),
            }
            self.table = Some(t);
        }
        self.directory = Some(ByteRange { offset: ptr.offset, length: ptr.length });
        self.header = Some(header);
        self.manifest = Some(manifest);
        self.stage = stage;
        Ok(())
    }

    fn directory_fed(&mut self, table: &[u8]) -> Result<(), ReadError> {
        let header = self.header.as_ref().ok_or_else(internal)?;
        let ptr = self.directory.ok_or_else(internal)?;
        let n = table.len() / ENTRY_LEN;
        // the table, the entries parsed from it and the checksums are held for the life of the reader
        let held = self.acct.reserve(
            (table.len() + n * core::mem::size_of::<BlockEntry>() + self.table_bytes.len() * 2) as u64,
        )?;
        check_table(table, self.artifact_len, &self.limits)?;
        let manifest_range = ByteRange { offset: header.manifest_offset, length: header.manifest_length };
        let entries = parse_directory_checked(
            table,
            u64::from(header.header_len),
            self.artifact_len,
            manifest_range,
            ptr,
        )
        .map_err(ReadError::Directory)?;
        if entries.is_empty() {
            return layout("LAYOUT-06", "no blocks");
        }
        let keys: Vec<(u16, u32, u16, u16)> =
            entries.iter().map(|e| (BlockKind::group(e.kind), e.cell, e.kind, e.subtype)).collect();
        if keys.windows(2).any(|w| w[0] >= w[1]) {
            return layout(
                "LAYOUT-04",
                format!(
                    "blocks are not in strictly ascending (kind group, cell, kind, geometry type) order: {keys:?}"
                ),
            );
        }
        let manifest = self.manifest.as_ref().ok_or_else(internal)?;
        if let Some(t) = self.table {
            let bad = |reason| Err(ReadError::Integrity(IntegrityError::BadTable { reason }));
            if t.length != 8 * entries.len() as u64 {
                return bad("is not one 8 byte sum per block");
            }
            let end = t.offset + t.length;
            if entries.iter().any(|e| e.offset < end && t.offset < e.offset + u64::from(e.stored_length)) {
                return bad("overlaps a block");
            }
            let sums: Vec<u64> = self
                .table_bytes
                .chunks_exact(8)
                .map(|c| u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
                .collect();
            self.table_bytes = Vec::new();
            self.checksums = Some(sums);
        }
        // negotiation: what the manifest declares against what this reader supports, from the manifest and
        // the descriptors alone
        match negotiate(manifest, &entries, &self.capabilities) {
            Outcome::Open => {}
            Outcome::OpenDegraded(p) => self.partial = Some(p),
            Outcome::Refuse(r) => return Err(ReadError::Negotiation(r)),
        }
        self.entries = entries;
        self.held = Some(held);
        self.stage = Stage::Done;
        Ok(())
    }

    /// The checked layout.
    pub fn finish(self) -> Result<Core, ReadError> {
        match (self.stage, self.header, self.manifest, self.directory, self.held) {
            (Stage::Done, Some(header), Some(manifest), Some(directory), Some(held)) => {
                let manifest_range =
                    ByteRange { offset: header.manifest_offset, length: header.manifest_length };
                let mut skipped = vec![false; self.entries.len()];
                for b in self.partial.iter().flat_map(|p| p.blocks.iter()) {
                    if let Some(flag) = skipped.get_mut(b.block.0 as usize) {
                        *flag = true;
                    }
                }
                Ok(Core {
                    header,
                    manifest,
                    entries: self.entries,
                    artifact_len: self.artifact_len,
                    directory,
                    manifest_range,
                    limits: self.limits,
                    checksums: self.checksums,
                    partial: self.partial,
                    skipped,
                    chunks: std::sync::OnceLock::new(),
                    _held: held,
                })
            }
            _ => Err(internal()),
        }
    }
}

fn internal() -> ReadError {
    ReadError::Layout { rule: "INTERNAL", detail: "the opening was driven out of order".into() }
}

/// A little-endian integer out of an entry. A field that is not there reads as the largest value, so a
/// limit check that cannot see its field refuses and never passes.
fn le(bytes: &[u8], at: usize, size: usize) -> u64 {
    bytes.get(at..at + size).map_or(u64::MAX, |b| b.iter().rev().fold(0u64, |a, x| (a << 8) | u64::from(*x)))
}

/// The limits, applied to the raw entries before anything is parsed or sized from them. A refusal here
/// is a refusal of what the file *declares*: nothing has been fetched or reserved for it.
fn check_table(table: &[u8], artifact_len: u64, limits: &Limits) -> Result<(), ReadError> {
    let at = |name: &str| {
        let f = BLOCK_ENTRY_FIELDS.iter().find(|f| f.name == name);
        // a field that is missing from the table puts its reads out of range, where they refuse
        f.map_or((usize::MAX / 2, 8), |f| (f.offset, f.size))
    };
    let (offset, stored, decoded) = (at("offset"), at("stored_length"), at("uncompressed_length"));
    let (count, kind) = (at("count"), at("kind"));
    let mut entities = 0u64;
    for entry in table.chunks_exact(ENTRY_LEN) {
        let (o, s, d) =
            (le(entry, offset.0, offset.1), le(entry, stored.0, stored.1), le(entry, decoded.0, decoded.1));
        // a declared expansion is judged before anything else, so a bomb is refused for its ratio
        let ceiling = s.saturating_mul(u64::from(limits.max_expansion_ratio));
        if d > ceiling {
            return Err(ReadError::Limit(LimitExceeded {
                limit: LimitKind::ExpansionRatio,
                declared: d,
                ceiling,
            }));
        }
        limits.check(LimitKind::BlockBytes, s)?;
        limits.check(LimitKind::BlockBytes, d)?;
        match o.checked_add(s) {
            Some(end) if end <= artifact_len => {}
            end => {
                return Err(ReadError::Limit(LimitExceeded {
                    limit: LimitKind::Extent,
                    declared: end.unwrap_or(u64::MAX),
                    ceiling: artifact_len,
                }));
            }
        }
        let k = le(entry, kind.0, kind.1);
        if k == u64::from(BlockKind::Hot.id()) || k == u64::from(BlockKind::Records.id()) {
            let c = le(entry, count.0, count.1);
            limits.check(LimitKind::EntitiesPerBlock, c)?;
            entities = entities.saturating_add(c);
        }
    }
    limits.check(LimitKind::EntitiesPerArtifact, entities)?;
    Ok(())
}

/// The checked layout of an artifact.
pub(crate) struct Core {
    pub header: Header,
    pub manifest: Manifest,
    pub entries: Vec<BlockEntry>,
    pub artifact_len: u64,
    pub directory: ByteRange,
    pub manifest_range: ByteRange,
    pub limits: Limits,
    /// One XXH3-64 per block, when the file has a checksum table.
    pub checksums: Option<Vec<u64>>,
    /// What negotiation left out, when it left anything out.
    pub partial: Option<PartialOpen>,
    skipped: Vec<bool>,
    /// The advanced chunks, worked out by the first call that asks (a pass over the directory).
    chunks: std::sync::OnceLock<Vec<[BlockId; 6]>>,
    _held: Reservation,
}

impl Core {
    /// The directory entry of a block.
    pub fn entry(&self, id: BlockId) -> Result<&BlockEntry, ReadError> {
        self.entries.get(id.0 as usize).ok_or(ReadError::NoSuchBlock { id: id.0, blocks: self.entries.len() })
    }

    /// Whether negotiation skipped the block: it is never fetched, checksummed, decoded or parsed.
    pub fn is_skipped(&self, id: BlockId) -> bool {
        self.skipped.get(id.0 as usize).copied().unwrap_or(false)
    }

    /// The entry of a block that may be read: a block that was skipped is an error, before anything is
    /// charged or requested for it.
    pub fn check_readable(&self, id: BlockId) -> Result<&BlockEntry, ReadError> {
        let entry = self.entry(id)?;
        if self.is_skipped(id) {
            return Err(ReadError::Skipped { id: id.0 });
        }
        Ok(entry)
    }

    /// Where a block is stored.
    pub fn range_of(&self, id: BlockId) -> Result<(u64, u32), ReadError> {
        self.entry(id).map(|e| (e.offset, e.stored_length))
    }

    /// The stored bytes of block `id` out of the bytes of a request that started at `request_offset`.
    pub fn slice_of<'a>(
        &self,
        id: BlockId,
        request_offset: u64,
        bytes: &'a [u8],
    ) -> Result<&'a [u8], ReadError> {
        let e = self.entry(id)?;
        let start = e.offset.checked_sub(request_offset).and_then(|s| usize::try_from(s).ok());
        let end = start.and_then(|s| s.checked_add(e.stored_length as usize));
        match (start, end) {
            (Some(s), Some(e)) if e <= bytes.len() => Ok(&bytes[s..e]),
            _ => Err(ReadError::Source(crate::source::SourceError::OutOfRange {
                offset: e.offset,
                len: u64::from(e.stored_length),
                source_len: request_offset + bytes.len() as u64,
            })),
        }
    }

    /// The requests that fetch `ids`. Blocks whose gap is at most `gap` bytes share a request while the
    /// request stays within `max` bytes; one block longer than `max` is a request of its own.
    pub fn plan(&self, ids: &[BlockId], gap: u32, max: u32) -> Result<Vec<RangeRequest>, ReadError> {
        let mut wanted: Vec<BlockId> = ids.to_vec();
        for id in &wanted {
            self.entry(*id)?;
        }
        // a skipped block is never fetched, so it is not in the plan
        wanted.retain(|id| !self.is_skipped(*id));
        // the directory is in file order, so the id order is the offset order
        wanted.sort_unstable();
        wanted.dedup();
        let mut out: Vec<RangeRequest> = Vec::new();
        let mut current: Option<(u64, u64, Vec<BlockId>)> = None;
        for id in wanted {
            let e = self.entry(id)?;
            let (start, end) = (e.offset, e.offset + u64::from(e.stored_length));
            current = match current.take() {
                Some((cs, ce, mut blocks))
                    if start.saturating_sub(ce) <= u64::from(gap)
                        && end - cs <= u64::from(max)
                        && !self.skipped_between(blocks.last().copied(), id) =>
                {
                    blocks.push(id);
                    Some((cs, ce.max(end), blocks))
                }
                Some(done) => {
                    out.push(request(done));
                    Some((start, end, vec![id]))
                }
                None => Some((start, end, vec![id])),
            };
        }
        out.extend(current.map(request));
        Ok(out)
    }

    /// Whether a skipped block lies between two blocks of a plan, which a coalesced request would read.
    fn skipped_between(&self, previous: Option<BlockId>, next: BlockId) -> bool {
        let from = previous.map_or(next.0, |p| p.0 + 1) as usize;
        (from..next.0 as usize).any(|i| self.skipped.get(i).copied().unwrap_or(false))
    }

    /// The room a block needs while it is fetched and decoded, beyond the decoded block itself: its
    /// stored bytes, and for a compressed block the buffer the decoder writes into before the bytes are
    /// copied into aligned memory.
    pub fn in_flight(&self, entry: &BlockEntry) -> u64 {
        // the deflate decoder grows its buffer by doubling, so it can hold half again the declared length
        let declared = u64::from(entry.uncompressed_length);
        let packed = if entry.codec == Codec::None.id() { 0 } else { declared + declared / 2 };
        u64::from(entry.stored_length) + packed
    }

    /// Decodes the stored bytes of block `id` into aligned memory held against `reservation`.
    ///
    /// The order is the point: the bytes are checked against their checksum first, so a corrupt block
    /// never reaches the decompressor, and the decompressor is given the declared length and stops there,
    /// so what comes out is never parsed before it is known to be the length the directory said.
    ///
    /// A compressed block is decompressed into `scratch`, which the caller keeps between decodes, and then
    /// copied into aligned storage. `recycled` is storage the reader offers for that copy; it is taken when
    /// used and left in place when the decode fails, so the caller can pool it again.
    ///
    /// Next to the block it returns what it did to get it: the bytes it copied into aligned storage after
    /// the codec ran, and the buffers it allocated (`scratch`, when it had to grow, and the aligned
    /// storage, when `recycled` was not big enough). They are read off the buffers themselves, for `ReadStats`.
    pub fn decode(
        &self,
        id: BlockId,
        stored: &[u8],
        reservation: Reservation,
        recycled: &mut Option<AlignedBytes>,
        scratch: &mut Vec<u8>,
    ) -> Result<(DecodedBlock, u64, u64), ReadError> {
        let entry = *self.check_readable(id)?;
        if stored.len() as u64 != u64::from(entry.stored_length) {
            return Err(ReadError::Source(crate::source::SourceError::Short {
                wanted: u64::from(entry.stored_length),
                got: stored.len() as u64,
            }));
        }
        if let Some(sums) = &self.checksums {
            let expected = sums.get(id.0 as usize).copied().ok_or_else(internal)?;
            let found = block_checksum(stored);
            if expected != found {
                return Err(ReadError::Integrity(IntegrityError::BlockChecksum {
                    block: id.0,
                    expected,
                    found,
                }));
            }
        }
        let codec = Codec::from_id(entry.codec).ok_or_else(internal)?;
        let mut buffers = 0;
        let decoded: &[u8] = if codec == Codec::None {
            stored
        } else {
            let declared = entry.uncompressed_length as usize;
            scratch.clear();
            buffers += u64::from(scratch.capacity() < declared);
            scratch.resize(declared, 0);
            decompress_into(codec, stored, scratch).map_err(ReadError::Codec)?;
            scratch
        };
        buffers += u64::from(!recycled.as_ref().is_some_and(|r| r.fits(decoded.len())));
        let bytes = AlignedBytes::from_bytes_in(decoded, recycled.take());
        if let Err(e) = precheck_counts(&entry, bytes.as_bytes(), &self.limits) {
            *recycled = Some(bytes);
            return Err(e);
        }
        Ok((DecodedBlock::new(id, entry, bytes, reservation), decoded.len() as u64, buffers))
    }

    /// The block of kind `kind` in cell `cell` with subtype `subtype`, by the canonical order of the directory
    /// (LAYOUT-04 makes the key unique, so a search finds the one or none).
    fn find_block(&self, kind: u16, cell: u32, subtype: u16) -> Option<BlockId> {
        let key = (BlockKind::group(kind), cell, kind, subtype);
        let at =
            self.entries.partition_point(|e| (BlockKind::group(e.kind), e.cell, e.kind, e.subtype) < key);
        let hit =
            self.entries.get(at).filter(|e| (BlockKind::group(e.kind), e.cell, e.kind, e.subtype) == key);
        hit.map(|_| BlockId(at as u32))
    }

    /// The raster index block (kind 9) of `raster`, when the directory has one.
    pub fn raster_index_block(&self, raster: u32) -> Option<BlockId> {
        self.find_block(raster::KIND_INDEX, raster, 0)
    }

    /// The tile block (kind 10) of chunk `chunk` of level `level` of `raster`, when the directory has one.
    pub fn raster_chunk_block(&self, raster: u32, level: u32, chunk: u32) -> Option<BlockId> {
        self.find_block(raster::KIND_TILES, raster, raster::subtype(level, chunk)?)
    }

    /// The rasters the directory names, by any kind 9 or kind 10 block, ascending.
    pub fn raster_ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self
            .entries
            .iter()
            .filter(|e| e.kind == raster::KIND_INDEX || e.kind == raster::KIND_TILES)
            .map(|e| e.cell)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// `RASTER-06` and the lengths of `RASTER-02` for one raster, from the directory and its parsed index: the
    /// index block's count is the tiles stored, every kind 10 block of the raster is a chunk of a level the
    /// index has, stored as it is and holding the tiles the index says, and every chunk the index names has
    /// its block with exactly the bytes of its tiles. A raster that fails is refused and the file is not.
    pub fn check_raster_blocks(
        &self,
        raster: u32,
        index: &raster::RasterIndex,
    ) -> Result<(), raster::IndexError> {
        use raster::IndexError;
        let bad = |subtype| IndexError::Block { raster, subtype };
        // the index block: its count is the tiles stored, and it is stored as it is
        let index_entry = self.raster_index_block(raster).and_then(|id| self.entries.get(id.0 as usize));
        if index_entry.is_none_or(|e| e.count != index.stored() || e.codec != crate::directory::CODEC_NONE) {
            return Err(bad(0));
        }
        // what each chunk of each level holds, in one pass over the tile table
        let stats: Vec<Vec<(u32, u64)>> =
            (0..index.levels().len() as u32).map(|l| index.chunk_stats(l)).collect();
        let key = (BlockKind::group(raster::KIND_TILES), raster);
        let from = self.entries.partition_point(|e| (BlockKind::group(e.kind), e.cell) < key);
        for e in self.entries[from..].iter().take_while(|e| (BlockKind::group(e.kind), e.cell) == key) {
            let (level, chunk) = (
                usize::from(e.subtype) / raster::CHUNKS_PER_LEVEL as usize,
                usize::from(e.subtype) % raster::CHUNKS_PER_LEVEL as usize,
            );
            let Some(&(count, _)) = stats.get(level).and_then(|s| s.get(chunk)) else {
                return Err(bad(e.subtype));
            };
            if e.codec != crate::directory::CODEC_NONE || e.count != count {
                return Err(bad(e.subtype));
            }
        }
        index.check_chunks(|level, chunk| {
            self.raster_chunk_block(raster, level, chunk)
                .and_then(|id| self.entries.get(id.0 as usize))
                .map(|e| e.stored_length)
        })
    }

    /// The chunks of the advanced curves, in ascending cell order: each is the record block and the five
    /// arenas that share its cell, in subtype order. Empty when the file has none. A chunk with a block
    /// missing, two record blocks in one cell, or an arena in a cell with no record block is refused.
    pub fn advanced_chunks(&self) -> Result<&[[BlockId; 6]], ReadError> {
        if let Some(done) = self.chunks.get() {
            return Ok(done);
        }
        let built = self.build_advanced_chunks()?;
        Ok(self.chunks.get_or_init(|| built))
    }

    fn build_advanced_chunks(&self) -> Result<Vec<[BlockId; 6]>, ReadError> {
        let mut records: Vec<(u32, usize)> = Vec::new();
        for (i, e) in self.entries.iter().enumerate() {
            if e.block_kind() == Some(BlockKind::Records) {
                records.push((e.cell, i));
            }
        }
        records.sort_unstable();
        if let Some(w) = records.windows(2).find(|w| w[0].0 == w[1].0) {
            return layout("CONSIST-04", format!("two record blocks in cell {}", w[0].0));
        }
        let mut arena_at: std::collections::HashMap<(u32, u16), usize> = std::collections::HashMap::new();
        let mut arena_count = 0usize;
        for (i, e) in self.entries.iter().enumerate() {
            if e.block_kind() == Some(BlockKind::Arena) {
                arena_count += 1;
                arena_at.insert((e.cell, e.subtype), i);
            }
        }
        let mut out = Vec::with_capacity(records.len());
        for (cell, at) in &records {
            let mut six = [BlockId(*at as u32); 6];
            for subtype in 1..=5u16 {
                match arena_at.get(&(*cell, subtype)) {
                    Some(i) => six[subtype as usize] = BlockId(*i as u32),
                    None => return layout("CONSIST-04", format!("no block 2/{subtype} in cell {cell}")),
                }
            }
            out.push(six);
        }
        if arena_count != 5 * out.len() {
            return layout("CONSIST-04", "an arena is in a cell with no record block, or twice in one");
        }
        Ok(out)
    }
}

fn request((start, end, blocks): (u64, u64, Vec<BlockId>)) -> RangeRequest {
    RangeRequest { offset: start, len: (end - start) as u32, blocks }
}

/// Holds the entity count a block declares in its own header to the ceiling before the block is parsed,
/// so a count of 2^32 - 1 is refused as a limit whatever the parser would have said. The directory's
/// own count was held to it when the file was opened.
fn precheck_counts(entry: &BlockEntry, bytes: &[u8], limits: &Limits) -> Result<(), ReadError> {
    let magic: Option<&[u8; 4]> = match entry.block_kind() {
        Some(BlockKind::Hot) => Some(b"PVH1"),
        Some(BlockKind::Records) => Some(b"PVR1"),
        Some(BlockKind::Arena) => Some(b"PVA1"),
        _ => None,
    };
    if let Some(magic) = magic {
        if bytes.len() >= 12 && &bytes[..4] == magic {
            limits.check(LimitKind::EntitiesPerBlock, le(bytes, 8, 4))?;
        }
    }
    Ok(())
}

/// Holds the nesting of the composites to `max_depth` before any segment is resolved. A chain over the
/// ceiling is a limit; a composite that leads back to itself has no depth and stays a cycle.
pub(crate) fn check_nesting(view: &AdvancedView<'_>, max_depth: usize) -> Result<(), ReadError> {
    match view.check_nesting_within(max_depth) {
        Ok(()) => Ok(()),
        Err(ArenaError::NestingTooDeep { .. }) => Err(ReadError::Limit(LimitExceeded {
            limit: LimitKind::NestingDepth,
            declared: max_depth as u64 + 1,
            ceiling: max_depth as u64,
        })),
        Err(e) => Err(ReadError::Arena(e)),
    }
}

/// The curve at `index`, after the counts its offset-table entries declare were held to the limits.
pub(crate) fn checked_curve<'a>(
    view: &AdvancedView<'a>,
    limits: &Limits,
    index: usize,
) -> Result<CurveView<'a>, ReadError> {
    if let Some((knots, control_points)) = view.declared_counts(index).map_err(ReadError::Arena)? {
        limits.check(LimitKind::ControlPoints, u64::from(control_points))?;
        limits.check(LimitKind::Knots, u64::from(knots))?;
    }
    view.curve(index).map_err(ReadError::Arena)
}

/// What a full validation needs next.
#[derive(Clone, Copy)]
pub(crate) enum Need {
    /// Padding between blocks: `len` bytes at `offset`, which must be zero.
    Gap { offset: u64, len: u32 },
    /// A block, to be read and decoded.
    Block(BlockId),
}

/// The whole-file check, driven by what it asks for. Padding comes first, then every block in file order.
pub(crate) struct Validation<'a> {
    core: &'a Core,
    limits: Limits,
    needs: Vec<Need>,
    next: usize,
    ids: Vec<u32>,
    _ids_reservation: Reservation,
    _needs_reservation: Reservation,
    expected_entities: u64,
    entities: u64,
    advanced: Vec<Arc<DecodedBlock>>,
    streams: Vec<u32>,
}

impl<'a> Validation<'a> {
    pub fn new(core: &'a Core, limits: &Limits, acct: &Accountant) -> Result<Validation<'a>, ReadError> {
        // every byte between the manifest, the blocks and the directory
        let mut needs: Vec<Need> = Vec::new();
        let mut at = core.manifest_range.offset + core.manifest_range.length;
        for e in &core.entries {
            if e.offset < at {
                return layout(
                    "LAYOUT-07",
                    format!("the block at {} overlaps what comes before it", e.offset),
                );
            }
            push_gap(&mut needs, at, e.offset);
            at = e.offset + u64::from(e.stored_length);
        }
        // the checksum table is the one thing between the last block and the directory, and it is checked
        // by what it is (the integrity rules), not by being zero
        if let Some(t) = core.manifest.block_checksums {
            if t.offset < at || t.offset + t.length > core.directory.offset {
                return layout("LAYOUT-07", "the checksum table is not between the blocks and the directory");
            }
            push_gap(&mut needs, at, t.offset);
            at = t.offset + t.length;
        }
        if at > core.directory.offset {
            return layout("LAYOUT-07", "the blocks run into the directory");
        }
        push_gap(&mut needs, at, core.directory.offset);
        // a block that was skipped is never read, so it is not asked for and its entities are not expected
        let live = |i: usize| !core.is_skipped(BlockId(i as u32));
        needs.extend((0..core.entries.len()).filter(|i| live(*i)).map(|i| Need::Block(BlockId(i as u32))));
        let expected_entities: u64 = core
            .entries
            .iter()
            .enumerate()
            .filter(|(i, e)| live(*i) && matches!(e.block_kind(), Some(BlockKind::Hot | BlockKind::Records)))
            .map(|(_, e)| u64::from(e.count))
            .sum();
        limits.check(LimitKind::EntitiesPerArtifact, expected_entities)?;
        // one id per entity, held until the identities have been compared
        let reservation = acct.reserve(4 * expected_entities)?;
        let needs_reservation = acct.reserve((needs.len() * core::mem::size_of::<Need>()) as u64)?;
        Ok(Validation {
            core,
            limits: *limits,
            needs,
            next: 0,
            ids: Vec::new(),
            _ids_reservation: reservation,
            _needs_reservation: needs_reservation,
            expected_entities,
            entities: 0,
            advanced: Vec::new(),
            streams: Vec::new(),
        })
    }

    pub fn next_need(&mut self) -> Option<Need> {
        let need = self.needs.get(self.next).copied();
        self.next += 1;
        need
    }

    pub fn feed_gap(&mut self, offset: u64, bytes: &[u8]) -> Result<(), ReadError> {
        if bytes.iter().any(|b| *b != 0) {
            return layout("LAYOUT-08", format!("non-zero padding in the bytes at {offset}"));
        }
        Ok(())
    }

    pub fn feed_block(&mut self, block: Arc<DecodedBlock>) -> Result<(), ReadError> {
        let entry = *block.entry();
        match entry.block_kind() {
            Some(BlockKind::Hot) => {
                let view = block.hot()?;
                if view.kind().id() != entry.subtype || view.len() != entry.count as usize {
                    return layout("CONSIST-01", "the directory entry disagrees with the hot block");
                }
                self.entities += view.len() as u64;
                self.ids.extend_from_slice(view.entity_ids());
            }
            Some(BlockKind::Records) | Some(BlockKind::Arena) => {
                self.advanced.push(block);
            }
            Some(BlockKind::Components) => {
                let reader = Reader { version: Version::new(1, 0, 0), implemented: Vec::new() };
                let opened =
                    read_streams(block.as_bytes(), &Registry::v1(), &reader).map_err(ReadError::Stream)?;
                self.streams = opened.skipped.iter().map(|s| s.capability.get()).collect();
                self.streams.sort_unstable();
            }
            // the layout of the spatial directory is `pvec-stream`'s; here it has been fetched, verified
            // against its checksum and decoded, which is all the container knows how to check
            Some(BlockKind::SpatialDirectory | BlockKind::CellRefs | BlockKind::Tier0) => {}
            // likewise the straddler lists: `pvec-stream` checks them against this directory when they are opened
            Some(BlockKind::Straddlers) => {}
            // a block of a kind nobody knows is skipped when the file is opened and never fed here; one of a
            // kind a capability owns that this reader implements was handed over, and its payload is the
            // capability's to parse
            None if crate::negotiate::CAPABILITY_OWNED_KINDS.iter().any(|(k, _, _)| *k == entry.kind) => {}
            None => return Err(internal()),
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<Validated, ReadError> {
        if !self.advanced.is_empty() {
            for ids in self.core.advanced_chunks()?.iter().copied() {
                let mut six: Vec<Arc<DecodedBlock>> = Vec::with_capacity(6);
                for id in ids {
                    let b = self.advanced.iter().find(|b| b.id() == id).ok_or_else(internal)?;
                    six.push(Arc::clone(b));
                }
                let slices = BlockSlices {
                    records: six[0].as_bytes(),
                    knots: six[1].as_bytes(),
                    weights: six[2].as_bytes(),
                    control_points: six[3].as_bytes(),
                    segments: six[4].as_bytes(),
                    trims: six[5].as_bytes(),
                };
                let view = AdvancedView::parse(slices).map_err(ReadError::Arena)?;
                check_nesting(&view, self.limits.max_nesting_depth as usize)?;
                if view.len() != six[0].entry().count as usize {
                    return layout("CONSIST-02", "record count differs from the directory");
                }
                for i in 0..view.len() {
                    let rec = view.record(i).ok_or_else(|| {
                        ReadError::Arena(ArenaError::EntryOutOfRange {
                            index: i as u32,
                            entries: view.len() as u32,
                        })
                    })?;
                    checked_curve(&view, &self.limits, i)?;
                    self.ids.push(rec.id);
                }
                self.entities += view.len() as u64;
            }
        }
        if self.entities != self.expected_entities {
            return layout("CONSIST-02", "the entities found differ from the directory's counts");
        }
        let mut ids = core::mem::take(&mut self.ids);
        ids.sort_unstable();
        if let Some(w) = ids.windows(2).find(|w| w[0] == w[1]) {
            return layout("CONSIST-03", format!("entity {} is in two blocks", w[0]));
        }
        Ok(Validated {
            blocks: self.core.entries.len(),
            entities: self.entities,
            stream_capabilities: self.streams,
            skipped: (0..self.core.entries.len())
                .map(|i| BlockId(i as u32))
                .filter(|id| self.core.is_skipped(*id))
                .collect(),
        })
    }
}

/// The artifact digest being verified: the whole file in chunks, with the digest's own bytes read as zero.
pub(crate) struct DigestCheck {
    stream: DigestStream,
    at: u64,
    total: u64,
    expected: Option<[u8; 32]>,
}

impl DigestCheck {
    pub fn new(core: &Core) -> DigestCheck {
        let field = core.header.manifest_offset + m::ARTIFACT_DIGEST as u64;
        DigestCheck {
            stream: DigestStream::new(field),
            at: 0,
            total: core.artifact_len,
            expected: core.manifest.artifact_digest,
        }
    }

    /// The next chunk to fetch, or `None` when the whole file has been read or there is no digest.
    pub fn request(&self) -> Option<(u64, u32)> {
        if self.expected.is_none() || self.at >= self.total {
            return None;
        }
        Some((self.at, (self.total - self.at).min(DIGEST_CHUNK) as u32))
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.stream.update(bytes);
        self.at += bytes.len() as u64;
    }

    pub fn finish(self) -> Result<DigestStatus, ReadError> {
        match self.expected {
            None => Ok(DigestStatus::NotWritten),
            Some(expected) => {
                let found = self.stream.finalize();
                if found == expected {
                    Ok(DigestStatus::Verified)
                } else {
                    Err(ReadError::Integrity(IntegrityError::ArtifactDigest { expected, found }))
                }
            }
        }
    }
}

fn push_gap(needs: &mut Vec<Need>, from: u64, to: u64) {
    let mut at = from;
    while at < to {
        let len = (to - at).min(GAP_CHUNK);
        needs.push(Need::Gap { offset: at, len: len as u32 });
        at += len;
    }
}

/// The refusals that are the reader's own and not a parser's, for the document.
pub(crate) const READER_RULES: &[(&str, &str)] = &[
    ("LAYOUT-01", "the manifest does not start straight after the header"),
    ("LAYOUT-02", "the capabilities are not strictly ascending by id"),
    (
        "LAYOUT-03",
        "the manifest does not hold exactly one block directory pointer, or the directory does not end the file (bytes after it are refused)",
    ),
    (
        "LAYOUT-04",
        "the blocks are not in strictly ascending (kind group, cell, kind, geometry type) order, where a record block and an arena are one group",
    ),
    ("LAYOUT-06", "the directory has no blocks"),
    (
        "LAYOUT-07",
        "a block overlaps what comes before it, or the blocks run into the directory (the parsers refuse every file that could reach this; it is kept so that removing their checks does not remove it)",
    ),
    ("LAYOUT-08", "a byte between the manifest, the blocks and the directory is not zero"),
    (
        "CONSIST-01",
        "a directory entry disagrees with the hot block it describes (geometry type or entity count)",
    ),
    (
        "CONSIST-02",
        "the record count of the directory differs from the record block, or the entities found differ from the directory's counts",
    ),
    ("CONSIST-03", "an entity id is in two blocks"),
    ("CONSIST-04", "some of the six advanced blocks are present and some are not"),
    (
        "SKIPPED",
        "a block that was skipped when the file was opened (an optional block of a kind, a codec or a capability this reader does not support) was asked for; it is never fetched, but `read_stored` returns its bytes for a tool that carries it as it is",
    ),
    ("SOURCE", "the source failed, or answered with another number of bytes than were asked for"),
    ("BLOCK-ID", "a block id that is not in the directory"),
    ("LIMITS", "the configured limits ask for more than the format allows"),
];

/// `docs/READER.md`.
pub(crate) fn render_reader_doc() -> String {
    let mut s = String::new();
    s.push_str(
        "# The reader\n\n\
This file is generated from `crates/pvec-container/src/reader.rs` and `engine.rs`. I do not edit it by hand: a test \
regenerates it and fails if the committed file differs by a single byte. To change it I change the \
constants and run `PVEC_BLESS_READER=1 cargo test -p pvec-container --test reader_doc`.\n\n\
A `.pvec` file arrives from object storage over HTTP ranges and from a browser cache, and it may be hostile. \
One reader serves a local file, memory a caller has mapped, a positional-read interface and async HTTP ranges, and \
it never panics on what it is given: a refusal is a `ReadError` that names its rule. The limits it enforces are in \
[SECURITY_LIMITS.md](SECURITY_LIMITS.md); the layout it reads is [CONTAINER.md](CONTAINER.md).\n\n\
## The checks exist once\n\n\
`engine.rs` holds every check and does no IO. Each piece says which range it needs next and is fed the bytes that \
came back, so `ContainerReader` (blocking) and `AsyncContainerReader` (async) are the same loop around the same \
code. The tests drive both through one shared body and compare what they return, request by request.\n\n\
## Opening a file\n\n\
Three ranges at most are needed to read one block: the first 4 KiB, which holds the header and, in every file the \
writer produces, the manifest; the block directory, which ends the file; and the block. A manifest that does not fit \
the first 4 KiB is one more request. Each range is checked before the next is asked for: the header against the \
artifact length, the manifest against the header, the directory pointer against the manifest, the limits before the \
directory is fetched, and every raw directory entry (extent, expansion ratio, block size, entity count) before the \
table is parsed or any block is fetched.\n\n\
A source that answers with another number of bytes than were asked for is an error and is never decoded, whatever \
its own contract says. A `206` response is the only HTTP answer accepted, and its body must be the bytes asked for.\n\n\
A file can be rewritten while a reader holds its directory (a re-calibration replaces the last block, and an \
upload replaces the object at the same URL). `HttpRangeSource` keeps the first strong validator a response \
carries (its `ETag`, or its `Last-Modified` when it has no `ETag` at all, as the transport reports them \
through `HttpTransport::fetch_if_range`) and sends it as `If-Range` with every later range. A server answers a \
changed object with a `200`, which is `SourceError::Changed`; so is a `206` under another validator, from a \
server that ignores `If-Range`, and a `Content-Range` total other than the length the source was opened with. \
Nothing from the new object reaches the decoder, and the caller reopens. A weak `ETag` is never sent, because \
`If-Range` takes a strong validator only (RFC 9110 13.1.5). A transport that implements only `fetch` keeps the \
old behaviour and gets no change check beyond the `Content-Range` total, and a host behind \
`PvecReader::open_ranges` does the same on its side of the callback. The validator comes from the first range, \
not from the `HEAD` that gave the length, so a rewrite at the same length between the two goes unseen; a \
caller that cares opens straight after its `HEAD`, or checks the first range's `ETag` against it.\n\n\
## The read plan\n\n\
`plan(&[BlockId])` returns the requests that fetch the blocks, in file order, each with the blocks it covers. Two \
blocks whose gap is at most `gap_threshold` (64 KiB by default) are one request, the gap read and thrown away, so \
two blocks 512 bytes apart are fetched together and two blocks 8 MiB apart are not. A request never spans more than \
`max_request_bytes` (16 MiB by default) unless one block is longer than that, which is then a request of its own. \
`read_blocks` fetches through the plan and returns the blocks in the order asked for.\n\n\
## The cache\n\n\
Decoded blocks are cached by `BlockId` under a byte budget the caller supplies (`cache_bytes`, 64 MiB by default; \
zero turns it off). The policy is least recently used first out, each entry costing its decoded length, and a block \
larger than the whole budget is not kept. Dropping an entry drops the cache's reference only: the bytes go back to \
the allocation accountant when the last holder of the block lets go. When a new block would pass the allocation \
budget the cache gives up its least recently used blocks that nobody else holds, one at a time, until the block \
fits, and the read is refused when there are none left to give: evicting a block a caller still holds frees nothing.\n\n\
## Memory\n\n\
Every buffer is reserved with the accountant before it is made, the stored bytes of a block while it is fetched \
and its decoded bytes for as long as it lives, so the allocation budget is the sum of what is live. The prefix, \
the directory and the padding a validation reads are charged too, and so is the work: every byte fetched or decoded \
counts against `max_decode_work`. The size a file *declares* is never what is requested: a block of a declared \
4 GiB is refused from its directory entry, before a byte of it is fetched.\n\n\
## Validation\n\n\
`validate()` reads everything except what was skipped and holds the file to the canonical layout the writer produces (the artifact digest is checked by `verify_artifact_digest`, which is separate): the bytes between \
blocks are zero, every block parses, the directory and the blocks agree, identities are unique, and composites \
are acyclic and shallow enough. It streams: blocks are decoded one at a time, padding is read a megabyte at a time, \
and everything it keeps (one id per entity to compare identities, the list of what to fetch, the advanced blocks until \
the curves have been checked) is reserved with the accountant like the blocks are.\n\n\
## Rules\n\n\
A refusal carries the rule of the parser that made it (`DIR-nn`, `HOT-nn`, `ARN-nn`, `STREAM-nn`, or the name of the \
`ContainerError` variant), the rule of a limit (`LIMIT-nn`, see SECURITY_LIMITS.md), a codec, integrity or negotiation rule \
(`CODEC-nn`, `INTEGRITY-nn`, `NEGOTIATE-nn`, all in chapters 4 and 5 of CONTAINER.md), or one of these:\n\n\
| rule | meaning |\n|---|---|\n",
    );
    for (rule, meaning) in READER_RULES {
        s.push_str(&format!("| {rule} | {meaning} |\n"));
    }
    s.push_str(
        "\nThe reference reader in `pvec-testkit` also has `LAYOUT-05`, a range that lies outside the file. This reader \
never reaches it, because every extent is held to the artifact length first (`LIMIT-12`).\n\n\
## The extent of a drawing with rasters\n\n\
The extent a reader reports for fit-to-view is the box of the entities grown by the footprint of each raster's `visible_box` in source space (`pvec_stream::reported_extent`, ADR 0018). The spatial directory's root box stays a union of entities: a raster is in no leaf, and its tiles are found through its own index block (`docs/STREAMING.md`, chapter 6), not through the directory.\n\n\
## Float rule FR-LIBM\n\nTessellating a circle, an ellipse or a trimmed conic places points with the target's `sin_cos`. The last bit of a libm sine or cosine belongs to that libm, so the vertices of these four kinds can differ in the last bit between native (glibc) and wasm32-wasip1, and the digests in `crates/pvec-facade/tests/issue_e23_golden.rs` differ with them. That is the one allowed difference between targets, it is the list `EXPLAINED` in `crates/pvec-wasm/tests/issue_e44_parity.rs`, and every other kind (lines, polylines, splines, composites, the picking and decoding results) must match bit for bit. The writer is not affected: it calls no libm function (CONTAINER.md, WRT-08), so stored files are the same bytes on every target. Removing the rule would take a deterministic sine and cosine written with `+ - * /`, like `detmath::atan2`; that is a separate decision, because it moves every golden digest of the four kinds.\n\n\
## Not here\n\n\
There is no memory-mapped source: a file cannot be mapped from safe Rust, and the only exception the workspace allows is the \
confined casts in `blocks/aligned.rs`. A caller that maps a file passes the slice to `MemorySource` and gets the same \
checks. The file sources are in the `pvec-sources` crate, because `pvec-container` is an API crate and opens no file. \
Compression, the block checksums and the artifact digest are in chapter 4.7 of CONTAINER.md, and skipping what the reader does not support is chapter 5.\n",
    );
    s
}
