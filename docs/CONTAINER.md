# The PVec container

This file is generated from `crates/pvec-container/src/spec.rs` and the `hot.rs`, `arena.rs`, `advanced.rs`, `directory.rs` and `writer.rs` modules under `crates/pvec-container/src/blocks/`. I do not edit it by hand: a test regenerates it and fails if the committed file differs by a single byte. To change it I change the constants and run `PVEC_BLESS_CONTAINER=1 cargo test -p pvec-container --test container_doc`.

## 1. The container prefix

Nothing can be read out of a `.pvec` file until its first bytes say what the file is, which capabilities it declares and where the directories live. The prefix is a fixed header and a manifest. A reader fetches the first 4 KiB with one range read, validates the header from it, and fetches the manifest (at most 1 MiB) with a second one when it did not already arrive in the first.

The encoding is the one ADR 0003 chose (a custom block container, little-endian, no external dependency). ADR 0003 and the layout spike quote a 32 byte header; that was the size of the prototype's header, which had no room for the manifest pointers, the checksum ids or a header length. The v1.0 header is 64 bytes, which adds 32 bytes to a cold open.

### 1.1 Byte order

Every multi-byte integer and every `f64` in the prefix is little-endian. The byte-order marker is `0x01020304` written little-endian, and a reader that sees it any other way refuses the file rather than byte-swapping it. Floats are IEEE 754 binary64.

### 1.2 The header

The header is 64 bytes in version 1.0 and never more than 4096. Offsets are from the first byte of the file. The reasoning for 64 rather than 32 bytes is in [ADR 0003, Amendment 2026-10-23](adr/0003-physical-container.md#amendment-2026-10-23).

| offset | size | name | encoding | meaning |
|---|---|---|---|---|
| 0 | 8 | magic | bytes | `89 50 56 45 43 0D 0A 1A`; checked first, from these eight bytes alone |
| 8 | 2 | container_major | u16 | a reader refuses any major it does not implement; this reader implements 1 |
| 10 | 2 | container_minor | u16 | a higher minor parses; it only ever adds fields in reserved space or after the fixed part |
| 12 | 4 | byte_order | u32 | `0x01020304` written little-endian, so the bytes on disk are `04 03 02 01` |
| 16 | 2 | header_len | u16 | 64 to 4096; a reader skips whatever it does not know up to this length |
| 18 | 2 | reserved_a | u16 | zero |
| 20 | 1 | block_checksum | u8 | per-block checksum algorithm id: 1 is XXH3-64 (ADR 0006), 2 is SHA-256 |
| 21 | 1 | artifact_checksum | u8 | artifact-level checksum algorithm id, same ids |
| 22 | 2 | reserved_b | u16 | zero |
| 24 | 8 | manifest_offset | u64 | absolute offset of the manifest, at least `header_len` |
| 32 | 8 | manifest_length | u64 | manifest length, 1 to 1048576 bytes |
| 40 | 8 | directory_table_offset | u64 | absolute offset of the directory-pointer table, inside the manifest |
| 48 | 8 | directory_table_length | u64 | table length, a multiple of 24 (zero when there are no directories) |
| 56 | 8 | reserved_c | u64 | zero |

The manifest and the directory-pointer table are located by absolute offsets and lengths. A reader checks every pair against the artifact length before using it: the offset must be at least `header_len`, the sum must not overflow, and the end must not pass the end of the file. A pointer that fails is refused, never clamped. The directory-pointer table lies inside the manifest, at `manifest_offset + 128 + 16 * capability_count`, and the header and the manifest must agree on where. A directory, or the block checksum table, that overlaps the manifest's own bytes is refused, since the manifest is the one range every other pointer must stay clear of.

### 1.3 The manifest

The manifest is the fixed part below, then in this order the capability table (`capability_count` entries of 16 bytes), the directory-pointer table (`directory_count` entries of 24 bytes), the producer id, the producer version and the corpus revision as UTF-8 with no terminator, and zero bytes up to the next multiple of 8. Nothing is allocated from a count before the bytes it implies are known to be inside the manifest.

Fixed part, offsets from the first byte of the manifest:

| offset | size | name | encoding | meaning |
|---|---|---|---|---|
| 0 | 2 | length_unit | u16 | unit code from the table in section 1.5 |
| 2 | 2 | flags | u16 | bit 0: the artifact digest is present; every other bit is zero |
| 4 | 4 | capability_count | u32 | number of capability entries |
| 8 | 8 | metres_per_unit | f64 | exactly the unit's factor from the table in section 1.5 |
| 16 | 8 | min_x | f64 | source bounds in source space, in the declared unit |
| 24 | 8 | min_y | f64 | see `min_x` |
| 32 | 8 | max_x | f64 | see `min_x`; at least `min_x` |
| 40 | 8 | max_y | f64 | see `min_x`; at least `min_y` |
| 48 | 2 | min_reader_major | u16 | the lowest capability-registry reader version that may open the file |
| 50 | 2 | min_reader_minor | u16 | see `min_reader_major` |
| 52 | 2 | min_reader_patch | u16 | see `min_reader_major` |
| 54 | 2 | reserved_a | u16 | zero |
| 56 | 4 | directory_count | u32 | number of directory pointer entries |
| 60 | 4 | reserved_b | u32 | zero |
| 64 | 8 | block_checksums_offset | u64 | per-block checksum table (section 4.7); zero with a zero length means not written |
| 72 | 8 | block_checksums_length | u64 | see `block_checksums_offset` |
| 80 | 32 | artifact_digest | bytes | artifact-level SHA-256 digest (section 4.7); all zero unless flag bit 0 is set |
| 112 | 4 | producer_id_len | u32 | bytes of UTF-8, 1 to 1024 |
| 116 | 4 | producer_version_len | u32 | bytes of UTF-8, 0 to 1024 |
| 120 | 4 | corpus_revision_len | u32 | bytes of UTF-8, 0 to 1024; zero means there is no fixture or corpus revision |
| 124 | 4 | reserved_c | u32 | zero |

Bounds are `f64` in source space and obey the numeric policy (`NP-01`, `NP-02`, `NP-03`): finite, normal or zero, at most 2^40 in magnitude, negative zero read as positive zero, and `min <= max` on both axes. A NaN or infinite bound fails parsing.

Capability entry:

| offset | size | name | encoding | meaning |
|---|---|---|---|---|
| 0 | 4 | id | u32 | stable capability id from the registry (P3.4); never zero, never repeated |
| 4 | 2 | version_major | u16 | the capability version the file was written with |
| 6 | 2 | version_minor | u16 | see `version_major` |
| 8 | 2 | version_patch | u16 | see `version_major` |
| 10 | 1 | requirement | u8 | 1 required, 2 optional |
| 11 | 1 | reserved_a | u8 | zero |
| 12 | 4 | reserved_b | u32 | zero |

An id the reader does not implement still parses; what to do about it is version negotiation (chapter 5).

Directory-pointer entry:

| offset | size | name | encoding | meaning |
|---|---|---|---|---|
| 0 | 4 | kind | u32 | 1 block directory (P4.2), 2 component directory (P4.3), 3 spatial directory (P5.1); later kinds are skipped by a reader that does not know them |
| 4 | 4 | reserved | u32 | zero |
| 8 | 8 | offset | u64 | absolute offset, at least `header_len` |
| 16 | 8 | length | u64 | length; offset plus length is at most the artifact length |

### 1.4 Metadata and digests

The producer id and version are supplied by the caller and the producer id is never empty. The corpus revision is present only for a file built from a fixture or corpus. The block checksum table pointer and the artifact digest are written by default and defined in section 4.7; a file without them has zeros there and flag bit 0 clear, which is a valid manifest, and a reader can be told to refuse it.

### 1.5 Units of length

The unit is declared as an ISO 10303-41 length unit and the factor to metres is stored next to it, which must equal the table's value exactly.

| code | unit | metres per unit | ISO 10303-41 declaration |
|---|---|---|---|
| 1 | Metre | 1 | `SI_UNIT($,.METRE.)` |
| 2 | Millimetre | 0.001 | `SI_UNIT(.MILLI.,.METRE.)` |
| 3 | Centimetre | 0.01 | `SI_UNIT(.CENTI.,.METRE.)` |
| 4 | Kilometre | 1000 | `SI_UNIT(.KILO.,.METRE.)` |
| 5 | Inch | 0.0254 | `CONVERSION_BASED_UNIT('INCH',0.0254)` |
| 6 | Foot | 0.3048 | `CONVERSION_BASED_UNIT('FOOT',0.3048)` |

### 1.6 Reserved space

Every field named `reserved` is zero in version 1.0 and a reader refuses a file where one is not, so a later minor version can give it a meaning without an old reader silently misreading it. Padding between sections is zero for the same reason, which also makes the encoding canonical: one value, one byte string.

### 1.7 Growth rules

* A change that an old reader could misread bumps the major version, and an old reader refuses it with `UnsupportedVersion`.
* A change that is safe to ignore bumps the minor version: new fields go in reserved space, or after the fixed part of the header (the header's own length says where it ends) or after the last manifest section. A reader of a lower minor skips them.
* Trailing bytes after the manifest's last section are refused in a file whose minor version is the reader's, because there they can only be corruption.
* New capabilities, directory kinds and codecs are added by id (ADR 0008), never by changing the layout above.
* The header never grows past 4096 bytes and the manifest never past 1 MiB, so a reader's first fetch stays bounded.

### 1.8 Refusals

`ContainerError` has one variant for each: bad magic, unsupported major version, unsupported byte order, a truncated prefix, a bad header length, a pointer outside the artifact, a directory table length that is not a multiple of 24, a directory or checksum table inside the manifest, an unknown checksum algorithm, a non-zero reserved field, a unit or factor that is not in the table, a bound that fails the numeric policy, a duplicate or malformed capability, a mismatched directory table and trailing bytes.

## 2. Hot geometry blocks

Simple geometry that a viewport reads over and over lives in hot blocks: one block per geometry type, holding parallel columns (structure of arrays, layout B of ADR 0004) and not one serialised record per entity. A reader decodes a block by slicing its columns out of the bytes, so a viewport costs a bounded number of column copies and no per-entity pointer chase or branch. Which spatial partition a block belongs to is decided by the spatial index (P5.1, P5.2), not here.

### 2.1 Block header

The header is 32 bytes, little-endian, and the first byte of the block must be 8-aligned in memory (the reader refuses a buffer that is not, rather than copying it). Offsets are from the first byte of the block.

| offset | size | name | encoding | meaning |
|---|---|---|---|---|
| 0 | 4 | magic | bytes | `50 56 48 31` (`PVH1`) |
| 4 | 2 | version | u16 | 1; a reader refuses any other |
| 6 | 2 | kind | u16 | geometry type, from the table in section 2.2 |
| 8 | 4 | entity_count | u32 | entities in the block, 1 to 2^28 - 1 |
| 12 | 4 | vertex_count | u32 | total vertices of a polyline block; zero for every other kind |
| 16 | 4 | block_length | u32 | length of the whole block in bytes, equal to the bytes present |
| 20 | 12 | reserved | bytes | zero |

### 2.2 Kinds and columns

Coordinates are `f64` end to end: there is no quantisation or rounding in this layer, and a value comes back with the bits it went in with (negative zero goes in as positive zero). They obey the numeric policy: finite, normal or zero (`NP-01`), at most 2^40 in magnitude (`NP-02`), and negative zero is written as positive zero (`NP-03`), so a block that holds a NaN, an infinity, a subnormal, a larger value or a stored negative zero is refused whole. A radius or semi-axis is positive and not degenerate, and an ellipse is not thinner than the axis ratio bound (`NP-07`); a line has a length above the degenerate length and no two consecutive vertices of a polyline are closer than it (`NP-06`). The tolerances are the ones of `pvec-numeric`, none of them is repeated here. These are the immediate display forms (a line is its two end points); the exact curve parameters of ADR 0011 stay in the codec sections of P3.2.

| id | kind | `f64` columns, in order | meaning |
|---|---|---|---|
| 1 | Line | `x0`, `y0`, `x1`, `y1` | start point (`x0`, `y0`) and end point (`x1`, `y1`), one entry per segment |
| 2 | Polyline | `x`, `y` | all x, then all y, concatenated run by run; run `i` is `offsets[i]..offsets[i+1]` |
| 3 | CircleArc | `cx`, `cy`, `radius`, `start`, `sweep` | centre, radius, start angle and signed sweep in radians; a full circle sweeps 2 pi |
| 4 | EllipseArc | `cx`, `cy`, `rx`, `ry`, `rotation`, `start`, `sweep` | centre, the two semi-axes, the rotation of the first axis, start angle and signed sweep in radians |

### 2.3 Column order and alignment

After the header the columns follow in this order: the entity ids (`u32`, `n` of them), the style references (`u32`, `n`), for a polyline block the run offsets (`u32`, `n + 1`), zero padding up to a multiple of 8, then the `f64` columns of the kind, each `n` long (a polyline block: the vertex count) with no padding between them. Every column starts at its natural alignment: a `u32` column on a multiple of 4 and an `f64` column on a multiple of 8, from the first byte of the block. Because the block itself starts on 8, a decoded block is directly loadable, including in WASM linear memory, where a `Float64Array` over the memory throws on a byte offset that is not a multiple of 8. The only padding a block can contain is the gap before the first `f64` column (0 or 4 bytes), the block is a multiple of 8 bytes long, and the header's `block_length` is that length.

Padding is zero and a reader refuses a block where it is not, which keeps the encoding canonical: decoding and re-encoding gives the same bytes.

### 2.4 Order, ids and styles

Entities are stored in strictly ascending `EntityId` order (P3.6), so the same set of entities always encodes to the same bytes whatever order the writer saw them in (P4.4). An id is below `2^28` (NP-18) and appears once. The style reference is an opaque `u32` per entity that the style component stream (P3.7) resolves; this layer stores it and does not interpret it. ADR 0011 left references out of the geometry codec because the component streams point at entities by id, but a viewport that draws from these blocks needs the style next to the coordinates, and four bytes per entity is the price.

### 2.5 Polyline runs

The run offsets index the `x` and `y` columns. The first is 0, they never decrease, the last is the vertex count in the header, and every run has between 2 and 1048576 vertices. A block whose run offsets break any of these is refused whole and never read. The vertex count is at most `entity_count * 1048576`, so a lying count cannot size anything before the bytes are checked.

### 2.6 Refusals

Each refusal is a typed `HotError` with a rule identifier. Every count is compared with the bytes left before it is used, and decoding allocates nothing.

| rule | meaning |
|---|---|
| HOT-01 | the block is shorter than its structure requires |
| HOT-02 | bad magic |
| HOT-03 | unsupported version |
| HOT-04 | unknown kind id |
| HOT-05 | a reserved header field is not zero |
| HOT-06 | a padding byte is not zero |
| HOT-07 | the declared length differs from the bytes present, or part of the block is unused |
| HOT-08 | no entities |
| HOT-09 | more entities than NP-18 allows |
| HOT-10 | a vertex count that the entity count cannot account for, or vertices in a block with no runs |
| HOT-11 | an entity id at or above the NP-18 limit |
| HOT-12 | ids that are not strictly ascending (the builder reports a repeated id here too) |
| HOT-13 | run offsets that decrease |
| HOT-14 | run offsets that do not start at zero or do not end at the vertex count |
| HOT-15 | a polyline run of fewer than 2 or more than 2^20 vertices |
| HOT-16 | a NaN or infinite value (NP-01) |
| HOT-17 | the buffer does not start on an 8-byte boundary |
| HOT-18 | the host is not little-endian, so columns cannot be borrowed in place |
| HOT-19 | (builder) an entity of another kind than the block |
| HOT-20 | (builder) the block would not fit 32-bit lengths |
| HOT-21 | a subnormal value (NP-01) |
| HOT-22 | a value of magnitude above 2^40 (NP-02) |
| HOT-23 | a stored negative zero (NP-03); the builder writes positive zero instead of refusing |
| HOT-24 | a radius or semi-axis that is not positive or is degenerate, or an ellipse whose axis ratio is above the bound (NP-07) |
| HOT-25 | a line of degenerate length, or a polyline with two consecutive vertices closer than the degenerate length (NP-06) |

## 3. Advanced geometry arenas

B-spline knot vectors, weight arrays, control-point sets, composite segment lists and trim domains have a different length for every entity, which the fixed columns of chapter 2 cannot express. They live in arenas: one block per payload kind, holding every entity's values back to back, with an offset table that says where each entity's run starts and how long it is. An advanced curve is a fixed record of integers, so the curve is located by two integer reads (its record, then the offset-table entry of the payload kind it needs) and each payload is one contiguous run. This is layout B of ADR 0004 and the panel's sixth finding: there is no nested per-entity byte blob to chase and no per-entity allocation. The exact curve parameters are those of ADR 0011 and `docs/GEOMETRY_ENCODING.md`; this chapter is the container's view of them.

### 3.1 Arena block

An arena block is a 32 byte header, the offset table, and the payload, all little-endian. The first byte of the block must be 8-aligned in memory (the reader refuses a buffer that is not, rather than copying it). Offsets are from the first byte of the block.

| offset | size | name | encoding | meaning |
|---|---|---|---|---|
| 0 | 4 | magic | bytes | `50 56 41 31` (`PVA1`) |
| 4 | 2 | version | u16 | 1; a reader refuses any other |
| 6 | 2 | payload_kind | u16 | what the arena holds, from the table in section 3.2 |
| 8 | 4 | entry_count | u32 | entries in the offset table |
| 12 | 4 | element_count | u32 | elements in each payload column, the arena length the entries are checked against |
| 16 | 4 | block_length | u32 | length of the whole block in bytes, equal to the bytes present |
| 20 | 12 | reserved | bytes | zero |

After the header come `entry_count` offset-table entries of 8 bytes each (see section 3.3), which leaves the payload on a multiple of 8, and then the payload columns, each `element_count` elements long, one after the other with no padding between them. Every column starts at its natural alignment: an `f64` column on a multiple of 8 and a `u32` column on a multiple of 4, from the first byte of the block, which is what a `Float64Array` over WASM linear memory needs. The block is a multiple of 8 bytes long, so the only padding it can contain is the 0 or 4 bytes after a segment arena with an odd element count. Padding is zero and a reader refuses a block where it is not, which keeps the encoding canonical.

### 3.2 Payload kinds

| id | kind | element | columns | one entry holds |
|---|---|---|---|---|
| 1 | Knots | f64 | `knots` | one knot vector per entry; the same vector may serve many curves |
| 2 | Weights | f64 | `weights` | one weight per control point of a rational curve |
| 3 | ControlPoints | f64 | `x`, `y` | all x of the entry, in one column, and all y at the same positions in the second |
| 4 | Segments | u32 | `segments` | record indices naming the segments of a composite curve, in order |
| 5 | Trims | f64 | `trims` | `t1`, `t2` per segment of a composite, flattened: twice as long as its segment list |

Coordinates, knots, weights and trims are `f64` end to end, so a value comes back with the bits it went in with. The two control-point columns have the same length and the entry's range applies to both.

### 3.3 The offset table

An entry is `start: u32` then `len: u32`, both counted in elements (not bytes) of the arena's columns. Entry `i` of the table is at `32 + 8 * i`. The entry names the run `start..start + len` of each column. Nothing requires entries to be ordered or disjoint: two entries may name the same range, and that is how equal payloads share storage (section 3.6). An index of `ffffffff` in a record means the curve has no payload of that kind; it is never a table index.

A reader checks an entry in range before it hands out a slice: `start + len` is added with overflow checked, and the sum must not exceed `element_count`. An entry that fails is refused, never clamped. The table is checked entry by entry as it is used, so opening an arena does not cost anything in the number of entries.

### 3.4 Advanced curve records

The record block is a 32 byte header followed by `record_count` records of 32 bytes each, in strictly ascending entity id order (P3.6), so the same set of curves always encodes to the same bytes (P4.4). A record is degree, flags and one offset-table index per arena, and nothing else: there is no nested per-entity byte blob, and a record never holds a number of the curve.

| offset | size | name | encoding | meaning |
|---|---|---|---|---|
| 0 | 4 | magic | bytes | `50 56 52 31` (`PVR1`) |
| 4 | 2 | version | u16 | 1; a reader refuses any other |
| 6 | 2 | reserved_a | u16 | zero |
| 8 | 4 | record_count | u32 | records in the block, 1 to 2^28 - 1 |
| 12 | 4 | block_length | u32 | length of the whole block in bytes, equal to the bytes present |
| 16 | 16 | reserved_b | bytes | zero |

The record:

| offset | size | name | encoding | meaning |
|---|---|---|---|---|
| 0 | 4 | id | u32 | entity id, below 2^28; records are in strictly ascending id order |
| 4 | 4 | style | u32 | opaque style reference, as in the hot blocks |
| 8 | 1 | kind | u8 | 1 spline, 2 composite |
| 9 | 1 | degree | u8 | 1 to 16 for a spline, 0 for a composite |
| 10 | 2 | flags | u16 | bit 0 rational, bit 1 closed, bit 2 periodic (refused); the rest zero |
| 12 | 4 | knots | u32 | index into the knots offset table; `ffffffff` for a composite |
| 16 | 4 | weights | u32 | index into the weights offset table; `ffffffff` unless rational |
| 20 | 4 | control_points | u32 | index into the control-points offset table; `ffffffff` for a composite |
| 24 | 4 | segments | u32 | index into the segments offset table; `ffffffff` for a spline |
| 28 | 4 | trims | u32 | index into the trims offset table; `ffffffff` for no trims |

A spline (kind 1) needs knots and control points, and weights if and only if the rational flag is set; it has no segment list or trims. A composite (kind 2) has a degree of 0, a segment list, optionally trims, and no knots, weights or control points; it cannot be rational. The closed flag is a claim about the geometry that NP-20 checks for a spline (the end meets the start); for a composite it is carried and not checked, because checking it needs the segments evaluated, which is not this layer's job.

The periodic flag is defined and refused. ISO_PROFILE section 11 and ADR 0011 say the profile has no wrapped periodic form (a closed curve is an ordinary clamped B-spline), so there is no periodic rule to apply, and a record that sets the bit makes the whole block unreadable rather than half-understood. A periodic spline is unwrapped before it is stored (`BSpline::from_periodic`, ADR 0011), so the writer never has a reason to set the bit. A later minor version can give the bit a meaning by lifting that refusal.

### 3.5 Counts, weights and composites

For a spline of degree `p` with `n` control points the knot vector has `n + p + 1` entries and a rational curve has exactly `n` weights. A weight array that is shorter is refused, not padded with ones, and so is one that is longer. Beyond the counts, the knots go through NP-14 (non-decreasing, multiplicities, no ambiguous pairs), the weights through NP-15, every coordinate through NP-01 and NP-02, and the closed flag through NP-20.

A composite's segment list is a list of record indices: it names other records of the same block, so a segment that two composites use is one record and its geometry is stored once. The list has 1 to 65536 entries (NP-18) and, when the composite has trims, the trims entry has two numbers `t1`, `t2` per segment. This layer does not check a trim against the curve it trims (NP-12 needs that curve's domain), and it only references records of its own block: a segment that is a hot line or arc has to be written as a degree 1 spline here.

Composites may nest up to the depth of NP-18, counting the outermost curve as 1, so a composite of composites of splines is depth 3. This is an allowance of the container, which stores a composite as references so that shared geometry is stored once. It is not a change to the Part 21 form of `docs/ISO_PROFILE.md` section 9, where a `composite_curve` segment's parent is never another composite: a writer of Part 21 (P6.2) expands nested references into one flat list of segments, as that section says, and ADR 0004 records the amendment. `curve` follows nothing. `nesting_depth` walks the references with each record read once, and refuses a cycle (a composite that leads back to itself, itself included) and a chain deeper than the limit before anything is resolved. `check_nesting` does the same for every record at once and scans each segment list once, however many composites share it, so its cost is the size of the file and not the product of composites and list lengths. The writer runs it over everything it wrote and refuses the set if it fails.

### 3.6 Sharing and canonical order

An arena builder adds a payload once: if the same bits were added before, it returns the existing table index. Two entities with the same knot vector therefore share one table entry and one arena range, and the record of each points at it. Entries are numbered in the order the writer first needs them, and the writer visits curves in ascending entity id order, so the bytes do not depend on the order curves were pushed in. Sharing compares bits, not values: vectors one ulp apart are two payloads.

### 3.7 What a reader may assume and what it must verify

A reader may assume, once the six blocks have parsed: every block is exactly as long as its header says, its padding is zero, and every column is inside the buffer and at its natural alignment; the record block's ids ascend and are below 2^28; every record has a known kind, only defined flags, no periodic flag, and exactly the index fields its kind uses; and each arena is the kind its slot expects.

A reader must verify, as it uses them: that an offset-table index is below the entry count and the entry lies inside the arena (`ArenaView::slice` and its siblings do both); that the numbers are finite and satisfy the numeric policy (`AdvancedView::curve` does, for a spline); that a composite's segment indices name records and its trims are twice as many as its segments (`curve` does); and that nesting is acyclic and shallow enough (`nesting_depth`, which a reader calls before it resolves segments). It must also apply the ceilings of P4.8, which cite NP-18 and are not restated here, and it must not assume two entries are disjoint.

Reading one curve costs at most one offset-table read and one arena read for each payload kind it has, and the number does not depend on how many curves are in the file; a test counts them with a probe.

### 3.8 Refusals

Each refusal is a typed `ArenaError` with a rule identifier. Every count is compared with the bytes present before it is used, and parsing allocates nothing.

| rule | meaning |
|---|---|
| ARN-01 | the block is shorter than its structure requires |
| ARN-02 | bad magic |
| ARN-03 | unsupported version |
| ARN-04 | an unknown payload or record kind id, or an arena of the wrong kind in its slot |
| ARN-05 | a reserved field is not zero |
| ARN-06 | a padding byte is not zero |
| ARN-07 | the declared length differs from the bytes present, or part of the block is unused |
| ARN-08 | the buffer does not start on an 8-byte boundary |
| ARN-09 | the host is not little-endian, so payloads cannot be borrowed in place |
| ARN-10 | an offset-table index or a record index at or past the end of its table |
| ARN-11 | an entry whose start plus len passes the arena length, or overflows |
| ARN-12 | an accessor used on an arena of another payload kind |
| ARN-13 | the knot count is not control points plus degree plus one |
| ARN-14 | weights that are missing, extra, or not one per control point (never padded) |
| ARN-15 | control-point x and y columns of different lengths |
| ARN-16 | the periodic flag is set; this profile has no wrapped periodic form |
| ARN-17 | flag bits that are not defined, or a flag the record kind cannot have |
| ARN-18 | a record field its kind does not use is set, or one it needs is empty |
| ARN-19 | record ids that are not strictly ascending, or at or above the NP-18 limit |
| ARN-20 | a segment that names a record that does not exist |
| ARN-21 | a composite whose segment lists lead back to itself |
| ARN-22 | composites nested deeper than NP-18 allows |
| ARN-23 | trim values that are not two per segment |
| ARN-24 | a numeric policy rule (NP-nn) refused a count or a value; the error carries it |
| ARN-25 | a block with no records |
| ARN-26 | (builder) the same entity id twice |
| ARN-27 | (builder) a composite names an entity that was not pushed |
| ARN-28 | (builder) the blocks would not fit 32-bit lengths |

## 4. The writer

The writer turns semantic geometry into one artifact, and the same input gives a byte-identical artifact: the same file whatever order the entities, capabilities and streams arrive in, whichever thread pushed them, whichever process or machine of the same pointer width wrote it (LZ4 stores different bytes on a 32-bit target, section 4.7), and whenever it ran. An artifact that differed between two runs could not be cached by digest, could not be diffed in review and would make every fidelity report unreproducible. The caller decides the entity ids, the styles, the cells, the bounds, the unit, the producer identity and the capabilities to declare; the writer decides everything else.

### 4.1 File layout

The artifact is, in this order and with nothing between them but zero padding: the 64 byte header at offset 0, the manifest at offset 64, the blocks, the block checksum table, and the block directory, which ends the file. Every block starts on a multiple of 8 bytes from the first byte of the file, the table and the directory too, so a block can be mapped and read in place. The manifest holds one directory pointer, of kind 1 (the block directory), and by default a pointer to the checksum table and the artifact digest (section 4.7); a writer told not to seal leaves out the table, and an artifact without it or without the digest is a valid one (section 1.4). The header and the manifest agree on where the directory pointer table lies, as chapter 1 requires.

### 4.2 The block directory

The block directory is a table of 64 byte entries, one per block, in file order. A block carries its offset, its stored length, the length once decoded (equal while no codec is used), a count, its spatial cell, the bounds of its entities, a kind and a subtype, flags, a codec id and the id of the capability it belongs to. ADR 0003 priced the entry at 56 bytes and ADR 0006 at 64 once the codec and the uncompressed length were added; ADR 0008's kind and flags, and the capability id that lets a reader skip a block it does not know from its descriptor alone (chapter 5), fit in the same 64 bytes.

| offset | size | name | encoding | meaning |
|---|---|---|---|---|
| 0 | 8 | offset | u64 | absolute offset of the stored block, a multiple of 8 |
| 8 | 4 | stored_length | u32 | bytes of the block as stored |
| 12 | 4 | uncompressed_length | u32 | bytes of the block once decoded; equal to `stored_length` while the codec is 0 |
| 16 | 4 | count | u32 | entities, records, offset-table entries or streams in the block |
| 20 | 4 | cell | u32 | spatial cell id (P5.1); 0 means no cell and is never a cell of the spatial directory |
| 24 | 8 | min_x | f64 | bounds of the entities in the block; zero unless the has-bounds flag is set |
| 32 | 8 | min_y | f64 | see `min_x` |
| 40 | 8 | max_x | f64 | see `min_x` |
| 48 | 8 | max_y | f64 | see `min_x` |
| 56 | 2 | kind | u16 | block kind from the table in section 4.2 |
| 58 | 2 | subtype | u16 | geometry type of a hot block, payload kind of an arena, otherwise 0 |
| 60 | 1 | flags | u8 | bit 0 must-understand, bit 1 has-bounds; the rest zero |
| 61 | 1 | codec | u8 | codec id from the table in section 4.2; 0 stored as it is |
| 62 | 2 | capability | u16 | the registry id of the capability the block belongs to; zero for a block of a kind the format defines |

The block kinds:

| id | name | holds | subtype | count |
|---|---|---|---|---|
| 1 | hot | a hot geometry block (chapter 2) | the hot geometry type, 1 to 4 | entities |
| 2 | records | the advanced curve records (chapter 3) | 0 | records |
| 3 | arena | one advanced payload arena (chapter 3) | the payload kind, 1 to 5 | offset-table entries |
| 4 | components | the component stream set | 0 | streams |
| 5 | spatial | the spatial directory (`docs/STREAMING.md` chapter 1) | 0 | directory nodes |
| 6 | refs | the per-cell payload references (`docs/STREAMING.md` chapter 2) | 0 | cells that have references |
| 7 | straddlers | the straddler lists (`docs/STREAMING.md` section 3.2) | 0 | listed entities |
| 8 | tier0 | the Tier 0 stream of one index leaf (`docs/STREAMING.md` section 4.5) | 0 | entities the leaf's Tier 0 covers |
| 9 | raster_index | reserved, capability-owned by 21 (`docs/RASTER.md`): the level table and tile table of one raster, `cell` = its `RasterId` | 0 | tiles stored |
| 10 | raster_tiles | reserved, capability-owned by 21 (`docs/RASTER.md`): the encoded tiles of one (raster, level, chunk), `cell` = its `RasterId` | `level * 1024 + chunk` | tiles in the chunk |
| 11 | calibration | reserved, capability-owned by 22 (`docs/CALIBRATION.md`): the scale and the georeference of the artifact, one block, `cell` 0 | 0 | records present (1 to 3) |
| 12 | source_revision | reserved, capability-owned by 29 (`docs/SOURCE_REVISION.md`): what the artifact was compiled from, one block, `cell` 0 | 0 | 1 |
| 13 | identity_header | reserved, capability-owned by 30 (`docs/IDENTITY.md`): the lineage, the ordinal and `next_id` of the artifact, one block, `cell` 0 | 0 | 1 |
| 14 | identity_ids | reserved, capability-owned by 30 (`docs/IDENTITY.md`): the stable ids and revisions of last change of up to 32,768 entities, `cell` = the page index | 0 | entities in the page |
| 15 | identity_lookup | reserved, capability-owned by 30 (`docs/IDENTITY.md` section 8), no writer emits it yet: a page of (stable id, entity) rows in id order, `cell` = the page index | 0 | rows in the page |
| 16 | identity_index | reserved, capability-owned by 30 (`docs/IDENTITY.md` section 8): the first id of each lookup page, the successor records and the weak list, one block, `cell` 0 | 0 | 1 |
| 17 | identity_map | reserved, capability-owned by 30 (`docs/IDENTITY.md` section 10): a page of the id map, up to 32,768 records in key order, written only when bit 3 of the identity header is set, `cell` = the page index | 0 | records in the page |
| 18 | leaf_subblocks | reserved, capability-owned by 31 (ADR 0024): the exact payload of one index leaf as sub-blocks, a table then each sub-block compressed alone, `cell` = the leaf | the hot geometry type | entities in the leaf |

Kinds 9 and 10 are not in `BlockKind::ALL` and not a kind "the format defines" for DIR-02: their entries name capability 21, a reader that does not implement it skips them as `UnknownBlockKind` naming 21, and the rest of the kind table is unchanged. The writer puts them after every kind the format defines, so the canonical order (group, cell, kind, subtype) puts every kind 9 block next to the others, by `RasterId`, and then every kind 10 block by `RasterId` and `level * 1024 + chunk`; LAYOUT-04 keys are therefore unique, and ascending by level inside a raster. Both are optional (the must-understand flag is clear), carry the has-bounds flag (the footprint of the raster's visible box in source space for a kind 9 block, the box of the chunk's tiles for a kind 10 block), are stored with codec 0 (a tile is read as a range of its chunk, which a compressed block would not allow) and name capability 21. The layout of both is `docs/RASTER.md` sections 2 and 3; a reader reads the index of a raster the first time that raster is asked for, and a tile is one range inside its chunk, checked against the index's XXH3-64 before it is returned (INTEGRITY-05), whether or not the file has a checksum table. The chunk's own checksum in the table is full validation's.

Kind 11 is not in `BlockKind::ALL` either: its one entry names capability 22 (ADR 0019), a reader that does not implement 22 skips it as `UnknownBlockKind` naming 22 and reports `Effect::Uncalibrated`, and the writer puts it after every other block of a lower kind, kinds 9 and 10 included, because the directory ascends by kind (LAYOUT-04): it is the last block unless the file also has a source revision or an identity (kinds 12 to 18), which follow it, and a re-calibration rewrites it, the blocks after it, the checksum table and the directory. It is optional, carries no bounds, is stored with codec 0 and is held to LIMIT-17 before it is fetched. The layout is `docs/CALIBRATION.md`.

Kind 12 is not in `BlockKind::ALL` either: its one entry names capability 29 (issue 346), a reader that does not implement 29 skips it as `UnknownBlockKind` naming 29, and the writer puts it after the calibration (kind 11), because the directory ascends by kind (LAYOUT-04). It is optional, carries no bounds, is stored with codec 0 and is held to LIMIT-19 before it is fetched. The layout is `docs/SOURCE_REVISION.md`.

Kinds 13 to 17 are not in `BlockKind::ALL` either: their entries name capability 30 (issues 347, 400 and 404), a reader that does not implement 30 skips all of them as `UnknownBlockKind` naming 30, and the writer puts them after the source revision, as the last blocks. All are optional and carry no bounds. The header is stored with codec 0, and an id page is stored with codec 2 (deflate) when that is smaller and codec 0 when it is not. Kinds 15 and 16 are specified in `docs/IDENTITY.md` section 8 and kind 17 in section 10; a map page is stored like an id page. The header is held to LIMIT-20 before it is fetched, is read the first time identity is asked for and never at open, and is written for every artifact that has identity; the pages are written from the second revision of a lineage on, one for each 32,768 entities, and are in no read plan. The layout is `docs/IDENTITY.md`.

Kind 18 is not in `BlockKind::ALL` either: its entries name capability 31 (issue 430, ADR 0024), which is required, so a reader that does not implement 31 refuses the file with NEGOTIATE-01 before it reads a block. A file has one block of kind 18 for each leaf and hot geometry type, written only when the writer is asked to (`ContainerWriter::leaf_subblock_bytes`, off by default), in place of the hot block, after every block of a lower kind. The block is stored with codec 0 and holds a table (an 8 byte header with the sub-block count, the codec id of the sub-blocks and three zero bytes, then 56 bytes for each sub-block: offset, stored length, decoded length and entity count as u32, the bounds as four f64, and the xxh3 checksum of the stored bytes) and then the sub-blocks, each a hot block compressed alone, in the order of the table, which is the Hilbert order of the entities. A reader fetches the table (one range of at most 4 KiB for 72 sub-blocks or fewer), then only the sub-blocks whose bounds touch the viewport. Every count, offset and length is checked before it sizes an allocation or a read, and a sub-block is held to LIMIT-01, LIMIT-02 and LIMIT-03 as a block is. The rules are `SUBBLK-01` to `SUBBLK-09` in section 4.7.

Flag bit 0 is must-understand: a reader that does not know the kind refuses the file (ADR 0008). Geometry blocks carry it; the component stream set, the spatial directory, the reference arrays, the straddler lists and the Tier 0 blocks do not, so a reader that does not know them skips them. Flag bit 1 says the bounds are meaningful: a hot block and the record block carry the union of the bounds the caller gave their entities, the spatial directory carries the box of its root, the straddler lists carry the union of the boxes they list, a Tier 0 block carries the bounds of its leaf, an arena or a component set carries none and its four bounds are zero. The codec ids are in section 4.7; a codec id the reader does not know refuses a must-understand block and skips an optional one. The capability id is 0 for every kind this chapter defines and, for a block of a kind the reader does not know, names the capability the block belongs to (chapter 5). A reader checks every entry before using it:

| rule | meaning |
|---|---|
| DIR-01 | the table is not a whole number of 64 byte entries |
| DIR-02 | a reserved field is not zero, or a capability id is set on a block of a kind the format defines (the kind fixes it) |
| DIR-03 | a flag bit other than must-understand and has-bounds is set |
| DIR-04 | a must-understand block of a kind the reader does not know (an optional one is kept and skipped) |
| DIR-05 | a codec id the reader does not know on a must-understand block (on an optional one the entry is kept and skipped) |
| DIR-06 | a block that starts before the end of the header, runs past the end of the artifact, or whose end overflows |
| DIR-07 | a block that does not start on a multiple of 8 |
| DIR-08 | a block that starts before the previous block ends |
| DIR-09 | stored and uncompressed lengths that differ while the codec is 0 |
| DIR-10 | bounds that are not finite, in range and ordered, or non-zero without the has-bounds flag |
| DIR-11 | a block that overlaps the manifest or the directory table (checked when the caller knows where they are) |

### 4.3 Canonical order

Every order below is decided by the writer from the content, never from the order of arrival. A block is one group of entities that share a block kind, a spatial cell id and a geometry type; the writer does not split a group by size (that is tuning, P8.6), so a group is one block.

| key | orders | ascending by |
|---|---|---|
| block kind | the blocks of the file | the kind id of section 4.2, so hot blocks come first, then the spatial directory, the reference arrays, the straddler lists and the Tier 0 blocks, when there are any, last |
| spatial cell id | the blocks of one kind | the cell id the caller gave the entity (a leaf of the spatial directory, `docs/STREAMING.md` chapter 1; the writer only orders by it) |
| geometry type | the blocks of one kind and cell | the hot geometry type or the payload kind |
| `EntityId` | the entities inside a block | the id, so a block's id column ascends and equal sets of entities give equal columns |
| capability id | the manifest's capability table | the stable id from the registry (P3.4), each declared once |
| stream id | the streams of the component set | the capability id, which is the id of a stream (P3.7) |

The advanced curves are written as K chunks, each a record block and its five arenas (six blocks), and chunk k is in cell k, so the cells of the records and arenas number the chunks and are not cells of the spatial directory. A composite names other records of its own block, so the writer puts a composite and every curve it names, directly or through other composites, in one chunk; a component is never split and nothing is copied, and a component bigger than the chunk size is a chunk of its own. Components are ordered by their lowest entity id and packed into a chunk until it holds the chunk size in bytes of record and arena data (256 KiB by default, `ContainerWriter::advanced_chunk_bytes`; it was 64 KiB until P8.6), so a file whose curves fit is one chunk, in cell 0. The rows of a chunk are numbered from 0 in ascending `EntityId` order, and `PayloadRef { block_id, slot }` names the chunk's record block and the row in it. The record blocks and the arenas are one group in the canonical order (group, then cell, then kind, then subtype), so the six blocks of a chunk are adjacent, the record block first and then the arenas by subtype, and a reader gets a chunk in one range; the record block is 32 bytes a row, and the entry of a record block carries the union of the bounds of its curves. An advanced curve given a spatial cell is refused. A cell can still reference a curve by the row of its chunk's record block (`docs/STREAMING.md` section 2.8), so a reader knows which chunks a cell needs. Cell 0 means no cell: it is the cell of the first advanced chunk, the component set, the spatial directory and the reference arrays, and the spatial directory reserves it, so no leaf of the directory is cell 0 and a file that carries a spatial directory is refused if a hot block is in cell 0 (`SPD-10`). A hot block written without a spatial directory may still be in cell 0, and the block kind says what a block in cell 0 is. The payloads of the straddler lists are hot blocks too, but no leaf of the directory holds them: they are in the cells from `STRADDLER_CELL_FIRST` (0xF0000000) up, one cell for each page of the lists, and the spatial directory neither numbers a leaf that high (`SPD-09`) nor counts a hot block in such a cell against its leaves (`SPD-10`). The straddler lists are stored as they are, whatever codec the policy names for the other kinds, so a reader fetches their index in one range and a page in another. A reader older than this change skips the lists at this layer, since the block is optional, but its spatial directory refuses a file that has straddler payloads at `SPD-10` (a hot block in a cell the directory does not have), so a writer emits them only for readers that know these cells. A Tier 0 block is in the cell of its leaf, one block for each leaf, so the blocks of kind 8 ascend by leaf id; cell 0, a straddler payload cell and a second block for one cell are refused by the writer (`WRT-14`). The block is compressed with deflate whatever codec the policy names for the other kinds (LZ4 until P8.6), and stored as it is when that is not smaller (section 4.7). The records are in ascending `EntityId` order and the arenas number their entries in the order the writer first needs them, which is the same order, so shared payloads land on the same entry whatever order the curves were pushed in (section 3.6). The capabilities are those the caller listed plus those of the streams pushed, each once, and each is declared with the version and requirement the registry gives it; the manifest's minimum reader is the highest minimum reader of the required capabilities, and at least 1.0.0. An optional capability is skippable by definition, so it never raises that hoist: a file that carries capability 21 still opens, degraded, in a 1.0.0 reader.

Every scalar of every block, the directory and the manifest is written with an explicit little-endian conversion, so nothing depends on the byte order of the host that wrote it. The tests write the same input on x86_64 and on arm64 and compare the digests with a committed golden file.

### 4.4 Stable metadata

The producer id, the producer version and the corpus revision are exactly what the caller gives the writer, and there is no timestamp. No absolute path, host name, user name, environment variable, process id, hash-map iteration order or address-derived value is read, so a file written from another directory, host or time zone is the same file. Bounds are normalised so that negative zero is written as positive zero. The bounds `push_curve` derives for a model curve are conservative boxes from comparisons and additions only (vertices, control points, end points, or the whole circle or ellipse for an arc), because the model's own bounds of an arc go through `sin_cos` and `atan2`. The writer calls no libm function. The angle of a rotated circle or ellipse frame is the angle of its x axis by `pvec_numeric::detmath::atan2`, which is fdlibm's arctangent written with `+ - * /` and nothing else, so it is within one ulp of the true angle and the same on every machine. A rotated circle is stored as the arc that starts on its axis (the start is the rotation plus the model's start, brought into `[0, 2 pi)`), and a rotated ellipse keeps the rotation as the first of its three angles; the box of a rotated ellipse is the circle of its larger semi-axis. `ContainerWriter::derived` lists each stored rotation with a bound on its error, so a caller can report it. A frame along x derives nothing. A curve whose stored form would still need a libm function is refused (WRT-08) instead of being stored with a last bit that belongs to the C library of the machine.

### 4.5 Refusals

Each refusal is a typed `WriteError` with a rule identifier.

| rule | meaning |
|---|---|
| WRT-01 | there is no entity to write (component streams alone are not an artifact) |
| WRT-02 | an entity id is used by two entities, whatever their geometry types |
| WRT-03 | an advanced curve was given a spatial cell; cells belong to hot blocks |
| WRT-04 | a capability id the registry does not know |
| WRT-05 | two component streams of one capability |
| WRT-06 | bounds that are not finite, in range and ordered, on an entity or as the source bounds |
| WRT-07 | a block or the artifact does not fit its 32-bit length fields |
| WRT-08 | a curve the container cannot store exactly and deterministically |
| WRT-09 | a hot block builder refused (the error carries its HOT rule) |
| WRT-10 | an advanced block builder refused (the error carries its ARN rule) |
| WRT-11 | the component stream encoder refused |
| WRT-12 | the manifest refused (the error carries its container error) |
| WRT-13 | the semantic model refused |
| WRT-14 | a Tier 0 block in cell 0 or in a straddler payload cell, or a second Tier 0 block for one cell |
| WRT-15 | raster tiles the container cannot store: tiles for a raster the placement stream does not place, a tile outside its grid or given twice, a tile longer than a chunk, a grid over the ceiling (the error carries its RASTER rule) |
| WRT-16 | the raster placement stream is refused (the error carries its RASTER rule) |
| WRT-17 | a raster tile the reader would refuse: its header is not the placement's edge, bit depth and channels, it is not one image and nothing after it, or it is over the ceiling of a tile (the error carries its RASTER-03, RASTER-04 or LIMIT-15 rule) |
| WRT-18 | the calibration is one a reader would refuse (the error carries its CAL rule, `docs/CALIBRATION.md`) |
| WRT-19 | the source revision record is one a reader would refuse (the error carries its SRC rule, `docs/SOURCE_REVISION.md`) |
| WRT-20 | the identity table is one a reader would refuse, or does not hold one id for each entity (the error carries its IDENT rule, `docs/IDENTITY.md`) |
| WRT-21 | identity was asked for over so many entities that carrying their keys is estimated to hold more than the writer's memory budget, when it is handed over as a table (`docs/IDENTITY.md`) |
| WRT-22 | the sub-blocked leaves are ones a reader would refuse, or a leaf has more sub-blocks than the table allows (the error carries its SUBBLK rule, `docs/CONTAINER.md`) |

### 4.6 Review checklist

A change to the writer, the directory or a block builder is reviewed against these, and the `determinism` tests and the source scan in `tests/determinism.rs` enforce them:

* No wall-clock time, no `SystemTime` or `Instant`, reaches the output.
* No absolute path, no current directory, no environment variable and no hostname reaches the output.
* No hash-map iteration order reaches the output: a `HashMap` or `HashSet` may be looked up, never iterated.
* No pointer value or address reaches the output, and no pointer is formatted.
* Every scalar is written with `to_le_bytes` (or its sibling), never with a native-endian conversion.
* No transcendental function runs on the write path, because its last bit is the platform's.
* A new canonical-ordering key gets a `SortKey`, a fixture where it matters and a mutation test that goes red without it; a key with no mutation test is not covered.
* A new field of the artifact is written from caller-supplied or derived values only.

### 4.7 Compression and integrity

Blocks compress independently, so that a reader that wants one block decompresses one block, and each directory entry says how: its codec id, its stored length and its decoded length. The codec may differ per kind of block and per file, and an uncompressed block (codec 0) is always legal.

| id | codec | stream |
|---|---|---|
| 0 | none | the block as it is |
| 1 | lz4 | an LZ4 block with no size prefix; the decoded length is the entry's |
| 2 | deflate | raw deflate, level 6, with no zlib or gzip wrapper |

The writer takes a codec per kind of block (`WriterOptions`), and stores a block compressed only when that is smaller than it was, so a block that does not shrink stays at codec 0. The default policy stores hot blocks with deflate, the advanced records and arenas with LZ4 and every other kind as it is (`docs/bench/TUNING.md`, P8.6). The Tier 0 blocks (kind 8) are the one kind whose codec the policy does not choose: they are always deflate, because a leaf's stream is fetched whole in one range. The measurement of `docs/STREAMING.md` section 4.7 (a million entities, 15,625 leaves) stored 0.795 of the raw bytes with LZ4 at under a microsecond a leaf against 0.666 with deflate at about ten times the LZ4 decode time, and they were LZ4 for that reason until P8.6 (`docs/bench/TUNING.md`): with leaves of 32,768 entities a leaf is a request of hundreds of kilobytes, the link is what a viewer waits on, and deflate's smaller leaf is the shorter wait. Both codecs are pure Rust, and the same input gives the same bytes for the version of the codec crate that `Cargo.lock` pins and the same pointer width (LZ4's match finder differs on 32-bit targets, so a wasm32 writer's LZ4 is not a 64-bit writer's, and deflate has no such difference); a compressed artifact is canonical for that version and width, and a change of codec version is a change of artifact. A reader holds the decoded length to the expansion ratio of `docs/SECURITY_LIMITS.md` before it reserves it, decompresses into exactly that length, and refuses a stream that has more to write (`CODEC-01`), ends short (`CODEC-02`) or is not valid (`CODEC-03`).

Two levels of integrity, from ADR 0006. The block checksum table is one XXH3-64 of the stored bytes of each block, little-endian, eight bytes per block, in directory order, at the offset and length the manifest gives; it is verified when a block is fetched and before the block is decompressed or parsed, so a corrupt block never reaches either. The artifact digest is the SHA-256 of the whole file with its own 32 bytes in the manifest read as zero, so it covers the header, the manifest, every block, the table, the directory and the padding, and a change to any of them is seen, including to the ones no block checksum covers. A reader verifies it on request by reading the file in chunks of at most 1 MiB, not at every open. The refusals:

| rule | meaning |
|---|---|
| CODEC-01 | a stream that has more to write than the length its descriptor declares (it is stopped at that length) |
| CODEC-02 | a stream that ends short of the length its descriptor declares |
| CODEC-03 | a stream that is not valid for its codec |
| INTEGRITY-01 | the SHA-256 of the file, with the digest's own bytes read as zero, is not the digest in the manifest (including a digest declared present that is all zero) |
| INTEGRITY-02 | the block checksum table is not one 8 byte sum per block, overlaps a block, or runs into the directory |
| INTEGRITY-03 | the XXH3-64 of a block's stored bytes is not the sum in the table |
| INTEGRITY-04 | the reader was configured to require integrity and the file has no checksum table or no digest |
| INTEGRITY-05 | the XXH3-64 of a raster tile's stored bytes is not the checksum in its index entry (checked on every tile read, whether or not the file has a checksum table) |
| SUBBLK-01 | a block of kind 18 shorter than its 8 byte header, or than the table its count declares |
| SUBBLK-02 | a sub-block count of zero or above 65,536 |
| SUBBLK-03 | a reserved header byte that is not zero, or a sub-block codec id the reader does not know |
| SUBBLK-04 | a sub-block that is empty, starts inside the table or before the end of the one before it, or ends past the block |
| SUBBLK-05 | sub-block bounds that are not finite and ordered, or a sub-block with no entities |
| SUBBLK-06 | a sub-block stored as it is (codec 0) whose stored and decoded lengths differ |
| SUBBLK-07 | a sub-block that does not decompress to its declared length |
| SUBBLK-08 | a sub-block whose stored bytes do not match the checksum of its entry |
| SUBBLK-09 | a table that disagrees with the directory entry of its block (the count, the kind, the capability, the codec) or with the hot block it describes (the entity count, the geometry type) |

The measurement behind the codec ids is `docs/spikes/04-6-compression.md`; the writer's default policy is the one `docs/bench/TUNING.md` records (P8.6).

### 4.8 Bounded-memory writing

`ContainerWriter` keeps every push until `finish`, and the facade's indexed writer keeps a second copy of them, so its memory grows with the drawing (`docs/BENCHMARKS.md`, "Writer memory", has the curve). `SpillWriter` takes the same pushes and writes the same artifact, byte for byte, whatever the budget, the order of the pushes and the codec policy; a test holds the two to each other on every fixture, and the golden digests of this chapter are the in-memory writer's. It keeps its pushes in files, builds one block at a time and writes the artifact to a sink that needs no seek. The container does no file access (the boundary test of the API crates holds it to that), so the files are behind a trait, `SpillStore`, which the caller implements: numbered files that are appended to and read anywhere, removed with the store whether the writer finished, failed or was dropped. The facade's `PvecWriter::with_spill` makes a directory under a root the caller names and nothing anywhere else.

The build runs in four steps. A push is written to a log at once (hot entities, advanced curves, component streams and the tiles of rasters each have one) and only its id goes to a sorter, which is how a duplicate id and a gap in the ids are found without holding them. The hot entities are then put in their blocks by an external merge sort: by cell, geometry type and id when the caller named the cells, and by the Hilbert key of the centre of the bounds and then the id when the writer is indexed, which is the order the spatial directory cuts its cells in, so one pass numbers the cells and fills the blocks. Every block, once built and compressed with the same function the in-memory writer uses, is appended to a block spool with its directory entry. The advanced curves are cut into chunks by the same packing as well: the id, offset and size of each curve go to a sorter and the chunks are planned in one pass over them in id order, with only the composites and the curves they name held in memory; a component of composites and the curves they name is loaded together. The rasters go through the tile table of `raster::build_with`, which asks for the bytes of a tile when it reaches it and hands each chunk on as soon as it is full.

Last, the artifact is laid out from the spool in the canonical order of section 4.3. The artifact digest is in the manifest, which comes first, and covers the whole file, so the layout is run twice over the spool, once into the hash and once onto the sink. Nothing reaches the sink unless every block was built and every rule of section 4.5 was checked, so a refusal writes nothing, and a sink that fails is an error of its own (the files are removed all the same).

What is held at once is: up to a quarter of the budget of records in each of the two sorters the pushes feed (the ids and the advanced curves), and at the finish up to the whole budget in the sorter that orders the hot entities while the curve sorter still holds its quarter, so at most one and a quarter times the budget in all (a record counts as its bytes and 64 more), 16 KiB for each of at most 64 runs open in a merge, the entities of the biggest block being built, a record for each composite curve, a directory entry for each block, and a table entry for each raster tile. The biggest block is a leaf of the spatial directory for an indexed writer (at most `cell_capacity` entities), and every entity of one geometry type in a cell for a writer without cells, where it is the whole drawing: a writer that has to stay bounded is the indexed one.

## 5. Negotiation and skipping blocks

A reader that meets a block it has never heard of has to skip it correctly, without parsing its payload, or every future capability is a breaking change. This chapter is the contract that makes optional capabilities additive. Negotiation is capability-based and not a single version number (ADR 0008), so it is about sets: what the manifest declares, and what a reader supports.

### 5.1 What a reader supports

`ReaderCapabilities` is the set and the versions a build supports: for each capability id, the major version it implements and the newest minor of it. A file declares each capability it uses in the manifest (chapter 1) with the version it was written at and a requirement, required or optional. Matching them gives one of three outcomes.

### 5.2 The three outcomes

| outcome | when | what the reader does |
|---|---|---|
| `Open` | every declared capability is supported, at a major version the reader implements | reads the file |
| `OpenDegraded` | an optional capability is not supported, or is declared at a major version the reader does not implement, or a block is of a kind or a codec the reader does not know | reads the file, skips what it cannot read, and returns a `PartialOpen` that lists the skipped capability ids and blocks |
| `Refuse` | a required capability is not supported, or is declared at another major version, or the file needs a newer reader | opens nothing, and the refusal names the capability id and the version the file declares |

A newer minor version of a capability the reader supports opens: a minor only adds, and what it adds is ignorable by the growth rules of section 1.7. `version_gaps` lists those capabilities with the version the file declares and the one the reader implements, so a consumer can report the gap. A newer major of an optional capability is skipped, and of a required one is refused. The registry's own rules apply first: a capability whose class is never required (component, raster, calibration) cannot be declared required, and an extension the registry lists as optional cannot be declared required by a file.

Refusals are `Refusal` values and carry a rule:

| rule | meaning |
|---|---|
| NEGOTIATE-01 | a required capability is not supported by the reader, or not known to it at all; the refusal names its id and the version the file declares |
| NEGOTIATE-02 | a required capability is declared at a major version the reader does not support (a newer minor of a supported major opens) |
| NEGOTIATE-03 | the file needs a newer reader than this one (its minimum reader, or a required capability's) |
| NEGOTIATE-04 | a capability whose class is never required (a component, the raster or the calibration capability) or an optional extension is declared required, which the registry does not allow |
| NEGOTIATE-05 | a block names a capability id the manifest does not declare |
| NEGOTIATE-06 | a block of a kind a capability owns (kinds 9 and 10 belong to capability 21, kind 11 belongs to capability 22, kind 12 belongs to capability 29, kinds 13 to 17 belong to capability 30, kind 18 belongs to capability 31) names another capability, or none |

### 5.3 The skip contract

A block carries everything needed to skip it in its directory entry: its kind id, the capability id it belongs to (0 for the kinds this format defines), its offset and stored length, its codec id and its decoded length. A reader skips a block from a descriptor alone, and never requests a byte of its payload:

* a block of a kind the reader does not know is skipped when its must-understand bit is clear, and refuses the file when it is set (`DIR-04`);
* a block with a codec the reader does not know is skipped on the same terms (`DIR-05`);
* a block whose capability the reader skipped is skipped with it;
* a block of a kind a capability owns (kinds 9 and 10, which belong to capability 21, kind 11, which belongs to capability 22, kind 12, which belongs to capability 29, kinds 13 to 17, which belong to capability 30, and kind 18, which belongs to capability 31; none is in `BlockKind::ALL`) is handed to that capability when the reader implements it, and is skipped as a kind the reader does not know, naming the capability from its entry, when it does not. It must name its owner and no other capability (`NEGOTIATE-06`).

A skipped block is not fetched, not checksummed, not decompressed, not parsed and not counted in a read plan, and a coalesced request never reads across it. The one exception is the explicit whole-file digest verification, which reads every byte by definition. The reader reports it, and the entity counts and the geometry it reads are bit-identical to the same file without the block. A block cannot name a capability the manifest does not declare (`NEGOTIATE-05`), and a block of a kind the format defines names none (`DIR-02`), because its kind fixes it.

### 5.4 What a new capability must satisfy to be optional

A capability is optional, and so skippable by an old reader, only if it satisfies every one of these. One it cannot satisfy is required, and an old reader refuses the file, which is the right outcome.

1. It adds information about the drawing and never changes what a geometry block says. Style, text, hatch and provenance are the examples; a new geometry kind is not, it needs an ADR and a section of `docs/ISO_PROFILE.md` (ADR 0008) and is always required.
2. Every block it writes has the must-understand bit clear, and the descriptor of each names the capability id. This path is first used by capability 21 (`raster`, kinds 9 and 10), which is why DIR-02 reads "a kind the format defines".
3. The manifest declares it with the optional requirement and the version it was written at.
4. Its blocks are delimited by their descriptors alone: a reader never needs to read a payload to know where it ends.
5. Nothing a reader that does skip it must read points into it: no geometry block, record or arena refers to a block of the capability.
6. Its id comes from the registry (`docs/CAPABILITIES.md`, `docs/EXTENSIONS.md`) and is never reused.

### 5.5 The report and re-writing

`PartialOpen` lists the skipped capability ids with their versions, names and what each leaves undone (entities unstyled, entities without a component, an image or a calibration the reader cannot show, or unknown), the skipped blocks, and the number of entities a skipped capability may apply to, so a consumer can say so and not silently drop content. Which entities a skipped stream names is in its payload, which is not read.

Re-writing a file whose optional blocks the reader did not understand has one answer per path. A rewrite that goes through the decoded model refuses (`PartialOpen::ensure_lossless_rewrite`), because the model cannot carry what was not decoded. A tool that must keep the blocks copies them as they are, through `read_stored` and `assemble`, and preserves them byte for byte, the descriptor and the checksum included. Both are tested.

## 6. An annotated example

This is a real file, written by the container writer from one line from (0, 0) to (10, 0) in millimetres and one
component stream, with the default integrity options and no compression (so that the blocks can be read by eye; the writer's default compresses hot blocks since P8.6). It is 528 bytes. A test (`issue_67_walkthrough.rs`) regenerates it
and fails if the dump below differs by a byte, then reads the capabilities and the blocks out of the dump itself using
only the offsets of sections 1.2, 1.3 and 4.2, so this chapter and the writer cannot drift apart.

<!-- example:begin -->
```text
00000000  89 50 56 45 43 0d 0a 1a  01 00 00 00 04 03 02 01
00000010  40 00 00 00 01 02 00 00  40 00 00 00 00 00 00 00
00000020  d0 00 00 00 00 00 00 00  e0 00 00 00 00 00 00 00
00000030  18 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
00000040  02 00 01 00 02 00 00 00  fc a9 f1 d2 4d 62 50 3f
00000050  00 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
00000060  00 00 00 00 00 00 24 40  00 00 00 00 00 00 00 00
00000070  01 00 00 00 00 00 00 00  01 00 00 00 00 00 00 00
00000080  80 01 00 00 00 00 00 00  10 00 00 00 00 00 00 00
00000090  ae 53 dc 47 7f 9c e9 5a  cb 5b de 3a 9f 8f 7d b4
000000a0  f4 d3 c4 57 b3 7e 66 9b  71 fa 66 9f 22 a1 ec 56
000000b0  10 00 00 00 01 00 00 00  00 00 00 00 00 00 00 00
000000c0  01 00 00 00 01 00 00 00  00 00 01 00 00 00 00 00
000000d0  0e 00 00 00 02 00 00 00  00 00 02 00 00 00 00 00
000000e0  01 00 00 00 00 00 00 00  90 01 00 00 00 00 00 00
000000f0  80 00 00 00 00 00 00 00  70 76 65 63 2d 64 6f 63
00000100  2d 65 78 61 6d 70 6c 65  31 00 00 00 00 00 00 00
00000110  50 56 48 31 01 00 01 00  01 00 00 00 00 00 00 00
00000120  48 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
00000130  00 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
00000140  00 00 00 00 00 00 00 00  00 00 00 00 00 00 24 40
00000150  00 00 00 00 00 00 00 00  50 56 43 53 01 00 00 00
00000160  01 00 00 00 00 00 00 00  0e 00 00 00 01 00 00 00
00000170  00 00 00 00 01 00 00 00  00 00 00 00 00 00 00 00
00000180  d9 6b a8 9e 3c f3 fe 44  9e ae 4a a2 f8 e8 f6 33
00000190  10 01 00 00 00 00 00 00  48 00 00 00 48 00 00 00
000001a0  01 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
000001b0  00 00 00 00 00 00 00 00  00 00 00 00 00 00 24 40
000001c0  00 00 00 00 00 00 00 00  01 00 01 00 03 00 00 00
000001d0  58 01 00 00 00 00 00 00  28 00 00 00 28 00 00 00
000001e0  01 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
000001f0  00 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
00000200  00 00 00 00 00 00 00 00  04 00 00 00 00 00 00 00
```
<!-- example:end -->

Reading it with the tables above, offsets in hex:

| bytes | field | value | meaning |
|---|---|---|---|
| 0x00 to 0x07 | magic | `89 50 56 45 43 0d 0a 1a` | checked first, from these eight bytes alone |
| 0x08, 0x0a | container_major, container_minor | 1, 0 | a reader that implements major 1 goes on |
| 0x0c | byte_order | `04 03 02 01` | 0x01020304 little endian |
| 0x10 | header_len | 0x40 | 64 bytes, so the manifest may start at 0x40 or later |
| 0x14, 0x15 | block_checksum, artifact_checksum | 1, 2 | XXH3-64 per block, SHA-256 for the artifact |
| 0x18, 0x20 | manifest_offset, manifest_length | 0x40, 0xd0 | the manifest ends at 0x110, where the first block starts |
| 0x28, 0x30 | directory_table_offset, directory_table_length | 0xe0, 0x18 | one 24 byte directory pointer, inside the manifest |
| 0x40 | length_unit | 2 | millimetre (section 1.5) |
| 0x42 | flags | 1 | bit 0: the artifact digest is present (0x90 to 0xaf) |
| 0x44 | capability_count | 2 | two 16 byte capability entries, at 0xc0 and 0xd0 |
| 0x48 | metres_per_unit | 0.001 | exactly the unit's factor |
| 0x50 to 0x6f | bounds | 0, 0, 10, 0 | min_x, min_y, max_x, max_y |
| 0x70 | min reader | 1.0.0 | the lowest registry reader version that may open the file |
| 0x78 | directory_count | 1 | the pointer at 0xe0 |
| 0x80, 0x88 | block_checksums_offset, length | 0x180, 0x10 | the per-block checksum table |
| 0xb0, 0xb4, 0xb8 | producer_id_len, producer_version_len, corpus_revision_len | 16, 1, 0 | `pvec-doc-example`, `1`, none; the text starts at 0xf8 |
| 0xc0 | capability entry 0 | id 1, version 1.0.0, requirement 1 | required: a reader without capability 1 refuses the file |
| 0xd0 | capability entry 1 | id 14, version 2.0.0, requirement 2 | optional: a reader without it opens the file and skips what belongs to it |
| 0xe0 | directory pointer | kind 1, offset 0x190, length 0x80 | the block directory, two 64 byte entries |
| 0x110 | block 0 | 0x48 bytes | the hot block (magic `PVH1`) |
| 0x158 | block 1 | 0x28 bytes | the component stream set (magic `PVCS`) |
| 0x190 | directory entry 0 | offset 0x110, kind 1, flags 3 | hot geometry: must-understand and has-bounds |
| 0x1d0 | directory entry 1 | offset 0x158, kind 4, flags 0, capability 0 | components: optional, so a reader that does not know kind 4 skips it |

To skip the block at 0x158 an implementer needs nothing but its directory entry: the offset 0x158 and the stored length
0x28 say where the next block would start, flag bit 0 is clear so the file is still readable, and not one byte of the
payload is requested, checksummed or parsed (section 5.3).
