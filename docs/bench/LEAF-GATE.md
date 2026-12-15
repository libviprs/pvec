# Leaf sub-blocks: the byte model against the measured bytes, and the untimed sweep (E3.4d, steps 1 and 2 of pvec#488)

I did steps 1 and 2 of #488 and nothing else. Step 3 (keep or withdraw capability 31) is not decided here, and no threshold in
`crates/pvec-bench/src/layout_bench.rs` or `docs/bench/rules.toml` moved. Everything below is an exact count of bytes and ranges, so no timing was taken.
I ran it on the NAS (HIGARA, x86_64) in containers (`pvec-rust:1.99.1`, 3 CPUs and 10 GB, no swap), on main at 2e56abc plus this change. The real reader
gave the same numbers as the committed MERCURY rows to the last byte (`docs/bench/leaf-rejudge.csv`), which is the first check that the counts are host independent.

The files: `leaf-gate-real.csv` (real reader, one row per entry, layout, gap and scope), `leaf-gate-classes.csv` (the requests of the real reader by block class),
`leaf-gate-groups.csv` (the model's hot blocks against the real ones), `leaf-gate-alts.csv` (the alternatives, gate arms and block arms at 64, 128 and 256 KiB),
`leaf-gate-reconcile.csv` (step 1, row by row), `leaf-gate-sweep.csv` (step 2, 432 rows, losers included) and `leaf-gate-summary.csv`.

## Step 1: why 99,851,628 is 356,510,472

The ADR table is not wrong about what it computed, it computed something else. Going from the model to the measurement on `architectural-1e5`
(200 viewports, 64 KiB gap, option A at 64 KiB sub-blocks), these are the steps, and each one is switched on in `spikes/leaf-gate` on its own:

1. **The codec.** ADR 0024 counts deflate 6 bytes. The gate files and the alternatives are uncompressed (`CodecPolicy::NONE` in `layout prepare` and `rejudge prepare`),
   so the same layout in raw bytes is 2.27 times bigger on A and 2.46 times on the shipped layout.
2. **Hot blocks are per leaf and per geometry type.** A leaf of 32,768 hot entities is up to four blocks (line, polyline, circle or arc, ellipse), each with its own
   table of 56 byte entries and each read through a 4 KiB probe. The model had one mixed run list per leaf with 48 byte entries.
3. **Leaves count hot entities only.** Splines and composites live in records and arenas (cell 0) and do not take a place in a leaf, so the real leaves hold 32,768 hot
   entities, not 32,768 entities. With that rule the model's 240 (cell, type) groups line up with the real ones (the counts are within 3 percent on all but 7 groups, 8 percent at worst, see `leaf-gate-groups.csv`).
4. **The writer packs sub-blocks in entity id order, not in Hilbert order.** `subblocked_leaves` in `crates/pvec-container/src/writer.rs` sorts each (leaf, type) group by
   `EntityId` and cuts it by size. The ADR model cut Hilbert runs. Ids are not spatially coherent in the corpus, so sub-block bounds are loose and a viewport touches more of them.
   On `architectural-1e5` that is 288,468,536 bytes with Hilbert runs against 336,487,064 with the writer's order, before anything else is added.
5. **The reader also reads what is not a hot block.** The open, the directory, and the advanced curves (records and arenas, read in whole chunks). On the spline-heavy entries this
   dominates: 814,627,440 bytes of records and 145,192 of arena against 185,874,152 of sub-blocks on `spline-heavy-1e5` (table below).
6. **The reader filters hot blocks by block bounds, not by leaf bounds.** With the real block list (`leaf-gate-groups.csv` and the block dump) and the real non-hot reads, the model of the
   shipped layout is the measurement to the byte on all 8 entries (the last column of the first table).

### Shipped layout, bytes of the 200 viewports at gap 64 KiB

ADR 0024 shipped column, then the same layout raw, then the real hot blocks with the reader's own block filter, then plus the non-hot reads, then measured.

| entry | ADR 0024, deflate 6 | raw, ADR layout | real hot blocks only | plus open, directory, records, arenas | measured |
|---|---|---|---|---|---|
| architectural-1e3 | 3,681,200 | 8,756,400 | 8,442,920 | 9,854,400 | 9,854,400 |
| architectural-1e5 | 255,985,372 | 629,775,214 | 611,658,096 | 633,335,736 | 633,335,736 |
| mep-1e5 | 420,024,980 | 989,738,518 | 781,931,416 | 840,446,200 | 840,446,200 |
| industrial-1e5 | 357,199,937 | 853,874,768 | 724,829,576 | 793,076,816 | 793,076,816 |
| huge-coordinate-1e5 | 704,648,628 | 1,599,359,248 | 936,148,768 | 1,129,974,536 | 1,129,974,536 |
| spline-heavy-1e5 | 1,275,596,345 | 3,615,010,236 | 406,877,264 | 1,230,429,096 | 1,230,429,096 |
| architectural-1e6 | 1,071,131,379 | 2,658,442,110 | 2,524,725,936 | 2,609,576,624 | 2,609,576,624 |
| spline-heavy-1e6 | 4,543,491,579 | 13,118,550,836 | 1,554,986,888 | 6,359,186,112 | 6,359,186,112 |

### Option A at 64 KiB sub-blocks, bytes of the 200 viewports at gap 64 KiB

ADR 0024 column (deflate 6, Hilbert runs, mixed types), then raw, then per (leaf, type) tables and Hilbert runs, then the writer's id order, then plus the non-hot reads, then measured.

| entry | ADR 0024, deflate 6 | raw, ADR layout | typed groups, Hilbert | typed groups, id order | plus non-hot reads | measured | model over measured |
|---|---|---|---|---|---|---|---|
| architectural-1e3 | 3,690,800 | 8,766,000 | 8,393,880 | 8,393,880 | 9,908,800 | 9,908,800 | 0.0% |
| architectural-1e5 | 99,851,628 | 227,052,850 | 288,468,536 | 336,487,064 | 357,775,632 | 356,510,472 | 0.4% |
| mep-1e5 | 140,982,980 | 315,759,913 | 372,866,016 | 449,017,432 | 507,592,344 | 500,030,008 | 1.5% |
| industrial-1e5 | 137,910,060 | 306,752,478 | 386,107,688 | 439,438,104 | 508,307,744 | 513,317,640 | -1.0% |
| huge-coordinate-1e5 | 179,637,549 | 380,152,749 | 385,496,872 | 449,347,320 | 644,188,624 | 647,608,064 | -0.5% |
| spline-heavy-1e5 | 287,085,849 | 760,006,397 | 200,544,744 | 211,315,856 | 1,035,601,224 | 1,036,182,712 | -0.1% |
| architectural-1e6 | 506,302,797 | 1,195,916,129 | 1,368,226,080 | 1,499,856,752 | 1,584,623,840 | 1,607,440,560 | -1.4% |
| spline-heavy-1e6 | 2,103,068,834 | 5,631,446,546 | 777,486,520 | 870,124,832 | 5,674,522,360 | 5,675,676,880 | -0.0% |

### Ranges, the same steps (total of the 200 viewports, gap 64 KiB)

| entry | ADR shipped | measured shipped | ADR A | raw, ADR layout | typed, Hilbert | typed, id order | plus non-hot | measured A |
|---|---|---|---|---|---|---|---|---|
| architectural-1e3 | 200 | 200 | 400 | 200 | 198 | 198 | 200 | 200 |
| architectural-1e5 | 200 | 424 | 686 | 906 | 1355 | 933 | 1187 | 1153 |
| mep-1e5 | 200 | 561 | 852 | 1118 | 1731 | 1157 | 1478 | 1535 |
| industrial-1e5 | 249 | 597 | 804 | 1046 | 1629 | 1153 | 1539 | 1561 |
| huge-coordinate-1e5 | 200 | 625 | 943 | 1309 | 2028 | 1547 | 1966 | 1981 |
| spline-heavy-1e5 | 208 | 1592 | 1073 | 1287 | 1053 | 1023 | 2509 | 2503 |
| architectural-1e6 | 595 | 1239 | 1558 | 2446 | 3570 | 2553 | 3184 | 3326 |
| spline-heavy-1e6 | 509 | 5184 | 2444 | 3560 | 3112 | 2902 | 7948 | 7974 |

### Where the measured bytes of A go (requested bytes before merging, 200 viewports, 64 KiB sub-blocks)

| entry | sub-blocks | tables (4 KiB probes) | records / arenas | open and directory |
|---|---|---|---|---|
| architectural-1e3 | 8,405,480 | 2,246,688 | 91,848 / 0 | 1,000,000 |
| architectural-1e5 | 307,439,608 | 6,046,944 | 17,249,640 / 0 | 1,211,200 |
| mep-1e5 | 416,376,952 | 6,574,080 | 57,665,488 / 0 | 1,316,800 |
| industrial-1e5 | 414,888,808 | 6,578,176 | 67,356,456 / 0 | 1,403,200 |
| huge-coordinate-1e5 | 422,643,600 | 7,110,656 | 190,635,864 / 0 | 2,180,800 |
| spline-heavy-1e5 | 185,874,152 | 4,927,488 | 814,627,440 / 145,192 | 9,544,000 |
| architectural-1e6 | 1,439,569,472 | 23,543,488 | 81,348,752 / 0 | 3,544,000 |
| spline-heavy-1e6 | 833,380,016 | 13,955,072 | 4,715,634,480 / 1,588,216 | 87,179,200 |

### The model against the real reader at the four sub-block sizes

The reconciled model (typed groups, id order, plus the real non-hot reads, merged at 64 KiB like the gate) against the real reader on the same files, as
mid ranges / mid bytes / total bytes, model over measured minus one (`leaf-gate-reconcile.csv`). The largest miss is 3.9 percent on mid ranges,
2.3 percent on mid bytes and 1.7 percent on total bytes, so a pass or a fail by a wider margin than that on the model is a pass or a fail on the reader.

| entry | 16 KiB | 32 KiB | 64 KiB | 128 KiB |
|---|---|---|---|---|
| architectural-1e3 | 0.0% / 0.0% / 0.0% | 0.0% / 0.0% / 0.0% | 0.0% / 0.0% / 0.0% | 0.0% / 0.0% / 0.0% |
| architectural-1e5 | -2.5% / 1.1% / 0.3% | -0.6% / 0.8% / 0.9% | 0.6% / -0.0% / 0.4% | 2.4% / -1.3% / 0.4% |
| mep-1e5 | 2.1% / -0.6% / 0.6% | -0.2% / 2.1% / 1.4% | 0.0% / 2.3% / 1.5% | 0.2% / 1.8% / 0.6% |
| industrial-1e5 | -2.0% / 0.0% / -0.5% | -1.7% / -0.8% / -0.8% | -1.7% / -1.4% / -1.0% | -2.2% / -1.5% / -0.9% |
| huge-coordinate-1e5 | -0.2% / -1.0% / -0.7% | -1.1% / -0.5% / -0.4% | -1.0% / -0.8% / -0.5% | -0.2% / -0.8% / -0.2% |
| spline-heavy-1e5 | 0.3% / -0.3% / -0.2% | 0.2% / -0.2% / -0.0% | 0.3% / -0.3% / -0.1% | 0.3% / -0.2% / -0.1% |
| architectural-1e6 | -3.9% / -1.4% / -0.8% | -3.6% / -1.7% / -0.9% | -3.0% / -2.1% / -1.4% | -1.6% / -2.2% / -1.7% |
| spline-heavy-1e6 | 0.3% / 0.1% / 0.1% | 0.3% / 0.0% / 0.0% | 0.4% / -0.1% / -0.0% | 0.6% / -0.2% / -0.1% |

So the gap has an explanation row by row: about 2.3 to 2.5 times is the codec, the rest is per-type tables and probes, the id order, and the reads of advanced curves and the directory that the ADR table never had.

## Step 2: the untimed sweep

`spikes/leaf-gate` (own workspace, bytes and ranges only) lays the writer's blocks out for every point and replays the 200 recorded viewports. It takes the real non-hot reads
from the real reader, so the only thing that changes between points is the hot part. The grid is the one the issue asks for and a little more:

* sub-block target 4, 8, 16, 32, 64, 128 KiB (the issue lists 16 to 128);
* merge gap 64, 128, 256 KiB;
* packing order inside a (leaf, type) group: `id` (what the writer does today), `hilbert` (what ADR 0024 modelled, and the order the rtree-16 arm packs its records in, applied to the group),
  and `str` (sort-tile-recursive: slabs by x, then by y, cut by size). The table already carries bounds and offsets, so none of these needs a new format.

The gate is judged the way `verdicts()` judges it, on the 7 entries and the mid-zoom viewports: never more ranges than the best alternative (strictly more fails) and never over 1.25 times its bytes.
The alternatives stay at the committed 64 KiB gap (the same arms and the same numbers as `leaf-rejudge.csv`); `leaf-gate-sweep.csv` also carries the verdict against alternatives merged at the same gap as the shipped arm.

Entries passing, as ranges half / bytes half / both (of 7), per order, sub-block KiB and gap:

| order | sub KiB | gap 64 | gap 128 | gap 256 |
|---|---|---|---|---|
| id | 4 | 0 / 0 / 0 | 0 / 0 / 0 | 2 / 0 / 0 |
| id | 8 | 0 / 0 / 0 | 0 / 0 / 0 | 2 / 0 / 0 |
| id | 16 | 0 / 0 / 0 | 0 / 0 / 0 | 2 / 0 / 0 |
| id | 32 | 0 / 0 / 0 | 0 / 0 / 0 | 2 / 0 / 0 |
| id | 64 | 0 / 0 / 0 | 0 / 0 / 0 | 2 / 0 / 0 |
| id | 128 | 0 / 0 / 0 | 1 / 0 / 0 | 3 / 0 / 0 |
| hilbert | 4 | 0 / 0 / 0 | 0 / 0 / 0 | 0 / 0 / 0 |
| hilbert | 8 | 0 / 0 / 0 | 0 / 0 / 0 | 0 / 0 / 0 |
| hilbert | 16 | 0 / 0 / 0 | 0 / 0 / 0 | 0 / 0 / 0 |
| hilbert | 32 | 0 / 0 / 0 | 0 / 0 / 0 | 0 / 0 / 0 |
| hilbert | 64 | 0 / 0 / 0 | 0 / 0 / 0 | 1 / 0 / 0 |
| hilbert | 128 | 0 / 0 / 0 | 0 / 0 / 0 | 3 / 0 / 0 |
| str | 4 | 0 / 0 / 0 | 0 / 0 / 0 | 0 / 0 / 0 |
| str | 8 | 0 / 0 / 0 | 0 / 0 / 0 | 1 / 0 / 0 |
| str | 16 | 0 / 0 / 0 | 0 / 0 / 0 | 1 / 0 / 0 |
| str | 32 | 0 / 0 / 0 | 0 / 0 / 0 | 2 / 0 / 0 |
| str | 64 | 0 / 0 / 0 | 0 / 0 / 0 | 3 / 0 / 0 |
| str | 128 | 0 / 0 / 0 | 0 / 0 / 0 | 4 / 0 / 0 |

**No point passes both halves**, on any order, sub-block size or gap, against the alternatives at 64 KiB or at the same gap. The most ranges any point passes is 4 of 7 entries (str, 128 KiB, gap 256 KiB), and
0 of 54 points pass the bytes half on any entry. The block gate (within 10 percent of the best swept block arm at the two scales) is not met at any point either (`block_scales_within_10pct` is 0 in the summary).
The ranges half is only reached by growing the sub-blocks and the gap, which is the bytes the issue says it cannot buy back.

### How close the best point gets

The point with the smallest worse-of-the-two ratio for each entry (ranges over the best alternative's ranges, bytes over the best alternative's bytes, the limit on bytes being 1.25):

| entry | best alt ranges | best alt bytes | point | ranges | bytes | ranges ratio | bytes ratio |
|---|---|---|---|---|---|---|---|
| architectural-1e5 | 4.74 | 234,020 | hilbert 16 KiB, gap 64 | 9.28 | 539,126 | 1.96 | 2.30 |
| architectural-1e6 | 8.78 | 1,223,623 | id 8 KiB, gap 128 | 12.38 | 2,480,519 | 1.41 | 2.03 |
| mep-1e5 | 5.64 | 450,653 | hilbert 8 KiB, gap 128 | 10.34 | 1,054,796 | 1.83 | 2.34 |
| industrial-1e5 | 5.68 | 451,958 | str 4 KiB, gap 64 | 10.80 | 1,132,008 | 1.90 | 2.50 |
| huge-coordinate-1e5 | 5.46 | 531,023 | hilbert 4 KiB, gap 128 | 11.36 | 1,533,222 | 2.08 | 2.89 |
| spline-heavy-1e5 | 4.06 | 933,592 | hilbert 128 KiB, gap 128 | 10.68 | 3,036,598 | 2.63 | 3.25 |
| spline-heavy-1e6 | 8.34 | 5,887,375 | str 128 KiB, gap 256 | 19.40 | 11,704,465 | 2.33 | 1.99 |

### A floor the sub-block knob cannot move

The reads that are not hot blocks (open, directory, records, arenas) do not change with any sub-block setting. Their mid-zoom cost alone, merged at 64 KiB, against the limits of the gate:

| entry | non-hot ranges | non-hot bytes | limit ranges | limit bytes (1.25x) | bytes over limit | ranges over limit |
|---|---|---|---|---|---|---|
| architectural-1e5 | 2.38 | 72,694 | 4.74 | 292,525 | 0.25 | no |
| architectural-1e6 | 3.34 | 275,731 | 8.78 | 1,529,529 | 0.18 | no |
| mep-1e5 | 3.06 | 230,126 | 5.64 | 563,316 | 0.41 | no |
| industrial-1e5 | 3.18 | 259,580 | 5.68 | 564,947 | 0.46 | no |
| huge-coordinate-1e5 | 3.40 | 708,714 | 5.46 | 663,778 | 1.07 | no |
| spline-heavy-1e5 | 8.08 | 1,978,869 | 4.06 | 1,166,990 | 1.70 | yes |
| spline-heavy-1e6 | 17.70 | 7,632,589 | 8.34 | 7,359,219 | 1.04 | yes |

On `spline-heavy-1e5` and `spline-heavy-1e6` the non-hot reads alone are over the ranges limit, and on `spline-heavy-1e5`, `huge-coordinate-1e5` and `spline-heavy-1e6` they are at or over the bytes limit
(1.70, 1.07 and 1.04 times), with zero hot bytes. For those entries no sub-block target, gap or packing order can pass, whatever the hot leaves do. That comes from comparing a shipped arm that reads
whole advanced chunks against alternatives whose model charges only the payload of the entities a leaf holds, which is a question for the verdict and not something I changed.

For reference, the `rtree-16` block arm is not an index arm and does not pass the index gate's ranges half either (it is above the best alternative on 6 of 7 entries; it is the best arm of the block gate on bytes).

## What is not done

* Step 3, the addendum to ADR 0024 and the `docs/FREEZE-v1.md` line (keep, or withdraw through the lifecycle). That is the panel's call. No timed re-judging turn is needed or queued: the issue asks for one only at a point that passes the model, and none does.
* The sweep does not change the writer. Hilbert and `str` packing are modelled on the real block sizes, which agree with the real reader within 1.7 percent on total bytes where the writer's own order is checked; a writer that packs them was not built or measured.

## Rerun

```
tools/leaf-gate-real.sh nas e488-real OUT [ENTRY...]
tools/leaf-gate-sweep.sh nas e488-sweep OUT SWEEP_OUT [ENTRY...]
```

Both run in containers on the host named, through `dh.sh`. The first writes the plain and the sub-block files for 16, 32, 64 and 128 KiB and reads the 200 viewports with the real reader (`benches/leafgate.rs`); the second is the model and the sweep.
