# Timed re-judging of the two leaf gates on files written with sub-blocks (E3.4, step 3 of pvec#344, part of #430)

Capability 31 is withdrawn before any release (pvec#488, ADR 0024 addendum), so the driver below is removed and `dffc703` is the last commit that reruns it. This report and `leaf-rejudge.csv` stay as the record.

ADR 0024 chose option A: leaf 32,768 with sub-blocks of about 64 KiB, capability 31, block kind 18, written when
`ContainerWriter::leaf_subblock_bytes` is set (pvec#470). The ADR left one thing open: `index-vs-best-alternative` and
`block-size-within-10pct` are re-judged on files written with the option, without touching a threshold, in a MERCURY turn.
This document holds that result: I ran the turn on 2026-12-14 and both gates are still red, with the bytes cut by more than half.

## What is judged

| Gate | Threshold (unchanged, `crates/pvec-bench/src/layout_bench.rs`) | Shipped arm before (`LAYOUT.md`) |
|---|---|---|
| index-vs-best-alternative | never more ranges than the best alternative, never over 1.25x its bytes, on the mid-zoom viewports | FAIL, 7 of 7 entries |
| block-size-within-10pct | total viewport bytes within 10% of the best swept block arm at 10^5 and 10^6 | FAIL, 2 of 2 scales (287.4% and 141.9% over) |

The shipped arm of this document is the same 200 viewports over the same corpus files, written with
`leaf_subblock_bytes(65536)`, read through `subblock_table` and `read_subblock`, reads at most 64 KiB apart merged. The alternatives and the
swept block arms are the rows of `spikes/spatial-index corpus-index` on the same shape dumps, so only the shipped arm changed.

The entries are the eight of the layout benchmark that have no straddler lists. `pathological-1e3` is left out: its long entities keep their payload as (block, slot) references into hot blocks, and a file written with the option has none, so the writer stops at the second pass (`scan_payloads` finds no slot). Neither gate judges that entry (the index gate judges the seven 10^5 and 10^6 entries, the block gate the two architectural scales). The reader plan (`ViewportQuery::plan`) does not know kind 18 yet, so the driver plans on the same file written without the option, maps each hot block to the leaf's kind 18 block of the same cell, and reads only the sub-blocks whose bounds touch the viewport.

## How the turn is run (the marshal, bare)

The driver takes its own turn in the bench queue (the `bench` step of `tools/bench-host.sh`). Wrapping it in a queue run of its own holds a turn and then waits for a second one behind itself, which never comes, so it is run bare:

```
tools/leaf-subblock-rejudge.sh pvec-e344-rejudge docs/bench/out-rejudge
BH_SMOKE=1 tools/leaf-subblock-rejudge.sh pvec-e344-rejudge-smoke /tmp/rejudge-smoke architectural-1e3
```

The second line is a check that the driver runs on a build slot, never a number. I ran the first line as job `pvec-e344-rejudge` on MERCURY (linux-aarch64, Apple M1, tree at cbb4bae, rustc 1.99.1), one queue turn, and with the output directory `/Users/rom/workspace/pvec-e/344-timed-out` instead of `docs/bench/out-rejudge` (the tree stays clean that way), and copied `/Users/rom/workspace/pvec-e/344-timed-out/linux-aarch64/leaf-rejudge.csv` to `docs/bench/leaf-rejudge.csv` (513 rows, pins in every row). The verdict lines below are the ones `verdicts()` prints from that CSV.

## Verdicts

- index-vs-best-alternative on linux-aarch64: FAIL (7 of 7 entries over 1.25x the cheapest alternative's viewport cost: architectural-1e5 (5mbit-100ms 2.50x, 25mbit-50ms 1.98x, 100mbit-20ms 1.78x; shipped 6.40 ranges and 926216 bytes against the best alternatives' 4.74 and 234020); architectural-1e6 (5mbit-100ms 2.01x, 25mbit-50ms 1.85x, 100mbit-20ms 1.76x; shipped 13.54 ranges and 2753762 bytes against the best alternatives' 8.78 and 1223623); mep-1e5 (5mbit-100ms 2.58x, 25mbit-50ms 2.12x, 100mbit-20ms 1.92x; shipped 8.50 ranges and 1588022 bytes against the best alternatives' 5.64 and 450653); industrial-1e5 (5mbit-100ms 2.67x, 25mbit-50ms 2.19x, 100mbit-20ms 1.98x; shipped 8.46 ranges and 1644679 bytes against the best alternatives' 5.68 and 451958); huge-coordinate-1e5 (5mbit-100ms 3.03x, 25mbit-50ms 2.52x, 100mbit-20ms 2.29x; shipped 9.94 ranges and 2108448 bytes against the best alternatives' 5.46 and 531023); spline-heavy-1e5 (5mbit-100ms 2.76x, 25mbit-50ms 2.62x, 100mbit-20ms 2.54x; shipped 12.38 ranges and 2738711 bytes against the best alternatives' 4.06 and 933592); spline-heavy-1e6 (5mbit-100ms 1.69x, 25mbit-50ms 1.78x, 100mbit-20ms 1.85x; shipped 28.48 ranges and 9474815 bytes against the best alternatives' 8.34 and 5887375))
- block-size-within-10pct on linux-aarch64: FAIL (2 of 2 scales more than 10% off the best arm: architectural-1e5 (shipped 356510472 bytes against 163488853, 118.1% over); architectural-1e6 (shipped 1607440560 bytes against 1078894209, 49.0% over))

The index line is what the gate prints now that it judges one viewport cost (ADR 0005, addendum of issue 522). When I ran this turn it printed the two halves and read FAIL on 7 of 7 entries as well: never more ranges than the best alternative, never over 1.25 times its bytes.

## Per entry

| entry | ranges (mid, before) | ranges (mid, with sub-blocks) | bytes (mid, before) | bytes (mid, with sub-blocks) | best alternative bytes | viewport time, best of 3 (s) |
|---|---|---|---|---|---|---|
| architectural-1e3 | 1 | 1 | 49,272 | 49,544 | 34,767 | 0.011284489 |
| architectural-1e5 | 2.56 | 6.4 | 2,421,696 | 926,216 | 234,020 | 0.341661196 |
| mep-1e5 | 3.36 | 8.5 | 3,638,682 | 1,588,022 | 450,653 | 0.481785546 |
| industrial-1e5 | 3.38 | 8.46 | 3,283,938 | 1,644,679 | 451,958 | 0.494583629 |
| huge-coordinate-1e5 | 3.36 | 9.94 | 4,801,017 | 2,108,448 | 531,023 | 0.597026781 |
| spline-heavy-1e5 | 7.14 | 12.38 | 3,921,415 | 2,738,711 | 933,592 | 0.913167477 |
| architectural-1e6 | 6.94 | 13.54 | 7,804,076 | 2,753,762 | 1,223,623 | 1.7421229440000001 |
| spline-heavy-1e6 | 17.82 | 28.48 | 12,219,822 | 9,474,815 | 5,887,375 | 5.380652876 |

## Block total at the two scales

| entry | shipped before | with sub-blocks | best swept arm | over the best |
|---|---|---|---|---|
| architectural-1e5 | 633,335,736 | 356,510,472 | 163,488,853 (rtree-16) | 118.1% |
| architectural-1e6 | 2,609,576,624 | 1,607,440,560 | 1,078,894,209 (rtree-16) | 49.0% |

## Reading

Sub-blocks did what option A promised on bytes and did not reach the gate. Mid-zoom bytes fell to between 0.35x (architectural-1e6) and 0.78x (spline-heavy-1e6) of the shipped single-block leaf, and the block total fell from 287.4% over the best swept arm to 118.1% at 10^5 and from 141.9% to 49.0% at 10^6. Both are still far over the 10% line and 7 of 7 entries still fail the index gate, because the best alternatives read 1.6 to 4.0 times fewer bytes than the sub-block reads at 64 KiB.

Ranges got worse, not better: the shipped arm now makes 6.4 to 28.5 ranges per mid-zoom viewport where it made 1 to 18 before, since a viewport touches several sub-blocks of each leaf and merging only closes gaps of 64 KiB or less. The thresholds were not touched. Neither gate is met by option A at 64 KiB sub-blocks, so the freeze record keeps both as measured FAIL with this document as the reason. A smaller sub-block target (the LEAF_SUBBLOCK_BYTES variable of the driver) is the one untried knob, and I did not run it, because the issue asks for one re-judging at the ADR's point.

One turn, one repetition per row, so the byte columns are exact (they are counts) and the viewport time column is a best of 3 from a single run (host load average 1.0 to 1.7 during the turn).
