# READ map

What exists on the path from a source drawing to a caller's buffer, at three named commits, so that every issue in EPIC E (#330) starts from the same page. I wrote it from the code at those commits, not from either spec, because the two specs were written from a source review and disagree with each other and with the code in a few places. ADR 0022 (`adr/0022-read-contract.md`) says who owns which half of each interface below.

Pinned at:

* pvec `0ccc6a1ba16d36955a218119d0fa2983e0834ded` (0.1.0 on the registry, format 1.4.0, wasm ABI 2)
* libviprs `29b629982521b7ae133252756012c46833e76264`
* the viewer's pin `dc297b38` (26 commits behind, before capabilities 27 and 28)

Stability is one of: stable facade, `unstable-stream` (the facade's feature door), container-only (reachable through the component crates only). A test (`crates/pvec-checks/tests/issue_e11_read_map.rs`) fails when a path linked here stops existing or a symbol in the anchor table leaves its file, so when a row moves, this page moves with it.

## The stages

| stage | where it lives today | stability | gap this EPIC touches |
|---|---|---|---|
| source to normalized geometry | [provider.rs](https://github.com/libviprs/libviprs/blob/29b629982521b7ae133252756012c46833e76264/src/pvec/provider.rs), [flatten.rs](https://github.com/libviprs/libviprs/blob/29b629982521b7ae133252756012c46833e76264/src/pvec/flatten.rs), [normalized.rs](https://github.com/libviprs/libviprs/blob/29b629982521b7ae133252756012c46833e76264/src/pvec/normalized.rs) (`Normalized2DGeometry` over PVec's `Curve`) | libviprs internal | the whole drawing is held in a `Vec` until the write returns (libviprs/libviprs#1831, E3.2) |
| write | [writer.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec/src/writer.rs) (`PvecWriter`), [unstable.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec/src/unstable.rs) (`with_spill`, `finish_to`), [spill_writer.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-container/src/spill_writer.rs); libviprs side [writer.rs](https://github.com/libviprs/libviprs/blob/29b629982521b7ae133252756012c46833e76264/src/pvec/writer.rs) | `unstable-stream` | bounds are needed before the first push, and a refused curve restarts the pass (#343, E3.1) |
| partition and tiers | [directory.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-stream/src/directory.rs) (Hilbert packed R-tree, `CELL_CAPACITY` 32,768), [tier0_leaf.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-stream/src/tier0_leaf.rs), [tiers.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-stream/src/tiers.rs) | container-only | a viewport reads whole leaves of about 0.4 MB, and the index gate is red on 7 of 7 entries (#344, E3.4) |
| blocks | [hot.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-container/src/blocks/hot.rs) (`PVH1` hot SoA), [advanced.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-container/src/blocks/advanced.rs), [compress.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-container/src/compress.rs), [integrity.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-container/src/integrity.rs) | container-only | decode allocates twice and copies once per block (#336, E2.1) |
| range reader | [reader.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-container/src/reader.rs) (`ContainerReader`, `AsyncContainerReader`), [source.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-container/src/source.rs), [limits.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-container/src/limits.rs) | container-only | the decoded cache can't shrink and the accountant is private to one reader (#337, E2.2) |
| borrowed views | [hot.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-container/src/blocks/hot.rs) (`HotBlockView`), [reader.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-container/src/reader.rs) (`CheckedView`, `DecodedBlock`, `Reservation`), [advanced.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-container/src/blocks/advanced.rs) (`CurveView`) | container-only | fine as they are; the facade still returns owned `Vec<(EntityId, Curve)>` (#339, E2.4) |
| evaluate | [eval.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec/src/eval.rs) (`CurveEval`, exact), [tessellate.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec/src/tessellate.rs) (`Tessellate::tessellate`, an owned `Vec` per curve) | stable facade | no caller buffer (#338, E2.3) |
| plan | [viewport.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-stream/src/viewport.rs) (`ViewportQuery::plan_tiered`, `ReadPlan`), [generation.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-stream/src/generation.rs) (`GenerationClock`, `CancelToken`), [scheduler.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-stream/src/scheduler.rs) (`Scheduler`) | `unstable-stream` through the facade, plain on the component crates | a request doesn't say what it decodes to (#345, E3.5) |
| query | [pick.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec/src/pick.rs) (`PickIndex`, stable), [hit.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec/src/hit.rs) (`curve_distance`, `curve_meets_box`, in the facade's `unstable` module for no reason of their own) | mixed | (#340, E2.5) moves the two functions out |
| identity | [lib.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-entity/src/lib.rs) (`EntityId`, a file-local u32 renumbered by every conversion), the provenance stream (a block member carries its outermost INSERT's handle, so it is not a unique key), [integrity.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-container/src/integrity.rs) (`artifact_digest`), [ENTITY_ID.md](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/docs/ENTITY_ID.md) | container-only | no source revision in the artifact (#346, E3.6), and no id that survives a recompile (#347, E3.8, and libviprs/libviprs#1834, E3.9) |

## Numbers that matter here

* `Limits::DEFAULT` and `Limits::BROWSER` ([limits.rs](https://github.com/libviprs/pvec/blob/0ccc6a1ba16d36955a218119d0fa2983e0834ded/crates/pvec-container/src/limits.rs)) are the hard ceilings. `BROWSER` refuses more than 16.7 million entities (1 << 24) by design.
* The range reader coalesces over a 64 KiB gap, caps a request at 16 MiB and keeps a 64 MiB decoded cache.
* The writer is flat (about 85 MiB at 1M and at 4M entities since #235). The conversion in front of it is not (about 440 bytes an entity held until the write returns).

## Anchors

Each symbol below has to appear in its file. This is what the test reads.

| file | symbol |
|---|---|
| `crates/pvec/src/writer.rs` | `pub struct PvecWriter` |
| `crates/pvec/src/unstable.rs` | `pub fn with_spill` |
| `crates/pvec/src/unstable.rs` | `pub fn finish_to` |
| `crates/pvec-container/src/spill_writer.rs` | `pub fn finish_to` |
| `crates/pvec-stream/src/directory.rs` | `pub const CELL_CAPACITY` |
| `crates/pvec-container/src/blocks/hot.rs` | `pub struct HotBlockView` |
| `crates/pvec-container/src/blocks/advanced.rs` | `pub enum CurveView` |
| `crates/pvec-container/src/reader.rs` | `pub struct CheckedView` |
| `crates/pvec-container/src/reader.rs` | `pub struct DecodedBlock` |
| `crates/pvec-container/src/reader.rs` | `pub struct ContainerReader` |
| `crates/pvec-container/src/reader.rs` | `pub struct AsyncContainerReader` |
| `crates/pvec-container/src/limits.rs` | `pub struct Reservation` |
| `crates/pvec-container/src/limits.rs` | `pub struct Limits` |
| `crates/pvec-container/src/source.rs` | `pub struct HttpRangeSource` |
| `crates/pvec-container/src/integrity.rs` | `pub fn artifact_digest` |
| `crates/pvec/src/eval.rs` | `pub trait CurveEval` |
| `crates/pvec/src/tessellate.rs` | `pub trait Tessellate` |
| `crates/pvec-stream/src/viewport.rs` | `pub fn plan_tiered` |
| `crates/pvec-stream/src/viewport.rs` | `pub struct ReadPlan` |
| `crates/pvec-stream/src/generation.rs` | `pub struct GenerationClock` |
| `crates/pvec-stream/src/generation.rs` | `pub struct CancelToken` |
| `crates/pvec-stream/src/scheduler.rs` | `pub struct Scheduler` |
| `crates/pvec/src/pick.rs` | `pub struct PickIndex` |
| `crates/pvec/src/hit.rs` | `pub fn curve_distance` |
| `crates/pvec/src/hit.rs` | `pub fn curve_meets_box` |
| `crates/pvec-entity/src/lib.rs` | `pub struct EntityId` |
