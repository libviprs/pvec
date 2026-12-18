# Tuning log (P8.6, pvec#65 and pvec#192)

This is the log of the tuning pass over the numbers P8.2 to P8.5 measured. It is the one place that says what I changed, what each
change bought, what I measured and left alone, and which thresholds are still missed and why. The tests in
`crates/pvec-bench/tests/issue_65_tuning.rs` hold it to the rules below and to the code, and `tools/tune-check.sh` is the harness that
re-runs the suites and the headline numbers on every step.

## Rules

The rule of this log is that a parameter with no measurement behind it is not tuned here. A row names a metric id that P8.2 to P8.5 measured, the numbers before and after on both platforms, the digest of the corpus they were taken on and the result of the conformance and security re-run.

Tuning does not relax a P1.2 tolerance, does not relax a P4.8 limit, does not widen the decompression expansion ratio, does not disable a checksum, does not delete or weaken a conformance test and does not lower the Tier 0 coverage requirement.

Numbers are native x64 (mars, `linux-x86_64`) and native arm64 (mercury, `linux-aarch64`), never read across the two. Both
hosts were shared (a fuzz container of another job ran on each, one cpu), so a time is the median of three runs taken back to back
and a byte or request count is exact. "Before" is the tip of `main` (the P8.2 to P8.5 reports as committed), "after" is the final
configuration of this branch, re-measured after the last merge with the drivers of `tools/` (the reports under `docs/bench/` are those runs).
The one exception is the geometry report: `geometry.csv` and `GEOMETRY.md` are the second run of the geometry branch (after rows G1 to G4, measured
with `tools/geometry-bench.sh` on both hosts). The geometry crates are not touched by the branch that changed the container and the viewport, so I did not
run that benchmark a third time after the merge... the `ns per segment` of the final `tools/tune-check.sh` on mercury (242 ns on x64 against 244 ns in the report, 339 ns on arm64 against 345 ns) agrees with it.


## Headline metrics

The four numbers the issue names, before (the reports of `main`) and after (the final configuration, the reports of this branch). x64 is
the number in the cell, the arm64 pair is in the trade column, and nothing is read across the two platforms.

| metric | unit | before | after | change | trade |
|---|---|---|---|---|---|
| P8.2 viewport p95, spline-heavy-1e6, x64 | ms | 3188.7 | 78.6 | -97.5% | none for this number. arm64 has no spline-heavy-1e6 in P8.2: its spline-heavy-1e5 goes 72.5 to 15.5 ms (-78.6%). The price is on architectural-1e6, whose p95 reading a local file goes from 31.0 to 67.4 ms on x64 and from 35.9 to 84.4 ms on arm64, because the hot blocks are deflated now and a viewport decodes them (still far inside every P8.2 threshold, the pvec arm is under STEP-HDF's on all 31 entries) |
| P8.3 total bytes of the 200 viewports, architectural-1e6, x64, uncompressed layout | bytes | 2213891512 | 2609576624 | +17.9% | up because a leaf is 32,768 entities (the P8.5 directory and Tier 0 fix) and a viewport reads whole leaves; the bytes the file stores for the same 200 viewports are 962,507,059, which is less than the best swept arm's 1,078,894,209 uncompressed. The verdict counts uncompressed bytes and stays failed, see Still failing |
| P8.4 ns per segment, mean of the 40 rows, x64 | ns | 378.7 | 244.0 | -35.6% | none: arm64 goes 668.3 to 345.4 ns (-48.3%). The sampling margin of G3 costs about 9% more vertices on the splines and the cut of G2 saves them on the conics |
| P8.5 complete Tier 0 at 25 Mbit/s, architectural-1e6, x64 | s | 3.3232 | 0.7923 | -76.2% | none: arm64 goes 3.3251 to 0.7943 s (-76.1%) |

Three of the four improve. P8.3 gets worse by more than 5% and the trade is stated in its row, and so is the one on P8.2 that the hot-block
compression costs on a local file.

## Changes

Every row is a checked-in default or a rule in the code, in the order they were applied. Rows 1 to 3 and 5 to 9 were applied one after the other on
the tip of `main` while the P8.5 run was being chased, and no run was kept that isolates each of them from the others, so the before and
after cells of those rows are the numbers of the metric the row targets at the base of `main` and at the end of the whole pass (the sweeps that
chose a value are quoted in the notes under the table). Rows 4 and G1 to G4 were measured one at a time on the branches that made them, and say so.
The corpus is the one of `corpus.lock.json` for every row. The re-run cell is the full set of suites of the Re-runs section at the final
configuration, which is the only configuration the suites were run on after the branches were merged.

| # | parameter | old | new | metric | before | after | corpus digest | re-run |
|---|---|---|---|---|---|---|---|---|
| 1 | `pvec_stream::PREVIEW_BUDGET_PX` | 0.5 | 0.125 | `preview-2px` | architectural-1e6, worst preview on screen: x64 6.19 px, arm64 6.19 px | x64 1.78 px, arm64 1.78 px | `9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b` | pass: P2.5 10, P2.6 10, P2.8 10, P2.7 28 and 2, P4.8 25, P7.8 matrix 5, P7.8 fuzz 27 (x64 mars and arm64 mercury, `final`) |
| 2 | `pvec_stream::CELL_CAPACITY` | 64 | 32768 | `directory-300ms`, `tier0-1500ms`, `pan-discard-20pct`, `soa-3x-record` | architectural-1e6 at 25 Mbit/s: directory x64 2.143 s, arm64 2.144 s; complete Tier 0 x64 3.323 s, arm64 3.325 s; pan discards x64 43.7%, arm64 43.7%; SoA over per-entity records x64 2.01x, arm64 3.88x | directory x64 0.186 s, arm64 0.186 s; complete Tier 0 x64 0.792 s, arm64 0.794 s; pan discards x64 8.7%, arm64 8.7%; SoA over per-entity records x64 3.24x, arm64 6.27x (one run of the benchmark; the median of 7 quiet runs is under Issue 192) | `9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b` | pass: P2.5 10, P2.6 10, P2.8 10, P2.7 28 and 2, P4.8 25, P7.8 matrix 5, P7.8 fuzz 27 (x64 mars and arm64 mercury, `final`) |
| 3 | `pvec_container::writer::ADVANCED_CHUNK_BYTES` | 65536 (1048576 for a while in between) | 262144 | `viewport-p95-vs-hdf`, `index-vs-best-alternative` | spline-heavy-1e6 viewport p95 x64 3188.7 ms (not run on arm64); spline-heavy-1e5 p95 x64 50.8 ms, arm64 72.5 ms, at most 406 requests | spline-heavy-1e6 p95 x64 78.6 ms (STEP-HDF 297.1 ms); spline-heavy-1e5 p95 x64 11.7 ms, arm64 15.5 ms, at most 16 requests; spline-heavy-1e6 mid-zoom bytes 221,854,632 to 12,219,822 (38x to 2.1x the best alternative) | `9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b` | pass: P2.5 10, P2.6 10, P2.8 10, P2.7 28 and 2, P4.8 25, P7.8 matrix 5, P7.8 fuzz 27 (x64 mars and arm64 mercury, `final`) |
| 4 | `rule: a viewport fetches only the advanced chunks whose record block touches it, in one plan (ReadPlan::advanced_chunks, ContainerReader::advanced_chunk_blocks, the chunk table kept per reader)` | the whole advanced set whenever its union touched the viewport, one plan per chunk | the chunks whose bounds touch the viewport, with the hot blocks' plan, the table worked out once | `viewport-p95-vs-hdf`, `index-vs-best-alternative` | spline-heavy-1e6 with 1 MiB chunks: x64 p95 164.1 ms, p50 141.5 ms, 116.7 MB at p95, 255 requests at most; arm64 p95 203.4 ms, p50 175.5 ms, same bytes and requests | x64 p95 102.3 ms, p50 29.1 ms, 62.3 MB at p95, 36 requests at most; arm64 p95 131.3 ms, p50 36.5 ms, same bytes and requests | `9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b` | pass: P2.5 10, P2.6 10, P2.8 10, P2.7 28 and 2, P4.8 25, P7.8 matrix 5, P7.8 fuzz 27 (x64 mars and arm64 mercury, `final`) |
| 5 | `pvec_container::CodecPolicy::tier0` | lz4 | deflate | `tier0-4s-5mbit` | architectural-1e6 complete Tier 0 at 5 Mbit/s: x64 15.849 s, arm64 15.851 s | x64 3.535 s, arm64 3.537 s | `9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b` | pass: P2.5 10, P2.6 10, P2.8 10, P2.7 28 and 2, P4.8 25, P7.8 matrix 5, P7.8 fuzz 27 (x64 mars and arm64 mercury, `final`) |
| 6 | `pvec_container::CodecPolicy::hot` | none | deflate | `refine-5s` | architectural-1e6 full refinement at 25 Mbit/s: x64 10.374 s, arm64 10.383 s | x64 4.619 s, arm64 4.636 s | `9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b` | pass: P2.5 10, P2.6 10, P2.8 10, P2.7 28 and 2, P4.8 25, P7.8 matrix 5, P7.8 fuzz 27 (x64 mars and arm64 mercury, `final`) |
| 7 | `pvec_container::CodecPolicy::records` | none | lz4 | `viewport-bytes-20pct` | spline-heavy-1e5 largest viewport: x64 24,417,816 bytes, arm64 24,417,816 bytes | x64 12,345,754 bytes, arm64 12,345,754 bytes (together with rows 3 and 4) | `9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b` | pass: P2.5 10, P2.6 10, P2.8 10, P2.7 28 and 2, P4.8 25, P7.8 matrix 5, P7.8 fuzz 27 (x64 mars and arm64 mercury, `final`) |
| 8 | `pvec_container::CodecPolicy::arena` | none | lz4 | `viewport-bytes-20pct` | spline-heavy-1e5 largest viewport: x64 24,417,816 bytes, arm64 24,417,816 bytes | x64 12,345,754 bytes, arm64 12,345,754 bytes (together with rows 3 and 4) | `9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b` | pass: P2.5 10, P2.6 10, P2.8 10, P2.7 28 and 2, P4.8 25, P7.8 matrix 5, P7.8 fuzz 27 (x64 mars and arm64 mercury, `final`) |
| 9 | `rule: the Tier 0 rounding allowance of a preview follows the largest offset of the preview, not 1e-7 of the largest absolute coordinate (pvec_stream stored_bound)` | 1e-7 of the largest absolute coordinate (0.65 world units at UTM offsets against a budget of 0.114) | 1e-7 of the largest offset of the preview | `coverage-complete` | huge-coordinate-1e5 coverage x64 0.9419, arm64 0.9419 (12,010 curves with no preview) | x64 1.0000, arm64 1.0000 | `9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b` | pass: P2.5 10, P2.6 10, P2.8 10, P2.7 28 and 2, P4.8 25, P7.8 matrix 5, P7.8 fuzz 27 (x64 mars and arm64 mercury, `final`) |
| G1 | `rule: mvt tessellate output buffer` | one Vec grown by pushing, one more per composite segment | a 512 vertex stack buffer copied once into the result; longer ones counted first, then written into a buffer of exactly their length | `tessellate-one-allocation` | x64 19 allocations (composite at 0.1 px); arm64 19 | x64 1; arm64 1 (all 40 rows) | `9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b` | pass: P2.5 10, P2.6 10, P2.8 10, P2.7 28 and 2, P4.8 25, P7.8 matrix 5, P7.8 fuzz 27 (x64 mars and arm64 mercury, `final`) |
| G2 | `rule: mvt tessellate chord cut` | a chord too far off is bisected | a chord too far off is cut into ceil(1.1 * sqrt(deviation / tolerance)) pieces, 2 to 64 | `conic-halving-1.5x` | x64 2.00x (circle 1 px to 0.5 px: 64 to 128 segments); arm64 2.00x | x64 1.44x (ellipse 1 px to 0.5 px: 64 to 92); arm64 1.44x | `9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b` | pass: P2.5 10, P2.6 10, P2.8 10, P2.7 28 and 2, P4.8 25, P7.8 matrix 5, P7.8 fuzz 27 (x64 mars and arm64 mercury, `final`) |
| G3 | `rule: mvt tessellate sampling margin` | a chord is accepted when its sampled deviation is inside the tolerance | accepted when the sampled deviation times 1.05 is inside the tolerance | `error-budget-never-exceeded` | x64 bspline3 at 0.25 px reached 0.250185 px; arm64 0.250185 px | x64 worst row 0.948 of its budget (bspline3 at 0.1 px: 0.0947 px); arm64 0.948 | `9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b` | pass: P2.5 10, P2.6 10, P2.8 10, P2.7 28 and 2, P4.8 25, P7.8 matrix 5, P7.8 fuzz 27 (x64 mars and arm64 mercury, `final`) |
| G4 | `rule: spline evaluation window` | de Boor indexed the whole knot vector, evaluator and span lookup not inlined, two-branch finite test | indexes a slice of the span's 2p + 2 knots, both inlined, one compare on x * 0 + y * 0 for the finite test | `bspline3-point-at-150ns` | x64 19.7 ns against the prototype's 18.6; arm64 37.7 against 40.0 (loaded host; 29.7 against 25.0 on a quiet one) | x64 18.0 against 18.7; arm64 26.2 against 24.1 | `9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b` | pass: P2.5 10, P2.6 10, P2.8 10, P2.7 28 and 2, P4.8 25, P7.8 matrix 5, P7.8 fuzz 27 (x64 mars and arm64 mercury, `final`) |

Notes on the rows, and the sweeps behind them (numbers x64 unless a platform is named):

* Row 1. The budget is what the writer is given at the fit zoom. A viewer shows a preview at up to 32 times the fit zoom before the exact
  refinement arrives, so 0.5 px at the fit zoom can never come out under 2 px there. I swept 0.5, 0.25, 0.2, 0.17, 0.15, 0.14, 0.13, 0.125,
  0.12, 0.1, 0.05 and 0.02: 0.13 still gives 2.06 px, 0.125 gives 1.79 px, and the previews grow by a few percent (Tier 0 bytes per viewport
  +9% on architectural-1e6 before compression). The benchmark reads the checked-in default, so what is measured is what ships.
* Row 2. At 64 entities a leaf the block directory and the spatial directory were 5.7 MB that every viewer reads before it can draw anything.
  I swept 64 to 65,536 with the other parameters at their final values, and 32,768 is the smallest power of two at which every progressive
  threshold the capacity can move is met: the directory (3 round trips instead of 5), Tier 0 on both links, the pan, and with it the SoA decode
  ratio, which was 2.01x on x64. The price is bytes, since a viewport reads whole leaves: it is the failed `block-size-within-10pct` and the
  `index-vs-best-alternative` bytes of `architectural-1e6` below. `build_directory` and `classify` take the capacity as an argument, the
  structural fixtures pass the 64 they were written for, and the writer halves the capacity until every block is under 16 MiB (a quarter of the
  browser preset's ceiling; `issue_65_block_guard` holds it, the corpus never triggers it).
* Row 3. The chunk size is a block packing threshold. On spline-heavy-1e5 I swept 64 KiB, 256 KiB, 1 MiB and 4 MiB while the whole advanced set
  was still read: p95 44.1, 17.5, 14.6 and 15.3 ms, ranges 401, 104, 30 and 12, so 1 MiB was where it stopped paying and I set it. Row 4 then
  made a viewport read only the chunks it touches, which turns a coarse chunk from a saving into a cost, and the sweep of "The sweeps behind
  the rows" below (priced on links, with row 4 in) puts the optimum at 256 KiB: cheapest at 10^6, within 3% at 10^5, and a file 3.2% over the 1 MiB one.
  The two values are one row because 1 MiB never shipped: the value is 64 KiB before and 256 KiB after.
* Row 5. With 32,768 entities a leaf, a leaf is hundreds of kilobytes and the link is what a viewer waits on. On this entry deflate stores 0.666 of
  the raw bytes where LZ4 stores 0.795 (P5.4's own measurement), which takes about 0.4 s off the 5 Mbit/s Tier 0.
* Row 6. The refinement of a viewport of architectural-1e6 moves about 5.5 MB of exact data, nearly all of it hot blocks. P8.3 measured LZ4 at 0.52 to
  0.63 of the raw bytes and the deflate arm of P8.2 at 0.34. With LZ4 the refinement is 5.1 s at the old leaf size and 6.3 s at the new one, with deflate
  it is 3.9 s and 4.4 s, so deflate is the only choice that meets the 5 s. The price is local decode time, and it is real: the p95 of a recorded viewport
  on architectural-1e6 read from a local file goes from 31.0 to 67.4 ms (x64) and from 35.9 to 84.4 ms (arm64). No threshold is judged on it, and it
  is in the trade column of the headline table so the trade can be re-made.
* Rows 7 and 8. LZ4 stores the advanced records and arenas at about 0.6 of the raw bytes and decodes at gigabytes a second, so it costs 16% of the p95
  of spline-heavy-1e5 against none. Deflate would store 0.5 but costs 2.4 times the p95 of LZ4, and since a viewport reads every chunk it touches the
  decode time counts at once. That is why this class is not deflate like the hot blocks. The metric of the row is the bytes of the largest viewport
  of spline-heavy-1e5 (the chunk size and row 4 are in that number too).
* Row 9. The vertices are stored as f32 offsets from an f64 origin and the bound is measured after that quantisation, so the value that is rounded is
  the offset. For a drawing at UTM-scale offsets the old allowance came to 0.65 world units against a whole budget of 0.114, and not one of the 12,010
  deferred curves could be given a preview. `issue_65_preview_rounding` holds the bound to an independent sampling.
* The golden digests of the writer, the generated artifacts and `corpus.post159.lock.json` were blessed for rows 5 to 8 (the bytes of the file changed
  on purpose); `corpus.lock.json`, which the reports cite, is not rewritten.

## E2.1 decode into aligned storage (pvec#336)

This is the before and after of #368, the variant that decodes into a scratch and aligned storage with recycling (Option B of the issue, no new `unsafe`). It is a win on one entry and nothing on the others, and I am writing it down either way. The A/B and the call are in `E21-DECODE.md`, the rows are the ones already committed, nothing here was measured again.

Before (A) is the baseline layout rerun at the pin `c7650a9`, job `pvec-e14-baseline-layout`, 09:07Z to 09:15Z on 2026-12-13, rows in `e14/baseline-rerun/linux-aarch64/layout.rows.csv`. After (B) is job `pvec-e21-decode-rows` on main `89b94b3`, which includes #368, 09:15Z to 09:21Z, rows in `e21/linux-aarch64/layout.rows.csv`. Both ran on MERCURY (linux-aarch64, Apple M1, rustc 1.99.1) with nothing else on the host, one run per side. There is no x64 pair: the issue's rows were taken on arm64 only, and I do not read across platforms. The first A side of that day was disturbed by other containers and showed 1.7 to 2.8 times on arms #368 does not touch, so it is not used.

The columns are decode `entities_per_s` in millions (A, B, B over A) and the p95 of one decode pass in milliseconds (A, B).

| entry | arm | A | B | B/A | p95 A ms | p95 B ms |
|---|---|---|---|---|---|---|
| architectural-1e5 | soa | 153.00 | 150.01 | 0.98 | 0.662 | 0.664 |
| architectural-1e5 | record | 126.71 | 126.60 | 1.00 | 0.786 | 0.788 |
| architectural-1e5 | aos | 376.27 | 375.14 | 1.00 | 0.267 | 0.283 |
| architectural-1e5 | arena | 6.84 | 7.73 | 1.13 | 0.136 | 0.121 |
| architectural-1e5 | variable | 45.01 | 44.17 | 0.98 | 0.021 | 0.021 |
| mep-1e5 | soa | 126.94 | 124.93 | 0.98 | 0.770 | 0.794 |
| mep-1e5 | record | 90.40 | 88.97 | 0.98 | 1.083 | 1.097 |
| mep-1e5 | aos | 292.97 | 292.21 | 1.00 | 0.334 | 0.334 |
| mep-1e5 | arena | 6.85 | 6.83 | 1.00 | 0.477 | 0.481 |
| mep-1e5 | variable | 32.81 | 32.62 | 0.99 | 0.100 | 0.100 |
| industrial-1e5 | soa | 132.29 | 129.85 | 0.98 | 0.738 | 0.757 |
| industrial-1e5 | record | 92.21 | 91.98 | 1.00 | 1.051 | 1.058 |
| industrial-1e5 | aos | 380.82 | 381.02 | 1.00 | 0.256 | 0.257 |
| industrial-1e5 | arena | 5.77 | 5.78 | 1.00 | 0.570 | 0.568 |
| industrial-1e5 | variable | 26.01 | 25.69 | 0.99 | 0.127 | 0.131 |
| spline-heavy-1e5 | soa | 129.88 | 129.00 | 0.99 | 0.312 | 0.315 |
| spline-heavy-1e5 | record | 85.33 | 85.14 | 1.00 | 0.473 | 0.472 |
| spline-heavy-1e5 | aos | 355.91 | 359.64 | 1.01 | 0.116 | 0.112 |
| spline-heavy-1e5 | arena | 4.38 | 4.36 | 1.00 | 13.764 | 13.820 |
| spline-heavy-1e5 | variable | 16.98 | 16.98 | 1.00 | 3.549 | 3.551 |
| architectural-1e6 | soa | 152.20 | 149.04 | 0.98 | 6.643 | 6.669 |
| architectural-1e6 | record | 125.43 | 125.32 | 1.00 | 7.947 | 7.950 |
| architectural-1e6 | aos | 355.24 | 334.46 | 0.94 | 2.810 | 3.119 |
| architectural-1e6 | arena | 5.79 | 8.20 | 1.42 | 1.641 | 1.233 |
| architectural-1e6 | variable | 43.87 | 43.60 | 0.99 | 0.216 | 0.218 |

How I read it, with the rule of `rules.toml` (adopt at 15 percent on the primary metric, nothing else more than 5 percent worse, a margin counts only at 3 times the A/A spread, and the committed decode A/A median is 8.7 percent, so about 26 percent):

* architectural-1e6 arena, 1.42: clears 15 percent and the 26 percent line. This is the one row that moved for real.
* architectural-1e5 arena, 1.13: under 15 percent, not adopted on its own.
* mep, industrial and spline-heavy at 1e5, arena 1.00: no gain.
* soa, record and variable sit at 0.98 to 1.01 on every entry, which is inside the spread. aos on architectural-1e6 reads 0.94 and #368 does not touch that arm, so I read it as noise at an 8.7 percent spread.

Option B stays and Option A (the fourth `unsafe` block and the amendment to ADR 0016) is not adopted: the issue adopts A only if the copy that is left costs at least the rule's margin of decode time on the hot-block rows, and these rows have no arm with the copy removed and three of five entries do not move. The unsafe count stays at three. If a later row shows the remaining copy at 15 percent or more, A is reopened from this table.

Not claimed: One run per side, so the spread of the arena arm is not measured and I used the layout median. The wasm high-water mark, the bomb and the fault walk of the acceptance are tests of #368 and are not read here. The disturbed 02:34Z baseline and the first #336 run (`336-bench-out`) are not used for any number above.

## E3.4 leaf sub-blocks (pvec#344, pvec#430)

Capability 31 with 64 KiB sub-blocks (ADR 0024, option A) was measured, not adopted, withdrawn before any release (#488): the two leaf gates were red on files written with it and no swept point passes. The thresholds did not move. One MERCURY turn, job `pvec-e344-rejudge`, linux-aarch64, tree `cbb4bae`, 513 pinned rows, in `LEAF-REJUDGE.md` and `leaf-rejudge.csv`. Bytes and ranges are exact counts, so I read them as they are. One turn, so no spread is claimed for the viewport times.

| measure | before (one block a leaf) | with 64 KiB sub-blocks | the line |
|---|---|---|---|
| index-vs-best-alternative | FAIL 7 of 7 | FAIL 7 of 7 | no more ranges than the best alternative, at most 1.25x its bytes |
| mid-zoom bytes against the best alternative | 3.3x to 10.3x | 1.6x to 4.0x | 1.25x |
| mid-zoom ranges | 2.56 to 17.82 | 6.4 to 28.48 | best alternative: 4.06 to 8.78 |
| block-size-within-10pct, 10^5 | 287.4% over | 118.1% over | 10% |
| block-size-within-10pct, 10^6 | 141.9% over | 49.0% over | 10% |

Bytes fell by 22% to 65%, and the ranges half went from 5 of 7 entries under the best alternative to none. The model of ADR 0024 was optimistic: it priced 99,851,628 bytes for the 200 viewports of architectural-1e5 and the reader moved 356,510,472. #488 then reconciled the model with the reader and swept sub-block size, merge gap and packing order by count: 0 of 54 points pass the bytes half in `LEAF-GATE.md`, the best point per entry being 1.4x to 2.6x over on ranges and 2.0x to 3.3x over on bytes at once, and 0 of 36 pass both halves on any entry in `LEAF-POINT.md`. Not claimed: the planner and the async reader never read kind 18, so the 200 viewports were planned on a twin file written without the option, and the progressive thresholds were never measured on a file with the option.

| row | state |
|---|---|
| E3.4 leaf sub-blocks (capability 31) | measured, not adopted, withdrawn: id 31 and block kind 18 retired before any release, thresholds untouched, the index gate stays red on the shipped layout (#517, #518) |

## The sweeps behind the rows

### Advanced chunk size

Each viewport priced on a link as `requests x RTT + bytes x 8 / rate`, one request at a time, over the 200 recorded viewports,
on the file the writer defaults make (LZ4), reads at most 64 KiB apart merged. Mean seconds a viewport:

| chunk | `spline-heavy-1e5` 25 Mbit/s, 60 ms | 5 Mbit/s, 200 ms | file bytes | `spline-heavy-1e6` 25 Mbit/s, 60 ms | 5 Mbit/s, 200 ms | file bytes |
|---|---|---|---|---|---|---|
| 64 KiB | 1.488 | 6.513 | 13,262,696 | 7.262 | 33.606 | 132,540,976 |
| 256 KiB | 1.535 | 6.881 | 12,341,936 | 7.156 | 33.186 | 122,753,728 |
| 512 KiB | not run | not run | not run | 7.656 | 35.973 | 120,292,000 |
| 1 MiB | 1.646 | 7.934 | 11,964,360 | 8.611 | 41.441 | 118,910,464 |
| 4 MiB | 2.013 | 9.799 | 11,892,408 | not run | not run | not run |

256 KiB is the cheapest at 10^6 and within 3% of the cheapest at 10^5, with a file 3.2% over the 1 MiB one. 64 KiB buys nothing at 10^6 and costs 11%.

### Range-coalescing window (`ReaderConfig::gap_threshold`)

The same pricing, the same files, the reads of a cold reader with no merging, merged at each gap afterwards (the reader and
`merge` use the same rule). Mean seconds a viewport at 25 Mbit/s and 60 ms, requests one at a time:

| gap | architectural-1e5 | architectural-1e6 | spline-heavy-1e5 | spline-heavy-1e6 (1 MiB chunks) |
|---|---|---|---|---|
| 0 | 1.130 | 3.646 | 4.761 | 24.143 |
| 16 KiB | 0.510 | 1.946 | 1.646 | 8.611 |
| 64 KiB | 0.508 | 1.945 | 1.646 | 8.611 |
| 256 KiB | 0.509 | 1.949 | 1.646 | 8.611 |
| 1 MiB | 0.639 | 2.102 | 1.684 | 9.986 |
| 4 MiB | 0.639 | 3.393 | 2.233 | 10.910 |

The cost is flat from 16 KiB to 256 KiB: a leaf is 0.4 MB now and the chunks are 0.25 to 1 MiB, so the gaps between wanted blocks
are either a few bytes (they merge at any window) or megabytes (they never do). 64 KiB is in the middle of that plateau, and
a larger window only adds cost (1 MiB: +8% on `architectural-1e6`, +16% on `spline-heavy-1e6`).


### Prefetch margin (E3.5b, pvec#372)

I swept `DEFAULT_PREFETCH_MARGIN_PX` (128) against 0, 64, 128 and 256 px as a model over the shipped planner (`harness prefetch`, PR #389), on `architectural-1e5`, `spline-heavy-1e5` and `architectural-1e6`, with the three links of #334 (`5mbit-100ms`, `25mbit-50ms`, `100mbit-20ms`). Every row, losers included, is in `docs/bench/prefetch.csv` with its pins (arm64 from mercury, x64 from the NAS, both at commit 89b94b3). The model times nothing, it counts bytes over 40 pan scripts of 4 pans, so the two platforms give the same value in every row (the rows of the 1e5 entries also came out identical on the MacBook arm64). The tests in `crates/pvec-bench/tests/issue_372_results.rs` hold this section and the CSV to the model. The model has no request count row, only bytes and pan latency.

Mean pan latency in seconds, then the bytes of `architectural-1e6` (the entry where a pan costs the most):

| margin px | 5mbit-100ms | 25mbit-50ms | 100mbit-20ms | visible bytes per pan | prefetch bytes per script | wasted bytes per script |
|---|---|---|---|---|---|---|
| 0 | 1.7514 | 0.3610 | 0.0929 | 1,072,388 | 0 | 0 |
| 64 | 1.8324 | 0.3770 | 0.0969 | 1,123,404 | 56,868 | 56,867 |
| 128 (default) | 1.8482 | 0.3798 | 0.0975 | 1,134,052 | 80,888 | 72,053 |
| 256 | 2.0392 | 0.4183 | 0.1072 | 1,252,596 | 321,450 | 133,932 |

On `architectural-1e5` margin 0 gives 0.2216, 0.0469 and 0.0124 s against 0.2845, 0.0601 and 0.0158 s at 128 (22% better), and 256 is within 0.5% of 0. On `spline-heavy-1e5` 256 gives 0.0567, 0.0125 and 0.0034 s against 0.0662, 0.0146 and 0.0040 s at 128 (about 14% better) and 0 is 1.5% better than 128. The p95 is the same for all margins on both 1e5 entries.

The planner coalesces a margin block that touches a visible request into it, so a wider margin mostly turns into visible bytes on a pan, and the model prices that as latency. On the three links the order is the same: margin 0 is the best on the 1e6 entry (5.2%, 4.9% and 4.7% better than 128), 256 is 10% worse than 128 there, and nothing beats 128 by the 15% the rule asks for on every entry. So the default stays at 128 by the tuning rule (E-D17), with these numbers behind it. The model does recommend looking at 0 for the large drawings, since it never saves a pan anything there and wastes 89% of what it prefetches at 128, but that is a 5% gain and it is not mine to arm. The model assumes the prefetch finishes before the next pan, so it is the best case for a margin, and it still does not pay.

## Issue 192

The six items of the issue and the two that rode along, each with its disposition and the numbers (x64 and arm64 measured on mars and mercury; decisions are recorded as accepted with their reason):

- viewport p95 on `spline-heavy-1e6` (x64): resolved. 3,188.7 ms became 78.6 ms against STEP-HDF's 297.1 ms (rows 3 and 4); `viewport-p95-vs-hdf` passes on all 31 entries on x64 and all 30 on arm64.
- index bytes moved: improved, not met, still failing with its cause. Mid-zoom bytes against the best alternative: `spline-heavy-1e6` 221,854,631 to 12,219,822 against 5,887,375 (38x to 2.1x), `spline-heavy-1e5` 22,239,313 to 3,921,415 against 933,592 (24x to 4.2x). `architectural-1e6` is 7,804,076 against 1,223,623 (6.4x, it was 5.4x) and the three other 10^5 entries and `huge-coordinate-1e5` are worse than before (7.3x to 10.3x, they were 2.8x to 5.9x). The ranges are 17.82 against 8.34 (`spline-heavy-1e6`) and 7.14 against 4.06 (`spline-heavy-1e5`), more than the best model's, and fewer than the best model's on every other entry. The cause that is left is the leaf of about 0.4 MB.
- block size, 64% and 105% over the best swept arm at 10^5 and 10^6: open, accepted for the freeze (#66). Uncompressed bytes of the 200 viewports against the best swept arm: `architectural-1e6` 2,609,576,624 against 1,078,894,209 (142% over, it was 105%) and `architectural-1e5` 633,335,736 against 163,488,853 (287% over, it was 64%); the stored bytes of the file the writer makes are 962,507,059 and 237,841,569. Nothing was changed to count stored bytes: that would relax a threshold, which #65 forbids. Whether the verdict should count stored bytes is a decision for Rom, in the freeze.
- SoA over per-entity records (x64): resolved. 3.24x in the committed run (x64: 5.166e8 against 1.597e8 entities a second; it was 2.01x), which the leaf of row 2 bought. The ratio sits close to the limit and depends on host load: the median of 7 runs of the decode benchmark back to back on mars with nothing of mine running next to them (the load average was 1.6 to 1.8, one cpu of it another job's) is 3.15x, with the runs at 3.12x, 3.20x, 3.15x, 3.18x, 2.95x, 3.16x and 2.96x, so two of the seven single runs were under 3.0x and the median is not. Nothing in this branch touches the hot block decode. arm64 is 6.27x in the committed run and 4.86x median of 7 (4.71x to 5.46x).
- cubic `point_at` against the P1.3 prototype: x64 resolved (19.7 ns against 18.6 became 18.0 against 18.7 by G4); arm64 open, accepted: 26.2 ns against 24.1 ns, 8.7% slower, with the reason below.
- `tessellate` allocations: resolved, 19 allocations per curve to 1 on x64 and on arm64 (40 rows each), by G1.
- conic halving: resolved, 2.00x to 1.44x (limit 1.5x) on both platforms, by G2.
- the cubic at 0.25 px reached 0.250185 px: resolved, all 40 rows inside their budgets, the worst at 0.948 of its budget, by G3.

### The arm64 `point_at` miss (accepted)

The committed first run showed arm64 passing (37.7 ns against 40.0) only because the host was loaded to 6 or more and both numbers were waiting. On a quiet
host the base was 29.7 ns against 25.0 (19% slower) and G4 halves that gap. Taking the finite-result test out of `eval` altogether (not done) recovers about
0.5 ns on arm64 and 1.8 ns on x64, so it is not what is left; the rest (about 2 ns) I could not attribute without `perf`, which the containers do not have.
What it buys is that `eval` is the one evaluator that also serves derivatives of any order, refuses an overflow to infinity and answers a parameter at a knot
from either side, and the 150 ns limit has a factor of five of room. The verdict stays a FAIL on arm64 and `geometry.csv` says so. The P1.3 prototype is
the reference, not a threshold, and issue #192 itself says a 6% gap is fine to accept in the freeze with a written reason; this is the reason.

### The preview error of `huge-coordinate-1e5` (0 became 1.98 px)

The first tuning run showed `worst_preview_px` of `huge-coordinate-1e5` going from 0 to 1.98 px. The old harness did measure it, over nothing: it is the
largest stored error bound over the previews of the viewport, and on that entry the committed `progressive.csv` had `preview_fraction` 0 on every arm and
`coverage` 0.9419, because the rounding allowance defect (row 9) left 12,010 curves without a preview. The maximum was over an empty set and the
`preview-2px` verdict passed on it vacuously. I re-ran P8.5 on both platforms after the merge: `huge-coordinate-1e5` has coverage 1.0000 and a worst preview of 1.98 px on x64, 1.0000 and 1.98 px on arm64, with a preview for every curve that has one to give. A preview is held to
`PREVIEW_BUDGET_PX` (0.125 px at the fit zoom) and the benchmark's viewports show it up to 16 times larger than that, which is at most 2.0 px by
construction, so 1.98 is the budget used up and not a defect. `progressive.csv` and `PROGRESSIVE.md` hold the new rows.

### Decisions already taken, and why

* Cubic `point_at` on arm64 stays 8.7% over the P1.3 prototype: accepted, with the reason above.
* Block size / total viewport bytes (`block-size-within-10pct`): the verdict is not changed to count stored bytes. That would relax a threshold, which #65
  forbids. The failure is accepted for the freeze (#66) with the numbers: the verdict counts uncompressed bytes, and the shipped total of `architectural-1e6` is
  2,609,576,624 against 1,078,894,209 for the best arm (142% over) and `architectural-1e5` 633,335,736 against 163,488,853 (287% over). The cause is the 32,768
  entity leaf, since a viewport reads whole leaves; the stored bytes of the file the writer makes are 962,507,059, which is under the best arm's 1,078,894,209. The decision on the metric
  is for the freeze.
* Index bytes moved (`index-vs-best-alternative`): improved a lot on the two spline-heavy entries (38x to 2.1x on `spline-heavy-1e6`, 24x to 4.2x on `spline-heavy-1e5`), worse on the 10^5 entries that read leaves (7.3x to 10.3x, they were 2.8x to 5.9x), and still failing on
  `architectural-1e6` at 6.4x, because a viewport reads whole leaves of about 0.4 MB where the best alternatives read records of 16 to 512 KiB. The leaf size is what
  the progressive thresholds need, so I did not trade it back. I looked for a cheap fix that touches none of the forbidden parameters and found none that does not
  undo row 2.

## Re-runs

The suites the issue names, run by `tools/tune-check.sh` at the final configuration (the tip of this branch after both merges), one container per host: P2.5 (`issue_38_structural`), P2.6 (`issue_39_geometric`), P2.8 (`issue_41_gates`), P2.7 (`issue_40_hostile` and the conformance `hostile`), P4.8 (`issue_9_limits`), the P7.8 capability matrix and the P7.8 fuzz seed, smoke, decompress, mutator, gate and regression suites. Counts are tests passed, none failed or skipped.

| row | P2.5 | P2.6 | P2.7 | P4.8 | P7.8 matrix | P7.8 fuzz | host |
|---|---|---|---|---|---|---|---|
| final, native x64 | pass 10 | pass 10 | pass 28 and 2 | pass 25 | pass 5 | pass 27 seeds and regression tests, targets in the text below | mars |
| final, native arm64 | pass 10 | pass 10 | pass 28 and 2 | pass 25 | pass 5 | pass 27 seeds and regression tests, targets in the text below | mercury |

The P7.8 fuzz targets ran at the final configuration with `tools/fuzz.sh`, in containers, one at a time per host: all six targets (`fuzz_header`, `fuzz_directory_traversal`, `fuzz_immediate_blocks`, `fuzz_advanced_blocks`, `fuzz_decompress_boundary`, `fuzz_component_streams`), 300 s each on mercury (arm64; 24.2, 9.0, 32.8, 19.8, 8.4 and 13.9 million executions) and 120 s each on mars (x64; 13.7, 3.7, 25.7, 9.9, 2.6 and 5.6 million executions). The mars run is shorter than the five minutes I was asked for because the progressive benchmark of `spline-heavy-1e6` took 51 minutes on that host and the deadline did not leave the rest. No crash, out-of-memory or timeout artifact came back from either host, and so no new finding. The 4 hour nightly run is pvec#190 and is not part of this.

No test file of those suites was changed: the suite test files unchanged against main are `crates/pvec-harness/tests/issue_38_structural.rs`, `issue_39_geometric.rs`, `issue_41_gates.rs`, `crates/pvec-testkit/tests/issue_40_hostile.rs`, `crates/pvec-conformance/tests/hostile.rs`, `crates/pvec-container/tests/issue_9_limits.rs` and the `pvec-fuzz` tests (`git diff origin/main...HEAD` over those paths is empty), so no P4.8 limit, no P1.2 tolerance and no conformance assertion was loosened or deleted. What did change in tests is the pin of a default that moved on purpose (for example `PREVIEW_BUDGET_PX` 0.5 to 0.125 and `CELL_CAPACITY` 64 to 32768 in their own tests, the Tier 0 codec in `issue_149_tier0_block`), tests that read stored bytes now decompress them first, and the golden digests (`pvec-container/tests/golden/digests.txt`, `pvec-testkit/tests/golden/artifact-digests.txt`) were blessed for the new bytes of the default file. The decompression expansion ratio and every checksum are as they were.


## Still failing

Every verdict the committed reports still compute as FAIL, with the line the report prints (the numbers) and what I decided. Nothing that passes is listed.

- repeat-spread-20pct on linux-x86_64: FAIL (5 of 108 stage times vary by more than 20%: architectural-1e3 local directory_s (161.2%); architectural-1e3 local refine_first_s (60.8%); architectural-1e3 local refine_full_s (60.8%); architectural-1e3 local tier0_s (65.1%); architectural-1e5 local directory_s (38.1%))
  Noise, not a tuned number: the five stage times are on the `local` arm of the 10^3 and 10^5 entries, where a stage is microseconds and one scheduler hiccup is a large share. No modelled-network stage and no entry of 10^6 is over 20%. It failed on x64 in the first run too (5 of 108) and I did not exclude the noisy rows. Left for the freeze (#66).

- index-vs-best-alternative on linux-aarch64: FAIL (7 of 7 entries over 1.25x the cheapest alternative's viewport cost: architectural-1e5 (5mbit-100ms 4.87x, 25mbit-50ms 2.90x, 100mbit-20ms 2.16x; shipped 2.56 ranges and 2421696 bytes against the best alternatives' 4.74 and 234020); architectural-1e6 (5mbit-100ms 4.61x, 25mbit-50ms 3.38x, 100mbit-20ms 2.74x; shipped 6.94 ranges and 7804076 bytes against the best alternatives' 8.78 and 1223623); mep-1e5 (5mbit-100ms 4.68x, 25mbit-50ms 3.02x, 100mbit-20ms 2.31x; shipped 3.36 ranges and 3638682 bytes against the best alternatives' 5.64 and 450653); industrial-1e5 (5mbit-100ms 4.30x, 25mbit-50ms 2.81x, 100mbit-20ms 2.18x; shipped 3.38 ranges and 3283938 bytes against the best alternatives' 5.68 and 451958); huge-coordinate-1e5 (5mbit-100ms 5.57x, 25mbit-50ms 3.67x, 100mbit-20ms 2.81x; shipped 3.36 ranges and 4801017 bytes against the best alternatives' 5.46 and 531023); spline-heavy-1e5 (5mbit-100ms 3.43x, 25mbit-50ms 2.82x, 100mbit-20ms 2.49x; shipped 7.14 ranges and 3921415 bytes against the best alternatives' 4.06 and 933592); spline-heavy-1e6 (5mbit-100ms 2.00x, 25mbit-50ms 1.92x, 100mbit-20ms 1.86x; shipped 17.82 ranges and 12219822 bytes against the best alternatives' 8.34 and 5887375))
  The gate judges one viewport cost since the addendum of issue 522 in ADR 0005, and it reads FAIL on 7 of 7 entries. The index gate is red, and the addendum of issue 522 accepts the red for v1 (it was accepted for 0.2.0 by the addendum of issue 518), so the row is `ACCEPTED RED` in `docs/FREEZE-v1.md`, not `FROZEN`.
  Cause: a viewport reads whole leaves of 32,768 entities (about 0.4 MB), and the best alternatives read records of 16 to 512 KiB. The bytes got better on the two spline-heavy entries (38x to 2.1x and 24x to 4.2x the best alternative, by the chunk reads) and worse on the others that read leaves (architectural-1e5 3.1x to 10.3x, mep-1e5 2.8x to 8.1x, industrial-1e5 3.1x to 7.3x, huge-coordinate-1e5 5.9x to 9.0x, architectural-1e6 5.4x to 6.4x), while the ranges fell on four of those five (`architectural-1e6` went from 6.64 to 6.94 ranges). The leaf is what the progressive thresholds need (row 2), so I did not trade it back. Left for the freeze (#66).

- block-size-within-10pct on linux-aarch64: FAIL (2 of 2 scales more than 10% off the best arm: architectural-1e5 (shipped 633335736 bytes against 163488853, 287.4% over); architectural-1e6 (shipped 2609576624 bytes against 1078894209, 141.9% over))
  Accepted for the freeze (#66), not changed: the verdict counts uncompressed bytes and I did not change it to count stored bytes, which would relax a threshold. Cause: the 32,768 entity leaf. The stored bytes of the file the writer makes for the same 200 viewports are 962,507,059 at 10^6, under the best arm's 1,078,894,209 uncompressed. The decision on the metric is for the freeze.

- index-vs-best-alternative on linux-x86_64: FAIL (7 of 7 entries over 1.25x the cheapest alternative's viewport cost: architectural-1e5 (5mbit-100ms 4.87x, 25mbit-50ms 2.90x, 100mbit-20ms 2.16x; shipped 2.56 ranges and 2421696 bytes against the best alternatives' 4.74 and 234020); architectural-1e6 (5mbit-100ms 4.61x, 25mbit-50ms 3.38x, 100mbit-20ms 2.74x; shipped 6.94 ranges and 7804076 bytes against the best alternatives' 8.78 and 1223623); mep-1e5 (5mbit-100ms 4.68x, 25mbit-50ms 3.02x, 100mbit-20ms 2.31x; shipped 3.36 ranges and 3638682 bytes against the best alternatives' 5.64 and 450653); industrial-1e5 (5mbit-100ms 4.30x, 25mbit-50ms 2.81x, 100mbit-20ms 2.18x; shipped 3.38 ranges and 3283938 bytes against the best alternatives' 5.68 and 451958); huge-coordinate-1e5 (5mbit-100ms 5.57x, 25mbit-50ms 3.67x, 100mbit-20ms 2.81x; shipped 3.36 ranges and 4801017 bytes against the best alternatives' 5.46 and 531023); spline-heavy-1e5 (5mbit-100ms 3.43x, 25mbit-50ms 2.82x, 100mbit-20ms 2.49x; shipped 7.14 ranges and 3921415 bytes against the best alternatives' 4.06 and 933592); spline-heavy-1e6 (5mbit-100ms 2.00x, 25mbit-50ms 1.92x, 100mbit-20ms 1.86x; shipped 17.82 ranges and 12219822 bytes against the best alternatives' 8.34 and 5887375))
  Cause: a viewport reads whole leaves of 32,768 entities (about 0.4 MB), and the best alternatives read records of 16 to 512 KiB. The bytes got better on the two spline-heavy entries (38x to 2.1x and 24x to 4.2x the best alternative, by the chunk reads) and worse on the others that read leaves (architectural-1e5 3.1x to 10.3x, mep-1e5 2.8x to 8.1x, industrial-1e5 3.1x to 7.3x, huge-coordinate-1e5 5.9x to 9.0x, architectural-1e6 5.4x to 6.4x), while the ranges fell on four of those five (`architectural-1e6` went from 6.64 to 6.94 ranges). The leaf is what the progressive thresholds need (row 2), so I did not trade it back. Left for the freeze (#66).

- block-size-within-10pct on linux-x86_64: FAIL (2 of 2 scales more than 10% off the best arm: architectural-1e5 (shipped 633335736 bytes against 163488853, 287.4% over); architectural-1e6 (shipped 2609576624 bytes against 1078894209, 141.9% over))
  Accepted for the freeze (#66), not changed: the verdict counts uncompressed bytes and I did not change it to count stored bytes, which would relax a threshold. Cause: the 32,768 entity leaf. The stored bytes of the file the writer makes for the same 200 viewports are 962,507,059 at 10^6, under the best arm's 1,078,894,209 uncompressed. The decision on the metric is for the freeze.

- bspline3-point-at-150ns on linux-aarch64: FAIL (point_at on the reference cubic 26.2 ns (limit 150 ns), P1.3 prototype 24.1 ns)
  Accepted, with the reason under Issue 192: 26.2 ns against the P1.3 prototype's 24.1 ns, 8.7% slower, against a 150 ns limit.


## Not tuned

* `pvec_container::ReaderConfig::gap_threshold` stays at 65536: the sweep above is flat around it, so there is nothing to buy.
* `pvec_container::CodecPolicy::components` stays at none: nothing in the corpus measured the component streams.
* `pvec_stream::FANOUT` stays at 32: the directory of the million-entity files is 2 levels and a few kilobytes at 32,768 entities
  a leaf (`index_bytes` in `layout.csv`), and no benchmark moves with it.
