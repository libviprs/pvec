# PVec against STEP Part 21 and STEP-HDF, arm64 baseline (E1.4)

Part of #334. Every number here is a row of the MERCURY runs at the pinned commit `c7650a9461fdc03692659366e7140449bea94897` (linux-aarch64, Apple M1, kernel 6.8.0-117, rustc 1.99.1, corpus lock digest `9df09435a433a1d2`), and every row of the CSV next to it carries the seven pin columns. The P8 report this one replaces is archived byte for byte in `p8/` (x86_64 from MARS and arm64 from MERCURY, not re-run); BASELINE.md lists where the raw rows of the runs are.

## Inputs, arms and platforms

Corpus lock sha256 9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b. Platform: arm64 only (`linux-aarch64`, host `mercury`). The baseline took four entries (arc-seam-001, bezier-d3-001, architectural-1e3 and architectural-1e5) for the three arms, in `e14/baseline/step/linux-aarch64/rows.csv`. A 30 second, 2 CPU container ran on the host at about 05:05Z; the rows agree with the second A/A run, so I read them as inside the noise, but I did not prove it. The 28 other eligible entries are rows with no value and a note, one per arm, never a number carried over from P8. The CSV is `docs/bench/step_comparison.csv`, the P8 header plus the pin columns, and `crates/pvec-bench/tests/issue_61_vs_step.rs` holds this document to it.

The artefact row of the pvec arm has no `wasm_gz_bytes`: the stand-in did not compile at the pin (fixed in #433), and the rows that carry it are at e34bc88 in `e14/baseline-step-fixed` (pvec 92,894 bytes, step-hdf 152,677). That is why `wasm-500kib` reads NOT MEASURED here.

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

- cold-open-10x on linux-aarch64: PASS (architectural-1e5: Part 21 read 11544.1 ms against .pvec directory-ready 0.004 ms, 2716574.2x (needs 10x))
- viewport-bytes-20pct on linux-aarch64: NOT MEASURED (not measured: architectural-1e6 has no viewport bytes for .pvec or no Part 21 size on this platform)
- compressed-size-110pct on linux-aarch64: PASS (4 entries compared, none above 10% over STEP-HDF)
- viewport-p95-vs-hdf on linux-aarch64: PASS (4 entries compared, .pvec p95 never above STEP-HDF's)
- wasm-500kib on linux-aarch64: NOT MEASURED (not measured: no decode artefact size for .pvec on this platform)
- step-hdf-footprint-reported on linux-aarch64: PASS (browser footprint 149.1 KiB compressed)

## Moved since P8

- cold-open-10x on linux-aarch64, P8 PASS (architectural-1e5: Part 21 read 9717.8 ms against .pvec directory-ready 0.004 ms, 2535287.0x (needs 10x)), now PASS (architectural-1e5: Part 21 read 11544.1 ms against .pvec directory-ready 0.004 ms, 2716574.2x (needs 10x)).
- viewport-bytes-20pct on linux-aarch64, P8 PASS (architectural-1e6: the largest recorded viewport moves 17828713 bytes, 6.23% of the 286372662 byte Part 21 file (limit 20%)), now NOT MEASURED (not measured: architectural-1e6 has no viewport bytes for .pvec or no Part 21 size on this platform).
- compressed-size-110pct on linux-aarch64, P8 PASS (30 entries compared, none above 10% over STEP-HDF), now PASS (4 entries compared, none above 10% over STEP-HDF).
- viewport-p95-vs-hdf on linux-aarch64, P8 PASS (30 entries compared, .pvec p95 never above STEP-HDF's), now PASS (4 entries compared, .pvec p95 never above STEP-HDF's).
- wasm-500kib on linux-aarch64, P8 PASS (decode artefact 83.4 KiB compressed (limit 500 KiB)), now NOT MEASURED (not measured: no decode artefact size for .pvec on this platform).

## What is missing, and why

The 28 entries and the architectural-1e6 viewport bytes were not taken by the E1.4 baseline, and the wasm size was not taken at the pin. #492 takes the step entries on a quiet host.

x86_64 not taken under E1.4: a verdict is judged on arm64, the x86_64 numbers stay as history in `p8/`, and they are taken again when the owner names an amd64 benchmark host.
