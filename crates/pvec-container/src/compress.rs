//! Per-block compression (issue P4.6).
//!
//! Blocks compress independently or range streaming stops working: a reader that wants one block
//! decompresses one block. The codec id is in the block's directory entry, so different kinds of block may
//! use different codecs and an uncompressed block (codec 0) stays legal. The codecs are the candidates of
//! ADR 0006, both pure Rust: an LZ4 block and raw deflate. `docs/spikes/04-6-compression.md` has the
//! measurement and the decision on which the writer uses by default.
//!
//! Decompression is where a hostile file is cheapest to make expensive, so it is bounded twice. The
//! reader refuses a descriptor whose declared decoded length is above the expansion ratio before the
//! length is reserved (`limits.rs`), and [`decompress_into`] is given a slice of that declared length and stops there:
//! a stream that would write more is [`CodecError::Overrun`], never an allocation of what it wanted, and a
//! stream that ends short is [`CodecError::Short`], never a short block.

use crate::directory::BlockKind;
use crate::limits::Limits;
use lz4_flex::block::DecompressError;
use miniz_oxide::inflate::TINFLStatus;

/// The deflate level: the one miniz_oxide documents as the default balance. It is fixed, not a
/// parameter, so the same input is the same bytes (a changed level is a changed artifact).
const DEFLATE_LEVEL: u8 = 6;

/// A codec id, as written in the `codec` byte of a directory entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Codec {
    /// Stored as it is.
    None,
    /// An LZ4 block, with no size prefix: the decoded length is in the directory entry.
    Lz4,
    /// Raw deflate, with no zlib or gzip wrapper.
    Deflate,
}

impl Codec {
    /// Every codec, in id order.
    pub const ALL: [Codec; 3] = [Codec::None, Codec::Lz4, Codec::Deflate];

    /// The id stored in the file.
    pub fn id(self) -> u8 {
        match self {
            Codec::None => 0,
            Codec::Lz4 => 1,
            Codec::Deflate => 2,
        }
    }

    /// The codec for an id.
    pub fn from_id(id: u8) -> Option<Codec> {
        Codec::ALL.into_iter().find(|c| c.id() == id)
    }

    /// A short name.
    pub fn name(self) -> &'static str {
        match self {
            Codec::None => "none",
            Codec::Lz4 => "lz4",
            Codec::Deflate => "deflate",
        }
    }
}

/// Why a block could not be decompressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CodecError {
    /// The decoder had more to write than the declared length.
    Overrun {
        /// The declared length.
        declared: u64,
    },
    /// The decoder finished short of the declared length.
    Short {
        /// The declared length.
        declared: u64,
        /// What it produced.
        got: u64,
    },
    /// The stream is not valid for the codec.
    Malformed,
}

impl CodecError {
    /// The rule identifier of `docs/CONTAINER.md`.
    pub fn rule(&self) -> &'static str {
        match self {
            CodecError::Overrun { .. } => "CODEC-01",
            CodecError::Short { .. } => "CODEC-02",
            CodecError::Malformed => "CODEC-03",
        }
    }
}

/// The refusals, rule by rule.
pub const CODEC_RULES: &[(&str, &str)] = &[
    (
        "CODEC-01",
        "a stream that has more to write than the length its descriptor declares (it is stopped at that length)",
    ),
    ("CODEC-02", "a stream that ends short of the length its descriptor declares"),
    ("CODEC-03", "a stream that is not valid for its codec"),
];

impl core::fmt::Display for CodecError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let rule = self.rule();
        match self {
            CodecError::Overrun { declared } => {
                write!(
                    f,
                    "{rule}: the stream has more to write than the {declared} bytes its descriptor declares"
                )
            }
            CodecError::Short { declared, got } => {
                write!(
                    f,
                    "{rule}: the stream ends after {got} of the {declared} bytes its descriptor declares"
                )
            }
            CodecError::Malformed => write!(f, "{rule}: the stream is not valid for its codec"),
        }
    }
}

impl std::error::Error for CodecError {}

/// Compresses `bytes`. The same bytes give the same output for a given version of the codec crate
/// (`Cargo.lock` pins it) and a given pointer width: both codecs are integer code with no dependence on the
/// host's byte order or floating point, but `lz4_flex` picks a different match finder on 32-bit targets, so
/// a wasm32 writer's LZ4 output is not a 64-bit writer's.
pub fn compress(codec: Codec, bytes: &[u8]) -> Vec<u8> {
    match codec {
        Codec::None => bytes.to_vec(),
        Codec::Lz4 => lz4_flex::block::compress(bytes),
        Codec::Deflate => miniz_oxide::deflate::compress_to_vec(bytes, DEFLATE_LEVEL),
    }
}

/// Decompresses `stored` into `out`, whose length is the declared decoded length.
///
/// The caller has already held that length to its limits and reserved it; this writes nowhere else. A stream
/// that has more to write than `out` holds is [`CodecError::Overrun`], one that ends short is
/// [`CodecError::Short`] (what it wrote is in `out`, the rest untouched), and anything the codec cannot
/// parse is [`CodecError::Malformed`]. It does not panic on any input.
pub fn decompress_into(codec: Codec, stored: &[u8], out: &mut [u8]) -> Result<(), CodecError> {
    let declared = out.len();
    let declared64 = declared as u64;
    match codec {
        Codec::None => match stored.len().cmp(&declared) {
            core::cmp::Ordering::Equal => {
                out.copy_from_slice(stored);
                Ok(())
            }
            core::cmp::Ordering::Greater => Err(CodecError::Overrun { declared: declared64 }),
            core::cmp::Ordering::Less => {
                Err(CodecError::Short { declared: declared64, got: stored.len() as u64 })
            }
        },
        Codec::Lz4 => match lz4_flex::block::decompress_into(stored, out) {
            Ok(n) if n == declared => Ok(()),
            Ok(n) => Err(CodecError::Short { declared: declared64, got: n as u64 }),
            Err(DecompressError::OutputTooSmall { .. }) => Err(CodecError::Overrun { declared: declared64 }),
            Err(_) => Err(CodecError::Malformed),
        },
        Codec::Deflate => {
            use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};
            // raw deflate (no zlib header), into a buffer that does not wrap
            let flags = inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
            let mut state = Box::<DecompressorOxide>::default();
            let (status, _, written) = decompress(&mut state, stored, out, 0, flags);
            match status {
                TINFLStatus::Done if written == declared => Ok(()),
                TINFLStatus::Done => Err(CodecError::Short { declared: declared64, got: written as u64 }),
                TINFLStatus::HasMoreOutput => Err(CodecError::Overrun { declared: declared64 }),
                _ => Err(CodecError::Malformed),
            }
        }
    }
}

/// Decompresses `stored` into a new vector of exactly `declared` bytes, with the verdicts of
/// [`decompress_into`]. The reader decodes into aligned storage and does not call this; it is for callers
/// that want the bytes owned.
pub fn decompress(codec: Codec, stored: &[u8], declared: usize) -> Result<Vec<u8>, CodecError> {
    if declared as u64 > u64::from(Limits::DEFAULT.max_block_bytes) {
        return Err(CodecError::Overrun { declared: declared as u64 });
    }
    let mut out = vec![0u8; declared];
    decompress_into(codec, stored, &mut out).map(|()| out)
}

/// Compresses `bytes` with `codec` and returns what a writer stores: the compressed stream and `codec` when
/// that is smaller than the input, and the input as it is, with [`Codec::None`], when it is not. An
/// uncompressed block is always legal, so a block that does not shrink is not made larger by trying.
pub fn pack(codec: Codec, bytes: Vec<u8>) -> (Codec, Vec<u8>) {
    if codec == Codec::None {
        return (Codec::None, bytes);
    }
    let packed = compress(codec, &bytes);
    if packed.len() < bytes.len() { (codec, packed) } else { (Codec::None, bytes) }
}

/// Which codec each kind of block is written with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodecPolicy {
    /// Hot geometry blocks.
    pub hot: Codec,
    /// The advanced curve record block.
    pub records: Codec,
    /// The payload arenas.
    pub arena: Codec,
    /// The component stream set.
    pub components: Codec,
}

impl CodecPolicy {
    /// Nothing compressed, bar the Tier 0 blocks, which are always LZ4 (see [`CodecPolicy::for_kind`]).
    pub const NONE: CodecPolicy =
        CodecPolicy { hot: Codec::None, records: Codec::None, arena: Codec::None, components: Codec::None };

    /// What `docs/spikes/04-6-compression.md` recommends for anything served over HTTP: LZ4 for every
    /// kind. It is not the default either: P8.6 measured the default against it (`docs/bench/TUNING.md`).
    pub const RECOMMENDED: CodecPolicy =
        CodecPolicy { hot: Codec::Lz4, records: Codec::Lz4, arena: Codec::Lz4, components: Codec::Lz4 };

    /// One codec for every kind.
    pub fn uniform(codec: Codec) -> CodecPolicy {
        CodecPolicy { hot: codec, records: codec, arena: codec, components: codec }
    }

    /// The codec for a kind of block.
    pub fn for_kind(&self, kind: BlockKind) -> Codec {
        match kind {
            BlockKind::Hot => self.hot,
            BlockKind::Records => self.records,
            BlockKind::Arena => self.arena,
            BlockKind::Components => self.components,
            // the spatial directory is the one block every query opens, so it is read in a single range
            // and costs no decode work: it is always stored as it is
            BlockKind::SpatialDirectory => Codec::None,
            // its index is one range and its pages are ranges of their own, so it is stored as it is
            BlockKind::Straddlers => Codec::None,
            // the reference arrays are small next to the payload they point at and are read whole, once
            BlockKind::CellRefs => Codec::None,
            // a leaf's Tier 0 is fetched whole in one range and previews carry vertices and origins that
            // repeat, so it is compressed whatever the policy says about the other kinds: on a million
            // entities LZ4 stores 0.795 of the raw bytes and deflate 0.666 (`docs/STREAMING.md` section
            // 4.7). It was LZ4 until P8.6, for the decode time of a leaf; with leaves of 32,768 entities the
            // link dominates, and the 5 Mbit/s Tier 0 of architectural-1e6 is 0.4 s shorter with deflate
            BlockKind::Tier0 => Codec::Deflate,
        }
    }
}

/// The default P8.6 settled on, class by class. Hot geometry blocks are deflate: the progressive benchmark
/// moves 5.5 MB of exact data per viewport on a million entities, which is 1.8 s of a 25 Mbit/s link before
/// the round trips, and deflate stores 0.34 of the raw bytes where LZ4 stores 0.52, at about a fifth of the
/// decode speed that is still hundreds of MB/s, far past the link. The advanced records and arenas are LZ4:
/// a viewport reads all of them, so the decode time counts at once, and no threshold is judged on them.
/// Component streams are left as they are, because nothing in the corpus measured them (P8.6 does not tune
/// what no benchmark measured).
impl Default for CodecPolicy {
    fn default() -> CodecPolicy {
        CodecPolicy { hot: Codec::Deflate, records: Codec::Lz4, arena: Codec::Lz4, components: Codec::None }
    }
}
