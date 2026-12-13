//! The source revision record (issue 346, EPIC E): what the artifact was compiled from, in one block of kind 12 that
//! capability 29 owns.
//!
//! The record is read whole at open and is small, so it is parsed here next to the calibration, the other
//! read-at-open payload, and not in the container. It is a claim by the producer and nothing in the file depends on
//! it: a reader that does not know capability 29 skips the block and reads the same geometry. The byte layout is
//! `docs/SOURCE_REVISION.md`.
//!
//! The rules refuse the record and never the file: [`SourceRevisionError`] carries the `SRC-NN` rule or LIMIT-19.

use pvec_capabilities::CapabilityId;
use std::fmt;

/// The registry capability of the record: the next dense id after `entity_link` (28).
pub const SOURCE_REVISION_CAPABILITY: CapabilityId = CapabilityId::new(29);

/// The block kind capability 29 owns (`docs/CONTAINER.md` chapter 4).
pub const SOURCE_REVISION_KIND: u16 = 12;

/// LIMIT-19: the most bytes the block may be stored as or decode to. `Limits::max_source_revision_bytes` of
/// `pvec-container` takes its default from this; the largest record the rules allow is 333 bytes.
pub const MAX_SOURCE_REVISION_BYTES: u32 = 1_024;

/// The longest label, in bytes (SRC-03).
pub const MAX_SOURCE_LABEL: usize = 255;

/// The version this build writes and reads.
const VERSION: u16 = 1;
/// version, source kind, source length, source digest, producer parameters, label length.
const FIXED: usize = 2 + 2 + 8 + 32 + 32 + 2;

/// What an artifact was compiled from: the source bytes as the producer read them, and the conversion parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SourceRevision {
    /// SHA-256 of the source bytes as the producer read them.
    pub source_digest: [u8; 32],
    /// The length of the source, in bytes.
    pub source_length: u64,
    /// SHA-256 of the canonical conversion parameters (profile, layout name, tolerances).
    pub producer_params: [u8; 32],
    /// The producer's namespace, as in the provenance stream.
    pub source_kind: u16,
    /// Up to 255 bytes of UTF-8 for display (a file name or a document id, the producer's choice), empty for none.
    pub label: String,
}

impl SourceRevision {
    /// A record from its five fields, which is the only way to build one outside this crate.
    pub fn new(
        source_digest: [u8; 32],
        source_length: u64,
        producer_params: [u8; 32],
        source_kind: u16,
        label: String,
    ) -> SourceRevision {
        SourceRevision { source_digest, source_length, producer_params, source_kind, label }
    }
}

/// Why a source revision record was refused. The record is, and the file is not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SourceRevisionError {
    /// LIMIT-19: the block is larger than the ceiling.
    TooLarge {
        /// The block's length.
        declared: u64,
    },
    /// SRC-01: the bytes end before the fixed part or the label does.
    Truncated,
    /// SRC-02: a version this reader does not know. Nothing may rewrite the block.
    UnknownVersion {
        /// The block's version.
        version: u16,
    },
    /// SRC-03: a label over 255 bytes.
    LabelTooLong,
    /// SRC-04: a label that is not UTF-8.
    LabelNotUtf8,
    /// SRC-05: bytes left over after the label.
    Trailing,
    /// SRC-06: a second kind 12 block, or a kind 12 entry with `cell`, `subtype` or a flag set.
    Directory,
}

impl SourceRevisionError {
    /// The rule identifier.
    pub fn rule(&self) -> &'static str {
        match self {
            SourceRevisionError::TooLarge { .. } => "LIMIT-19",
            SourceRevisionError::Truncated => "SRC-01",
            SourceRevisionError::UnknownVersion { .. } => "SRC-02",
            SourceRevisionError::LabelTooLong => "SRC-03",
            SourceRevisionError::LabelNotUtf8 => "SRC-04",
            SourceRevisionError::Trailing => "SRC-05",
            SourceRevisionError::Directory => "SRC-06",
        }
    }
}

impl fmt::Display for SourceRevisionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let r = self.rule();
        match self {
            SourceRevisionError::TooLarge { declared } => write!(
                f,
                "the source revision block is {declared} bytes against the format's ceiling of {MAX_SOURCE_REVISION_BYTES} ({r})"
            ),
            SourceRevisionError::Truncated => write!(f, "the source revision ends too soon ({r})"),
            SourceRevisionError::UnknownVersion { version } => {
                write!(f, "the source revision is version {version}, which this reader does not know ({r})")
            }
            SourceRevisionError::LabelTooLong => {
                write!(f, "the source revision label is over {MAX_SOURCE_LABEL} bytes ({r})")
            }
            SourceRevisionError::LabelNotUtf8 => write!(f, "the source revision label is not UTF-8 ({r})"),
            SourceRevisionError::Trailing => write!(f, "the source revision has bytes after its label ({r})"),
            SourceRevisionError::Directory => write!(
                f,
                "the file has a second source revision block, or one with a cell, subtype or flag set ({r})"
            ),
        }
    }
}

impl std::error::Error for SourceRevisionError {}

/// The bytes of a record: the version, the producer's namespace, the source length, the two digests, the label's
/// length and the label, all little-endian. A label a reader would refuse is refused here.
pub fn encode_source_revision(r: &SourceRevision) -> Result<Vec<u8>, SourceRevisionError> {
    if r.label.len() > MAX_SOURCE_LABEL {
        return Err(SourceRevisionError::LabelTooLong);
    }
    let mut out = Vec::with_capacity(FIXED + r.label.len());
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&r.source_kind.to_le_bytes());
    out.extend_from_slice(&r.source_length.to_le_bytes());
    out.extend_from_slice(&r.source_digest);
    out.extend_from_slice(&r.producer_params);
    out.extend_from_slice(&(r.label.len() as u16).to_le_bytes());
    out.extend_from_slice(r.label.as_bytes());
    Ok(out)
}

/// Parses a record. The size is held to LIMIT-19 before anything is read, the version to 1, and every length
/// against the bytes that are there, so no input can make this panic or allocate more than 255 bytes.
pub fn decode_source_revision(bytes: &[u8]) -> Result<SourceRevision, SourceRevisionError> {
    use SourceRevisionError as E;
    if bytes.len() > MAX_SOURCE_REVISION_BYTES as usize {
        return Err(E::TooLarge { declared: bytes.len() as u64 });
    }
    if bytes.len() < FIXED {
        return Err(E::Truncated);
    }
    let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    match u16_at(0) {
        VERSION => {}
        version => return Err(E::UnknownVersion { version }),
    }
    let label_len = usize::from(u16_at(FIXED - 2));
    if label_len > MAX_SOURCE_LABEL {
        return Err(E::LabelTooLong);
    }
    let label = bytes.get(FIXED..FIXED + label_len).ok_or(E::Truncated)?;
    if bytes.len() != FIXED + label_len {
        return Err(E::Trailing);
    }
    Ok(SourceRevision {
        source_kind: u16_at(2),
        source_length: u64::from_le_bytes(bytes[4..12].try_into().expect("eight bytes")),
        source_digest: bytes[12..44].try_into().expect("thirty-two bytes"),
        producer_params: bytes[44..76].try_into().expect("thirty-two bytes"),
        label: std::str::from_utf8(label).map_err(|_| E::LabelNotUtf8)?.to_string(),
    })
}
