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
* Nothing passed, so there is no ADR, no capability id and no timed turn. The red for the ADR 0005 row is accepted for 0.2.0 with these numbers (ADR 0005, addendum of issue 518), the row stays NOT FROZEN, and the next layout is pvec#522.

To rerun it from git: the inputs are the real-reader scratch files, which are too big to commit and come out the same on every run. Make them from `dffc703` with `git worktree add <tree> dffc703` and `<tree>/tools/leaf-gate-real.sh <host> <job> <inputs> architectural-1e5 architectural-1e6 mep-1e5 industrial-1e5 huge-coordinate-1e5 spline-heavy-1e5 spline-heavy-1e6`, then run `tools/whole-chunk-sweep.sh <host> <job> <inputs> <out>` from this tree. `the_shipped_model_row_is_the_real_reader_to_the_byte` fails if the inputs are not the ones these numbers came from.


## The last spike (E3.4h, pvec#522): where the 17.56 ranges come from, and three ideas to cut them

I did the spike and nothing else: no registry entry, no block kind, no writer option, and no threshold in `crates/pvec-bench/src/layout_bench.rs` or `docs/bench/rules.toml` moved. Everything is an exact count of ranges and bytes over the same 200 viewports and the same non-hot reads as above, so there is no timing, and the counts do not depend on the host. The inputs are the real-reader scratch files made again from `dffc703`, and the sweep step of the recipe above gave both CSVs of #518 byte for byte again before I changed anything. The code is the same `spikes/whole-chunk` (subcommands `classes` and `last`), the rows are in `spikes/whole-chunk/results/`: `whole-chunk-classes.csv`, `last-spike-sweep.csv` (336 rows, losers included) and `last-spike-verdict.csv`.

### The per-class table, before any candidate

Mid-zoom viewports, hilbert layout with 8 KiB runs (the best point of #518), gap 64 KiB. A class is a read of the table of a touched leaf, a read of a touched run, or one of the non-hot reads (open, directory, records, arenas). "Without" is the merged range count with that class left out, "alone" is the count of that class by itself, so the difference of the first and the "without" column is what the class costs on top of the other two.

| entry | touched leaves | table reads | run reads | other reads | ranges | without tables | without runs | without other | tables alone | runs alone | other alone |
|---|---|---|---|---|---|---|---|---|---|---|---|
| architectural-1e5 | 1.74 | 1.74 | 22.94 | 3.62 | 7.00 | 5.64 | 3.50 | 5.44 | 1.74 | 3.84 | 2.00 |
| architectural-1e6 | 6.10 | 6.10 | 137.50 | 3.68 | 17.56 | 12.82 | 8.48 | 15.32 | 6.10 | 10.48 | 2.48 |
| mep-1e5 | 2.56 | 2.56 | 42.38 | 3.92 | 8.60 | 6.98 | 4.46 | 7.20 | 2.56 | 5.04 | 2.46 |
| industrial-1e5 | 2.64 | 2.64 | 43.34 | 3.92 | 8.80 | 7.06 | 4.54 | 7.68 | 2.64 | 5.40 | 2.54 |
| huge-coordinate-1e5 | 2.58 | 2.58 | 37.98 | 4.00 | 8.56 | 6.78 | 4.66 | 7.06 | 2.58 | 4.76 | 2.66 |
| spline-heavy-1e5 | 1.30 | 1.30 | 13.66 | 8.14 | 9.04 | 8.92 | 7.42 | 2.92 | 1.30 | 1.84 | 7.12 |
| spline-heavy-1e6 | 2.54 | 2.54 | 70.88 | 17.70 | 22.62 | 20.82 | 19.08 | 6.12 | 2.54 | 4.16 | 16.70 |

On architectural-1e6 the 17.56 ranges are 6.10 leaf tables (one per touched leaf, each a range of its own because the runs between them are far over the gap), 137.5 run reads that merge down to 10.48 ranges alone, and the 3.68 non-hot reads that merge to 2.48. Dropping the tables takes the total from 17.56 to 12.82, dropping the runs to 8.48, dropping the non-hot reads to 15.32. Per touched leaf the entry pays 2.88 ranges, against 1.74 touched leaves and 7.00 ranges on architectural-1e5.

### The candidates

Same accounting as above (#517), same judge as `verdicts()`, "by more than the model error" means after adding 3.9 percent to ranges and 2.3 percent to bytes. Each idea alone and together:

* `tables-one-read`: the tables of every leaf sit in one contiguous region at the start of the payload, so the tables of touched leaves merge at the gap instead of costing a range each.
* `runs-across-leaves`: the runs of all leaves are placed in one global Hilbert order of their centres, so runs of neighbouring leaves land next to each other and merge.
* `density-run-size`: the run size is picked per leaf from its hot bytes per unit of area, 8 KiB times the median density over the leaf's density, held between 4 and 16 KiB.

With the new placement and every idea off the reads are the #518 reads for all 200 viewports (the spike asserts it), and the shipped model and the #518 rows are repeated in the sweep as controls. 39 new points (13 candidates by 3 gaps, run sizes 4, 8 and 16 KiB where the size is not picked by density). architectural-1e6 at gap 64 KiB, the entry the gate lost on:

| candidate | run KiB | ranges | bytes | ranges half | bytes half |
|---|---|---|---|---|---|
| hilbert | 8 | 17.56 | 1,826,431 | fail | pass |
| tables-one-read | 8 | 13.94 | 1,839,479 | fail | pass |
| runs-across-leaves | 8 | 18.88 | 1,828,827 | fail | pass |
| tables-one-read+runs-across-leaves | 8 | 13.92 | 1,840,996 | fail | pass |
| density-run-size | 4 to 16 by density | 16.66 | 1,933,845 | fail | fail |
| tables-one-read+density-run-size | 4 to 16 by density | 12.94 | 1,948,264 | fail | fail |
| runs-across-leaves+density-run-size | 4 to 16 by density | 17.98 | 1,936,970 | fail | fail |
| tables-one-read+runs-across-leaves+density-run-size | 4 to 16 by density | 12.88 | 1,952,161 | fail | fail |

The best alternative on this entry reads 12.46 ranges and 1,499,887 bytes (limit 1,874,859).

## Verdict, by count

Points that pass both halves on all seven entries: 0
Points that pass both halves on all seven entries by more than the model error: 0

Of the 48 points in the sweep (39 new, 9 controls), none passes both halves on all seven entries, against the alternatives at 64 KiB or at the same gap. The best points pass 6 of 7 and they all miss on architectural-1e6 ranges: `tables-one-read` with 8 KiB runs at gap 64 KiB reads 13.94 ranges against 12.46 (1.12 times, down from 1.41 times at 17.56), and the same with runs placed across leaves reads 13.92. The three ideas together with density-picked runs get the ranges to 12.88 but cost 1,952,161 bytes against a limit of 1,874,859, so they trade the ranges miss for a bytes miss on the same entry. Placing runs across leaves alone is worse than the control (18.88 ranges), which I read as the loss of the adjacency of consecutive runs inside a leaf that the gap merge was already using (I did not isolate that). Wider gaps fix the ranges and break the bytes on three entries or more, as in #518.

## What this says and does not say

* The tables are worth 3.6 ranges on architectural-1e6 and they are not enough: even with every table read in one range the entry sits 1.48 ranges over the best alternative, and the 137.5 run reads are what is left.
* Nothing passed, so there is no ADR for a layout, no capability id and no timed turn. This is the last spike: no fourth layout spike follows from this issue.
* This is a written stop, and no fourth layout spike follows. The ADR 0005 addendum of issue 522 records it and settles nothing: the owner decides, in a later addendum, whether the red is accepted for v1, whether the gate should ask something else, or whether a layout is designed as a new capability. I did not change the gate or any threshold.
