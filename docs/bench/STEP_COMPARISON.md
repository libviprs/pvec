# PVec against STEP Part 21 and STEP-HDF, arm64 baseline (E1.4)

Part of #334, #512 and #515. Every number here is a row of the MERCURY run at the release commit `545cb7b406c7c8920dd5058c08e0d5e5a75493e3` (the head of the 0.2.0 bump PR, pvec#540, branch `e45-bump-0.2.0`, clean tree; `git diff ff289d7 545cb7b -- crates/*/src Cargo.toml Cargo.lock` is empty) (linux-aarch64, Apple M1, kernel 6.8.0-117, rustc 1.99.1, corpus lock digest `9df09435a433a1d2`, lock hash `d1ebf6dc5a71359b`), and every row of the CSV next to it carries the seven pin columns. The P8 report this one replaces is archived byte for byte in `p8/` (x86_64 from MARS and arm64 from MERCURY, not re-run); BASELINE.md lists where the raw rows of the runs are.

## Inputs, arms and platforms

Corpus lock sha256 9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b. Platform: arm64 only (`linux-aarch64`, host `mercury`). The release-commit run took the 29 eligible entries (at most 100000 entities, the limit of the OCCT evaluator) for the three arms in `g37/baseline/step/linux-aarch64/rows.csv` (job `pvec-g37-release-step`, one run, forward order), from a clean checkout through the bench queue. The G3.1 baseline at `b3f8a97` (`g31/baseline/step/linux-aarch64/rows.csv`, job `pvec-g31-baseline-step`) and its A/A pair (`pvec-g31-aa-step`, two runs, the second in reverse entry order) stay as history. architectural-1e6, architectural-1e7 and spline-heavy-1e6 are over the evaluator limit and are rows with no value and a note, one per arm, never a number carried over from P8 (the same three entries as in G3.1). The wasm size of the artefact rows comes from the same pin as the timings. The CSV is `docs/bench/step_comparison.csv`, the P8 header plus the pin columns, and `crates/pvec-bench/tests/issue_61_vs_step.rs` holds this document to it.

In-container load (G3.7): `pvec-g37-release-step` 313 samples every 10 s over 52 minutes, mean 1.02, max 1.94. No sample is above 2. The OCCT evaluator runs of the Part 21 arm go outside the sampled window, as in G3.1.

In-container load (G3.1): `pvec-g31-baseline-step` 312 samples every 10 s over 52 minutes, mean 1.02, max 1.76; `pvec-g31-aa-step` run 1 mean 1.02, max 1.89, run 2 mean 1.00, max 1.19 (312 samples each). No sample is above 2.

## Thresholds

Declared in `tests/issue_61_vs_step.rs` and `src/step_bench.rs` before the first run. Failure if:

* `.pvec` cold open to directory-ready is not at least 10x faster than a full Part 21 parse on `architectural-1e5`;
* one viewport transfers more than 20% of the Part 21 file on `architectural-1e6` (the whole file is the honest comparison, since Part
  21 has no range story);
* `.pvec` compressed exceeds STEP-HDF's compressed size on the same geometry by more than 10%, on any entry;
* `.pvec` viewport p95 exceeds STEP-HDF's on any entry;
* the `pvec-wasm` decode artefact exceeds 500 KiB compressed, or STEP-HDF's browser footprint is not reported alongside it.

A missed threshold is a result and is recorded below; P8.7 must then decide explicitly.

## Results

- cold-open-10x on linux-aarch64: PASS (architectural-1e5: Part 21 read 9625.6 ms against .pvec directory-ready 0.004 ms, 2287442.0x (needs 10x))
- viewport-bytes-20pct on linux-aarch64: NOT MEASURED (not measured: architectural-1e6 has no viewport bytes for .pvec or no Part 21 size on this platform)
- compressed-size-110pct on linux-aarch64: PASS (29 entries compared, none above 10% over STEP-HDF)
- viewport-p95-vs-hdf on linux-aarch64: PASS (29 entries compared, .pvec p95 never above STEP-HDF's)
- wasm-500kib on linux-aarch64: PASS (decode artefact 90.7 KiB compressed (limit 500 KiB))
- step-hdf-footprint-reported on linux-aarch64: PASS (browser footprint 149.1 KiB compressed)

## Moved since P8

- viewport-bytes-20pct on linux-aarch64, P8 PASS (architectural-1e6: the largest recorded viewport moves 17828713 bytes, 6.23% of the 286372662 byte Part 21 file (limit 20%)), now NOT MEASURED (not measured: architectural-1e6 has no viewport bytes for .pvec or no Part 21 size on this platform).
- wasm-500kib on linux-aarch64, P8 PASS (decode artefact 83.4 KiB compressed (limit 500 KiB)), now PASS (decode artefact 90.7 KiB compressed (limit 500 KiB)).

## What is missing, and why

architectural-1e6, architectural-1e7 and spline-heavy-1e6 are over the evaluator limit of 100000 entities, so `viewport-bytes-20pct` (which reads architectural-1e6) is NOT MEASURED here. Every eligible entry has a value in every arm.

x86_64 not taken under E1.4: a verdict is judged on arm64, the x86_64 numbers stay as history in `p8/`, and they are taken again when the owner names an amd64 benchmark host.
