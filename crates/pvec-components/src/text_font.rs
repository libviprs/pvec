use crate::error::ComponentError as E;
use crate::frame::Stream;
use crate::payloads::TextStream;
use pvec_capabilities::{CapabilityId, Registry, ids};

type Res<T> = Result<T, E>;

/// Most faces in one stream.
pub const MAX_FONT_FACES: usize = 4_096;
/// Most runs in one stream.
pub const MAX_FONT_RUNS: usize = 1 << 20;
/// Longest face name, in bytes.
pub const MAX_FONT_NAME: usize = 127;

/// The family a face belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontClass {
    /// Not stated.
    Unknown,
    /// Sans serif.
    Sans,
    /// Serif.
    Serif,
    /// Fixed pitch.
    Monospace,
    /// Script.
    Script,
    /// Symbol.
    Symbol,
    /// A stroke font such as an SHX one.
    Stroke,
}

/// One face.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FontFace {
    /// The family.
    pub class: FontClass,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Narrow.
    pub narrow: bool,
    /// Weight.
    pub weight: u16,
    /// Width.
    pub width: u16,
    /// Name.
    pub name: String,
}

/// Text records that share a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontRun {
    /// First record.
    pub first: u32,
    /// Records.
    pub count: u32,
    /// Face.
    pub face: u32,
}

/// Faces and runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextFontStream {
    /// Faces.
    pub faces: Vec<FontFace>,
    /// Runs.
    pub runs: Vec<FontRun>,
}

impl TextFontStream {
    /// The registry capability.
    pub const CAPABILITY: CapabilityId = ids::TEXT_FONT;

    /// The payload bytes.
    pub fn encode(&self) -> Res<Vec<u8>> {
        Err(E::Truncated)
    }

    /// Reads a payload.
    pub fn decode(_bytes: &[u8]) -> Res<TextFontStream> {
        Err(E::Truncated)
    }

    /// COMP-22.
    pub fn validate(&self, _text: &TextStream) -> Res<()> {
        Ok(())
    }

    /// The stream.
    pub fn into_stream(&self, _registry: &Registry) -> Res<Stream> {
        Err(E::Truncated)
    }
}
