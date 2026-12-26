# E2.6 profile turns (pvec#341)

Raw output of the release profile and wasm simd128 matrix in `docs/bench/PROFILES.md`. One directory per MERCURY turn:

- `native/`: job `pvec-e341-native-3`, six native aarch64 cells
- `wasm-o3/`: job `pvec-e341-wasm-o3-b`, opt-level 3, simd128 off, with the wasm-opt twins
- `wasm-o3-simd/`: job `pvec-e341-wasm-o3-simd-b`, opt-level 3, simd128 on, with the twins and the anchor cell
- `wasm-os/`: job `pvec-e341-wasm-os-b`, opt-level s, simd128 off, with the twins and the anchor cell
- `wasm-os-simd/`: job `pvec-e341-wasm-os-simd`, opt-level s, simd128 on, with the twins and the anchor cell

Each holds `rows.csv` (cell, repetition, order, row, metric, value), `raw/` (what the two binaries printed per cell and repetition), `load.samples` (in-container load every 10 s), `buses.samples` and `quiet.txt` (the MERCURY bus line every 20 s and before and after the turn), `turn.log`, and `cells/CELL/` with `cell.kv` and `deps.txt` from the build. `native/asm-geometry.txt` is the arm64 instruction count per spline function. `docs/bench/profiles.csv` is all five `rows.csv` in one file with the turn in front.

Built by `tools/e341-build.sh` in depot passengers, measured by `tools/e341-turn.sh` and `tools/e341-measure.sh`.
