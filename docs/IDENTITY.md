# Stable entity ids

Capability 30 `identity` (issue 347, E3.8, EPIC E) gives an entity an id that survives a recompile of the same source. `EntityId` does not change: it is a dense file-local u32 (`docs/ENTITY_ID.md`), and every hot block, Tier 0 stream and component stream still indexes by it. The stable id (`StableId`, a u64) is a second, cold thing beside it, in blocks no read plan names. The capability is optional and of class component, so it can never be declared required (`NEGOTIATE-04`), and a reader that does not know it skips the blocks by name and reads the same geometry (`Effect::Uncomponented`).

## 1. The three promises

1. **Same inputs, same ids.** The same source bytes, the same conversion parameters and the same previous id map give a byte-identical artifact. With no previous map the ids are a pure function of the source.
2. **A new revision keeps the id of every entity whose key is still there.** The key comes from the producer (`libviprs/libviprs#1834`). An entity that was moved or reshaped keeps its id and is marked changed at that revision. An entity that is gone is retired.
3. **A retired id is never handed out again** in that lineage. Delete an entity and draw it again, and the new one gets a new id. A link from a retired id to a live one (a successor) exists only where the producer can prove it from keys, never from geometry. No writer makes successor links yet (section 7).

The lineage is linear. Two compiles from the same parent allocate the same new ids to different keys, and nothing in the file can stop that: the header carries the parent's artifact digest and the ordinal so a host can see it and refuse to publish the second. Keeping the line straight is the host's job.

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

The writer refuses a table a reader would refuse as `WRT-20`, carrying the `IDENT-NN` rule (the table is checked when it is built, and against the number of entities when the artifact is sealed). A writer with a memory budget (the spill writer) also refuses identity over more entities than `budget / CARRY_BYTES_PER_ENTITY` (350 bytes an entity, the estimate of what `carry` holds with 22-byte keys) as `WRT-21`, until the spill-backed merge exists: it is a guard, not a fix. The in-memory writer has no budget and takes the table by value.

A reader answers a first revision arithmetically and holds no row for it. From the second revision on the table is 16 bytes an entity (id 8, `changed_at` 4, a u32 permutation of the entities in id order), reserved with the accountant for as long as the table is alive, and the pages are read and dropped one at a time.

## 7. What this step does not do

This is the container half: the `StableId` type, the header, the id pages, the id map, the carry, the answers, the capability and the limit. These are the remaining steps of libviprs/pvec#347: the facade calls (`PvecWriter::identity`, `push_keyed`, `PvecReader::identity`, `stable_ids`, `resolve`, `identity_ranges`) and IDENT-08; the lookup pages and index block (a reader here reads every id page and builds the lookup in memory); the successor records; delta coding of the pages; the spill-backed merge of the keys with the previous map; the embedded map option and `pvec identity rebuild`; the fuzz targets and the conformance case; and the cost rows from counted bytes on the corpus.
