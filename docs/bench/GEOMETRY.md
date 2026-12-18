# Geometry evaluation and tessellation benchmark, arm64 baseline (E1.4)

Part of #334, #512 and #515. Every number here is a row of the MERCURY run at the release commit `545cb7b406c7c8920dd5058c08e0d5e5a75493e3` (the head of the 0.2.0 bump PR, pvec#540, branch `e45-bump-0.2.0`, clean tree; `git diff ff289d7 545cb7b -- crates/*/src Cargo.toml Cargo.lock` is empty) (linux-aarch64, Apple M1, kernel 6.8.0-117, rustc 1.99.1, corpus lock digest `9df09435a433a1d2`, lock hash `d1ebf6dc5a71359b`), and every row of the CSV next to it carries the seven pin columns. The P8 report this one replaces is archived byte for byte in `p8/` (x86_64 from MARS and arm64 from MERCURY, not re-run); BASELINE.md lists where the raw rows of the runs are.

## Inputs

Corpus lock sha256 9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b. Platform: arm64 only (`linux-aarch64`, host `mercury`). The rows are the release-commit baseline of G3.7 (`g37/baseline/linux-aarch64/geometry.rows.csv`, 955 rows, job `pvec-g37-release-geometry`), taken from a clean checkout through the bench queue. The G3.1 baseline at `b3f8a97` (`g31/baseline/linux-aarch64/geometry.rows.csv`, job `pvec-g31-baseline-geometry`) and its A/A pair stay as history, and the margins of `rules.toml` are still the ones of that A/A pair. The CSV is `docs/bench/geometry.csv`, the P8 header plus the pin columns, and `crates/pvec-bench/tests/issue_63_geometry.rs` holds this document to it. Two rows share a key for the reference cubic: the mean over 64 images of the base curve and the reference cubic alone, which is the one the prototype is compared with.

In-container load (G3.7): `pvec-g37-release-geometry` 18 samples every 10 s over 3 minutes, mean 1.01, max 1.03. No sample is above 2. The spread rows of this pass are noisier than the G3.1 ones, which the load samples do not show: layout decode `pass_s_spread` has a median of 7.9 percent against 2.3 in the G3.1 baseline, with 18 of 45 rows above 10 percent against 1; geometry has 39 of 157 spread rows above 10 percent against 6, the widest at 637 percent (`line/chain-offset` `derivative_ns_spread`); the progressive spread rows match G3.1 (median 1.89 against 1.88). The in-container sampler cannot see what competes with the VM on the macOS side of the host. The medians, the verdicts and the moved table do not depend on it: the table uses only progressive, step and count rows, and the cubic moved 1.35 percent against a rules spread of 1.79.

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

- bspline3-point-at-150ns on linux-aarch64: FAIL (point_at on the reference cubic 25.4 ns (limit 150 ns), P1.3 prototype 24.3 ns)
- tessellate-one-allocation on linux-aarch64: PASS (at most 1 allocations over 40 rows)
- conic-halving-1.5x on linux-aarch64: PASS (the largest growth over 4 halvings is 1.44x, ellipse from 1 px to 0.5 px: 64.0 to 92.0 segments (limit 1.5x))
- offset-1.2x-and-accuracy on linux-aarch64: PASS (the dearest offset costs 1.03x (synthetic line: 5.7 ns against 5.5 ns; limit 1.2x); accuracy inside P1.2's tolerance everywhere)
- error-budget-never-exceeded on linux-aarch64: PASS (40 rows, none above its budget)
- walk-build-share-15pct on linux-aarch64: FAIL (conic median 0.2% and spline median 0.4% of curve construction plus tessellation (the walk needs 15% on both, and the rule's margin over the A/A spread))

### What the verdicts say

The count verdicts (one allocation per tessellation, conic halving, error budget) read as in P8 and as in G3.1. `bspline3-point-at-150ns` reads FAIL at the release commit where G3.1 read PASS, and the cubic did not move: 25.4 ns here against 25.7 ns at `b3f8a97`, far inside the 150 ns line. The verdict also fails a cubic that is slower than the P1.3 prototype at all. The prototype read 29.1 ns in the G3.1 baseline and reads 24.3 ns in this run (`prototype.kv`), but the A/A pair of G3.1 read it at 24.20 and 23.44 ns (`rules.toml` spreads `prototype_point_at_ns` at 3.2 percent), so the 29.1 was the unusual reading and the G3.1 PASS was the unusual result. The gap here is 1.04 ns (the prototype 16 percent below the G3.1 baseline reading, the cubic 25.7 to 25.4 ns), not the code. The Inputs paragraph says the prototype is compared with the reference cubic alone (25.13 ns, a gap of 0.78 ns), but `geometry_bench` takes the first of the two rows that share the key, the 64-image mean at 25.39 ns; FAIL holds with either row. I left the rule and the verdict as they are: it is a red row at the release commit, and `FREEZE-v1.md` does not read this report for the container or the profile. The offset verdict reads 1.03x (the dearest offset is the synthetic line, 5.7 ns against 5.5 ns), inside 1.2x. `walk-build-share-15pct` is the verdict of #398 and fails by the same margin as in `e398`, so the walk is not built.

G3.2 (#513): the bezier `point_at` identity row reads 132.51 ns at 2439e1c, 132.44 ns at c7650a9 and 132.47 ns at main fc956d7 with the 2439e1c `benches/geometry.rs`, three arms back to back on one MERCURY turn (`pvec-g32-arms`, load 0.98 at most), against 22.96 ns in P8, and it reads 132.44 ns at the release commit. This is the same host, image (`rust:1.99.1-bookworm`), compiler and generic aarch64 target as P8, and 10 of 12 identity rows reproduce P8 within about 4 percent (line 5.38 against 5.56 ns, circle 20.5 against 20.9, bspline3 25.3 against 26.2, nurbs 46.0 against 46.9); only bezier (5.8x) and composite moved (about 55.9 ns in all three arms against 28.95 ns in P8, 1.93x, probably the same cause since a composite carries bezier segments; 55.8 ns at the release commit). The P8 geometry rows were written at e7b777f, and the geometry source differs from 2439e1c by one test literal. The P8 driver uploaded `git ls-files -co` (untracked and modified files included), built without `--locked` and recorded no commit, so what the 22.96 ns row was built from cannot be proven. The same binaries read about 20 ns on the MacBook (M5, dry run, not archived), so the slowdown looks specific to the M1 and the cause is not found; the P8 bezier and composite rows are not comparable. The arms are in `docs/bench/g32/arms/`.

## Moved since P8

- bspline3-point-at-150ns on linux-aarch64, P8 FAIL (point_at on the reference cubic 26.2 ns (limit 150 ns), P1.3 prototype 24.1 ns), G3.1 PASS (25.7 ns against a prototype reading of 29.1 ns, where its A/A pair read the prototype at 24.20 and 23.44 ns), now FAIL again (point_at on the reference cubic 25.4 ns (limit 150 ns), P1.3 prototype 24.3 ns): the cubic is where it was, and the G3.1 prototype reading was the unusual one.
- bezier point_at on arm64: P8 22.96 ns, this run well above it on the same quiet host; #493 follows it up.

## What this does not do

It takes no x86_64 row and changes no threshold. Frame times, browsers and GPUs are not here.

x86_64 not taken under E1.4: a verdict is judged on arm64, the x86_64 numbers stay as history in `p8/`, and they are taken again when the owner names an amd64 benchmark host.
