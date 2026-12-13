# E1.5 Decision gate: the candidates ranked on the baseline (pvec#335)

Part of #335. I rank the candidates of EPIC E on the rows committed in `docs/bench/e14/` (see `BASELINE.md`: MERCURY linux-aarch64, pinned at `c7650a9`) with the rule in `docs/bench/rules.toml`: a candidate is adopted at 15 percent gain on its primary metric, no other tracked metric more than 5 percent worse, and a margin counts only if it is 3 times the A/A spread of that metric. The hard list (conformance, hostile, limits, fidelity, identity) is never traded. I don't write "significant" anywhere.

## What the baseline can and cannot resolve

The A/A spread I use is the per-case one worked out from the committed A/A pairs (the table in `BASELINE.md`), not the `[spread]` table of `rules.toml`, because that table is the widest case over all cases and the geometry part of it is overstated by a key bug in `harness aa-rules` (described in `BASELINE.md`). With resolve at 3, the 15 percent line is armed for a metric whose spread is at most 5 percent, and the 5 percent regression line only if its spread is at most 1.7 percent.

- Exact counts (bytes, ranges, allocations, stored bytes, index bytes): spread 0, both lines armed.
- Geometry `ns_per_tess`: median case 4.7 percent, widest 15 percent. The 15 percent line is armed on the median case only, the 5 percent line is not.
- Layout decode (`entities_per_s`): median 8.7, p90 48 percent. Not armed.
- Geometry `point_at_ns`, `derivative_ns`, `bounds_ns`: median 7 to 10 percent. Not armed.
- Progressive times (`tier0_s`, `refine_full_s`): the widest spread is 1.5 (150 percent). Not armed.

The baseline layout and geometry runs were disturbed by other containers on MERCURY (`BASELINE.md`), and the A/A ran in the same conditions, so every timing above is a statement about that load and not about the code. I do not read an A/B off these rows. #336's decode rows against this baseline came out 1.7 to 2.8 times faster on arms that #368 does not touch, which is the disturbance showing, not a win.

## Ranking

The rows are in rank order: an armed exact count first, then the candidates that wait on a quiet rerun, then the ones the numbers say no to. Contracts have no number to rank and run because the spec asks for them.

| Candidate | Primary metric | Baseline | A/A spread | Armed | Verdict |
|---|---|---|---|---|---|
| #338 `tessellate_into` | allocations per curve (count) | `allocs_per_tess` 1 on every kind and budget, facade 4 to 22 | 0 | armed (exact count) | runs |
| libviprs/libviprs#1832 flatten against instance | stored bytes (ADR 0017 sets the threshold) | `file_bytes` 17,824,896 (architectural-1e6), 122,753,728 (spline-heavy-1e6) | 0 | armed (exact count) | runs |
| #344 leaf and payload block size, codecs | bytes moved per viewport, Tier 0 times held | `bytes_total` 962,507,059 and 1238 ranges (architectural-1e6), 3,500,230,923 and 5184 (spline-heavy-1e6) | bytes 0, Tier 0 time up to 1.5 | bytes armed (exact count), Tier 0 time not armed | runs after |
| libviprs/libviprs#1831 streamed conversion | tracked peak at 4M entities | none in #334 (a libviprs row) | none | not armed, no baseline | runs after |
| #336 decode into aligned storage | decode ns per decoded byte, buffers per block | `entities_per_s` soa 222.6M, aos 165.0M, record 39.1M (architectural-1e5) | median 8.7%, p90 48% | not armed | measure first |
| #339 borrowed block walk | evaluate ns per entity, conic and spline rows | `point_at_ns` ellipse 26, bspline3 32, nurbs 54, bspline7 120, bezier 135 ns | median 8.2%, widest 34% | not armed | measure first |
| #341 release profile, wasm simd128 | decode and tessellate ns, native and wasm32 | native as #336 and #339, wasm none (`pvec_wasm_bytes` empty, #433) | median 4.7 to 8.7% | not armed, no wasm baseline | measure first |
| #342 mmap | viewport p95, local file | step pvec arm p95 13.181 ms (architectural-1e5), disturbed | run 1 of the A/A is 7 times run 2 on small entries | not armed | does not run |
| #337 host budget, shrinkable cache | none, a contract | none | none | no metric | runs |
| #340 `hit` made stable | none, a contract | none | none | no metric | runs |
| #343 writer bounds at seal | none, byte identity | none | none | no metric | runs |
| #345 plan contract | none, a contract | none | none | no metric | runs |
| #346 source revision record | none, a contract | none | none | no metric | runs |
| #347 stable entity ids | none, a contract with counts | none | none | no metric | runs |
| libviprs/libviprs#1834 stable entity ids, libviprs side | none, a contract with counts | none | none | no metric | runs |

The derived display blocks have no issue and stay deferred, as the EPIC says.

## Per candidate

- #338 runs first because its primary metric is an exact count and the baseline gives it a number the rule can use: one allocation per tessellation, four to twenty-two through the facade.
- libviprs/libviprs#1832 runs on its stored bytes, which are a count. The modelled viewport cost is a time and is not armed, so ADR 0017's threshold is read on the bytes.
- #344 runs after a quiet baseline of the progressive report: its bytes are armed, but the rule holds the Tier 0 times, and those are not.
- libviprs/libviprs#1831 runs after #343, which is in, and needs a baseline row for the tracked peak at 4M entities that #334 does not have. The 1e8 writer row (#366) did not run (disk on MERCURY).
- #336 is built (#368). Its before and after waits for a quiet rerun of the baseline layout, because the 15 percent line is not armed on the decode rate at the spread this baseline has.
- #339 stays gated behind #336 and needs the same quiet rerun, since `point_at_ns` is not armed either.
- #341 needs #433 (the wasm size row) and a quiet rerun of both native and wasm rows. Its 5 percent rule is not armed.
- #342 does not run. The mmap rows of #364 read 1.114 (cold) and 1.057 (warm) for architectural-1e6 and 1.017 and 1.014 for spline-heavy-1e6 as `script_s` of mmap over read-at, all above 1, so the map is not faster. That is measured on main `89b94b3` on MERCURY and sits in #364, not in this PR. The 5 percent line is not armed for it either, so I read it as "not faster, not provably slower", which is enough not to adopt it.
- Contracts run. Their tests are the check, not a number.

## Still open

- The baseline progressive rows (#334).
- A quiet rerun of the baseline layout, then #336 again.
- `harness aa-rules` keyed on `curve`, `transform` and `budget_px` for the geometry rows, then the `[spread]` table regenerated.
- The viewer's baseline issue linking this one and naming the same fixture ids.
