# E1.5 Decision gate: the candidates ranked on the baseline (pvec#335)

Part of #335. I rank the candidates of EPIC E on the rows committed in `docs/bench/e14/` (see `BASELINE.md`: MERCURY linux-aarch64, pinned at `c7650a9`; the five reports at `docs/bench/layout.csv` and its siblings are the same rows, regenerated, and the P8 record is in `docs/bench/p8/`) with the rule in `docs/bench/rules.toml`: a candidate is adopted at 15 percent gain on its primary metric, no other tracked metric more than 5 percent worse, and a margin counts only if it is 3 times the A/A spread of that metric. The hard list (conformance, hostile, limits, fidelity, identity) is never traded. I don't write "significant" anywhere.

## What the baseline can and cannot resolve

The A/A spread I use is the per-case one worked out from the committed A/A pairs (the table in `BASELINE.md`), not the `[spread]` table of `rules.toml`, because that table is the widest case over all cases (the geometry rows are keyed on curve, transform and budget_px since #440, and the regenerated geometry widest cases agree with the per-case table in `BASELINE.md`). With resolve at 3, the 15 percent line is armed for a metric whose spread is at most 5 percent, and the 5 percent regression line only if its spread is at most 1.7 percent.

- Exact counts (bytes, ranges, allocations, stored bytes, index bytes): spread 0, both lines armed.
- Geometry `ns_per_tess`: median case 4.7 percent, widest 15 percent. The 15 percent line is armed on the median case only, the 5 percent line is not.
- Layout decode (`entities_per_s`): median 8.7, p90 48 percent. Not armed.
- Geometry `point_at_ns`, `derivative_ns`, `bounds_ns`: median 7 to 10 percent. Not armed.
- Progressive times (`tier0_s`, `refine_full_s`): the widest spread is 1.5 (150 percent). Not armed.

The baseline geometry and step runs were disturbed by other containers on MERCURY (`BASELINE.md`), and the A/A ran in the same conditions, so those timings are a statement about that load and not about the code. The layout baseline is the quiet rerun of 2026-12-13, and #336 was read against it: the arms #368 does not touch came out at 0.98 to 1.00, which is what a clean A/B looks like.

## Ranking

The rows are in rank order: an armed exact count first, then the candidates that wait on a quiet rerun, then the ones the numbers say no to. Contracts have no number to rank and run because the spec asks for them.

| Candidate | Primary metric | Baseline | A/A spread | Armed | Verdict |
|---|---|---|---|---|---|
| #338 `tessellate_into` | allocations per curve (count) | ran (#360): `allocs_per_tess` 1 on every kind and budget, facade 4 to 22 | 0 | armed (exact count) | runs |
| libviprs/libviprs#1832 flatten against instance | stored bytes (ADR 0017 sets the threshold) | `file_bytes` 17,824,896 (architectural-1e6), 122,753,728 (spline-heavy-1e6) | 0 | armed (exact count) | runs |
| #344 leaf and payload block size, codecs | bytes moved per viewport, Tier 0 times held | measured and built behind capability 31 (#470), both index gates red on the timed re-judging (#482), and capability 31 withdrawn before any release (#488); baseline `bytes_total` 962,507,059 and 1238 ranges (architectural-1e6), 3,500,230,923 and 5184 (spline-heavy-1e6) | bytes 0, Tier 0 time up to 1.5 | bytes armed (exact count), Tier 0 time not armed | does not run |
| libviprs/libviprs#1831 streamed conversion | tracked peak at 4M entities | none in #334 (a libviprs row) | none | not armed, no baseline | runs after |
| #336 decode into aligned storage | decode ns per decoded byte, buffers per block | ran (#368, #459): clean A/B on the quiet layout rows, untouched arms 0.98 to 1.00, arena 1.42 on architectural-1e6 (clears 15 percent and the 26 percent resolve line), 1.13 on architectural-1e5, 1.00 elsewhere; option B kept | median 8.7%, p90 48% | armed for the arena on architectural-1e6 only | runs |
| #339 borrowed block walk, now #398 | evaluate ns per entity, conic and spline rows | `point_at_ns` ellipse 26, bspline3 32, nurbs 54, bspline7 120, bezier 135 ns; no CSV has the construction cost the gate reads, #398 adds it to the geometry harness | median 8.2%, widest 34% | not armed | measure first |
| #341 release profile, wasm simd128 | decode and tessellate ns, native and wasm32 | measured in #399, the note is `PROFILES.md`: six cells, none meets the rule | median 4.7 to 8.7% | not armed (one repetition per cell, about 20 percent noise) | does not run |
| #342 mmap | viewport p95, local file | `script_s` of mmap over read-at 1.014 to 1.114 (#364), never faster | run 1 of the A/A is 7 times run 2 on small entries | not armed | does not run |
| #337 host budget, shrinkable cache | none, a contract | none | none | no metric | runs |
| #340 `hit` made stable | none, a contract | none | none | no metric | runs |
| #343 writer bounds at seal | none, byte identity | none | none | no metric | runs |
| #345 plan contract | none, a contract | none | none | no metric | runs |
| #346 source revision record | none, a contract | none | none | no metric | runs |
| #347 stable entity ids | none, a contract with counts | none | none | no metric | runs |
| libviprs/libviprs#1834 stable entity ids, libviprs side | none, a contract with counts | none | none | no metric | runs |

The derived display blocks have no issue and stay deferred, as the EPIC says.

## Per candidate

- #338 ran (#360). Its primary metric is an exact count: one allocation per tessellation, four to twenty-two through the facade.
- libviprs/libviprs#1832 runs on its stored bytes, which are a count. The modelled viewport cost is a time and is not armed, so ADR 0017's threshold is read on the bytes. The candidate is that issue's own.
- #344 was measured and built behind capability 31 (#470). Both index gates stayed red on files written with it (#482) and no swept point passes (#488), so capability 31 is withdrawn before any release and nothing is adopted.
- libviprs/libviprs#1831 runs after #343, which is in, and needs its own baseline row for the tracked peak at 4M entities, which #334 does not have. The 1e8 writer row (#366) did not run (disk on MERCURY).
- #336 ran against the quiet layout rows and kept option B: untouched arms 0.98 to 1.00, arena 1.42 on architectural-1e6 and 1.13 on architectural-1e5, 1.00 on the rest.
- #339 is now #398 and stays "measure first". Its gate reads the cost of building an owned curve against evaluating it, and no CSV has that number: `point_at_ns` is evaluation. #398 adds `curve_build_ns` and `curve_build_allocs` rows for the conic and spline kinds to the geometry harness and reads them on the #492 turn. At the pin, over every transform and budget, a tessellation costs 13,500 to 88,600 ns on circle, ellipse and trimmed and 33,800 to 285,700 ns on the bezier, bspline and nurbs kinds, so the walk is not on the 0.2.0 path either way.
- #341 was measured in #399: six cells, none meets the rule, the note consumers build from is `PROFILES.md`.
- #342 does not run. The mmap rows of #364 read 1.114 (cold) and 1.057 (warm) for architectural-1e6 and 1.017 and 1.014 for spline-heavy-1e6 as `script_s` of mmap over read-at, all above 1, so the map is not faster. The 5 percent line is not armed for it either, so I read it as "not faster, not provably slower", which is enough not to adopt it.
- Contracts run. Their tests are the check, not a number.

## Still open

- The timing lines stay unarmed until the quiet A/A pair and the quiet geometry and step rows replace the disturbed ones (#492). The two numbers that read about five times worse than in P8 are #493.
- The walk's measurement, #398: two rows in the geometry harness, read on the #492 turn.
- The handshake with the viewer is this fixture list. The viewer's tracker is private, so this repository doesn't cite it. The viewer links here.

## Fixture ids

The fixture ids are the entry names of `crates/pvec-bench/benches/corpus/corpus.lock.json`. The lock's sha256 is `9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b`. The suite inventory of libviprs/libviprs-bench#164 uses the same ids.

- `arc-seam-001`
- `bezier-d3-001`
- `bspline-d3-001`
- `bspline-d5-001`
- `bulge-arc-001`
- `bulge-arc-neg-001`
- `circle-001`
- `closed-by-endpoint-001`
- `closed-periodic-001`
- `ellipse-001`
- `elliptical-arc-001`
- `large-coords-001`
- `layer-state-001`
- `line-001`
- `lwpolyline-closed-001`
- `nonunit-weight-001`
- `nurbs-d2-offconic-001`
- `nurbs-d3-001`
- `polyline-001`
- `polyline2d-001`
- `repeated-knot-c0-001`
- `tiny-radius-001`
- `pathological-1e3`
- `architectural-1e3`
- `architectural-1e5`
- `architectural-1e6`
- `architectural-1e7`
- `mep-1e5`
- `industrial-1e5`
- `huge-coordinate-1e5`
- `spline-heavy-1e5`
- `spline-heavy-1e6`
