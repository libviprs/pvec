//! The component stream payloads. Each carries its own stream version, which is how ADR 0014 lets
//! them evolve without touching the geometry core.

pub use pvec_components::{
    BackgroundFillStream, ClipRecord, ClipRun, ClipStream, ElementClass, ElementEntry, EntityGeometry,
    EntityLink, EntityLinkStream, Fill, FillAssignment, FillPaintStream, FillRule, FillSource, FontClass,
    FontFace, FontRun, Gradient, GradientCoords, HatchStream, ItemKind, LAYER_FROZEN, LAYER_LOCKED,
    LAYER_OFF, LayerStream, LineStyleDef, LineStyleStream, Origin, PaintOrderStream, PaintRun,
    ProvenanceRecord, ProvenanceStream, RegionError, RegionKind, RegionRecord, SemanticClassStream,
    SkipReason, Skipped, SourceTag, Stop, Stream, StrokePaintStream, StrokeWidth, TextFontStream, TextStream,
    Tiling, TilingPrimitive,
};
