//! Stable entity ids (issue 347, E3.8, EPIC E): an id that survives a recompile of the same source.
//!
//! [`EntityId`] stays a dense file-local u32. The stable id is a second, cold thing beside it, held in capability 30:
//! one header block (kind 13, read the first time identity is asked for) and, from the second revision of a lineage on,
//! id pages (kind 14, one per [`IDS_PER_PAGE`] entities, in `EntityId` order). The first revision writes the header and nothing
//! else: its ids are allocated in `EntityId` order from zero, so the stable id of an entity is its `EntityId`.
//!
//! The next compile needs the keys and content digests, which no reader does, so they live in the id map: a small sorted
//! byte string the producer keeps beside the artifact and the header names by its SHA-256. [`carry`] joins the keys of
//! a compile with the previous map and hands out ids: a key that is in the map keeps its id, one that is not gets
//! `next_id`, in ascending `EntityId` order, and an id below `next_id` that no live entity holds is retired by definition,
//! so a retired id is never handed out again. The rules and layouts are `docs/IDENTITY.md`.

use crate::compress::{Codec, compress};
use crate::integrity::sha256;
use crate::writer::RawBlock;
use pvec_capabilities::CapabilityId;
use pvec_entity::{EntityId, StableId};
use std::fmt;

/// The registry capability of the section.
pub const IDENTITY_CAPABILITY: CapabilityId = CapabilityId::new(30);

/// The block kind of the header (`docs/CONTAINER.md` chapter 4).
pub const IDENTITY_HEADER_KIND: u16 = 13;

/// The block kind of an id page.
pub const IDENTITY_IDS_KIND: u16 = 14;

/// The block kind of a lookup page: reserved and specified under capability 30, no writer emits it yet (`docs/IDENTITY.md` section 8).
pub const IDENTITY_LOOKUP_KIND: u16 = 15;

/// The block kind of the identity index: reserved and specified under capability 30, no writer emits it yet.
pub const IDENTITY_INDEX_KIND: u16 = 16;

/// LIMIT-20: the most bytes the header block may be stored as or decode to.
pub const MAX_IDENTITY_HEADER_BYTES: u32 = 1_024;

/// Entities in one id page.
pub const IDS_PER_PAGE: u32 = 32_768;

/// The longest key, in bytes (IDENT-06).
pub const MAX_KEY_BYTES: usize = 1_024;

const VERSION: u16 = 1;
const HEADER_LEN: usize = 2 + 2 + 4 + 8 + 16 + 32 + 32 + 2 + 2 + 4 + 24;
const ROW: usize = 8 + 4;
const MAP_MAGIC: [u8; 4] = *b"PVIM";
const MAP_FIXED: usize = 4 + 2 + 2 + 4 + 8 + 16 + 4;

/// Why identity was refused. The section is, and the file is not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum IdentityError {
    /// LIMIT-20: the header block is larger than the ceiling.
    TooLarge {
        /// The block's length.
        declared: u64,
    },
    /// IDENT-01: a header that contradicts itself or the file (a parent at ordinal 0, `next_id` below the live count).
    Contradiction,
    /// IDENT-02: an id at or above `next_id`, or held by two entities.
    BadId,
    /// IDENT-03: id pages that disagree with the file (the count, the cells, the lengths) or with the first revision's rule.
    Pages,
    /// IDENT-04: a `changed_at` above the header's ordinal.
    ChangedAt,
    /// IDENT-06: a key given twice in one compile, an empty key, or one over 1 KiB.
    Key,
    /// IDENT-07: a previous map from another lineage or scheme, or whose digest is not the one the parent's header names.
    WrongMap,
    /// IDENT-09: bytes that end early, a version this reader does not know, or bytes after the end.
    Malformed,
    /// IDENT-10: a second header block, or a header or page entry with a field set that must be zero.
    Directory,
    /// IDENT-11: more ids than a u64 holds, or more revisions than a u32 counts.
    Overflow,
    /// IDENT-05: a successor record that names a live id as retired, an id the table does not hold as its successor, or that is out of order.
    Successor,
}

impl IdentityError {
    /// The rule identifier.
    pub fn rule(&self) -> &'static str {
        match self {
            IdentityError::TooLarge { .. } => "LIMIT-20",
            IdentityError::Contradiction => "IDENT-01",
            IdentityError::BadId => "IDENT-02",
            IdentityError::Pages => "IDENT-03",
            IdentityError::ChangedAt => "IDENT-04",
            IdentityError::Key => "IDENT-06",
            IdentityError::WrongMap => "IDENT-07",
            IdentityError::Malformed => "IDENT-09",
            IdentityError::Directory => "IDENT-10",
            IdentityError::Overflow => "IDENT-11",
            IdentityError::Successor => "IDENT-05",
        }
    }
}

impl fmt::Display for IdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let r = self.rule();
        match self {
            IdentityError::TooLarge { declared } => write!(
                f,
                "the identity header block is {declared} bytes against the format's ceiling of {MAX_IDENTITY_HEADER_BYTES} ({r})"
            ),
            IdentityError::Contradiction => {
                write!(f, "the identity header contradicts itself or the file ({r})")
            }
            IdentityError::BadId => {
                write!(f, "a stable id is at or above next_id, or held by two entities ({r})")
            }
            IdentityError::Pages => write!(f, "the id pages disagree with the file ({r})"),
            IdentityError::ChangedAt => write!(f, "a changed_at is above the header's ordinal ({r})"),
            IdentityError::Key => {
                write!(f, "a key is empty, over {MAX_KEY_BYTES} bytes or given twice ({r})")
            }
            IdentityError::WrongMap => write!(f, "the previous id map is not the parent's ({r})"),
            IdentityError::Malformed => {
                write!(f, "the identity bytes are cut short, of an unknown version or too long ({r})")
            }
            IdentityError::Directory => {
                write!(f, "the identity blocks are duplicated or have a field set that must be zero ({r})")
            }
            IdentityError::Overflow => write!(f, "the lineage ran out of ids or revisions ({r})"),
            IdentityError::Successor => {
                write!(f, "a successor record names a live id as retired or an id no entity holds ({r})")
            }
        }
    }
}

impl std::error::Error for IdentityError {}

/// What one artifact says about the lineage it belongs to. Read on first use, never at open.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct IdentityHeader {
    /// SHA-256 of the scheme and the seed of the first revision, first 16 bytes.
    pub lineage: [u8; 16],
    /// 0 for the first revision, +1 per compile in the lineage.
    pub ordinal: u32,
    /// The artifact digest of the revision this one was compiled from, zero at ordinal 0.
    pub parent: [u8; 32],
    /// Every id below it was allocated at some point, none at or above it.
    pub next_id: u64,
    /// The producer's key scheme, in the provenance stream's source kind namespace.
    pub scheme: u16,
    /// SHA-256 of the id map this compile wrote.
    pub id_map: [u8; 32],
    /// How the id pages are laid out: 0 rows, 1 delta. This reader refuses a table that names 1.
    pub page_encoding: u16,
    /// Bit 0 a lookup page is present, bit 1 successor records are present, bit 2 a weak list is present. Bits this reader does not know are ignored.
    pub flags: u32,
}

/// The bytes of a header: the version, scheme, ordinal, `next_id`, lineage, parent, id map digest, page encoding and flags, little-endian, with the reserved bytes zero.
pub fn encode_header(h: &IdentityHeader) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&h.scheme.to_le_bytes());
    out.extend_from_slice(&h.ordinal.to_le_bytes());
    out.extend_from_slice(&h.next_id.to_le_bytes());
    out.extend_from_slice(&h.lineage);
    out.extend_from_slice(&h.parent);
    out.extend_from_slice(&h.id_map);
    out.extend_from_slice(&h.page_encoding.to_le_bytes());
    out.extend_from_slice(&[0; 2]);
    out.extend_from_slice(&h.flags.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    out
}

/// Parses a header: the size held to LIMIT-20 first, then the version, the length exactly and the page encoding. Flag bits and reserved bytes are not refused.
pub fn decode_header(b: &[u8]) -> Result<IdentityHeader, IdentityError> {
    if b.len() > MAX_IDENTITY_HEADER_BYTES as usize {
        return Err(IdentityError::TooLarge { declared: b.len() as u64 });
    }
    if b.len() != HEADER_LEN || u16::from_le_bytes([b[0], b[1]]) != VERSION {
        return Err(IdentityError::Malformed);
    }
    let page_encoding = u16::from_le_bytes([b[96], b[97]]);
    if page_encoding > 1 {
        return Err(IdentityError::Malformed);
    }
    Ok(IdentityHeader {
        page_encoding,
        flags: u32::from_le_bytes(b[100..104].try_into().expect("four bytes")),
        scheme: u16::from_le_bytes([b[2], b[3]]),
        ordinal: u32::from_le_bytes(b[4..8].try_into().expect("four bytes")),
        next_id: u64::from_le_bytes(b[8..16].try_into().expect("eight bytes")),
        lineage: b[16..32].try_into().expect("sixteen bytes"),
        parent: b[32..64].try_into().expect("thirty-two bytes"),
        id_map: b[64..96].try_into().expect("thirty-two bytes"),
    })
}

/// What became of an id read at some revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Resolution {
    /// Live, and not changed since the revision it was read at.
    Exact(EntityId),
    /// Live, and changed after the revision it was read at.
    Changed(EntityId),
    /// Retired, and the producer proved a live successor from keys. No writer makes one yet.
    Successor(StableId),
    /// Retired.
    Gone,
    /// Another lineage, an id at or above `next_id`, a revision this artifact has not reached, or no identity.
    Unknown,
}

/// The stable id and the revision of last change of every entity, in `EntityId` order, with the header they belong to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityTable {
    /// The header of the artifact.
    pub header: IdentityHeader,
    ids: Vec<StableId>,
    changed_at: Vec<u32>,
    /// (id, entity) ascending by id: what answers "which entity holds this id" without a scan.
    by_id: Vec<(u64, u32)>,
    successors: Vec<(u64, u64)>,
}

impl IdentityTable {
    /// A table, held to IDENT-01 to IDENT-04 and to the first revision's rule (ids equal entity ids, changed at 0),
    /// since a first revision's pages are not written and a reader rebuilds them. Writer and reader both build here, so
    /// a table has one set of rules whichever side made it.
    pub fn new(
        header: IdentityHeader,
        ids: Vec<StableId>,
        changed_at: Vec<u32>,
    ) -> Result<IdentityTable, IdentityError> {
        if ids.len() != changed_at.len() {
            return Err(IdentityError::Pages);
        }
        let count = ids.len() as u64;
        if (header.ordinal == 0 && header.parent != [0; 32])
            || header.next_id < count
            || (header.ordinal == 0 && header.next_id != count)
        {
            return Err(IdentityError::Contradiction);
        }
        let mut by_id: Vec<(u64, u32)> = Vec::with_capacity(ids.len());
        for (e, id) in ids.iter().enumerate() {
            if id.get() >= header.next_id {
                return Err(IdentityError::BadId);
            }
            by_id.push((id.get(), e as u32));
        }
        by_id.sort_unstable();
        if by_id.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err(IdentityError::BadId);
        }
        if changed_at.iter().any(|c| *c > header.ordinal) {
            return Err(IdentityError::ChangedAt);
        }
        if header.ordinal == 0
            && (ids.iter().enumerate().any(|(e, id)| id.get() != e as u64)
                || changed_at.iter().any(|c| *c != 0))
        {
            return Err(IdentityError::Pages);
        }
        Ok(IdentityTable { header, ids, changed_at, by_id, successors: Vec::new() })
    }

    /// The table of a first revision of `count` entities: no page is written for it, the id is the entity id.
    pub fn first(header: IdentityHeader, count: u32) -> Result<IdentityTable, IdentityError> {
        IdentityTable::new(
            header,
            (0..u64::from(count)).map(StableId::new).collect(),
            vec![0; count as usize],
        )
    }

    /// The table with successor records: each names a retired id and the live id that took its place, ascending by the retired id (IDENT-05).
    pub fn with_successors(
        mut self,
        records: Vec<(StableId, StableId)>,
    ) -> Result<IdentityTable, IdentityError> {
        if self.header.ordinal == 0 {
            return Err(IdentityError::Contradiction);
        }
        let mut out: Vec<(u64, u64)> = Vec::with_capacity(records.len());
        for (retired, live) in records {
            let (r, l) = (retired.get(), live.get());
            let ordered = out.last().is_none_or(|p| p.0 < r);
            let retired_ok = r < self.header.next_id && self.by_id.binary_search_by_key(&r, |p| p.0).is_err();
            let live_ok = self.by_id.binary_search_by_key(&l, |p| p.0).is_ok();
            if !(ordered && retired_ok && live_ok) {
                return Err(IdentityError::Successor);
            }
            out.push((r, l));
        }
        self.successors = out;
        self.header.flags |= 3;
        Ok(self)
    }

    /// The number of entities.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Whether there is no entity.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// The stable id of an entity.
    pub fn stable_id(&self, entity: EntityId) -> Option<StableId> {
        self.ids.get(entity.index() as usize).copied()
    }

    /// The revision an entity last changed at (the one it was born at, if it never did).
    pub fn changed_at(&self, entity: EntityId) -> Option<u32> {
        self.changed_at.get(entity.index() as usize).copied()
    }

    /// What became of `id`, read at revision `seen` of `lineage`. Nothing is answered by position.
    pub fn resolve(&self, lineage: &[u8; 16], seen: u32, id: StableId) -> Resolution {
        if *lineage != self.header.lineage || seen > self.header.ordinal || id.get() >= self.header.next_id {
            return Resolution::Unknown;
        }
        match self.by_id.binary_search_by_key(&id.get(), |p| p.0) {
            Ok(i) => {
                let entity = self.by_id[i].1;
                let e = EntityId::new(entity).expect("an index the table was built from");
                if self.changed_at[entity as usize] <= seen {
                    Resolution::Exact(e)
                } else {
                    Resolution::Changed(e)
                }
            }
            Err(_) => match self.successors.binary_search_by_key(&id.get(), |p| p.0) {
                Ok(i) => Resolution::Successor(StableId::new(self.successors[i].1)),
                Err(_) => Resolution::Gone,
            },
        }
    }

    pub(crate) fn blocks(&self) -> Vec<RawBlock> {
        let raw = |kind: u16, cell: u32, count: u32, stored: Vec<u8>| RawBlock {
            kind,
            subtype: 0,
            cell,
            count,
            bounds: None,
            flags: 0,
            codec: 0,
            capability: IDENTITY_CAPABILITY.get() as u16,
            uncompressed_length: stored.len() as u32,
            stored,
        };
        let packed = |mut block: RawBlock| {
            let deflated = compress(Codec::Deflate, &block.stored);
            if deflated.len() < block.stored.len() && deflated.len() * 32 >= block.stored.len() {
                block.codec = Codec::Deflate.id();
                block.stored = deflated;
            }
            block
        };
        let mut out = vec![raw(IDENTITY_HEADER_KIND, 0, 1, encode_header(&self.header))];
        if self.header.ordinal > 0 {
            for (page, (ids, changed)) in self
                .ids
                .chunks(IDS_PER_PAGE as usize)
                .zip(self.changed_at.chunks(IDS_PER_PAGE as usize))
                .enumerate()
            {
                let b: Vec<u8> = if self.header.page_encoding == 1 {
                    let mut b = Vec::new();
                    put_deltas(ids.iter().map(|i| i.get()), &mut b);
                    put_deltas(changed.iter().map(|c| u64::from(*c)), &mut b);
                    b
                } else {
                    let mut b: Vec<u8> = ids.iter().flat_map(|i| i.get().to_le_bytes()).collect();
                    b.extend(changed.iter().flat_map(|c| c.to_le_bytes()));
                    b
                };
                out.push(packed(raw(IDENTITY_IDS_KIND, page as u32, ids.len() as u32, b)));
            }
            if self.header.flags & 1 != 0 {
                let mut firsts = Vec::new();
                for (page, rows) in self.by_id.chunks(IDS_PER_PAGE as usize).enumerate() {
                    firsts.extend_from_slice(&rows[0].0.to_le_bytes());
                    let b: Vec<u8> = rows
                        .iter()
                        .flat_map(|(i, e)| i.to_le_bytes().into_iter().chain(e.to_le_bytes()))
                        .collect();
                    out.push(packed(raw(IDENTITY_LOOKUP_KIND, page as u32, rows.len() as u32, b)));
                }
                firsts.extend_from_slice(&(self.successors.len() as u32).to_le_bytes());
                for (retired, live) in &self.successors {
                    firsts.extend_from_slice(&retired.to_le_bytes());
                    firsts.extend_from_slice(&live.to_le_bytes());
                }
                firsts.extend_from_slice(&0u32.to_le_bytes());
                out.push(packed(raw(IDENTITY_INDEX_KIND, 0, 1, firsts)));
            }
        }
        out
    }

    pub(crate) fn from_pages(
        header: IdentityHeader,
        entities: u64,
        pages: &[(u32, u32, &[u8])],
    ) -> Result<IdentityTable, IdentityError> {
        if header.ordinal == 0 {
            return if pages.is_empty() {
                IdentityTable::first(header, u32::try_from(entities).map_err(|_| IdentityError::Pages)?)
            } else {
                Err(IdentityError::Pages)
            };
        }
        let mut ids = Vec::new();
        let mut changed = Vec::new();
        let mut total = 0u64;
        for (i, (cell, count, bytes)) in pages.iter().enumerate() {
            let full = *count == IDS_PER_PAGE;
            let last = i + 1 == pages.len();
            if *cell as usize != i
                || *count == 0
                || *count > IDS_PER_PAGE
                || (!full && !last)
                || (header.page_encoding == 0 && bytes.len() != *count as usize * ROW)
            {
                return Err(IdentityError::Pages);
            }
            let n = *count as usize;
            if header.page_encoding == 1 {
                let mut at = 0;
                let page_ids = read_deltas(bytes, &mut at, n).ok_or(IdentityError::Pages)?;
                let page_changed = read_deltas(bytes, &mut at, n).ok_or(IdentityError::Pages)?;
                if at != bytes.len() {
                    return Err(IdentityError::Pages);
                }
                ids.extend(page_ids.into_iter().map(StableId::new));
                for c in page_changed {
                    changed.push(u32::try_from(c).map_err(|_| IdentityError::Pages)?);
                }
            } else {
                ids.extend(
                    bytes[..n * 8]
                        .chunks_exact(8)
                        .map(|c| StableId::new(u64::from_le_bytes(c.try_into().expect("eight bytes")))),
                );
                changed.extend(
                    bytes[n * 8..]
                        .chunks_exact(4)
                        .map(|c| u32::from_le_bytes(c.try_into().expect("four bytes"))),
                );
            }
            total += u64::from(*count);
        }
        if total != entities {
            return Err(IdentityError::Pages);
        }
        IdentityTable::new(header, ids, changed)
    }
}

/// An entity as the producer hands it to a compile: the key that says which source entity this is, and a digest of its
/// canonical curve encoding (the bytes the codec writes), so an edit can be told from no change. Two fields that vary
/// together for each entity.
#[derive(Clone, Copy, Debug)]
pub struct Keyed<'a> {
    /// The key, 1 to 1,024 bytes.
    pub key: &'a [u8],
    /// The content digest.
    pub digest: u64,
}

/// One row of an id map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdMapRecord {
    /// The id the key holds.
    pub id: StableId,
    /// The content digest it had at `changed_at` or since.
    pub digest: u64,
    /// The revision the content last changed at.
    pub changed_at: u32,
}

/// The previous revision's id map, read in key order from its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdMap {
    /// The producer's key scheme.
    pub scheme: u16,
    /// The ordinal of the revision that wrote the map.
    pub ordinal: u32,
    /// `next_id` of that revision.
    pub next_id: u64,
    /// The lineage.
    pub lineage: [u8; 16],
    records: Vec<(Vec<u8>, IdMapRecord)>,
}

impl IdMap {
    /// Parses a map: keys strictly ascending and within the limits, every id below `next_id`, no byte left over.
    pub fn decode(b: &[u8]) -> Result<IdMap, IdentityError> {
        use IdentityError::Malformed;
        if b.len() < MAP_FIXED || b[..4] != MAP_MAGIC || u16::from_le_bytes([b[4], b[5]]) != VERSION {
            return Err(Malformed);
        }
        let count = u32::from_le_bytes(b[36..40].try_into().expect("four bytes")) as usize;
        let mut map = IdMap {
            scheme: u16::from_le_bytes([b[6], b[7]]),
            ordinal: u32::from_le_bytes(b[8..12].try_into().expect("four bytes")),
            next_id: u64::from_le_bytes(b[12..20].try_into().expect("eight bytes")),
            lineage: b[20..36].try_into().expect("sixteen bytes"),
            records: Vec::with_capacity(count.min(b.len() / 22)),
        };
        let mut at = MAP_FIXED;
        for _ in 0..count {
            let len = usize::from(u16::from_le_bytes(
                b.get(at..at + 2).ok_or(Malformed)?.try_into().expect("two bytes"),
            ));
            let key = b.get(at + 2..at + 2 + len).ok_or(Malformed)?;
            let rest = b.get(at + 2 + len..at + 2 + len + 20).ok_or(Malformed)?;
            let id = u64::from_le_bytes(rest[8..16].try_into().expect("eight bytes"));
            let changed_at = u32::from_le_bytes(rest[16..20].try_into().expect("four bytes"));
            let in_order = map.records.last().is_none_or(|(k, _)| k.as_slice() < key);
            if len == 0 || len > MAX_KEY_BYTES || !in_order || id >= map.next_id || changed_at > map.ordinal {
                return Err(Malformed);
            }
            let digest = u64::from_le_bytes(rest[..8].try_into().expect("eight bytes"));
            map.records.push((key.to_vec(), IdMapRecord { id: StableId::new(id), digest, changed_at }));
            at += 2 + len + 20;
        }
        if at != b.len() {
            return Err(Malformed);
        }
        Ok(map)
    }

    /// The bytes of the map: what `decode` reads.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out =
            Vec::with_capacity(MAP_FIXED + self.records.iter().map(|(k, _)| k.len() + 22).sum::<usize>());
        out.extend_from_slice(&MAP_MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&self.scheme.to_le_bytes());
        out.extend_from_slice(&self.ordinal.to_le_bytes());
        out.extend_from_slice(&self.next_id.to_le_bytes());
        out.extend_from_slice(&self.lineage);
        out.extend_from_slice(&(self.records.len() as u32).to_le_bytes());
        for (k, r) in &self.records {
            out.extend_from_slice(&(k.len() as u16).to_le_bytes());
            out.extend_from_slice(k);
            out.extend_from_slice(&r.digest.to_le_bytes());
            out.extend_from_slice(&r.id.get().to_le_bytes());
            out.extend_from_slice(&r.changed_at.to_le_bytes());
        }
        out
    }

    /// The number of keys.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Whether the map holds no key.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// The row of a key.
    pub fn get(&self, key: &[u8]) -> Option<IdMapRecord> {
        self.records.binary_search_by(|(k, _)| k.as_slice().cmp(key)).ok().map(|i| self.records[i].1)
    }
}

/// The id map of `table`'s revision for these entities (in `EntityId` order): what a compile writes beside the artifact,
/// and what rebuilds a lost one from the source's keys and the ids in the artifact. IDENT-06 holds the keys.
pub fn id_map(
    header: &IdentityHeader,
    entities: &[Keyed<'_>],
    table: &IdentityTable,
) -> Result<Vec<u8>, IdentityError> {
    if entities.len() != table.len() {
        return Err(IdentityError::Pages);
    }
    let mut order: Vec<usize> = (0..entities.len()).collect();
    order.sort_unstable_by(|a, b| entities[*a].key.cmp(entities[*b].key));
    let mut records: Vec<(Vec<u8>, IdMapRecord)> = Vec::with_capacity(order.len());
    for i in order {
        let e = EntityId::new(i as u32).map_err(|_| IdentityError::Overflow)?;
        let k = entities[i];
        if k.key.is_empty()
            || k.key.len() > MAX_KEY_BYTES
            || records.last().is_some_and(|(p, _)| p.as_slice() == k.key)
        {
            return Err(IdentityError::Key);
        }
        let id = table.stable_id(e).expect("the lengths agree");
        records.push((
            k.key.to_vec(),
            IdMapRecord { id, digest: k.digest, changed_at: table.changed_at(e).expect("the lengths agree") },
        ));
    }
    Ok(IdMap {
        scheme: header.scheme,
        ordinal: header.ordinal,
        next_id: header.next_id,
        lineage: header.lineage,
        records,
    }
    .to_bytes())
}

/// The previous revision of a lineage, as a compile needs it: its header, its artifact digest and its id map.
/// Three things that come from one artifact and are used together.
#[derive(Clone, Copy, Debug)]
pub struct Previous<'a> {
    /// The previous artifact's header.
    pub header: &'a IdentityHeader,
    /// The previous artifact's digest, which becomes the parent of this one.
    pub artifact_digest: [u8; 32],
    /// The previous id map, as written.
    pub map: &'a [u8],
}

/// The identity of a new revision. `entities` are in `EntityId` order. With no `previous` this is the first revision of a
/// lineage made from `scheme` and `seed` and the ids are the entity ids; with one, a key the map holds keeps its id and its `changed_at`
/// (moved to this revision when the digest differs) and a key it does not hold gets `next_id`, ascending by entity. Returns
/// the table and the bytes of the new id map, which the header names by its SHA-256.
pub fn carry(
    scheme: u16,
    seed: &[u8],
    previous: Option<Previous<'_>>,
    entities: &[Keyed<'_>],
) -> Result<(IdentityTable, Vec<u8>), IdentityError> {
    let mut order: Vec<usize> = (0..entities.len()).collect();
    order.sort_unstable_by(|a, b| entities[*a].key.cmp(entities[*b].key));
    for w in order.windows(2) {
        if entities[w[0]].key == entities[w[1]].key {
            return Err(IdentityError::Key);
        }
    }
    if entities.iter().any(|e| e.key.is_empty() || e.key.len() > MAX_KEY_BYTES) {
        return Err(IdentityError::Key);
    }
    let (lineage, ordinal, parent, mut next_id, old) = match previous {
        None => {
            let mut s = scheme.to_le_bytes().to_vec();
            s.extend_from_slice(seed);
            let lineage: [u8; 16] = sha256(&s)[..16].try_into().expect("sixteen bytes");
            (lineage, 0, [0; 32], 0, None)
        }
        Some(p) => {
            let h = p.header;
            if sha256(p.map) != h.id_map || h.scheme != scheme {
                return Err(IdentityError::WrongMap);
            }
            let m = IdMap::decode(p.map).map_err(|_| IdentityError::WrongMap)?;
            if m.lineage != h.lineage
                || m.scheme != h.scheme
                || m.ordinal != h.ordinal
                || m.next_id != h.next_id
            {
                return Err(IdentityError::WrongMap);
            }
            (
                h.lineage,
                h.ordinal.checked_add(1).ok_or(IdentityError::Overflow)?,
                p.artifact_digest,
                h.next_id,
                Some(m),
            )
        }
    };
    let mut held: Vec<Option<IdMapRecord>> = vec![None; entities.len()];
    if let Some(m) = &old {
        let mut j = 0;
        for &i in &order {
            while j < m.records.len() && m.records[j].0.as_slice() < entities[i].key {
                j += 1;
            }
            if j < m.records.len() && m.records[j].0.as_slice() == entities[i].key {
                held[i] = Some(m.records[j].1);
            }
        }
    }
    let mut ids = Vec::with_capacity(entities.len());
    let mut changed = Vec::with_capacity(entities.len());
    for (e, h) in entities.iter().zip(&held) {
        match h {
            Some(r) => {
                ids.push(r.id);
                changed.push(if r.digest == e.digest { r.changed_at } else { ordinal });
            }
            None => {
                ids.push(StableId::new(next_id));
                changed.push(ordinal);
                next_id = next_id.checked_add(1).ok_or(IdentityError::Overflow)?;
            }
        }
    }
    let mut header = IdentityHeader {
        lineage,
        ordinal,
        parent,
        next_id,
        scheme,
        id_map: [0; 32],
        page_encoding: 0,
        flags: 0,
    };
    let table = IdentityTable::new(header.clone(), ids.clone(), changed.clone())?;
    let map = id_map(&header, entities, &table)?;
    header.id_map = sha256(&map);
    Ok((IdentityTable::new(header, ids, changed)?, map))
}

fn put_varint(mut v: u64, out: &mut Vec<u8>) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7F) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn read_varint(b: &[u8], at: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    let mut shift = 0;
    loop {
        let byte = *b.get(*at)?;
        *at += 1;
        if shift == 63 && byte > 1 {
            return None;
        }
        v |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Some(v);
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}

fn put_deltas(values: impl Iterator<Item = u64>, out: &mut Vec<u8>) {
    let mut prev = 0u64;
    let mut run: Option<(i64, u64)> = None;
    for v in values {
        let d = v.wrapping_sub(prev) as i64;
        prev = v;
        run = match run {
            Some((rd, n)) if rd == d => Some((rd, n + 1)),
            Some((rd, n)) => {
                put_varint(((rd << 1) ^ (rd >> 63)) as u64, out);
                put_varint(n, out);
                Some((d, 1))
            }
            None => Some((d, 1)),
        };
    }
    if let Some((rd, n)) = run {
        put_varint(((rd << 1) ^ (rd >> 63)) as u64, out);
        put_varint(n, out);
    }
}

fn read_deltas(b: &[u8], at: &mut usize, count: usize) -> Option<Vec<u64>> {
    let mut out = Vec::with_capacity(count);
    let mut prev = 0u64;
    while out.len() < count {
        let z = read_varint(b, at)?;
        let run = read_varint(b, at)?;
        if run == 0 || run > (count - out.len()) as u64 {
            return None;
        }
        let d = ((z >> 1) as i64) ^ -((z & 1) as i64);
        for _ in 0..run {
            prev = prev.wrapping_add(d as u64);
            out.push(prev);
        }
    }
    Some(out)
}

pub(crate) struct Index {
    pub(crate) firsts: Vec<u64>,
    pub(crate) successors: Vec<(u64, u64)>,
}

pub(crate) fn decode_index(b: &[u8], pages: usize) -> Result<Index, IdentityError> {
    use IdentityError::Malformed;
    let word = |at: usize| -> Result<usize, IdentityError> {
        let w = b.get(at..at + 4).ok_or(Malformed)?;
        Ok(u32::from_le_bytes(w.try_into().expect("four bytes")) as usize)
    };
    let at = pages.checked_mul(8).ok_or(Malformed)?;
    let u64s = |s: &[u8]| u64::from_le_bytes(s.try_into().expect("eight bytes"));
    let firsts: Vec<u64> = b.get(..at).ok_or(Malformed)?.chunks_exact(8).map(u64s).collect();
    if firsts.windows(2).any(|w| w[0] >= w[1]) {
        return Err(Malformed);
    }
    let count = word(at)?;
    let end = count.checked_mul(16).and_then(|n| n.checked_add(at + 4)).ok_or(Malformed)?;
    let successors: Vec<(u64, u64)> = b
        .get(at + 4..end)
        .ok_or(Malformed)?
        .chunks_exact(16)
        .map(|c| (u64s(&c[..8]), u64s(&c[8..])))
        .collect();
    if successors.windows(2).any(|w| w[0].0 >= w[1].0) {
        return Err(Malformed);
    }
    let weak = word(end)?;
    if weak.checked_mul(8).and_then(|n| n.checked_add(end + 4)) != Some(b.len()) {
        return Err(Malformed);
    }
    Ok(Index { firsts, successors })
}

pub(crate) fn decode_lookup_page(
    bytes: &[u8],
    count: u32,
    first: u64,
    entities: u64,
) -> Result<Vec<(u64, u32)>, IdentityError> {
    const LOOKUP_ROW: usize = 8 + 4;
    if bytes.len() != count as usize * LOOKUP_ROW {
        return Err(IdentityError::Pages);
    }
    let rows: Vec<(u64, u32)> = bytes
        .chunks_exact(LOOKUP_ROW)
        .map(|c| {
            (
                u64::from_le_bytes(c[..8].try_into().expect("eight bytes")),
                u32::from_le_bytes(c[8..].try_into().expect("four bytes")),
            )
        })
        .collect();
    if rows.first().is_none_or(|r| r.0 != first)
        || rows.windows(2).any(|w| w[0].0 >= w[1].0)
        || rows.iter().any(|r| u64::from(r.1) >= entities)
    {
        return Err(IdentityError::Pages);
    }
    Ok(rows)
}

/// The successor records the keys prove: for each (old key, new key), the id the old key held in `previous` (the map of the parent revision) and the id the new key holds in `current`. Both keys must be in their maps, and the old key must be gone from `current` (IDENT-05).
pub fn prove_successors(
    previous: &[u8],
    current: &[u8],
    links: &[(&[u8], &[u8])],
) -> Result<Vec<(StableId, StableId)>, IdentityError> {
    let p = IdMap::decode(previous).map_err(|_| IdentityError::WrongMap)?;
    let c = IdMap::decode(current).map_err(|_| IdentityError::WrongMap)?;
    if p.lineage != c.lineage || p.scheme != c.scheme || p.ordinal.checked_add(1) != Some(c.ordinal) {
        return Err(IdentityError::WrongMap);
    }
    let mut out = Vec::with_capacity(links.len());
    for (old, new) in links {
        let (Some(o), Some(n)) = (p.get(old), c.get(new)) else {
            return Err(IdentityError::Successor);
        };
        if c.get(old).is_some() {
            return Err(IdentityError::Successor);
        }
        out.push((o.id, n.id));
    }
    out.sort_unstable_by_key(|r| r.0.get());
    if out.windows(2).any(|w| w[0].0 == w[1].0) {
        return Err(IdentityError::Successor);
    }
    Ok(out)
}

pub(crate) fn entity_count(entries: &[crate::directory::BlockEntry]) -> u64 {
    entries
        .iter()
        .filter(|e| {
            (e.kind == crate::directory::BlockKind::Hot.id()
                && e.cell < crate::directory::STRADDLER_CELL_FIRST)
                || e.kind == crate::directory::BlockKind::Records.id()
        })
        .map(|e| u64::from(e.count))
        .sum()
}
