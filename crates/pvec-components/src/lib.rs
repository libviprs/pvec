//! Independent component streams (issue P3.7): layer, line style, text, hatch, source provenance and
//! reserved space for future DWG semantics, and since issue 217 the raster placement stream (ADR 0018). Since
//! issue 266 it also parses the calibration block of capability 22 (ADR 0019), a read-at-open payload like them,
//! and since issue 346 the source revision record of capability 29.
//!
//! Style, text and hatch evolve on a different schedule from the geometry mathematics, so they live
//! outside the geometry oracle. Each stream has its own registry capability id and semantic version
//! (`pvec-capabilities`), is optional by construction, refers to entities by `EntityId` and never embeds
//! a curve, and is framed so that a stream the reader does not know is stepped over by its declared
//! length without its payload being read ([`read_streams`]).
//!
//! This crate deliberately depends on neither `pvec-geometry` nor `pvec-codec`: nothing in it can reach a
//! curve, which is why a stream cannot change a geometry verdict. The tests prove the independence per
//! stream anyway. The byte layout is in `docs/COMPONENT_STREAMS.md`.

mod background;
mod calibration;
mod clip;
mod error;
mod fill_paint;
mod frame;
mod link;
mod paint;
mod payloads;
mod raster;
mod semantic;
mod source_revision;
mod text_font;

pub use background::{BackgroundFillStream, MAX_BACKGROUND_FILLS};
pub use calibration::{
    CALIBRATION_CAPABILITY, CALIBRATION_ERRORS, CALIBRATION_KIND, Calibration, CalibrationError,
    CalibrationExt, CalibrationRead, ControlPoint, CrsDefinition, CrsKind, DefinitionFormat, FitMethod,
    Georeference, MAX_CALIBRATION_BYTES, MAX_CALIBRATION_EXT_POINTS, MAX_CALIBRATION_POINTS, Provenance,
    ScaleClaim, Sourced, TransformKind, TypedPoint, ValueSource, WorldFrame, check_residual,
    decode_calibration, encode_calibration, read_calibration,
};
pub use clip::{
    ClipRecord, ClipRun, ClipStream, MAX_CLIP_BOUNDARY, MAX_CLIP_DEPTH, MAX_CLIP_RUNS, MAX_CLIPS,
};
pub use error::{ComponentError, StreamError};
pub use fill_paint::{
    FillAssignment, FillPaintStream, FillRule, FillSource, Gradient, GradientCoords, MAX_FILL_ASSIGNMENTS,
    MAX_GRADIENTS, MAX_PRIMITIVE_POINTS, MAX_STOPS, MAX_TILING_POINTS, MAX_TILING_PRIMITIVES, MAX_TILINGS,
    Stop, Tiling, TilingPrimitive,
};
pub use frame::{MAX_STREAMS, Opened, SkipReason, Skipped, Stream, encode_streams, read_streams};
pub use link::{EntityLink, EntityLinkStream, MAX_LINK_DESCRIPTION, MAX_LINKS, MAX_URI};
pub use paint::{
    ItemKind, MAX_PAINT_ITEMS, MAX_PAINT_RUNS, MAX_STROKE_ASSIGNMENTS, MAX_STROKE_COLOURS, PaintOrderStream,
    PaintRun, StrokePaintStream,
};
pub use payloads::{
    Fill, HatchRecord, HatchStream, LAYER_FROZEN, LAYER_LOCKED, LAYER_OFF, LayerStream, LineStyleDef,
    LineStyleStream, MAX_BOUNDARY, MAX_DASHES, MAX_HANDLE, MAX_NAME, MAX_RECORDS, MAX_TABLE, MAX_TEXT,
    ProvenanceRecord, ProvenanceStream, ReservedStream, StrokeWidth, TextRecord, TextStream,
};
pub use raster::{
    Band, MAX_RASTERS, PixelFormat, Placement, RASTER_CAPABILITY, RASTER_ERRORS, RasterError, RasterId,
    RasterRead, RasterSkip, TileCodec, decode_rasters, encode_rasters, read_rasters,
};
pub use semantic::{
    ElementClass, ElementEntry, EntityGeometry, MAX_HOLES, Origin, RegionError, RegionKind, RegionRecord,
    SemanticClassStream, SemanticRead, SourceTag,
};
pub use source_revision::{
    MAX_SOURCE_LABEL, MAX_SOURCE_REVISION_BYTES, SOURCE_REVISION_CAPABILITY, SOURCE_REVISION_KIND,
    SourceRevision, SourceRevisionError, decode_source_revision, encode_source_revision,
};
pub use text_font::{
    FontClass, FontFace, FontRun, MAX_FONT_FACES, MAX_FONT_NAME, MAX_FONT_RUNS, TextFontStream,
};
