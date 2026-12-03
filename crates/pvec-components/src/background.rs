//! Capability 27, `background_fill` (issue 324). Stub: the codec is written after the red tests.

use crate::error::ComponentError as E;
use crate::frame::Stream;
use pvec_capabilities::{CapabilityId, Registry, ids};

type Res<T> = Result<T, E>;

/// Most hatch records one stream may list.
pub const MAX_BACKGROUND_FILLS: usize = 1 << 20;

/// Hatch records whose paint is "the background".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundFillStream {
    /// Hatch record indices, strictly ascending.
    pub hatches: Vec<u32>,
}

impl BackgroundFillStream {
    /// The registry capability.
    pub const CAPABILITY: CapabilityId = ids::BACKGROUND_FILL;

    /// Whether a hatch record is painted as the background.
    pub fn is_background(&self, _hatch: u32) -> bool {
        false
    }

    /// The payload bytes.
    pub fn encode(&self) -> Res<Vec<u8>> {
        Ok(Vec::new())
    }

    /// Reads a payload, which must be consumed exactly.
    pub fn decode(_bytes: &[u8]) -> Res<BackgroundFillStream> {
        Err(E::Truncated)
    }

    /// COMP-22: every index names a solid hatch record.
    pub fn validate(&self, _hatches: u32, _solid: impl Fn(u32) -> bool) -> Res<()> {
        Ok(())
    }

    /// The stream, with the version the registry gives this capability.
    pub fn into_stream(&self, _registry: &Registry) -> Res<Stream> {
        Err(E::Truncated)
    }
}
