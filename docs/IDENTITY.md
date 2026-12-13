# Stable entity ids

Capability 30 `identity` (issue 347, E3.8, EPIC E) gives an entity an id that survives a recompile of the same source. `EntityId` does not change: it is a dense file-local u32 (`docs/ENTITY_ID.md`), and every hot block, Tier 0 stream and component stream still indexes by it. The stable id (`StableId`, a u64) is a second, cold thing beside it, in blocks no read plan names. The capability is optional and of class component, so it can never be declared required (`NEGOTIATE-04`), and a reader that does not know it skips the blocks by name and reads the same geometry (`Effect::Uncomponented`).

## 1. The three promises

1. **Same inputs, same ids.** The same source bytes, the same conversion parameters and the same previous id map give a byte-identical artifact. With no previous map the ids are a pure function of the source.
2. **A new revision keeps the id of every entity whose key is still there.** The key comes from the producer (`libviprs/libviprs#1834`). An entity that was moved or reshaped keeps its id and is marked changed at that revision. An entity that is gone is retired.
3. **A retired id is never handed out again** in that lineage. Delete an entity and draw it again, and the new one gets a new id. A link from a retired id to a live one (a successor) exists only where the producer can prove it from keys, never from geometry. A writer makes one only through `identity::prove_successors`, which takes the old key and the new key of each link and checks both maps (section 8).

The lineage is linear. Two compiles from the same parent allocate the same new ids to different keys, and nothing in the file can stop that: the header carries the parent's artifact digest and the ordinal so a host can see it and refuse to publish the second. Keeping the line straight is the host's job.

## 2. Blocks

| kind | name | holds | when it is written |
|---|---|---|---|
| 13 | identity_header | the header below, `cell` 0, `subtype` 0, count 1, codec 0 | always |
| 14 | identity_ids | one page of `stable_id` (u64 each, little-endian) for up to 32,768 entities in `EntityId` order, then the same number of `changed_at` (u32 each), `cell` = the page index, count = entities in the page, codec 2 (deflate) when that is smaller than the page and codec 0 when it is not | from the second revision on |
| 15 | identity_lookup | rows of (stable id, entity) in id order, `cell` = the page index, section 8 | from the second revision on, when header flag bit 0 is set |
| 16 | identity_index | the first id of each lookup page, then the successor and weak counts, `cell` 0, section 8 | with the lookup pages |

All four name capability 30 and carry no bounds and no flag. The writer places them after the source revision (kind 12), as the last blocks, because the directory ascends by kind (LAYOUT-04). The first revision of a lineage writes the header and nothing else: its ids are allocated in `EntityId` order from zero, so the stable id of an entity is its `EntityId` and both would say what the hot blocks already say.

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
| 100 | 4 | `flags`: bit 0 lookup pages (kind 15) and the index (kind 16) are present, bit 1 successor records are in the index, bit 2 a weak list is in the index. Bits above 2 are not read |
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
| IDENT-08 | (writer) some entities pushed with a key and some without, a key with no `identity` call, entity ids that do not run from 0 to n-1, or identity on a writer that keeps its pushes in files |
| IDENT-09 | bytes that end early, a version this reader does not know, a header that is not 128 bytes, a page encoding above 1, or bytes after the end |
| IDENT-10 | a second kind 13 block, or a kind 13 to 16 entry with a `subtype` or flag set, or a kind 13 or 16 entry with a `cell` |
| IDENT-10 (index) | a header that sets flag bit 1 with no kind 16 entry |
| IDENT-11 | (writer) more ids than a u64 holds, or more revisions than a u32 counts |
| LIMIT-20 | the header block is stored as, or decodes to, more than `max_identity_header_bytes` |

The writer refuses a table a reader would refuse as `WRT-20`, carrying the `IDENT-NN` rule (the table is checked when it is built, and against the number of entities when the artifact is sealed).

The facade writer calls are behind `unstable-stream`: `PvecWriter::identity(scheme, seed, previous)` names the lineage, `push_keyed(id, key, curve)` adds an entity under its key (the content digest is the first 8 bytes of the SHA-256 of the curve's canonical encoding), and `finish_with_id_map` seals the file and returns the id map the next revision passes back as `Previous`.

## 7. What this step does not do

This is the container half: the `StableId` type, the header, the id pages, the id map, the carry, the answers, the capability and the limit. These are the remaining steps of libviprs/pvec#347: the spill-backed merge of the keys with the previous map; the embedded map option and `pvec identity rebuild`; the fuzz targets and the conformance case; and the cost rows from counted bytes on the corpus.

## 8. Kinds 15 and 16, the lookup

Capability 30 owns kinds 15 and 16. A reader that does not implement 30 skips them as unknown kinds naming 30. A table whose header sets flag bit 0 writes them from the second revision on (the first revision has no pages: the id is the entity id); a table whose header leaves the bit clear writes the artifact it always did, and no payload block differs either way.

**Kind 15, identity_lookup.** One page of up to 32,768 rows in ascending stable id order, each row a stable id (u64) and the entity that holds it (u32), little-endian, 12 bytes a row, stored deflated when that is smaller and raw when it is not. `cell` is the page index, `count` the rows in the page, and only the last page may be short. The pages hold exactly the live ids, so their counts add up to the number of entities.

**Kind 16, identity_index.** One block, `cell` 0, `count` 1: the first stable id (u64) of each kind 15 page in page order, strictly ascending, one for each page; then `successor_count` (u32) and that many successor records, each a retired id (u64) and the live id (u64) that took its place, ascending by the retired id (header flag bit 1); then `weak_count` (u32) and that many ids (u64), which no writer makes yet. A part a flag does not announce is empty.

**Reading.** `ContainerReader::identity_entities(ids)` answers which entity holds each id without building the table. It reads the index block, finds the page of each id by the first ids, and reads each distinct page once, so R ids cost the index and at most R pages. An id below the first id, above the last row of its page or in no row answers `None`. With no kind 15 and no kind 16 it answers `None` for the whole call and reads nothing. The directory is checked before any block is fetched: one kind 16 entry, no kind 15 without it, cells equal to page positions, only the last page short, counts adding up to the entities (IDENT-03 for pages, IDENT-10 for the entries), and a page is checked against the index when it is read: its length is 12 bytes a row, its first row is the index's first id, its ids ascend and its entities are in the file (IDENT-03). An index of the wrong length, with bytes after its end or with first ids that do not ascend is IDENT-09. The full table (`identity_table`) still reads the id pages and ignores these two kinds.
