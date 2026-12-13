//! The artifact descriptor: what a host keys a document by, read together at open (issue #346, promoted by #348).

use crate::{CapabilityId, PvecError, PvecReader};
pub use pvec_components::SourceRevision;

/// What a host keys a document by, read together at open (grouping: these seven are asked for at once, and
/// `block_checksum` is the key of a block a host caches by content). Everything in it was in the file already, none of
/// it is computed from the geometry.
///
/// XXH3 is not a security hash: `block_checksum` is for catching rot in a cache, and trust comes from
/// `artifact_digest`, which covers the checksum table.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ArtifactDescriptor {
    /// The SHA-256 over the header, the directory and the block checksums, when the file is sealed.
    pub artifact_digest: Option<[u8; 32]>,
    /// What the artifact was compiled from, when the file carries a record and this reader reads capability 29.
    pub source: Option<SourceRevision>,
    /// The container version of the file's header, major, minor and 0.
    pub format: (u16, u16, u16),
    /// The capabilities the file declares, in id order.
    pub capabilities: Vec<CapabilityId>,
    /// The declared capabilities this reader stepped over, in id order.
    pub skipped: Vec<CapabilityId>,
    /// Metres in one source unit (the manifest's unit, never the calibration's).
    pub metres_per_unit: f64,
    /// Whether the file carries a calibration this reader read.
    pub calibrated: bool,
}

impl PvecReader {
    /// The descriptor of the file. A source revision record the rules refuse (`SRC-NN` or `LIMIT-19`) is an error
    /// with its rule, as a refused calibration is for `calibration`; the geometry does not depend on it.
    pub fn descriptor(&self) -> Result<ArtifactDescriptor, PvecError> {
        let header = self.inner.header();
        Ok(ArtifactDescriptor {
            artifact_digest: self.inner.manifest().artifact_digest,
            source: self.inner.source_revision().map_err(|e| PvecError::Read { rule: e.rule() })?,
            format: (header.major, header.minor, 0),
            capabilities: self.manifest().capabilities.clone(),
            skipped: self
                .inner
                .partial_open()
                .map(|p| p.capabilities.iter().map(|c| c.id).collect())
                .unwrap_or_default(),
            metres_per_unit: self.manifest().metres_per_unit,
            calibrated: matches!(self.inner.calibration(), Ok(Some(_))),
        })
    }

    /// The stored checksum (XXH3-64) of block `block`, for a host that caches blocks by content. `None` when the file
    /// has no checksum table or no such block. Each call is one eight byte range request, counted in the reader's
    /// request statistics.
    pub fn block_checksum(&self, block: u32) -> Option<u64> {
        self.inner.block_checksum(block)
    }
}
