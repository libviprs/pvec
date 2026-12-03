//! Capability 27, `background_fill` (issue 324): hatch records whose paint is "the background", whatever the
//! viewer paints behind the drawing. The hatch record keeps its own colour (a wipeout writes the paper colour,
//! white), which is what a reader that does not know this stream draws.

use crate::error::ComponentError as E;
use crate::frame::Stream;
use crate::payloads::{R, W, into_stream};
use pvec_capabilities::{CapabilityId, Registry, ids};

type Res<T> = Result<T, E>;

/// Most hatch records one stream may list.
pub const MAX_BACKGROUND_FILLS: usize = 1 << 20;

/// Hatch records whose paint is "the background".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundFillStream {
    /// Hatch record indices, strictly ascending, each naming a solid hatch record.
    pub hatches: Vec<u32>,
}

impl BackgroundFillStream {
    /// The registry capability.
    pub const CAPABILITY: CapabilityId = ids::BACKGROUND_FILL;

    /// Whether a hatch record is painted as the background.
    pub fn is_background(&self, hatch: u32) -> bool {
        self.hatches.binary_search(&hatch).is_ok()
    }

    /// COMP-03 and COMP-28, shared by the writer and the reader.
    fn check(&self) -> Res<()> {
        if self.hatches.len() > MAX_BACKGROUND_FILLS {
            return Err(E::TooMany);
        }
        if self.hatches.windows(2).any(|w| w[0] >= w[1]) {
            return Err(E::NotAscending);
        }
        Ok(())
    }

    /// The payload bytes.
    pub fn encode(&self) -> Res<Vec<u8>> {
        self.check()?;
        let mut w = W::default();
        w.u32(self.hatches.len() as u32);
        self.hatches.iter().for_each(|h| w.u32(*h));
        Ok(w.0)
    }

    /// Reads a payload, which must be consumed exactly.
    pub fn decode(bytes: &[u8]) -> Res<BackgroundFillStream> {
        let mut r = R::new(bytes);
        let n = r.count(MAX_BACKGROUND_FILLS, 4)?;
        let hatches = (0..n).map(|_| r.u32()).collect::<Res<Vec<u32>>>()?;
        r.done()?;
        let s = BackgroundFillStream { hatches };
        s.check()?;
        Ok(s)
    }

    /// COMP-22: every index names a hatch record (`hatches` of them) that is a solid fill (`solid`).
    pub fn validate(&self, hatches: u32, solid: impl Fn(u32) -> bool) -> Res<()> {
        if self.hatches.iter().any(|h| *h >= hatches || !solid(*h)) {
            return Err(E::MissingItem);
        }
        Ok(())
    }

    /// The stream, with the version the registry gives this capability.
    pub fn into_stream(&self, registry: &Registry) -> Res<Stream> {
        into_stream(registry, Self::CAPABILITY, self.encode()?)
    }
}
