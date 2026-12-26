# Release profile, autovectorisation and wasm simd128 (pvec#341)

This is the note a consumer builds PVec from, and the matrix behind it. A library doesn't pick its consumers' profile: `lto`, `codegen-units`, `opt-level` and `target-feature` belong to whoever builds the final binary. So what's here is a measured recommendation, not a setting. No `Cargo.toml` in this repository sets a profile, and nothing here changes that...

I set every cell through `CARGO_PROFILE_RELEASE_*`, `CARGO_PROFILE_BENCH_*` and `RUSTFLAGS` inside the build container only.

## How I measured

- **Rows.** The decode and checksum rows of the codec measurement (`p4_6_codec_measurement`: plan-like-200k hot blocks, LZ4 and deflate decode in MB/s, XXH3-64 in MB/s over the largest fixture, and the XXH3 share of LZ4 decode time), and the spline tessellation rows of `tess_spline` (10,000 control points, cubic, degree 7 and rational cubic, ms a call). The same two binaries #334 and #399 used, unchanged.
- **Builds off MERCURY.** `tools/e341-build.sh` builds every cell in a depot passenger, rustc 1.99.1: native aarch64-unknown-linux-gnu on the MacBook bus (passenger `01a2b069-10bc`), wasm32-wasip1 on MARS (passengers `01a2b07a` for opt-level 3 and s, simd128 off and on), plus `pvec-wasm` as a wasm32-unknown-unknown cdylib for the size column, plus a `wasm-opt` twin of each wasm cell (binaryen version_123, `-O3` for opt-level 3 cells and `-Oz` for s cells).
- **Timing on MERCURY only.** `tools/e341-turn.sh` takes one bench-queue turn, pushes the tree and the prebuilt artifacts into a volume, refuses to start unless MERCURY shows 0 reserved seats, and `tools/e341-measure.sh` runs the cells round-robin (three repetitions, the start cell rotated each repetition) in the depot-rust-arm64 image. Wasm runs under node 24.24.0 through `tools/wasi-run.mjs`. Every number below is the median of the three. Linux aarch64 in Colima on an Apple M1, one core busy at a time.
- **Quiet.** Each turn records the bus line every 20 seconds (`buses.samples`) and the in-container load every 10 seconds (`load.samples`). All five turns kept 0 reserved seats and io pressure at 0 to 1 percent from start to end, with load 0.83 to 1.98.
- **Reference and rule.** Native cells compare with the release defaults (`lto = false`, 16 codegen units, opt-level 3). Wasm cells compare with the same defaults for wasm32 (`wasm-ltofalse-cgu16-o3`), measured again inside every wasm turn as an anchor, and a cell is read against the anchor of its own turn (the four anchors are in their own table under the wasm table). A cell wins on the rule of `rules.toml`: at least 15 percent on the primary metric (LZ4 decode, the writer's default codec) and no other row more than 5 percent worse. The same file sets `resolve = 3.0`: a line only counts where it is at least three times the spread of the same build measured twice. My A/A here is the anchor across the four wasm turns: LZ4 decode moves 2.15 percent between turns, so the 15 percent line is armed (it needs 5 percent or less), and so is the 5 percent line on XXH3 (1.51 percent, it needs 1.7 or less). The 5 percent line isn't armed on deflate (2.55 percent) or on the three tessellation rows, which drift 7.6 to 12.5 percent between turns. That changes no verdict, since every cell that lost already misses the 15 percent LZ4 gain, but it means a tessellation regression under about 25 percent wouldn't show up reliably here...
- **Repetitions.** The table shows the three LZ4 decode readings of each cell and their spread (max minus min over the median). Over every cell and row the median spread is 2.2 percent, and LZ4's is under 5 percent in 49 of the 57 cells, anchors included. The `pvec-e341-wasm-o3-simd-b` turn is noisier even with the bus quiet the whole time: `wasm-ltofalse-cgu16-o3-simd` read 1327 / 2389 / 2198 MB/s on LZ4 and 24319 / 26577 / 19873 on XXH3, `wasm-ltothin-cgu16-o3-simd` 11.38 / 26.26 / 11.18 ms on degree 7. The outliers are about 2x off, which looks like a single thread landing on an efficiency core, though that's a guess. So the cells close to the line are limited by noise, see the findings below.

The raw rows are in [`profiles.csv`](profiles.csv) (one line per cell, repetition, row and metric, with the turn) and per turn under [`e341/`](e341/), next to each cell's `cell.kv` (profile, rustc, the target features the compiler turned on, sizes) and `deps.txt`.

## Native, linux aarch64

Job `pvec-e341-native-3`, 2026-12-26 04:17Z to 04:28Z. Decode columns are LZ4 / deflate / XXH3 in MB/s (higher is better), tessellate is cubic / degree7 / rational cubic in ms (lower is better).

| Cell | Job | lto | codegen-units | opt-level | Decode MB/s (lz4 / deflate / XXH3) | XXH3 share of lz4 decode, % | Tessellate ms (cubic / degree7 / rational) | LZ4 decode reps, MB/s (spread %) | Verdict |
|---|---|---|---|---|---|---|---|---|---|
| `native-ltofalse-cgu16-o3` | `pvec-e341-native-3` | false | 16 | 3 | 2968 / 409 / 35411 | 6.1 | 1.27 / 9.50 / 1.74 | 2968 / 2972 / 2933 (1.3) | the reference |
| `native-ltothin-cgu16-o3` | `pvec-e341-native-3` | thin | 16 | 3 | 2945 / 409 / 35340 | 5.8 | 1.29 / 9.58 / 1.75 | 2963 / 2945 / 2897 (2.2) | lost: lz4 decode -1%, worst row cubic -2% |
| `native-ltofat-cgu16-o3` | `pvec-e341-native-3` | fat | 16 | 3 | 2965 / 435 / 35430 | 5.8 | 1.26 / 10.63 / 1.73 | 2935 / 2965 / 2983 (1.6) | lost: lz4 decode -0%, worst row degree7 -11% |
| `native-ltofalse-cgu1-o3` | `pvec-e341-native-3` | false | 1 | 3 | 2973 / 405 / 35058 | 5.8 | 1.24 / 11.59 / 1.78 | 2974 / 2973 / 2938 (1.2) | lost: lz4 decode +0%, worst row degree7 -18% |
| `native-ltothin-cgu1-o3` | `pvec-e341-native-3` | thin | 1 | 3 | 2984 / 409 / 35488 | 6.1 | 1.23 / 11.22 / 1.73 | 2984 / 2960 / 2992 (1.1) | lost: lz4 decode +1%, worst row degree7 -15% |
| `native-ltofat-cgu1-o3` | `pvec-e341-native-3` | fat | 1 | 3 | 2985 / 434 / 35350 | 6.0 | 1.23 / 11.35 / 1.75 | 2993 / 2944 / 2985 (1.6) | lost: lz4 decode +1%, worst row degree7 -16% |

No native cell beats the defaults. Fat LTO buys about 6 percent on deflate decode and costs 11 percent on degree 7 tessellation; one codegen unit costs 15 to 18 percent on degree 7 whatever the LTO. LZ4 decode and XXH3 don't move outside 1 percent in any cell.

## Wasm, wasm32-wasip1 under node

Jobs `pvec-e341-wasm-o3-b` (05:54Z to 06:20Z), `pvec-e341-wasm-o3-simd-b` (06:20Z to 06:48Z), `pvec-e341-wasm-os-b` (06:48Z to 07:18Z) and `pvec-e341-wasm-os-simd` (04:51Z to 05:18Z), all on 2026-12-26. The size column is the `pvec-wasm` cdylib built with the same profile, after `wasm-opt` in the `wasm-opt` cells: bytes / gzip -9 bytes (`pvec_wasm_bytes` and `pvec_wasm_gz_bytes` in each `cell.kv`).

| Cell | Job | lto | codegen-units | opt-level | simd128 | wasm-opt | Decode MB/s (lz4 / deflate / XXH3) | XXH3 share of lz4 decode, % | Tessellate ms (cubic / degree7 / rational) | pvec-wasm bytes (built / gz) | LZ4 decode reps, MB/s (spread %) | Verdict |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `wasm-ltofalse-cgu1-o3` | `pvec-e341-wasm-o3-b` | false | 1 | 3 | off | none | 2162 / 274 / 16718 | 8.9 | 2.39 / 11.02 / 2.60 | 843446 / 288678 | 2167 / 2125 / 2162 (1.9) | lost: lz4 decode +5%, worst row deflate -1% |
| `wasm-ltofalse-cgu1-o3-wopt` | `pvec-e341-wasm-o3-b` | false | 1 | 3 | off | -O3 | 2045 / 279 / 16635 | 8.4 | 2.30 / 10.74 / 2.45 | 666455 / 265809 | 2093 / 1958 / 2045 (6.6) | lost: lz4 decode -0%, worst row lz4 -0% |
| `wasm-ltofalse-cgu16-o3` | `pvec-e341-wasm-o3-b` | false | 16 | 3 | off | none | 2052 / 277 / 16460 | 8.4 | 2.72 / 11.72 / 2.88 | 902293 / 298477 | 2065 / 2052 / 2020 (2.2) | the reference, and the anchor of this turn |
| `wasm-ltofalse-cgu16-o3-wopt` | `pvec-e341-wasm-o3-b` | false | 16 | 3 | off | -O3 | 2042 / 281 / 16483 | 8.3 | 2.81 / 11.93 / 2.98 | 687557 / 274427 | 2042 / 2045 / 2041 (0.2) | lost: lz4 decode -0%, worst row rational -3% |
| `wasm-ltofat-cgu1-o3` | `pvec-e341-wasm-o3-b` | fat | 1 | 3 | off | none | 2243 / 299 / 14526 | 9.9 | 2.46 / 11.00 / 2.57 | 841587 / 288479 | 2219 / 2253 / 2243 (1.5) | lost: lz4 decode +9%, worst row xxh3 -12% |
| `wasm-ltofat-cgu1-o3-wopt` | `pvec-e341-wasm-o3-b` | fat | 1 | 3 | off | -O3 | 2144 / 295 / 14612 | 9.4 | 2.36 / 10.66 / 2.52 | 664966 / 265349 | 2150 / 2092 / 2144 (2.7) | lost: lz4 decode +4%, worst row xxh3 -11% |
| `wasm-ltofat-cgu16-o3` | `pvec-e341-wasm-o3-b` | fat | 16 | 3 | off | none | 2035 / 300 / 14693 | 9.2 | 2.38 / 11.77 / 2.57 | 902963 / 298719 | 2035 / 2044 / 2010 (1.7) | lost: lz4 decode -1%, worst row xxh3 -11% |
| `wasm-ltofat-cgu16-o3-wopt` | `pvec-e341-wasm-o3-b` | fat | 16 | 3 | off | -O3 | 2025 / 299 / 14884 | 9.1 | 2.42 / 11.29 / 2.54 | 687557 / 274420 | 1988 / 2084 / 2025 (4.7) | lost: lz4 decode -1%, worst row xxh3 -10% |
| `wasm-ltothin-cgu1-o3` | `pvec-e341-wasm-o3-b` | thin | 1 | 3 | off | none | 2026 / 276 / 14405 | 8.9 | 2.30 / 10.44 / 2.45 | 842281 / 288543 | 2092 / 2026 / 1897 (9.6) | lost: lz4 decode -1%, worst row xxh3 -12% |
| `wasm-ltothin-cgu1-o3-wopt` | `pvec-e341-wasm-o3-b` | thin | 1 | 3 | off | -O3 | 2095 / 279 / 14542 | 9.2 | 2.32 / 10.32 / 2.50 | 664966 / 265442 | 2095 / 2128 / 2044 (4.0) | lost: lz4 decode +2%, worst row xxh3 -12% |
| `wasm-ltothin-cgu16-o3` | `pvec-e341-wasm-o3-b` | thin | 16 | 3 | off | none | 2043 / 278 / 14601 | 9.0 | 2.89 / 11.74 / 3.04 | 902980 / 298711 | 2082 / 2040 / 2043 (2.1) | lost: lz4 decode -0%, worst row xxh3 -11% |
| `wasm-ltothin-cgu16-o3-wopt` | `pvec-e341-wasm-o3-b` | thin | 16 | 3 | off | -O3 | 2036 / 274 / 14505 | 9.1 | 2.85 / 11.70 / 2.95 | 687557 / 274421 | 2039 / 2036 / 1906 (6.5) | lost: lz4 decode -1%, worst row xxh3 -12% |
| `wasm-ltofalse-cgu1-o3-simd` | `pvec-e341-wasm-o3-simd-b` | false | 1 | 3 | on | none | 2305 / 277 / 25703 | 6.8 | 2.29 / 9.83 / 2.51 | 824881 / 284516 | 2305 / 2338 / 2276 (2.7) | lost: lz4 decode +13%, worst row deflate +0% |
| `wasm-ltofalse-cgu1-o3-simd-wopt` | `pvec-e341-wasm-o3-simd-b` | false | 1 | 3 | on | -O3 | 2484 / 276 / 26102 | 6.7 | 2.13 / 9.69 / 2.33 | 650644 / 261172 | 2489 / 2484 / 2387 (4.1) | won: lz4 decode +22%, worst row deflate -0% |
| `wasm-ltofalse-cgu16-o3-simd` | `pvec-e341-wasm-o3-simd-b` | false | 16 | 3 | on | none | 2198 / 275 / 24319 | 5.9 | 2.67 / 11.40 / 2.92 | 883327 / 293677 | 1327 / 2389 / 2198 (48.3) | lost: lz4 decode +8%, worst row deflate -1% |
| `wasm-ltofalse-cgu16-o3-simd-wopt` | `pvec-e341-wasm-o3-simd-b` | false | 16 | 3 | on | -O3 | 2418 / 283 / 25569 | 6.4 | 2.70 / 11.59 / 2.82 | 669767 / 267903 | 2439 / 2418 / 2246 (8.0) | won: lz4 decode +18%, worst row deflate +2% |
| `wasm-ltofat-cgu1-o3-simd` | `pvec-e341-wasm-o3-simd-b` | fat | 1 | 3 | on | none | 2338 / 301 / 26499 | 7.0 | 2.27 / 9.78 / 2.43 | 823086 / 284184 | 2348 / 2338 / 2321 (1.2) | lost: lz4 decode +14%, worst row deflate +9% |
| `wasm-ltofat-cgu1-o3-simd-wopt` | `pvec-e341-wasm-o3-simd-b` | fat | 1 | 3 | on | -O3 | 2446 / 293 / 25151 | 6.5 | 2.35 / 9.65 / 2.47 | 649163 / 260576 | 2451 / 2445 / 2446 (0.2) | won: lz4 decode +20%, worst row deflate +6% |
| `wasm-ltofat-cgu16-o3-simd` | `pvec-e341-wasm-o3-simd-b` | fat | 16 | 3 | on | none | 2405 / 299 / 26577 | 7.9 | 2.29 / 11.01 / 2.44 | 883983 / 293836 | 2425 / 2347 / 2405 (3.2) | won: lz4 decode +18%, worst row deflate +8% |
| `wasm-ltofat-cgu16-o3-simd-wopt` | `pvec-e341-wasm-o3-simd-b` | fat | 16 | 3 | on | -O3 | 2392 / 298 / 26206 | 6.4 | 2.37 / 10.58 / 2.48 | 669767 / 267879 | 2392 / 2357 / 2406 (2.0) | won: lz4 decode +17%, worst row deflate +8% |
| `wasm-ltothin-cgu1-o3-simd` | `pvec-e341-wasm-o3-simd-b` | thin | 1 | 3 | on | none | 2419 / 277 / 26476 | 6.4 | 2.29 / 9.54 / 2.43 | 823780 / 284180 | 2419 / 2415 / 2425 (0.4) | won: lz4 decode +18%, worst row deflate +0% |
| `wasm-ltothin-cgu1-o3-simd-wopt` | `pvec-e341-wasm-o3-simd-b` | thin | 1 | 3 | on | -O3 | 2408 / 278 / 25941 | 6.8 | 2.31 / 9.66 / 2.44 | 649163 / 260593 | 2408 / 2476 / 2370 (4.4) | won: lz4 decode +18%, worst row deflate +0% |
| `wasm-ltothin-cgu16-o3-simd` | `pvec-e341-wasm-o3-simd-b` | thin | 16 | 3 | on | none | 2375 / 277 / 26374 | 6.6 | 2.66 / 11.38 / 2.84 | 883985 / 293834 | 2315 / 2375 / 2418 (4.3) | won: lz4 decode +16%, worst row deflate +0% |
| `wasm-ltothin-cgu16-o3-simd-wopt` | `pvec-e341-wasm-o3-simd-b` | thin | 16 | 3 | on | -O3 | 2455 / 284 / 25952 | 7.0 | 2.81 / 11.56 / 2.94 | 669767 / 267883 | 2429 / 2455 / 2455 (1.1) | won: lz4 decode +20%, worst row cubic -1% |
| `wasm-ltofalse-cgu1-os` | `pvec-e341-wasm-os-b` | false | 1 | s | off | none | 242 / 209 / 5804 | 2.5 | 5.02 / 48.70 / 6.24 | 956509 / 285741 | 222 / 248 / 242 (10.7) | lost: lz4 decode -88%, worst row lz4 -88% |
| `wasm-ltofalse-cgu1-os-wopt` | `pvec-e341-wasm-os-b` | false | 1 | s | off | -Oz | 267 / 226 / 5696 | 3.1 | 4.75 / 43.77 / 4.88 | 583402 / 243064 | 262 / 267 / 268 (2.2) | lost: lz4 decode -87%, worst row lz4 -87% |
| `wasm-ltofalse-cgu16-os` | `pvec-e341-wasm-os-b` | false | 16 | s | off | none | 244 / 218 / 5892 | 2.6 | 4.83 / 49.23 / 5.18 | 960526 / 285078 | 246 / 244 / 235 (4.5) | lost: lz4 decode -88%, worst row lz4 -88% |
| `wasm-ltofalse-cgu16-os-wopt` | `pvec-e341-wasm-os-b` | false | 16 | s | off | -Oz | 252 / 226 / 5724 | 2.8 | 4.45 / 43.98 / 4.73 | 586492 / 243177 | 264 / 252 / 249 (6.0) | lost: lz4 decode -88%, worst row lz4 -88% |
| `wasm-ltofat-cgu1-os` | `pvec-e341-wasm-os-b` | fat | 1 | s | off | none | 1034 / 293 / 5912 | 10.6 | 3.30 / 22.92 / 3.57 | 952744 / 285263 | 1034 / 1037 / 980 (5.5) | lost: lz4 decode -50%, worst row xxh3 -64% |
| `wasm-ltofat-cgu1-os-wopt` | `pvec-e341-wasm-os-b` | fat | 1 | s | off | -Oz | 1089 / 286 / 5667 | 11.3 | 3.18 / 22.88 / 3.66 | 583343 / 243605 | 1068 / 1090 / 1089 (2.0) | lost: lz4 decode -47%, worst row xxh3 -65% |
| `wasm-ltofat-cgu16-os` | `pvec-e341-wasm-os-b` | fat | 16 | s | off | none | 1024 / 290 / 5813 | 10.9 | 3.19 / 22.64 / 3.64 | 961517 / 285094 | 1017 / 1024 / 1024 (0.7) | lost: lz4 decode -50%, worst row xxh3 -64% |
| `wasm-ltofat-cgu16-os-wopt` | `pvec-e341-wasm-os-b` | fat | 16 | s | off | -Oz | 1079 / 286 / 5775 | 11.4 | 3.27 / 23.11 / 3.42 | 587106 / 243180 | 1039 / 1089 / 1079 (4.6) | lost: lz4 decode -47%, worst row xxh3 -64% |
| `wasm-ltothin-cgu1-os` | `pvec-e341-wasm-os-b` | thin | 1 | s | off | none | 1170 / 217 / 5767 | 12.6 | 4.27 / 48.28 / 4.49 | 954819 / 285504 | 1149 / 1195 / 1170 (3.9) | lost: lz4 decode -43%, worst row degree7 -76% |
| `wasm-ltothin-cgu1-os-wopt` | `pvec-e341-wasm-os-b` | thin | 1 | s | off | -Oz | 1079 / 225 / 5754 | 11.4 | 3.96 / 44.91 / 4.29 | 583347 / 243600 | 1072 / 1079 / 1092 (1.9) | lost: lz4 decode -47%, worst row degree7 -74% |
| `wasm-ltothin-cgu16-os` | `pvec-e341-wasm-os-b` | thin | 16 | s | off | none | 1196 / 216 / 5888 | 13.0 | 4.16 / 47.77 / 4.48 | 961921 / 285212 | 1196 / 1196 / 1185 (0.9) | lost: lz4 decode -42%, worst row degree7 -75% |
| `wasm-ltothin-cgu16-os-wopt` | `pvec-e341-wasm-os-b` | thin | 16 | s | off | -Oz | 1078 / 228 / 5767 | 11.8 | 3.93 / 53.53 / 4.27 | 587106 / 243188 | 1102 / 1078 / 1074 (2.6) | lost: lz4 decode -47%, worst row degree7 -78% |
| `wasm-ltofalse-cgu1-os-simd` | `pvec-e341-wasm-os-simd` | false | 1 | s | on | none | 249 / 219 / 13608 | 1.2 | 4.41 / 44.83 / 4.87 | 949269 / 283549 | 248 / 249 / 249 (0.4) | lost: lz4 decode -88%, worst row lz4 -88% |
| `wasm-ltofalse-cgu1-os-simd-wopt` | `pvec-e341-wasm-os-simd` | false | 1 | s | on | -Oz | 268 / 229 / 13586 | 1.2 | 4.18 / 39.15 / 4.50 | 576314 / 239506 | 268 / 268 / 268 (0.0) | lost: lz4 decode -87%, worst row lz4 -87% |
| `wasm-ltofalse-cgu16-os-simd` | `pvec-e341-wasm-os-simd` | false | 16 | s | on | none | 250 / 220 / 13597 | 1.2 | 4.43 / 45.14 / 4.84 | 953482 / 282906 | 249 / 250 / 250 (0.4) | lost: lz4 decode -88%, worst row lz4 -88% |
| `wasm-ltofalse-cgu16-os-simd-wopt` | `pvec-e341-wasm-os-simd` | false | 16 | s | on | -Oz | 265 / 228 / 13633 | 1.2 | 4.15 / 39.26 / 4.48 | 579525 / 240134 | 264 / 265 / 267 (1.1) | lost: lz4 decode -87%, worst row lz4 -87% |
| `wasm-ltofat-cgu1-os-simd` | `pvec-e341-wasm-os-simd` | fat | 1 | s | on | none | 1073 / 297 / 13610 | 5.0 | 2.97 / 20.35 / 3.23 | 945504 / 283146 | 1070 / 1076 / 1073 (0.6) | lost: lz4 decode -49%, worst row lz4 -49% |
| `wasm-ltofat-cgu1-os-simd-wopt` | `pvec-e341-wasm-os-simd` | fat | 1 | s | on | -Oz | 1126 / 293 / 13601 | 5.2 | 3.02 / 20.63 / 3.27 | 576251 / 240283 | 1126 / 1127 / 1124 (0.3) | lost: lz4 decode -46%, worst row lz4 -46% |
| `wasm-ltofat-cgu16-os-simd` | `pvec-e341-wasm-os-simd` | fat | 16 | s | on | none | 1073 / 296 / 13650 | 5.0 | 2.98 / 20.24 / 3.22 | 954470 / 283019 | 1078 / 1073 / 1072 (0.6) | lost: lz4 decode -49%, worst row lz4 -49% |
| `wasm-ltofat-cgu16-os-simd-wopt` | `pvec-e341-wasm-os-simd` | fat | 16 | s | on | -Oz | 1128 / 291 / 13595 | 5.3 | 2.99 / 20.37 / 3.23 | 580139 / 240233 | 1128 / 1119 / 1141 (2.0) | lost: lz4 decode -46%, worst row lz4 -46% |
| `wasm-ltothin-cgu1-os-simd` | `pvec-e341-wasm-os-simd` | thin | 1 | s | on | none | 1259 / 222 / 8063 | 9.0 | 3.97 / 44.60 / 4.26 | 947579 / 283226 | 1242 / 1259 / 1265 (1.8) | lost: lz4 decode -40%, worst row degree7 -74% |
| `wasm-ltothin-cgu1-os-simd-wopt` | `pvec-e341-wasm-os-simd` | thin | 1 | s | on | -Oz | 1136 / 233 / 7991 | 8.2 | 3.72 / 38.59 / 3.97 | 576255 / 240281 | 1134 / 1152 / 1136 (1.6) | lost: lz4 decode -46%, worst row degree7 -70% |
| `wasm-ltothin-cgu16-os-simd` | `pvec-e341-wasm-os-simd` | thin | 16 | s | on | none | 1248 / 218 / 13624 | 5.8 | 3.99 / 44.28 / 4.24 | 954891 / 283125 | 1249 / 1248 / 1226 (1.8) | lost: lz4 decode -40%, worst row degree7 -74% |
| `wasm-ltothin-cgu16-os-simd-wopt` | `pvec-e341-wasm-os-simd` | thin | 16 | s | on | -Oz | 1138 / 232 / 13643 | 5.3 | 3.67 / 38.27 / 3.98 | 580139 / 240242 | 1138 / 1122 / 1140 (1.6) | lost: lz4 decode -45%, worst row degree7 -70% |

The anchor, `wasm-ltofalse-cgu16-o3` built once and measured in every wasm turn, is the reference each cell above is read against:

| Turn | Decode MB/s (lz4 / deflate / XXH3) | Tessellate ms (cubic / degree7 / rational) | LZ4 decode reps, MB/s (spread %) |
|---|---|---|---|
| `pvec-e341-wasm-o3-b` | 2052 / 277 / 16460 | 2.72 / 11.72 / 2.88 | 2065 / 2052 / 2020 (2.2) |
| `pvec-e341-wasm-o3-simd-b` | 2044 / 277 / 16250 | 2.77 / 12.56 / 2.91 | 2043 / 2044 / 2046 (0.1) |
| `pvec-e341-wasm-os-b` | 2051 / 274 / 16257 | 3.06 / 11.80 / 3.10 | 2051 / 2051 / 2036 (0.7) |
| `pvec-e341-wasm-os-simd` | 2088 / 281 / 16495 | 2.73 / 11.54 / 2.88 | 2082 / 2088 / 2090 (0.4) |
| drift between turns (max over min) | 2.2 / 2.6 / 1.5 % | 12.5 / 8.8 / 7.6 % | |

What the 48 cells say:

- **simd128 does most of the work, and wasm-opt carries it over the line.** With `+simd128` at opt-level 3, XXH3 goes from about 16,300 to about 26,000 MB/s (50 to 64 percent, the dependency's own simd128 path, see below), LZ4 decode gains 7.5 to 21.5 percent, degree 7 tessellation 8 to 32 percent, and no row gets more than 1.5 percent worse. But simd128 alone at the release defaults (`wasm-ltofalse-cgu16-o3-simd`) reads +7.5 percent on LZ4 and lost. At `lto = false` it's `wasm-opt -O3` on top that makes the win: +7.5 to +18.3 percent at 16 codegen units, +12.8 to +21.5 at one, and both cells go from lost to won. With thin or fat LTO, simd128 wins on its own in 3 of 4 cells. 9 of the 12 simd128 cells at opt-level 3 meet the rule.
- **The near misses and the order of the winners are noise.** The three simd128 cells that lost (`wasm-ltofalse-cgu16-o3-simd` +7.5 percent, `wasm-ltofalse-cgu1-o3-simd` +12.8, `wasm-ltofat-cgu1-o3-simd` +14.4) are faster everywhere and just under the 15 percent line, and they come from the noisiest turn: the first one's LZ4 reps are 1327 / 2389 / 2198, and a 2389 median would have been +16.9 percent and a win. The nine winners span +16.2 to +21.5 percent on LZ4, which is narrower than that, so I don't rank them. What holds is simd128 at opt-level 3, plus `wasm-opt -O3` when LTO is off.
- **opt-level s loses badly on speed.** At `lto = false` LZ4 decode drops from about 2050 to about 245 MB/s (8x slower), XXH3 from 16,300 to 5,800, degree 7 tessellation from 11.7 to 49 ms. Fat LTO pulls LZ4 back to about 1030 MB/s, still half the reference. That's the recipe #399 recommended for wasm (its `wasm` cell: fat LTO, one codegen unit, opt-level s), and it reads the same here (1034 MB/s against #399's 1024); #399 just never had an opt-level 3 cell next to it.
- **LTO and codegen units barely matter on wasm.** Without simd128, fat LTO with one codegen unit is the best LZ4 cell (+9 percent) but it costs 12 percent on XXH3, so it lost; thin and fat LTO cost 9.6 to 12.5 percent on XXH3 in every cell without simd128.
- **wasm-opt on size, and on speed without simd128.** Without simd128, `-O3` moves LZ4 decode between 5 percent slower and 3 percent faster, nothing to choose it for. On size it takes `pvec-wasm` from 902293 to 687557 bytes, and 298477 down to 274427 gzipped.
- **Smallest module.** opt-level s with `wasm-opt -Oz` is the smallest. The fewest bytes is `wasm-ltofat-cgu1-os-simd-wopt` at 576251 (240283 gzipped), the fewest gzipped bytes `wasm-ltofalse-cgu1-os-simd-wopt` at 239506 (576314 raw), 20 percent under the reference's 298477. The fat LTO one costs half the LZ4 decode speed and the `lto = false` one nearly 90 percent, so they're only for a consumer that ships bytes and decodes little.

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
- wasm without simd128: every cell (the best LZ4 gain is +9 percent; LTO costs 9.6 to 12.5 percent on XXH3).
- wasm at opt-level s: every cell, simd128 or not (LZ4 decode 1.7x to 8.5x slower, tessellation 1.04x to 4.5x slower), including the smallest module.
- wasm with simd128 at opt-level 3: `wasm-ltofalse-cgu16-o3-simd`, `wasm-ltofalse-cgu1-o3-simd` and `wasm-ltofat-cgu1-o3-simd` (7.5 to 14.4 percent on LZ4, under the line and inside the noise, nothing worse).

## Build PVec like this: native

Use the release defaults. Don't set `lto`, `codegen-units` or `opt-level` for PVec: no cell beat the defaults, and one codegen unit makes degree 7 tessellation 15 to 18 percent slower. If your binary already uses `lto = "fat"` for its own reasons, PVec doesn't mind much (deflate decode 6 percent faster, degree 7 tessellation 11 percent slower, the rest equal). Nothing to add to `RUSTFLAGS`: XXH3 takes its NEON path on every aarch64 build.

## Build PVec like this: wasm

Keep opt-level 3, turn on simd128, and run `wasm-opt -O3` on the result, with the same feature flags the harness passed:

```
CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 RUSTFLAGS="-C target-feature=+simd128" cargo build --release --target wasm32-unknown-unknown
wasm-opt -O3 --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals --enable-multivalue --enable-reference-types --enable-simd pvec_wasm.wasm -o pvec_wasm.wasm
```

That's `wasm-ltofalse-cgu1-o3-simd-wopt`, the best cell. Against the anchor of its own turn it decodes LZ4 21.5 percent faster, XXH3 60.6 percent faster, and tessellates 30.0 / 29.6 / 25.0 percent faster (cubic / degree 7 / rational), and the module is 28 percent smaller (650644 bytes) and 12.5 percent smaller gzipped (261172). The codegen units and LTO are secondary, and the nine winners are too close to rank: the 16 codegen unit twin `wasm-ltofalse-cgu16-o3-simd-wopt` also wins (+18.3 percent on LZ4). Keep `wasm-opt -O3` in the recipe though: at the default `lto = false` it's what takes simd128 from +7.5 to +18.3 percent. simd128 needs a runtime with fixed-width SIMD (every current browser engine and node 16.4 or later). For a runtime without it, build two modules, or drop the `RUSTFLAGS` line and `--enable-simd` and keep the rest; the release defaults are then as good as anything I measured.

Don't use `opt-level = "s"` or `"z"` for PVec on wasm unless size is all you care about: it makes LZ4 decode 1.7x to 8.5x slower and tessellation up to 4.5x slower. If it is, opt-level s with `wasm-opt -Oz` gives the smallest module (239506 bytes gzipped, 576314 raw). This replaces the wasm paragraph of #399, which recommended opt-level s on one repetition.

## What did not run

- PGO and intrinsics: cut by the issue.
- x86_64: there's no amd64 benchmark host, and timings run on MERCURY only. Every number here is arm64.
- Native opt-level s: not in this issue's matrix; #399's `fat-cgu1-opts` row below is the only one.
- lz4_flex without `safe-decode`: a dependency feature on hostile input, not a profile (see above).
- A browser engine: wasm runs under node's V8 only, through WASI.
- More repetitions of the noisy `pvec-e341-wasm-o3-simd-b` turn. Settling the near misses would take them; the recipe doesn't depend on it, so I didn't queue more turns.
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
