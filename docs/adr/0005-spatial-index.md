# ADR 0005: The spatial index and payload ownership

Status: Accepted, 2026-10-16. Decides P1.6 (`docs/spikes/01-6-spatial-index.md`).

## Context

Ancestor ownership alone congests the root and hot chunks, and a zero-duplication rule optimises the wrong
quantity. The panel asked for the payload to be stored once, bounded duplication of lightweight spatial
references to be permitted, and index layouts to be judged on total viewport I/O in source space.

## Options

A simulation over the shared fixtures (a byte model calibrated to layout B, within 5% per kind), native
x64 on MARS, the committed viewport script. "Interactive" is the script without its two whole-drawing
steps; bytes are at a 64 KiB merge gap. Every query is checked against brute force.

| model | `million` index bytes | duplication | `million` interactive MB / ranges | `stress-long` interactive MB |
|---|---|---|---|---|
| M1 loose quadtree (ancestor ownership) | 23,640,000 | 1.00 | 46.45 / 277 | 54.80 |
| M2 packed Hilbert R-tree, leaf 64, fanout 32 | 516,256 | 1.00 | **29.08** / 95 | **15.89** |
| M2 packed Hilbert R-tree, leaf 512, fanout 64 | 63,616 | 1.00 | 31.12 / 80 | 20.02 |
| M3 cells with duplicated 12-byte references | 39,221,080 | 2.00 | 48.80 / 280 | 56.06 |
| M3 with 28-byte references carrying bounds | 71,156,984 | 2.00 | 59.61 / 298 | 21.35 |
| M4 leaf cells plus long-entity buckets, leaf level 8 | 1,091,792 | 1.00 | 30.58 / 154 | 16.68 |

`stress-long` is `straddler` plus 2,000 expensive full-width polylines generated inside the spike (not
corpus). It reproduces the congestion: a 1/16 viewport showing 593 entities reads 6.70 MB under the
quadtree and 0.80 MB under the R-tree. No candidate is rejected for duplication: M3 loses because its
reference bytes and counts are read in full by the whole-drawing views and cost many ranges, not because
a payload is duplicated (it is not).

## Decision

M2: a packed R-tree over a Hilbert ordering of entity centres, every payload owned by exactly one leaf,
small leaves. The leaf is sized in bytes in implementation (P5.1 tunes it; I measured only entity counts).
Keep M4's long-entity bucket as a safety valve for drawings with many expensive long entities. The Morton
blocks and flat directory of P1.5's spike are the degenerate case of this tree.

## Consequences

* The block directory of ADR 0003 becomes the leaf level of a tree with a fanout of 32 to 64; on
  `million` the whole index is 0.8% of the payload at leaf 64.
* A long entity widens its leaf's bounds (0.958 of the world on `straddler`), costing a few KB per query
  with cheap kinds and more with expensive ones; the bucket valve is the answer.
* Visibility here is bounds overlap. A diagonal line can be fetched without crossing the viewport.

## Reversal threshold

Switch to M4 if, on the P8.3 corpus, M4's interactive bytes come within 5% of M2's while M4 needs fewer
ranges, or if more than 1% of leaves in a real drawing have bounds wider than 25% of the world side (on
`stress-long` the widest leaf is 0.958 and M2 still wins). Switch to M3 only if a 4-byte reference plus an
entity-offset table (not built) brings its interactive bytes within 5% of M2's with under twice the ranges.


## Addendum, 15 December 2026 (issue 517): the index gate charges both sides the same reads

`index-vs-best-alternative` compared the shipped arm, measured on the real reader with the open, the directory, the record chunks and the arenas included, against alternatives whose model charges only the payload of the entities a leaf holds. On spline-heavy-1e5, spline-heavy-1e6 and huge-coordinate-1e5 the open, directory, records and arenas alone are over the bytes limit with zero hot bytes, so the gate was judging how it counts and not the layout.

What each arm is charged, per mid-zoom viewport, at a 64 KiB merge gap:

| read | shipped arm (before) | alternatives (before) | both sides (after) |
|---|---|---|---|
| open | charged | not charged | charged |
| directory | charged | not charged | charged |
| records | charged, whole chunks | not charged | charged, same bytes |
| arenas | charged | not charged | charged, same bytes |
| payload of the hot blocks | charged | charged | charged |

The open, directory, records and arenas reads do not depend on the index layout, so the alternatives are charged the shipped arm's own counts: the mean per mid viewport of the real reader's requests and bytes for those four classes (`docs/bench/leaf-gate-classes.csv`, shipped layout, mid scope, divided by the number of viewports), added to each alternative's mid ranges and bytes before the best alternative is picked. The added reads are the real reader's raw requests, not merged again with the alternative's own payload, while the shipped arm's ranges are merged at a 64 KiB gap. That can overstate an alternative's ranges by at most the merges the shipped arm gets per viewport (1.14 to 2.26 on these seven entries), and the smallest ranges margin after the change is 5.06 (spline-heavy-1e5), so no ranges verdict depends on it. On bytes the shipped arm's merged total is within 0.5% of the sum of its class bytes on every entry, so the bytes half doesn't depend on it either. The shipped arm is untouched.

Nothing else changed, and no threshold moved: the limit is still never more ranges than the best alternative and never over 1.25 times its bytes, `INDEX_MAX_BYTES_FACTOR`, `rules.toml` and `verdicts()` stay as they were, so the status the gate prints is unchanged. `docs/bench/index-accounting.csv` carries both accountings side by side, from the committed counts only, and `crates/pvec-bench/tests/issue_517_index_accounting.rs` recomputes every column from them.

Re-judged on the shipped layout: the ranges half passes on 5 of 7 entries under the old accounting and on 7 of 7 under the new one (spline-heavy-1e5 and spline-heavy-1e6 were failing on the missing charge). The bytes half passes on 0 of 7 before and on 1 of 7 after (spline-heavy-1e6, 12,219,822 bytes against 1.25 times 13,519,964). The other six stay over on bytes by their hot blocks alone, so the layout, not the count, is what fails them, and that is for the next design to answer before the v1 tag.


## Addendum, 15 December 2026 (issue 518): the index gate against whole-chunk record reads and a leaf payload without per-type tables

I tried the next layout under the accounting above, counts only, in `spikes/whole-chunk`: the non-hot reads stay the real reader's whole-chunk reads, and the hot payload is one table per leaf with mixed Hilbert (or STR) runs of 4 to 128 KiB, or the whole leaf, with no per-type tables. 42 points (candidate, run size, merge gap), the numbers in `docs/bench/whole-chunk-sweep.csv` and `docs/bench/whole-chunk-verdict.csv`, the reading in `docs/bench/WHOLE-CHUNK.md`.

Points that pass both halves of `index-vs-best-alternative` on all seven entries: 0 of 42, and 0 by more than the model error. The best points pass 6 of 7 (Hilbert runs of 4 and 8 KiB at a 64 KiB gap: bytes 7 of 7, ranges 6 of 7, architectural-1e6 at 17.56 ranges against 12.46). Nothing else changed and no threshold moved, `verdicts()` and `rules.toml` are untouched, no capability id was taken and no timed turn was started. The red is accepted for 0.2.0. The shipped layout is what 0.2.0 carries, it passes the ranges half on 7 of 7 entries and the bytes half on 1 of 7 under the accounting of issue 517, and this row stays NOT FROZEN in `docs/FREEZE-v1.md`. Accepted means the release does not wait for it. It does not mean frozen, and the v1 tag (issue 431) still needs this row green by its result file. The best candidate misses on one entry, architectural-1e6, where small runs read 17.56 ranges against 12.46 and the gap that fixes the ranges (256 KiB, 12.32) costs 2,477,850 bytes against a limit of 1,874,859. The next layout is issue 522, counts only, and it is the last spike: if it does not pass, the row is settled by an addendum here that uses the reversal threshold or rewrites the gate.


## Addendum, 15 December 2026 (issue 522): the last index spike did not pass, and what the gate asks is the owner's to settle

The last spike (`spikes/whole-chunk`, counts only, the sweep in `spikes/whole-chunk/results/`, the reading in `docs/bench/WHOLE-CHUNK.md`) tried three ideas on the layout of issue 518, each alone and together: every leaf table in one contiguous region, runs placed in one Hilbert order across leaves, and the run size picked per leaf from its byte density. Under the accounting of issue 517 and at a 64 KiB or the same merge gap, 0 of 48 points pass both halves of `index-vs-best-alternative` on all seven entries, and 0 by more than the model error. The best points pass 6 of 7, all missing on architectural-1e6: 13.94 ranges against 12.46 with tables in one read and 8 KiB runs, 12.88 ranges with all three ideas but 1,952,161 bytes against a limit of 1,874,859.

No threshold moved, `verdicts()` and `rules.toml` are untouched, no capability id was taken and no timed turn was started. The issue promised no fourth layout spike, and none follows from it. This addendum records the stop and settles nothing: it does not apply the reversal threshold, it does not change what the gate asks, and it does not accept the red beyond 0.2.0. The owner settles the row in a later addendum to this ADR. Until that addendum exists everything stays as the addendum of issue 518 left it: the red is accepted for 0.2.0, the row stays NOT FROZEN in `docs/FREEZE-v1.md`, and the v1 tag (issue 431) waits for it.

What the later addendum chooses between: the red accepted for v1 as it is accepted for 0.2.0, with the gate unchanged; the gate asking something else, by this ADR and with the counts above re-judged under it; or a layout designed as a new capability and judged by the gate as written. On the reversal threshold the committed counts say this much: at mid zoom and a 64 KiB gap (`docs/bench/leaf-gate-alts.csv`) the M4 arms have fewer ranges than `rtree-64-32` within 5 percent of its bytes on one entry of seven, architectural-1e6.


## Addendum, 17 December 2026 (issue 522): the index gate asks for one viewport cost

The two halves of `index-vs-best-alternative` could not both be met on architectural-1e6 by any point of three counted sweeps (54 in `docs/bench/LEAF-GATE.md`, 42 in issue 518, 48 in issue 522), and they compare the shipped arm with two different alternatives at once: the lowest ranges and the lowest bytes belong to different arms (`rtree-512-64` and `buckets-7` on architectural-1e6). So from here the gate asks for one viewport cost. `verdicts()` judges, per entry and per baseline link arm (5 Mbit/s at 100 ms, 25 at 50, 100 at 20), the mid-zoom ranges times the round trip plus the mid-zoom bytes over the rate, and the arm under test fails if that is over 1.25 times the lowest cost of any single alternative. The constant is `INDEX_MAX_COST_FACTOR`, the old bytes factor under a new name, and `docs/bench/rules.toml` is untouched. The two halves stay in the detail line, as numbers and not as the verdict.

The alternatives are charged the non-hot reads merged, as the shipped arm is. On architectural-1e6 the open, directory, records and arena reads are 3.68 requests unmerged and 2.48 merged at a 64 KiB gap (`spikes/whole-chunk/results/whole-chunk-classes.csv`), which was up to 1.2 ranges of slack in the accounting of issue 517. `docs/bench/index-accounting.csv` carries the merged columns next to the old ones, and `crates/pvec-bench/tests/issue_522_one_cost_gate.rs` recomputes every verdict below from the committed counts. `verdicts()` prices the rows it is given. On the raw rows of `docs/bench/layout.csv` the alternatives carry no non-hot reads, and it prints the shipped layout red on 7 of 7 (4.61 times on architectural-1e6 at 5 Mbit/s, 5.57 at most); the numbers below are under the merged accounting of `docs/bench/index-accounting.csv`.

The reversal threshold does not apply: M4 meets it on one entry of seven (architectural-1e6), at mid zoom and a 64 KiB gap.

Judged this way, the shipped layout is red: 3.71 times the cheapest alternative on architectural-1e6 at 5 Mbit/s, 2.70 at 25 and 2.18 at 100, and over the limit on 5 of 7 entries. Of the 48 points of the last sweep, 15 of 48 are inside 1.25 times on all seven entries and all three links, and 0 of 48 are inside by the model error (3.9 percent on ranges, 2.3 percent on bytes). The nearest points are `tables-one-read`, alone or with the runs placed across leaves, with 8 KiB runs at a 64 KiB gap: 1.22 times on architectural-1e6 on every link, 1.26 times with the model error, and within 1.02 times on the other six entries.

That is the stop rule I set before judging, so the red is accepted for v1 and no further layout is tried. The index row of `docs/FREEZE-v1.md` takes the status `ACCEPTED RED`: it is granted to this row by this addendum, quotes these numbers, and is never a default. `NOT FROZEN` stays the status of every other row that is not frozen, and `crates/pvec/tests/freeze_v1.rs` refuses `ACCEPTED RED` on a row that names no addendum or whose result file records no failed gate. A layout that does better arrives after v1 as a new optional capability, never as new meaning for existing bytes.
