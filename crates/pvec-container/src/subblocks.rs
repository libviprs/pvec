//! The sub-blocked leaf (capability 31, ADR 0024): one block of kind 17 holding the exact payload of one index leaf, split in sub-blocks.

use crate::compress::{Codec, CodecError, compress, decompress};
use crate::integrity::block_checksum;
use crate::manifest::Bounds;
use core::fmt;
use pvec_capabilities::CapabilityId;
use pvec_numeric::check_value;

/// The registry capability of the layout.
pub const LEAF_SUBBLOCKS_CAPABILITY: CapabilityId = CapabilityId::new(31);

/// The block kind of a sub-blocked leaf.
pub const LEAF_SUBBLOCKS_KIND: u16 = 17;

/// Bytes before the entries: the count, the codec id and three zero bytes.
pub const TABLE_HEADER_LEN: usize = 8;

/// Bytes of one entry: offset, stored length, decoded length and count (4 each), the bounds (32), the checksum (8).
pub const TABLE_ENTRY_LEN: usize = 56;

/// LIMIT-02 guards each sub-block; this guards the table, so a count read from the file never sizes an allocation past it.
pub const MAX_SUBBLOCKS: u32 = 1 << 16;

/// The bytes a reader asks for first: the header and the first 72 entries, which is the whole table of almost every leaf.
pub const TABLE_PROBE_BYTES: u32 = 4096;

/// The refusals, rule by rule.
pub const SUBBLOCK_RULES: &[(&str, &str)] = &[
    ("SUBBLK-01", "a block of kind 17 shorter than its 8 byte header, or than the table its count declares"),
    ("SUBBLK-02", "a sub-block count of zero or above 65,536"),
    (
        "SUBBLK-03",
        "a reserved header byte that is not zero, or a sub-block codec id the reader does not know",
    ),
    (
        "SUBBLK-04",
        "a sub-block that is empty, starts inside the table or before the end of the one before it, or ends past the block",
    ),
    ("SUBBLK-05", "sub-block bounds that are not finite and ordered, or a sub-block with no entities"),
    ("SUBBLK-06", "a sub-block stored as it is (codec 0) whose stored and decoded lengths differ"),
    ("SUBBLK-07", "a sub-block that does not decompress to its declared length"),
    ("SUBBLK-08", "a sub-block whose stored bytes do not match the checksum of its entry"),
    (
        "SUBBLK-09",
        "a table that disagrees with the directory entry of its block (the count, the kind, the capability, the codec) or with the hot block it describes (the entity count, the geometry type)",
    ),
];

/// Why a sub-blocked leaf was refused (`SUBBLK-nn`, `docs/CONTAINER.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SubBlockError {
    /// SUBBLK-01: the block is shorter than its header, or than the table its count declares.
    Short {
        /// The block's stored length.
        len: u64,
    },
    /// SUBBLK-02: the count is zero or above [`MAX_SUBBLOCKS`].
    Count {
        /// The declared count.
        declared: u32,
    },
    /// SUBBLK-03: reserved bytes that are not zero, or a codec id this reader does not know.
    Header,
    /// SUBBLK-04: an entry whose range leaves the block, starts inside the table, overlaps the entry before it or is empty.
    Range {
        /// The entry.
        index: u32,
    },
    /// SUBBLK-05: bounds that are not finite, not ordered, or a zero count.
    Entry {
        /// The entry.
        index: u32,
    },
    /// SUBBLK-06: a sub-block stored with codec 0 whose stored and decoded lengths differ.
    Length {
        /// The entry.
        index: u32,
    },
    /// SUBBLK-07: a sub-block that would not decompress.
    Codec(CodecError),
    /// SUBBLK-08: a sub-block whose checksum is not the one in its entry.
    Checksum {
        /// The entry.
        index: u32,
    },
    /// SUBBLK-09: the table disagrees with the directory entry of the block (the count, the kind, the capability, the codec) or with the sub-block it describes.
    Disagrees,
}

impl SubBlockError {
    /// The rule identifier.
    pub fn rule(&self) -> &'static str {
        match self {
            SubBlockError::Short { .. } => "SUBBLK-01",
            SubBlockError::Count { .. } => "SUBBLK-02",
            SubBlockError::Header => "SUBBLK-03",
            SubBlockError::Range { .. } => "SUBBLK-04",
            SubBlockError::Entry { .. } => "SUBBLK-05",
            SubBlockError::Length { .. } => "SUBBLK-06",
            SubBlockError::Codec(_) => "SUBBLK-07",
            SubBlockError::Checksum { .. } => "SUBBLK-08",
            SubBlockError::Disagrees => "SUBBLK-09",
        }
    }
}

impl fmt::Display for SubBlockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rule = self.rule();
        match self {
            SubBlockError::Short { len } => write!(f, "{rule}: a block of {len} bytes cannot hold its table"),
            SubBlockError::Count { declared } => write!(f, "{rule}: {declared} sub-blocks"),
            SubBlockError::Header => write!(f, "{rule}: a reserved byte is not zero or the codec is unknown"),
            SubBlockError::Range { index } => {
                write!(f, "{rule}: sub-block {index} has a range the block cannot hold")
            }
            SubBlockError::Entry { index } => {
                write!(f, "{rule}: sub-block {index} has bad bounds or no entities")
            }
            SubBlockError::Length { index } => {
                write!(f, "{rule}: sub-block {index} is stored as it is with two lengths")
            }
            SubBlockError::Codec(e) => write!(f, "{rule}: {e}"),
            SubBlockError::Checksum { index } => {
                write!(f, "{rule}: sub-block {index} does not match its checksum")
            }
            SubBlockError::Disagrees => write!(f, "{rule}: the table disagrees with the directory"),
        }
    }
}

impl std::error::Error for SubBlockError {}

/// One sub-block as the table describes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SubBlockEntry {
    /// Where the stored bytes start, from the first byte of the block.
    pub offset: u32,
    /// Bytes as stored.
    pub stored_length: u32,
    /// Bytes once decoded.
    pub decoded_length: u32,
    /// Entities.
    pub count: u32,
    /// Bounds of the entities.
    pub bounds: Bounds,
    /// `block_checksum` of the stored bytes.
    pub checksum: u64,
}

/// The table of a sub-blocked leaf.
#[derive(Clone, Debug, PartialEq)]
pub struct SubBlockTable {
    /// The codec every sub-block is stored with.
    pub codec: Codec,
    /// The entries, in the order of the payload.
    pub entries: Vec<SubBlockEntry>,
}

/// What a writer hands [`encode`] for one sub-block.
#[derive(Clone, Debug, PartialEq)]
pub struct SubBlockPart {
    /// Entities.
    pub count: u32,
    /// Bounds of the entities.
    pub bounds: Bounds,
    /// The hot block, decoded.
    pub decoded: Vec<u8>,
}

fn le(bytes: &[u8], at: usize, size: usize) -> u64 {
    bytes.get(at..at + size).map_or(u64::MAX, |b| b.iter().rev().fold(0u64, |a, x| (a << 8) | u64::from(*x)))
}

fn f64_at(bytes: &[u8], at: usize) -> f64 {
    bytes.get(at..at + 8).and_then(|b| b.try_into().ok()).map_or(f64::NAN, f64::from_le_bytes)
}

/// The bytes of the table for `count` sub-blocks.
pub fn table_len(count: u32) -> u64 {
    TABLE_HEADER_LEN as u64 + u64::from(count) * TABLE_ENTRY_LEN as u64
}

/// The count in the first bytes of a block, checked against the block's length before anything is sized by it.
pub fn declared_count(head: &[u8], block_len: u32) -> Result<u32, SubBlockError> {
    if head.len() < TABLE_HEADER_LEN {
        return Err(SubBlockError::Short { len: u64::from(block_len) });
    }
    let declared = le(head, 0, 4) as u32;
    if declared == 0 || declared > MAX_SUBBLOCKS {
        return Err(SubBlockError::Count { declared });
    }
    if table_len(declared) > u64::from(block_len) {
        return Err(SubBlockError::Short { len: u64::from(block_len) });
    }
    Ok(declared)
}

/// Parses and checks a table. `bytes` holds at least the table; `block_len` is the block's stored length. Every count, offset and length is
pub fn parse_table(bytes: &[u8], block_len: u32) -> Result<SubBlockTable, SubBlockError> {
    let count = declared_count(bytes, block_len)?;
    let table_end = table_len(count);
    if (bytes.len() as u64) < table_end {
        return Err(SubBlockError::Short { len: u64::from(block_len) });
    }
    let codec = Codec::from_id(bytes[4]).ok_or(SubBlockError::Header)?;
    if bytes[5..TABLE_HEADER_LEN].iter().any(|b| *b != 0) {
        return Err(SubBlockError::Header);
    }
    let mut entries = Vec::with_capacity(count as usize);
    let mut next = table_end;
    for i in 0..count {
        let at = TABLE_HEADER_LEN + i as usize * TABLE_ENTRY_LEN;
        let e = &bytes[at..at + TABLE_ENTRY_LEN];
        let (offset, stored_length, decoded_length) = (le(e, 0, 4), le(e, 4, 4), le(e, 8, 4));
        let end = offset + stored_length;
        if stored_length == 0 || decoded_length == 0 || offset < next || end > u64::from(block_len) {
            return Err(SubBlockError::Range { index: i });
        }
        if codec == Codec::None && stored_length != decoded_length {
            return Err(SubBlockError::Length { index: i });
        }
        next = end;
        let entity_count = le(e, 12, 4) as u32;
        let mut b = [0f64; 4];
        for (k, slot) in b.iter_mut().enumerate() {
            *slot = check_value(f64_at(e, 16 + 8 * k)).map_err(|_| SubBlockError::Entry { index: i })?;
        }
        if entity_count == 0 || b[0] > b[2] || b[1] > b[3] {
            return Err(SubBlockError::Entry { index: i });
        }
        entries.push(SubBlockEntry {
            offset: offset as u32,
            stored_length: stored_length as u32,
            decoded_length: decoded_length as u32,
            count: entity_count,
            bounds: Bounds { min: [b[0], b[1]], max: [b[2], b[3]] },
            checksum: le(e, 48, 8),
        });
    }
    Ok(SubBlockTable { codec, entries })
}

/// Decodes one sub-block from its stored bytes, after the checksum of its entry.
pub fn decode_part(table: &SubBlockTable, index: usize, stored: &[u8]) -> Result<Vec<u8>, SubBlockError> {
    let entry = table.entries.get(index).ok_or(SubBlockError::Disagrees)?;
    if stored.len() as u64 != u64::from(entry.stored_length) || block_checksum(stored) != entry.checksum {
        return Err(SubBlockError::Checksum { index: index as u32 });
    }
    decompress(table.codec, stored, entry.decoded_length as usize).map_err(SubBlockError::Codec)
}

/// Lays out a block of kind 17: the table, then each part compressed alone with `codec`. A part that does not shrink under `codec`
pub fn encode(codec: Codec, parts: &[SubBlockPart]) -> Result<Vec<u8>, SubBlockError> {
    let count = u32::try_from(parts.len()).map_err(|_| SubBlockError::Count { declared: u32::MAX })?;
    if count == 0 || count > MAX_SUBBLOCKS {
        return Err(SubBlockError::Count { declared: count });
    }
    let mut stored: Vec<Vec<u8>> = parts.iter().map(|p| compress(codec, &p.decoded)).collect();
    let codec = if codec != Codec::None && stored.iter().zip(parts).all(|(s, p)| s.len() < p.decoded.len()) {
        codec
    } else {
        stored = parts.iter().map(|p| p.decoded.clone()).collect();
        Codec::None
    };
    let mut out = Vec::with_capacity(table_len(count) as usize);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&[codec.id(), 0, 0, 0]);
    let mut offset = table_len(count);
    for (s, p) in stored.iter().zip(parts) {
        let (stored_length, decoded_length) = (
            u32::try_from(s.len()).map_err(|_| SubBlockError::Range { index: 0 })?,
            u32::try_from(p.decoded.len()).map_err(|_| SubBlockError::Range { index: 0 })?,
        );
        out.extend_from_slice(
            &u32::try_from(offset).map_err(|_| SubBlockError::Range { index: 0 })?.to_le_bytes(),
        );
        out.extend_from_slice(&stored_length.to_le_bytes());
        out.extend_from_slice(&decoded_length.to_le_bytes());
        out.extend_from_slice(&p.count.to_le_bytes());
        for v in [p.bounds.min[0], p.bounds.min[1], p.bounds.max[0], p.bounds.max[1]] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&block_checksum(s).to_le_bytes());
        offset += u64::from(stored_length);
    }
    for s in &stored {
        out.extend_from_slice(s);
    }
    Ok(out)
}
