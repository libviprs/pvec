# The `pvec` facade API (issue P7.1)

The `pvec` crate is what a consumer outside this workspace depends on. It exposes curve semantics and
nothing of the block encoding, so the encoding can be replaced without a major version.

## Frozen intent (stable)

`PvecReader`, `PvecWriter`, `Manifest`, `CapabilityId`, `EntityId`, `Curve`, `CurveRef`, `Domain`,
`Bounds2`, `Transform2` and `PvecError`, plus the component payloads under `pvec::components`
(`LayerStream`, `LineStyleStream`, `TextStream`, `HatchStream`, `ProvenanceStream`,
`SemanticClassStream`, `Fill`, `Stream`, `Skipped`).

Until P8.7 these are stable intent: `public-api.txt` is checked by `tests/public_api.rs`, so any add,
remove, rename or re-sign turns it red and has to be reviewed. After P8.7 a change is a major version.
Each component stream carries its own stream version (ADR 0014), and that is its versioning unit.
`PvecError` is `#[non_exhaustive]` and carries rules as text, so no container type is reachable.

## Picking (issue P7.5)

`PickIndex`, `PickTolerance`, `Pick`, `RectMode`, `EntityIdBatch` and `Point2` answer spatial queries with
file-local `EntityId`s and source-space bounds. Hit testing on exact geometry is analytic, never against a
tessellation, and a Tier 0 preview and its exact replacement answer with the same id and bounds. The
tolerance is in screen pixels and converts through the scale of a `Transform2`. `EntityIdBatch` is one
flat `u32` array. `fill_from_reader` fills the index with every entity of the file and `fill_region` with the entities of the cells whose blocks touch a rectangle, reading only those blocks. A query then looks only at the entries in the grid cells it touches, so it does not scan the index, and `last_query_examined` says how many it looked at. The caller can still insert entries by hand, and the index refuses any id the file's entity count does not cover. The anisotropic screen context of
P7.2 and the full packed layout of P7.3 are not here yet.
## Reading curves back

`PvecReader::entities()` returns every entity as `(EntityId, Curve)` in ascending id order. A curve
comes back as the kind that describes it: a Bezier curve is stored as a B-spline and is read as one,
a stored segment is a trimmed line, a circle or ellipse arc is a trimmed conic. Writing what was read
writes the same bytes, which `tests/public_roundtrip.rs` checks on the P2.4 canonical fixtures
(writer, reader, writer). One limit remains: a composite whose segments are trimmed is refused.

`PvecReader::streams()` reads the component streams back: it returns the ones the reader knows, in file order, and the ones it stepped over, from the file's component block (two empty lists when there is none).

## Exact evaluation and tessellation (issue P7.2)

`CurveEval` is exact: `domain`, `point_at`, `derivative_at` (two-sided, refused where only one-sided limits
exist), `derivative_from` (names the `Side`), `bounds`, `is_closed` and `transformed`. Nothing in it
tessellates, and no tessellation leaves anything behind that evaluation reads.

`Tessellate::tessellate(&TessellationContext)` is the one approximation entry point. The context is the
whole chain (`source_to_map`, `map_to_screen`, `pixel_ratio`) and the budget (`max_screen_error_px` in
device pixels, `max_world_error` in map units, `max_segments`), never a bare tolerance. The result is a
polyline in source space tagged `Conformance::DisplayFidelity`, the only value that type has, with the
bound it claims on screen and in map units. Deviation is measured after the chain, so a large source
offset costs nothing. Knots, polyline vertices and composite joints are vertices. A budget the segment
limit cannot reach returns `PvecError::ErrorBudgetUnmet { achieved, requested }`.

The deviation of a segment is found at seven interior points and the claimed bound is that measure times
1.05. It is a measured bound, not a proof, which is why the tag says display fidelity.

## Unstable (`unstable-stream`)

`ViewportQuery`, `ReadPlan`, `Tier0Plan`, `Scene`, `Generation`, `GenerationClock` and `CancelToken`,
in `pvec::unstable`. They can change in a minor version. Their snapshot is `public-api-unstable.txt`,
so churn there never touches the core snapshot.

Since the raster work (ADR 0018, issue 216) the same module holds `Effect`, `ReaderCapabilities` and `ReaderConfig`, the
container types a degraded open and a limited open need, and two `PvecReader` calls: `PvecReader::open_with_config(bytes,
config)`, which opens with the capabilities and limits the config names, and `PvecReader::skipped_effects()`, which lists each skipped capability with what it leaves
undone (`Unstyled`, `Uncomponented`, `Unrastered`, `Uncalibrated` or `Unknown`). `Unrastered` is the "this file has an image
your reader cannot show" promise, and the list is empty for a file that was read whole.

Since issue 218 it also holds the raster calls. `PvecWriter::rasters(placements)` attaches the raster stream (capability 21) and
`PvecWriter::raster_tiles(raster, tiles)` hands over the encoded tiles of one raster, each a `TileIn` (level, column, row and the
PNG, JPEG or WebP bytes, stored as they are; no bytes means a tile that is not stored). `PvecReader::raster_placements()` gives
the placements back, with the six coefficients as the same bits, and `PvecReader::raster_tile(raster, level, col, row)` gives one
tile's bytes after the index's XXH3-64 has been checked against them, `None` for a tile that is not stored. `Placement`,
`RasterId`, `TileCodec`, `PixelFormat`, `Band` and `TileIn` come with them. A raster the file refuses is an error for that
raster; the geometry and the other rasters read.

Since issue 267 it also holds the calibration calls (ADR 0019, `docs/CALIBRATION.md`). `PvecWriter::calibration(c)` sets the
file's scale, georeference or both, written as the last block; a calibration the rules refuse is an error there with its
`CAL-NN` rule. `PvecReader::calibration()` and `PvecReader::georeference()` give them back, `None` when the file has none or the
reader was configured without capability 22, and `PvecReader::effective_scale()` is an `EffectiveScale`: the calibration's
`metres_per_source_unit` with its `Provenance` and uncertainty when there is a scale record, the manifest's `metres_per_unit`
otherwise, never a bare number. `Calibration`, `ScaleClaim`, `Provenance`, `Georeference`, `CrsKind`, `FitMethod`,
`CrsDefinition`, `DefinitionFormat` and `ControlPoint` come with them. Nothing is applied to coordinates.

Since issue 268 a calibration can be changed after the write. `pvec::unstable::recalibrate(bytes, calibration)` sets, replaces
or removes it (`None`) by a canonical rewrite that copies every other block as it is stored, so the result is the bytes a
one-shot write of the same content gives; `recalibrate_file(path, calibration)` does the same to a file through a temporary
file in its directory and a rename. A calibration the rules refuse is a `Write` error with its `CAL-NN` rule and nothing is
written; a file that does not open or fails its checksums is a `Read` error.

## Promoted by issue 348 (E4.1)

What each item is after the promotion, and the semver rule it carries.

| Item | Where | Rule |
|---|---|---|
| `Tessellate::tessellate_into`, `TessScratch`, `TessellationReport` | root | stable since E2.3, additive |
| `curve_distance`, `curve_meets_box` | root | stable since E2.5, additive |
| `ArtifactDescriptor`, `SourceRevision`, `PvecReader::descriptor`, `PvecReader::block_checksum` | root | stable, `ArtifactDescriptor` is `#[non_exhaustive]`: a field added later is a minor version |
| `StableId`, `IdentityHeader`, `Resolution`, `PvecReader::identity`, `stable_ids`, `stable_ids_of`, `resolve`, `identity_ranges` | root | stable, the read side of stable ids (issue 347); `stable_ids_of` answers the stable id and `changed_at` of chosen entities from their id pages only (issue 546); `IdentityHeader` and `Resolution` are `#[non_exhaustive]`. The identity items at the root follow the provisional status of capability 30, so they can change in a minor version until it is made stable. The writer side (`push_keyed`, `PvecWriter::identity`) is not here yet |
| `HostBudget`, `ByteClass`, `Accountant` | `pvec::unstable` only | unstable: the facade names no container type as stable |
| `ReaderConfig`, `ReadStats` | `pvec::unstable` | `ReaderConfig` is `#[non_exhaustive]` from 0.2.0 (issue 407) |
| `BlockLease`, `PolylineSink`, `walk` | `pvec::unstable` | stays unstable one more release, if #339 builds them |
| `ViewportQuery`, `ReadPlan`, `PlannedRequest`, `GenerationClock`, `CancelToken` | `pvec::unstable` | stays unstable: the freeze record still has tiers and index as not frozen |

`pvec::unstable::ArtifactDescriptor` and `pvec::unstable::SourceRevision` still resolve and name the same types as the root ones.

`SourceRevision` and `ReaderConfig` are `#[non_exhaustive]` from 0.2.0 (issue 407): a consumer builds a `SourceRevision` with `SourceRevision::new` and a `ReaderConfig` from `Default` with its fields assigned, and a field added later is not a break. Capability 30 stays provisional.
The viewer links `pvec-stream` and `pvec-container` at one exact revision, so it plans and reads without the `unstable-stream`
feature; `crates/pvec-conformance/tests/issue_e41_consumer.rs` is the test that fails here when those shapes change.

## Identity, `resolve` and who keeps the lineage straight

`PvecReader::identity`, `stable_ids` and `resolve` answer from the identity section of one artifact (`docs/IDENTITY.md`). Two things a caller has to know.

An id born after `seen` answers `Changed`. `resolve(lineage, seen, id)` answers `Exact` when the entity is live and its `changed_at` is at most `seen`, and `Changed` when it is live and `changed_at` is above `seen`. An id allocated at revision 4 and resolved with `seen` 3 against a revision 5 artifact is live with `changed_at` 4, so it is `Changed`, not `Unknown` and not `Gone`. `Unknown` is another lineage, an id at or above `next_id`, or a `seen` above the artifact's ordinal.

Forks are invisible to the format. Two compiles from one parent carry the same lineage, the same parent digest and the same ordinal, and hand the same new ids to different keys, so an id resolved against the other branch answers `Exact` or `Changed` for the wrong entity, with no error. The host owns lineage linearity: one head per lineage, no second compile from a parent that already has a child, and a check of `parent` and `ordinal` before an id read from one artifact is resolved against another. The library cannot do that for it.

## Never exported

Anything from `pvec-container` (`BlockKind`, `DirectoryEntry`, `Header`, `ContainerWriter`,
`ContainerReader`), `pvec-codec`, `pvec-sources` and the directory internals of `pvec-stream`. A test
greps both snapshots for those names.

## Features

`std` (default), `alloc`, `mmap`, `http` and `wasm`. The exported type list is the same under each,
and `tests/feature_matrix.rs` is built under every one. `http` is real since #205: it adds
`PvecReader::open_ranges(len, read)`, which reads the file through `read(offset, len)` (an HTTP range
request, a cache) instead of from bytes in memory, and adds no type. The other I/O features are still
markers: the reader works over bytes in memory.

## Consuming it from libviprs

libviprs imports the crate renamed, `pvec-facade = { package = "pvec-facade", ... }` (the package is `pvec-facade` and its
library `pvec`, #326, so the explicit `package` key is what keeps the name `pvec_facade`), and lists `pvec_facade`
in its allowed roots, so a bare `pvec::` stays its own module. Only `src/pvec/writer.rs` names
`PvecWriter`.
