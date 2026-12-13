# Stable entity ids

Capability 30 `identity` (issue 347, E3.8, EPIC E) gives an entity an id that survives a recompile of the same source. `EntityId` does not change: it is a dense file-local u32 (`docs/ENTITY_ID.md`), and every hot block, Tier 0 stream and component stream still indexes by it. The stable id (`StableId`, a u64) is a second, cold thing beside it, in blocks no read plan names. The capability is optional and of class component, so it can never be declared required (`NEGOTIATE-04`), and a reader that does not know it skips the blocks by name and reads the same geometry (`Effect::Uncomponented`).

## 1. The three promises

1. **Same inputs, same ids.** The same source bytes, the same conversion parameters and the same previous id map give a byte-identical artifact. With no previous map the ids are a pure function of the source.
2. **A new revision keeps the id of every entity whose key is still there.** The key comes from the producer (`libviprs/libviprs#1834`). An entity that was moved or reshaped keeps its id and is marked changed at that revision. An entity that is gone is retired.
3. **A retired id is never handed out again** in that lineage. Delete an entity and draw it again, and the new one gets a new id. A link from a retired id to a live one (a successor) exists only where the producer can prove it from keys, never from geometry. No writer makes successor links yet (section 7).

The lineage is linear. Two compiles from the same parent allocate the same new ids to different keys, and nothing in the file can stop that: the header carries the parent's artifact digest and the ordinal so a host can see it and refuse to publish the second. Keeping the line straight is the host's job.

The fork hazard in full. Compile revision 4 twice from the same revision 3, once for each of two edits. Both artifacts say `ordinal` 4, both say the same `parent`, and both allocate `next_id`, `next_id + 1` and so on to the keys they added, in different orders for different keys. An id above the old `next_id` then names one entity in one branch and another in the other. `resolve` cannot tell: it checks the lineage (the same for both) and the ordinal, and answers `Exact` or `Changed` for whichever artifact it was given, so a markup anchored in one branch resolves to the wrong entity in the other, with no error. The format does not and cannot enforce linearity. The host owns lineage linearity: it must keep one head per lineage, refuse to publish a second compile from a parent that already has a child, and compare `parent` and `ordinal` before it resolves an id read from one artifact against another. A viewer that does not check the parent chain is a viewer that can resolve `Exact` to the wrong entity.

## 2. Blocks

| kind | name | holds | when it is written |
|---|---|---|---|
| 13 | identity_header | the header below, `cell` 0, `subtype` 0, count 1, codec 0 | always |
| 14 | identity_ids | one page of `stable_id` (u64 each, little-endian) for up to 32,768 entities in `EntityId` order, then the same number of `changed_at` (u32 each), `cell` = the page index, count = entities in the page, codec 0 | from the second revision on |

Both name capability 30 and carry no bounds and no flag. The writer places them after the source revision (kind 12), as the last blocks, because the directory ascends by kind (LAYOUT-04). The first revision of a lineage writes the header and nothing else: its ids are allocated in `EntityId` order from zero, so the stable id of an entity is its `EntityId` and both would say what the hot blocks already say.

The header is 96 bytes, little-endian, and is held to LIMIT-20 (`max_identity_header_bytes`, 1,024 in both presets) from its directory entry before a byte is fetched.

| offset | bytes | field |
|---|---|---|
| 0 | 2 | `version`, 1 |
| 2 | 2 | `scheme`: the producer's key scheme, in the provenance stream's source kind namespace |
| 4 | 4 | `ordinal`: 0 for the first revision, +1 per compile in the lineage |
| 8 | 8 | `next_id`: every id below it was allocated at some point, none at or above it |
| 16 | 16 | `lineage`: SHA-256 of the scheme (u16, little-endian) and the seed of the first revision, first 16 bytes |
| 32 | 32 | `parent`: the artifact digest of the revision this one was compiled from, zero at ordinal 0 |
| 64 | 32 | `id_map`: SHA-256 of the id map this compile wrote |

Pages are row-per-column, not delta coded: the container codec is 0 for these blocks in this step (section 7).

## 3. The id map

What the next compile needs and no reader does: per entity the key, an 8 byte content digest, the id and `changed_at`. It is a sorted byte string the producer keeps beside the artifact, named in the header by its SHA-256, so a compile refuses a map that is not the parent's. It is derived data: the keys are a function of the source and the ids are in the artifact, so a lost map is rebuilt from the two (`identity::id_map`).

| offset | bytes | field |
|---|---|---|
| 0 | 4 | magic `PVIM` |
| 4 | 2 | version, 1 |
| 6 | 2 | scheme |
| 8 | 4 | ordinal |
| 12 | 8 | `next_id` |
| 20 | 16 | lineage |
| 36 | 4 | record count |
| 40 | | records, strictly ascending by key bytes: `key_len` u16 (1 to 1,024), key, digest u64, id u64, `changed_at` u32 |

## 4. Allocation

`identity::carry` joins the keys it was given with the previous map by exact key bytes in one merge. A key that is in the map keeps its id, and keeps its `changed_at` when its content digest is equal; a different digest sets it to this revision's ordinal. A key that is not in the map gets `next_id`, in ascending `EntityId` order, so allocation is a function of the inputs, and is born with `changed_at` equal to the ordinal. Keys in the map that were not given are retired, which costs nothing to record: an id below `next_id` that no live entity holds is retired by definition. An overflow of the u64 or the u32 ordinal is a refusal (IDENT-11), never a wrap.

## 5. Answers

`IdentityTable::resolve(lineage, seen, id)`, for an id read at revision `seen` of `lineage`:

* live and `changed_at <= seen`: `Exact`. Live and changed later: `Changed`.
* not live and below `next_id`: `Gone` (`Successor` once a writer records one).
* another lineage, an id at or above `next_id`, a `seen` above this artifact's ordinal, or an artifact with no identity section: `Unknown`.

Nothing is ever answered by position.

The edge to know about: an id that was born after `seen` answers `Changed`, not `Unknown`. A reader holding an id from revision 3 and an artifact at revision 5 finds an id allocated at revision 4 live with `changed_at` 4, which is above `seen`, so the answer is `Changed(entity)`. `Unknown` is for an id at or above `next_id`, another lineage, or a `seen` above the artifact's ordinal, so a `Changed` for an id the reader never held is possible if the host hands in an id it did not read at `seen`. The answer is a function of `changed_at` and `seen` only; `resolve` does not know whether the id existed at `seen`.

## 6. Rules

Reader rules refuse the section as a whole, never the file: every id of the artifact then answers `Unknown`, and the geometry opens.

| rule | meaning |
|---|---|
| IDENT-01 | a header that contradicts itself or the file: a parent at ordinal 0, `next_id` below the number of entities, or at ordinal 0 not equal to it |
| IDENT-02 | an id at or above `next_id`, or held by two entities |
| IDENT-03 | id pages that disagree with the file: the sum of their counts is not the number of entities, a page whose cell is not its index or is short and not last, a length that is not 12 bytes an entity, pages at ordinal 0, or a first revision whose ids are not its entity ids |
| IDENT-04 | a `changed_at` above the header's ordinal |
| IDENT-06 | (writer) a key given twice in one compile, an empty key, or one over 1,024 bytes |
| IDENT-07 | (writer) a previous map of another lineage or scheme, or one whose digest is not the one the parent's header names |
| IDENT-09 | bytes that end early, a version this reader does not know, or bytes after the end |
| IDENT-10 | a second kind 13 block, or a kind 13 or 14 entry with a `subtype` or flag set, or a kind 13 entry with a `cell` |
| IDENT-11 | (writer) more ids than a u64 holds, or more revisions than a u32 counts |
| LIMIT-20 | the header block is stored as, or decodes to, more than `max_identity_header_bytes` |

The writer refuses a table a reader would refuse as `WRT-20`, carrying the `IDENT-NN` rule (the table is checked when it is built, and against the number of entities when the artifact is sealed).

## 7. What this step does not do

This is the container half: the `StableId` type, the header, the id pages, the id map, the carry, the answers, the capability and the limit. These are the remaining steps of libviprs/pvec#347: the facade calls (`PvecWriter::identity`, `push_keyed`, `PvecReader::identity`, `stable_ids`, `resolve`, `identity_ranges`) and IDENT-08; the lookup pages and index block (a reader here reads every id page and builds the lookup in memory); the successor records; delta coding of the pages; the spill-backed merge of the keys with the previous map; the embedded map option and `pvec identity rebuild`; the fuzz targets and the conformance case; and the leaf-aligned or Hilbert-ordered page layout section 8 argues for.


## 8. Cost rows, counted

These are counts, not timings, so any host gives the same numbers. The rows are `docs/bench/identity-counts.csv`, and `crates/pvec-bench/tests/issue_e38_identity_counts.rs` rebuilds them from the committed corpus and fails when the file differs.

**Viewport reads: +0 bytes and +0 ranges.** `crates/pvec-stream/tests/issue_e38_not_planned.rs` writes one drawing with and without a second-revision identity section (a 6,400 entity drawing with and without Tier 0, and the 1,000,000 entity `rooms-1m`), plans the zoom script with and without a prefetch margin, tiered and untiered, and executes every plan. Every payload block has the same stored length, decoded length and checksum, the plans are equal request for request, the ranges fetched after the open are equal in number, length and (up to the directory growth) offset, and none of them touches a kind 13 or kind 14 block. What identity does cost at the open is the directory: 64 bytes for each of the 1 + one per 32,768 ids entries.

**Bytes per entity of the id pages**, second and later revisions, on the committed `two-revisions` and `revision-chain` corpora (the real keys of the generator, a content digest of the shape bounds). Codec 0 is what is written today. Deflate is the container's own deflate (level 6) over each page, stored raw when it is not smaller. Delta is a zigzag LEB128 delta of the ids against the previous entity and a LEB128 `changed_at`, and delta+deflate is deflate over that. Page encoding 1 is not specified yet, so the delta rows are a count of one reasonable layout, not a promise.

| entry | entities | artifact B/entity (identity off) | codec 0 B/entity | deflate B/entity | delta B/entity | delta+deflate B/entity | codec 0 share | deflate share | delta+deflate share |
|---|---|---|---|---|---|---|---|---|---|
| two-revisions@r1 | 100000 | 18.63 | 12.00 | 1.68 | 2.00 | 0.10 | 64.4% | 9.0% | 0.5% |
| revision-chain@r1 | 77969 | 14.83 | 12.00 | 1.54 | 2.00 | 0.02 | 80.9% | 10.4% | 0.2% |
| revision-chain@r2 | 79085 | 14.81 | 12.00 | 1.59 | 2.03 | 0.09 | 81.0% | 10.7% | 0.6% |

**Pages touched per viewport box selection.** The 200 recorded viewports of each corpus entry (the first is the whole drawing and is listed apart), every entity whose bounds meet the box counts as selected, and a page is touched when any selected entity has its id on it. `entity_order` is the layout of today (pages follow `EntityId`, which is conversion order, here the generator's order). `hilbert_order` is the alternative of assigning ids in Hilbert order of the entity centre. The cells are the mean fraction of the id pages touched.

| entry | id pages | arm | half side | quarter side | eighth side | 1/32 side | all 199 boxes |
|---|---|---|---|---|---|---|---|
| architectural-1e5 | 4 | entity_order | 90.8% | 66.5% | 46.0% | 35.0% | 59.4% |
| architectural-1e5 | 4 | hilbert_order | 77.6% | 54.5% | 43.0% | 35.0% | 52.4% |
| mep-1e5 | 4 | entity_order | 89.3% | 69.5% | 55.5% | 40.5% | 63.6% |
| mep-1e5 | 4 | hilbert_order | 80.1% | 63.5% | 52.0% | 42.5% | 59.4% |
| industrial-1e5 | 4 | entity_order | 90.3% | 62.0% | 53.5% | 40.5% | 61.4% |
| industrial-1e5 | 4 | hilbert_order | 78.6% | 65.0% | 46.5% | 40.0% | 57.4% |
| spline-heavy-1e5 | 4 | entity_order | 69.9% | 49.0% | 34.5% | 27.5% | 45.1% |
| spline-heavy-1e5 | 4 | hilbert_order | 77.0% | 46.5% | 34.5% | 28.5% | 46.5% |
| architectural-1e6 | 31 | entity_order | 66.0% | 32.5% | 18.8% | 10.0% | 31.6% |
| architectural-1e6 | 31 | hilbert_order | 52.1% | 24.1% | 15.4% | 9.1% | 25.0% |
| spline-heavy-1e6 | 31 | entity_order | 55.7% | 30.5% | 17.4% | 7.2% | 27.6% |
| spline-heavy-1e6 | 31 | hilbert_order | 50.6% | 21.5% | 10.2% | 4.9% | 21.6% |

Read this loudly: a typical box select touches well over 25% of the id pages in the layout of today. At 1e5 entities (4 pages) every size class of box is above 25%, and at 1e6 entities (31 pages) the mean over the 199 boxes is 31.6% and 27.6% in entity order, and a quarter-side box touches 32.5% and 30.5%. Hilbert order brings the 1e6 means to 25.0% and 21.6%, which is not a margin. The generator's order is not a converter's order, and a real drawing converted in layer or handle order may be better or worse, so this is the count the 25% rule asked for and not a measurement of any real DWG. By the rule it decides: capability 30 is provisional, not final, in 0.2.0 until the page order is chosen.
