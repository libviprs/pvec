# Progressive coverage benchmark, arm64 baseline (E1.4)

Part of #334, #512 and #515. Every number here is a row of the MERCURY run at the release commit `545cb7b406c7c8920dd5058c08e0d5e5a75493e3` (the head of the 0.2.0 bump PR, pvec#540, branch `e45-bump-0.2.0`, clean tree; `git diff ff289d7 545cb7b -- crates/*/src Cargo.toml Cargo.lock` is empty) (linux-aarch64, Apple M1, kernel 6.8.0-117, rustc 1.99.1, corpus lock digest `9df09435a433a1d2`, lock hash `d1ebf6dc5a71359b`), and every row of the CSV next to it carries the seven pin columns. The P8 report this one replaces is archived byte for byte in `p8/` (x86_64 from MARS and arm64 from MERCURY, not re-run); BASELINE.md lists where the raw rows of the runs are.

## Inputs and platforms

Corpus lock sha256 9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b. Platform: arm64 only (`linux-aarch64`, host `mercury`). The rows are the release-commit progressive run of G3.7 (`g37/baseline/linux-aarch64/progressive.rows.csv`, job `pvec-g37-release-progressive`, `BH_TIMEOUT` 7200, 6,413 rows), taken from a clean checkout through the bench queue. The G3.1 baseline at `b3f8a97` (`g31/baseline/linux-aarch64/progressive.rows.csv`, job `pvec-g31-baseline-progressive`) and its A/A pair stay as history. The network is modelled and the CPU measured, as in P8, and the report has the three link arms of E1.4 (5 Mbit/s at 100 ms, 25 at 50, 100 at 20, each with a `+short` twin for the range that answers short) next to the two P8 arms, p99 and spread rows, and warm-cache rows. The raster entries are in `raster.csv`. The CSV is `docs/bench/progressive.csv`, the P8 header plus the pin columns, and `crates/pvec-bench/tests/issue_64_progressive.rs` holds this document to it.

In-container load (G3.7): `pvec-g37-release-progressive` 32 samples every 10 s over 5 minutes, mean 1.08, max 1.32. No sample is above 2.

In-container load (G3.1): `pvec-g31-baseline-progressive` 33 samples every 10 s over 5 minutes, mean 1.03, max 1.16; `pvec-g31-aa-progressive` 65 samples over both runs, mean 0.99, max 1.00. No sample is above 2.

A preview here is display fidelity, not geometric exactness: coverage is judged on the entity ids a preview replaces, and nothing reads a preview as exact.

## Thresholds

Declared in `tests/issue_64_progressive.rs` and `src/progressive_bench.rs` before the first run. Failure if:

* the directory is not ready within 300 ms on `architectural-1e6` at 25 Mbit/s and 60 ms;
* complete Tier 0 takes over 1.5 s at 25 Mbit/s, or over 4 s at 5 Mbit/s and 200 ms, on `architectural-1e6`;
* any entity of any viewport on any entry and arm is not represented;
* the worst preview error on screen is over 2 px, or a preview has no stable identity;
* full visible refinement takes over 5 s on `architectural-1e6` at 25 Mbit/s;
* a mid-load pan discards more than 20% of the bytes already decoded;
* a stage time varies by more than 20% (range over the median) across three repeat runs.

## Verdicts

### linux-aarch64

- directory-300ms on linux-aarch64: PASS (architectural-1e6 on 25mbit-60ms: 0.1865 s (limit 0.3 s))
- tier0-1500ms on linux-aarch64: PASS (architectural-1e6 on 25mbit-60ms: 0.7944 s (limit 1.5 s))
- tier0-4s-5mbit on linux-aarch64: PASS (architectural-1e6 on 5mbit-200ms: 3.5374 s (limit 4 s))
- coverage-complete on linux-aarch64: PASS (81 entry and arm rows, coverage 1.0 on every viewport)
- preview-2px on linux-aarch64: PASS (architectural-1e6 on 25mbit-60ms: 1.7802 px (limit 2 px))
- preview-identity on linux-aarch64: PASS (81 rows, every preview replaces a named entity)
- refine-5s on linux-aarch64: PASS (architectural-1e6 on 25mbit-60ms: 4.6338 s (limit 5 s))
- pan-discard-20pct on linux-aarch64: PASS (architectural-1e6 on 25mbit-60ms: 0.0872 of decoded bytes (limit 0.2 of decoded bytes))
- repeat-spread-20pct on linux-aarch64: FAIL (6 of 324 stage times vary by more than 20%: architectural-1e3 local directory_s (34.1%); architectural-1e5 local directory_s (20.5%); mep-1e5 local directory_s (33.8%); pathological-1e3 local refine_first_s (25.5%); pathological-1e3 local refine_full_s (25.5%); pathological-1e3 local tier0_s (28.0%))

## Moved since P8

- directory-300ms on linux-aarch64, P8 PASS (architectural-1e6 on 25mbit-60ms: 0.1865 s (limit 0.3 s)), now PASS (architectural-1e6 on 25mbit-60ms: 0.1865 s (limit 0.3 s)).
- tier0-1500ms on linux-aarch64, P8 PASS (architectural-1e6 on 25mbit-60ms: 0.7943 s (limit 1.5 s)), now PASS (architectural-1e6 on 25mbit-60ms: 0.7944 s (limit 1.5 s)).
- tier0-4s-5mbit on linux-aarch64, P8 PASS (architectural-1e6 on 5mbit-200ms: 3.5373 s (limit 4 s)), now PASS (architectural-1e6 on 5mbit-200ms: 3.5374 s (limit 4 s)).
- coverage-complete on linux-aarch64, P8 PASS (27 entry and arm rows, coverage 1.0 on every viewport), now PASS (81 entry and arm rows, coverage 1.0 on every viewport).
- preview-2px on linux-aarch64, P8 PASS (architectural-1e6 on 25mbit-60ms: 1.7802 px (limit 2 px)), now PASS (architectural-1e6 on 25mbit-60ms: 1.7802 px (limit 2 px)).
- preview-identity on linux-aarch64, P8 PASS (27 rows, every preview replaces a named entity), now PASS (81 rows, every preview replaces a named entity).
- refine-5s on linux-aarch64, P8 PASS (architectural-1e6 on 25mbit-60ms: 4.6357 s (limit 5 s)), now PASS (architectural-1e6 on 25mbit-60ms: 4.6338 s (limit 5 s)).
- pan-discard-20pct on linux-aarch64, P8 PASS (architectural-1e6 on 25mbit-60ms: 0.0872 of decoded bytes (limit 0.2 of decoded bytes)), now PASS (architectural-1e6 on 25mbit-60ms: 0.0872 of decoded bytes (limit 0.2 of decoded bytes)).
- repeat-spread-20pct on linux-aarch64, P8 PASS (108 stage times, the widest spread 16.7% (limit 20%)), now FAIL (6 of 324 stage times vary by more than 20%: architectural-1e3 local directory_s (34.1%); architectural-1e5 local directory_s (20.5%); mep-1e5 local directory_s (33.8%); pathological-1e3 local refine_first_s (25.5%); pathological-1e3 local refine_full_s (25.5%); pathological-1e3 local tier0_s (28.0%)).
- repeat spread: P8 had 108 stage times and this run has 324 (6 of them above 20 percent at the release commit and 7 in G3.1: the three `local` `directory_s` cases of `architectural-1e3`, `architectural-1e5` and `mep-1e5` are the same entries as in G3.1, `pathological-1e3` is no longer on `directory_s` (it read 25.2 percent there) and is on its three stage times as before, 25.5 to 28.0 percent now against 26.3 to 28.7) (nine arms of each entry against three). On a quiet host the widest cases are on the local arm, where a few microseconds of CPU time decide the spread, and the A/A pair of G3.1 sets the margins.

## What this does not do

It takes no x86_64 row and changes no threshold. The time verdicts that pass do so with the margins of the lines above, and which of them are armed against the A/A spread is in the G3.1 section of BASELINE.md.

x86_64 not taken under E1.4: a verdict is judged on arm64, the x86_64 numbers stay as history in `p8/`, and they are taken again when the owner names an amd64 benchmark host.
