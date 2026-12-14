# E2.6b release profile and wasm simd128 matrix (pvec#399)

Part of #399. I ran the six turns on MERCURY on 2026-12-14 (linux-aarch64, Apple M1, one queue turn per cell, PR #481) and the numbers are in the matrix. Each cell is one repetition, so read a difference of under about 20 percent on one tessellate row as noise: the three native cells that differ only in lto and codegen units give 9.92, 10.57 and 11.98 ms on `degree7`.

The profile is set through `CARGO_PROFILE_RELEASE_*` and `RUSTFLAGS` in the benchmark container only. No `Cargo.toml` of this repository sets a profile, so nothing here changes what a consumer builds.

## The matrix

Six cells, each its own bench-queue job, taken on MERCURY (linux-aarch64) with `tools/baseline.sh profile CELL OUTDIR`. Rows measured per cell: block decode and the XXH3 checksum share of it (`p4_6_codec_measurement`), and spline tessellation (`tess_spline`). Native cells run the binaries natively, wasm cells run wasm32-wasip1 binaries under node 24 (node 22.24 segfaults on arm64 while running the codec measurement, so `tools/baseline.sh` uses `node:24-bookworm`).

| Cell | Job | Target | lto | codegen-units | opt-level | simd128 | Decode MB/s (plan-like-200k hot, lz4 / deflate) | XXH3 share of decode, % (lz4 / deflate) | Tessellate ms (cubic / degree7 / rational-cubic) | Verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| `default` | `pvec-e26-default` | native | off (release default) | 16 | 3 | n/a | 2246 / 409 | 36.1 / 3.9 | 2.05 / 9.92 / 2.56 | the reference |
| `fat` | `pvec-e26-fat` | native | fat | 16 | 3 | n/a | 2191 / 428 | 35.2 / 4.1 | 2.01 / 10.57 / 2.49 | lost: no gain, 6.5% slower on degree7 |
| `fat-cgu1` | `pvec-e26-fat-cgu1` | native | fat | 1 | 3 | n/a | 2203 / 435 | 35.5 / 4.1 | 2.01 / 11.98 / 2.78 | lost: no gain, 21% slower on degree7 |
| `fat-cgu1-opts` | `pvec-e26-fat-cgu1-opts` | native | fat | 1 | s | n/a | 1886 / 408 | 11.7 / 1.5 | 2.76 / 25.91 / 3.27 | lost: XXH3 2.7x faster, decode 16% slower, tessellate 35% to 161% slower |
| `wasm` | `pvec-e26-wasm` | wasm32-wasip1 | fat | 1 | s | off | 1024 / 284 | 10.6 / 1.7 | 3.54 / 22.94 / 3.77 | the wasm reference |
| `wasm-simd128` | `pvec-e26-wasm-simd128` | wasm32-wasip1 | fat | 1 | s | on | 1064 / 276 | 4.9 / 0.8 | 3.60 / 28.70 / 3.85 | lost: XXH3 2.3x faster, decode within 4%, degree7 25% slower |

A cell wins only against its reference and only by the margin `docs/bench/rules.toml` sets, with the A/A spread of `BASELINE.md` as the floor. Opt-level 3 against s is the pair `fat-cgu1` and `fat-cgu1-opts`. The wasm size is read from the same artefact as in `BASELINE.md`.

The marshal runs all six with `tools/e26-turns.sh` (one process, six queue turns in the order of the table, output in `docs/bench/e26/`, a log per cell next to it). A failed cell stops the run and names its log.

Each cell also records `cell.kv` (compiler, profile, the target features the compiler turns on) and `deps.txt` (the features of the decode and checksum dependencies, which says whether their own SIMD paths are on in that cell). The raw files of a cell land in `docs/bench/e26/CELL/`.

## Cells that lost

The rule is a 15 percent gain on the primary metric with no row more than 5 percent worse (`docs/bench/rules.toml`). No cell meets it, so all four non-reference cells lost and stay in the table.

- `fat` and `fat-cgu1`: lz4 decode within 3 percent of default (deflate decode +4.6 and +6.4 percent), XXH3 unchanged (3637 and 3639 MB/s against 3638), tessellate within noise except `degree7` (+6.5 and +21 percent). Nothing to gain from link time optimisation on its own.
- `fat-cgu1-opts` (opt-level s): XXH3 runs at 9777 MB/s against 3638 (2.7x, share of decode 36.1 down to 11.7 percent), but lz4 decode is 16 percent slower, deflate decode equal, and tessellate 35 percent (cubic) to 161 percent (degree7) slower.
- `wasm-simd128`: XXH3 runs at 13623 MB/s against 5921 (2.3x, share of decode 10.6 down to 4.9 percent), lz4 decode +3.9 percent and deflate -2.8 percent (inside noise), cubic +1.6 percent, degree7 +25 percent, rational-cubic +2 percent. The degree7 row alone is above the 5 percent regression line and one run cannot say whether it is noise.

## Build PVec like this: native

Use the release defaults. Do not set `lto`, `codegen-units` or `opt-level` for PVec: none of the three cells beat default by the rule, and opt-level s makes decode and tessellation slower. If a consumer already links with `lto = "fat"` for its own reasons, PVec does not mind (decode 2191 against 2246 MB/s, inside noise). One thing the matrix shows and does not settle: the XXH3 checksum is 2.7x faster at opt-level s, so a consumer that hashes much more than it decodes could set `opt-level = "s"` for the checksum crate alone through a profile override. I did not measure that cell.

## Build PVec like this: wasm

Build with `lto = "fat"`, `codegen-units = 1` and `opt-level = "s"`, and leave simd128 off:

```
CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_OPT_LEVEL=s cargo build --release --target wasm32-wasip1
```

`RUSTFLAGS="-C target-feature=+simd128"` makes the XXH3 checksum 2.3x faster and does not change decode, but it needs a runtime with the wasm simd proposal and degree7 tessellation ran 25 percent slower in the one run I have. A consumer whose runtime has simd128 and whose workload is checksum-bound can turn it on. The size of the built module is not part of this matrix; `BASELINE.md` has it.
