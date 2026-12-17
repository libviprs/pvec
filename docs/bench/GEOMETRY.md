# Geometry evaluation and tessellation benchmark, arm64 baseline (E1.4)

Part of #334 and #512. Every number here is a row of the MERCURY runs at the pinned commit `b3f8a970d5d6e9d30707c99df0dbdaea27a6c705` (pvec main e7c90d61 plus the G3.1 tests and tools, no `src` change) (linux-aarch64, Apple M1, kernel 6.8.0-117, rustc 1.99.1, corpus lock digest `9df09435a433a1d2`), and every row of the CSV next to it carries the seven pin columns. The P8 report this one replaces is archived byte for byte in `p8/` (x86_64 from MARS and arm64 from MERCURY, not re-run); BASELINE.md lists where the raw rows of the runs are.

## Inputs

Corpus lock sha256 9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b. Platform: arm64 only (`linux-aarch64`, host `mercury`). The rows are the quiet baseline of G3.1 (`g31/baseline/linux-aarch64/geometry.rows.csv`, 955 rows, job `pvec-g31-baseline-geometry`), taken from a clean tree through the bench queue after the A/A pair of the same pin (`pvec-g31-aa-geometry`, two runs). The CSV is `docs/bench/geometry.csv`, the P8 header plus the pin columns, and `crates/pvec-bench/tests/issue_63_geometry.rs` holds this document to it. Two rows share a key for the reference cubic: the mean over 64 images of the base curve and the reference cubic alone, which is the one the prototype is compared with.

In-container load (G3.1): `pvec-g31-baseline-geometry` 18 samples every 10 s over 3 minutes, mean 1.34, max 1.99; `pvec-g31-aa-geometry` 36 samples over both runs, mean 1.05, max 1.30. No sample is above 2.

## Thresholds

Declared in `tests/issue_63_geometry.rs` and `src/geometry_bench.rs` before the first run. Failure if:

* `point_at` on a degree 3 B-spline exceeds 150 ns per evaluation, or is slower than the P1.3 prototype at all;
* `tessellate` allocates more than once per curve at any budget;
* halving the screen error budget grows a conic's segment count by more than 1.5x (the analytic bound should scale with the
  square root of the budget, not linearly);
* evaluation at a 10^6 coordinate offset costs more than 1.2x the identity case, or its accuracy leaves P1.2's scale-aware tolerance;
* any tessellation exceeds its requested screen error.

A missed threshold is a result and is recorded below. P8.6 and P8.7 decide what to do about it.

## Results

- bspline3-point-at-150ns on linux-aarch64: PASS (point_at on the reference cubic 25.7 ns (limit 150 ns), P1.3 prototype 29.1 ns)
- tessellate-one-allocation on linux-aarch64: PASS (at most 1 allocations over 40 rows)
- conic-halving-1.5x on linux-aarch64: PASS (the largest growth over 4 halvings is 1.44x, ellipse from 1 px to 0.5 px: 64.0 to 92.0 segments (limit 1.5x))
- offset-1.2x-and-accuracy on linux-aarch64: PASS (the dearest offset costs 1.00x (huge-coordinate-1e5 mixed: 12.0 ns against 12.0 ns; limit 1.2x); accuracy inside P1.2's tolerance everywhere)
- error-budget-never-exceeded on linux-aarch64: PASS (40 rows, none above its budget)
- walk-build-share-15pct on linux-aarch64: FAIL (conic median 0.2% and spline median 0.4% of curve construction plus tessellation (the walk needs 15% on both, and the rule's margin over the A/A spread))

### What the verdicts say

The count verdicts (one allocation per tessellation, conic halving, error budget) read as in P8. The cubic reads 25.7 ns against 29.1 ns for the P1.3 prototype on a quiet host, so `bspline3-point-at-150ns` passes where P8 read FAIL on its 26.2 ns against 24.1 ns. The offset verdict reads 1.00x and passes again: the FAIL of the disturbed baseline was load. `walk-build-share-15pct` is the verdict of #398 and fails by the same margin as in `e398`, so the walk is not built.

G3.2 (#513): the bezier `point_at` identity row reads 132.51 ns at 2439e1c, 132.44 ns at c7650a9 and 132.47 ns at main fc956d7 with the 2439e1c `benches/geometry.rs`, three arms back to back on one MERCURY turn (`pvec-g32-arms`, load 0.98 at most), against 22.96 ns in P8. This is the same host, image (`rust:1.99.1-bookworm`), compiler and generic aarch64 target as P8, and 10 of 12 identity rows reproduce P8 within about 4 percent (line 5.38 against 5.56 ns, circle 20.5 against 20.9, bspline3 25.3 against 26.2, nurbs 46.0 against 46.9); only bezier (5.8x) and composite moved (about 55.9 ns in all three arms against 28.95 ns in P8, 1.93x, probably the same cause since a composite carries bezier segments). The P8 geometry rows were written at e7b777f, and the geometry source differs from 2439e1c by one test literal. The P8 driver uploaded `git ls-files -co` (untracked and modified files included), built without `--locked` and recorded no commit, so what the 22.96 ns row was built from cannot be proven. The same binaries read about 20 ns on the MacBook (M5, dry run, not archived), so the slowdown looks specific to the M1 and the cause is not found; the P8 bezier and composite rows are not comparable. The arms are in `docs/bench/g32/arms/`.

## Moved since P8

- bspline3-point-at-150ns on linux-aarch64, P8 FAIL (point_at on the reference cubic 26.2 ns (limit 150 ns), P1.3 prototype 24.1 ns), now PASS (point_at on the reference cubic 25.7 ns (limit 150 ns), P1.3 prototype 29.1 ns).
- bezier point_at on arm64: P8 22.96 ns, this run well above it on the same quiet host; #493 follows it up.

## What this does not do

It takes no x86_64 row and changes no threshold. Frame times, browsers and GPUs are not here.

x86_64 not taken under E1.4: a verdict is judged on arm64, the x86_64 numbers stay as history in `p8/`, and they are taken again when the owner names an amd64 benchmark host.
