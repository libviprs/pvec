# Leaf sub-blocks: the sweep for a point that passes both gates (E3.4d, pvec#488)

I went looking for a `leaf_subblock_bytes` point that passes both halves of `index-vs-best-alternative` on all seven entries (ranges never above the best alternative, bytes never above 1.25x its bytes). There is none. This document holds the reconciliation, the sweep, and why a timed turn is not owed.

## Reconciling the byte model with the reader

ADR 0024 says 99,851,628 bytes for the 200 viewports of architectural-1e5 under option A. The rejudging reader measured 356,510,472. Three things sit between them, and the table adds them back one at a time (rows in `docs/bench/leaf-point-reconcile.csv` and `docs/bench/leaf-point-sweep.csv`, counts only, exact, run on MARS linux-x86_64).

| step | architectural-1e5 | architectural-1e6 |
|---|---|---|
| ADR 0024 model, A at 64 KiB (deflate 6, payload only, entities in global Hilbert order) | 99,851,628 | 506,302,797 |
| same files on the real reader, deflate 6, sub-block bytes read | 108,421,877 | 499,637,673 |
| plus everything else the plan reads (directory, whole blocks, tables, advanced chunks) | 126,784,647 | 578,219,251 |
| plus the bytes of gaps up to 64 KiB that merging reads through | 143,845,764 | 623,932,286 |
| same, written with no codec (what the gate compares, against raw alternatives) | 356,510,472 | 1,607,440,560 |

So the model was not wrong about the payload (within 9% and 1.3%), it priced a different thing: the codec (2.5x), the non-payload blocks (about 14% of the reads), and the merge gap (12% and 7%). The last row reproduces the LEAF-REJUDGE number to the byte. The entity order inside a leaf is not the cause: at the ADR point (64 KiB, gap 64) the id order and the Hilbert order read 926,216 and 926,084 bytes on architectural-1e5.

## The sweep

Sub-block target 16, 32, 64 and 128 KiB, merge gap 64, 128 and 256 KiB, and three packing orders: as written today (entity id, which on the corpus follows the Hilbert order of the generator), Hilbert order of the centres, and vertical slabs then y (the packing a packed R-tree leaf gets). 36 points on each of the seven entries, losers included, mid-zoom ranges and bytes, no codec. For each entry the table gives the best alternative (ranges / bytes), the point with the fewest bytes, and the point with the fewest ranges.

| entry | best alternative | fewest bytes (ranges / bytes) | fewest ranges (ranges / bytes) |
|---|---|---|---|
| architectural-1e5 | 4.74 / 234,020 | hilbert sub16 gap64: 9.3 / 589,649 (2.52x) | hilbert sub128 gap256: 3.4 / 1,928,830 |
| mep-1e5 | 5.64 / 450,653 | hilbert sub16 gap64: 12.34 / 958,088 (2.13x) | id sub128 gap256: 5.1 / 2,352,202 |
| industrial-1e5 | 5.68 / 451,958 | hilbert sub16 gap64: 13.36 / 1,017,561 (2.25x) | id sub128 gap256: 4.64 / 2,470,197 |
| huge-coordinate-1e5 | 5.46 / 531,023 | hilbert sub16 gap64: 14.36 / 1,304,272 (2.46x) | id sub128 gap256: 6.62 / 2,913,388 |
| spline-heavy-1e5 | 4.06 / 933,592 | hilbert sub16 gap64: 11.2 / 1,779,847 (1.91x) | str sub128 gap256: 5.3 / 3,616,820 |
| architectural-1e6 | 8.78 / 1,223,623 | hilbert sub16 gap64: 20.98 / 1,985,865 (1.62x) | id sub128 gap256: 9.74 / 3,599,864 |
| spline-heavy-1e6 | 8.34 / 5,887,375 | hilbert sub16 gap64: 22.74 / 7,049,031 (1.20x) | str sub128 gap256: 10.2 / 11,804,901 |

Read it row by row: the byte half is met on one entry only (spline-heavy-1e6, by Hilbert packing at 16 and 32 KiB with gap 64), and those points make 2.6 to 2.7 times the ranges. The ranges half is met on three entries only (architectural-1e5, mep-1e5, industrial-1e5), at 3.5 to 6.6 times the bytes allowed. A smaller sub-block buys bytes with ranges, a wider gap buys ranges with bytes, and the packing order does not move either enough to matter. The two halves do not meet because the best alternatives are tight records of the payload alone, with no table, no checksum and no leaf bounds to test against, while a sub-block is read whole when its (loose) bounds touch the window.

## Timed turn

Bytes and ranges are exact counts, the same on every host, and no point passes on them. A timed re-judging at a point can only repeat that, so I did not queue one, and the thresholds in `layout_bench.rs` and `rules.toml` are untouched.
