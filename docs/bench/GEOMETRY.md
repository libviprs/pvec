# Geometry evaluation and tessellation benchmark, arm64 baseline (E1.4)

Part of #334. Every number here is a row of the MERCURY runs at the pinned commit `c7650a9461fdc03692659366e7140449bea94897` (linux-aarch64, Apple M1, kernel 6.8.0-117, rustc 1.99.1, corpus lock digest `9df09435a433a1d2`), and every row of the CSV next to it carries the seven pin columns. The P8 report this one replaces is archived byte for byte in `p8/` (x86_64 from MARS and arm64 from MERCURY, not re-run); BASELINE.md lists where the raw rows of the runs are.

## Inputs

Corpus lock sha256 9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b. Platform: arm64 only (`linux-aarch64`, host `mercury`). The rows are the first geometry run of the baseline (`e14/baseline/linux-aarch64/geometry.rows.csv`, 920 rows). Other workers ran one or two CPU-bound containers on the host while it was taken (load up to 8 on 6 CPUs), so the times are disturbed; the counts (segments, allocations per tessellation, achieved error) are exact. The quiet geometry rerun is #492. The CSV is `docs/bench/geometry.csv`, the P8 header plus the pin columns, and `crates/pvec-bench/tests/issue_63_geometry.rs` holds this document to it. Two rows share a key for the reference cubic: the mean over 64 images of the base curve and the reference cubic alone, which is the one the prototype is compared with.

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

- bspline3-point-at-150ns on linux-aarch64: FAIL (point_at on the reference cubic 31.9 ns (limit 150 ns), P1.3 prototype 24.3 ns)
- tessellate-one-allocation on linux-aarch64: PASS (at most 1 allocations over 40 rows)
- conic-halving-1.5x on linux-aarch64: PASS (the largest growth over 4 halvings is 1.44x, ellipse from 1 px to 0.5 px: 64.0 to 92.0 segments (limit 1.5x))
- offset-1.2x-and-accuracy on linux-aarch64: FAIL (the dearest offset costs 1.24x (synthetic line: 7.5 ns against 6.0 ns; limit 1.2x); accuracy inside P1.2's tolerance everywhere)
- error-budget-never-exceeded on linux-aarch64: PASS (40 rows, none above its budget)

### What the verdicts say

The three count verdicts (one allocation per tessellation, conic halving, error budget) read as in P8. The cubic is still inside 150 ns on arm64 and, taken alone, within 10 percent of the prototype (25.5 ns against 24.3 ns, which is how `issue_192` reads it). The offset verdict moved to FAIL on a 1.5 ns difference between two 6 to 7.5 ns timings on a disturbed host, so read it as noise until the quiet pair says otherwise.

## Moved since P8

- bspline3-point-at-150ns on linux-aarch64, P8 FAIL (point_at on the reference cubic 26.2 ns (limit 150 ns), P1.3 prototype 24.1 ns), now FAIL (point_at on the reference cubic 31.9 ns (limit 150 ns), P1.3 prototype 24.3 ns).
- offset-1.2x-and-accuracy on linux-aarch64, P8 PASS (the dearest offset costs 1.00x (synthetic composite: 29.1 ns against 29.0 ns; limit 1.2x); accuracy inside P1.2's tolerance everywhere), now FAIL (the dearest offset costs 1.24x (synthetic line: 7.5 ns against 6.0 ns; limit 1.2x); accuracy inside P1.2's tolerance everywhere).
- bezier point_at on arm64: P8 22.96 ns, this run 134.70 ns, and the three runs at the pin agree to 0.2 percent, so it is not load. #493 follows it up.

## What this does not do

It takes no x86_64 row and changes no threshold. Frame times, browsers and GPUs are not here.

x86_64 not taken under E1.4: a verdict is judged on arm64, the x86_64 numbers stay as history in `p8/`, and they are taken again when the owner names an amd64 benchmark host.
