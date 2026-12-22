use crate::error::ComponentError as E;
use crate::frame::Stream;
use crate::payloads::{R, TextStream, W, into_stream};
use pvec_capabilities::{CapabilityId, Registry, ids};

type Res<T> = Result<T, E>;

/// Most faces in one stream.
pub const MAX_FONT_FACES: usize = 4_096;
/// Most runs in one stream.
pub const MAX_FONT_RUNS: usize = 1 << 20;
/// Longest face name, in bytes.
pub const MAX_FONT_NAME: usize = 127;

const BOLD: u8 = 1;
const ITALIC: u8 = 2;
const NARROW: u8 = 4;

/// The family a face belongs to, what a viewer falls back on when it does not know the name.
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
    /// Symbol or dingbat.
    Symbol,
    /// A stroke font, an SHX one for instance.
    Stroke,
}

impl FontClass {
    fn tag(self) -> u8 {
        match self {
            FontClass::Unknown => 0,
            FontClass::Sans => 1,
            FontClass::Serif => 2,
            FontClass::Monospace => 3,
            FontClass::Script => 4,
            FontClass::Symbol => 5,
            FontClass::Stroke => 6,
        }
    }

    fn from_tag(tag: u8) -> Res<FontClass> {
        match tag {
            0 => Ok(FontClass::Unknown),
            1 => Ok(FontClass::Sans),
            2 => Ok(FontClass::Serif),
            3 => Ok(FontClass::Monospace),
            4 => Ok(FontClass::Script),
            5 => Ok(FontClass::Symbol),
            6 => Ok(FontClass::Stroke),
            t => Err(E::BadTag(u32::from(t))),
        }
    }
}

/// One face: the class and the three flags every viewer can honour, two numbers that refine them, and a name hint.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FontFace {
    /// The family.
    pub class: FontClass,
    /// Bold. Regular is all three flags clear.
    pub bold: bool,
    /// Italic or oblique.
    pub italic: bool,
    /// Narrow or condensed.
    pub narrow: bool,
    /// 0 when not stated, else 1 to 1,000, and 600 or more exactly when `bold`.
    pub weight: u16,
    /// Percent of the normal width, 0 when not stated, else 25 to 400, and 90 or less exactly when `narrow`.
    pub width: u16,
    /// The base font name without its subset tag, possibly empty, at most 127 bytes with no control or bidi
    /// character. A hint to match against names the viewer knows, never a path, a URL or a font string.
    pub name: String,
}

/// Consecutive text records drawn in one face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontRun {
    /// The index of the first record in the text stream.
    pub first: u32,
    /// How many records, at least one.
    pub count: u32,
    /// The index of the face.
    pub face: u32,
}

/// The faces of the text stream (capability 32, ADR 0025). A record no run names has no font.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextFontStream {
    /// The faces, 1 to 4,096.
    pub faces: Vec<FontFace>,
    /// The runs, 1 to 2^20, strictly ascending with no overlap.
    pub runs: Vec<FontRun>,
}

fn check_face(f: &FontFace) -> Res<()> {
    if f.name.len() > MAX_FONT_NAME {
        return Err(E::TooLong);
    }
    let bidi = |c: char| matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    if f.name.chars().any(|c| c.is_control() || bidi(c)) {
        return Err(E::BadFontName);
    }
    if f.weight != 0 && (f.weight > 1_000 || (f.weight >= 600) != f.bold) {
        return Err(E::ContradictoryFace);
    }
    if f.width != 0 && (!(25..=400).contains(&f.width) || (f.width <= 90) != f.narrow) {
        return Err(E::ContradictoryFace);
    }
    Ok(())
}

impl TextFontStream {
    /// The registry capability.
    pub const CAPABILITY: CapabilityId = ids::TEXT_FONT;

    fn check(&self) -> Res<()> {
        for (n, max) in [(self.faces.len(), MAX_FONT_FACES), (self.runs.len(), MAX_FONT_RUNS)] {
            if n == 0 {
                return Err(E::BadCount);
            }
            if n > max {
                return Err(E::TooMany);
            }
        }
        self.faces.iter().try_for_each(check_face)?;
        let mut end = 0u32;
        for (i, r) in self.runs.iter().enumerate() {
            if r.count == 0 {
                return Err(E::BadCount);
            }
            if r.face as usize >= self.faces.len() {
                return Err(E::IndexOutOfRange);
            }
            if i > 0 && r.first < end {
                return Err(E::NotAscending);
            }
            end = r.first.checked_add(r.count).ok_or(E::BadCount)?;
        }
        Ok(())
    }

    /// The payload bytes.
    pub fn encode(&self) -> Res<Vec<u8>> {
        self.check()?;
        let mut w = W::default();
        w.u32(self.faces.len() as u32);
        w.u32(self.runs.len() as u32);
        for f in &self.faces {
            w.u8(f.class.tag());
            w.u8((u8::from(f.bold) * BOLD) | (u8::from(f.italic) * ITALIC) | (u8::from(f.narrow) * NARROW));
            w.u16(f.weight);
            w.u16(f.width);
            w.u16(f.name.len() as u16);
            w.0.extend_from_slice(f.name.as_bytes());
        }
        for r in &self.runs {
            w.u32(r.first);
            w.u32(r.count);
            w.u32(r.face);
        }
        Ok(w.0)
    }

    /// Reads a payload, which must be consumed exactly.
    pub fn decode(bytes: &[u8]) -> Res<TextFontStream> {
        let mut r = R::new(bytes);
        let (face_count, run_count) = (r.u32()? as usize, r.u32()? as usize);
        if face_count > MAX_FONT_FACES || run_count > MAX_FONT_RUNS {
            return Err(E::TooMany);
        }
        if face_count * 8 + run_count * 12 > r.left() {
            return Err(E::Truncated);
        }
        let mut faces = Vec::with_capacity(face_count);
        for _ in 0..face_count {
            let class = FontClass::from_tag(r.u8()?)?;
            let flags = r.u8()?;
            if flags & !(BOLD | ITALIC | NARROW) != 0 {
                return Err(E::ReservedNotZero);
            }
            let (weight, width, len) = (r.u16()?, r.u16()?, r.u16()? as usize);
            if len > MAX_FONT_NAME {
                return Err(E::TooLong);
            }
            let name = String::from_utf8(r.take(len)?.to_vec()).map_err(|_| E::BadUtf8)?;
            let (bold, italic, narrow) = (flags & BOLD != 0, flags & ITALIC != 0, flags & NARROW != 0);
            faces.push(FontFace { class, bold, italic, narrow, weight, width, name });
        }
        let mut runs = Vec::with_capacity(run_count);
        for _ in 0..run_count {
            runs.push(FontRun { first: r.u32()?, count: r.u32()?, face: r.u32()? });
        }
        r.done()?;
        let s = TextFontStream { faces, runs };
        s.check()?;
        Ok(s)
    }

    /// COMP-22: every run lies inside the text stream it describes.
    pub fn validate(&self, text: &TextStream) -> Res<()> {
        let records = text.records.len() as u64;
        if self.runs.iter().any(|r| u64::from(r.first) + u64::from(r.count) > records) {
            return Err(E::MissingItem);
        }
        Ok(())
    }

    /// The stream, with the version the registry gives this capability.
    pub fn into_stream(&self, registry: &Registry) -> Res<Stream> {
        into_stream(registry, Self::CAPABILITY, self.encode()?)
    }
}
