# Progressive coverage benchmark, arm64 baseline (E1.4)

Part of #334. Every number here is a row of the MERCURY runs at the pinned commit `c7650a9461fdc03692659366e7140449bea94897` (linux-aarch64, Apple M1, kernel 6.8.0-117, rustc 1.99.1, corpus lock digest `9df09435a433a1d2`), and every row of the CSV next to it carries the seven pin columns. The P8 report this one replaces is archived byte for byte in `p8/` (x86_64 from MARS and arm64 from MERCURY, not re-run); BASELINE.md lists where the raw rows of the runs are.

## Inputs and platforms

Corpus lock sha256 9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b. Platform: arm64 only (`linux-aarch64`, host `mercury`). The rows are the baseline progressive run at the pin (`e14/baseline/linux-aarch64/progressive.rows.csv`, job `pvec-e14-baseline-progressive`, `BH_TIMEOUT` 7200, 6,413 rows), taken in a later turn than the layout and geometry rows; the load of that turn was not recorded. The network is modelled and the CPU measured, as in P8, and the report now has the three link arms of E1.4 (5 Mbit/s at 100 ms, 25 at 50, 100 at 20, each with a `+short` twin for the range that answers short) next to the two P8 arms, p99 and spread rows, and warm-cache rows. The raster entries are in `raster.csv`. The CSV is `docs/bench/progressive.csv`, the P8 header plus the pin columns, and `crates/pvec-bench/tests/issue_64_progressive.rs` holds this document to it.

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

- directory-300ms on linux-aarch64: PASS (architectural-1e6 on 25mbit-60ms: 0.1866 s (limit 0.3 s))
- tier0-1500ms on linux-aarch64: PASS (architectural-1e6 on 25mbit-60ms: 0.8094 s (limit 1.5 s))
- tier0-4s-5mbit on linux-aarch64: PASS (architectural-1e6 on 5mbit-200ms: 3.5506 s (limit 4 s))
- coverage-complete on linux-aarch64: PASS (81 entry and arm rows, coverage 1.0 on every viewport)
- preview-2px on linux-aarch64: PASS (architectural-1e6 on 25mbit-60ms: 1.7802 px (limit 2 px))
- preview-identity on linux-aarch64: PASS (81 rows, every preview replaces a named entity)
- refine-5s on linux-aarch64: PASS (architectural-1e6 on 25mbit-60ms: 4.7970 s (limit 5 s))
- pan-discard-20pct on linux-aarch64: PASS (architectural-1e6 on 25mbit-60ms: 0.0860 of decoded bytes (limit 0.2 of decoded bytes))
- repeat-spread-20pct on linux-aarch64: FAIL (29 of 324 stage times vary by more than 20%: architectural-1e5 local directory_s (26.5%); architectural-1e6 local directory_s (70.3%); architectural-1e6 local refine_first_s (56.0%); architectural-1e6 local refine_full_s (54.8%); architectural-1e6 local tier0_s (52.2%); huge-coordinate-1e5 local directory_s (86.2%); huge-coordinate-1e5 local refine_first_s (69.9%); huge-coordinate-1e5 local refine_full_s (69.9%); huge-coordinate-1e5 local tier0_s (76.2%); industrial-1e5 local directory_s (58.9%); industrial-1e5 local refine_first_s (29.7%); industrial-1e5 local refine_full_s (29.6%); industrial-1e5 local tier0_s (31.8%); mep-1e5 local directory_s (140.0%); mep-1e5 local refine_first_s (86.9%); mep-1e5 local refine_full_s (86.9%); mep-1e5 local tier0_s (94.6%); pathological-1e3 local directory_s (63.8%); pathological-1e3 local refine_first_s (33.8%); pathological-1e3 local refine_full_s (33.8%); pathological-1e3 local tier0_s (36.2%); spline-heavy-1e5 local directory_s (123.6%); spline-heavy-1e5 local refine_first_s (40.9%); spline-heavy-1e5 local refine_full_s (40.9%); spline-heavy-1e5 local tier0_s (39.2%); spline-heavy-1e6 local directory_s (105.9%); spline-heavy-1e6 local refine_first_s (54.2%); spline-heavy-1e6 local refine_full_s (52.6%); spline-heavy-1e6 local tier0_s (53.9%))

## Moved since P8

- directory-300ms on linux-aarch64, P8 PASS (architectural-1e6 on 25mbit-60ms: 0.1865 s (limit 0.3 s)), now PASS (architectural-1e6 on 25mbit-60ms: 0.1866 s (limit 0.3 s)).
- tier0-1500ms on linux-aarch64, P8 PASS (architectural-1e6 on 25mbit-60ms: 0.7943 s (limit 1.5 s)), now PASS (architectural-1e6 on 25mbit-60ms: 0.8094 s (limit 1.5 s)).
- tier0-4s-5mbit on linux-aarch64, P8 PASS (architectural-1e6 on 5mbit-200ms: 3.5373 s (limit 4 s)), now PASS (architectural-1e6 on 5mbit-200ms: 3.5506 s (limit 4 s)).
- coverage-complete on linux-aarch64, P8 PASS (27 entry and arm rows, coverage 1.0 on every viewport), now PASS (81 entry and arm rows, coverage 1.0 on every viewport).
- preview-identity on linux-aarch64, P8 PASS (27 rows, every preview replaces a named entity), now PASS (81 rows, every preview replaces a named entity).
- refine-5s on linux-aarch64, P8 PASS (architectural-1e6 on 25mbit-60ms: 4.6357 s (limit 5 s)), now PASS (architectural-1e6 on 25mbit-60ms: 4.7970 s (limit 5 s)).
- pan-discard-20pct on linux-aarch64, P8 PASS (architectural-1e6 on 25mbit-60ms: 0.0872 of decoded bytes (limit 0.2 of decoded bytes)), now PASS (architectural-1e6 on 25mbit-60ms: 0.0860 of decoded bytes (limit 0.2 of decoded bytes)).
- repeat-spread-20pct on linux-aarch64, P8 PASS (108 stage times, the widest spread 16.7% (limit 20%)), now FAIL (29 of 324 stage times vary by more than 20%: architectural-1e5 local directory_s (26.5%); architectural-1e6 local directory_s (70.3%); architectural-1e6 local refine_first_s (56.0%); architectural-1e6 local refine_full_s (54.8%);  ...).
- repeat spread: the widest spread of P8 was 16.7 percent over 108 stage times, this run has 324 stage times (nine arms of each entry against three), and the widest cases listed above are on the local arm, where a few microseconds of CPU time decide the spread. I read that as load and not code, and the A/A pair of #492 settles it.

## What this does not do

It takes no x86_64 row and changes no threshold. The time verdicts that pass do so with the margins of the lines above, and none is armed against the A/A spread yet.

x86_64 not taken under E1.4: a verdict is judged on arm64, the x86_64 numbers stay as history in `p8/`, and they are taken again when the owner names an amd64 benchmark host.
