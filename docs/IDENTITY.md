# Stable entity ids

Capability 30 `identity` (issue 347, E3.8, EPIC E) gives an entity an id that survives a recompile of the same source. `EntityId` does not change: it is a dense file-local u32 (`docs/ENTITY_ID.md`), and every hot block, Tier 0 stream and component stream still indexes by it. The stable id (`StableId`, a u64) is a second, cold thing beside it, in blocks no read plan names. The capability is optional and of class component, so it can never be declared required (`NEGOTIATE-04`), and a reader that does not know it skips the blocks by name and reads the same geometry (`Effect::Uncomponented`).

## 1. The three promises

1. **Same inputs, same ids.** The same source bytes, the same conversion parameters and the same previous id map give a byte-identical artifact. With no previous map the ids are a pure function of the source.
2. **A new revision keeps the id of every entity whose key is still there.** The key comes from the producer (`libviprs/libviprs#1834`). An entity that was moved or reshaped keeps its id and is marked changed at that revision. An entity that is gone is retired.
3. **A retired id is never handed out again** in that lineage. Delete an entity and draw it again, and the new one gets a new id. A link from a retired id to a live one (a successor) exists only where the producer can prove it from keys, never from geometry. A writer makes one only through `identity::prove_successors`, which takes the old key and the new key of each link and checks both maps (section 8).

The lineage is linear. Two compiles from the same parent allocate the same new ids to different keys, and nothing in the file can stop that: the header carries the parent's artifact digest and the ordinal so a host can see it and refuse to publish the second. Keeping the line straight is the host's job.

The fork hazard in full. Compile revision 4 twice from the same revision 3, once for each of two edits. Both artifacts say `ordinal` 4, both say the same `parent`, and both allocate `next_id`, `next_id + 1` and so on to the keys they added, in different orders for different keys. An id above the old `next_id` then names one entity in one branch and another in the other. `resolve` cannot tell: it checks the lineage (the same for both) and the ordinal, and answers `Exact` or `Changed` for whichever artifact it was given, so a markup anchored in one branch resolves to the wrong entity in the other, with no error. The format does not and cannot enforce linearity. The host owns lineage linearity: it must keep one head per lineage, refuse to publish a second compile from a parent that already has a child, and compare `parent` and `ordinal` before it resolves an id read from one artifact against another. A viewer that does not check the parent chain is a viewer that can resolve `Exact` to the wrong entity.

## 2. Blocks

| kind | name | holds | when it is written |
|---|---|---|---|
| 13 | identity_header | the header below, `cell` 0, `subtype` 0, count 1, codec 0 | always |
| 14 | identity_ids | one page of `stable_id` (u64 each, little-endian) for up to 32,768 entities in `EntityId` order, then the same number of `changed_at` (u32 each), `cell` = the page index, count = entities in the page, codec 2 (deflate) when that is smaller than the page and codec 0 when it is not | from the second revision on |
| 15 | identity_lookup | rows of (stable id, entity) in id order, `cell` = the page index, section 8 | from the second revision on, when header flag bit 0 is set |
| 16 | identity_index | the first id of each lookup page, then the successor and weak counts, `cell` 0, section 8 | with the lookup pages |
| 17 | identity_map | one page of the id map, up to 32,768 records in key order, `cell` = the page index, section 10 | when header flag bit 3 is set |

All of them name capability 30 and carry no bounds and no flag. The writer places them after the source revision (kind 12), as the last blocks, because the directory ascends by kind (LAYOUT-04). The first revision of a lineage writes the header and nothing else, unless the producer names weak ids (section 8): its ids are allocated in `EntityId` order from zero, so the stable id of an entity is its `EntityId` and both would say what the hot blocks already say.

The header is 128 bytes, little-endian, and is held to LIMIT-20 (`max_identity_header_bytes`, 1,024 in both presets) from its directory entry before a byte is fetched.

| offset | bytes | field |
|---|---|---|
| 0 | 2 | `version`, 1 |
| 2 | 2 | `scheme`: the producer's key scheme, in the provenance stream's source kind namespace |
| 4 | 4 | `ordinal`: 0 for the first revision, +1 per compile in the lineage |
| 8 | 8 | `next_id`: every id below it was allocated at some point, none at or above it |
| 16 | 16 | `lineage`: SHA-256 of the scheme (u16, little-endian) and the seed of the first revision, first 16 bytes |
| 32 | 32 | `parent`: the artifact digest of the revision this one was compiled from, zero at ordinal 0 |
| 64 | 32 | `id_map`: SHA-256 of the id map this compile wrote |
| 96 | 2 | `page_encoding`: 0 rows (the layout of kind 14 above), 1 delta (the id pages of kind 14, section 2). Any other value is IDENT-09 |
| 98 | 2 | reserved, written as zero, not read |
| 100 | 4 | `flags`: bit 0 lookup pages (kind 15) and the index (kind 16) are present, bit 1 successor records are in the index, bit 2 a weak list is in the index, bit 3 the id map is kept in the artifact (kind 17). Bits above 3 are not read |
| 104 | 24 | reserved, written as zero, not read |

The version stays 1: a reader still refuses another version and a length other than 128, but a flag or a use of the reserved bytes added later is not a version change, because a reader that does not know it reads nothing from it. Nothing has been released with capability 30 in the 96 byte layout, so the wider header is the layout of version 1.

With page encoding 1 a kind 14 page holds two columns of `count` values each, the stable ids and then the `changed_at` revisions, in `EntityId` order. Each column is a list of groups. A group is a difference and a run length, both little-endian base 128 varints of at most ten bytes: the difference is taken from the value before it in the column (the first from zero, as a wrapping 64 bit difference) and zigzag mapped to an unsigned number, and the run length (1 or more) says how many values in a row step by that difference. A column of ids that follow one another is one group. The run lengths of a column add up to `count` exactly. The decoded page is the two columns and nothing else, and a page that ends early, runs on, has a varint over ten bytes, a run of nothing or a run past the count, or a revision that does not fit a u32, is IDENT-03. A writer stores a page deflated only when that is smaller and the page expands by no more than 32 times, the ceiling of the browser preset, so a page that folds away almost completely (an artifact whose ids all carry over) is stored as the few bytes it is and every preset can open it. A table that leaves the field at 0 writes the page it always did. With page encoding 0 the id pages are rows. Each page is stored deflated when that is smaller and raw when it is not, the same rule the Tier 0 and hot blocks follow, and the reader decodes by the entry's codec. A rows page decodes to 12 bytes an entity and IDENT-03 holds it to that.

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
* not live and below `next_id`: `Successor` when the index holds a record for it, `Gone` when it does not.
* another lineage, an id at or above `next_id`, a `seen` above this artifact's ordinal, or an artifact with no identity section: `Unknown`.

Nothing is ever answered by position.

The edge to know about: an id that was born after `seen` answers `Changed`, not `Unknown`. A reader holding an id from revision 3 and an artifact at revision 5 finds an id allocated at revision 4 live with `changed_at` 4, which is above `seen`, so the answer is `Changed(entity)`. `Unknown` is for an id at or above `next_id`, another lineage, or a `seen` above the artifact's ordinal, so a `Changed` for an id the reader never held is possible if the host hands in an id it did not read at `seen`. The answer is a function of `changed_at` and `seen` only; `resolve` does not know whether the id existed at `seen`.

## 6. Rules

Reader rules refuse the section as a whole, never the file: every id of the artifact then answers `Unknown`, and the geometry opens.

| rule | meaning |
|---|---|
| IDENT-01 | a header that contradicts itself or the file: a parent at ordinal 0, `next_id` below the number of entities, or at ordinal 0 not equal to it |
| IDENT-02 | an id at or above `next_id`, or held by two entities |
| IDENT-03 | id pages that disagree with the file: the sum of their counts is not the number of entities, a page whose cell is not its index or is short and not last, a rows page that is not 12 bytes an entity or a delta page that is not two columns of `count` values, pages at ordinal 0, or a first revision whose ids are not its entity ids |
| IDENT-04 | a `changed_at` above the header's ordinal |
| IDENT-05 | a successor record whose retired id is live, at or above `next_id` or repeated, whose successor is not held by a live entity, or that is out of order in a table |
| IDENT-06 | (writer) a key given twice in one compile, an empty key, or one over 1,024 bytes |
| IDENT-07 | (writer) a previous map of another lineage or scheme, or one whose digest is not the one the parent's header names |
| IDENT-08 | (writer) some entities pushed with a key and some without, a key with no `identity` call, entity ids that do not run from 0 to n-1, successor links (`PvecWriter::successors`) or weak keys (`PvecWriter::weak`) on a writer with no `identity` call, or on a spilling writer in either call order |
| IDENT-09 | bytes that end early, a version this reader does not know, a header that is not 128 bytes, a page encoding above 1, or bytes after the end |
| IDENT-10 | a second kind 13 block, or a kind 13 to 16 entry with a `subtype` or flag set, or a kind 13 or 16 entry with a `cell` |
| IDENT-10 (index) | a header that sets flag bit 1 or 2 with no kind 16 entry |
| IDENT-11 | (writer) more ids than a u64 holds, or more revisions than a u32 counts |
| IDENT-12 | map pages that disagree with the header: bit 3 clear with a kind 17 entry, a cell that is not its page's index, a page that is empty, over 32,768 records or short and not last, counts that do not add up to the entities, or bytes that are not the map whose SHA-256 the header names |
| IDENT-13 (from 0.2.1) | a weak list that is not strictly ascending in a table, names an id no entity holds, or sits in an index block whose header leaves flag bit 2 clear |
| LIMIT-20 | the header block is stored as, or decodes to, more than `max_identity_header_bytes` |

The writer refuses a table a reader would refuse as `WRT-20`, carrying the `IDENT-NN` rule (the table is checked when it is built, and against the number of entities when the artifact is sealed). A writer with a memory budget (the spill writer) refuses a table handed to it whole (`SpillWriter::identity`) over more entities than `budget / CARRY_BYTES_PER_ENTITY` (350 bytes an entity, the estimate of what `carry` holds with 22-byte keys) as `WRT-21`. Identity at any number of entities goes through the spilled carry of section 11 instead, which holds no table. The in-memory writer has no budget and takes the table by value.

A reader answers a first revision arithmetically and holds no row for it. From the second revision on the table is 16 bytes an entity (id 8, `changed_at` 4, a u32 permutation of the entities in id order), reserved with the accountant for as long as the table is alive, and the pages are read and dropped one at a time.

The facade writer calls are behind `unstable-stream`: `PvecWriter::identity(scheme, seed, previous)` names the lineage, `push_keyed(id, key, curve)` adds an entity under its key (the content digest is the first 8 bytes of the SHA-256 of the curve's canonical encoding), and `finish_with_id_map` seals the file and returns the id map the next revision passes back as `Previous`.

## 7. What is left

The container half, the spilled carry (section 11), the embedded map (section 10) and `pvec identity rebuild` are done. What remains of libviprs/pvec#347 is the conformance case and the fuzz runs (issue 405). The timed cost rows (issue 406, section 14) and the 1e8 write on MERCURY (issue 404, section 13) are done.

## 8. Kinds 15 and 16, the lookup

`PvecWriter::successors` is the facade entry point for kind 16 successor records: it takes the (old key, new key) pairs, and the seal proves them against the parent map and this revision's map (IDENT-05). A second call replaces the first.

`PvecWriter::weak(keys)` is shaped the same way for the weak list: it takes the keys of the entities whose ids the producer does not trust to name the same entity next time (a key made from a position, say), and the seal turns them into ids through this revision's map, sorts them and writes them in the kind 16 block. A key this revision does not hold, or one given twice, is IDENT-13. A second call replaces the first, and an empty list writes the artifact that no call writes. `PvecReader::weak_ids()` reads the list back.

Capability 30 owns kinds 15 and 16. A reader that does not implement 30 skips them as unknown kinds naming 30. A table whose header sets flag bit 0 writes them from the second revision on (the first revision has no id pages: the id is the entity id). A first revision that names weak ids sets bit 0 as well and writes the lookup pages (rows of an id and the same entity) and the index, because a 0.2.0 reader refuses an index block that has no lookup pages. The same goes for a first-revision header whose bit 0 is set by hand (`IdentityTable::first` with `flags |= 1`): it now gets kinds 15 and 16, where 0.2.0 wrote the header alone. Tables built by `carry` and the facade are byte for byte what they were; a table whose header leaves the bit clear writes the artifact it always did, and no payload block differs either way.

**Kind 15, identity_lookup.** One page of up to 32,768 rows in ascending stable id order, each row a stable id (u64) and the entity that holds it (u32), little-endian, 12 bytes a row, stored deflated when that is smaller and raw when it is not. `cell` is the page index, `count` the rows in the page, and only the last page may be short. The pages hold exactly the live ids, so their counts add up to the number of entities.

**Kind 16, identity_index.** One block, `cell` 0, `count` 1: the first stable id (u64) of each kind 15 page in page order, strictly ascending, one for each page; then `successor_count` (u32) and that many successor records, each a retired id (u64) and the live id (u64) that took its place, ascending by the retired id (header flag bit 1); then `weak_count` (u32) and that many ids (u64), strictly ascending, each held by a live entity (header flag bit 2); the ascending check, like IDENT-13, applies from 0.2.1, and a 0.2.0 reader dropped the list unread. A part a flag does not announce is empty, and a weak list in an index whose header leaves bit 2 clear is IDENT-13. `IdentityTable::with_weak` sets bits 0 and 2 and checks the list (IDENT-13); a table with no weak list writes the same bytes it wrote before. An id the table names as weak is a live id: the list says how far to trust the key that gave it, and it does not change how the id resolves.

**Reading.** `ContainerReader::identity_entities(ids)` answers which entity holds each id without building the table. It reads the index block, finds the page of each id by the first ids, and reads each distinct page once, so R ids cost the index and at most R pages. An id below the first id, above the last row of its page or in no row answers `None`. With no kind 15 and no kind 16 it answers `None` for the whole call and reads nothing. The directory is checked before any block is fetched: one kind 16 entry, no kind 15 without it, cells equal to page positions, only the last page short, counts adding up to the entities (IDENT-03 for pages, IDENT-10 for the entries), and a page is checked against the index when it is read: its length is 12 bytes a row, its first row is the index's first id, its ids ascend and its entities are in the file (IDENT-03). An index of the wrong length, with bytes after its end or with first ids that do not ascend is IDENT-09. The same call is on `AsyncContainerReader`, with the distinct pages fetched through `read_blocks`. `AsyncContainerReader::identity_resolutions(lineage, seen, ids)` is the batch form of `identity_resolution`: it reads the header, the index and each distinct lookup page and id page the ids sit on once, answers `None` when there are no lookup pages, and a bad successor record fails the whole call. The full table (`identity_table`) still reads the id pages and ignores these two kinds.

**Reading the weak list.** `ContainerReader::identity_weak()` (and the same call on `AsyncContainerReader`) answers the list from the header, the index and the lookup pages that hold the listed ids: `None` when the file has no identity, an empty list when it names none. It checks the list the way the table does, so a header that sets bit 2 with no index is IDENT-10, an id no entity holds is IDENT-13 and an index that is cut or whose weak ids do not ascend is IDENT-09. `identity_table` returns the list on `IdentityTable::weak()`.

**Reading one entity's id.** `ContainerReader::identity_stable_ids(entities)` (and the same call on `AsyncContainerReader`, and `PvecReader::stable_ids_of` on the facade) answers the other direction: the stable id and `changed_at` of each entity, without building the table. At ordinal 0 the id is the entity index, no id page is read, and the header is checked as the table checks it (a parent set or a `next_id` other than the entity count is IDENT-01). From ordinal 1 it groups the entities by `index / 32,768`, reads each distinct kind 14 page once and decodes it by the header's `page_encoding`, so R entities cost the header and at most R pages, and no `count * 16` reservation is made. An entity at or past the count answers `None`, and a file with no identity section answers `None` for the whole call (the facade gives a `None` in each slot). The directory of id pages is checked the way the table checks it (IDENT-03, IDENT-10), and a page is checked as it is read: its length and framing (IDENT-03) and the picked rows against `next_id` and the ordinal (IDENT-02, IDENT-04).

## 9. Cost rows, counted

These are counts, not timings, so any host gives the same numbers. The rows are `docs/bench/identity-counts.csv`, and `crates/pvec-bench/tests/issue_e38_identity_counts.rs` rebuilds them from the committed corpus and fails when the file differs.

**Viewport reads: +0 bytes and +0 ranges.** `crates/pvec-stream/tests/issue_e38_not_planned.rs` writes one drawing with and without a second-revision identity section (a 6,400 entity drawing with and without Tier 0, and the 1,000,000 entity `rooms-1m`), plans the zoom script with and without a prefetch margin, tiered and untiered, and executes every plan. Every payload block has the same stored length, decoded length and checksum, the plans are equal request for request, the ranges fetched after the open are equal in number, length and (up to the directory growth) offset, and none of them touches a kind 13 or kind 14 block. What identity does cost at the open is the directory: 64 bytes for each of the 1 + one per 32,768 ids entries.

**Bytes per entity of the id pages**, second and later revisions, on the committed `two-revisions` and `revision-chain` corpora (the real keys of the generator, a content digest of the shape bounds). Codec 0 is what is written today. Deflate is the container's own deflate (level 6) over each page, stored raw when it is not smaller. Delta is page encoding 1 as the writer stores it: runs of equal differences, each a zigzag LEB128 difference and a LEB128 run length, first over the ids and then over `changed_at`, and delta+deflate is deflate over that. The bench test rebuilds that layout byte for byte beside the codec 0 and deflate rows, and `crates/pvec-container/tests/issue_428_identity_delta.rs` pins the layout itself.

| entry | entities | artifact B/entity (identity off) | codec 0 B/entity | deflate B/entity | delta B/entity | delta+deflate B/entity | codec 0 share | deflate share | delta+deflate share |
|---|---|---|---|---|---|---|---|---|---|
| two-revisions@r1 | 100000 | 18.63 | 12.00 | 1.68 | 0.54 | 0.11 | 64.4% | 9.0% | 0.6% |
| revision-chain@r1 | 77969 | 14.83 | 12.00 | 1.54 | 0.05 | 0.02 | 80.9% | 10.4% | 0.2% |
| revision-chain@r2 | 79085 | 14.81 | 12.00 | 1.59 | 0.16 | 0.08 | 81.0% | 10.7% | 0.6% |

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

## 10. The id map kept in the artifact

A compile can keep the map it writes inside the artifact it makes (`PvecWriter::identity_embed_map`, `ContainerWriter::identity_map`), so the next revision can be compiled from the artifact alone and a lost map costs nothing. Header flag bit 3 says so, and the map is then in kind 17 blocks, written after the lookup and index blocks.

**Kind 17, identity_map.** One page of up to 32,768 map records (section 3: key length u16, key, digest u64, id u64, `changed_at` u32, little-endian), in strictly ascending key order across the pages. `cell` is the page index, `count` the records in the page, and only the last page may be short. The 40 byte map header of section 3 is not stored: a reader rebuilds it from the identity header (scheme, ordinal, `next_id`, lineage) and the sum of the counts, which must equal the number of entities. A page is stored deflated when that is smaller and raw when it is not, like an id page.

**Reading.** `ContainerReader::identity_map_to(out)` writes the map to `out` one page at a time, so a map of any size is never held whole, and returns its length, or `None` when the header's bit 3 is clear. The directory is checked before a page is fetched, and the bytes written are the map whose SHA-256 the header names (`id_map`): anything else is IDENT-12, and so is a kind 17 entry with bit 3 clear. A reader that does not know kind 17 skips it as a kind naming capability 30 and reads everything else.

**Writing.** A writer that is given the map checks that its SHA-256 is the header's (IDENT-07 as `WRT-20` if not). The file is the one it would be without the option, plus the kind 17 blocks and bit 3 of the header. The artifact digest changes with them, as it does for any added block.

## 11. Carrying identity from files

`identity_spill::SpillCarry` is `carry` for a writer with a budget. The keys are pushed as the entities arrive, in any order, and nothing is held beyond what its sorters are allowed:

1. The keys are sorted by key bytes in a `KeySorter` (sorted runs in the spill store, merged in passes of 64).
2. They are merged against the previous map read as a stream, front to back once. The stream's SHA-256 is checked against the parent's header when it ends, and a record out of order, over the limits or past `next_id` is IDENT-07 on the way.
3. The joined rows are sorted by entity. Walking them in `EntityId` order gives the new ids (`next_id` onward, ascending by entity, as in section 4), checks that the entities run from 0 to n-1 (IDENT-08) and streams the id pages. The ids go through a sorter once more to find one held twice (IDENT-02).
4. The rows are sorted back by key and the new map is written to the caller's sink, hashed on the way, and kept as kind 17 pages when asked.

The pages, the header and the map are byte for byte what `carry` gives for the same keys, at every budget. `SpillWriter::identity_spilled` takes the result and reads the pages back from the store while the file is laid out. `PvecWriter::with_spill` uses it for `identity` and `push_keyed`, and `finish_to_with_id_map` writes the file and the map without holding either. What is held is the sorter budgets, one id page and one map page, whatever the number of entities; what grows is the store.

## 12. The timing harness

The cost rows of section 9 are counts. The timed rows come from two examples of `pvec-facade` (feature `unstable-stream`) that print one line of `key=value` words each, run on MERCURY through the bench queue and never in a gate.

`writer_memory <memory|spill> <plain|indexed|streaming> <entities> [budget MiB] [root] [identity=off|first|second]` is the writer measurement of issue 235 with a last argument for identity. `off` is what it always was. `first` gives every entity a key (its index as 8 big-endian bytes) and writes the first revision of a lineage, and `second` writes a revision made from it with a twentieth of the keys dropped, a twentieth of the curves edited and a twentieth of new keys added, so the join, the allocation and the retirement all run. Both write `identity-<entities>-<revision>.pvec` and `.map` into the spill root, and `second` reads the first's header, digest and map from there as a stream, running `first` in a process of its own when they are missing, so the peak it prints belongs to the second revision. The line gains `identity` and `id_map_bytes`.

`identity_read <artifact.pvec>` opens an artifact over positioned reads of its file, builds the identity table, resolves the id of the middle entity and prints `identity_table_s`, `resolve_ns`, `resolution` and the peak resident set before and after.

## 13. The write at 10^8 entities

Measured on MERCURY (linux-aarch64, Apple M1 host, Colima, `pvec-rust:1.99.1`) at main e34bc88, job `pvec-e38-1e8-identity`, one bench queue turn for the second revision. The command is `writer_memory spill streaming 100000000 256 <scratch> identity=first` and then `identity=second`, so `second` joins its keys with the map the first wrote (3,000,000,040 bytes, 30 bytes an entity). The raw lines are in `docs/bench/identity-1e8.txt`.

| revision | peak resident set | artifact | id map | push | finish |
|---|---|---|---|---|---|
| first | 324,044 KiB (316.4 MiB) | 355,103,776 bytes | 3,000,000,040 bytes | 637.5 s | 1157.6 s |
| second (the timed turn) | 324,272 KiB (316.7 MiB) | 517,474,112 bytes | 3,000,000,040 bytes | 459.7 s | 988.5 s |

The peak is the spill budget (256 MiB) plus the writer's flat cost, the same shape as the 10^8 writer without identity (338,588 KiB, `measured.csv`). It does not move between the first and the second revision, so the join, the allocation and the retirement hold nothing that grows with the entity count. The second revision ran while one other container was on the host (a build, not a measurement), so read the seconds as an upper bound; the peak does not depend on it. The spill store reached about 34 GB while the first revision was written, which is why the job needs a scratch volume of about 45 GB.

## 14. The timed cost rows

Both drivers of section 12 ran on MERCURY (linux-aarch64, Apple M1 host, `pvec-rust:1.99.1`) at main e34bc88, one bench queue turn each (jobs `pvec-e38-writer-rss` and `pvec-e38-reader-table`). The raw lines are in `docs/bench/identity-timings.txt`.

Writer, `writer_memory spill streaming N 64`, peak resident set in KiB and seconds to finish:

| entities | identity | peak | finish | id map bytes | artifact bytes |
|---|---|---|---|---|---|
| 1,000,000 | off | 83,016 | 5.1 | 0 | 3,057,936 |
| 1,000,000 | first | 83,124 | 7.1 | 30,000,040 | 3,058,152 |
| 1,000,000 | second | 83,244 | 8.5 | 30,000,040 | 4,598,848 |
| 4,000,000 | off | 83,260 | 23.4 | 0 | 12,451,200 |
| 4,000,000 | first | 83,132 | 24.1 | 120,000,040 | 12,451,416 |
| 4,000,000 | second | 83,264 | 22.2 | 120,000,040 | 18,637,232 |

The peak does not move with identity or with the entity count (81 MiB at both sizes, inside 0.3 percent of the run with identity off), which is what the spilled carry is for. The seconds are one run each on a shared host, so I read them only as the same order: the second revision at 4,000,000 finishing faster than the run with identity off is noise, not a saving.

Reader, `identity_read` on the second revision, over positioned reads of the file:

| entities | identity_table_s | resolve_ns (middle entity) | peak before the table | peak after |
|---|---|---|---|---|
| 1,000,000 | 0.030 | 1,083 | 1,976 KiB | 29,952 KiB |
| 4,000,000 | 0.114 | 8,167 | 2,020 KiB | 112,200 KiB |

The table costs about 28 bytes an entity resident and builds in about 30 ns an entity, so it grows with the count and is paid once per open. One resolve is a lookup on the built table and one run of the call, so the nanosecond figure is a single sample and not a median.
