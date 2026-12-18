# PVec 0.2.0: release plan and notes

Status: ready for the maintainer, 2026-12-17, written against main at `b9a1b42` with the bump applied. This change bumps the nine manifests and the lock files to 0.2.0 and fixes the wording of the docs. It does not tag, sign or publish: those steps are listed at the end under "Not done by this change", and they stay with the maintainer.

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
* **Format 1.6.0.** Capabilities 29 and 30 are optional, so an older reader opens a file that carries them degraded and reads the same geometry. The registry has a retired id 31 and a retired block kind 18 (leaf sub-blocks, withdrawn before any release, see the known limitations), so a 1.6.0 file is byte for byte a 1.5.0 file, and a file that declares 31 is refused by every reader with NEGOTIATE-01 naming 31. A file written with both optional capabilities off is byte for byte what 1.4.0 wrote. The container stays 1.0 and `wasm_abi_version` stays 2.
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
| pvec-capabilities | registry entries 29 and 30, retired id 31; `FORMAT_VERSION` is 1.6.0 | a registry snapshot taken at 1.4.0 needs a new snapshot |

## Known limitations

I am not claiming more than the records say.

* v1 is not tagged and `FREEZE-v1.md` still lists most rows NOT FROZEN, each with its reason. 0.2.0 is not a freeze.
* The index, layout and progressive-tier gates that were red at 0.1.0 are not shown green by anything on main. The leaf sweep and the timed re-judging (`bench/LEAF-REJUDGE.md`) say what the layout bought: #344 closes as measured, built and withdrawn, and the red index gate is accepted red for 0.2.0 (#518), and for v1 by the addendum of #522.
* Leaf sub-blocks were measured, built, withdrawn before release (#488). Capability 31 `leaf_subblocks` was on main from 13 to 15 December 2026 and no published release carried it. No sub-block size, merge gap or packing order passed both halves of `index-vs-best-alternative` on any entry (in `bench/LEAF-GATE.md` 0 of 54 points pass the bytes half and the best point per entry is 1.4x to 2.6x over on ranges and 2.0x to 3.3x over on bytes at once; in `bench/LEAF-POINT.md` 0 of 36 points pass both halves on any entry), so id 31 and block kind 18 went straight to the retired list and nothing about them ships. A drawing with straddler lists could not have been written with the layout, which `adr/0024-leaf-subblocks.md` records for a successor. The index gate is red in 0.2.0 and accepted as such: on the shipped layout a mid-zoom viewport never takes more ranges than the best alternative (7 of 7 entries) and takes more than 1.25 times its bytes on 6 of 7 (5.2x on architectural-1e6). A counted successor fixed the bytes on 7 of 7 and lost the ranges on that one entry (#518), so nothing was adopted. The last spike (#522) passed nothing under the gate's two halves (0 of 48 points, the best reads 13.94 ranges against 12.46 on architectural-1e6). ADR 0005 now judges one viewport cost on three links, the shipped layout is red under it as well (up to 3.7 times the cheapest alternative on architectural-1e6 at 5 Mbit/s) and no counted layout is inside it by the model error on all seven entries, so no further layout is tried and the red is accepted for v1 as well (ADR 0005, addendum of issue 522).
* The four hour fuzz run is done for every target the repository has today: all 20 targets have 14,400 s with no crash. 18 of 18 targets show 14,400 s in the issue 410 table of `FUZZING.md` (15 on arm64, 3 on amd64), and `fuzz_vector_plan` and `fuzz_decompress_boundary` ran 4.0 h in the issue 350 run on the MacBook (native arm64). Four targets also have 4 h on both architectures: `fuzz_decompress_boundary` (nas x86_64 and the MacBook arm64), `fuzz_directory_traversal` (nas x86_64 and merM arm64), `fuzz_raster_index` and `fuzz_raster_headers` (mars x86_64 and merM arm64). The other sixteen have 4 h on one architecture only, and the identity targets ran on amd64 only (`FUZZING.md`, "What is not claimed").
* The second gate of the architecture spec for the 2D side (fidelity, memory and streaming across native, WebGPU and WebGL2) is shared with a viewer. The share here is native and wasm32, with no GPU, and these notes do not claim the whole gate.
* Capability 30 (identity) is provisional in 0.2.0: the layout of kinds 14, 15, 16 and 17 (the id map kept in the artifact, IDENT-12, bit 3 of the identity header) and the page encodings may change before it is declared stable, and a change arrives as a new page encoding or a new kind, never as new meaning for existing bytes, so a 0.2.0 reader drops the section and keeps the file (#429, ADR 0023 addendum, `IDENTITY.md` section 9).
* What a PDF's stable ids can and cannot promise is in `ENTITY_ID.md`; a PDF has no source handle, so its ids depend on content keys.
* Each of the nine packages carries its own README and LICENSE (#392).

## How to go back

Pin `=0.1.0` of all nine crates. Capabilities 29 and 30 are optional, so a file that carries either record opens in an older reader degraded (the geometry is read and the records are skipped by name, `COMPATIBILITY.md`). A file written with both off is byte for byte what 1.4.0 wrote, and no file carries capability 31, which no release wrote.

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

One commit on this release PR, the first after the red tests:

* `version = "0.1.0"` becomes `"0.2.0"` in the `[package]` of the nine crates (`crates/pvec-numeric`, `pvec-geometry`, `pvec-entity`, `pvec-capabilities`, `pvec-codec`, `pvec-components`, `pvec-container`, `pvec-stream` and `crates/pvec`).
* Every `version = "=0.1.0"` pin between them becomes `"=0.2.0"`.
* `Cargo.lock` is refreshed with `cargo update -w` in a container (only the nine entries change, nothing else does), and so are the six spike lock files that carry pvec crates by path, so `--locked` still holds in the gate.
* The other twelve workspace members stay at `0.0.0` and `publish = false`.
* `MIGRATION.md` says "Breaks in 0.2.0" where it said "come with 0.2.0", and `FREEZE-v1.md` dates its status line at this commit.

A test (same file as above) fails if the nine versions differ or a pin names another version, so the bump cannot be done halfway.

## Dry runs

The first five rows were run in a container (`rust:1.99.1-bookworm`, arm64, 2 CPUs, 3 GB, no registry token) on a scratch copy of the tree with the bump applied by `sed`; the last three rows are at the bump head itself.

| Run | Result |
|---|---|
| `cargo publish --dry-run --allow-dirty -p <each of the nine>` in one command | all nine package, verify (build from the unpacked package) and reach "aborting upload due to dry run". Cargo resolves each crate against a local overlay of the ones before it, in dependency order |
| the same, one crate at a time, at 0.2.0 | crates 2 to 9 fail with "failed to select a version" for the `=0.2.0` pin of a crate that is not on the registry yet. That is expected before the first real upload and is why the single command is the check |
| the same, one crate at a time, on the unbumped tree (0.1.0) | numeric, geometry, entity, capabilities, codec, components and stream verify against the published 0.1.0 siblings; `pvec-container` and `pvec-facade` fail to build because main uses API that 0.1.0 of their siblings does not have (`ReadError::SourceRevision` and the like). This is the reason the nine go out together |
| `cargo semver-checks check-release -p <crate>` (v0.52.0) against the registry 0.1.0, per crate | numeric, geometry, entity, capabilities, codec and components: no semver update required. `pvec-container`: 4 major checks fail (new public fields on `Limits` and `ReaderConfig`, new `LimitKind` variants, `ReadStats` and `ReaderConfig` marked `non_exhaustive`, and the unwind-safety auto traits lost by the types in the table above). `pvec-stream`: 1 major check fails (`decoded_bytes` on `PlannedRequest` and `ClassMetrics`, `decoded_budget` on `ViewportQuery`). `pvec-facade`: 1 major check fails (`PvecWriter` loses `UnwindSafe` and `RefUnwindSafe`). Rerun on main at 8eca036 for #407, and every failure is in the table above, and 0.1.0 to 0.2.0 is the allowed place for them |
| `cargo package --no-verify` per crate | packages: numeric 10 files and 12.7 KiB compressed, capabilities 10 files and 29.0 KiB, components 32 files and 89.2 KiB; the others fail only on the unpublished `=0.2.0` pin |
| `cargo publish --dry-run --locked` over the nine in one command, at the bump head `ff289d7`, and `fe4e471` only edits `docs/RELEASE-0.2.0.md`, which no package contains (2026-12-17, `rust:1.99.1-bookworm`, arm64, 2 CPUs, 3 GB, no token) | exit 0. All nine package, verify and reach "aborting upload due to dry run": pvec-capabilities (13 files, 29.0 KiB compressed), pvec-numeric (12, 13.5 KiB), pvec-geometry (27, 57.5 KiB), pvec-entity (8, 6.8 KiB), pvec-codec (19, 29.1 KiB), pvec-components (34, 89.8 KiB), pvec-container (99, 341.0 KiB), pvec-stream (44, 164.2 KiB), pvec-facade (67, 115.5 KiB) |
| `cargo semver-checks check-release -p <crate> --release-type patch` (v0.52.0) against the registry 0.1.0, at `ff289d7` | at the bumped version the default run skips every check (0.1.0 to 0.2.0 is a major step), so the lints were forced. numeric, geometry, entity, capabilities, codec, components: 235 checks, all pass. `pvec-container`: 4 major fail (`auto_trait_impl_removed`, `constructible_struct_adds_field`, `enum_variant_added`, `struct_marked_non_exhaustive`). `pvec-stream`: 1 (`constructible_struct_adds_field`). `pvec-facade`: 1 (`auto_trait_impl_removed`). Every failure is in the table under "Breaking changes", the same set as the run at `8eca036` |
| `cargo test -p pvec-facade --test public_api` at `ff289d7` | 8 passed: `public-api.txt` and `public-api-unstable.txt` match the sources, so the snapshots owed from #348 need no change at the release commit |

The real upload order above is the only way to run each crate's own dry run to the end, so the maintainer reruns `--dry-run` for crate N after crate N-1 is live if they want that comparison.

## What blocks publishing

Open on 2026-12-17. Every EPIC E child is closed, each by its own PR or as measured and not adopted with its row in `bench/TUNING.md`. #522 (the last index spike) closed in #539: the index gate asks for one viewport cost, the shipped layout is red and the red is accepted for v1 by the addendum of ADR 0005. #494 (fixture ids and the viewer handshake) closed in #538, which names the suite inventory of libviprs/libviprs-bench#164 and does not cite the tracker. What is left:

* #515 (G3.7): the release-commit benchmark reports (`docs/bench/`, raw CSVs beside them, the "what moved since the baseline" table) are MERCURY runs through the bench queue pinned to the head of this PR, and `FREEZE-v1.md` is rewritten from them. Its result PR is stacked on this branch. `FREEZE-v1.md` cannot say FROZEN for a row they decide until then.
* The gate (`tools/gate.sh`) at the head of this PR on arm64 and amd64 in containers. It ran green at `40e60268` (see "Full-suite record"); the rerun at the bump head is the release gate and is not part of this change.
* The fixtures tag: the corpus lock digest and the contract fixtures are tagged with the release, which is the maintainer's tag.
* The merge of this PR, the signed or annotated tag decision, the registry token and `cargo publish` for the nine in order are the maintainer's.

## Full-suite record

Run on pvec main at `40e60268`, 2026-12-15, 19:53Z to 21:58Z. This is the gate (`tools/gate.sh`, command by command) split into tasks so each one resumes and a failed one retries once. No bump, no tag, no publish. The nine-crate dry run below is the same one the bump plan describes, with `--locked`.

| Host | Image | Limits |
|---|---|---|
| arm64 | `rust:1.99.1-bookworm` (clippy, rustfmt and wasm32 added by rustup in the container) | 2 CPUs, 3 GB, no swap |
| amd64 | `pvec-rust:1.99.1` | 2 CPUs, 6 GB, no swap |

| Task | arm64 | amd64 |
|---|---|---|
| `tools/exponent-check.sh`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, wasm32 build of `pvec-geometry` and `pvec-container` | pass | pass |
| spikes (fmt, clippy `-D warnings`, test per spike) | 12 of 12 run pass, 66 tests; `step-hdf` skipped, that image has no libhdf5 | 13 of 13 pass, 72 tests, `step-hdf` included |
| shard 1: numeric, geometry, entity, capabilities, codec, components, testkit, hermetic, sources, scene, interchange, fuzz | 1033 passed, 0 failed, 7 ignored | same counts |
| shard 2: container, stream, facade, wasm, harness, conformance, corpus | 1469 passed, 0 failed, 11 ignored | same counts |
| shard 3: checks | 197 passed, 0 failed | same counts |
| shard 4: bench | 226 passed, 0 failed, 11 ignored | same counts |
| `cargo publish --dry-run --locked --allow-dirty` for the nine crates at 0.2.0 | exit 0, 9 of 9 reach "aborting upload due to dry run" | same |

Each host: 2925 passed, 0 failed, 29 ignored over the four shards, plus the spike tests. `issue_e42_walk` passes with `PVEC_OLD_READER` set by the gate wiring (`tools/compat-old-reader.sh`, release build). No flakes, no retries. The only warning is the known "only one of license or license-file is necessary" on each manifest.

`step-hdf` runs only in the amd64 gate image, so on arm64 it is not covered by this record.

### The earlier red gate

The first run, on main at `d6c36c84`, was red on both architectures: 5 real test failures (registry snapshots for ids 30, 31 and 32, `source_revision` rows in the `gml_21` and `step_19` tables, and the owned-kinds count), `PVEC_OLD_READER` not set by the gate script, rustfmt diffs in two checks tests, 29 clippy `missing_docs` errors on integration test crate roots, and four spikes whose `Cargo.lock` could not satisfy `--locked`. #529 and its four PRs fixed those, and the run above is the rerun on the result.

### libviprs

Gate F for libviprs ran at the `epic-e` tip `2e130df1` (release PR libviprs#1923, into main at `ba9c3a3f`, mergeable, no conflict), 2026-12-16. I ran the Test job cells of `.github/workflows/ci.yml` as shards 1 to 7 with `--no-fail-fast`, in `rust:1.99.1-bookworm` containers with `RUSTFLAGS=-Dwarnings`, no swap, and reran every failing test alone with `--exact --test-threads=1`. The counts below are after those reruns.

| Host | Limits | Shards |
|---|---|---|
| MacBook arm64 | 2 CPUs, 3 GB | 1 to 7, plus shard 8 (`pvec_1079_provider_default`, `jpeg_tile_format`, `miri_ignore_convention`: 22 and 15 passed, 0 failed) |
| NAS amd64 | 2 CPUs, 8 GB | 1 to 7 |

Arm64 and amd64 agree cell for cell, except 6b, where the MacBook had the one crates.io flake (4608 passed, 2 failed, 49 ignored against 4609, 1, 49 on the NAS). Every cell of shards 1 to 6 that runs the root test suite (all but 2b and 4b, which are green) shows one failure, the pvec-convert cells (4a and 4c) show five, and nothing else fails. For example, shard 1 is 4599 passed, 1 failed, 49 ignored, shard 4a is 6124 passed, 5 failed, 90 ignored, and the pvec gates of shard 7 (fidelity 51, view 23, classification 8, determinism 4, end_to_end byte_identical 2) are 88 tests, all green on both hosts.

Expected red, all of it carried to libviprs#1835 as owner-only registry pins:

* `issue_1819_every_pvec_crate_libviprs_builds_against_comes_from_crates_io` fails in every one of those cells.
* In pvec-convert cells 4a and 4c, four registry-pin tests fail as well: `the_pins_are_the_code_and_none_is_blank` and `changing_a_pinned_value_in_code_without_the_document_turns_it_red` (`pvec_integration_contract`), `the_pin_and_the_code_agree` and `changing_what_the_code_does_without_the_pin_turns_it_red` (`pvec_version_compat`). They read the registry version of a pvec crate, so they stay red until the crates are published.

There is no new red. The one flake is `control_a_requirement_with_a_live_release_resolves_1213`, which failed once on the MacBook in shard 6b with "Failed to connect to index.crates.io:443" inside the test's own cargo probe. It passed alone on the rerun and did not fail on the NAS, so it is the network and not the product.

The earlier libviprs gate was red, and #1926 to #1932 fixed it: the first run's other failures (`adr_normalized_geometry`, `pvec_1102_ordering`, `vips_claims`, `pvec_1752_pin`, `pvec_1429_bench_corpus`, `pvec_1787`, `pvec_1332`, `pvec_1330_seed_corpus`, and a false red in the `pvec_drift` example) are all green at `2e130df1`.

Not run: `--features pdfium`, the libviprs-tests integration job, shard 8 on the NAS, and the static checks (clippy, MSRV, docs).

## Not done by this change

* No tag was created or signed, no crate was published, no token was used.
* `FREEZE-v1.md` was not rewritten from new reports, because those reports are #515 and come after this commit.
* libviprs moving to the registry release, and the pin removal on its integration branch, follow the publish and are tracked there.
