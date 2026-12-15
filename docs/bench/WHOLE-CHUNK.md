# The index gate after capability 31: whole-chunk record reads and a leaf payload without per-type tables (E3.4g, pvec#518)

I did the spike and nothing else. No registry entry, no block kind, no writer option, and no threshold in `crates/pvec-bench/src/layout_bench.rs` or `docs/bench/rules.toml` moved. Everything here is an exact count of ranges and bytes of the 200 recorded viewports, so no timing was taken. The spike is `spikes/whole-chunk` (its own workspace), it ran in a container on the MacBook (aarch64, rust 1.100.0, 2 CPU, 3 GB), and the counts do not depend on the host.

## What I tried

The candidates keep the reads that are not the hot payload exactly as the real reader makes them today: the open, the directory, and the records and arenas read in whole chunks (the per-viewport reads of `<entry>.plain.other.csv` from the real-reader run at `dffc703`, the last commit that reruns it). The only thing that changes is the hot payload:

* `hilbert`: one table per leaf, no per-type tables and no 4 KiB probes. A leaf holds the 32,768 hot entities in Hilbert order, mixed types, cut into runs of 4, 8, 16, 32, 64 or 128 KiB. A run is a 32 byte header, 8 bytes per entity and the entity bytes of the writer. The table is 8 bytes plus 56 bytes per run and is read exactly, once per touched leaf.
* `str`: the same, packed sort-tile-recursive.
* `whole`: no table at all, the leaf bounds only, and the whole leaf payload is read when a viewport touches the leaf.
* `shipped-model`: the shipped layout from the real blocks plus the same non-hot reads. It reproduces the real reader to the byte, and it is here so the other rows can be trusted.

Each point is judged the way `verdicts()` judges it, under the accounting of #517 (ADR 0005 addendum): never more ranges than the best alternative, never over 1.25 times its bytes, where every alternative is charged the shipped arm's open, directory, records and arenas (`docs/bench/index-accounting.csv`). "By more than the model error" means the candidate stays inside both limits after I add 3.9 percent to its ranges and 2.3 percent to its bytes. The candidates are also judged against alternatives merged at the same gap as the candidate (the `same_gap` columns).

Files: `whole-chunk-sweep.csv` (294 rows, losers included) and `whole-chunk-verdict.csv` (the count of entries passing at each of the 42 points).

## Verdict, by count

Points that pass both halves on all seven entries: 0
Points that pass both halves on all seven entries by more than the model error: 0

Of 42 points (`shipped-model` at 3 gaps, `whole` at 3 gaps, `hilbert` and `str` at 6 sizes and 3 gaps each), none passes both halves on all seven entries, against the alternatives at 64 KiB or at the same gap. The best points pass 6 of 7: `hilbert` at 4 KiB and at 8 KiB runs, gap 64 KiB. The one entry they miss is architectural-1e6, on ranges: 17.56 at both sizes against 12.46 for the best alternative, 1.41 times, which is far outside the 3.9 percent model error. On bytes they pass all seven.

`hilbert`, 4 KiB runs, gap 64 KiB:

| entry | ranges | best alternative ranges | bytes | best alternative bytes | bytes limit (1.25x) | hot bytes only | ranges half | bytes half |
|---|---|---|---|---|---|---|---|---|
| architectural-1e5 | 6.88 | 8.36 | 371,845 | 309,074 | 386,343 | 298,789 | pass | pass |
| architectural-1e6 | 17.56 | 12.46 | 1,834,948 | 1,499,887 | 1,874,859 | 1,575,867 | fail | pass |
| mep-1e5 | 8.82 | 9.56 | 757,904 | 682,305 | 852,881 | 553,822 | pass | pass |
| industrial-1e5 | 8.46 | 9.60 | 779,645 | 712,908 | 891,135 | 540,647 | pass | pass |
| huge-coordinate-1e5 | 8.66 | 9.46 | 1,194,910 | 1,229,667 | 1,537,084 | 498,089 | pass | pass |
| spline-heavy-1e5 | 9.02 | 12.20 | 2,167,147 | 2,912,613 | 3,640,766 | 190,843 | pass | pass |
| spline-heavy-1e6 | 22.78 | 26.04 | 8,438,302 | 13,519,964 | 16,899,956 | 808,648 | pass | pass |

`hilbert`, 8 KiB runs, gap 64 KiB:

| entry | ranges | best alternative ranges | bytes | best alternative bytes | bytes limit (1.25x) | hot bytes only | ranges half | bytes half |
|---|---|---|---|---|---|---|---|---|
| architectural-1e5 | 7.00 | 8.36 | 371,183 | 309,074 | 386,343 | 300,428 | pass | pass |
| architectural-1e6 | 17.56 | 12.46 | 1,826,431 | 1,499,887 | 1,874,859 | 1,565,452 | fail | pass |
| mep-1e5 | 8.60 | 9.56 | 776,336 | 682,305 | 852,881 | 557,265 | pass | pass |
| industrial-1e5 | 8.80 | 9.60 | 806,430 | 712,908 | 891,135 | 552,448 | pass | pass |
| huge-coordinate-1e5 | 8.56 | 9.46 | 1,191,038 | 1,229,667 | 1,537,084 | 494,013 | pass | pass |
| spline-heavy-1e5 | 9.04 | 12.20 | 2,162,344 | 2,912,613 | 3,640,766 | 187,147 | pass | pass |
| spline-heavy-1e6 | 22.62 | 26.04 | 8,431,056 | 13,519,964 | 16,899,956 | 804,996 | pass | pass |

The shipped layout under the same accounting, for comparison (ranges half, bytes half): 7 of 7 and 1 of 7.

| entry | ranges half | bytes half |
|---|---|---|
| architectural-1e5 | pass | fail |
| architectural-1e6 | pass | fail |
| mep-1e5 | pass | fail |
| industrial-1e5 | pass | fail |
| huge-coordinate-1e5 | pass | fail |
| spline-heavy-1e5 | pass | fail |
| spline-heavy-1e6 | pass | pass |

`whole` passes the ranges half on 7 of 7 and the bytes half on 1 of 7, so a whole leaf is too much payload. Larger runs trade bytes for ranges and lose both halves together: at 64 KiB and 128 KiB runs no gap passes bytes on more than 3 of 7. `str` passes the bytes half on at most 3 of 7 at gap 64 KiB and ranges on at most 5 of 7.

## What this says and does not say

* Dropping the per-type tables and probes and cutting small mixed runs is what moves the bytes half from 1 of 7 (shipped, #517 accounting) to 7 of 7 at 4 and 8 KiB, so the earlier fail was the layout and not the count.
* The ranges half then fails on one entry, architectural-1e6, where the shipped reads already sit at 6.94 ranges and the small runs scatter to 17.56. Wider gaps fix the ranges on that entry and cost the bytes on four entries, that one included.
* I did not decide ship or withdraw, and no timed turn was taken. A pass is what earns an ADR, a capability id (32, never 31) and a timed turn, and nothing passed. Whether the red for the ADR 0005 row is accepted as is, or another candidate is tried, is not decided here.

To rerun it from git: the inputs are the real-reader scratch files, which are too big to commit and come out the same on every run. Make them from `dffc703` with `git worktree add <tree> dffc703` and `<tree>/tools/leaf-gate-real.sh <host> <job> <inputs> architectural-1e5 architectural-1e6 mep-1e5 industrial-1e5 huge-coordinate-1e5 spline-heavy-1e5 spline-heavy-1e6`, then run `tools/whole-chunk-sweep.sh <host> <job> <inputs> <out>` from this tree. `the_shipped_model_row_is_the_real_reader_to_the_byte` fails if the inputs are not the ones these numbers came from.
