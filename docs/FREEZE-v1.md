# PVec v1 freeze record

Status: brought up to date against main at b9a1b42, 2026-12-17, for the 0.2.0 release (pvec#352). The first record was prepared for review on 2026-10-25. v1 is not tagged and nothing is released from this page. It records what v1
promises, what is ready to be frozen, and what is not, so that whoever tags it can see the state in one place. It decides
nothing that an ADR has not already decided, and it re-runs and amends no measurement.

## What is frozen, what is not

A row is `FROZEN` only when its result file exists and records no failed gate.
A row is `ACCEPTED RED` only when an ADR addendum accepts the failed gate for v1 and the row quotes its numbers.
Anything else is `NOT FROZEN`, with the reason in the result column. A test (`crates/pvec/tests/freeze_v1.rs`) reads this table
and refuses a `FROZEN` row whose result file records a failure, and an `ACCEPTED RED` row that names no addendum or no result
file that records the failure, so the table cannot say more than the files do.

| Frozen artefact | Decided by | Benchmark gate | Result file or reason | Status |
|---|---|---|---|---|
| semantic profile (P1.1) | ADR 0001 | P2.5 + P2.6 green | crates/pvec-harness/tests/issue_41_gates.rs | FROZEN |
| numeric policy (P1.2) | ADR 0002 | P2.6 pathological suite green | tests/pathological/policy_cases.rs | FROZEN |
| physical container | ADR 0003 | P8.2 .pvec vs Part 21 vs STEP-HDF | docs/bench/p8/STEP_COMPARISON.md records a red gate on x64 (spline-heavy-1e6 viewport p95, 10.7x STEP-HDF), tracked in pvec#192; the arm64 baseline of E1.4 (docs/bench/STEP_COMPARISON.md) took four entries, so its viewport bytes and wasm size read NOT MEASURED | NOT FROZEN |
| internal layout (SoA + arenas) | ADR 0004 | P8.3 layout arms | docs/bench/p8/LAYOUT.md records the SoA gate red on x64 (2.01x against 3x) and the block size gate red, pvec#192; the arm64 baseline of E1.4 (docs/bench/LAYOUT.md) reads the SoA gate at 1.21x against 3x, pvec#493; G3.2 (#513): the layout row is judged on the E1.4 soa reading (152.8M entities per second at the G3.1 baseline b3f8a970, E1.4 harness, 5 warm-ups, 30 runs, `pass_s`), not on the P8 soa row of 73,788 MiB/s | NOT FROZEN |
| spatial index + straddler strategy | ADR 0005 | P8.3 index arms, total viewport I/O | docs/bench/p8/LAYOUT.md records the index gate red on 7 of 7 entries (3x to 38x the bytes of the best alternative), pvec#192, the arm64 baseline of E1.4 (docs/bench/LAYOUT.md) reads it red on 7 of 7 with the same counts, and sub-blocks (capability 31, withdrawn) left it red on 7 of 7 at every swept point (docs/bench/LEAF-GATE.md); under the accounting of pvec#517 the shipped layout passes ranges on 7 of 7 and bytes on 1 of 7 (docs/bench/index-accounting.csv), and the best of 42 counted candidates passes bytes on 7 of 7 and ranges on 6 of 7 (docs/bench/WHOLE-CHUNK.md, pvec#518); the last spike passed 0 of 48 points under the two halves (docs/bench/WHOLE-CHUNK.md, pvec#522), under the one-cost gate of ADR 0005 (addendum of issue 522) the shipped layout is red (up to 3.71x the cheapest alternative on architectural-1e6 at 5 Mbit/s, under the merged accounting of docs/bench/index-accounting.csv; on the raw rows of docs/bench/layout.csv it is red on 7 of 7 (4.61x on architectural-1e6 at 5 Mbit/s, 5.57x at most)) and no counted layout is inside it by the model error on all seven entries, so the red is accepted for v1 by the addendum of issue 522 to ADR 0005 and no further layout is tried (it was already accepted for 0.2.0, pvec#518) | ACCEPTED RED |
| progressive tiers | ADR 0007 | P8.5 coverage stages | docs/bench/p8/PROGRESSIVE.md records 8 of 9 gates red on x64 and 7 of 9 on arm64 (directory 2.1 s against 0.3 s, Tier 0 3.3 s against 1.5 s, full refinement 10.4 s against 5 s on architectural-1e6), pvec#192; the arm64 baseline of E1.4 (docs/bench/PROGRESSIVE.md) passes 8 of 9 and reads the repeat spread red | NOT FROZEN |
| extension rules | ADR 0008 and ADR 0013 | registry lint + P7.6 matrix | tests/compat/matrix.txt; since 2026-10-31 a capability may own block kinds (kinds 9 and 10, capability 21, ADR 0018), and since 2026-11-07 kind 11 belongs to capability 22 (ADR 0019), on purpose and dated; on 2026-12-15 the class `layout` and capability 31 with its kind 18 (ADR 0024) were withdrawn before any release, and the lifecycle counts published releases, so a capability that no published release carried may be retired directly (`docs/COMPATIBILITY.md`, issue 488) | FROZEN |
| capability registry + compatibility contract | ADR 0010 | P7.8 capability matrix | docs/capabilities.toml; on 2026-12-15 id 31 went straight to the retired list because no published release carried capability 31, and the lint runs against the snapshot of the last published release (issue 488) | FROZEN |
| security and resource limits (P4.8) | ADR 0008 and docs/SECURITY_LIMITS.md | P7.8 findings all fixed | docs/FUZZING.md; the findings are fixed and the 4 hour run finished for all eighteen fuzz targets: 18 targets at 14400 s each, no crash, no out-of-memory, no hang (issue 410); coverage: 15 targets finished on native arm64 and 3 on native x86_64, and no target ran on both; fuzz_decompress_boundary and fuzz_vector_plan are recorded by pvec#386 | FROZEN |
| fixture corpus revision | EPIC O revision pin | corpus.lock.json digests | pvec#332 (E1.2) regenerated the current lock on purpose: `corpus.post159.lock.json` now pins 44 entries (the seven new ones are `hatch-text-1e5`, `raster-mix`, `repeated-blocks-1e5`, `architectural-1e7` (already there, now streamed for its counts), `synthetic-1e8`, `two-revisions` and `revision-chain`), `every_digest_in_the_lock_matches_the_rebuilt_artifact` in crates/pvec-bench/tests/issue_60_corpus.rs is green again and the new entries are held by crates/pvec-bench/tests/issue_e12_corpus.rs. `gen_corpus -- write` and `check` now work on that lock. corpus.lock.json is untouched, it stays the corpus the benchmark reports were measured on and cite (its digest below), and which of the two is the v1 revision pin is still not decided, so the corpus is not frozen. The 10^8 row has its digest (arm64 and x86_64 agree) and its MERCURY run (1,170,754 ms, peak resident set 372,460 KiB, about 23 MiB over the 341 MiB the issue allows) | NOT FROZEN |
| stable identity | ADR 0023 and docs/IDENTITY.md (issues 346, 347, 348) | the consumer test of 348 (crates/pvec-conformance/tests/issue_e41_consumer.rs) green on arm64, amd64 and wasm32 with equal digests (issue 443), and the `pvec migrate` round trip of 349 at 1e7 (docs/MIGRATION.md): both have run | capability 29 (source revision, block kind 12) and capability 30 (identity, kinds 13 and 14) are optional and on main, an artifact written with identity off keeps the bytes it had before (pinned in crates/pvec-container/tests/issue_e42_rewrite_identity.rs), `pvec migrate` carries the identity section as it is, and the read side (`identity`, `identity_ranges`, `stable_ids`, `resolve`, the descriptor) is at the facade root; the three identity fuzz targets (`fuzz_identity_blocks`, `fuzz_id_map`, `fuzz_identity_carry`) ran 14400 s each on native x86_64 with no crash (docs/FUZZING.md, issues 405 and 410); the row stays NOT FROZEN because the block layout of capability 30 is provisional in 0.2.0 (issue 429, ADR 0023 addendum) | NOT FROZEN |
| C/FFI answer | docs/adr/ADR-P7.4-c-ffi-strategy.md | prototype result in that ADR | the ADR is still Proposed; v1 ships no C header, so the C/FFI surface is deferred and nothing about it is frozen | NOT FROZEN |

## Constants

At the freeze the constants are: container 1.0 (`Header::MAJOR` 1, `Header::MINOR` 0), capability format version 1.6.0
(`FORMAT_VERSION`, 1.0.0 until ADR 0018 added capability 21, 1.1.0 until ADR 0019 added capability 22, 1.2.0 until ADR 0021 added capabilities 23 to 26, 1.3.0 until issue 324 added 27 and 28, 1.4.0 until issue 346 added 29 and issue 347 added 30, 1.5.0 until issue 430 added capability 31, 1.6.0 once issue 488 withdrew it before any release, so 1.6.0 is 1.5.0 plus retired id 31 and kind 18; issue 400 changed the layout of capability 30's blocks, which no release carries yet, and so moved neither the format version nor the registry), and `wasm_abi_version` 2 (it was 1 until pvec#201 added the spatial directory and the Tier 0 stream to the ABI, before any tag; `docs/WASM_ABI.md` says what changed and what did not). The registry snapshot `docs/capabilities.toml` has sha256
`0419c221a509f2a7efb7815c4d86282d6228e6c7c48e1121fda1f53fbcc42195`, and the corpus lock
`crates/pvec-bench/benches/corpus/corpus.lock.json` has sha256
`9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b`. The freeze tests recompute both, so changing the
registry or the corpus lock turns them red until this page is updated on purpose. The lock digest is recorded so a
regenerated lock shows up here, but the corpus is not frozen yet (see its row above)...

## The five benchmark reports

- [x] docs/bench/STEP_COMPARISON.md (P8.2): present, one gate red on x64.
- [x] docs/bench/LAYOUT.md (P8.3): present, three gates red.
- [x] docs/bench/GEOMETRY.md (P8.4): present, several gates red on both platforms.
- [x] docs/bench/PROGRESSIVE.md (P8.5): present, eight gates red on x64 and seven on arm64.
- [x] docs/bench/TUNING.md (P8.6): the tuning log, with the rows of the index and viewport pass so far.

The red gates are listed, with the proposed way to deal with each, in pvec#192. I have not hidden or relaxed any of them
and I have not changed a threshold to make a row green.

## What moved since the 2026-10-25 record

None of these turns a NOT FROZEN row into a FROZEN one, because a row changes only when its result file does. They are here so that
whoever tags v1 does not have to read the history to find them.

* Two optional capabilities joined the registry on top of 1.4.0: capability 29 `source_revision` (block kind 12, pvec#346, LIMIT-19)
  and capability 30 `identity` (block kinds 13 and 14, pvec#347, LIMIT-20). The format version is 1.5.0, the container is still
  1.0 and `wasm_abi_version` is still 2. The registry digest below is the one the freeze tests recompute.
* Capability 31 `leaf_subblocks` (ADR 0024, pvec#430) was on main from 13 to 15 December 2026 and is withdrawn: no sub-block size, merge gap or packing order passes both halves of the index gate on any entry (`docs/bench/LEAF-GATE.md`, pvec#488). No release carried it, so id 31 and block kind 18 went straight to the retired list. The format version stays 1.6.0, and a 1.6.0 file is byte for byte a 1.5.0 file.
* The source revision record, the identity section and the id map are new, and an older reader opens a file that carries them degraded.
  `docs/ENTITY_ID.md` and `docs/SOURCE_REVISION.md` say what they promise.
* The reader counts its copies (`ReadStats`), takes a host budget (`HostBudget`, `ByteClass`) and decodes into recycled aligned storage.
  None of that changes a byte of a file, so no container row moves.
* The leaf sweep (`docs/bench/LEAF-SWEEP.md`, pvec#344 step 1) measures the index and block size alternatives on bytes and ranges. It
  does not close the red index row of the table above, and it changes nothing until a change is adopted by the rule in `docs/bench/rules.toml`.
* The 10^8 writer row, the Tier 0 cost and the prefetch rows are in `docs/bench/TUNING.md`; the baseline CSVs of pvec#334 and the
  release-commit reports are not on main yet, so the benchmark rows above still cite the reports they cited in October.
* The breaking changes of 0.2.0 are in `docs/MIGRATION.md` and the release plan is `docs/RELEASE-0.2.0.md`.

## What is outstanding, and not decided here

* Closed: the 4 hour fuzz run (pvec#190, pvec#350, issue 410) finished for all twenty targets (eighteen in the issue 410 table, `fuzz_vector_plan` and `fuzz_decompress_boundary` in the issue 350 run) with no crash, and `tools/fuzz-table.sh --check` passes, so the security row is FROZEN. `docs/FUZZING.md` lists what the shorter runs do not claim, and the coverage note in the row (in the issue 410 run no target ran on both architectures) stands.
* The C/FFI header is deferred. v1 ships no C header, following the C/FFI ADR, which is itself still Proposed.
* The EPIC L decision (whether the analytic PVec path or L's tessellated DWG, MVT and PMTiles path is the default blueprint
  path) needs L's measured PMTiles numbers on the same drawings next to the P8.2 and P8.5 numbers. Those live in another
  repository and P8.5 is not merged, so I have not written the decision and I will not guess it. It is the owner's call.
  The reversal conditions and the cross-reference to N8.7 go in with it.
* Capability 30 (identity) is provisional in 0.2.0: the layout of its blocks (kinds 14, 15 and 16 and the page encodings) may still change, because a typical box select touches more than 25% of the id pages. A change arrives as a new page encoding or a new kind, never as a new meaning for existing bytes, so a 0.2.0 reader drops the section and keeps the file (issue 429, ADR 0023 addendum, `docs/IDENTITY.md` section 9).

## The ISO statement

PVec v1 is aligned to named ISO 10303-42:2025 constructs, validated through ISO 10303-21 interchange, with
no claim of formal Part 42 conformance. The Unsupported Part 42 features, reproduced from `docs/ISO_PROFILE.md`:

- 1. Cartesian point: 1 and 3 coordinate forms (not 2D); `point_on_curve`, `point_on_surface`, `point_replica`, `degenerate_pcurve` (they are derived from other geometry, and PVec carries the derived coordinates instead)
- 2. Direction and vector: 3D directions; zero-magnitude vectors (Part 42 permits a magnitude of zero in some contexts, PVec does not, because a zero vector has no direction to evaluate)
- 3. Axis placement 2D: `axis1_placement`, `axis2_placement_3d` (3D only); an omitted reference direction on input is read as `(1,0)` only by the Part 21 importer, never by the container decoder
- 4. Line: a `vector` of magnitude other than 1 as stored form (an importer rescales the trim parameters; the container never stores it); 3D lines
- 5. Polyline (polyline-equivalent): bulge or arc segments inside a polyline (those are a composite of lines and trimmed circles, section 9); variable width; per-vertex data
- 6. Circle: `hyperbola` and `parabola` (the other `conic` members: no v1 source produces them, and they are unbounded, so they would need their own bounds policy; they can arrive through the extension rules of P3.5)
- 7. Ellipse: the same conic members as section 6
- 8. Trimmed curve: trims given as `cartesian_point` (the point form needs a projection step that has no single answer near self-approach); `.CARTESIAN.` and `.UNSPECIFIED.` master representation; trimmed curve over a surface curve or `pcurve`
- 9. Composite curve: `.DISCONTINUOUS.` transitions (a gap is not a curve; the producer emits separate entities); `composite_curve_on_surface`; a segment whose parent is a `pcurve`
- 10. Bezier: `quasi_uniform_curve`, `uniform_curve`, `b_spline_curve_with_knots` knot-spec forms (`.UNSPECIFIED.` is written, and the explicit knots are the truth)
- 11. B-spline with knots: the knot-spec shortcut subtypes (`uniform_curve`, `quasi_uniform_curve`, `piecewise_bezier_curve`), which carry no information beyond a particular explicit knot vector; `b_spline_curve` without knots; `rational_b_spline_curve` with non-positive weights; periodic wrap-around as a stored form (the unwrap above is a conversion, not a representation); `b_spline_curve` on a surface
- 12. Rational B-spline (NURBS-equivalent): as section 11; zero or negative weights; weights as a separate homogeneous dimension
- 13. 2D affine transform: the 3D operators and per-axis scale; `item_defined_transformation` and `representation_map` as an instancing mechanism (instancing is a PVec component concern, not a geometry one); perspective and projective maps

## What this page does not do

It does not tag v1, publish a crate or create a release, it does not design v2, and it does not re-run or amend any
measurement. `docs/MIGRATION.md` says what a v1.x reader must keep working.
