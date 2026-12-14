# E2.6b profile cells (pvec#399)

Raw output of the six release profile cells, one directory per cell, written by `tools/e26-turns.sh`. Measured on MERCURY on 2026-12-14, one repetition per cell; the wasm cells were measured again under node 24 after node 22 crashed on the codec measurement. The matrix and the build paragraphs are in `docs/bench/PROFILES.md`.

Cells:

- `default/` (job `pvec-e26-default`): `cell.kv`, `deps.txt`, `codec.md`, `tessellate.csv`
- `fat/` (job `pvec-e26-fat`): `cell.kv`, `deps.txt`, `codec.md`, `tessellate.csv`
- `fat-cgu1/` (job `pvec-e26-fat-cgu1`): `cell.kv`, `deps.txt`, `codec.md`, `tessellate.csv`
- `fat-cgu1-opts/` (job `pvec-e26-fat-cgu1-opts`): `cell.kv`, `deps.txt`, `codec.md`, `tessellate.csv`
- `wasm/` (job `pvec-e26-wasm`): `cell.kv`, `deps.txt`, `codec.md`, `tessellate.csv`
- `wasm-simd128/` (job `pvec-e26-wasm-simd128`): `cell.kv`, `deps.txt`, `codec.md`, `tessellate.csv`

Each cell takes its own bench-queue turn on MERCURY inside `tools/baseline.sh profile CELL OUTDIR`, and the script runs the six one after the other, so the marshal starts one process and the turns come in order. The build step of a cell needs no turn.
