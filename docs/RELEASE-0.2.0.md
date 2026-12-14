# PVec 0.2.0: release plan and notes (draft)

Status: draft, 2026-12-13, written against main at `89b94b3`. Nothing here bumps a version, tags, signs or publishes. The
steps that do are listed at the end under "Not done by this change", and they stay with the maintainer. The text is a
draft because several EPIC E issues are still open (see "What blocks publishing"); it is meant to be edited, not shipped as is.

0.2.0 is the first release after 0.1.0 and goes out as all nine published crates at one version, since they pin each other with `=`.

## What 0.2.0 carries

Everything below is on main today.

* **A read path that counts what it copies.** `ReadStats` reports stored bytes, decoded bytes, bytes copied at the source and at the decode, buffers and recycled buffers. A block decodes straight into aligned storage (`decompress_into`, `AlignedBytes::from_bytes_in`) and the reader recycles buffers up to `ReaderConfig::recycle_bytes` (#333, #336).
* **A budget a host can own.** `HostBudget`, `ByteClass` (`Encoded`, `Decoded`, `Output`) and `Accountant::with_host` put the reservations behind a trait the host implements; reservations still give their bytes back on drop (#337).
* **Curves into a caller buffer.** `tessellate_into` with scratch the caller reuses (#338).
* **Stable distance tests.** `curve_distance` and `curve_meets_box` are functions of the facade with the policy constants a consumer should read (#340).
* **A writer that checks first.** `PvecWriter::new_streaming`, `accepts` (a curve is checked before it gets an id), and bounds worked out at the seal (#343).
* **A plan contract for an outside scheduler.** `decoded_bytes` on each planned request and class, `ViewportQuery::decoded_budget`, local Tier 0 and bounded stale work (#345).
* **Revision identity.** Capability 29 `source_revision`, block kind 12, `SourceRevision`, `ArtifactDescriptor` and `block_checksum` (#346, promoted to the facade root in #348).
* **Stable entity ids.** Capability 30 `identity`, block kinds 13 and 14, `StableId`, `IdentityTable`, `IdMap` and `carry`. An id is allocated from the source's own keys, carried forward through an id map and never reused (#347).
* **Format 1.6.0.** Capabilities 29 and 30 are optional, so an older reader opens a file that carries them degraded and reads the same geometry. Capability 31 (leaf sub-blocks, see the known limitations) is in the registry and the reader, and is required: a file written with `leaf_subblock_bytes` is refused by a reader that lacks it, with NEGOTIATE-01 naming 31. A file written with all three off is byte for byte what 1.4.0 wrote. The container stays 1.0 and `wasm_abi_version` stays 2.
* **New limits.** LIMIT-19 (`max_source_revision_bytes`) and LIMIT-20 (`max_identity_header_bytes`).
* **Fuzzing.** New targets for the decompress boundary, the budget walk and vector plans; see `FUZZING.md` for the runs and what they do not claim (#350).
* **Measurements.** The leaf sweep (`bench/LEAF-SWEEP.md`), the adoption rules (`bench/rules.toml`), the Tier 0 cost and prefetch rows and the 10^8 writer row are in `bench/` and `bench/TUNING.md`.

## Breaking changes

These are the breaks a consumer of the component crates can hit. `MIGRATION.md` carries the same list with the fixes; the facade's own
surface only grows (`public-api.txt` and `public-api-unstable.txt` show additions and no removals apart from the moves noted).

| Crate | Change | What to do |
|---|---|---|
| pvec-container | `Limits` gains `max_source_revision_bytes` and `max_identity_header_bytes`; it is not `non_exhaustive`, so a struct literal naming every field stops compiling | build from `Limits::DEFAULT` with `..` |
| pvec-container | `LimitKind` gains `HostBudget`, `SourceRevisionBytes` and `IdentityHeaderBytes`; `LimitKind::ALL` is 20 long, not 17 | add the arms to an exhaustive `match` |
| pvec-container | `ReadError` and `WriteError` gain `SourceRevision` and `Identity` | nothing, both are `non_exhaustive` (semver-checks does not flag them) |
| pvec-container | `ReadStats` is `non_exhaustive` and gains six fields; `ReaderConfig` gains `recycle_bytes` | use the constructor or `Default`, not a struct literal |
| pvec-container | `ReaderConfig` is `#[non_exhaustive]` (#407): a struct literal, with or without `..ReaderConfig::default()`, no longer compiles outside the crate | build from `ReaderConfig::default()` and assign the fields you change |
| pvec-components | `SourceRevision` is `#[non_exhaustive]` (#407) and gains `SourceRevision::new`; it is at the stable root of `pvec`, and capability 30 stays provisional | build it with `SourceRevision::new(source_digest, source_length, producer_params, source_kind, label)`; to change one field of a record, clone it and assign |
| pvec-container, pvec | `Accountant`, `Reservation`, `AdvancedSet`, `DecodedBlock`, `ContainerReader`, `AsyncContainerReader`, `ContainerWriter` and `pvec::PvecWriter` no longer implement `UnwindSafe` and `RefUnwindSafe`, because the accountant now holds the host budget as an `Arc<dyn HostBudget>` | only a consumer that passes one of them across `catch_unwind` or a `&` into it: wrap it in `AssertUnwindSafe` |
| pvec-container | `engine::Core::decode` takes the recycled buffer and a scratch vector and returns the two copy counts with the block | only a consumer that calls the engine directly; semver-checks does not reach it, the `api.txt` snapshot shows it |
| pvec-container | `CAPABILITY_OWNED_KINDS` has 10 rows, not 3 | only a consumer that indexes it |
| pvec-stream | `PlannedRequest` and `ClassMetrics` gain `decoded_bytes: u64`, `ViewportQuery` gains `decoded_budget: Option<u64>` | `decoded_budget: None` keeps the plan as it was; `ViewportQuery::new` is unaffected |
| pvec-capabilities | registry entries 29, 30 and 31 (`Class::Layout` and `WriteError::LeafSubBlocks` are non-breaking additions); `FORMAT_VERSION` is 1.6.0 | a registry snapshot taken at 1.4.0 needs a new snapshot |

## Known limitations

I am not claiming more than the records say.

* v1 is not tagged and `FREEZE-v1.md` still lists most rows NOT FROZEN, each with its reason. 0.2.0 is not a freeze.
* The index, layout and progressive-tier gates that were red at 0.1.0 are not shown green by anything on main. The leaf sweep and the timed re-judging (`bench/LEAF-REJUDGE.md`) say what the layout bought: #344 closes as measured, built and not adopted as the default, and the red gate lives on in #488.
* Leaf sub-blocks are experimental. Capability 31 `leaf_subblocks` (class layout, required), block kind 18 and `ContainerWriter::leaf_subblock_bytes` are in `pvec-container` only, off by default and not in the facade. Both leaf gates are red on a file written with it (bytes cut by 22% to 65%, still 1.6x to 4.0x the best alternative at mid zoom), the planner and the async reader do not read kind 18, a drawing with straddler lists cannot be written with it, and the only way back is to compile the artifact again with the option off (`pvec migrate` both ways is #490). #488 proves the layout or withdraws it before the v1 tag. Taking capability 31 out after this release costs two minors as deprecated, a write-disabled step and a major.
* The four hour fuzz run is done for two targets (4.0 h each, x86_64 only); the other targets ran 1.94 h or less and neither architecture ran every target for 4 hours (`FUZZING.md`, "What is not claimed").
* The second gate of the architecture spec for the 2D side (fidelity, memory and streaming across native, WebGPU and WebGL2) is shared with a viewer. The share here is native and wasm32, with no GPU, and these notes do not claim the whole gate.
* Capability 30 (identity) is provisional in 0.2.0: the layout of kinds 14, 15, 16 and 17 (the id map kept in the artifact, IDENT-12, bit 3 of the identity header) and the page encodings may change before it is declared stable, and a change arrives as a new page encoding or a new kind, never as new meaning for existing bytes, so a 0.2.0 reader drops the section and keeps the file (#429, ADR 0023 addendum, `IDENTITY.md` section 9).
* What a PDF's stable ids can and cannot promise is in `ENTITY_ID.md`; a PDF has no source handle, so its ids depend on content keys.
* The crate packages carry no README and no license text of their own (see "What blocks publishing").

## How to go back

Pin `=0.1.0` of all nine crates. Capabilities 29 and 30 are optional, so a file that carries either record opens in an older reader degraded (the geometry is read and the records are skipped by name, `COMPATIBILITY.md`). Capability 31 is required, so a file written with `leaf_subblock_bytes` is refused by an older reader, not opened degraded, and the way back is to compile the artifact again with the option off (`pvec migrate` in both directions is #490). A file written with all three off is byte for byte what 1.4.0 wrote.

## Publish order

Dependencies first. Each crate waits until the one before it shows in the registry index.

1. `pvec-numeric`
2. `pvec-geometry`
3. `pvec-entity`
4. `pvec-capabilities`
5. `pvec-codec`
6. `pvec-components`
7. `pvec-container`
8. `pvec-stream`
9. `pvec-facade`

The facade's library is `pvec` (the registry name `pvec` belongs to another project). A test (`crates/pvec-checks/tests/issue_352_release_plan.rs`) holds this list to the manifests.

## Version bump plan

One commit on a release PR, after the blockers below are cleared, and not before:

* `version = "0.1.0"` becomes `"0.2.0"` in the `[package]` of the nine crates (`crates/pvec-numeric`, `pvec-geometry`, `pvec-entity`, `pvec-capabilities`, `pvec-codec`, `pvec-components`, `pvec-container`, `pvec-stream` and `crates/pvec`).
* Every `version = "=0.1.0"` pin between them becomes `"=0.2.0"`.
* `Cargo.lock` is refreshed with `cargo update -w` (the nine entries change, nothing else does) and committed.
* The other thirteen workspace members stay at `0.0.0` and `publish = false`.
* `API.md`, `MIGRATION.md` and `FREEZE-v1.md` say 0.2.0 where they say "comes with 0.2.0".

A test (same file as above) fails if the nine versions differ or a pin names another version, so the bump cannot be done halfway.

## Dry runs

Run in a container (`rust:1.99.1-bookworm`, arm64, 2 CPUs, 3 GB, no registry token), on a scratch copy of the tree with the bump above applied by `sed`, so nothing in the repository changed.

| Run | Result |
|---|---|
| `cargo publish --dry-run --allow-dirty -p <each of the nine>` in one command | all nine package, verify (build from the unpacked package) and reach "aborting upload due to dry run". Cargo resolves each crate against a local overlay of the ones before it, in dependency order |
| the same, one crate at a time, at 0.2.0 | crates 2 to 9 fail with "failed to select a version" for the `=0.2.0` pin of a crate that is not on the registry yet. That is expected before the first real upload and is why the single command is the check |
| the same, one crate at a time, on the unbumped tree (0.1.0) | numeric, geometry, entity, capabilities, codec, components and stream verify against the published 0.1.0 siblings; `pvec-container` and `pvec-facade` fail to build because main uses API that 0.1.0 of their siblings does not have (`ReadError::SourceRevision` and the like). This is the reason the nine go out together |
| `cargo semver-checks check-release -p <crate>` (v0.52.0) against the registry 0.1.0, per crate | numeric, geometry, entity, capabilities, codec, components and facade: no semver update required. `pvec-container`: 4 major checks fail (new public fields on `Limits` and `ReaderConfig`, new `LimitKind` variants, `ReadStats` and `ReaderConfig` marked `non_exhaustive`, and the unwind-safety auto traits lost by the types in the table above). `pvec-stream`: 1 major check fails (`decoded_bytes` on `PlannedRequest` and `ClassMetrics`, `decoded_budget` on `ViewportQuery`). `pvec-facade`: 1 major check fails (`PvecWriter` loses `UnwindSafe` and `RefUnwindSafe`). Rerun on main at 8eca036 for #407, and every failure is in the table above, and 0.1.0 to 0.2.0 is the allowed place for them |
| `cargo package --no-verify` per crate | packages: numeric 10 files and 12.7 KiB compressed, capabilities 10 files and 29.0 KiB, components 32 files and 89.2 KiB; the others fail only on the unpublished `=0.2.0` pin |

The real upload order above is the only way to run each crate's own dry run to the end, so the maintainer reruns `--dry-run` for crate N after crate N-1 is live if they want that comparison.

## What blocks publishing

Open at the time of writing, from the EPIC E checklist (#330) and the acceptance of #352. None of these is something this change can close.

* EPIC E children still open: #334 (baseline CSVs and the three link profiles), #335 (the ranking), #336, #342 (mmap measurement, #364 is a draft that is red by design), #344, #347, #348, #349, #350 (the four hour run of the new targets, #386 is a draft), #351, #366, #372 and #376. Each is closed by its own PR, or closed as "measured, not adopted" with its row in `bench/TUNING.md`, and any that stay out are listed in the final notes with their reason.
* The release-commit benchmark reports (`docs/bench/`, raw CSVs beside them, the "what moved since the baseline" table) are MERCURY runs through the bench queue and do not exist yet. `FREEZE-v1.md` cannot say FROZEN for a row they decide until they do.
* The fixtures tag: the corpus lock digest and the contract fixtures are tagged with the release, which is the maintainer's tag.
* The gate (`tools/gate.sh`) has to pass on arm64 and amd64 in containers at the release commit. I ran only the checks named in this change, and two things I saw on main will turn it red until someone fixes them: `tolerance_literals` fails on `crates/pvec-bench/src/tier0_cost.rs:43` (a `1e9` literal), which `tools/exponent-check.sh` runs, and `cargo fmt --all -- --check` shows diffs in `crates/pvec-bench/tests/issue_e31_corpus.rs` and other bench files.
* `cargo-semver-checks` is not configured in the repository, and I did not add it to a gate. I ran it once by hand against the registry 0.1.0 (see "Dry runs"); its findings are exactly the breaks listed above.
* Packaging: no crate has a `readme` field or a README, and no package carries the license text although `license = "MIT"` is set. crates.io accepts both, but the registry pages will be empty and the MIT notice is not shipped. Adding the files is a small change that should land before the bump.
* A `LICENSE` and `readme` decision, a signed or annotated tag decision and the registry token are the maintainer's.

## Not done by this change

* No version was bumped, no tag was created or signed, no crate was published, no token was used.
* `FREEZE-v1.md` was brought up to date against main; it was not rewritten from new reports, because those reports are not there yet.
* libviprs moving to the registry release, and the pin removal on its integration branch, follow the publish and are tracked there.
