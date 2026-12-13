//! The fuzz targets.
//!
//! Every target does three things with its input: it never panics, it never allocates in proportion to what
//! the input claims (the reader accounts for that, and the smoke driver and libFuzzer's RSS limit hold it to
//! it), and when the input parses it checks what the parser promised, so a parser that accepts something it
//! should have refused is a crash too.

use crate::layout::Layout;
use pvec_capabilities::{Reader, Registry, Version};
use pvec_container::blocks::AlignedBytes;
use pvec_container::blocks::advanced::{AdvancedView, BlockSlices, CurveView};
use pvec_container::blocks::hot::HotBlockView;
use pvec_container::blocks::raster::RasterIndex;
use pvec_container::blocks::sniff::{JPEG, MAX_EXAMINED, PNG, WEBP, max_tile_bytes, sniff_codec};
use pvec_container::compress::Codec;
use pvec_container::directory::BlockKind;
use pvec_container::integrity::{Integrity, artifact_digest, block_checksum};
use pvec_container::reader::{BlockId, ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::spec::m;
use pvec_container::writer::{ContainerWriter, EntityMeta, RawBlock, WriterConfig, assemble};
use pvec_container::{Bounds, Header, LengthUnit, Limits, Manifest, Metadata};
use pvec_entity::EntityId;
use std::borrow::Cow;
use std::sync::OnceLock;

/// A target: bytes in, the word for what it reached out.
pub type Target = fn(&[u8]) -> String;

/// The targets by name.
pub const TARGETS: [(&str, Target); 17] = [
    ("fuzz_header", fuzz_header),
    ("fuzz_directory_traversal", fuzz_directory_traversal),
    ("fuzz_immediate_blocks", fuzz_immediate_blocks),
    ("fuzz_advanced_blocks", fuzz_advanced_blocks),
    ("fuzz_decompress_boundary", fuzz_decompress_boundary),
    ("fuzz_component_streams", fuzz_component_streams),
    ("fuzz_raster_index", fuzz_raster_index),
    ("fuzz_raster_headers", fuzz_raster_headers),
    ("fuzz_raster_plan", fuzz_raster_plan),
    ("fuzz_raster_archive", fuzz_raster_archive),
    ("fuzz_spill_writer", crate::spill::fuzz_spill_writer),
    ("fuzz_calibration", fuzz_calibration),
    ("fuzz_fill_paint", fuzz_fill_paint),
    ("fuzz_scene_plan", fuzz_scene_plan),
    ("fuzz_vector_plan", fuzz_vector_plan),
    ("fuzz_source_revision", fuzz_source_revision),
    ("fuzz_budget_walk", crate::budget::fuzz_budget_walk),
];

/// The input as the target sees it: with the `no-checksum-gate` feature, resealed when it still lays out as
/// a container.
fn input(data: &[u8]) -> Cow<'_, [u8]> {
    if cfg!(feature = "no-checksum-gate") {
        reseal(data).map_or(Cow::Borrowed(data), Cow::Owned)
    } else {
        Cow::Borrowed(data)
    }
}

/// The input with its block checksums and artifact digest recomputed over the layout it already has, when
/// that layout parses. Nothing else is touched, so a hostile layout stays hostile; only the checksum no
/// longer gives it away.
pub fn reseal(data: &[u8]) -> Option<Vec<u8>> {
    let layout = Layout::of(data)?;
    let mut out = data.to_vec();
    if let Some(table) = layout.manifest.block_checksums {
        let at = usize::try_from(table.offset).ok()?;
        let end = at.checked_add(usize::try_from(table.length).ok()?)?;
        if end <= out.len() && table.length == 8 * layout.entries.len() as u64 {
            for (i, _) in layout.entries.iter().enumerate() {
                let sum = block_checksum(layout.stored(data, i)?);
                out[at + 8 * i..at + 8 * i + 8].copy_from_slice(&sum.to_le_bytes());
            }
        }
    }
    if layout.manifest.artifact_digest.is_some() {
        let at = layout.header.manifest_offset as usize + m::ARTIFACT_DIGEST;
        if at + 32 <= out.len() {
            let digest = artifact_digest(&out, at);
            out[at..at + 32].copy_from_slice(&digest);
        }
    }
    Some(out)
}

/// The header and the manifest.
pub fn fuzz_header(data: &[u8]) -> String {
    let data = input(data);
    let len = data.len() as u64;
    let header = match Header::parse(&data[..data.len().min(4096)], len) {
        Ok(h) => h,
        Err(e) => return e.rule().to_string(),
    };
    let (start, length) = (header.manifest_offset, header.manifest_length);
    assert!(
        start.checked_add(length).is_some_and(|end| end <= len),
        "a header that points outside the file was accepted"
    );
    let bytes = &data[start as usize..(start + length) as usize];
    match Manifest::parse(bytes, &header, len) {
        Ok(_) => "ok".to_string(),
        Err(e) => e.rule().to_string(),
    }
}

/// A whole artifact: open, plan, read every block, validate.
pub fn fuzz_directory_traversal(data: &[u8]) -> String {
    let data = input(data);
    let len = data.len() as u64;
    let reader = match ContainerReader::open(MemorySource::new(data.to_vec()), ReaderConfig::default()) {
        Ok(r) => r,
        Err(e) => return e.rule(),
    };
    for e in reader.entries() {
        assert!(
            e.offset.checked_add(u64::from(e.stored_length)).is_some_and(|end| end <= len),
            "a block outside the file was accepted"
        );
    }
    let skipped: Vec<BlockId> =
        reader.partial_open().map(|p| p.blocks.iter().map(|b| b.block).collect()).unwrap_or_default();
    let ids: Vec<BlockId> =
        (0..reader.entries().len() as u32).map(BlockId).filter(|b| !skipped.contains(b)).collect();
    match reader.plan(&ids) {
        Ok(plan) => {
            for r in &plan {
                assert!(
                    r.offset.checked_add(u64::from(r.len)).is_some_and(|end| end <= len),
                    "a planned request outside the file"
                );
            }
        }
        Err(e) => return e.rule(),
    }
    match reader.read_blocks(&ids) {
        Ok(blocks) => {
            for (id, b) in ids.iter().zip(&blocks) {
                assert_eq!(b.as_bytes().len(), reader.entries()[id.0 as usize].uncompressed_length as usize);
            }
        }
        Err(e) => return e.rule(),
    }
    if let Err(e) = reader.validate() {
        return e.rule();
    }
    match reader.verify_artifact_digest() {
        Ok(_) => "ok".to_string(),
        Err(e) => e.rule(),
    }
}

/// One hot (immediate geometry) block.
pub fn fuzz_immediate_blocks(data: &[u8]) -> String {
    let aligned = AlignedBytes::from_bytes(data);
    let view = match HotBlockView::parse(aligned.as_bytes()) {
        Ok(v) => v,
        Err(e) => return e.rule().to_string(),
    };
    let ids = view.entity_ids();
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "entity ids that do not ascend were accepted");
    assert_eq!(ids.len(), view.len());
    assert_eq!(view.styles().len(), view.len());
    for name in view.kind().f64_columns() {
        let column = view.column(name).expect("a column of the kind");
        assert!(column.iter().all(|x| x.is_finite()), "a non-finite coordinate was accepted in {name}");
    }
    for i in 0..view.len() {
        if let Some((x, y)) = view.polyline(i) {
            assert_eq!(x.len(), y.len());
        }
    }
    "ok".to_string()
}

/// Splits `data` into the six advanced blocks: six little-endian `u32` lengths, then the blocks, each length
/// clamped to what is left. Fewer than 24 bytes is no frame.
fn six_blocks(data: &[u8]) -> Option<[&[u8]; 6]> {
    let (lens, mut rest) = data.split_at_checked(24)?;
    let mut out: [&[u8]; 6] = [&[]; 6];
    for (slot, l) in out.iter_mut().zip(lens.chunks_exact(4)) {
        let n = (u32::from_le_bytes([l[0], l[1], l[2], l[3]]) as usize).min(rest.len());
        let (block, tail) = rest.split_at(n);
        *slot = block;
        rest = tail;
    }
    Some(out)
}

/// The six advanced blocks (records, knots, weights, control points, segments, trims), framed as six `u32`
/// lengths and then the blocks.
pub fn fuzz_advanced_blocks(data: &[u8]) -> String {
    let Some(blocks) = six_blocks(data) else { return "short".to_string() };
    let aligned: Vec<AlignedBytes> = blocks.iter().map(|b| AlignedBytes::from_bytes(b)).collect();
    let view = match AdvancedView::parse(BlockSlices {
        records: aligned[0].as_bytes(),
        knots: aligned[1].as_bytes(),
        weights: aligned[2].as_bytes(),
        control_points: aligned[3].as_bytes(),
        segments: aligned[4].as_bytes(),
        trims: aligned[5].as_bytes(),
    }) {
        Ok(v) => v,
        Err(e) => return e.rule().to_string(),
    };
    if let Err(e) = view.check_nesting_within(Limits::DEFAULT.max_nesting_depth as usize) {
        return e.rule().to_string();
    }
    for i in 0..view.len() {
        let curve = match view.curve(i) {
            Ok(c) => c,
            Err(e) => return e.rule().to_string(),
        };
        match curve {
            CurveView::Spline(s) => {
                assert_eq!(s.x.len(), s.y.len());
                assert_eq!(
                    s.knots.len(),
                    s.x.len() + s.degree + 1,
                    "a knot vector of the wrong length was accepted"
                );
                assert!(s.knots.windows(2).all(|w| w[0] <= w[1]), "knots that decrease were accepted");
                assert!(
                    s.knots.iter().chain(s.x).chain(s.y).all(|v| v.is_finite()),
                    "a non-finite number was accepted"
                );
                if let Some(w) = s.weights {
                    assert_eq!(w.len(), s.x.len());
                    assert!(
                        w.iter().all(|w| *w > 0.0 && w.is_finite()),
                        "a weight that is not positive was accepted"
                    );
                }
            }
            CurveView::Composite(c) => {
                assert!(
                    c.segments.iter().all(|s| (*s as usize) < view.len()),
                    "a segment outside the records was accepted"
                );
            }
        }
        if let Err(e) = view.declared_counts(i) {
            return e.rule().to_string();
        }
    }
    "ok".to_string()
}

/// What the reader did with a block whose codec, declared length and stored bytes the input chose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Boundary {
    /// The input is shorter than its frame.
    NotFramed,
    /// The reader refused, naming the rule.
    Refused(String),
    /// The block decoded to this many bytes.
    Decoded(usize),
}

fn base_manifest() -> &'static Manifest {
    static BASE: OnceLock<Manifest> = OnceLock::new();
    BASE.get_or_init(|| {
        let mut w = ContainerWriter::new(WriterConfig {
            unit: LengthUnit::Metre,
            metadata: Metadata {
                producer_id: "pvec-fuzz".into(),
                producer_version: "0".into(),
                corpus_revision: None,
            },
            bounds: None,
            capabilities: Vec::new(),
        });
        let bounds = Bounds { min: [0.0, 0.0], max: [1.0, 1.0] };
        let id = EntityId::new(0).expect("id 0");
        w.push_line(EntityMeta { id, style: 0, cell: 0, bounds }, [0.0, 0.0], [1.0, 1.0]).expect("a line");
        let bytes = w.finish().expect("a file");
        Layout::of(&bytes).expect("a layout").manifest
    })
}

/// Frames the input as `[codec: u8][declared length: u32 le][stored bytes]`, lays it out as a one-block
/// artifact and reads the block back through the reader. A declared length beyond the expansion ratio of the
/// stored length is a refusal and never a decode.
pub fn decompress_boundary(data: &[u8]) -> Boundary {
    let Some((head, stored)) = data.split_at_checked(5) else { return Boundary::NotFramed };
    let declared = u32::from_le_bytes([head[1], head[2], head[3], head[4]]);
    let block = RawBlock {
        kind: BlockKind::Hot.id(),
        subtype: 1,
        cell: 0,
        count: 1,
        bounds: None,
        flags: 0,
        codec: head[0],
        capability: 0,
        uncompressed_length: declared,
        stored: stored.to_vec(),
    };
    let file = match assemble(base_manifest().clone(), &[block], Integrity::None) {
        Ok(f) => f,
        Err(e) => return Boundary::Refused(e.rule().to_string()),
    };
    let reader = match ContainerReader::open(MemorySource::new(file), ReaderConfig::default()) {
        Ok(r) => r,
        Err(e) => return Boundary::Refused(e.rule()),
    };
    match reader.read_block(BlockId(0)) {
        Ok(b) => Boundary::Decoded(b.as_bytes().len()),
        Err(e) => Boundary::Refused(e.rule()),
    }
}

/// What a decompress boundary does with the stream: see [`decompress_boundary`]. It asserts the expansion
/// ratio, so a bomb that is decoded is a crash and not a slow input.
pub fn fuzz_decompress_boundary(data: &[u8]) -> String {
    into_slice_agrees_with_the_allocating_path(data);
    match decompress_boundary(data) {
        Boundary::NotFramed => "short".to_string(),
        Boundary::Refused(rule) => rule,
        Boundary::Decoded(n) => {
            let stored = data.len() - 5;
            assert!(
                n as u64 <= stored as u64 * u64::from(Limits::DEFAULT.max_expansion_ratio),
                "{n} bytes decoded from {stored} stored, over the expansion ratio"
            );
            assert_eq!(n as u32, u32::from_le_bytes([data[1], data[2], data[3], data[4]]));
            let _ = Codec::from_id(data[0]).expect("a known codec decoded");
            "ok".to_string()
        }
    }
}

/// The into-slice entry of the codecs (#336) against the allocating one and against a recycled buffer. The same
/// stream decompressed into zeros, into 0xFF and into a buffer still holding another block (here the stored
/// bytes, cycled) gives the same verdict and, when it decodes, the same bytes, so what the output held before
/// never shows through; and the allocating `decompress` gives that verdict and those bytes too. The declared
/// length is held to the expansion ratio first, as the reader does.
fn into_slice_agrees_with_the_allocating_path(data: &[u8]) {
    let Some((head, stored)) = data.split_at_checked(5) else { return };
    let Some(codec) = Codec::from_id(head[0]) else { return };
    let declared = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if declared as u64 > stored.len() as u64 * u64::from(Limits::DEFAULT.max_expansion_ratio)
        || declared > 1 << 22
    {
        return;
    }
    let (mut zeros, mut ones) = (vec![0u8; declared], vec![0xFFu8; declared]);
    let mut recycled: Vec<u8> = stored.iter().copied().cycle().take(declared).collect();
    if stored.is_empty() {
        recycled.fill(0xA5);
    }
    let a = pvec_container::compress::decompress_into(codec, stored, &mut zeros);
    let b = pvec_container::compress::decompress_into(codec, stored, &mut ones);
    let c = pvec_container::compress::decompress_into(codec, stored, &mut recycled);
    assert_eq!(a, b, "the verdict depends on what the output held");
    assert_eq!(a, c, "the verdict depends on a recycled buffer");
    let allocating = pvec_container::compress::decompress(codec, stored, declared);
    assert_eq!(a, allocating.as_ref().map(|_| ()).map_err(|e| *e), "into and allocating paths differ");
    if a.is_ok() {
        assert_eq!(zeros, ones, "a decoded block shows what the output held");
        assert_eq!(zeros, recycled, "a decoded block shows a previous block");
        assert_eq!(Ok(zeros), allocating, "the decoded bytes differ between the paths");
    }
}

/// A component stream set.
pub fn fuzz_component_streams(data: &[u8]) -> String {
    let registry = Registry::v1();
    let reader = Reader {
        version: Version::new(1, 1, 0),
        implemented: registry
            .entries()
            .iter()
            .filter(|c| {
                matches!(c.class, pvec_capabilities::Class::Component | pvec_capabilities::Class::Raster)
            })
            .map(|c| c.id)
            .collect(),
    };
    match pvec_components::read_streams(data, &registry, &reader) {
        Ok(opened) => {
            assert!(
                opened.streams.iter().all(|s| registry.get(s.capability).is_some()),
                "a stream of an unknown capability was read"
            );
            // the raster placements (issue 217): what decodes is valid, and writes back to something that decodes
            // to the same placements
            if let pvec_components::RasterRead::Present(placements) = pvec_components::read_rasters(&opened) {
                let again = pvec_components::encode_rasters(&placements)
                    .and_then(|bytes| pvec_components::decode_rasters(&bytes));
                assert_eq!(
                    again.as_ref(),
                    Ok(&placements),
                    "a decoded raster stream did not survive a round trip"
                );
            }
            "ok".to_string()
        }
        Err(e) => e.rule().to_string(),
    }
}

/// A raster index block (kind 9, `docs/RASTER.md`): the second parser over hostile bytes that ADR 0018 adds.
/// A block that parses is checked against everything the layout promises, and must encode to the bytes it came
/// from, so a parser that accepts a block the writer would not write is a crash.
pub fn fuzz_raster_index(data: &[u8]) -> String {
    // LIMIT-14, the default ceiling on the entries of the tile tables of an artifact
    let index = match RasterIndex::parse(data, u64::from(Limits::DEFAULT.max_raster_tiles)) {
        Ok(i) => i,
        Err(e) => return e.rule().to_string(),
    };
    assert_eq!(index.encode(), data, "a block that parses is not the block that encodes");
    let (mut ordinal, mut stored) = (0u64, 0u32);
    for (l, level) in index.levels().iter().enumerate() {
        assert_eq!(u64::from(level.first), ordinal, "a level that does not start where the last ended");
        let tiles = index.level_tiles(l as u32).expect("the tiles of a level of the table");
        assert_eq!(tiles.len() as u64, u64::from(level.cols) * u64::from(level.rows));
        let mut chunks = std::collections::BTreeSet::new();
        for t in tiles {
            assert!(t.col < level.cols && t.row < level.rows, "a tile outside its level");
            assert_eq!(index.tile(l as u32, t.col, t.row), Some(t), "a tile the lookup does not find");
            if t.is_stored() {
                stored += 1;
                if t.is_inline() {
                    let bytes = index.inline_bytes(t).expect("an inline tile has bytes");
                    assert_eq!(bytes.len(), t.length as usize);
                } else {
                    assert!(t.chunk < level.chunks, "a tile in a chunk the level does not have");
                    chunks.insert(t.chunk);
                }
            } else {
                assert_eq!((t.xxh3, t.offset, t.chunk), (0, 0, 0), "an unstored tile that carries something");
            }
        }
        assert_eq!(chunks.len() as u32, level.chunks, "a chunk with no tile");
        assert!(
            index.tile(l as u32, level.cols, 0).is_none() && index.tile(l as u32, 0, level.rows).is_none()
        );
        ordinal += u64::from(level.cols) * u64::from(level.rows);
    }
    assert_eq!(ordinal, index.tiles().len() as u64);
    assert_eq!(stored, index.stored());
    // the chunk blocks the tiles describe are exactly as long as their tiles
    let chunk_end = |l: u32, c: u32| {
        index
            .level_tiles(l)?
            .iter()
            .filter(|t| t.is_stored() && !t.is_inline() && t.chunk == c)
            .map(|t| t.offset + t.length)
            .max()
    };
    index.check_chunks(chunk_end).expect("the chunks the tiles describe");
    // the size a placement would have to give the last level for this index to be its pyramid, and some that it
    // would not: a check against a placement is an answer and never a crash
    let last = index.levels().last().expect("a level");
    for (w, h, edge) in [
        (last.cols.saturating_mul(256), last.rows.saturating_mul(256), 256),
        (last.cols.saturating_mul(512), last.rows.saturating_mul(512), 512),
        (u32::MAX, u32::MAX, 256),
        (1, 1, 0),
    ] {
        let _ = index.check_grid(w, h, edge);
    }
    "ok".to_string()
}

/// A tile and the placement it is under, framed as `[codec][edge][format][bytes]`: the codec id (1 PNG, 2 JPEG,
/// 3 WebP, anything else an unknown codec), the edge in units of 128 (2 is 256, 4 is 512, 8 is 1024, and every other
/// value is an edge the tile will not match), the format (the low two bits are the channels less one, bit 2 says
/// one bit deep and not eight), then the bytes of the tile. This is the sniffers' target: the first image-header
/// parsers in the workspace, which read a constant number of bytes of whatever they are given. A tile that passes
/// has to be what the contract says it is, so a sniffer that accepts something it should not is a crash.
pub fn fuzz_raster_headers(data: &[u8]) -> String {
    let Some((head, bytes)) = data.split_at_checked(3) else { return "short".to_string() };
    let (codec, edge) = (head[0], u32::from(head[1]) * 128);
    let channels = 1 + (head[2] & 3);
    let depth = if head[2] & 4 != 0 { 1 } else { 8 };
    let allowance = Limits::DEFAULT.max_tile_bytes;
    let examined = match sniff_codec(codec, edge, channels, depth, allowance, bytes) {
        Ok(n) => n,
        Err(e) => return e.rule().to_string(),
    };
    assert!(examined <= MAX_EXAMINED, "{examined} bytes examined");
    assert!(bytes.len() as u64 <= max_tile_bytes(edge, allowance), "a tile over the ceiling was accepted");
    match codec {
        PNG => {
            assert_eq!(&bytes[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
            // IEND is the last chunk and the last byte (its CRC is the decoder's, not the sniffer's)
            assert_eq!(&bytes[bytes.len() - 12..bytes.len() - 4], &[0, 0, 0, 0, b'I', b'E', b'N', b'D'][..]);
            assert_eq!(u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]), edge);
            assert_eq!(u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]), edge);
            assert_eq!(bytes[24], depth, "a bit depth the placement does not have");
            assert_eq!(bytes[28], 0, "an interlaced PNG was accepted");
            assert!(matches!(bytes[25], 0 | 2 | 4 | 6), "a palette PNG was accepted");
        }
        JPEG => {
            assert!(matches!(channels, 1 | 3) && depth == 8, "a JPEG was accepted under alpha or one bit");
            assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
            assert_eq!(
                &bytes[bytes.len() - 2..],
                &[0xFF, 0xD9],
                "a JPEG that does not end in EOI was accepted"
            );
        }
        WEBP => {
            assert_eq!(&bytes[..4], b"RIFF");
            let size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
            assert_eq!(
                u64::from(size) + 8,
                bytes.len() as u64,
                "a RIFF size that is not the length was accepted"
            );
            assert_eq!(&bytes[8..12], b"WEBP");
        }
        other => panic!("a tile of codec {other} was accepted"),
    }
    "ok".to_string()
}

/// The bytes in front of the container in a `fuzz_vector_plan` input: the viewport (four `f64`), the scale, the
/// prefetch margin in pixels, the tier budget and the decoded budget (`u64` each, 0 meaning none for the second).
pub const VECTOR_PLAN_FRAME: usize = 64;

/// A viewport plan over an artifact (issue pvec#345): the frame names a viewport, a margin and the two budgets,
/// the rest is a container with a spatial directory. The plan, tiered and not, never panics, every request's
/// `decoded_bytes` is the sum over its blocks, the classes add up to the requests, and a plan under a decoded
/// budget is under it unless it is one request holding one block.
pub fn fuzz_vector_plan(data: &[u8]) -> String {
    use pvec_stream::{Aabb, SpatialDirectory, Tier0Leaves, ViewportConfig, ViewportQuery};
    let Some((f, file)) = data.split_at_checked(VECTOR_PLAN_FRAME) else { return "short".to_string() };
    let f64_at = |i: usize| f64::from_le_bytes(f[8 * i..8 * i + 8].try_into().expect("8 bytes"));
    let u64_at = |i: usize| u64::from_le_bytes(f[8 * i..8 * i + 8].try_into().expect("8 bytes"));
    let Ok(bounds) = Aabb::new([f64_at(0), f64_at(1)], [f64_at(2), f64_at(3)]) else {
        return "bad_box".to_string();
    };
    let mut query = ViewportQuery::new(bounds, f64_at(4));
    query.tier_budget = u64_at(6);
    query.decoded_budget = Some(u64_at(7)).filter(|b| *b != 0);
    let config = ViewportConfig { prefetch_margin_px: f64_at(5), ..ViewportConfig::default() };
    let file = input(file);
    let reader = match ContainerReader::open(MemorySource::new(file.to_vec()), ReaderConfig::default()) {
        Ok(r) => r,
        Err(e) => return e.rule(),
    };
    let Ok(Some(dir)) = SpatialDirectory::open(&reader) else { return "no_directory".to_string() };
    let tier0 = Tier0Leaves::new(reader.entries(), &dir);
    let decoded = |blocks: &[BlockId]| -> u64 {
        blocks.iter().map(|b| u64::from(reader.entries()[b.0 as usize].uncompressed_length)).sum()
    };
    let mut word = "ok".to_string();
    let plans = [
        query.plan(&dir, &reader, &config),
        match &tier0 {
            Ok(l) => query.plan_tiered(&dir, &reader, l, &config),
            Err(_) => query.plan(&dir, &reader, &config),
        },
    ];
    for plan in plans {
        let plan = match plan {
            Ok(p) => p,
            Err(e) => {
                word = e.rule().to_string();
                continue;
            }
        };
        for p in plan.requests.iter().chain(&plan.deferred) {
            assert_eq!(
                p.decoded_bytes,
                decoded(&p.request.blocks),
                "decoded_bytes is not the sum of its blocks"
            );
        }
        let m = plan.metrics;
        let classes = m.visible.decoded_bytes + m.tier0.decoded_bytes + m.prefetch.decoded_bytes;
        let requested: u64 = plan.requests.iter().map(|p| p.decoded_bytes).sum();
        assert_eq!(classes, requested, "the classes do not add up to the requests");
        if let Some(limit) = query.decoded_budget {
            let alone = plan.requests.len() == 1 && plan.requests[0].request.blocks.len() == 1;
            assert!(requested <= limit || alone, "a plan over its decoded budget");
        }
    }
    word
}

/// The bytes of a `fuzz_raster_plan` input: grid, tile lookup seed, request limits, placement and viewport.
pub const RASTER_PLAN_FRAME: usize = 116;

/// A raster placement and a viewport (pvec#220), framed as little endian
/// `[width u32][height u32][edge selector u8][levels u8][channels u8][slot seed u8][gap u32][max request u32]`
/// `[max plan decoded bytes u64][pixel_to_source 6 x f64][min x, min y, max x, max y, scale 5 x f64]`.
///
/// The plan must never panic or allocate in proportion to what the numbers claim, and when it plans it must
/// keep what it promised: every tile inside its level, decoded bytes under the limit, every range inside the
/// bytes of the tiles it fetches (a gap is only ever bridged between two tiles), no range over the request
/// ceiling unless it is one tile, and no inline or not-stored tile in a range.
pub fn fuzz_raster_plan(data: &[u8]) -> String {
    use pvec_container::BlockId;
    use pvec_stream::{Aabb, RasterGrid, RasterPlanError, TileSlot, ViewportQuery, plan_raster};
    let Some(f) = data.get(..RASTER_PLAN_FRAME) else { return "short".to_string() };
    let u32_at = |i: usize| u32::from_le_bytes(f[i..i + 4].try_into().expect("4 bytes"));
    let f64_at = |i: usize| f64::from_le_bytes(f[i..i + 8].try_into().expect("8 bytes"));
    let grid = RasterGrid {
        width: u32_at(0),
        height: u32_at(4),
        tile_edge: 256 << (f[8] % 3),
        levels: u32::from(f[9]) % 33,
        channels: u32::from(f[10]) % 5,
    };
    let seed = f[11];
    let (gap, max_request) = (u32_at(12), u32_at(16));
    let max_decoded = u64::from_le_bytes(f[20..28].try_into().expect("8 bytes"));
    let map: [f64; 6] = std::array::from_fn(|i| f64_at(28 + 8 * i));
    let v: [f64; 5] = std::array::from_fn(|i| f64_at(76 + 8 * i));
    let Ok(bounds) = Aabb::new([v[0], v[1]], [v[2], v[3]]) else { return "bad_box".to_string() };
    let query = ViewportQuery::new(bounds, v[4]);
    // a tile's slot is a pure function of where it is, so the same lookup answers every call
    let slot = |level: u32, col: u32, row: u32| {
        let h = (u64::from(level) << 40 ^ u64::from(col) << 20 ^ u64::from(row))
            .wrapping_add(u64::from(seed))
            .wrapping_mul(0x9E37_79B9_7F4A_7C15);
        match h >> 61 {
            0 => TileSlot::NotStored,
            1 => TileSlot::Inline,
            _ => {
                // RASTER-02 keeps tiles of one chunk apart, so a tile owns the 256 KiB slot its index names
                let index = (h >> 20) & 0xF_FFFF;
                TileSlot::Stored {
                    block: BlockId((h >> 40) as u32 & 0xFF),
                    offset: 1_000_000 + index * 0x4_0000,
                    len: 1 + (index.wrapping_mul(2_654_435_761) & 0x3_FFFF) as u32,
                }
            }
        }
    };
    let plan = match plan_raster(&grid, &map, &query, max_decoded, gap, max_request, slot) {
        Ok(p) => p,
        Err(RasterPlanError::BadMap) => return "bad_map".to_string(),
        Err(RasterPlanError::OverBudget) => return "over_budget".to_string(),
        Err(_) => return "refused".to_string(),
    };
    assert!(plan.level < grid.levels, "a level outside the pyramid");
    let shrink = 1u64 << (grid.levels - 1 - plan.level);
    let edge = u64::from(grid.tile_edge);
    let (cols, rows) = (
        u64::from(grid.width).div_ceil(shrink).div_ceil(edge),
        u64::from(grid.height).div_ceil(shrink).div_ceil(edge),
    );
    assert!(
        plan.tiles.iter().all(|t| u64::from(t.col) < cols && u64::from(t.row) < rows),
        "a tile outside its level"
    );
    assert!(plan.decoded_bytes <= max_decoded, "the plan is over the decoded byte limit");
    assert_eq!(plan.decoded_bytes, plan.tiles.len() as u64 * edge * edge * u64::from(grid.channels));
    let mut stored: Vec<(u64, u64)> = plan
        .tiles
        .iter()
        .filter_map(|t| match t.slot {
            TileSlot::Stored { offset, len, .. } => Some((offset, offset + u64::from(len))),
            _ => None,
        })
        .collect();
    stored.sort_unstable();
    stored.dedup();
    assert!(
        plan.tiles.iter().all(|t| t.slot != TileSlot::NotStored),
        "a tile that is not stored was planned"
    );
    // the tiles are disjoint and sorted, so both ends ascend and a binary search finds the tiles of a range
    let (mut last_end, mut covered) = (0u64, 0usize);
    for &(offset, len) in &plan.ranges {
        let end = offset + u64::from(len);
        assert!(offset >= last_end, "ranges overlap or are out of order");
        last_end = end;
        let (lo, hi) = (stored.partition_point(|s| s.0 < offset), stored.partition_point(|s| s.1 <= end));
        assert!(lo < hi, "a range with no tile in it");
        assert_eq!(stored[lo].0, offset, "a range starts before its first tile");
        assert_eq!(stored[hi - 1].1, end, "a range ends after its last tile");
        assert!(len <= max_request || hi - lo == 1, "a merged range over the request ceiling");
        covered += hi - lo;
    }
    assert_eq!(covered, stored.len(), "a stored tile is in no range");
    if plan.tiles.is_empty() { "empty".to_string() } else { "ok".to_string() }
}

/// A PMTiles archive handed to the raster import (pvec#222): the archive reader, the `vnd.pvec` placement text and
/// the import checks, over bytes an archive from anywhere can carry. The limits are small, so an input cannot make
/// the target allocate what it claims. An archive that reads has to be one the writer would write back to the same
/// tiles, its tiles have to sit at distinct addresses of their zoom, and an import that succeeds has to give a
/// placement the stream encoder accepts and tiles inside its pyramid; anything else is a crash.
pub fn fuzz_raster_archive(data: &[u8]) -> String {
    use pvec_interchange::pmtiles::{
        RasterReadLimits, import_raster, placement_from_json, read_raster_archive, write_raster_archive,
    };
    let limits = RasterReadLimits {
        max_tiles: 4096,
        max_tile_bytes: 1 << 20,
        max_total_bytes: 8 << 20,
        max_metadata_bytes: 64 << 10,
    };
    let archive = match read_raster_archive(data, &limits) {
        Ok(a) => a,
        Err(e) => return format!("{e:?}").split([' ', '(', '{']).next().unwrap_or("archive").to_string(),
    };
    let mut tiles: Vec<_> = archive.tiles.iter().filter(|t| !t.bytes.is_empty()).cloned().collect();
    tiles.sort_by_key(|t| (t.z, t.y, t.x));
    assert!(
        tiles.windows(2).all(|w| (w[0].z, w[0].y, w[0].x) != (w[1].z, w[1].y, w[1].x)),
        "one address twice"
    );
    assert!(tiles.iter().all(|t| t.z <= 31 && u64::from(t.x) < 1 << t.z && u64::from(t.y) < 1 << t.z));
    let written = write_raster_archive(&archive).expect("an archive that read can be written");
    let back = read_raster_archive(&written, &limits).expect("what the writer wrote reads");
    let mut again = back.tiles.clone();
    again.sort_by_key(|t| (t.z, t.y, t.x));
    assert_eq!((back.tile_type, again), (archive.tile_type, tiles), "the round trip changed a tile");
    if let Some(text) = &archive.pvec {
        let _ = placement_from_json(text);
    }
    if let Ok(got) = import_raster(data, None, &limits) {
        let p = &got.placement;
        assert!(
            pvec_components::encode_rasters(std::slice::from_ref(p)).is_ok(),
            "an invalid placement was imported"
        );
        for t in &got.tiles {
            assert!(t.level < u32::from(p.levels), "a tile below the pyramid");
            let (cols, rows) = pvec_container::blocks::raster::grid_of(
                p.width,
                p.height,
                u32::from(p.tile_edge),
                u32::from(p.levels),
                t.level,
            );
            assert!(t.col < cols && t.row < rows, "a tile outside its level");
        }
    }
    "ok".to_string()
}

/// One payload of the fill paint stream (capability 25, `docs/PAINT.md` section 2.4). A payload that parses must
/// encode to the bytes it came from, so a decoder that accepts what the writer would refuse is a crash, and every
/// count, gradient and tiling it holds is inside the ceilings the layout promises.
pub fn fuzz_fill_paint(data: &[u8]) -> String {
    use pvec_components::{
        FillPaintStream, FillSource, GradientCoords, MAX_STOPS, MAX_TILING_POINTS, TilingPrimitive,
    };
    let s = match FillPaintStream::decode(data) {
        Ok(s) => s,
        Err(e) => return e.rule().to_string(),
    };
    assert_eq!(s.encode().as_deref(), Ok(data), "a payload that parses is not the payload that encodes");
    for g in &s.gradients {
        assert!((2..=MAX_STOPS).contains(&g.stops.len()));
        assert!(g.stops.windows(2).all(|w| w[0].offset <= w[1].offset), "stops that descend");
        if let GradientCoords::Radial { r0, r1, .. } = g.coords {
            assert!(r0 >= 0.0 && r1 >= 0.0, "a negative radius");
        }
    }
    for t in &s.tilings {
        let points: usize = t
            .primitives
            .iter()
            .map(|p| match p {
                TilingPrimitive::Polygon { points, .. } | TilingPrimitive::Polyline { points, .. } => {
                    points.len()
                }
            })
            .sum();
        assert!(points <= MAX_TILING_POINTS, "a tiling over the point ceiling");
    }
    for w in s.assignments.windows(2) {
        assert!(w[0].hatch < w[1].hatch, "assignments that do not ascend");
    }
    for a in &s.assignments {
        match a.paint {
            FillSource::Own => {}
            FillSource::Gradient(i) => assert!((i as usize) < s.gradients.len()),
            FillSource::Tiling(i) => assert!((i as usize) < s.tilings.len()),
        }
    }
    "ok".to_string()
}

/// The calibration block (kind 11, `docs/CALIBRATION.md`, ADR 0019), the parser the reader runs at open over
/// hostile bytes. A block that parses must encode to the bytes it came from, so a parser that accepts a block the
/// writer would not write is a crash; its affine passes NP-19, its counts are inside their caps, and the residual
/// check of `pvec validate` runs on it without panicking.
pub fn fuzz_calibration(data: &[u8]) -> String {
    use pvec_components::{MAX_CALIBRATION_POINTS, check_residual, decode_calibration, encode_calibration};
    let c = match decode_calibration(data) {
        Ok(c) => c,
        Err(e) => return e.rule().to_string(),
    };
    assert_eq!(
        encode_calibration(&c).as_deref(),
        Ok(data),
        "a block that parses is not the block that encodes"
    );
    assert!(c.scale.is_some() || c.georeference.is_some() || c.ext.is_some(), "a calibration with no record");
    if let Some(g) = &c.georeference {
        assert!(
            pvec_numeric::Policy::V1.validate_affine(g.source_to_crs).is_ok(),
            "an affine that fails NP-19"
        );
        assert!(g.control_points.len() <= MAX_CALIBRATION_POINTS);
        assert!(!g.crs_id.is_empty() || g.definition.is_some(), "a georeference with no CRS");
        let _ = check_residual(g);
    }
    "ok".to_string()
}

/// The source revision record (kind 12, `docs/SOURCE_REVISION.md`, issue 346), the parser the reader runs at open over
/// hostile bytes. A record that parses must encode to the bytes it came from, so a parser that accepts a record the
/// writer would not write is a crash, and its label is inside its cap.
pub fn fuzz_source_revision(data: &[u8]) -> String {
    use pvec_components::{MAX_SOURCE_LABEL, decode_source_revision, encode_source_revision};
    let r = match decode_source_revision(data) {
        Ok(r) => r,
        Err(e) => return e.rule().to_string(),
    };
    assert_eq!(
        encode_source_revision(&r).as_deref(),
        Ok(data),
        "a record that parses is not the record that encodes"
    );
    assert!(r.label.len() <= MAX_SOURCE_LABEL);
    "ok".to_string()
}

/// The scene plan and the clip tree (`pvec-scene`, `docs/PAINT.md` sections 2.2 and 5.3) over hostile paint order
/// and clip payloads. The input is six bytes (strokes, fills, texts, rasters, the bands of the rasters one bit
/// each, the batch limit) and a split byte, then the paint order payload up to the split and the clip payload after
/// it. Whatever the payloads hold, the plan names every item once, a plan that gave up equals the legacy plan, and
/// every item is either in a run of the clip tree or counted in a `ClipUnbuildable`.
pub fn fuzz_scene_plan(data: &[u8]) -> String {
    use pvec_capabilities::{CapabilityId, ids};
    use pvec_components::{Band, ItemKind, Stream};
    use pvec_scene::{ClipTree, Counts, Degrade, Policy, ScenePlan};
    let Some((head, rest)) = data.split_at_checked(7) else {
        return "short".to_string();
    };
    let counts = Counts {
        strokes: u32::from(head[0]),
        fills: u32::from(head[1]),
        texts: u32::from(head[2]),
        rasters: (0..head[3])
            .map(|n| if head[4] >> (n % 8) & 1 == 1 { Band::Overlay } else { Band::Underlay })
            .collect(),
    };
    let policy = Policy { max_batches: usize::from(head[5]) };
    let (order, clip) = rest.split_at(usize::from(head[6]).min(rest.len()));
    let stream = |capability: CapabilityId, payload: &[u8]| Stream {
        capability,
        version: Version::new(1, 0, 0),
        payload: payload.to_vec(),
    };
    let streams = [stream(ids::PAINT_ORDER, order), stream(ids::CLIP, clip)];
    // a ring the page cannot give, one of two points, one with a NaN, and a square
    let ring_of = |e: EntityId| match e.index() % 4 {
        0 => None,
        1 => Some(vec![[0.0, 0.0], [1.0, 0.0]]),
        2 => Some(vec![[0.0, 0.0], [f64::NAN, 0.0], [1.0, 1.0]]),
        _ => Some(vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]),
    };
    let plan = ScenePlan::build(&streams, &counts, policy);
    assert_eq!(plan, ScenePlan::build(&streams, &counts, policy), "a plan that differs from itself");
    let limit = |kind: ItemKind| match kind {
        ItemKind::Stroke => counts.strokes,
        ItemKind::Fill => counts.fills,
        ItemKind::Text => counts.texts,
        ItemKind::Raster => counts.rasters.len() as u32,
    };
    let mut seen = [(); 4].map(|()| vec![false; 256]);
    for b in &plan.batches {
        assert!(b.count >= 1 && b.first + b.count <= limit(b.kind), "a batch outside the page");
        for n in b.first..b.first + b.count {
            let slot = &mut seen[b.kind as usize % 4][n as usize];
            assert!(!*slot, "an item in two batches");
            *slot = true;
        }
    }
    let items: u32 = plan.batches.iter().map(|b| b.count).sum();
    let total = counts.strokes + counts.fills + counts.texts + counts.rasters.len() as u32;
    assert_eq!(items, total, "an item in no batch");
    let gave_up =
        plan.degrades.iter().any(|d| matches!(d, Degrade::TooManyBatches | Degrade::StreamDamaged { .. }));
    if gave_up {
        assert_eq!(
            plan.batches,
            ScenePlan::build(&[], &counts, policy).batches,
            "a plan that gave up is not the legacy one"
        );
    }
    let tree = ClipTree::build(&streams, &plan, ring_of);
    assert_eq!(tree, ClipTree::build(&streams, &plan, ring_of), "a tree that differs from itself");
    for (k, n) in tree.nodes.iter().enumerate() {
        assert!(n.parent.is_none_or(|p| (p as usize) < k), "a parent after its child");
        assert!(
            (1..=8).contains(&n.depth)
                && n.write_bit == 1 << (n.depth - 1)
                && u16::from(n.chain_mask) == u16::from(n.write_bit) - 1
        );
    }
    let mut drawn = 0;
    for r in &tree.runs {
        let b = plan.batches.get(r.batch).expect("a run of no batch");
        assert!(
            r.count >= 1 && r.first >= b.first && r.first + r.count <= b.first + b.count,
            "a run outside its batch"
        );
        assert!(r.clip.is_none_or(|c| (c as usize) < tree.nodes.len()), "a run in no clip");
        drawn += r.count;
    }
    let lost: u32 = tree
        .degrades
        .iter()
        .map(|d| if let Degrade::ClipUnbuildable { items, .. } = d { *items } else { 0 })
        .sum();
    assert_eq!(drawn + lost, items, "an item neither drawn nor counted");
    match plan.degrades.first().or(tree.degrades.first()) {
        None => "ok".to_string(),
        Some(Degrade::TooManyBatches) => "too_many_batches".to_string(),
        Some(Degrade::TilingTooLarge) => "tiling_too_large".to_string(),
        Some(Degrade::StreamDamaged { rule, .. }) => (*rule).to_string(),
        Some(Degrade::ClipUnbuildable { .. }) => "clip_unbuildable".to_string(),
    }
}
