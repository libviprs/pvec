use crate::directory::{BLOCK_ALIGN, BlockKind, ENTRY_LEN};
use crate::header::Header;
use crate::writer::WRITE_RULES;

pub(crate) fn render_chapter() -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "## 4. The writer\n\n\
The writer turns semantic geometry into one artifact, and the same input gives a byte-identical artifact: \
the same file whatever order the entities, capabilities and streams arrive in, whichever thread pushed \
them, whichever process or machine of the same pointer width wrote it (LZ4 stores different bytes on a \
32-bit target, section 4.7), and whenever it ran. An artifact that differed between two runs could not be cached by digest, could not be diffed in review and would make every fidelity report \
unreproducible. The caller decides the entity ids, the styles, the cells, the bounds, the unit, the \
producer identity and the capabilities to declare; the writer decides everything else.\n\n\
### 4.1 File layout\n\n\
The artifact is, in this order and with nothing between them but zero padding: the {header} byte header at \
offset 0, the manifest at offset {header}, the blocks, the block checksum table, and the block directory, which \
ends the file. Every block starts on a multiple of {align} bytes from the first byte of the file, the table and the \
directory too, so a block can be mapped and read in place. The manifest holds one directory pointer, of kind 1 (the \
block directory), and by default a pointer to the checksum table and the artifact digest (section 4.7); a writer \
told not to seal leaves out the table, and an artifact without it or without the digest is a valid one (section \
1.4). The header and the manifest agree on where the directory pointer table lies, as chapter 1 requires.\n\n\
### 4.2 The block directory\n\n\
The block directory is a table of {entry} byte entries, one per block, in file order. A block carries \
its offset, its stored length, the length once decoded (equal while no codec is used), a count, its spatial \
cell, the bounds of its entities, a kind and a subtype, flags, a codec id and the id of the capability it \
belongs to. ADR 0003 priced the entry at 56 bytes and ADR 0006 at 64 once the codec and the uncompressed length \
were added; ADR 0008's kind and flags, and the capability id that lets a reader skip a block it does not know from \
its descriptor alone (chapter 5), fit in the same 64 bytes.\n\n",
        header = Header::LEN,
        align = BLOCK_ALIGN,
        entry = ENTRY_LEN,
    ));
    s.push_str(&crate::spec::table(crate::directory::BLOCK_ENTRY_FIELDS));
    s.push_str(
        "\nThe block kinds:\n\n\
| id | name | holds | subtype | count |\n|---|---|---|---|---|\n",
    );
    for (kind, holds, subtype, count) in [
        (BlockKind::Hot, "a hot geometry block (chapter 2)", "the hot geometry type, 1 to 4", "entities"),
        (BlockKind::Records, "the advanced curve records (chapter 3)", "0", "records"),
        (
            BlockKind::Arena,
            "one advanced payload arena (chapter 3)",
            "the payload kind, 1 to 5",
            "offset-table entries",
        ),
        (BlockKind::Components, "the component stream set", "0", "streams"),
        (
            BlockKind::SpatialDirectory,
            "the spatial directory (`docs/STREAMING.md` chapter 1)",
            "0",
            "directory nodes",
        ),
        (
            BlockKind::CellRefs,
            "the per-cell payload references (`docs/STREAMING.md` chapter 2)",
            "0",
            "cells that have references",
        ),
        (
            BlockKind::Straddlers,
            "the straddler lists (`docs/STREAMING.md` section 3.2)",
            "0",
            "listed entities",
        ),
        (
            BlockKind::Tier0,
            "the Tier 0 stream of one index leaf (`docs/STREAMING.md` section 4.5)",
            "0",
            "entities the leaf's Tier 0 covers",
        ),
    ] {
        s.push_str(&format!("| {} | {} | {} | {} | {} |\n", kind.id(), kind.name(), holds, subtype, count));
    }
    s.push_str(
        "| 9 | raster_index | reserved, capability-owned by 21 (`docs/RASTER.md`): the level table and tile table of one raster, `cell` = its `RasterId` | 0 | tiles stored |\n\
| 10 | raster_tiles | reserved, capability-owned by 21 (`docs/RASTER.md`): the encoded tiles of one (raster, level, chunk), `cell` = its `RasterId` | `level * 1024 + chunk` | tiles in the chunk |\n\
| 11 | calibration | reserved, capability-owned by 22 (`docs/CALIBRATION.md`): the scale and the georeference of the artifact, one block, `cell` 0 | 0 | records present (1 to 3) |\n\
| 12 | source_revision | reserved, capability-owned by 29 (`docs/SOURCE_REVISION.md`): what the artifact was compiled from, one block, `cell` 0 | 0 | 1 |\n\
| 13 | identity_header | reserved, capability-owned by 30 (`docs/IDENTITY.md`): the lineage, the ordinal and `next_id` of the artifact, one block, `cell` 0 | 0 | 1 |\n\
| 14 | identity_ids | reserved, capability-owned by 30 (`docs/IDENTITY.md`): the stable ids and revisions of last change of up to 32,768 entities, `cell` = the page index | 0 | entities in the page |\n\
| 15 | identity_lookup | reserved, capability-owned by 30 (`docs/IDENTITY.md` section 8), no writer emits it yet: a page of (stable id, entity) rows in id order, `cell` = the page index | 0 | rows in the page |\n\
| 16 | identity_index | reserved, capability-owned by 30 (`docs/IDENTITY.md` section 8): the first id of each lookup page, the successor records and the weak list, one block, `cell` 0 | 0 | 1 |\n\
| 17 | identity_map | reserved, capability-owned by 30 (`docs/IDENTITY.md` section 10): a page of the id map, up to 32,768 records in key order, written only when bit 3 of the identity header is set, `cell` = the page index | 0 | records in the page |\n\
| 18 | leaf_subblocks | reserved, capability-owned by 31 (ADR 0024): the exact payload of one index leaf as sub-blocks, a table then each sub-block compressed alone, `cell` = the leaf | the hot geometry type | entities in the leaf |\n\n\
Kinds 9 and 10 are not in `BlockKind::ALL` and not a kind \"the format defines\" for DIR-02: their entries name capability 21, a reader that does not implement it skips them as `UnknownBlockKind` naming 21, and the rest of the kind table is unchanged. The writer puts them after every kind the format defines, so the canonical order (group, cell, kind, subtype) puts every kind 9 block next to the others, by `RasterId`, and then every kind 10 block by `RasterId` and `level * 1024 + chunk`; LAYOUT-04 keys are therefore unique, and ascending by level inside a raster. Both are optional (the must-understand flag is clear), carry the has-bounds flag (the footprint of the raster's visible box in source space for a kind 9 block, the box of the chunk's tiles for a kind 10 block), are stored with codec 0 (a tile is read as a range of its chunk, which a compressed block would not allow) and name capability 21. The layout of both is `docs/RASTER.md` sections 2 and 3; a reader reads the index of a raster the first time that raster is asked for, and a tile is one range inside its chunk, checked against the index's XXH3-64 before it is returned (INTEGRITY-05), whether or not the file has a checksum table. The chunk's own checksum in the table is full validation's.\n\n\
Kind 11 is not in `BlockKind::ALL` either: its one entry names capability 22 (ADR 0019), a reader that does not implement 22 skips it as `UnknownBlockKind` naming 22 and reports `Effect::Uncalibrated`, and the writer puts it after every other block of a lower kind, kinds 9 and 10 included, because the directory ascends by kind (LAYOUT-04): it is the last block unless the file also has a source revision or an identity (kinds 12 to 18), which follow it, and a re-calibration rewrites it, the blocks after it, the checksum table and the directory. It is optional, carries no bounds, is stored with codec 0 and is held to LIMIT-17 before it is fetched. The layout is `docs/CALIBRATION.md`.\n\n\
Kind 12 is not in `BlockKind::ALL` either: its one entry names capability 29 (issue 346), a reader that does not implement 29 skips it as `UnknownBlockKind` naming 29, and the writer puts it after the calibration (kind 11), because the directory ascends by kind (LAYOUT-04). It is optional, carries no bounds, is stored with codec 0 and is held to LIMIT-19 before it is fetched. The layout is `docs/SOURCE_REVISION.md`.\n\n\
Kinds 13 to 17 are not in `BlockKind::ALL` either: their entries name capability 30 (issues 347, 400 and 404), a reader that does not implement 30 skips all of them as `UnknownBlockKind` naming 30, and the writer puts them after the source revision, as the last blocks. All are optional and carry no bounds. The header is stored with codec 0, and an id page is stored with codec 2 (deflate) when that is smaller and codec 0 when it is not. Kinds 15 and 16 are specified in `docs/IDENTITY.md` section 8 and kind 17 in section 10; a map page is stored like an id page. The header is held to LIMIT-20 before it is fetched, is read the first time identity is asked for and never at open, and is written for every artifact that has identity; the pages are written from the second revision of a lineage on, one for each 32,768 entities, and are in no read plan. The layout is `docs/IDENTITY.md`.\n\n\
Kind 18 is not in `BlockKind::ALL` either: its entries name capability 31 (issue 430, ADR 0024), which is required, so a reader that does not implement 31 refuses the file with NEGOTIATE-01 before it reads a block. A file has one block of kind 18 for each leaf and hot geometry type, written only when the writer is asked to (`ContainerWriter::leaf_subblock_bytes`, off by default), in place of the hot block, after every block of a lower kind. The block is stored with codec 0 and holds a table (an 8 byte header with the sub-block count, the codec id of the sub-blocks and three zero bytes, then 56 bytes for each sub-block: offset, stored length, decoded length and entity count as u32, the bounds as four f64, and the xxh3 checksum of the stored bytes) and then the sub-blocks, each a hot block compressed alone, in the order of the table, which is the Hilbert order of the entities. A reader fetches the table (one range of at most 4 KiB for 72 sub-blocks or fewer), then only the sub-blocks whose bounds touch the viewport. Every count, offset and length is checked before it sizes an allocation or a read, and a sub-block is held to LIMIT-01, LIMIT-02 and LIMIT-03 as a block is. The rules are `SUBBLK-01` to `SUBBLK-09` in section 4.7.\n",
    );
    s.push_str(&format!(
        "\nFlag bit 0 is must-understand: a reader that does not know the kind refuses the file (ADR 0008). \
Geometry blocks carry it; the component stream set, the spatial directory, the reference arrays, the straddler lists and the Tier 0 blocks do not, so a reader that does not know them skips them. \
Flag bit 1 says the bounds are meaningful: a hot block and the record block carry the union of the bounds \
the caller gave their entities, the spatial directory carries the box of its root, the straddler lists carry the union of the boxes they list, a Tier 0 block carries the bounds of its leaf, an arena or a component set carries none and its four bounds are zero. The \
codec ids are in section 4.7; a codec id the reader does not know refuses a must-understand block and skips an \
optional one. The capability id is 0 for every kind this chapter defines and, for a block of a kind the reader does \
not know, names the capability the block belongs to (chapter 5). A reader checks every entry before using it:\n\n\
| rule | meaning |\n|---|---|\n{}\n",
        crate::directory::DIRECTORY_RULES
            .iter()
            .map(|(r, m)| format!("| {r} | {m} |"))
            .collect::<Vec<_>>()
            .join("\n")
    ));
    s.push_str(
        "\n### 4.3 Canonical order\n\n\
Every order below is decided by the writer from the content, never from the order of arrival. A block \
is one group of entities that share a block kind, a spatial cell id and a geometry type; the writer does \
not split a group by size (that is tuning, P8.6), so a group is one block.\n\n\
| key | orders | ascending by |\n|---|---|---|\n\
| block kind | the blocks of the file | the kind id of section 4.2, so hot blocks come first, then the spatial directory, the reference arrays, the straddler lists and the Tier 0 blocks, when there are any, last |\n\
| spatial cell id | the blocks of one kind | the cell id the caller gave the entity (a leaf of the spatial directory, `docs/STREAMING.md` chapter 1; the writer only orders by it) |\n\
| geometry type | the blocks of one kind and cell | the hot geometry type or the payload kind |\n\
| `EntityId` | the entities inside a block | the id, so a block's id column ascends and equal sets of entities give equal columns |\n\
| capability id | the manifest's capability table | the stable id from the registry (P3.4), each declared once |\n\
| stream id | the streams of the component set | the capability id, which is the id of a stream (P3.7) |\n\n\
The advanced curves are written as K chunks, each a record block and its five arenas (six blocks), and chunk k is in cell k, so the cells of the records and arenas number the chunks and are not cells of the spatial directory. A composite names other records of its own block, so the writer puts a composite and every curve it names, directly or through other composites, in one chunk; a component is never split and nothing is copied, and a component bigger than the chunk size is a chunk of its own. Components are ordered by their lowest entity id and packed into a chunk until it holds the chunk size in bytes of record and arena data (256 KiB by default, `ContainerWriter::advanced_chunk_bytes`; it was 64 KiB until P8.6), so a file whose curves fit is one chunk, in cell 0. The rows of a chunk are numbered from 0 in ascending `EntityId` order, and `PayloadRef { block_id, slot }` names the chunk's record block and the row in it. The record blocks and the arenas are one group in the canonical order (group, then cell, then kind, then subtype), so the six blocks of a chunk are adjacent, the record block first and then the arenas by subtype, and a reader gets a chunk in one range; the record block is 32 bytes a row, and the entry of a record block carries the union of the bounds of its curves. An advanced curve given a spatial cell is refused. A cell can still reference a curve by the row of its chunk's record block (`docs/STREAMING.md` section 2.8), so a reader knows which chunks a cell needs. Cell 0 means no cell: it is the cell of the first advanced chunk, the component set, the spatial directory and the reference arrays, and the spatial directory reserves it, so no leaf of the directory is cell 0 and a file that carries a spatial directory is refused if a hot block is in cell 0 (`SPD-10`). A hot block written without a spatial directory may still be in cell 0, and the block kind says what a block in cell 0 is. The payloads of the straddler lists are hot blocks too, but no leaf of the directory holds them: they are in the cells from `STRADDLER_CELL_FIRST` (0xF0000000) up, one cell for each page of the lists, and the spatial directory neither numbers a leaf that high (`SPD-09`) nor counts a hot block in such a cell against its leaves (`SPD-10`). The straddler lists are stored as they are, whatever codec the policy names for the other kinds, so a reader fetches their index in one range and a page in another. A reader older than this change skips the lists at this layer, since the block is optional, but its spatial directory refuses a file that has straddler payloads at `SPD-10` (a hot block in a cell the directory does not have), so a writer emits them only for readers that know these cells. A Tier 0 block is in the cell of its leaf, one block for each leaf, so the blocks of kind 8 ascend by leaf id; cell 0, a straddler payload cell and a second block for one cell are refused by the writer (`WRT-14`). The block is compressed with deflate whatever codec the policy names for the other kinds (LZ4 until P8.6), and stored as it is when that is not smaller (section 4.7). The records are in ascending `EntityId` order and the \
arenas number their entries in the order the writer first needs them, which is the same order, so shared \
payloads land on the same entry whatever order the curves were pushed in (section 3.6). The capabilities \
are those the caller listed plus those of the streams pushed, each once, and each is declared with the \
version and requirement the registry gives it; the manifest's minimum reader is the highest minimum \
reader of the required capabilities, and at least 1.0.0. An optional capability is skippable by definition, so it \
never raises that hoist: a file that carries capability 21 still opens, degraded, in a 1.0.0 reader.\n\n\
Every scalar of every block, the directory and the manifest is written with an explicit little-endian \
conversion, so nothing depends on the byte order of the host that wrote it. The tests write the same \
input on x86_64 and on arm64 and compare the digests with a committed golden file.\n\n\
### 4.4 Stable metadata\n\n\
The producer id, the producer version and the corpus revision are exactly what the caller gives the \
writer, and there is no timestamp. No absolute path, host name, user name, environment variable, \
process id, hash-map iteration order or address-derived value is read, so a file written from another \
directory, host or time zone is the same file. Bounds are normalised so that negative zero is written as \
positive zero. The bounds `push_curve` derives for a model curve are conservative boxes from comparisons and additions only (vertices, control points, end points, or the whole circle or ellipse for an arc), because the model's own bounds of an arc go through `sin_cos` and `atan2`. The writer calls no libm function. The angle of a rotated circle or ellipse frame is the angle of its x axis by `pvec_numeric::detmath::atan2`, which is fdlibm's arctangent written with `+ - * /` and nothing else, so it is within one ulp of the true angle and the same on every machine. A rotated circle is stored as the arc that starts on its axis (the start is the rotation plus the model's start, brought into `[0, 2 pi)`), and a rotated ellipse keeps the rotation as the first of its three angles; the box of a rotated ellipse is the circle of its larger semi-axis. `ContainerWriter::derived` lists each stored rotation with a bound on its error, so a caller can report it. A frame along x derives nothing. A curve whose stored form would still need a libm function is refused (WRT-08) instead of being stored with a last bit that belongs to the C library of the machine.\n\n\
### 4.5 Refusals\n\n\
Each refusal is a typed `WriteError` with a rule identifier.\n\n\
| rule | meaning |\n|---|---|\n",
    );
    for (r, m) in WRITE_RULES {
        s.push_str(&format!("| {r} | {m} |\n"));
    }
    s.push_str(
        "\n### 4.6 Review checklist\n\n\
A change to the writer, the directory or a block builder is reviewed against these, and the \
`determinism` tests and the source scan in `tests/determinism.rs` enforce them:\n\n\
* No wall-clock time, no `SystemTime` or `Instant`, reaches the output.\n\
* No absolute path, no current directory, no environment variable and no hostname reaches the output.\n\
* No hash-map iteration order reaches the output: a `HashMap` or `HashSet` may be looked up, never iterated.\n\
* No pointer value or address reaches the output, and no pointer is formatted.\n\
* Every scalar is written with `to_le_bytes` (or its sibling), never with a native-endian conversion.\n\
* No transcendental function runs on the write path, because its last bit is the platform's.\n\
* A new canonical-ordering key gets a `SortKey`, a fixture where it matters and a mutation test that goes \
red without it; a key with no mutation test is not covered.\n\
* A new field of the artifact is written from caller-supplied or derived values only.\n\n\
### 4.7 Compression and integrity\n\n\
Blocks compress independently, so that a reader that wants one block decompresses one block, and each \
directory entry says how: its codec id, its stored length and its decoded length. The codec may differ per \
kind of block and per file, and an uncompressed block (codec 0) is always legal.\n\n\
| id | codec | stream |\n|---|---|---|\n\
| 0 | none | the block as it is |\n\
| 1 | lz4 | an LZ4 block with no size prefix; the decoded length is the entry's |\n\
| 2 | deflate | raw deflate, level 6, with no zlib or gzip wrapper |\n\n\
The writer takes a codec per kind of block (`WriterOptions`), and stores a block compressed only when that is \
smaller than it was, so a block that does not shrink stays at codec 0. The default policy stores hot blocks with deflate, the advanced records and arenas with LZ4 and every other kind as it is (`docs/bench/TUNING.md`, P8.6). The Tier 0 blocks (kind 8) are the one kind whose codec the policy does not choose: they are always deflate, because a leaf's stream is fetched whole in one range. The measurement of `docs/STREAMING.md` section 4.7 (a million entities, 15,625 leaves) stored 0.795 of the raw bytes with LZ4 at under a microsecond a leaf against 0.666 with deflate at about ten times the LZ4 decode time, and they were LZ4 for that reason until P8.6 (`docs/bench/TUNING.md`): with leaves of 32,768 entities a leaf is a request of hundreds of kilobytes, the link is what a viewer waits on, and deflate's smaller leaf is the shorter wait. Both codecs are pure Rust, and the same \
input gives the same bytes for the version of the codec crate that `Cargo.lock` pins and the same pointer width (LZ4's \
match finder differs on 32-bit targets, so a wasm32 writer's LZ4 is not a 64-bit writer's, and deflate has no such \
difference); a compressed artifact is canonical for that version and width, and a change of codec version is a change \
of artifact. A reader holds the \
decoded length to the expansion ratio of `docs/SECURITY_LIMITS.md` before it reserves it, decompresses into exactly that \
length, and refuses a stream that has more to write (`CODEC-01`), ends short (`CODEC-02`) or is not valid (`CODEC-03`).\n\n\
Two levels of integrity, from ADR 0006. The block checksum table is one XXH3-64 of the stored bytes of each block, \
little-endian, eight bytes per block, in directory order, at the offset and length the manifest gives; it is verified \
when a block is fetched and before the block is decompressed or parsed, so a corrupt block never reaches either. \
The artifact digest is the SHA-256 of the whole file with its own 32 bytes in the manifest read as zero, so it \
covers the header, the manifest, every block, the table, the directory and the padding, and a change to any of them \
is seen, including to the ones no block checksum covers. A reader verifies it on request by reading the file in chunks of \
at most 1 MiB, not at every open. The refusals:\n\n\
| rule | meaning |\n|---|---|\n",
    );
    for (r, m) in crate::compress::CODEC_RULES
        .iter()
        .chain(crate::integrity::INTEGRITY_RULES)
        .chain(crate::subblocks::SUBBLOCK_RULES)
    {
        s.push_str(&format!("| {r} | {m} |\n"));
    }
    s.push_str(
        "\nThe measurement behind the codec ids is `docs/spikes/04-6-compression.md`; the writer's default policy is the \
one `docs/bench/TUNING.md` records (P8.6).\n",
    );
    s.push_str(
        "\n### 4.8 Bounded-memory writing\n\n\
`ContainerWriter` keeps every push until `finish`, and the facade's indexed writer keeps a second copy of them, so \
its memory grows with the drawing (`docs/BENCHMARKS.md`, \"Writer memory\", has the curve). `SpillWriter` takes the \
same pushes and writes the same artifact, byte for byte, whatever the budget, the order of the pushes and the \
codec policy; a test holds the two to each other on every fixture, and the golden digests of this chapter are the \
in-memory writer's. It keeps its pushes in files, builds one block at a time and writes the artifact to a sink that \
needs no seek. The container does no file access (the boundary test of the API crates holds it to that), so the files \
are behind a trait, `SpillStore`, which the caller implements: numbered files that are appended to and read \
anywhere, removed with the store whether the writer finished, failed or was dropped. The facade's \
`PvecWriter::with_spill` makes a directory under a root the caller names and nothing anywhere else.\n\n\
The build runs in four steps. A push is written to a log at once (hot entities, advanced curves, component streams \
and the tiles of rasters each have one) and only its id goes to a sorter, which is how a duplicate id and a gap in \
the ids are found without holding them. The hot entities are then put in their blocks by an external merge sort: by \
cell, geometry type and id when the caller named the cells, and by the Hilbert key of the centre of the bounds and \
then the id when the writer is indexed, which is the order the spatial directory cuts its cells in, so one pass \
numbers the cells and fills the blocks. Every block, once built and compressed with the same function the \
in-memory writer uses, is appended to a block spool with its directory entry. The advanced curves are cut into \
chunks by the same packing as well: the id, offset and size of each curve go to a sorter and the chunks are planned \
in one pass over them in id order, with only the composites and the curves they name held in memory; a component \
of composites and the curves they name is loaded together. The \
rasters go through the tile table of `raster::build_with`, which asks for the bytes of a tile when it reaches it and \
hands each chunk on as soon as it is full.\n\n\
Last, the artifact is laid out from the spool in the canonical order of section 4.3. The artifact digest is in the \
manifest, which comes first, and covers the whole file, so the layout is run twice over the spool, once into the hash \
and once onto the sink. Nothing reaches the sink unless every block was built and every rule of section 4.5 was \
checked, so a refusal writes nothing, and a sink that fails is an error of its own (the files are removed all the \
same).\n\n\
What is held at once is: up to a quarter of the budget of records in each of the two sorters the pushes feed (the ids and the advanced curves), and at the finish up to the whole budget in the sorter that orders the hot entities while the curve sorter still holds its quarter, so at most one and a quarter times the budget in all (a record counts as its bytes and 64 more), \
16 KiB for each of at most 64 runs open in a merge, the entities of the biggest block being built, a record for each \
composite curve, a directory entry for each block, and a table entry for each raster tile. The biggest block is a \
leaf of the spatial directory for an indexed writer (at most `cell_capacity` entities), and every entity of one \
geometry type in a cell for a writer without cells, where it is the whole drawing: a writer that has to stay bounded \
is the indexed one.\n",
    );
    s
}
