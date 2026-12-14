# Timed re-judging of the two leaf gates on files written with sub-blocks (E3.4, step 3 of pvec#344, part of #430)

ADR 0024 chose option A: leaf 32,768 with sub-blocks of about 64 KiB, capability 31, block kind 18, written when
`ContainerWriter::leaf_subblock_bytes` is set (pvec#470). The ADR left one thing open: `index-vs-best-alternative` and
`block-size-within-10pct` are re-judged on files written with the option, without touching a threshold, in a MERCURY turn.
This document holds that result. Until the turn has run, every number below is the marker NOT RECORDED, and
`crates/pvec-bench/tests/issue_e34_rejudge.rs` stays red.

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

The second line is a check that the driver runs on a build slot, never a number. When the first has finished:

1. copy `docs/bench/out-rejudge/linux-aarch64/leaf-rejudge.csv` to `docs/bench/leaf-rejudge.csv`;
2. run `cargo bench -q -p pvec-bench --bench layout -- report docs/bench/leaf-rejudge.csv` and paste its two lines for the gates under Verdicts, exactly as printed;
3. fill the tables below from the CSV, remove every NOT RECORDED, and tick the box in #344.

## Verdicts

NOT RECORDED

## Per entry

| entry | ranges (mid, before) | ranges (mid, with sub-blocks) | bytes (mid, before) | bytes (mid, with sub-blocks) | best alternative bytes | viewport time, best of 3 (s) |
|---|---|---|---|---|---|---|
| NOT RECORDED | | | | | | |

## Block total at the two scales

| entry | shipped before | with sub-blocks | best swept arm | over the best |
|---|---|---|---|---|
| architectural-1e5 | NOT RECORDED | | | |
| architectural-1e6 | NOT RECORDED | | | |

## Reading

NOT RECORDED
