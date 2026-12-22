# Migrating within and beyond v1

This is what a v1.x reader or writer can rely on. It restates the rules of [`COMPATIBILITY.md`](COMPATIBILITY.md) and the
container layout of [`CONTAINER.md`](CONTAINER.md) for someone who has to decide whether an upgrade is safe, and adds no rule of its own.

## What a v1.x reader must keep working

* Every file whose header says container 1.0 and whose manifest asks for no capability the reader lacks. The header layout,
  the byte-order marker, the block directory entry and the integrity tables read as they do today.
* Every capability in the v1 registry snapshot (`docs/capabilities.toml`) at the version and minimum reader it states.
* Skipping an unknown optional block without parsing its payload, and refusing an unknown must-understand block by name.
* The numeric policy and the security limits as defaults: a reader may be configured stricter, never silently looser.
* The packed WASM layouts at `wasm_abi_version` 1.

## What may change within v1.x

* New optional blocks and new capabilities added through the extension rules, which an older reader skips or refuses by name. 1.1.0 is the first such step: capability 21 `raster` (ADR 0018) with block kinds 9 and 10, optional, so a 1.0.0 reader opens the file degraded and the container stays 1.0. 1.2.0 is the second: capability 22 `calibration` (ADR 0019) with block kind 11, a scale and a georeference for the whole artifact, optional, so a 1.0.0 or 1.1.0 reader opens the file degraded with `Effect::Uncalibrated`. A file without a calibration is byte for byte what 1.1.0 wrote. 1.3.0 is the third: the paint model (ADR 0021) starts with component streams 23 `paint_order`, 24 `stroke_paint`, 25 `fill_paint` and 26 `clip`, optional, so any older reader opens the file degraded and draws it as it always did. 1.4.0 is the fourth: component streams 27 `background_fill` and 28 `entity_link` (issue 324), optional, so any older reader opens the file degraded, draws a wipeout as the white hatch record the producer wrote, and shows no links. 1.5.0 is the fifth: capability 29 `source_revision` (issue 346) with block kind 12, what the artifact was compiled from, optional, so any older reader opens the file degraded and reads the same geometry. A file without a record is byte for byte what 1.4.0 wrote. The same step carries capability 30 `identity` (issue 347) with block kinds 13 and 14, a stable id for each entity, optional, so any older reader opens the file degraded and reads the same geometry. A file written with identity off is byte for byte what it was. 1.6.0 is the sixth and adds nothing to a file: it retires id 31 and block kind 18, which were capability 31 `leaf_subblocks` (ADR 0024, issue 430) on main from 13 to 15 December 2026, withdrawn before any release (issue 488). A file that declares 31 is refused by every reader with NEGOTIATE-01, and a 1.6.0 file is byte for byte what 1.5.0 wrote. No release carried capability 31, so nobody has a file to migrate. 1.7.0 is the seventh: component stream 32 `text_font` (ADR 0025, issue 551), the face of each text record as a family class, bold, italic and narrow flags, an optional weight and width and a name hint, optional, so any older reader, the tagged 0.1.0 and 0.2.0 readers included, opens the file degraded and draws every text record in its own face with the same geometry and text. A file without fonts is byte for byte what 1.6.0 wrote.
* A new minor container version that only adds optional fields after the existing header.
* Writer defaults that do not change what a reader must accept (codec choice, block packing, index tuning).
* Tightened limits in the browser preset, and faster or smaller readers behind the same behaviour.
* The WASM module opening with `Limits::BROWSER` where it used `Limits::DEFAULT` (issue 217, no `wasm_abi_version`
  change). A file between the two presets is now refused by the module, and nothing else moves. `docs/WASM_ABI.md`
  (the Limits section) lists every value before and after: for example `max_block_bytes` 256 MiB to 64 MiB,
  `max_expansion_ratio` 64 to 32, `max_alloc_bytes` 2 GiB to 256 MiB and `max_nesting_depth` 4 to 3.

## Breaks in 0.2.0 (issue 346)

* `pvec_container::limits::Limits` gains the public field `max_source_revision_bytes` (LIMIT-19). `Limits` is not `non_exhaustive`, so a struct literal that names every field stops compiling: add the field, or build from `Limits::DEFAULT` with `..`.
* `LimitKind` gains the variant `SourceRevisionBytes`, so an exhaustive `match` needs an arm and `LimitKind::ALL` is 18 long, not 17.
* `pvec_container::reader::ReadError` and `pvec_container::writer::WriteError` gain the variants `SourceRevision`, for the same reason.
* Issue 347 does the same again: `Limits` gains `max_identity_header_bytes` (LIMIT-20), `LimitKind` gains `IdentityHeaderBytes` (`ALL` is 20 long), and `ReadError` gains `Identity` and `WriteError` gains `Identity`. Issue 400 widens the identity header to 128 bytes (`IdentityHeader` gains `page_encoding` and `flags`), deflates id pages when that is smaller, and reserves kinds 15 and 16 (`CAPABILITY_OWNED_KINDS` is 8 long, `IDENTITY_LOOKUP_KIND` and `IDENTITY_INDEX_KIND` are public), all before the first release that carries capability 30.

## Non-exhaustive configuration and record types (issue 407)

* `Accountant`, `Reservation`, `AdvancedSet`, `DecodedBlock`, `ContainerReader`, `AsyncContainerReader`, `ContainerWriter` and `pvec::PvecWriter` no longer implement `UnwindSafe` and `RefUnwindSafe` (the host budget is an `Arc<dyn HostBudget>`). `cargo semver-checks` reports it as `auto_trait_impl_removed`. Code that moves one of them into `catch_unwind` wraps it in `AssertUnwindSafe`.
* `pvec_container::reader::ReaderConfig` is `#[non_exhaustive]`. A struct literal, including `ReaderConfig { cache_bytes: 0, ..ReaderConfig::default() }`, stops compiling in another crate: write `let mut config = ReaderConfig::default(); config.cache_bytes = 0;`.
* `pvec_components::SourceRevision` (also `pvec::SourceRevision`) is `#[non_exhaustive]`. Build one with `SourceRevision::new(source_digest, source_length, producer_params, source_kind, label)`, and change a field of an existing record by cloning it and assigning. A field added later is no longer a break. The identity items that rely on capability 30 stay provisional, as the section on promotions below says.

## Promotions in issue 348 (additive)

* `ArtifactDescriptor` and `SourceRevision` move from `pvec::unstable` to the root of `pvec`. `pvec::unstable::ArtifactDescriptor` and `pvec::unstable::SourceRevision` stay as re-exports, so nothing needs to change, and `descriptor()` and `block_checksum()` no longer need the `unstable-stream` feature.
* The read side of stable ids reaches the root of `pvec`: `StableId`, `IdentityHeader` and `Resolution`, and the `PvecReader` calls `identity`, `stable_ids`, `resolve` and `identity_ranges`. Nothing moves and nothing breaks. A file without an identity section answers `None`, an empty list and `Resolution::Unknown`.
* `pvec::unstable` re-exports `HostBudget`, `ByteClass` and `Accountant`, so a host that implements the budget no longer has to name `pvec-container` for them. They stay unstable.

## Migration and rollback (issue 349)

`pvec migrate <in> <out> --layout old|new` rewrites an artifact between payload layouts (`docs/CLI.md`). Today there is one layout offered: `old` is the canonical rewrite, and `new` is refused as `MIGRATE-01` because there is no second layout: capability 31 (ADR 0024) was withdrawn before any release (issue 488). A file that declares it is refused when it is opened, as `NEGOTIATE-01`. The rules for when `new` is built are these. The writer's default flips only in a release after the one that can read both layouts, and until then the new layout is an option. A producer that has to go back runs `migrate --layout old`, and a test does that round trip on the corpus. The artifact digest changes with the layout and the command prints both, and a later compile names its parent by the migrated file's digest. Entities, ids, streams, the calibration and the source revision record come out equal. The identity section of issue 347 is carried as it is, as stored (a test compares every identity block before and after), and a writer with identity off gives the bytes it gave before identity existed.

At ten million entities (`architectural-1e7`, 178,890,912 bytes) `pvec migrate --layout old` finished with a peak resident set of 702,372 KiB (686 MiB, about 4.0 times the input, because the command reads the whole file and holds the rewrite beside it). The digest in and the digest out are equal, and `pvec validate` on the output says valid, 1615 blocks, 10,000,000 entities. That figure is a peak only, taken in a fenced Docker container on the MacBook (arm64, 6 GiB limit, no timing taken there).

## WASM exports that need a version 2 module

Exports added at `wasm_abi_version` 2 without a bump (additive, probed by the consumer, which tests that the module
exports the first one of a group): `directory_stat`, `directory_bound`, `directory_query`, `cells_*`, `tier0_viewport`,
`tier0_stat`, `tier0_buffer_*` (issue 201); `open_ranged`, `provide_range`, `open_poll`, `needed_*` (issue 205); and
the raster group of issue 221 (`docs/WASM_ABI.md`, "Rasters"), probed by `raster_stat`: `raster_stat`, `raster_skipped`,
`raster_placement`, `raster_plan`, `raster_tile`, `raster_buffer_len`, `raster_buffer_ptr`, `raster_buffer_elem`. A
host built against the version 2 exports before the raster group exists still works, and one that wants rasters
checks for `raster_stat` once at start. The calibration group of issue 269 (`docs/WASM_ABI.md`, "Calibration", ADR 0019)
is the same kind of addition, probed by `calibration_stat`: `calibration_stat`, `calibration_number`, `calibration_point`,
`calibration_text`.

## pvec-stream 0.2.0: plan contract (issue 345)

`PlannedRequest` and `ClassMetrics` of `pvec-stream` gain `decoded_bytes: u64`, and `ViewportQuery` gains `decoded_budget: Option<u64>`. All three are public fields of a published crate, so code that builds one by struct literal has to add the field (`decoded_budget: None` keeps the plan as it was); code that reads them or builds a query with `ViewportQuery::new` is unaffected. The facade re-exports these types only under `unstable`, and a consumer on the component crates sees them directly.

## What requires v2

* Any change to the meaning, size or position of an existing header or directory field.
* Removing a capability, or raising its minimum reader beyond what the compatibility rules allow within a major version.
* Loosening a P1.2 tolerance or a P4.8 limit as a default, or changing the semantic profile.
* A new `wasm_abi_version`, or any change to the packed layouts of version 1.
