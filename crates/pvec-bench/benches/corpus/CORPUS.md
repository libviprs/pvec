# The phase 8 benchmark corpus

Phase 8 numbers mean nothing without a fixed input, so this is the one every later task (P8.2 to P8.7) measures on. The
lock is `corpus.lock.json`, the viewport set is `viewports.csv`, the generator is `../gen_corpus.rs` with the library in
`../../src`, and the test that holds all of it is `../../tests/issue_60_corpus.rs`. The lock and the viewport file are
written by the generator (`cargo bench -p pvec-bench --bench gen_corpus -- write`), never by hand.

There are two locks since pvec#196. `corpus.lock.json` (sha256 `9df09435...e25b`) is the corpus before pvec#159 changed the
writer's block order, and it stays frozen because docs/bench/LAYOUT.md, GEOMETRY.md and STEP_COMPARISON.md were measured on it
and cite it (`issue_62_layout` and `issue_63_geometry` check that). `corpus.post159.lock.json` (sha256 `586014c9...26b3`) is the
current corpus, the one `issue_60_corpus` checks: same entries, sizes and viewports, new digests for the nine generated entries
other than `architectural-1e3` (the 10^7 one is now `1ae62767...0541` on both platforms, per `measured.csv`). `write` produces
the current one, so I renamed its output, and `check` reads it too. pvec#332 regenerated it on purpose with seven more entries (44 now, sha256 `a7419a39...549c`); `corpus.lock.json` is untouched. The 10^7 table below is the old lock's measurement...

## What is pinned

| | |
|---|---|
| fixture repository | `libviprs/pvec-gold-fixtures`, the EPIC O corpus (`libviprs/pvec-gold-fixtures#1`) |
| tag and commit | `corpus-r0-open`, `1df9d1b3e75047fa3978ebd809d0128cdfb28a68` |
| bundle sha256 | `b0e3377be9581fac4c0e172982bdeb3319f93c95383428823097ef82918c3eeb` (the vendored `tests/corpus/r0-open.tar`, see `docs/CORPUS.md`) |
| generator | `pvec-bench-corpus/1` (change it when a model changes, so a stale lock cannot match) |
| entries | 44 in `corpus.post159.lock.json` (28 known-truth, 16 generated), 10 exclusions; the frozen `corpus.lock.json` keeps its 32 (22 known-truth) |

Nothing in the corpus is stored as a `.pvec`. An entry is either one of the `r0-open` fixtures run through the P2.4 canonical
generator, or a synthetic drawing from a model and a seed, and `pvec_bench::build(name)` rebuilds any of them from the
vendored bundle and the seeds alone. That is also the answer to the converter question: there is no proprietary converter image
anywhere in this path, no network and no process (a test scans the sources for `Command::new`, sockets and the word docker).
`tools/corpus-offline.sh` runs the rebuild inside a plain Rust image with `--network none`, which is the check that stands in
for a hosted job while hosted CI is off.

## The seven classes

Entity counts are by registry capability, as the lock records them. A full circle counts as `circle`, a partial one as
`trimmed_curve`, and the same for the ellipse.

### synthetic-known-truth

The 28 `r0-open` fixtures the P2.4 generator can hold exactly (the frozen `corpus.lock.json` lists the 22 it knew before the re-pin of pvec#200; the six added are `nested-blocks-001`, `nonuniform-scale-circle-001`, `nonuniform-scale-rotated-001`, `reflection-001`, `rotation-irrational-001` and `uniform-scale-001`, each stored as its world-space curve), each a handful of entities: `arc-seam-001`, `bezier-d3-001`,
`bspline-d3-001`, `bspline-d5-001`, `bulge-arc-001`, `bulge-arc-neg-001`, `circle-001`, `closed-by-endpoint-001`,
`closed-periodic-001`, `ellipse-001`, `elliptical-arc-001`, `large-coords-001`, `layer-state-001`, `line-001`,
`lwpolyline-closed-001`, `nonunit-weight-001`, `nurbs-d2-offconic-001`, `nurbs-d3-001`, `polyline-001`, `polyline2d-001`,
`repeated-knot-c0-001`, `tiny-radius-001`. Together they hold 26 entities in 16,928 bytes. Provenance is the vendored bundle,
every DWG in it is `PUBLIC_REDISTRIBUTABLE` in the manifest, and the evidence class of each is `KNOWN_TRUTH_EXACT`, carried
forward from the registry unchanged. These are correctness inputs. Their timings sit at the noise floor, so a benchmark can
replay their viewports but should not read a throughput from them.

### pathological

`pathological-1e3`: 1,000 entities, seed `0x0b01`. Arcs of radius 10^6 with a 10^-9 radian sweep, circles of radius 10^-6, a
sweep 10^-12 short of a full turn, cubics whose interior knot has multiplicity 3 (C0), splines with coincident control
points, polylines that revisit a vertex, segments 10^-9 long, repeated identical segments, three segments through one point,
and four splines of 10,000 control points (three cubics and a rational degree 7). Nothing is rounded, so the awkward values
survive. Counts: 498 line, 83 polyline, 83 circle, 166 trimmed curve, 169 B-spline, 1 rational B-spline.

The production writer refuses two kinds of pathological input outright, a zero-length segment and a polyline with two
coincident consecutive vertices (`HOT-25`, NP-06 `DegenerateLength`). They are not in the class because they cannot be
written, and the lock lists both under the exclusions with the writer's own message. The generator tries them on every
`write`, so the list cannot go stale.

### architectural

A plan on a grid of 8 m rooms (millimetres), 400 drawing groups per room: hatch lines (the bulk), furniture rectangles, wall
runs, doors (an arc and a leaf), windows, columns, curved walls, dimension lines, stair treads, a few splines and ellipses,
and a long structural axis per row and per column (a tenth of the entities at most) so that straddlers exist. The mix at 10^6
is 72.8% line, 16.9% polyline, 5.6% trimmed curve, 2.8% circle, 0.9% B-spline, 0.9% ellipse. This is a modelled mix, not a
measured one, and the evidence class says so (see below).

| entry | entities | bytes | seed |
|---|---|---|---|
| `architectural-1e3` | 1,000 | 55,640 | `0xa103` |
| `architectural-1e5` | 100,000 | 5,492,896 | `0xa105` |
| `architectural-1e6` | 1,000,000 | 55,052,464 | `0xa106` |
| `architectural-1e7` | 10,000,000 | 550,378,792 | `0xa107` |

### mep

`mep-1e5`: 100,000 entities, seed `0x3e05`, 6,756,960 bytes. Duct and pipe runs (Manhattan polylines and lines), fittings and
risers (circles), elbows (arcs), flexible duct (splines), oval sections (ellipses), hangers, and three long mains per row and
column. 46.4% line, 24.1% polyline, 15.8% circle, 8.0% trimmed curve, 3.3% B-spline, 2.3% ellipse.

### industrial

`industrial-1e5`: 100,000 entities, seed `0x1d05`, 6,731,160 bytes. Pipe racks (long runs), steel, vessels with elliptical heads,
instrument bubbles, elbows, tank outlines and cable splines. 35.1% line, 23.3% polyline, 19.9% trimmed curve (elbows and the
heads), 15.0% circle, 3.4% ellipse, 3.3% B-spline.

### huge-coordinate

`huge-coordinate-1e5`: 100,000 entities, seed `0x4c05`, 9,375,352 bytes, declared in metres. The origin sits at
(6,480,000.125, 5,900,000.25), so every |x| is above 10^6, and the detail is a millimetre (coordinates are rounded to 0.001,
and some segments are 0.003 by 0.002 long). It is a site plan: lines, closed boundaries, tree circles, curb arcs, road splines.
Doubles hold this with room to spare (the spacing at 6.5 million is about 10^-9), so the class is about what the transform
chain does to the numbers and not about the container.

### spline-heavy

`spline-heavy-1e5` and `spline-heavy-1e6` (seeds `0x5b05`, `0x5b06`; 24,413,992 and 244,437,392 bytes). 60% of the drawing
groups are one B-spline of degree 2 to 7 over 4 to 30 control points, 15% of those rational with weights between 0.5 and 2. At
10^6 that is 510,449 B-splines and 89,995 rational ones, 149,913 lines, 100,006 polylines, 99,722 trimmed curves and 49,915
ellipses. This is the class that stresses the advanced-geometry arenas.

### hatch-text

`hatch-text-1e5`: 100,000 entities, seed `0x7e05`, 1,479,896 bytes. Dense hatch and text streams with a little geometry beside them. 45% of the
drawing groups are a hatch field (a boundary and 12 to 59 diagonal lines), 40% a line of text (8 to 24 glyphs of two to four strokes each:
segments, bends, arcs, the odd dot) and 15% an architectural group. 77.0% line, 12.1% polyline, 8.1% trimmed curve, 2.8% circle.
There is no text primitive in a curve-only artifact, so text is its stroked outlines, which is what a viewer is handed.

### raster-mix

`raster-mix`: 100,000 entities, seed `0xa5a5`, 10,396,472 bytes. An architectural drawing (the model of `architectural-1e5`, another seed) laid over
the 8192 by 6144 bilevel scan of pvec#220 (the tiler of pvec#251, 257 tiles at a 512 edge, five levels), the scan stretched over the
drawing's box so every viewport sees it. The counts in the lock are the vector half; the reference reader reads that half and skips
the raster blocks of capability 21.

### repeated-blocks

`repeated-blocks-1e5`: 100,000 entities, seed `0x2b05`, 2,210,048 bytes. One complex block of 40 shapes (a frame, segments, bends, circles, arcs,
ellipses and a few splines in a 2 m square) placed 2,500 times on a 2.5 m grid, each placement a quarter turn and a millimetre offset
through `Transform2`, and written already flattened (ADR 0017). `Blocks` in `src/e12.rs` keeps the prototype and the placement list beside
the flattened entry, and the lock row carries their sizes and the digest of the placement list (`instances`), so
libviprs/libviprs#1832 can price the instanced form from the same seed.

### synthetic-scale

`synthetic-1e8`: 100,000,000 entities, seed `0x5e08`, 1,828,567,280 bytes, the architectural mix again. It is written and never read whole:
`gen_corpus -- digest` and `measure` draw it one shape at a time into the spill writer, with no spatial directory (the cells are runs of
32,768 consecutive shapes), and hash the bytes as they are laid out. It is `on_demand_only` and `writer_only` in the lock, and opening it
under `Limits::BROWSER` is refused with the entity limit named (the ignored test checks that). The digest is the same on arm64 (mercury)
and x86_64 (MARS). The MERCURY run (`tools/e12-1e8-writer.sh`, job `pvec-e12-1e8-writer`, linux-aarch64) is in `measured.csv` twice. The first row, before pvec#379, took 1,170,754 ms (about 19.5 minutes) with a peak resident set of 372,460 KiB (363.7 MiB), about 23 MiB over the bound in pvec#332 (the 256 MiB spill budget plus the writer's flat cost of about 85 MiB, 341 MiB or 349,184 KiB). About 43 MiB of that was the 48-byte note the writer kept for each advanced curve (933,755 splines in this entry), which pvec#379 moved to an external sorter. The second row, a quiet rerun on main 89b94b3 after #379, took 583,417 ms (about 9.7 minutes) with a peak of 338,588 KiB (330.7 MiB), with the same sha256 and size. That is 10,596 KiB (10.3 MiB) under the bound, so the bound stands as written and the 23 MiB overshoot no longer reproduces. The time is 2.0x faster and the peak 9 percent lower than the first row. I did not take a peak-by-phase split of this run, so what the remaining 330.7 MiB is made of is not tabulated here.

### revisions

`two-revisions` (100,000 entities, seed `0xe201`) is the architectural drawing at two source revisions: the second takes each entity from the
first with probability 9 in 10 and otherwise from a drawing of another seed, so 90,030 of its entities are the same (the lock's
`shared_with_previous`). The entry is its second revision, 1,862,648 bytes; both revisions' digests are in the row. Built for the
two-revision compile of pvec#346.

`revision-chain` (30,000 sources, seed `0xe203`) is one drawing at three revisions with a key per entity, for the stable ids of pvec#347.
A source is a single shape or a hatch of 2 to 8 lines (a derived source, 40% of them); its key is the source in the high bits and the part
in the low 16. The second revision edits 1% of the sources, erases 1% and adds 1% (300 each). The third draws the 300 erased ones again and
changes the number of parts of 300 derived sources. The entry is its third revision, 79,085 entities and 1,171,584 bytes. Every revision
row holds its entity count, digest, the digest of its keys and what changed (`revisions` in the lock); `Spec::revisions` hands the shapes
and keys to a consumer. Malformed and truncated inputs are the hostile corpus's and stay there.

## The scale ladder

The architectural plan is the ladder: nominal 10^3, 10^5, 10^6 and 10^7 entities, one model, four seeds, so a result can be
compared across tasks and across sizes. The 10^7 case is `architectural-1e7` (and `synthetic-1e8` above it, written only). It is generated on demand and never stored or
rebuilt by the default tests (`on_demand_only` in the lock). Its digest, size and cost come from `measured.csv`, one row per
platform, written by `gen_corpus -- measure architectural-1e7`:

| platform | host | generation time | peak memory (VmHWM) | sha256 |
|---|---|---|---|---|
| linux-x86_64 (native) | MARS | 19.9 s | 5,224,920 KiB | `feccefd6...a4c4b` |
| linux-aarch64 (native) | mercury (Colima VM, 6 cpus) | 60.5 s | 5,226,140 KiB | `feccefd6...a4c4b` |

The artifact is 550,378,792 bytes. Peak memory is the whole shape list plus the writer's buffers, since the writer holds the
artifact in memory, so it is dominated by the output size and not by the generator. The two hosts are different machines, so the
times are not a comparison of the architectures.

## Bit for bit, on both platforms

Every synthetic entry reproduces bit for bit from its seed on arm64 and on native x86_64.

The generator draws numbers with splitmix64 and basic arithmetic and `round` only. No sine, cosine or square root is called,
angles are whole degrees times one constant, and bounds are computed from the control hull and the circle's box, so the C
library cannot change a bit. I checked that claim on three machines. The default test rebuilds every entry up to 10^5 and
compares the digest in the lock:

| platform | what ran | result |
|---|---|---|
| macOS arm64 (the MacBook, native Apple silicon) | `cargo test -p pvec-bench` and the ignored 10^6 test, release | pass |
| linux arm64 (mercury, native) | the 10^7 measure, plus `architectural-1e5` | same digests as x86_64 |
| native x86_64 (MARS) | `cargo test -p pvec-bench` and the ignored 10^6 test, release, `--network none` | pass |

The pass counts are in the comment on the pull request that carries this file.

## Evidence classes

An entry carries its EPIC O evidence class unchanged and nothing here promotes one. The 28 known-truth entries are
`KNOWN_TRUTH_EXACT` as the registry loads them (scope `READER_MAPPING_ONLY`, no oracle), which means two open DWG readers agree
with the authored mathematics and nothing about STEP. The sixteen generated entries have `evidence_class: null`: they were made by
this repository, they are not EPIC O fixtures, and a class would claim an independent source they do not have. No entry is
`REAL_WORLD_DIFFERENTIAL` or `DUAL_ORACLE_EQUIVALENT`, because the fixture repository has none yet (`pvec#100`,
`pvec-gold-fixtures#42`). When one arrives it enters with its class and is never promoted to source truth here.

The consequence for the three drawing classes is worth saying plainly: architectural, MEP and industrial are modelled mixes,
not real drawings. Their entity mixes are my assumptions, written down above and in the lock, and a later task that wants real
drawings has to take them from EPIC O when they exist. They are listed as exclusions (`architectural-real-world`,
`mep-real-world`, `industrial-real-world`, kind `REAL_WORLD_ABSENT`) so the gap is on the record.

## Exclusions

Every one of these is out of every performance baseline, and none is also an entry (a test holds that). The reasons are in the
lock.

| name | kind | why |
|---|---|---|
| `general-affine-001`, `shear-001`, `singular-001` | QUARANTINED | the corpus could not write the probe, so there is no file and no record |
| `near-singular-001` | NOT_EMITTED | the manifest says no curve may be emitted for it (a near-singular transform is quarantined by design, and its record has no world-space curve) |
| `translation-001` | MISSING_CAPABILITY | its world-space line is at z = 2 and the profile is 2D with no implicit promotion (pvec#200) |
| `pathological-zero-length-line`, `pathological-coincident-vertices` | WRITER_REFUSAL | `HOT-25` / NP-06, the writer rejects degenerate length |
| `architectural-real-world`, `mep-real-world`, `industrial-real-world` | REAL_WORLD_ABSENT | no real-world entry exists in the fixture repository yet |

## Licence and redistribution

The known-truth entries are `PUBLIC_REDISTRIBUTABLE` in the `r0-open` manifest. The generated entries are produced by this
repository under its own licence (Apache-2.0 OR MIT) from a seed, and no byte of them is redistributed: the seed is the
distribution. Each entry's lock row repeats both statements.

## Viewports

`viewports.csv` records 200 viewports per entry (44 entries, 8,800 rows, columns `entry,index,x0,y0,x1,y1`). The first is
the whole drawing, for a cold open, and the rest cycle through half, a quarter, an eighth and a thirty-second of each side at
positions drawn from a stream seeded by the entry name. They are rounded to three decimals so the CSV round-trips exactly,
and a test recomputes the whole file from the bounds in the lock, so a later task's claim to replay the same viewport is
checkable by comparing against this file. P8.2 and P8.5 read it as is.

## Running it

```text
cargo bench -p pvec-bench --bench gen_corpus -- write              # rewrite the lock and the viewports
cargo bench -p pvec-bench --bench gen_corpus -- check              # rebuild every stored entry, compare digests
cargo bench -p pvec-bench --bench gen_corpus -- measure NAME       # one measured.csv row (Linux for peak memory)
cargo bench -p pvec-bench --bench gen_corpus -- digest synthetic-1e8 SCRATCH   # the writer-only row, no clock (about 30 minutes, 20 GB of scratch)
cargo test -p pvec-bench --release -- --ignored                    # the 10^6 digests
tools/corpus-offline.sh                                            # the same, in a plain image with no network
```

## What this does not do

It runs no benchmark (P8.2 to P8.5), tunes nothing (P8.6), authors no DWG and runs no converter (EPIC O), and decides no
correctness oracle (phase 2).
