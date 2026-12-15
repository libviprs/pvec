# ADR 0024: Leaf sub-blocks, and zstd left out

Status: Withdrawn, 15 December 2026 (addendum). Accepted on 13 December 2026. Decides issue 409 (step 2 of #344) and amended ADR 0005 and ADR 0006, which the addendum reverts. The sweep rerun on the corpus of issue 332 gave the same 4,608 rows of bytes and ranges as the first run, so the table below stands.

## Context

ADR 0005 sized the leaf in entities, and the tuning log later settled on 32,768 because the directory and Tier 0 need few, large leaves to arrive fast (the directory went from 2.1 s to 0.19 s at 25 Mbit/s, Tier 0 from 3.3 s to 0.79 s). The price is that a viewport reads whole leaves of about 0.4 MB where the best swept alternative reads records of 16 to 512 KiB, which is why `index-vs-best-alternative` fails on 7 of 7 entries and `block-size-within-10pct` on 2 of 2. The directory unit, the compression block and the request were one size. ADR 0006 fixed the structure around the codec and left the codec open.

The sweep of issue 344 (`docs/bench/LEAF-SWEEP.md`, `docs/bench/leaf-sweep.csv`, 512 arms for each of 9 corpus entries, losers included) is the evidence. Its bytes and ranges are exact counts (spread 0, the same on NAS x86_64 and MERCURY arm64). The rerun on the refreshed corpus was untimed and matched the committed rows on every column but decode time. The decode column is from the bench queue job `pvec-e344-sweep`, and the nine entries it covers did not change in the refresh.

## Options

| entry | shipped bytes of the 200 viewports | A: leaf 32,768 with 64 KiB sub-blocks, deflate 6 | ranges, shipped then A | B: best smaller leaf, one block, deflate 6 | zstd 9 on A: bytes, decode time (both as a ratio to A) |
|---|---|---|---|---|---|
| pathological-1e3 | 54755360 | 27477249 (1.99x fewer) | 106, 210 | 54755360 (1.00x, leaf 4096) | 0.98, 1.71x |
| architectural-1e3 | 3681200 | 3690800 (1.00x fewer) | 200, 400 | 3681200 (1.00x, leaf 4096) | 0.99, 1.72x |
| architectural-1e5 | 255985372 | 99851628 (2.56x fewer) | 200, 686 | 135755189 (1.89x, leaf 4096) | 0.99, 1.27x |
| mep-1e5 | 420024980 | 140982980 (2.98x fewer) | 200, 852 | 191332296 (2.20x, leaf 4096) | 0.98, 1.66x |
| industrial-1e5 | 357199937 | 137910060 (2.59x fewer) | 249, 804 | 178207703 (2.00x, leaf 4096) | 0.98, 1.75x |
| huge-coordinate-1e5 | 704648628 | 179637549 (3.92x fewer) | 200, 943 | 278609657 (2.53x, leaf 4096) | 1.03, 1.55x |
| spline-heavy-1e5 | 1275596345 | 287085849 (4.44x fewer) | 208, 1073 | 531156431 (2.40x, leaf 4096) | 0.97, 1.91x |
| architectural-1e6 | 1071131379 | 506302797 (2.12x fewer) | 595, 1558 | 567490839 (1.89x, leaf 4096) | 0.99, 1.60x |
| spline-heavy-1e6 | 4543491579 | 2103068834 (2.16x fewer) | 509, 2444 | 2578919654 (1.76x, leaf 4096) | 0.98, 1.70x |


* **A (chosen).** Keep the leaf at 32,768 for the directory and Tier 0 and split the exact payload of a leaf, in Hilbert order, into sub-blocks of about 64 KiB decoded, each compressed alone and each with its own bounds in a table read on demand. A viewport reads the sub-blocks it touches. It gets 2.0 to 4.4 times fewer bytes than today on 8 of 9 entries (the ninth, architectural-1e3, has one leaf smaller than a sub-block and is level), for 2 to 5.2 times the ranges (counted after the 64 KiB merge gap). Sub-blocks of 128 and 256 KiB move 20 and 50 percent more bytes for about 10 and 25 percent fewer ranges, so they lose on the rule the gate uses (bytes).
* **B (lost).** Smaller leaves, whole or paged directory. It recovers about half of what A recovers (1.76 to 2.53 times fewer bytes against 2.12 to 4.44 for A on the 1e5 and 1e6 entries) and it gives back what the tuning log measured: a directory of many small leaves is slow to arrive (2.1 s against 0.19 s at 25 Mbit/s). The model cannot show that cost, since it prices Tier 0 at 20 bytes an entity and the first paint bytes barely move with the leaf size, so B is lost on the bytes alone and on the measured cost. A paged directory saves 0.05 s of Tier 0 at 25 Mbit/s on the 1e3 entries, nothing measurable above, and costs 200 more ranges on every entry.
* **C (lost).** No format change, accept the gate red. The gate is red by a factor of 2 to 4.4 on bytes and A closes most of it with one required capability and a writer option, so accepting it would be throwing the number away.

## Decision

1. The layout is A: capability 31, `leaf_subblocks`, class layout, required, at 1.0.0, with block kind 18 (one per leaf and hot type, the table then the sub-blocks, `docs/CONTAINER.md` chapter 4.2 and rules SUBBLK-01 to SUBBLK-09). A reader that does not know capability 31 refuses the file with NEGOTIATE-01. The writer's default stays today's layout (`ContainerWriter::leaf_subblock_bytes` is off) until the refusal and migration tests of issue 349 exist, and the reader reads both, so every old artifact reads byte for byte as before.
2. The table entry is 56 bytes (offset, stored length, decoded length and count of 4 bytes each, the bounds as 4 f64, a checksum of 8), not the 48 of the model, so a sub-block read alone is checked against its own checksum. That is 0.09 percent of a 64 KiB sub-block.
3. The codec stays deflate 6 for hot blocks. zstd is not adopted: on A it saves 0 to 3 percent of the bytes (it is 3 percent worse on huge-coordinate-1e5) and costs 1.3 to 1.9 times the decode time on every entry. The decode column was taken on the older corpus, and the gap between ruzstd and miniz_oxide is a property of the two decoders, not of the corpus. A timed turn is owed only if the rerun puts zstd over the rule's margin on bytes.
4. Coalescing stays at gap 64 KiB and request cap 16 MiB (`ReaderConfig::default`): the 256 KiB gap moves more bytes for fewer ranges and loses on bytes.

## Amendments

Reverted by the addendum below.

* ADR 0005: the leaf stays sized in entities (32,768) for the index. The payload a leaf owns is still owned by exactly one leaf and the uniqueness of `(group, cell, kind, subtype)` still holds for the files that carry capability 31, because a leaf is one block of kind 18 per hot type, whatever it holds inside. What changes is that the unit of a viewport read is the sub-block, not the leaf. The reversal threshold gains a line: go back to one block per leaf if A moves more than 5 percent more bytes than B on any entry. On the data it is far from that: the worst entry is architectural-1e3, where A moves 0.26 percent more than B (3,690,800 against 3,681,200), and A moves fewer bytes than B on the other eight.
* ADR 0006: independence of blocks now holds at two levels. The cost of independence at 64 KiB is in the table (the file grows 1.5 to 3.1 percent on the plan-like entries and 5.3 to 5.7 percent on the spline-heavy ones, and shrinks 0.9 percent on pathological-1e3). The codec decision is deflate 6 for hot blocks, LZ4 for records and arenas, and zstd is out for now with the numbers above as the reason.

## Consequences

A file written with the option is a new required capability: `docs/COMPATIBILITY.md` lists it, the registry snapshot and the freeze digest move, and capability 31 is the first of class layout. `index-vs-best-alternative` and `block-size-within-10pct` are re-judged on files written with the option, without touching a threshold, in a bench turn that is not part of this ADR. The viewer's read plan reads sub-blocks through `ContainerReader::subblock_table` and `read_subblock`; the plan layer and the async reader follow in the issues that wire them.

## Addendum, 15 December 2026 (issue 488): no point passes, capability 31 is withdrawn before any release

Issue 488 asked for a point that passes both halves of `index-vs-best-alternative` on all seven entries. I reconciled the byte model with the reader first (`docs/bench/LEAF-GATE.md`: the codec, per-type tables with 4 KiB probes, leaves that count hot entities only, the writer cutting in id order where this ADR modelled Hilbert runs, and the open, directory, record and arena reads this ADR's table never had), then swept sub-blocks of 4 to 128 KiB, merge gaps of 64, 128 and 256 KiB and the packing orders id, hilbert and str. No point passes both halves on any entry: 0 of 54 pass the bytes half, and the best point per entry is 1.4 to 2.6 times over on ranges and 2.0 to 3.3 times over on bytes at once. A second sweep with a writer that really reorders the shapes (`docs/bench/LEAF-POINT.md`, 36 points) agrees: 0 of 36 pass both. The thresholds did not move and no timed turn was owed.

Option C is still rejected. Option A is withdrawn. No published release carried capability 31 (0.1.0 is format 1.4.0), so there is no file to protect and it does not go through the lifecycle: id 31 and block kind 18 are retired at format 1.6.0 and never reused, the writer option, the reader paths and `fuzz_leaf_subblocks` are removed, and a file that declares 31 is refused with NEGOTIATE-01 by every reader. Decisions 3 and 4 stand. The amendments to ADR 0005 and ADR 0006 above are reverted.

Two things a successor should know. A drawing with straddler lists could not be written with the option, because long entities keep (block, slot) references into hot blocks. And on spline-heavy and huge-coordinate entries the reads that are not hot blocks are over the gate's limits alone, so the index gate needs its accounting settled (pvec#517) before any layout is judged against it again. The next design starts from pvec#518.
