# Release profile, autovectorisation and wasm simd128 (pvec#341)

This is the note a consumer builds PVec from, and the matrix behind it. A library doesn't pick its consumers' profile: `lto`, `codegen-units`, `opt-level` and `target-feature` belong to whoever builds the final binary. So what's here is a measured recommendation, not a setting. No `Cargo.toml` in this repository sets a profile, and nothing here changes that...

I set every cell through `CARGO_PROFILE_RELEASE_*`, `CARGO_PROFILE_BENCH_*` and `RUSTFLAGS` inside the build container only.

## How I measured

- **Rows.** The decode and checksum rows of the codec measurement (`p4_6_codec_measurement`: plan-like-200k hot blocks, LZ4 and deflate decode in MB/s, XXH3-64 in MB/s over the largest fixture, and the XXH3 share of LZ4 decode time), and the spline tessellation rows of `tess_spline` (10,000 control points, cubic, degree 7 and rational cubic, ms a call). The same two binaries #334 and #399 used, unchanged.
- **Builds off MERCURY.** `tools/e341-build.sh` builds every cell in a depot passenger, rustc 1.99.1: native aarch64-unknown-linux-gnu on the MacBook bus (passenger `01a2b069-10bc`), wasm32-wasip1 on MARS (passengers `01a2b07a` for opt-level 3 and s, simd128 off and on), plus `pvec-wasm` as a wasm32-unknown-unknown cdylib for the size column, plus a `wasm-opt` twin of each wasm cell (binaryen version_123, `-O3` for opt-level 3 cells and `-Oz` for s cells).
- **Timing on MERCURY only.** `tools/e341-turn.sh` takes one bench-queue turn, pushes the tree and the prebuilt artifacts into a volume, refuses to start unless MERCURY shows 0 reserved seats, and `tools/e341-measure.sh` runs the cells round-robin (three repetitions, the start cell rotated each repetition) in the depot-rust-arm64 image. Wasm runs under node 24.24.0 through `tools/wasi-run.mjs`. Every number below is the median of the three. Linux aarch64 in Colima on an Apple M1, one core busy at a time.
- **Quiet.** Each turn records the bus line every 20 seconds (`buses.samples`) and the in-container load every 10 seconds (`load.samples`). All five turns kept 0 reserved seats and io pressure at 0 to 1 percent from start to end, with load 0.85 to 1.98.
- **Reference and rule.** Native cells compare with the release defaults (`lto = false`, 16 codegen units, opt-level 3). Wasm cells compare with the same defaults for wasm32 (`wasm-ltofalse-cgu16-o3`), measured again inside every wasm turn as an anchor; the anchor's LZ4 decode reads 2044 to 2088 MB/s across the four turns, so a cell is read against the anchor of its own turn. A cell wins on the rule of `rules.toml`: at least 15 percent on the primary metric (LZ4 decode, the writer's default codec) and no other row more than 5 percent worse.

The raw rows are in [`profiles.csv`](profiles.csv) (one line per cell, repetition, row and metric, with the turn) and per turn under [`e341/`](e341/), next to each cell's `cell.kv` (profile, rustc, the target features the compiler turned on, sizes) and `deps.txt`.

## Native, linux aarch64

Job `pvec-e341-native-3`, 2026-12-26 04:17Z to 04:28Z. Decode columns are LZ4 / deflate / XXH3 in MB/s (higher is better), tessellate is cubic / degree7 / rational cubic in ms (lower is better).

| Cell | Job | lto | codegen-units | opt-level | Decode MB/s (lz4 / deflate / XXH3) | XXH3 share of lz4 decode, % | Tessellate ms (cubic / degree7 / rational) | Verdict |
|---|---|---|---|---|---|---|---|---|
| `native-ltofalse-cgu16-o3` | `pvec-e341-native-3` | false | 16 | 3 | 2968 / 409 / 35411 | 6.1 | 1.27 / 9.50 / 1.74 | the reference |
| `native-ltothin-cgu16-o3` | `pvec-e341-native-3` | thin | 16 | 3 | 2945 / 409 / 35340 | 5.8 | 1.29 / 9.58 / 1.75 | lost: lz4 decode -1%, worst row cubic -2% |
| `native-ltofat-cgu16-o3` | `pvec-e341-native-3` | fat | 16 | 3 | 2965 / 435 / 35430 | 5.8 | 1.26 / 10.63 / 1.73 | lost: lz4 decode -0%, worst row degree7 -11% |
| `native-ltofalse-cgu1-o3` | `pvec-e341-native-3` | false | 1 | 3 | 2973 / 405 / 35058 | 5.8 | 1.24 / 11.59 / 1.78 | lost: lz4 decode +0%, worst row degree7 -18% |
| `native-ltothin-cgu1-o3` | `pvec-e341-native-3` | thin | 1 | 3 | 2984 / 409 / 35488 | 6.1 | 1.23 / 11.22 / 1.73 | lost: lz4 decode +1%, worst row degree7 -15% |
| `native-ltofat-cgu1-o3` | `pvec-e341-native-3` | fat | 1 | 3 | 2985 / 434 / 35350 | 6.0 | 1.23 / 11.35 / 1.75 | lost: lz4 decode +1%, worst row degree7 -16% |

No native cell beats the defaults. Fat LTO buys about 6 percent on deflate decode and costs 11 percent on degree 7 tessellation; one codegen unit costs 15 to 18 percent on degree 7 whatever the LTO. LZ4 decode and XXH3 don't move outside 1 percent in any cell.

## Wasm, wasm32-wasip1 under node

Jobs `pvec-e341-wasm-o3-b` (05:54Z to 06:20Z), `pvec-e341-wasm-o3-simd-b` (06:20Z to 06:48Z), `pvec-e341-wasm-os-b` (06:48Z to 07:18Z) and `pvec-e341-wasm-os-simd` (04:51Z to 05:18Z), all on 2026-12-26. The size column is the `pvec-wasm` cdylib built with the same profile: bytes as built / bytes with the name section stripped and nothing else changed (`wasm-opt -O0`, so the `wasm-opt` cells can be read against it fairly) / gzip -9 bytes.

| Cell | Job | lto | codegen-units | opt-level | simd128 | wasm-opt | Decode MB/s (lz4 / deflate / XXH3) | XXH3 share of lz4 decode, % | Tessellate ms (cubic / degree7 / rational) | pvec-wasm bytes (built / names stripped / gz) | Verdict |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `wasm-ltofalse-cgu1-o3` | `pvec-e341-wasm-o3-b` | false | 1 | 3 | off | none | 2162 / 274 / 16718 | 8.9 | 2.39 / 11.02 / 2.60 | 843446 / 706022 / 288678 | lost: lz4 decode +5%, worst row deflate -1% |
| `wasm-ltofalse-cgu1-o3-wopt` | `pvec-e341-wasm-o3-b` | false | 1 | 3 | off | -O3 | 2045 / 279 / 16635 | 8.4 | 2.30 / 10.74 / 2.45 | 666455 / n/a / 265809 | lost: lz4 decode -0%, worst row lz4 -0% |
| `wasm-ltofalse-cgu16-o3` | `pvec-e341-wasm-o3-b` | false | 16 | 3 | off | none | 2052 / 277 / 16460 | 8.4 | 2.72 / 11.72 / 2.88 | 902293 / 733746 / 298477 | the reference |
| `wasm-ltofalse-cgu16-o3-wopt` | `pvec-e341-wasm-o3-b` | false | 16 | 3 | off | -O3 | 2042 / 281 / 16483 | 8.3 | 2.81 / 11.93 / 2.98 | 687557 / n/a / 274427 | lost: lz4 decode -0%, worst row rational -3% |
| `wasm-ltofat-cgu1-o3` | `pvec-e341-wasm-o3-b` | fat | 1 | 3 | off | none | 2243 / 299 / 14526 | 9.9 | 2.46 / 11.00 / 2.57 | 841587 / 704309 / 288479 | lost: lz4 decode +9%, worst row xxh3 -12% |
| `wasm-ltofat-cgu1-o3-wopt` | `pvec-e341-wasm-o3-b` | fat | 1 | 3 | off | -O3 | 2144 / 295 / 14612 | 9.4 | 2.36 / 10.66 / 2.52 | 664966 / n/a / 265349 | lost: lz4 decode +4%, worst row xxh3 -11% |
| `wasm-ltofat-cgu16-o3` | `pvec-e341-wasm-o3-b` | fat | 16 | 3 | off | none | 2035 / 300 / 14693 | 9.2 | 2.38 / 11.77 / 2.57 | 902963 / 734033 / 298719 | lost: lz4 decode -1%, worst row xxh3 -11% |
| `wasm-ltofat-cgu16-o3-wopt` | `pvec-e341-wasm-o3-b` | fat | 16 | 3 | off | -O3 | 2025 / 299 / 14884 | 9.1 | 2.42 / 11.29 / 2.54 | 687557 / n/a / 274420 | lost: lz4 decode -1%, worst row xxh3 -10% |
| `wasm-ltothin-cgu1-o3` | `pvec-e341-wasm-o3-b` | thin | 1 | 3 | off | none | 2026 / 276 / 14405 | 8.9 | 2.30 / 10.44 / 2.45 | 842281 / 704596 / 288543 | lost: lz4 decode -1%, worst row xxh3 -12% |
| `wasm-ltothin-cgu1-o3-wopt` | `pvec-e341-wasm-o3-b` | thin | 1 | 3 | off | -O3 | 2095 / 279 / 14542 | 9.2 | 2.32 / 10.32 / 2.50 | 664966 / n/a / 265442 | lost: lz4 decode +2%, worst row xxh3 -12% |
| `wasm-ltothin-cgu16-o3` | `pvec-e341-wasm-o3-b` | thin | 16 | 3 | off | none | 2043 / 278 / 14601 | 9.0 | 2.89 / 11.74 / 3.04 | 902980 / 734033 / 298711 | lost: lz4 decode -0%, worst row xxh3 -11% |
| `wasm-ltothin-cgu16-o3-wopt` | `pvec-e341-wasm-o3-b` | thin | 16 | 3 | off | -O3 | 2036 / 274 / 14505 | 9.1 | 2.85 / 11.70 / 2.95 | 687557 / n/a / 274421 | lost: lz4 decode -1%, worst row xxh3 -12% |
| `wasm-ltofalse-cgu1-o3-simd` | `pvec-e341-wasm-o3-simd-b` | false | 1 | 3 | on | none | 2305 / 277 / 25703 | 6.8 | 2.29 / 9.83 / 2.51 | 824881 / 687641 / 284516 | lost: lz4 decode +13%, worst row deflate +0% |
| `wasm-ltofalse-cgu1-o3-simd-wopt` | `pvec-e341-wasm-o3-simd-b` | false | 1 | 3 | on | -O3 | 2484 / 276 / 26102 | 6.7 | 2.13 / 9.69 / 2.33 | 650644 / n/a / 261172 | won: lz4 decode +22%, worst row deflate -0% |
| `wasm-ltofalse-cgu16-o3-simd` | `pvec-e341-wasm-o3-simd-b` | false | 16 | 3 | on | none | 2198 / 275 / 24319 | 5.9 | 2.67 / 11.40 / 2.92 | 883327 / 714947 / 293677 | lost: lz4 decode +8%, worst row deflate -1% |
| `wasm-ltofalse-cgu16-o3-simd-wopt` | `pvec-e341-wasm-o3-simd-b` | false | 16 | 3 | on | -O3 | 2418 / 283 / 25569 | 6.4 | 2.70 / 11.59 / 2.82 | 669767 / n/a / 267903 | won: lz4 decode +18%, worst row deflate +2% |
| `wasm-ltofat-cgu1-o3-simd` | `pvec-e341-wasm-o3-simd-b` | fat | 1 | 3 | on | none | 2338 / 301 / 26499 | 7.0 | 2.27 / 9.78 / 2.43 | 823086 / 685992 / 284184 | lost: lz4 decode +14%, worst row deflate +9% |
| `wasm-ltofat-cgu1-o3-simd-wopt` | `pvec-e341-wasm-o3-simd-b` | fat | 1 | 3 | on | -O3 | 2446 / 293 / 25151 | 6.5 | 2.35 / 9.65 / 2.47 | 649163 / n/a / 260576 | won: lz4 decode +20%, worst row deflate +6% |
| `wasm-ltofat-cgu16-o3-simd` | `pvec-e341-wasm-o3-simd-b` | fat | 16 | 3 | on | none | 2405 / 299 / 26577 | 7.9 | 2.29 / 11.01 / 2.44 | 883983 / 715234 / 293836 | won: lz4 decode +18%, worst row deflate +8% |
| `wasm-ltofat-cgu16-o3-simd-wopt` | `pvec-e341-wasm-o3-simd-b` | fat | 16 | 3 | on | -O3 | 2392 / 298 / 26206 | 6.4 | 2.37 / 10.58 / 2.48 | 669767 / n/a / 267879 | won: lz4 decode +17%, worst row deflate +8% |
| `wasm-ltothin-cgu1-o3-simd` | `pvec-e341-wasm-o3-simd-b` | thin | 1 | 3 | on | none | 2419 / 277 / 26476 | 6.4 | 2.29 / 9.54 / 2.43 | 823780 / 686279 / 284180 | won: lz4 decode +18%, worst row deflate +0% |
| `wasm-ltothin-cgu1-o3-simd-wopt` | `pvec-e341-wasm-o3-simd-b` | thin | 1 | 3 | on | -O3 | 2408 / 278 / 25941 | 6.8 | 2.31 / 9.66 / 2.44 | 649163 / n/a / 260593 | won: lz4 decode +18%, worst row deflate +0% |
| `wasm-ltothin-cgu16-o3-simd` | `pvec-e341-wasm-o3-simd-b` | thin | 16 | 3 | on | none | 2375 / 277 / 26374 | 6.6 | 2.66 / 11.38 / 2.84 | 883985 / 715234 / 293834 | won: lz4 decode +16%, worst row deflate +0% |
| `wasm-ltothin-cgu16-o3-simd-wopt` | `pvec-e341-wasm-o3-simd-b` | thin | 16 | 3 | on | -O3 | 2455 / 284 / 25952 | 7.0 | 2.81 / 11.56 / 2.94 | 669767 / n/a / 267883 | won: lz4 decode +20%, worst row cubic -1% |
| `wasm-ltofalse-cgu1-os` | `pvec-e341-wasm-os-b` | false | 1 | s | off | none | 242 / 209 / 5804 | 2.5 | 5.02 / 48.70 / 6.24 | 956509 / 638587 / 285741 | lost: lz4 decode -88%, worst row lz4 -88% |
| `wasm-ltofalse-cgu1-os-wopt` | `pvec-e341-wasm-os-b` | false | 1 | s | off | -Oz | 267 / 226 / 5696 | 3.1 | 4.75 / 43.77 / 4.88 | 583402 / n/a / 243064 | lost: lz4 decode -87%, worst row lz4 -87% |
| `wasm-ltofalse-cgu16-os` | `pvec-e341-wasm-os-b` | false | 16 | s | off | none | 244 / 218 / 5892 | 2.6 | 4.83 / 49.23 / 5.18 | 960526 / 642036 / 285078 | lost: lz4 decode -88%, worst row lz4 -88% |
| `wasm-ltofalse-cgu16-os-wopt` | `pvec-e341-wasm-os-b` | false | 16 | s | off | -Oz | 252 / 226 / 5724 | 2.8 | 4.45 / 43.98 / 4.73 | 586492 / n/a / 243177 | lost: lz4 decode -88%, worst row lz4 -88% |
| `wasm-ltofat-cgu1-os` | `pvec-e341-wasm-os-b` | fat | 1 | s | off | none | 1034 / 293 / 5912 | 10.6 | 3.30 / 22.92 / 3.57 | 952744 / 637336 / 285263 | lost: lz4 decode -50%, worst row xxh3 -64% |
| `wasm-ltofat-cgu1-os-wopt` | `pvec-e341-wasm-os-b` | fat | 1 | s | off | -Oz | 1089 / 286 / 5667 | 11.3 | 3.18 / 22.88 / 3.66 | 583343 / n/a / 243605 | lost: lz4 decode -47%, worst row xxh3 -65% |
| `wasm-ltofat-cgu16-os` | `pvec-e341-wasm-os-b` | fat | 16 | s | off | none | 1024 / 290 / 5813 | 10.9 | 3.19 / 22.64 / 3.64 | 961517 / 642863 / 285094 | lost: lz4 decode -50%, worst row xxh3 -64% |
| `wasm-ltofat-cgu16-os-wopt` | `pvec-e341-wasm-os-b` | fat | 16 | s | off | -Oz | 1079 / 286 / 5775 | 11.4 | 3.27 / 23.11 / 3.42 | 587106 / n/a / 243180 | lost: lz4 decode -47%, worst row xxh3 -64% |
| `wasm-ltothin-cgu1-os` | `pvec-e341-wasm-os-b` | thin | 1 | s | off | none | 1170 / 217 / 5767 | 12.6 | 4.27 / 48.28 / 4.49 | 954819 / 638244 / 285504 | lost: lz4 decode -43%, worst row degree7 -76% |
| `wasm-ltothin-cgu1-os-wopt` | `pvec-e341-wasm-os-b` | thin | 1 | s | off | -Oz | 1079 / 225 / 5754 | 11.4 | 3.96 / 44.91 / 4.29 | 583347 / n/a / 243600 | lost: lz4 decode -47%, worst row degree7 -74% |
| `wasm-ltothin-cgu16-os` | `pvec-e341-wasm-os-b` | thin | 16 | s | off | none | 1196 / 216 / 5888 | 13.0 | 4.16 / 47.77 / 4.48 | 961921 / 643106 / 285212 | lost: lz4 decode -42%, worst row degree7 -75% |
| `wasm-ltothin-cgu16-os-wopt` | `pvec-e341-wasm-os-b` | thin | 16 | s | off | -Oz | 1078 / 228 / 5767 | 11.8 | 3.93 / 53.53 / 4.27 | 587106 / n/a / 243188 | lost: lz4 decode -47%, worst row degree7 -78% |
| `wasm-ltofalse-cgu1-os-simd` | `pvec-e341-wasm-os-simd` | false | 1 | s | on | none | 249 / 219 / 13608 | 1.2 | 4.41 / 44.83 / 4.87 | 949269 / 631396 / 283549 | lost: lz4 decode -88%, worst row lz4 -88% |
| `wasm-ltofalse-cgu1-os-simd-wopt` | `pvec-e341-wasm-os-simd` | false | 1 | s | on | -Oz | 268 / 229 / 13586 | 1.2 | 4.18 / 39.15 / 4.50 | 576314 / n/a / 239506 | lost: lz4 decode -87%, worst row lz4 -87% |
| `wasm-ltofalse-cgu16-os-simd` | `pvec-e341-wasm-os-simd` | false | 16 | s | on | none | 250 / 220 / 13597 | 1.2 | 4.43 / 45.14 / 4.84 | 953482 / 635063 / 282906 | lost: lz4 decode -88%, worst row lz4 -88% |
| `wasm-ltofalse-cgu16-os-simd-wopt` | `pvec-e341-wasm-os-simd` | false | 16 | s | on | -Oz | 265 / 228 / 13633 | 1.2 | 4.15 / 39.26 / 4.48 | 579525 / n/a / 240134 | lost: lz4 decode -87%, worst row lz4 -87% |
| `wasm-ltofat-cgu1-os-simd` | `pvec-e341-wasm-os-simd` | fat | 1 | s | on | none | 1073 / 297 / 13610 | 5.0 | 2.97 / 20.35 / 3.23 | 945504 / 630145 / 283146 | lost: lz4 decode -49%, worst row lz4 -49% |
| `wasm-ltofat-cgu1-os-simd-wopt` | `pvec-e341-wasm-os-simd` | fat | 1 | s | on | -Oz | 1126 / 293 / 13601 | 5.2 | 3.02 / 20.63 / 3.27 | 576251 / n/a / 240283 | lost: lz4 decode -46%, worst row lz4 -46% |
| `wasm-ltofat-cgu16-os-simd` | `pvec-e341-wasm-os-simd` | fat | 16 | s | on | none | 1073 / 296 / 13650 | 5.0 | 2.98 / 20.24 / 3.22 | 954470 / 635890 / 283019 | lost: lz4 decode -49%, worst row lz4 -49% |
| `wasm-ltofat-cgu16-os-simd-wopt` | `pvec-e341-wasm-os-simd` | fat | 16 | s | on | -Oz | 1128 / 291 / 13595 | 5.3 | 2.99 / 20.37 / 3.23 | 580139 / n/a / 240233 | lost: lz4 decode -46%, worst row lz4 -46% |
| `wasm-ltothin-cgu1-os-simd` | `pvec-e341-wasm-os-simd` | thin | 1 | s | on | none | 1259 / 222 / 8063 | 9.0 | 3.97 / 44.60 / 4.26 | 947579 / 631053 / 283226 | lost: lz4 decode -40%, worst row degree7 -74% |
| `wasm-ltothin-cgu1-os-simd-wopt` | `pvec-e341-wasm-os-simd` | thin | 1 | s | on | -Oz | 1136 / 233 / 7991 | 8.2 | 3.72 / 38.59 / 3.97 | 576255 / n/a / 240281 | lost: lz4 decode -46%, worst row degree7 -70% |
| `wasm-ltothin-cgu16-os-simd` | `pvec-e341-wasm-os-simd` | thin | 16 | s | on | none | 1248 / 218 / 13624 | 5.8 | 3.99 / 44.28 / 4.24 | 954891 / 636133 / 283125 | lost: lz4 decode -40%, worst row degree7 -74% |
| `wasm-ltothin-cgu16-os-simd-wopt` | `pvec-e341-wasm-os-simd` | thin | 16 | s | on | -Oz | 1138 / 232 / 13643 | 5.3 | 3.67 / 38.27 / 3.98 | 580139 / n/a / 240242 | lost: lz4 decode -45%, worst row degree7 -70% |

What the 48 cells say:

- **simd128 is the only switch that wins.** With `+simd128` at opt-level 3, XXH3 goes from about 16,300 to about 26,000 MB/s (50 to 64 percent, the dependency's own simd128 path, see below), LZ4 decode gains 8 to 22 percent, degree 7 tessellation 8 to 32 percent, and no row gets more than 1 percent worse. 9 of the 12 simd128 cells at opt-level 3 meet the rule. The three that don't are `wasm-ltofalse-cgu16-o3-simd` (+8 percent on LZ4), `wasm-ltofalse-cgu1-o3-simd` (+13) and `wasm-ltofat-cgu1-o3-simd` (+14): faster everywhere, just under the 15 percent line.
- **opt-level s loses badly on speed.** At `lto = false` LZ4 decode drops from about 2050 to about 245 MB/s (8x slower), XXH3 from 16,300 to 5,800, degree 7 tessellation from 11.7 to 49 ms. Fat LTO pulls LZ4 back to about 1030 MB/s, still half the reference. That's the cell #399 recommended (`fat-cgu1-opts`), and it was a loss there too once a faster reference is in the room.
- **LTO and codegen units barely matter on wasm.** Without simd128, fat LTO with one codegen unit is the best LZ4 cell (+9 percent) but it costs 12 percent on XXH3, so it lost; thin and fat LTO both cost 11 to 13 percent on XXH3.
- **wasm-opt is a size tool here.** `-O3` moves speed by a few percent either way. On size it takes `pvec-wasm` from 902293 to 687557 bytes, but stripping the name section alone already gets to 733746, so the optimiser's own share is about 6 percent. Gzipped it's 298477 down to 274427.
- **Smallest module.** opt-level s with `wasm-opt -Oz` is the smallest: 576251 bytes, 240283 gzipped (19 percent under the reference's 298477). It costs half the LZ4 decode speed even with fat LTO, so it's only for a consumer that ships bytes and decodes little.

## The dependencies' own SIMD paths, per cell

| Target, cell | xxhash-rust (XXH3) | lz4_flex | miniz_oxide (deflate) |
|---|---|---|---|
| native aarch64, every cell | NEON path: `neon` is on in every native cell (`cfg_target_features` in `cell.kv`) and xxhash-rust 0.8.19 has a `target_feature = "neon"` path | built with `safe-encode`, `safe-decode`, `std`: no SIMD path exists, the switch is safe against unsafe pointer code | 0.9.1 with `with-alloc` only, no `simd` feature; raw deflate has no adler32 to vectorise anyway |
| wasm32, simd128 off | scalar path: no `simd128` in the target features | same as native | same as native |
| wasm32, simd128 on | simd128 path (`target_feature = "simd128"`): XXH3 reads about 26,000 MB/s against about 16,300 off | same, no SIMD path | same, no SIMD path |

So the one dependency SIMD path that a consumer controls is XXH3's, through `target-feature`. lz4_flex's switch is about `unsafe`, not SIMD, and turning it off would put unchecked pointer code on hostile input, which is a product decision and not a profile; I didn't measure it.

## Our own loops

The issue named the hot block count pre-check as the first candidate for a scalar rewrite. It isn't a loop: `precheck_counts` in `crates/pvec-container/src/engine.rs` reads a four byte magic and one count per block, O(1). In the rows above, decode and checksum time is spent in the dependencies (lz4_flex, miniz_oxide, xxhash-rust), and the only loop of ours on a measured row is spline evaluation in `pvec-geometry`. I took its arm64 assembly at the defaults with one codegen unit (`e341/native/asm-geometry.txt`: instructions and vector instructions per function): `Core::eval`, the de Boor evaluation behind every tessellated point, has 560 instructions with 20 NEON vector ones, so LLVM already pairs the x and y lanes where they're independent, and the rest is the recurrence along the knot span, which doesn't vectorise without reordering floating point and changing output bits. That's no loop failing to vectorise, so no rewrite landed, and there's no parity test because no code changed.

## Cells that lost

The rule is a 15 percent gain on LZ4 decode with no row more than 5 percent worse (`docs/bench/rules.toml`). Every native cell lost (5 of 5 against the defaults), and 38 of the 47 wasm cells against their reference lost. Each one is in the tables above with the row that decided it. In short:

- native: thin and fat LTO, one codegen unit with any LTO (degree 7 tessellation 11 to 18 percent slower, nothing gained elsewhere).
- wasm without simd128: every cell (the best LZ4 gain is +9 percent; LTO costs 11 to 13 percent on XXH3).
- wasm at opt-level s: every cell, simd128 or not (LZ4 decode 2x to 8x slower, tessellation 1.1x to 4x slower), including the smallest module.
- wasm with simd128 at opt-level 3: `wasm-ltofalse-cgu16-o3-simd`, `wasm-ltofalse-cgu1-o3-simd` and `wasm-ltofat-cgu1-o3-simd` (8 to 14 percent on LZ4, under the line, nothing worse).

## Build PVec like this: native

Use the release defaults. Don't set `lto`, `codegen-units` or `opt-level` for PVec: no cell beat the defaults, and one codegen unit makes degree 7 tessellation 15 to 18 percent slower. If your binary already uses `lto = "fat"` for its own reasons, PVec doesn't mind much (deflate decode 6 percent faster, degree 7 tessellation 11 percent slower, the rest equal). Nothing to add to `RUSTFLAGS`: XXH3 takes its NEON path on every aarch64 build.

## Build PVec like this: wasm

Keep opt-level 3, turn on simd128, and run `wasm-opt -O3` on the result:

```
CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 RUSTFLAGS="-C target-feature=+simd128" cargo build --release --target wasm32-unknown-unknown
wasm-opt -O3 pvec_wasm.wasm -o pvec_wasm.wasm
```

That's `wasm-ltofalse-cgu1-o3-simd-wopt`, the best cell: LZ4 decode 22 percent faster, XXH3 61 percent faster, tessellation 25 to 30 percent faster, and the module 28 percent smaller (650644 bytes) and 12 percent smaller gzipped (261172). The codegen units and LTO are secondary: the 16 codegen unit twin `wasm-ltofalse-cgu16-o3-simd-wopt` also wins (+18 percent on LZ4), and every simd128 cell at opt-level 3 sits within a few percent of the best. simd128 needs a runtime with fixed-width SIMD (every current browser engine and node 16.4 or later). For a runtime without it, build two modules or drop the `RUSTFLAGS` line and keep the rest; the release defaults are then as good as anything I measured.

Don't use `opt-level = "s"` or `"z"` for PVec on wasm unless size is all you care about: it makes LZ4 decode 2x to 8x slower and tessellation up to 4x slower. If it is, opt-level s with `wasm-opt -Oz` gives the smallest module (240283 bytes gzipped). This replaces the wasm paragraph of #399, which recommended opt-level s on one repetition.

## What did not run

- PGO and intrinsics: cut by the issue.
- x86_64: there's no amd64 benchmark host, and timings run on MERCURY only. Every number here is arm64.
- Native opt-level s: not in this issue's matrix; #399's `fat-cgu1-opts` row below is the only one.
- lz4_flex without `safe-decode`: a dependency feature on hostile input, not a profile (see above).
- A browser engine: wasm runs under node's V8 only, through WASI.
- A sampling profile: I used the assembly survey above instead, which needs no timing off MERCURY.
- The XXH3 native number in #399 (3638 MB/s at the defaults) is ten times under what every native cell reads here (about 35,000). I rebuilt in a plain container with no cargo config and no `RUSTFLAGS`; I didn't find what the #399 build did differently, and its other rows also read slower, so I treat #399's native cells as history and don't compare across.

## The first pass (#399), kept as history

Six cells, one repetition each, 2026-12-14, `tools/baseline.sh profile CELL OUTDIR` driven by `tools/e26-turns.sh`. Raw files in `docs/bench/e26/`. Superseded by the matrix above.

| Cell | Job | Target | lto | codegen-units | opt-level | simd128 | Decode MB/s (plan-like-200k hot, lz4 / deflate) | XXH3 share of decode, % (lz4 / deflate) | Tessellate ms (cubic / degree7 / rational-cubic) | Verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| `default` | `pvec-e26-default` | native | off (release default) | 16 | 3 | n/a | 2246 / 409 | 36.1 / 3.9 | 2.05 / 9.92 / 2.56 | the reference |
| `fat` | `pvec-e26-fat` | native | fat | 16 | 3 | n/a | 2191 / 428 | 35.2 / 4.1 | 2.01 / 10.57 / 2.49 | lost: no gain, 6.5% slower on degree7 |
| `fat-cgu1` | `pvec-e26-fat-cgu1` | native | fat | 1 | 3 | n/a | 2203 / 435 | 35.5 / 4.1 | 2.01 / 11.98 / 2.78 | lost: no gain, 21% slower on degree7 |
| `fat-cgu1-opts` | `pvec-e26-fat-cgu1-opts` | native | fat | 1 | s | n/a | 1886 / 408 | 11.7 / 1.5 | 2.76 / 25.91 / 3.27 | lost: XXH3 2.7x faster, decode 16% slower, tessellate 35% to 161% slower |
| `wasm` | `pvec-e26-wasm` | wasm32-wasip1 | fat | 1 | s | off | 1024 / 284 | 10.6 / 1.7 | 3.54 / 22.94 / 3.77 | the wasm reference |
| `wasm-simd128` | `pvec-e26-wasm-simd128` | wasm32-wasip1 | fat | 1 | s | on | 1064 / 276 | 4.9 / 0.8 | 3.60 / 28.70 / 3.85 | lost: XXH3 2.3x faster, decode within 4%, degree7 25% slower |
