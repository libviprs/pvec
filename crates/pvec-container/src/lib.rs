//! The container prefix of a `.pvec` file (issue P4.1): the fixed header and the artifact manifest.
//!
//! Everything here parses from a byte slice that the caller fetched with one bounded range read, and
//! every offset and length is checked against the artifact length before it is used. The encoding is
//! the one chosen by ADR 0003 (a custom block container) and written down in `docs/CONTAINER.md`.
//!
//! [`blocks`] holds the blocks the directories point at; the first is the hot type-batched immediate
//! geometry block (issue P4.2). [`directory`] is the block directory and [`writer`] the deterministic
//! writer that puts it all together (issue P4.4).

pub mod blocks;
pub mod compress;
pub mod directory;
mod engine;
pub mod error;
pub mod header;
pub mod identity;
pub mod identity_spill;
pub mod integrity;
pub mod limits;
pub mod manifest;
pub mod negotiate;
pub mod reader;
pub mod source;
pub mod spec;
pub mod spill;
pub mod spill_writer;
pub mod writer;
mod writer_doc;

pub use error::ContainerError;
pub use header::{ChecksumAlgorithm, Header};
pub use limits::{Accountant, LimitExceeded, LimitKind, Limits};
pub use manifest::{Bounds, ByteRange, DirectoryPointer, LengthUnit, Manifest, Metadata};
pub use reader::{AsyncContainerReader, BlockId, ContainerReader, ReadError, ReaderConfig};
