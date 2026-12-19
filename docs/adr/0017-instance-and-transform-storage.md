# ADR 0017: Instance and transform storage

Status: Accepted, 2026-10-31 (proposed 2026-10-25). Decides #120. Ratified by Rom with ADR 0018, which amends it below. Builds on ADR 0001 (the profile is
for flattened drawings), ADR 0012 / #49 (what a transform does to a curve) and the no-silent-approximation
rule of #37.

## Context

Seven `r0-open` fixtures are refused by the canonical generator: `nested-blocks-001`,
`nonuniform-scale-circle-001`, `nonuniform-scale-rotated-001`, `reflection-001`, `rotation-irrational-001`,
`translation-001` and `uniform-scale-001`. Each keeps an instance plus a 3D matrix, and its structural
assertion `TRANSFORM_PRESERVED` says the matrix and its determinant survive as written. The container holds
neither an instance nor a transform: every record is `CURVE_ONLY`. #49 settled the geometric half (a
transform applied to a curve, and the promotion table). The storage half was never decided, so the generator
refuses the fixtures rather than emit the world-space curve, which would pass `WORLD_SPACE_RESULT` and fail
`TRANSFORM_PRESERVED`.

The charter in #1 already leans one way: `.pvec` is a container for flattened 2D drawings, deduplication is
a non-goal, a distinct DWG entity class is not a reason for a distinct type, and `libviprs` (EPIC N) maps
sources into the public semantic API. An INSERT is a source construct.

## Options

| question | options | evidence |
|---|---|---|
| what the artifact holds | A. curves only (curve-only): an instance is flattened to its world-space curves by the source mapping. B. an instance stream: a block table, a reference per instance and a 2x3 matrix stored as authored bits. C. the matrix as a component stream on the transformed curve | A is what every record is today and costs nothing new. B needs a block table, reference resolution with a depth limit and a cycle rule in every reader, and the viewer has to resolve instances to draw them (the spatial index of ADR 0005 is over world-space extents). `nested-blocks-001` is three levels deep, which C cannot express: a stream on a curve carries one matrix, not a chain of block references, so C only holds a single level and loses nesting |
| the structural assertion | A. `TRANSFORM_PRESERVED` stays in the corpus as a check on the container. B. it is a check on the source mapping (libviprs), and the corpus tags it so | under A the corpus would demand a capability the profile does not claim. Under B each of the seven fixtures keeps a geometric assertion that this repository can generate and check exactly |
| exactness | A. flatten with `Transform2` (ADR 0012). B. store both | ADR 0012 applies the matrix with no tessellation and refuses a singular map, so the world-space curve is derived, not approximated. A reflection or a non-uniform scale keeps its kind (a circle becomes an ellipse, #49) |

## Decision

Option A in the first row, B in the second, A in the third. PVec stays curve-only: an artifact holds no
block table, no instance and no transform. Flattening an instance is the source mapping's job (EPIC N),
done with `pvec-geometry`'s transforms, and the matrix and its determinant are checked there against the
source, not in the container.

For the seven fixtures: `WORLD_SPACE_RESULT` is generated from the world-space curve and checked exactly.
`TRANSFORM_PRESERVED` is re-tagged in `libviprs/pvec-gold-fixtures` as a source-mapping assertion. Until that
lands the generator keeps refusing them and its message cites this ADR.

## Consequences

* No change to the container, the capability registry or any reader. The seven refusals stay until the
  corpus is re-tagged, then they become seven generated fixtures.
* A consumer that wants to know a drawing used blocks cannot learn it from the artifact. That is the
  trade: the file is smaller to read and simpler to verify, and it is larger on disk than one that shares
  a block (deduplication is a non-goal in #1).
* Both follow-ups are done (#200): the corpus re-tagged `TRANSFORM_PRESERVED` as `SOURCE_MAPPING` (gold `1df9d1b`),
  and the generator emits the world-space curve for six of the seven when the record carries that assertion.
  `translation-001` is still refused: its world-space line is at z = 2 and the profile is 2D with no implicit
  promotion, which is a different gap from this ADR's.

## Amendment 2026-10-31: the curve-only rule is for geometry

ADR 0018 (raster graphics inside a PVec artifact) is the one exception to "PVec stays curve-only", and I say so here
without rewriting the Decision above. The rule stands for **geometry**: an artifact holds no instance, no block
table and no transform on a curve, and every entity is a curve. A raster placement is not an entity.

The exactness argument is why a transform is stored for pixels and not for curves. Flattening a curve through a
`Transform2` is exact (ADR 0012): the world-space curve is derived, not approximated, so storing the matrix buys
nothing. Pixels have no such flattening: resampling them into source space is lossy and cannot be undone, so ADR 0002's
authored-bits rule points the other way: keep the bytes and carry the 2x3 map. The other two reasons for refusing a transform still hold:
tiles stay out of the spatial index, and a viewer applies one affine per raster, never a tree of instances.

## Amendment 2026-10-31: translation-001 is refused by design

Rom delegated the call on `translation-001` and I decided it from the spec: it stays refused, and the corpus
count is **28 of 30**. Its record translates a line by (3.5, -1.25, 2), so the world-space line sits at z = 2.
`ISO_PROFILE.md` says everything is two-dimensional and that there is no implicit `z = 0` promotion (and lists any 3D
coordinate list as out of the profile), NP-18 and ADR 0001 say the same. The only way to emit the fixture would be to
drop z, which is a silent approximation (#37) and would make the artifact disagree with the record's own
`WORLD_SPACE_RESULT`. The gold fixture is a 3D probe of the source mapping (`SOURCE_MAPPING`), and that check belongs
to libviprs, not to the container. This is a different gap from the instance storage this ADR decides, and I did not
close it by widening the profile.

The two refusals in the 30 registered fixtures are therefore both by design: `near-singular-001` (the manifest says no
curve may be emitted) and `translation-001` (off the drawing plane). A consumer gate counts 28 emitted of 30, with
those two named, and the three quarantined probes outside the 30. If the profile ever gains a third coordinate, or the
fixture is re-authored in plane, this reopens; Rom can overrule it now by saying which of the two to change.

## Amendment 2026-12-13: the instanced form, priced

The reversal threshold below asked for a measurement, and E-D11 (#415) parked the instance stream until libviprs priced it. libviprs did that in E3.3b (libviprs#1843, its PRs #1866 and #1880): a byte model over the flattener's counters, and a count-only viewport model. I am recording what it says, including the part that goes the other way.

The model: a flattened artifact is a fixed header plus about 1.7 bytes a leaf. An instanced artifact stores each top-level leaf and each prototype leaf at that rate, plus 48 bytes a placement and 16 bytes for the reference table, same codec. The 48 bytes is the figure #415 started from, not a measured one, because there is no instanced writer. The flattened side was checked against one hand-built case (2.69% and 1.70% off, inside the 5% asked for).

The first pass priced a placement for every instance the flattener opened. That overcounts: a nested INSERT lives once in its block definition, not once per instance of the outer block. So there are two pricings, and the table has both. Flattened over instanced, so a figure under 1 means the instanced form is bigger:

| input | flattened bytes | instanced, every instance | instanced, nested stored once |
|---|---|---|---|
| `block_heavy` (synthetic, 22,440 leaves, 8 blocks, depth 8) | 38,056 | 539,267 (0.07, about 14x bigger) | 3,491 (10.90, about 10.9x smaller) |
| `g13_many_inserts` (real, 30,000 entities, 10,000 INSERTs) | 46,704 | 480,685 (0.10) | 480,685 (0.10) |
| `sample_AC1018` (real, 318 entities, 27 INSERTs) | 4,288 | 5,440 (0.79) | 5,440 (0.79) |
| `simple`, `paper_space`, `spline_heavy` (synthetic, no INSERTs) | 33,520 to 1,872,248 | 1.00 | 1.00 |

Is the 3x line met? On the letter of it, yes, once: the synthetic `block_heavy` cell is 10.9 times smaller instanced under the favourable pricing, and the unfavourable pricing says the opposite by about 14 times, so the merged byte model alone could not call it. On the spirit of it, no. No real drawing gets near 3x: the two with block reuse come out larger instanced under both pricings, because a 48 byte placement costs more than the 1.5 to 1.7 bytes a flattened leaf costs and those drawings have about as many placements as leaves to save. `block_heavy` is deep regular nesting generated to stress the flattener, and its flattened form is 38,056 bytes, so the saving is 34,565 bytes, which matters to no streaming budget. The threshold below has two parts (a measured drawing over 3x, and size that matters to the streaming budget) and nothing measured meets both. The viewport model agrees: every window of `block_heavy` reads all 16 prototype leaves and about half as many placements as the flattened form reads leaves, at 48 bytes against 1.7, plus a transform for every leaf the flattened form reads for free. On bytes read the instanced form wins no window. The time column is not priced, it waits for the per-transform cost of libviprs/pvec#334.

Decision: the Decision section stands. PVec stays curve-only and I am not reopening it. The reasons are the real drawings (larger instanced under both pricings) and the viewport counts (no win on bytes read), not the synthetic cell, which I am recording as the one case that goes the other way.

#415 stays open with a design note, because the line is crossed on one input and the time column is still missing. What would reopen this ADR: a measured real drawing over 3x under the nested-stored-once pricing with the size mattering to a budget, or a time column from #334 that shows the instanced form winning a window. If that happens, the stream starts from these rules and nothing else: it keeps the identity keys of #347, the 48 bytes gets replaced by the size of a prototype writer's actual placements (a compressed matrix would be smaller), and the depth limit and the cycle rule are written first, as the threshold already says.

## Amendment 2026-12-14: the time column, priced

The 2026-12-13 amendment left one column open, time, until the per-transform cost of #334 landed. It has landed (`docs/bench/geometry.csv`, linux-aarch64, MERCURY, one A/A pair behind it), so I am pricing it here. There is still no instanced writer or reader, so this is a model built from rows that were measured, not a measured instanced read.

What a transform costs per curve, in ns, identity against `rotation-scale` (the dearest of the five transforms; the other three stay at the identity figures), with the cost of tessellating the same curve at 0.5 px:

| curve | point_at, identity / rotation-scale | bounds, identity / rotation-scale | tessellate, 0.5 px |
|---|---|---|---|
| line | 5.6 / 5.6 | 15.5 / 15.3 | 137 |
| polyline | 3.6 / 3.6 | 18.1 / 18.2 | 59 |
| circle | 20.9 / 20.7 | 76.3 / 112.2 | 17,094 |
| ellipse | 21.1 / 20.9 | 76.8 / 112.3 | 18,592 |
| trimmed | 19.7 / 19.7 | 58.7 / 94.2 | 12,230 |
| composite | 29.0 / 28.9 | 190.7 / 244.4 | 24,391 |
| bezier | 23.0 / 22.9 | 103.3 / 130.2 | 19,157 |
| bspline3 | 26.2 / 26.1 | 14.8 / 14.9 | 41,058 |
| bspline7 | 122.6 / 122.4 | 18.7 / 18.8 | 114,902 |
| nurbs | 46.9 / 47.0 | 13.2 / 13.2 | 49,457 |

No transform moves `point_at` or `derivative`. Only bounds move, and only for circle, ellipse and trimmed (+36 ns), bezier (+27 ns) and composite (+54 ns). Against the 12,000 to 24,000 ns that tessellating those same curves costs, the transform is 0.3 percent of the work or less.

That is the wrong place to look for a win, though, because the transform is not what separates the two forms. A window draws the same leaves either way, so tessellation and evaluation cost the same. What differs is what the reader has to decode and resolve first. Per flattened leaf drawn, the flattened form decodes 1.7 bytes. The instanced form decodes about half a placement of 48 bytes (the ratio of the viewport model of the last amendment), 24 bytes, and then applies one transform per leaf. At the decode speeds of `docs/bench/PROFILES.md` (2,246 MB/s for lz4 and 409 MB/s for deflate on the same host) that is 0.8 ns against 10.7 ns for lz4 and 4.2 ns against 59 ns for deflate, plus up to 54 ns of bounds work for the transform, plus the 16 prototype leaves that every window of `block_heavy` reads on top. The instanced form is slower on every window by at least that margin, and the saving it is meant to buy (bytes) does not exist per window either, as the byte column said.

So the time column does not show the instanced form winning any window, and the line that would reopen this ADR is not crossed: no measured real drawing over 3x, no window won on bytes, none on time. The Decision stands, PVec stays curve-only, and E-D11 (#415) closes with this note. If a prototype writer ever stores placements well under 48 bytes, or a real drawing with deep reuse is measured over 3x, the rules of the last amendment still say how to start.

## Reversal threshold

Reopen this if a measured drawing is much larger flattened than as blocks (say more than 3x on the same
fixture on native x64) and the size matters to the streaming budget, or if the viewer needs to select or
edit a block as a unit. Then B is the option to take, with a depth limit and a cycle rule written first.

## Amendment 2026-12-17: the time column, re-read on the quiet rows

The 2026-12-14 amendment priced the transform from one A/A pair. The quiet rows of G3.1 (`docs/bench/g31/baseline/linux-aarch64/geometry.rows.csv`, run `20261216T161042Z-b3f8a970d5d6e9d30707c99df0dbdaea27a6c705-db959c6e`) moved two of its figures, so I fixed them here. The ns the transform adds to `bounds` (identity to `rotation-scale`) are now line +5.0, circle +34.5, ellipse +33.3, trimmed +55.5, composite +44.5, bezier +71.9, and about zero for polyline and the splines. The "up to 54 ns of bounds work" of the last amendment is up to 72 ns, and the mean over the ten curves is 24.7 ns. Tessellating the curves that move by more than a few ns (circle, ellipse, trimmed, composite, bezier) costs 11,159 (trimmed) to 71,055 ns (bezier) at 0.5 px on the same rows, so for them the transform is at most 0.5 percent of the work, not 0.3. The line is the exception: its +5.0 ns is 3.8 percent of its 131.5 ns of tessellation, which is 5 ns either way and does not move the conclusion.

With those four costs (`flat_leaf_read` 5.46 ns, `placement_read` 3.41, `prototype_leaf_read` 29.09, `transform` 24.69), the viewport model in libviprs (`docs/pvec-benchmarks.md`, libviprs/libviprs#1914) prices the instanced form per curve kind and gives a range per drawing. `block_heavy` draws only lines, so it is 1.2 to 4.9 times the flattened one in every window (1.24 with the transform at the line's own 5.04 ns, 4.8 to 4.9 with the ten-curve mean of 24.69), `g13_many_inserts` is 1.1 to 4.7 times, and `sample_AC1018` is 6.1 to 9.7 times (6.1 when prototype and flat leaves are priced the same way). Still no window won on time and none on bytes, so the line that reopens this ADR is not crossed and the second amendment stands. This is still a model: there is no instanced writer or reader, and a placement read is priced as the indirection a prototype adds to one evaluation.

## Amendment 2026-12-19: repeated-blocks-1e5, priced

The three amendments above priced the synthetic cells and the two real drawings of libviprs. They left out `repeated-blocks-1e5`, the entry I made in E1.2 (#332) for exactly this question, because it is stored here as entities and cannot go through libviprs's flattener. libviprs/libviprs#1837 priced it from the generator instead, with the same byte model and the same recorded costs (the table is in libviprs `docs/pvec-benchmarks.md`). Nothing in it is timed.

One block of 40 shapes placed 2,500 times, already flattened (100,000 leaves):

| | flattened | instanced |
|---|---|---|
| stored bytes | 2,210,048 as written | 123,128 (prototype written alone 3,112, plus 2,500 x 48, plus 16) |
| flattened over instanced | | 17.95 |
| bytes read over the recorded script (200 windows) | 43,823,484 | 3,001,904 (fewer in 199 of 200 windows) |
| time over the script, us, at the recorded costs | 10,830 | 49,362 (slower in all 200 windows, 4.5 to 6.3 times) |

Deflate on the hot blocks does see the repetition: 2,500 independent copies of the prototype would be 7,780,000 bytes, so it recovers a factor of 3.5. The instanced form is still 17.95 times smaller on top of that. The 48 bytes a placement is still the figure from #415 and not a measured one. The time column uses the four recorded rows of the 2026-12-17 amendment with the transform at the ten-curve mean (24.69 ns). Priced at a line's own 5.04 ns the whole-extent window comes out at 0.94, the script as a whole at 0.96, and the instanced form wins 100 of 200 windows on time (every window over about 87 placements), which taken alone is the reopen line. That price does not describe this entry: 62.5 percent of its leaves are not lines, and priced by its own mix of curves from the per-curve rows the transform averages about 13.8 ns against 9.95 ns for a flattened read, so the instanced form is about 1.4 times slower in every window, and it wins none at the ten-curve mean either. It is a model, because there is still no instanced reader.

Decision: the Decision section stands, and I am not reopening it. This is the second input, after `block_heavy`, that goes the other way on bytes, and it is the stronger one: 17.95 times, and 199 of 200 windows read fewer bytes. The reversal threshold, as libviprs/libviprs#1837 words it, is over 3x on real drawings or a viewport win, and the ADR adds that the size has to matter to a budget. This entry is synthetic, built as a stress case for repeated blocks, so it is not a real drawing, which is the leg this decision rests on; pvec defines no streaming budget figure, so I do not lean on its 2.2 MB. No window is won on time at the prices that describe it, and the two real drawings are still smaller flattened. Note that bytes read is not a reopen criterion, even though the 2026-12-13 Decision gave no win on bytes read as one of its reasons; I am saying that outright because for this entry that reason flips. What would reopen it is unchanged from the 2026-12-13 amendment: a measured real drawing over 3x under the nested-stored-once pricing with the size mattering to a budget, or a time column that shows the instanced form winning a window. A real drawing with reuse as regular as this one would do it, and none in the corpus is.
