# E2.6b release profile and wasm simd128 matrix (pvec#399)

Part of #399. This is the skeleton: the matrix, the jobs and the commands are fixed, the numbers are not in yet. Every result cell below says `not measured` until its MERCURY turn has run, and the note is not finished until they are filled in.

The profile is set through `CARGO_PROFILE_RELEASE_*` and `RUSTFLAGS` in the benchmark container only. No `Cargo.toml` of this repository sets a profile, so nothing here changes what a consumer builds.

## The matrix

Six cells, each its own bench-queue job, taken on MERCURY (linux-aarch64) with `tools/baseline.sh profile CELL OUTDIR`. Rows measured per cell: block decode and the XXH3 checksum share of it (`p4_6_codec_measurement`), and spline tessellation (`tess_spline`). Native cells run the binaries natively, wasm cells run wasm32-wasip1 binaries under node 22.

| Cell | Job | Target | lto | codegen-units | opt-level | simd128 | Decode MB/s | Checksum share of decode | Tessellate ms | Verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| `default` | `pvec-e26-default` | native | off (release default) | 16 | 3 | n/a | not measured | not measured | not measured | the reference |
| `fat` | `pvec-e26-fat` | native | fat | 16 | 3 | n/a | not measured | not measured | not measured | not measured |
| `fat-cgu1` | `pvec-e26-fat-cgu1` | native | fat | 1 | 3 | n/a | not measured | not measured | not measured | not measured |
| `fat-cgu1-opts` | `pvec-e26-fat-cgu1-opts` | native | fat | 1 | s | n/a | not measured | not measured | not measured | not measured |
| `wasm` | `pvec-e26-wasm` | wasm32-wasip1 | fat | 1 | s | off | not measured | not measured | not measured | the wasm reference |
| `wasm-simd128` | `pvec-e26-wasm-simd128` | wasm32-wasip1 | fat | 1 | s | on | not measured | not measured | not measured | not measured |

A cell wins only against its reference and only by the margin `docs/bench/rules.toml` sets, with the A/A spread of `BASELINE.md` as the floor. Opt-level 3 against s is the pair `fat-cgu1` and `fat-cgu1-opts`. The wasm size is read from the same artefact as in `BASELINE.md`.

The marshal runs all six with `tools/e26-turns.sh` (one process, six queue turns in the order of the table, output in `docs/bench/e26/`, a log per cell next to it). A failed cell stops the run and names its log.

Each cell also records `cell.kv` (compiler, profile, the target features the compiler turns on) and `deps.txt` (the features of the decode and checksum dependencies, which says whether their own SIMD paths are on in that cell). The raw files of a cell land in `docs/bench/e26/CELL/`.

## Cells that lost

None yet. A cell that is slower than its reference, or that wins by less than the rule's margin, stays in the table above with its numbers and is listed here with the reason.

## Build PVec like this: native

Not decided yet. It will name the profile of the winning native cell as environment variables or as a profile in the consumer's own `Cargo.toml`, and say what it costs in build time. Until then a consumer uses the release defaults.

## Build PVec like this: wasm

Not decided yet. It will name the profile and the `RUSTFLAGS` of the winning wasm cell, say whether simd128 is on and which runtimes need it, and give the size of the module.
