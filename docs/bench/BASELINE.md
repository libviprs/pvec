# E1.4 baseline rows and A/A runs (pvec#334)

Part of #334. These are the raw rows of the MERCURY runs (linux-aarch64, Apple M1, kernel 6.8.0-117, rustc 1.99.1) at the pinned commit `c7650a9461fdc03692659366e7140449bea94897`, taken from a clean tree through the bench queue (jobs `pvec-e14-aa-*` and `pvec-e14-baseline-*`, 2026-12-12 22:48Z to 2026-12-13 05:36Z). Every row carries the pin columns. The P8 reports that used to sit at the names `layout.csv`, `geometry.csv`, `progressive.csv`, `step_comparison.csv` and `raster.csv` (and the four Markdown reports next to them) are archived byte for byte in `p8/`; the files at those names are now the arm64 baseline of these rows.

## New rows go to the store

New baseline rows are not added to the tables below. They go to the benchmark store in libviprs-bench, and `tools/report/build.sh` there builds the report page (`report/index.html`) from it in one command. The rules are in the rulebook, [docs/BENCHMARKS.md](https://github.com/libviprs/libviprs-bench/blob/main/docs/BENCHMARKS.md), under "After a run". The tables here stay as the dated record. Part of libviprs-bench#174.

## Where the rows are

| Run | Layout | Geometry | Progressive | Step |
|---|---|---|---|---|
| A/A, first | `e14/aa/linux-aarch64/layout.rows.csv` (1324) | `geometry.rows.csv` (921) | `progressive.rows.csv` (6414) | `e14/aa/step/linux-aarch64/rows.csv` (16) |
| A/A, second | `e14/aa/linux-aarch64/run2/` | same names | same names | `e14/aa/step/linux-aarch64/run2/` |
| Baseline | `e14/baseline-rerun/linux-aarch64/layout.rows.csv` (1324, authoritative, quiet rerun of 2026-12-13); `e14/baseline/linux-aarch64/layout.rows.csv` is the disturbed first run, kept as history | `geometry.rows.csv` (921) | `e14/baseline/linux-aarch64/progressive.rows.csv` (6413) | `e14/baseline/step/linux-aarch64/rows.csv` (16) |

`rules.toml` is the hand-written `[adopt]` table of #365 followed by the `[spread]` table that `harness aa-rules` wrote from the two A/A runs (93 metrics). `prototype.kv` and `raw.txt` are the raw driver output next to the rows.

## What is missing or wrong

- **The baseline progressive run was done in a later turn.** The first attempt timed out in prepare (rc=124, `BH_TIMEOUT` 3000); the rerun with `BH_TIMEOUT` 7200 gave 6,413 rows, the same count as its A/A twin. The five reports are regenerated from the committed rows (see the section at the end).
- **The baseline layout rows were disturbed and are replaced.** `e14/baseline-rerun/linux-aarch64/layout.rows.csv` (job `pvec-e14-baseline-layout`, pin `c7650a9`, 09:07Z to 09:15Z 2026-12-13, quiet host) is the authoritative baseline layout for every A/B. The first layout file in `e14/baseline/` stays only as history. The geometry rows below are still the disturbed ones.
- **The baseline layout and geometry rows were disturbed.** Other workers ran one or two CPU-bound containers on MERCURY while they were measured (load up to 8 on 6 CPUs). Counts are exact and unaffected (bytes, ranges, allocations, index bytes: the A/A spread is 0). Times are not clean. Against the first A/A run, the median case of the layout `entities_per_s` differs by 77 percent, and `step` shows the same thing: the first A/A run reads 0.051 ms for the arc-seam viewport p95, the second 0.007 ms, the baseline 0.007 ms. A quiet rerun of the baseline layout (about 25 minutes) is the first thing to do before any before and after on a time.
- **The baseline step window had a 30 second, 2 CPU container at about 05:05Z.** Its rows agree with the second A/A run, so I read them as inside the noise, but I did not prove it.
- **`pvec_wasm_bytes` is empty and `pvec_wasm_gz_bytes` is 0 in the first step rows only** (`e14/baseline/step/` and `e14/aa/step/`). `spikes/pvec-wasm-standin` failed to compile at `c7650a9` (E0063, a missing field). #433 fixed the compile error, and the rerun rows in `e14/baseline-step-fixed/` and `e14/aa-step-fixed/` carry `wasm_gz_bytes`: pvec 92,894 and step-hdf 152,677.
- **Every `[spread]` value is the widest case.** `harness aa-rules` keys a row on the table, entry, platform, curve, transform, budget_px, arm, param and host (the geometry key was missing the curve, transform and budget_px until this PR, and `[spread]` is regenerated from the committed pairs with the fixed key). The value is the widest `|a - b| / mean` over all the cases of a metric, so the time metrics (layout `entities_per_s` and `pass_s_p95`, the progressive and step times) sit between 1.2 and 2.0 and no timing candidate can arm against `resolve = 3.0` until a quiet pair replaces them. The geometry timings are now 0.15 to 0.37 widest (their `_spread` columns stay at 1.6 to 1.9), and the per-case numbers below come straight from the CSVs.

## A/A spread, per case, from the committed rows

The relative difference `|a - b| / mean` of the two A/A runs per case, then the median, 90th percentile and widest over the cases of the metric.

| Metric | Cases | Median | p90 | Widest |
|---|---|---|---|---|
| layout `entities_per_s` (decode) | 45 | 8.7% | 48% | 131% |
| layout `pass_s_p95` | 45 | 15% | 69% | 159% |
| layout `bytes_total`, `ranges_total`, `index_bytes` | 126, 117, 72 | 0% | 0% | 0% |
| geometry `point_at_ns` | 53 | 8.2% | 19% | 34% |
| geometry `derivative_ns` | 50 | 9.8% | 23% | 28% |
| geometry `bounds_ns` | 50 | 7.0% | 14% | 19% |
| geometry `ns_per_tess`, `ns_per_segment` | 40 | 4.7% | 12% | 15% |
| geometry `allocs_per_tess` | 40 | 0% | 0% | 0% |

The baseline against the first A/A run on the same cases: layout `entities_per_s` median 77%, geometry `point_at_ns` median 7.7%, `ns_per_tess` median 5.3% and widest 50%, byte and allocation counts identical.

## What the baseline says, in short

- Decode, baseline medians of one run per entry (million entities per second, layout `soa` / `aos` / `record`): architectural-1e3 449 / 258 / 46, architectural-1e5 223 / 165 / 39, spline-heavy-1e5 131 / 134 / 30, architectural-1e6 64 / 144 / 50, spline-heavy-1e6 52 / 134 / 39. Read these as disturbed, they come from the first layout file; the authoritative rerun is quieter (see `E21-DECODE.md`).
- Counts, exact: the shipped layout moves 962,507,059 bytes in 1238 ranges for the 200 viewports of architectural-1e6 and 3,500,230,923 bytes in 5184 ranges for spline-heavy-1e6. `allocs_per_tess` is 1 for every curve kind and budget, `facade_allocs_per_tess` is 4 for the simple kinds.
- Step, pvec arm, viewport p95: architectural-1e3 0.135 ms, architectural-1e5 13.181 ms (step-hdf 1.733 and 30.330 ms).

## Reruns of 2026-12-13 and 2026-12-14 (issue 334)

Four more MERCURY turns at main e34bc88 (one at c7650a9 for the progressive baseline), raw rows under `docs/bench/e14/`: the baseline progressive run (`baseline/linux-aarch64/progressive.rows.csv`, 6,413 rows, job `pvec-e14-baseline-progressive`, `BH_TIMEOUT` 7200, at the A/A's pinned commit c7650a9), the baseline geometry rerun (`baseline-rerun/linux-aarch64/geometry.rows.csv`, 920 rows), and the step baseline and step A/A with the wasm size fixed (`baseline-step-fixed`, `aa-step-fixed`, 15 rows a run). The step rows now carry `wasm_gz_bytes`: pvec 92,894 and step-hdf 152,677 in both runs, where the first step rows had none because `spikes/pvec-wasm-standin` did not compile (E0063, fixed in #433).

The host was not quiet for these turns: the load on MERCURY was 14 to 17 during the geometry turn, and the step viewport p95 came out well above the first step baseline (architectural-1e3 pvec 0.66 ms against 0.135 ms, architectural-1e5 43.3 ms against 13.2 ms), so read the new step timings as disturbed. The size and count columns do not depend on load. The first step rows and rules.toml stand until a quiet rerun.

## The five reports at their names (issue 334)

This section is history: G3.1 (last section) replaced the five CSV reports and the four Markdown reports with the rows of a quiet pin.

`layout.csv`, `geometry.csv`, `progressive.csv`, `step_comparison.csv` and `raster.csv` are the rows at the pinned commit `c7650a9`, with the pin columns: layout from `e14/baseline-rerun`, geometry, progressive and step from `e14/baseline`, raster as the raster entries of the progressive baseline. A cell that was not taken is a row with no value and a note: the 28 step entries beyond the four of the baseline, `architectural-1e6+r1`, and `wasm_gz_bytes` of the pvec arm (92,894 bytes at e34bc88 is in `e14/baseline-step-fixed`, #433). The four reports (`LAYOUT.md`, `GEOMETRY.md`, `PROGRESSIVE.md`, `STEP_COMPARISON.md`) are written from those rows; each has a "Moved since P8" list. The quiet geometry and step rows and the A/A pair are #492; the two numbers that read about five times worse than in P8 (SoA decode, bezier point_at) are #493.

## x86_64 rows: not taken

E1.4 takes arm64 only (the issue says the x64 columns stay as history and a verdict is judged on arm64), and benchmarks run on MERCURY only. The x86_64 rows are in `p8/` as history. Trigger to take them: the owner names an amd64 benchmark host. Until then there is no x86_64 baseline and no issue for it.


## Quiet turn of 2026-12-14 (issue 492, 493 and 398)

Part of #492, #493 and #398. Four MERCURY turns at main 8a4afbf91cf631663d24d9f56734ee093314f0d9, clean tree, through the bench queue, with the in-container load read at the end of each turn: `pvec-e398-geometry` 1.01, `pvec-e14b-aa-geometry` (two runs) 1.02 and 1.00, `pvec-e14b-baseline-geometry` 1.09, `pvec-e14b-baseline-layout` (architectural-1e5 and architectural-1e6) 1.04. Nothing else was on the host, so none of them is thrown away under the load 2 rule. Rows are in `docs/bench/e398/` (the geometry turn that reads the walk gate) and `docs/bench/e14b/{aa,baseline}/linux-aarch64/`.

### Geometry A/A, quiet

The relative difference |a - b| / mean of the two runs per case: `point_at_ns` median 0.2 percent and widest 1.9 percent over 53 cases, `derivative_ns` median 0.4 and widest 2.6 over 50, `ns_per_tess` median 0.5 and widest 9.6 over 40, `curve_build_ns` widest 0.7 over 7. `bounds_ns` is the exception: median 14 and widest 61 percent over 50 cases. That is not noise on tiny numbers. It is a shift across the whole run: the line case reads about 38.9 ns in the first A/A run and 20.7 ns in the second (22.6 ns in the baseline), and every case in run 1 sits above its run 2 twin. So `bounds_ns` cannot arm a timing line from this pair. The older pair had `point_at_ns` at 0.15 to 0.37 widest, so the quiet pair is about ten times tighter on the metrics a 5 percent line would use. `rules.toml` is not rewritten here: `tools/aa-rules.sh` needs the layout, progressive and step pairs too.

### #493, decided by the quiet rows

- bezier `point_at_ns`, identity: 132.2 and 132.4 ns in the two A/A runs, 134.9 in the baseline run only, against 22.96 ns in P8. Quiet, and the same as the three runs at c7650a9, so the five-times move is the code or the fixture, not load. The bisect between 2439e1c and c7650a9 is still to do.
- bspline3 `point_at_ns`: 25.7 ns (A/A) and 25.8 ns (baseline), within 10 percent of the prototype (24.2 ns), so the cubic reading is unchanged and well inside the 150 ns line.
- `offset-1.2x-and-accuracy`: the dearest offset over identity on `point_at_ns` is 1.025x (synthetic nurbs, chain-offset), where the disturbed run read 1.24x. The FAIL of 2026-12-13 was load, this reads PASS.
- SoA decode, layout baseline, quiet: architectural-1e6 soa 149.4M entities per second against record 125.5M, so soa over record is 1.19x, and 1.18x on architectural-1e5 (150.1M against 126.7M). The line is 3x, so `soa-3x-record` on arm64 is FAIL, as the 2026-12-13 quiet rerun (152.2M) already said. The aos arm reads 354.6M on architectural-1e6, 2.4x the soa arm and 2.8x the record arm.

### #398, the walk gate

`curve_build_ns` on the owned curve: circle 54.0, ellipse 54.5, trimmed 97.4, bezier 124.8, bspline3 396.1, bspline7 542.7, nurbs 362.9 ns, with 0, 0, 1, 3, 7, 7 and 8 allocations. Against the tessellation of the same curve at 0.1, 0.25, 0.5 and 1 px, the share of build over build plus tessellation has a conic median of 0.2 percent (range 0.07 to 1.0) and a spline median of 0.4 percent (range 0.09 to 1.3). The walk needs 15 percent on both, so `walk-build-share-15pct` is FAIL by a factor of 75 on conics and 36 on splines, and no A/A margin changes that. The walk is not built.

## Step turns of 2026-12-14 (issue 492)

Part of #492. Two MERCURY jobs at main 8a4afbf91cf631663d24d9f56734ee093314f0d9, clean tree, through the bench queue: `pvec-e14b-aa-step` (two runs) and `pvec-e14b-baseline-step`, with an in-container load of 1.00 read once after each pass. That one reading cannot rule out a disturbance in the middle of a pass, and the rows show one (see the A/A spread below), so I do not call the pair quiet. Rows: `docs/bench/e14b/aa/step/linux-aarch64/` (`run2/` is the second run) and `docs/bench/e14b/baseline/step/linux-aarch64/`. Each run has 90 rows: 29 entries with at most 1e5 entities, three arms each, plus the three artefact rows. architectural-1e6, architectural-1e7 and spline-heavy-1e6 were not taken.

### A/A spread, step arms

Relative difference |a - b| / mean of the two runs over the 29 entries, viewport p95: pvec median 2.2 percent, p90 41 and widest 87; step-hdf median 1.6, p90 41 and widest 64. Cold open: pvec median 3.0, p90 47, widest 86. The spread follows run order, not entry size. The CSV order is the run order (tools/step-compare.sh runs the entries in that order). In it, entries 0 to 19 (arc-seam-001 to mep-1e5) agree within 4.5 percent between the two runs, sub-millisecond ones included, with two exceptions: huge-coordinate-1e5 pvec, where run 1 is the slow one at 31.80 ms against 22.07, and bezier-d3-001 on step-hdf (0.3226, 0.2929 and 0.3041 ms in run 1, run 2 and the baseline), which differs 9.7 percent between the two runs and 5.9 against the baseline. On step-hdf, entries 0 to 19 agree within 3.80 percent (bspline-d3-001) apart from bezier-d3-001. Entries 20 to 28 (nonunit-weight-001 to tiny-radius-001) are all 1.18 to 2.55 times slower in run 2 on pvec, step-hdf included (1.21 to 1.94). That tail holds spline-heavy-1e5 at 16.31 against 22.37 ms and pathological-1e3 at 1.19 against 3.02 ms (87 percent, the widest), and on step-hdf spline-heavy-1e5 at 95.6 against 138.4 ms. Two of the five 1e5 entries are wide and the widest entry is not sub-millisecond, so this reads as a disturbance late in run 2 (and one in run 1), not as noise in small entries. Entries 0 to 19 are not usable alone on either arm (huge-coordinate-1e5 on pvec, 36.1 percent, 31.80 against 22.07 ms; bezier-d3-001 on step-hdf, 9.7 percent); the tail is not usable on either arm.

The baseline run against A/A run 1 on pvec viewport p95: median 3.7 percent, widest 37 over the same 29 entries. That median hides a drift: from entry 16 (layer-state-001) on the baseline sits 8 to 34 percent above run 1 on pvec, for example mep-1e5 at 16.04 against 19.20 ms, and on step-hdf (where the drift starts at entry 15, 12 to 41 percent) mep-1e5 reads 42.7 against 51.0 ms. The baseline is therefore not clean from entry 16 on either.

| Entry, arm | viewport p95, A/A run 1 | run 2 | baseline (ms) |
|---|---|---|---|
| arc-seam-001 pvec | 0.007 | 0.007 | 0.007 |
| arc-seam-001 step-hdf | 0.210 | 0.209 | 0.214 |
| bezier-d3-001 pvec | 0.008 | 0.008 | 0.008 |
| bezier-d3-001 step-hdf | 0.323 | 0.293 | 0.304 |
| architectural-1e3 pvec | 0.137 | 0.134 | 0.132 |
| architectural-1e3 step-hdf | 1.767 | 1.739 | 1.736 |
| architectural-1e5 pvec | 13.208 | 13.243 | 13.172 |
| architectural-1e5 step-hdf | 28.985 | 28.756 | 28.537 |

The disturbed step baseline of 2026-12-13 (architectural-1e3 pvec 0.66 ms, architectural-1e5 43.3 ms) was load, as that note said: at load 1.0 they read 0.132 and 13.17 ms.

### Wasm size, same pin

`wasm_gz_bytes`: pvec stand-in 92,894 bytes, step-hdf 152,677 bytes, from the same commit as the timings (the stand-in compiles since #433).

### Tail retake of 2026-12-14 (entries 16 to 28)

Four more MERCURY passes, a clean tree at 6b9dbc9, entries 16 to 28 only (layer-state-001 to tiny-radius-001, 13 entries): `pvec-e14b-aa-step-tail` (two runs, rows in `docs/bench/e14b/aa-tail/linux-aarch64/` and `run2/`), `pvec-e14b-baseline-step-tail` (`baseline-tail/`) and `pvec-e14b-rev-step-tail` (`rev-tail/`, one run with the 13 entries in reverse order). The host load read 1.51, 1.95 and 1.37 before the three jobs (the gate was under 2.0), and 1.00, 0.97 and 0.99 inside the container at the end of each pass.

The tail rows (aa-tail, aa-tail/run2, baseline-tail and rev-tail) record commit 6b9dbc9, not 8a4afbf, so they are not at the same pin as the first pair. Between 8a4afbf and 6b9dbc9 the code changes are crates/pvec-bench/benches/geometry.rs and three test files (issue_336_tuning_rows.rs, issue_398_walk_gate.rs, issue_e14_baseline_rows.rs). Nothing that tools/step-compare.sh times changes, and the lock hash is the same (03ab2464c605959b) in every row.

- Baseline against A/A run 1: tight. pvec viewport p95 median 1.1 percent and widest 4.7, step-hdf median 0.7 and widest 2.8. mep-1e5 reads 15.97 ms in both, where the first baseline read 19.20. So the drift of the first baseline was a disturbance, and a quiet baseline sits within 5 percent of run 1 on the tail.
- A/A run 2 is slower again on a quiet host. pvec viewport p95 run 1 against run 2: median 7.0 percent, p90 11.8, widest 15.7; step-hdf median 10.9, p90 12.7, widest 19.5. spline-heavy-1e5 reads 16.75 against 19.61 ms (step-hdf 95.2 against 115.8), pathological-1e3 1.220 against 1.374 (step-hdf 3.38 against 3.84), mep-1e5 15.97 against 16.18. It is smaller than the first pair showed (22.37 and 3.02 ms), but it did not go away.
- The reversed run reads like run 1, not like run 2. pvec viewport p95: median 1.10 percent and widest 3.82 against run 1, median 7.46 and widest 16.64 against run 2. step-hdf: 1.16 and 3.08 against run 1, 9.61 and 19.74 against run 2 (spline-heavy-1e5 16.60 ms, pathological-1e3 1.208, mep-1e5 15.92 on pvec). So the slow reading does not seem to belong to particular entries or to their position in the list.

What that says about run order: in both two-run jobs run 2 was the slow one on the tail, and no first run in the retake was (the baseline and the reversed job were first runs and read like run 1). That points at being the second run of a job, but it rests on two two-run jobs, the first baseline was a single run that drifted on the same tail too, and the reversed job was a first run. I also did not keep the job start times in the repo, so I make no claim about time of day. It could fit a state left by run 1 (page cache or volume, thermal) and I did not test it. My reversed job is a first run, so it cannot show that a reversed pair would be clean. Only a reversed two-run job would, and I did not take one.

So I do not call the A/A pair clean. The pair must not feed `tools/aa-rules.sh` margins: the run 2 shift is systematic and would set the margins from the second-run effect, not from run-to-run noise. The baseline and the reversed run are each within 5 percent of run 1 on both arms (baseline against run 1: pvec widest 4.72, step-hdf 2.81; reversed against run 1: 3.82 and 3.08). They do not all agree within 5 percent with each other: baseline against reversed on pvec has a widest of 7.46 percent (polyline2d-001, 0.0081 against 0.0075 ms), and on step-hdf 3.79. A 5 percent floor against run 1 is what I would trust on entries 16 to 28. Entries 0 to 15 were not retaken.

### What is not done

`rules.toml` is not rewritten and STEP_COMPARISON.md is not regenerated: `tools/aa-rules.sh` wants a quiet A/A pair for layout and progressive as well, and I took a layout baseline (one run) and no progressive turn. Those turns, and the report regeneration, stay open in #492.

The tail retake is done: the drifting baseline was a disturbance and went away, but run 2 is still shifted. No part of this step pair feeds `tools/aa-rules.sh` margins until a pair, or a reversed two-run job, shows the second-run shift gone. Entries 0 to 19 cannot be used on their own on either arm: huge-coordinate-1e5 differs 36.1 percent on pvec (31.80 against 22.07 ms) and bezier-d3-001 differs 9.7 percent between the two runs on step-hdf. Whether and when to take another pair is decided in #492.

### E1.4c and E1.4b: what is read and what waits for the timed turns (pvec#493, pvec#492)

No timing here. For #493, the source and the generated code say it is not the bezier code: `pvec-geometry` differs between 2439e1c (P8) and main only in `detmath::hypot` inside `Point2::distance`, `Vector2::length` and `Bounds::diagonal`, none on the bezier path. `Bezier::eval` is 155 instructions and `casteljau` 149 at both commits (release asm, arm64, rustc 1.99.1), the synthetic control points, `variants()` and `params()` in `benches/geometry.rs` are identical, and no profile, feature or target-cpu changed. The only harness change is the statistic (median of 7 to median of 30 after 5 warm-ups). The quiet turns of #502 read bezier `point_at` identity at 132.2 and 132.4 ns, so load is excluded too. For soa decode, the P8 arm read 73,788 MiB/s on architectural-1e5, above copy bandwidth, so I read it as a block that was borrowed and not decoded; the E1.4 arm decodes every block (5 warm-ups, 30 runs). That reading is from source and has no timing behind it.

Still to do, all timed, so held until the benchmark turns at the end: the three same-host arms on one queue turn (2439e1c, c7650a9, main with the 2439e1c `benches/geometry.rs`) reading bezier `point_at_ns` identity, then a bisect if arm 1 reads about 23 ns; the P8 bezier and soa notes in `docs/bench/p8/`; the one-line moves in LAYOUT.md and GEOMETRY.md; the FREEZE-v1.md statement of which soa reading the layout row is judged on. For #492: the step tail retake is in, and a reversed two-run step job, the progressive pair and baseline, a quiet layout pair, the `tools/aa-rules.sh` rewrite of `rules.toml` and the regenerated reports all need quiet turns.


## G3.1 quiet turn of 2026-12-16 and 2026-12-17 (issue 512)

One pin for every job: `b3f8a970d5d6e9d30707c99df0dbdaea27a6c705`, which is pvec main e7c90d61 plus two commits that only touch `crates/pvec-bench/tests` and `tools` (`git diff e7c90d61 b3f8a970d5d6e9d30707c99df0dbdaea27a6c705 -- 'crates/*/src' 'crates/*/benches' spikes Cargo.lock` is empty). Every job ran from a clean checkout of that commit through the bench queue on MERCURY (linux-aarch64, Apple M1, kernel 6.8.0-117, rustc 1.99.1, lock hash `03ab2464c605959b`, corpus digest `9df09435a433a1d2`), one job at a time, and the load was sampled every 10 seconds inside the container through the whole pass of the pvec jobs. The settle loop before a pass waits for the host to read under 2 but gives up after 15 minutes and starts anyway, so what keeps the committed data quiet is the throw-away rule: a pass with any sample above 2 is thrown away and taken again. For the step jobs the OCCT evaluator runs go through `bench_raw`, outside the sampled window, so the Part 21 cold open and viewport times have no load samples (they are unarmed, so no margin rests on them). Rows: `docs/bench/g31/{aa,baseline}/linux-aarch64/` (`run2/` is the second run of an A/A, and every report has its `*.load.samples` next to it; both runs of a two-run job share the load file of the job).

| Job | Start (Z) | Samples | Minutes | Mean load | Max load | Notes |
|---|---|---|---|---|---|---|
| `pvec-g31-aa-geometry` | 2026-12-16T16:04Z | 36 | 6 | 1.05 | 1.30 | forward then forward, two runs |
| `pvec-g31-baseline-geometry` | 2026-12-16T16:10Z | 18 | 3 | 1.34 | 1.99 | one run |
| `pvec-g31-aa-step (run 1)` | 2026-12-16T21:40Z | 312 | 52 | 1.02 | 1.89 | 29 entries forward |
| `pvec-g31-aa-step (run 2)` | 2026-12-16T22:40Z | 312 | 52 | 1.00 | 1.19 | the same 29 entries in reverse order |
| `pvec-g31-baseline-step` | 2026-12-17T00:47Z | 312 | 52 | 1.02 | 1.76 | 29 entries, one run |
| `pvec-g31-aa-layout` | 2026-12-17T01:48Z | 123 | 20 | 1.05 | 1.90 | two runs |
| `pvec-g31-baseline-layout` | 2026-12-17T02:09Z | 62 | 10 | 1.10 | 1.94 | one run |
| `pvec-g31-aa-progressive` | 2026-12-17T02:52Z | 65 | 11 | 0.99 | 1.00 | two runs |
| `pvec-g31-baseline-progressive` | 2026-12-17T03:35Z | 33 | 5 | 1.03 | 1.16 | one run |

Thrown away, not committed: `pvec-g31-aa-step` ran three times before it came out quiet. The first pass (started 2026-12-16 16:13Z) was stopped by hand at 18:33Z because another team's non-bench container (a gate at about 200 percent CPU) took the host to an in-container load of 4.0 during run 2. The second pass (19:13Z) was stopped at 21:32Z when a second foreign gate container appeared during run 2. The third pass is the one committed. `pvec-g31-baseline-step` was stopped once at 00:38Z by my own watcher, which took the OCCT evaluator container of the job for a foreign one, so nothing about it was disturbed, and it was taken again. The other seven jobs were taken once.

### The step pair is clean in the reversed order

The step A/A is one job of two runs, the second in reverse entry order (`BH_ORDER=forward-reverse`). The shift of the tail that the pair of 2026-12-14 showed (run 2 slow on the last entries) is gone: viewport p95 of run 1 against run 2 over the 29 entries has a widest difference of 5.5 percent on pvec (median 0.5 to 1.2) and 8.5 percent on step-hdf, and the tail entries (20 to 28) are inside that. The Part 21 arm is the exception: it is the first read of a cold OCCT process per entry, and its widest cases (arc-seam-001 at 30.5 against 2.9 ms, bezier-d3-001) differ by 100 to 166 percent, so the Part 21 cold open and viewport times are not usable as margins and stay unarmed. Peak RSS differs 3.3 percent at most, and `encoded_bytes` and `compressed_bytes` are identical. `viewport_bytes_max` on step-hdf is not: it differs by up to 41 percent (bspline-d3-001 10058 against 8075, bulge-arc-001 5326 against 8088, nurbs-d2-offconic-001 10554 against 8601) because the best-p95 configuration flips between the runs. Its spread of 0.4118 is in `rules.toml`.

### bounds_ns

`bounds_ns` is still the widest of the geometry timings: the median difference is 1.8 percent but the widest case is 28.5 percent over 50 cases, so its spread is 0.2849 and neither line arms. It is no longer a shift of the whole run (the median signed difference is -0.5 percent, where the pair of 2026-12-14 had every case of run 1 above run 2), so the pair is not discarded: the metric stays unarmed because its widest case is wide, and it is said here in so many words. `point_at_ns` and `derivative_ns` are inside 2.1 percent widest, and `ns_per_tess` is 50.9 percent widest over 40 cases (a few small tessellations). The arming of `weighted_point_at_ns` (both lines) and of `weighted_ns_per_tess` rests on a single summary case each, and `curve_build_ns` on 7; the rule allows it, but whoever reads the armed list should know.

### Which timing lines are armed

A line is armed when it is at least `resolve` (3.0) times the spread of its metric, so the 15 percent line needs a spread of 0.0500 or less and the 5 percent line 0.0167 or less. Unarmed is an answer: the delta is shown and nothing is flagged. Counts, bytes and peaks with a spread of 0.0000 (49 metrics) are compared exactly. `rules.toml` is written by `tools/aa-rules.sh` from the four quiet pairs above (98 metrics), and `tools/rules-keep.sh` kept the `[adopt]` table. 12 of 47 time metrics arm the 15 percent line and 1 arm the 5 percent line.

| Time metric | Spread | 15 percent line | 5 percent line |
|---|---|---|---|
| `bounds_ns` | 0.2849 | not armed | not armed |
| `bounds_ns_p95` | 0.0402 | armed | not armed |
| `bounds_ns_p99` | 0.0382 | armed | not armed |
| `bounds_ns_spread` | 1.2407 | not armed | not armed |
| `cold_open_ms` | 1.6579 | not armed | not armed |
| `compress_mib_s` | 0.2447 | not armed | not armed |
| `curve_build_ns` | 0.0196 | armed | not armed |
| `curve_build_ns_p95` | 0.0217 | armed | not armed |
| `curve_build_ns_p99` | 0.0169 | armed | not armed |
| `curve_build_ns_spread` | 0.8060 | not armed | not armed |
| `decompress_mib_s` | 0.1262 | not armed | not armed |
| `derivative_ns` | 0.0209 | armed | not armed |
| `derivative_ns_p95` | 0.1048 | not armed | not armed |
| `derivative_ns_p99` | 0.1121 | not armed | not armed |
| `derivative_ns_spread` | 1.6394 | not armed | not armed |
| `directory_s` | 0.4270 | not armed | not armed |
| `directory_s_p95` | 0.2296 | not armed | not armed |
| `directory_s_p99` | 0.7113 | not armed | not armed |
| `directory_s_spread` | 1.1598 | not armed | not armed |
| `entities_per_s` | 0.0406 | armed | not armed |
| `mib_per_s` | 0.0406 | armed | not armed |
| `ns_per_segment` | 0.5095 | not armed | not armed |
| `ns_per_tess` | 0.5095 | not armed | not armed |
| `pass_s_p95` | 0.0762 | not armed | not armed |
| `pass_s_p99` | 0.0968 | not armed | not armed |
| `pass_s_spread` | 1.7757 | not armed | not armed |
| `point_at_ns` | 0.0179 | armed | not armed |
| `point_at_ns_p95` | 0.0692 | not armed | not armed |
| `point_at_ns_p99` | 0.0953 | not armed | not armed |
| `point_at_ns_spread` | 1.7279 | not armed | not armed |
| `prototype_point_at_ns` | 0.0320 | armed | not armed |
| `refine_first_s` | 0.1261 | not armed | not armed |
| `refine_first_s_p95` | 0.1097 | not armed | not armed |
| `refine_first_s_p99` | 0.0722 | not armed | not armed |
| `refine_first_s_spread` | 1.4381 | not armed | not armed |
| `refine_full_s` | 0.1261 | not armed | not armed |
| `refine_full_s_p95` | 0.1097 | not armed | not armed |
| `refine_full_s_p99` | 0.0722 | not armed | not armed |
| `refine_full_s_spread` | 1.4387 | not armed | not armed |
| `tier0_s` | 0.1261 | not armed | not armed |
| `tier0_s_p95` | 0.1097 | not armed | not armed |
| `tier0_s_p99` | 0.1071 | not armed | not armed |
| `tier0_s_spread` | 1.0074 | not armed | not armed |
| `viewport_p50_ms` | 1.6579 | not armed | not armed |
| `viewport_p95_ms` | 1.6579 | not armed | not armed |
| `weighted_ns_per_tess` | 0.0228 | armed | not armed |
| `weighted_point_at_ns` | 0.0013 | armed | armed |

### What is not here

No x86_64 row was taken (the owner has not named an amd64 benchmark host), the P8 rows stay in `docs/bench/p8/`, and nothing in `tools/gate.sh`, a hook or a workflow calls any of these jobs. The five reports (`layout.csv`, `geometry.csv`, `progressive.csv`, `step_comparison.csv`, `raster.csv`) and the four Markdown reports now hold the rows of the baseline jobs; the raster row of `architectural-1e6+r1` and the step rows of the three entries over the evaluator limit are rows with no value and a note. The step report has a value or a note for every eligible entry, and its wasm size (pvec 92,868 bytes gzipped, step-hdf 152,677) comes from the same pin as its timings.

### Archived and reported

All twelve runs went through `storage-aggregate --check`, `--archive` and `--verify` of libviprs-bench main (43b0253, #165) in a scratch checkout, and every document verifies on all four digests. The sealed documents are in `docs/bench/g31/archive/<suite>/` (the same file names as in libviprs-bench `archive/<suite>/`), and `tools/report/build.sh` over that store printed `store sha256:209893b5cc202b38366bb7437e8e527cb516616cf9b653a18f73a606a1fe1627`, `data sha256:d10c8c6879f86800a34215ba980e7a75024fa14b79c23591630f563af7ae2bec` and `page sha256:6fc8ae0c4c753dfba8d69ea7f109788cfa45e3af6b1162727ed50b258c629575` (the page is 400 MB with the progressive rows, so it is not committed).

| Suite | Role | Run id | Document digest |
|---|---|---|---|
| pvec-geometry | aa-1 | `20261216T160408Z-b3f8a970d5d6e9d30707c99df0dbdaea27a6c705-db959c6e` | `sha256:6341f39330d62242` |
| pvec-geometry | aa-2 | `20261216T160708Z-b3f8a970d5d6e9d30707c99df0dbdaea27a6c705-db959c6e` | `sha256:f65b2e105ad09caa` |
| pvec-geometry | baseline | `20261216T161042Z-b3f8a970d5d6e9d30707c99df0dbdaea27a6c705-db959c6e` | `sha256:7a96266dbe6f752e` |
| pvec-layout | aa-1 | `20261217T014821Z-b3f8a970d5d6e9d30707c99df0dbdaea27a6c705-db959c6e` | `sha256:b758793d7d4aabfe` |
| pvec-layout | aa-2 | `20261217T015842Z-b3f8a970d5d6e9d30707c99df0dbdaea27a6c705-db959c6e` | `sha256:a6ef2c319550087d` |
| pvec-layout | baseline | `20261217T020957Z-b3f8a970d5d6e9d30707c99df0dbdaea27a6c705-db959c6e` | `sha256:0783f59e5d31165d` |
| pvec-progressive | aa-1 | `20261217T025216Z-b3f8a970d5d6e9d30707c99df0dbdaea27a6c705-db959c6e` | `sha256:560f05726a80d69c` |
| pvec-progressive | aa-2 | `20261217T025746Z-b3f8a970d5d6e9d30707c99df0dbdaea27a6c705-db959c6e` | `sha256:cf499352d7ddcb9a` |
| pvec-progressive | baseline | `20261217T033502Z-b3f8a970d5d6e9d30707c99df0dbdaea27a6c705-db959c6e` | `sha256:d36a4abfd451b1da` |
| pvec-step | aa-1 | `20261216T214007Z-b3f8a970d5d6e9d30707c99df0dbdaea27a6c705-db959c6e` | `sha256:b16a6360cec830a4` |
| pvec-step | aa-2 | `20261216T224009Z-b3f8a970d5d6e9d30707c99df0dbdaea27a6c705-db959c6e` | `sha256:4a16a70fda985bcd` |
| pvec-step | baseline | `20261217T004720Z-b3f8a970d5d6e9d30707c99df0dbdaea27a6c705-db959c6e` | `sha256:469d3f1ba000a329` |

Three things I had to do to make the documents admissible, none of them hide a number. The exporter lists `pvec/synthetic` (geometry), `pvec/(artefact)` (step) and the derived raster entries as fixtures with no digest: I replaced the geometry id by the seven curves of `bench/suites.json` with the blob sha of `geometry_bench.rs` at the pin, dropped the artefact pseudo-fixture, and gave `architectural-1e6+r10` the corpus digest of architectural-1e6 joined to the blob sha of `raster_bench.rs` and `a0-300dpi` that blob sha, as the digest rules there say. Rows whose value JavaScript prints in exponent form (28 in geometry, 2 in layout, 27 to 36 in progressive) are in `outOfPlainRange` with the plain decimal, as the legacy import does. The geometry, layout and progressive A/A jobs take both runs in one pass with one load file, so each of those two documents has half of the samples (split at the middle sample) and its own start time, which is what keeps the two run ids apart. The exporter fix for the first point is a follow-up for the exporter, not part of this turn.

### G3.2: the three arms of the bezier point_at move (pvec#513)

One MERCURY turn, job `pvec-g32-arms` through the bench queue (the issue names `pvec-g32-bezier-arms`, I used the shorter name for the single job that ran the three arms back to back, so the queue entry and the volume are `pvec-g32-arms`), in-container load 0.98 at most (0.39, 0.97 and 0.98 per arm, every sample under 2), image `rust:1.99.1-bookworm` with rustc 1.99.1, aarch64, Apple M1, the queue empty before and after and no other container on the host in the checks between. The bench binaries were built off MERCURY by `tools/g32-arms.sh` and the arms ran back to back: 2439e1c, c7650a9 (E1.4) and main fc956d7 with the 2439e1c `benches/geometry.rs`. The P8 geometry rows were written at e7b777f, whose geometry source differs from 2439e1c by one test literal, so 2439e1c is a fair first arm. Bezier `point_at_ns` identity: 132.51, 132.44 and 132.47 ns, so the arms agree to 0.1 percent and the 5.8x against P8 (22.96 ns) is not the code, the statistic, the harness or the fixture, and arm 1 does not read about 23 ns, so there is nothing to bisect. Composite moved as well: about 55.9 ns in all three arms against 28.95 ns in P8 (1.93x), and 56.85 in the G3.1 baseline.

This is the same host, image, compiler and generic aarch64 target as P8, and 10 of 12 identity rows reproduce P8 within about 4 percent (line 5.38 against 5.56 ns, circle 20.5 against 20.9, bspline3 25.3 against 26.2, bspline7 118.8 against 122.6, nurbs 46.0 against 46.9, huge-coordinate 11.7 against 12.2); only bezier and composite moved. The same binaries read about 20 ns on the MacBook (an M5, so a different CPU; a dry run, not archived, context only), so the slowdown looks specific to the M1 and its cause is not found. What I can say about the P8 row is a provenance statement: the P8 driver uploaded `git ls-files -co` (untracked and modified files included), built without `--locked` and recorded no commit, so the source of its 22.96 ns row cannot be proven, and the row is not comparable. The rows are in `docs/bench/g32/arms/`.

What the arm documents record: commit, dirty false (a `git archive` of the commit), the overlay for main-old-geometry (the 2439e1c `benches/geometry.rs` swapped into the fc956d7 tree), image, rustc, release profile, the load samples. They are not G3.1 store documents: the run kept the queue log and raw output but not arch, CPU model, kernel or emulation, so those fields read `not_recorded` in `run.kv` and I did not backfill them from the G3.1 documents of the same host. The aarch64 and not-emulated reading rests on the build (`linux/arm64` image, aarch64 binaries) and was not captured by the run. The P8 rows' era is the e7b777f commit above.

SoA decode has no timed arm: the P8 arm read 73,788 MiB/s, implausible for a decode of 4.74 MB of encoded blocks and not reproduced by the E1.4 harness, which read 153.0M entities per second at c7650a9 (the E1.4 report, `e14/baseline-rerun`) and 152.8M at the G3.1 baseline b3f8a970 (see LAYOUT.md); the layout row is judged on the b3f8a970 reading. No threshold moves.


## G3.7 release-commit turn of 2026-12-18 (issue 515)

Part of #515. One pin for every timed job: the release commit `545cb7b406c7c8920dd5058c08e0d5e5a75493e3` (the head of the 0.2.0 bump PR, pvec#540, branch `e45-bump-0.2.0`, clean tree; `git diff ff289d7 545cb7b -- crates/*/src Cargo.toml Cargo.lock` is empty). Every job ran from a clean checkout of that commit (`git status` empty, and `tools/g37-extra.sh` and `tools/rss-peak.py`, which the PR adds, copied in untracked) through the bench queue on MERCURY (linux-aarch64, Apple M1, kernel 6.8.0-117, rustc 1.99.1, lock hash `d1ebf6dc5a71359b`, corpus digest `9df09435a433a1d2`, the same lock as the G3.1 turn), one job at a time, and the load was sampled every 10 seconds inside the container through every pass. The settle loop of the chain waited for an in-container load under 1.5, an empty queue and no foreign container before each job, and a watcher looked at `docker ps` on MERCURY every 15 seconds and stopped the job if a foreign container stayed for three looks. Nothing was stopped and no committed pass was above load 2: every pass ran once, except the migrate job (see below). The host was free of other work at every check (queue empty, no foreign container, in-container load 0.06 to 1.65 before each job). One thing of mine touched MERCURY during a turn: at about 00:31Z, in the layout turn, I started one container for under a second (`docker run --rm pvec-rust:1.99.1 which python3`) to see whether the image has python, and the layout samples read 1.79 at most, so no sample of that pass is above 2 either way. Rows: `docs/bench/g37/baseline/linux-aarch64/` (the step rows are in `g37/baseline/step/linux-aarch64/`), the sealed documents in `g37/archive/`. The G3.1 rows of `b3f8a97` stay in `g31/` as history, and so does the A/A pair of G3.1: `rules.toml` is not rewritten, because a baseline at one commit says nothing about the spread of two.

| Job | Start (Z) | Samples | Minutes | Mean load | Max load | Notes |
|---|---|---|---|---|---|---|
| `pvec-g37-release-geometry` | 2026-12-18T00:24Z | 18 | 3 | 1.01 | 1.03 | one run |
| `pvec-g37-release-layout` | 2026-12-18T00:29Z | 62 | 10 | 1.10 | 1.79 | one run |
| `pvec-g37-release-progressive` | 2026-12-18T01:11Z | 32 | 5 | 1.08 | 1.32 | one run, raster rows included |
| `pvec-g37-release-tier0-cost` | 2026-12-18T01:17Z | 9 | 1 | 1.44 | 1.78 | `spline-heavy-1e5`, sample of 50 curves per kind |
| `pvec-g37-release-identity` | 2026-12-18T01:19Z | 8 | 1 | 1.48 | 1.79 | writer at 1e6 and 4e6 entities with identity off, first and second, and `identity_read` |
| `pvec-g37-release-step` | 2026-12-18T01:21Z | 313 | 52 | 1.02 | 1.94 | 29 entries forward, three arms; the OCCT evaluator runs of the Part 21 arm are outside the sampled window |
| `pvec-g37-release-migrate` | 2026-12-18T02:26Z | 1 | 0 | 1.09 | 1.09 | `pvec migrate --layout old` on `architectural-1e7`, peak resident set of the child (the one pass has one load sample) |

`pvec-g37-release-migrate` (the last row of the table) is the conversion peak: `pvec migrate --layout old` on `architectural-1e7` (178,890,912 bytes) finished with `rc=0 maxrss_kib=702220` (686 MiB), the output is valid (1615 blocks, 10,000,000 entities, 0 skipped), against 702,372 KiB in `docs/MIGRATION.md` (a MacBook container, 6 GiB), so it moved by -0.02 percent. The first pass of this job (the job started at 02:22:04Z and got its turn at 02:24:01Z, six seconds) did not capture the peak line because the wrapper prints it on stdout, which the script sent to the JSON file; its load samples are in `515-logs` only and nothing of it is committed. The second pass is the committed one. The artefact is built before the queue turn by `harness memory`, which is a build step and not a timing.

Noise in the spread rows. These passes are noisier than the G3.1 ones, in their spread rows, which the load samples (all clean) do not show: layout decode `pass_s_spread` has a median of 7.9 percent against 2.3 in the G3.1 baseline, with 18 of 45 rows above 10 percent against 1; geometry has 39 of 157 spread rows above 10 percent against 6, the widest at 637 percent (`line/chain-offset` `derivative_ns_spread`); the progressive spread rows match G3.1 (median 1.89 against 1.88). The in-container sampler cannot see what competes with the VM on the macOS side of the host. The medians, the verdicts and the moved table do not depend on it: the table uses only progressive, step and count rows, and the cubic moved 1.35 percent against a rules spread of 1.79. The bspline3 flip is told in GEOMETRY.md: the G3.1 prototype reading of 29.1 ns was the odd one against its own A/A pair (24.20 and 23.44 ns).

### What the pin is

`git diff ff289d7 545cb7b -- 'crates/*/src' Cargo.toml Cargo.lock` is empty (ff289d7 is the commit that bumped the nine manifests; the commits after it touch only tests and documents), so the code under test is the code of the bump. The lock hash differs from the G3.1 one (`03ab2464c605959b`) because the bump rewrote the nine versions in `Cargo.lock`. `git diff 545cb7b <this PR> -- 'crates/*/src' Cargo.toml Cargo.lock` is empty too: the only change to a bench source is `crates/pvec-bench/benches/harness.rs`, which gained the six `ReadStats` counters in its `memory` rows for the counter table below.

### Moved since the E1.4 baseline

The baseline is the E1.4 run at `c7650a9` (`e14/baseline-rerun` for layout and geometry, `e14/baseline` for progressive, `e14c` for the counters, and the quiet step rows of the E1.4 reruns in `e14b/baseline/step`, because the first E1.4 step baseline was disturbed and is not a baseline). Every row says whether it moved, and nothing here is a verdict: the timing margins are the ones of the G3.1 A/A pair, and the times of the progressive rows are a model of the network plus measured CPU, so a move of a few percent in them is inside the spread that `rules.toml` records and is not a claim. Counts, bytes and allocations are exact. I computed the table from the committed rows of both runs (the same rows the sealed documents carry), not from the report data of libviprs-bench, because that data has no row for the copy counters; `tools/report/build-data.mjs` over the store with the five new documents exits 0.

| Quantity | E1.4 baseline (c7650a9) | Release commit (545cb7b) | Change |
|---|---|---|---|
| bytes copied per block, architectural-1e5 (blocks fetched 23 and 23) | 289,515 | 289,515 | unchanged |
| buffers per block, architectural-1e5 | 2.087 | 2.087 | unchanged |
| bytes copied per block, spline-heavy-1e5 (blocks fetched 603 and 603) | 55,347 | 55,347 | unchanged |
| buffers per block, spline-heavy-1e5 | 2.003 | 2.003 | unchanged |
| bytes copied per block, architectural-1e6 (blocks fetched 167 and 167) | 397,825 | 397,825 | unchanged |
| buffers per block, architectural-1e6 | 2.018 | 2.018 | unchanged |
| allocations per curve, tessellate (worst of 40 rows) | 1 | 1 | unchanged |
| allocations per curve, through the facade (worst of 40 rows) | 22 | 22 | unchanged |
| allocations per curve, building an owned curve (worst of 7 kinds) | not taken at E1.4 (the rows came with #398) | 8 | n/a |
| bytes per viewport (shipped layout, mean of 200 viewports), architectural-1e5 | 912,856 | 912,856 | unchanged |
| bytes per viewport (shipped layout, mean of 200 viewports), spline-heavy-1e5 | 1,983,230 | 1,983,230 | unchanged |
| bytes per viewport (shipped layout, mean of 200 viewports), architectural-1e6 | 2,907,460 | 2,907,460 | unchanged |
| bytes per viewport (shipped layout, mean of 200 viewports), spline-heavy-1e6 | 6,522,133 | 6,522,133 | unchanged |
| Tier 0 time, 5mbit-100ms, architectural-1e6 | 1.624 | 1.618 | -0.34% |
| refinement time, 5mbit-100ms, architectural-1e6 (full) | 8.955 | 8.906 | -0.54% |
| Tier 0 time, 25mbit-50ms, architectural-1e6 | 0.4524 | 0.4469 | -1.23% |
| refinement time, 25mbit-50ms, architectural-1e6 (full) | 1.975 | 1.927 | -2.47% |
| Tier 0 time, 100mbit-20ms, architectural-1e6 | 0.1503 | 0.1447 | -3.70% |
| refinement time, 100mbit-20ms, architectural-1e6 (full) | 0.5842 | 0.5355 | -8.34% |
| Tier 0 time, 5mbit-100ms, spline-heavy-1e6 | 27.593 | 27.523 | -0.25% |
| refinement time, 5mbit-100ms, spline-heavy-1e6 (full) | 32.292 | 32.257 | -0.11% |
| Tier 0 time, 25mbit-50ms, spline-heavy-1e6 | 5.727 | 5.657 | -1.22% |
| refinement time, 25mbit-50ms, spline-heavy-1e6 (full) | 6.622 | 6.587 | -0.53% |
| Tier 0 time, 100mbit-20ms, spline-heavy-1e6 | 1.544 | 1.475 | -4.53% |
| refinement time, 100mbit-20ms, spline-heavy-1e6 (full) | 1.727 | 1.691 | -2.08% |
| step viewport p95 (ms), pvec arm, architectural-1e3 | 0.1323 | 0.1334 | 0.78% |
| step viewport p95 (ms), step-hdf arm, architectural-1e3 | 1.736 | 1.768 | 1.84% |
| step viewport p95 (ms), pvec arm, architectural-1e5 | 13.172 | 13.068 | -0.79% |
| step viewport p95 (ms), step-hdf arm, architectural-1e5 | 28.537 | 29.285 | 2.62% |
| wasm size, gzipped (bytes), pvec stand-in | 92894 | 92842 | -0.06% |
| writer peak (resident set, 64 MiB budget, identity off), 1,000,000 entities | 83,016 KiB (`identity-timings.txt`, taken at e34bc88 and not at c7650a9) | 83,016 KiB | unchanged |
| writer peak, 4,000,000 entities | 83,260 KiB | 83,292 KiB | +0.04% |
| conversion peak (`pvec migrate --layout old`, `architectural-1e7`) | 702,372 KiB (`docs/MIGRATION.md`, MacBook container, 6 GiB) | 702,220 KiB | see the paragraph above |
| failed experiments | the six listed below | the same six, none re-run | unchanged: they are results, not rows |

bytes copied per block is (`copied_source` + `copied_decode`) over the blocks fetched (`cache_misses`), buffers per block is `buffers` over the same count, both from the reader's own counters over the 200 viewports of one warm reader (`harness memory`). The counters were added in #333 and are in the code of both commits, but no harness row read them: the `memory` subcommand of `harness` printed requests, bytes asked and cache counters only. This PR adds the six counters to those rows (`crates/pvec-bench/benches/harness.rs`, `benches` and not `src`) and takes them at both commits from fenced MacBook containers (2 CPU, 3 GB, arm64, not timed; the cgroup peak in the same rows is of that container and is not a MERCURY number): the baseline rows (`e14c/linux-aarch64/memory.rows.csv`) are `c7650a9` with the same six lines patched in, the release rows (`g37/baseline/linux-aarch64/memory.rows.csv`) are `545cb7b` with the file of this PR. Both read the same on three entries, so the reader copies and allocates exactly what it did at E1.4.

The six failed experiments, each in its own report and untouched by this turn: capability 31 (leaf and payload blocks, #344) measured and withdrawn before any release (`LEAF-GATE.md`, #488), the borrowed block walk (#339 and #398) failed its 15 percent gate by a factor of 36 to 75 and is not built (`GEOMETRY.md`, `walk-build-share-15pct`), the release-profile cells (#341) none of which met the rule (`PROFILES.md`), the mmap source (#342) never faster than read-at (`DECISION-GATE.md`), the whole-chunk layouts (#518 and #522) of which none of 48 points passes both halves of the index gate (`WHOLE-CHUNK.md`), and the bezier `point_at` move of #513, which is not the code (`g32/`).

### Identity rows

The identity rows the freeze record reads, at the release commit: directory bytes at open are `bytes_directory` of the progressive rows: architectural-1e5 6344, spline-heavy-1e5 47864, architectural-1e6 19952, spline-heavy-1e6 436832 bytes (the same at E1.4); page reads are the id pages a box select touches, from `identity-counts.csv`: with the entities in entity order a box of side 0.125 of the drawing touches 1.84 (architectural-1e5), 2.22 (mep-1e5), 2.14 (industrial-1e5) and 1.38 (spline-heavy-1e5) of the 4 id pages, and 5.82 (architectural-1e6) and 5.4 (spline-heavy-1e6) of 31; in Hilbert order 1.72, 2.08, 1.86, 1.38, 4.76 and 3.16. stored bytes per entity of the id pages are 12 with codec 0, 1.68 deflated on `two-revisions` (0.11 with delta and deflate) and 1.54 to 1.59 deflated on `revision-chain`. id map bytes per entity are 30.00004 (30,000,040 bytes at 1,000,000 entities and 120,000,040 at 4,000,000, `identity-timings.txt`). `the_identity_cost_rows_are_the_counted_rows_of_the_committed_corpora` (`issue_e38_identity_counts.rs`) is green at the release commit, so the counted rows of `identity-counts.csv` are the rows of this code. The timed identity rows of this turn (`g37/baseline/linux-aarch64/identity-timings.txt`): the writer peak is 83,016 to 83,292 KiB with identity off, first and second revision at both sizes, the artefacts have the same sha256 as at e34bc88, `identity_table_s` is 0.039 s at 1,000,000 entities and 0.141 s at 4,000,000 (0.030 and 0.114 at e34bc88), `resolve_ns` 1,042 and 7,250 (1,083 and 8,167). The 10^8 row of `identity-1e8.txt` is not re-taken (about three hours of queue, and its peak is a spill-budget figure).

### Prefetch, tier 0 cost and the reports not re-taken

The prefetch model (`harness prefetch`, counts and a model, not a timing) was re-run for the three entries on the arm64 MacBook container at the release commit: all 156 rows of `prefetch.csv` on `linux-aarch64` are identical, so the file stays as it is (`g37/baseline/linux-aarch64/prefetch-model.txt` holds the run). The Tier 0 cost of `spline-heavy-1e5` (`tier0-cost.rows.csv`, sample of 50 curves per kind): b_spline_curve 24.0 ms a curve (27.1 ms in `e376` at 89b94b3), rational_b_spline_curve 19.8 ms (22.7), ellipse 5.40 ms (6.11), trimmed_curve 58.8 ns (67.5), line 13.3 ns (15.8), polyline 7.5 ns (8.3), all lower, and none of them has a margin in `rules.toml`, so none is a verdict.

### Archived and reported

The five CSV runs went through `storage-aggregate --check`, `--archive` and `--verify` of libviprs-bench main (1fc0507), built in a scratch tree on the arm64 MacBook (dev profile, core from the libviprs tree of the G3.1 turn), and every document verifies on all four digests. The sealed documents are in `docs/bench/g37/archive/<suite>/` (the same file names as in libviprs-bench `archive/<suite>/`, where the companion PR files them). The exporter left the same gaps as in G3.1 and I patched them the same way, none of which hides a number: the geometry id `pvec/synthetic` became the seven curves of `bench/suites.json` with the blob sha of `geometry_bench.rs` at the pin, the artefact pseudo-fixture of the step run is dropped, the derived raster entries (`architectural-1e6+r10`, `a0-300dpi`) carry the corpus digest of `architectural-1e6` joined to the blob sha of `raster_bench.rs`, the 22 step fixtures with no digest take the sha256 of their entry in `corpus.lock.json`, and rows whose value JavaScript prints in exponent form (28 in geometry, 2 in layout, 36 in progressive) are in `outOfPlainRange` with the plain decimal, as the legacy import does. The writer and reader rows of `identity-timings.txt`, the migrate line and the prefetch check are text, not rows of a suite, so their raw files are committed and their sha256 are in the table below.

| Suite | Role | Run id | Document digest |
|---|---|---|---|
| pvec-geometry | baseline | `20261218T002453Z-545cb7b406c7c8920dd5058c08e0d5e5a75493e3-db959c6e` | `sha256:f0739287c73024b7` |
| pvec-layout | baseline | `20261218T002908Z-545cb7b406c7c8920dd5058c08e0d5e5a75493e3-db959c6e` | `sha256:7524f6a026636739` |
| pvec-progressive | baseline | `20261218T011143Z-545cb7b406c7c8920dd5058c08e0d5e5a75493e3-db959c6e` | `sha256:9c0bac5cc1647ecc` |
| pvec-step | baseline | `20261218T012145Z-545cb7b406c7c8920dd5058c08e0d5e5a75493e3-db959c6e` | `sha256:ba8601621cea3a9a` |
| pvec-tier0-cost | baseline | `20261218T011722Z-545cb7b406c7c8920dd5058c08e0d5e5a75493e3-db959c6e` | `sha256:dd1ad5dde24c75c9` |


| Raw file | sha256 |
|---|---|
| `g37/baseline/linux-aarch64/identity-timings.txt` | `bf771c4c75b1f7ee998f1eb1973ce83bbada58f4d0ac9c0b93032d8e1fe29160` |
| `g37/baseline/linux-aarch64/migrate-1e7.txt` | `ee7c87393dc3f7d7f1326cdb38ec854939aab066bb9ac01df17048e80b16c9d5` |
| `g37/baseline/linux-aarch64/prefetch-model.txt` | `5ec2880df32d84f788f3dec439c0955e8f057f809f4078413c5d90f076024c74` |


### What is not here

No x86_64 row (no amd64 benchmark host is named), no A/A pair at this commit (the margins are G3.1's), no 10^8 identity row, and no `rules.toml` change. Nothing in `tools/gate.sh`, a hook or a workflow calls any of these jobs.
