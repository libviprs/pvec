//! The container prefix of a `.pvec` file (issue P4.1): the fixed header and the artifact manifest.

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
pub mod subblocks;
pub mod writer;
mod writer_doc;

pub use error::ContainerError;
pub use header::{ChecksumAlgorithm, Header};
pub use limits::{Accountant, LimitExceeded, LimitKind, Limits};
pub use manifest::{Bounds, ByteRange, DirectoryPointer, LengthUnit, Manifest, Metadata};
pub use reader::{AsyncContainerReader, BlockId, ContainerReader, ReadError, ReaderConfig};
