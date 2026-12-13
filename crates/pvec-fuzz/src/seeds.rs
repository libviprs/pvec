//! The named seed corpus.

use crate::layout::Layout;
use pvec_container::compress::{Codec, CodecPolicy, compress};
use pvec_container::directory::BlockKind;
use pvec_container::writer::WriterOptions;
use pvec_corpus::Bundle;
use pvec_testkit::generate::{generate_all, generate_all_with};
use pvec_testkit::hostile::{bases, catalog};
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Where a seed came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// A case of the hostile corpus (P2.7).
    Hostile,
    /// A `KNOWN_TRUTH_EXACT` fixture of the vendored bundle, written by the container writer.
    KnownTruth,
    /// Container writer output of the synthetic shapes, and mutated manifests of it.
    Writer,
}

impl Source {
    /// The word the hardening report uses.
    pub fn name(self) -> &'static str {
        match self {
            Source::Hostile => "hostile (P2.7)",
            Source::KnownTruth => "known-truth (vendored bundle)",
            Source::Writer => "writer output and mutated manifests",
        }
    }
}

/// One seed.
#[derive(Clone, Debug)]
pub struct Seed {
    /// A unique name.
    pub name: String,
    /// Where it came from.
    pub source: Source,
    /// The bytes of an artifact.
    pub bytes: Vec<u8>,
}

/// What is not in the corpus yet, and why: the sources the issue names that are not on main.
pub const DEFERRED: &[(&str, &str)] = &[
    (
        "the P8.1 benchmark corpus after minimisation",
        "P8.1 is not on main, so there is no benchmark corpus to minimise",
    ),
    (
        "KNOWN_TRUTH_EXACT fixtures from libviprs/pvec-gold-fixtures#1",
        "EPIC O has produced no fixtures yet; the KNOWN_TRUTH_EXACT records of the vendored bundle stand in for them",
    ),
];

fn is_sweep(name: &str) -> bool {
    name.starts_with("truncation/prefix/") || name.starts_with("truncation/remove_byte/")
}

/// Every seed, deterministic.
pub fn corpus() -> Vec<Seed> {
    fn capability_owned(base: &bases::Base) -> Vec<Seed> {
        use pvec_capabilities::{CapabilityId, Declared, Requirement, Version};
        use pvec_container::integrity::Integrity;
        use pvec_container::writer::{RawBlock, assemble};
        let Some(layout) = Layout::of(&base.bytes) else { return Vec::new() };
        let stored: Vec<RawBlock> = layout
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                Some(RawBlock {
                    kind: e.kind,
                    subtype: e.subtype,
                    cell: e.cell,
                    count: e.count,
                    bounds: e.bounds,
                    flags: e.flags,
                    codec: e.codec,
                    capability: e.capability,
                    uncompressed_length: e.uncompressed_length,
                    stored: layout.stored(&base.bytes, i)?.to_vec(),
                })
            })
            .collect();
        let mut out = Vec::new();
        for (word, capability) in [("21", 21u16), ("0", 0), ("77", 77)] {
            let mut manifest = layout.manifest.clone();
            for id in [21u32, 77] {
                if !manifest.capabilities.iter().any(|d| d.id.get() == id) {
                    manifest.capabilities.push(Declared {
                        id: CapabilityId::new(id),
                        requirement: Requirement::Optional,
                        version: Version::new(1, 0, 0),
                    });
                }
            }
            manifest.capabilities.sort_by_key(|d| d.id);
            let mut blocks = stored.clone();
            for kind in [9u16, 10] {
                blocks.push(RawBlock {
                    kind,
                    subtype: 0,
                    cell: 0,
                    count: 1,
                    bounds: None,
                    flags: 0,
                    codec: 0,
                    capability,
                    uncompressed_length: 32,
                    stored: (0..32u8).map(|i| i.wrapping_mul(7).wrapping_add(kind as u8)).collect(),
                });
            }
            if stored.len() == layout.entries.len() {
                if let Ok(bytes) = assemble(manifest, &blocks, Integrity::Full) {
                    out.push(Seed {
                        name: format!("writer/{}/capability-owned-{word}", base.name),
                        source: Source::Writer,
                        bytes,
                    });
                }
            }
        }
        out
    }

    let bundle = Bundle::vendored().expect("the vendored bundle opens");
    let mut out = Vec::new();
    let plain = WriterOptions { codecs: CodecPolicy::NONE, ..WriterOptions::default() };
    for o in generate_all_with(&bundle, plain).expect("the bundle registers") {
        if let Ok(a) = o.result {
            out.push(Seed {
                name: format!("known-truth/{}", a.fixture_id),
                source: Source::KnownTruth,
                bytes: a.bytes,
            });
        }
    }
    for o in generate_all(&bundle).expect("the bundle registers") {
        if let Ok(a) = o.result {
            out.push(Seed {
                name: format!("writer/known-truth-default/{}", a.fixture_id),
                source: Source::Writer,
                bytes: a.bytes,
            });
        }
    }
    let bases = bases(&bundle);
    let cases = catalog(&bases);
    for c in cases.iter().filter(|c| !is_sweep(&c.name)) {
        out.push(Seed {
            name: format!("hostile/{}", c.name),
            source: Source::Hostile,
            bytes: c.bytes(&bases[c.base]),
        });
    }
    for b in bases.iter().filter(|b| {
        matches!(
            b.name.as_str(),
            "drawing" | "splines" | "composites" | "streams" | "gapped" | "drawing+lz4" | "drawing+deflate"
        )
    }) {
        out.push(Seed { name: format!("writer/{}", b.name), source: Source::Writer, bytes: b.bytes.clone() });
        for k in 0..4u64 {
            let mut m = b.bytes.clone();
            crate::mutate::mutate_manifest(&mut m, k);
            out.push(Seed {
                name: format!("writer/{}/manifest-{k}", b.name),
                source: Source::Writer,
                bytes: m,
            });
        }
        out.extend(capability_owned(b));
    }
    out
}

fn one_of<T>(items: Vec<T>, key: impl Fn(&T) -> &[u8]) -> Vec<T> {
    let mut seen = BTreeSet::new();
    items
        .into_iter()
        .filter(|i| {
            let mut h = DefaultHasher::new();
            key(i).hash(&mut h);
            seen.insert(h.finish())
        })
        .collect()
}

fn decoded(layout: &Layout, bytes: &[u8], i: usize) -> Option<Vec<u8>> {
    let e = &layout.entries[i];
    let stored = layout.stored(bytes, i)?;
    match Codec::from_id(e.codec)? {
        Codec::None => Some(stored.to_vec()),
        codec => pvec_container::compress::decompress(codec, stored, e.uncompressed_length as usize).ok(),
    }
}

/// The inputs for one target, taken from the seeds: the whole artifact, its header, one hot block, the framed advanced blocks, a framed compressed block or the component stream set.
pub fn for_target(target: &str, seeds: &[Seed]) -> Vec<Vec<u8>> {
    if target == "fuzz_raster_headers" {
        return raster_header_inputs();
    }
    if target == "fuzz_raster_archive" {
        return raster_archive_inputs();
    }
    if target == "fuzz_raster_index" {
        return raster_index_inputs();
    }
    if target == "fuzz_calibration" {
        return calibration_inputs();
    }
    if target == "fuzz_source_revision" {
        return source_revision_inputs();
    }
    if target == "fuzz_leaf_subblocks" {
        return leaf_subblocks_inputs();
    }
    if target == "fuzz_fill_paint" {
        return fill_paint_inputs();
    }
    if target == "fuzz_vector_plan" {
        return vector_plan_inputs();
    }
    if target == "fuzz_scene_plan" {
        return scene_plan_inputs();
    }
    if target == "fuzz_identity_blocks" {
        return crate::identity::identity_blocks_inputs();
    }
    if target == "fuzz_id_map" {
        return crate::identity::id_map_inputs();
    }
    if target == "fuzz_identity_carry" {
        return crate::identity::identity_carry_inputs();
    }
    if target == "fuzz_budget_walk" {
        return budget_walk_inputs();
    }
    if target == "fuzz_spill_writer" {
        return spill_inputs();
    }
    fn raster_seed() -> Option<Vec<u8>> {
        use pvec_components::{
            Band, PixelFormat, Placement, RASTER_CAPABILITY, Stream, TileCodec, encode_rasters,
            encode_streams,
        };
        let payload = encode_rasters(&[Placement {
            pixel_to_source: [0.5, 0.25, 0.125, -0.5, 100.0, 50.0],
            width: 1024,
            height: 512,
            visible_box: [0, 0, 1024, 512],
            tile_edge: 512,
            levels: 2,
            tile_codec: TileCodec::Png,
            pixel_format: PixelFormat::Rgba,
            bit_depth: 8,
            opacity: 255,
            band: Band::Underlay,
            layer_index: Some(0),
            source_digest: Some([0x5A; 32]),
            attribution: "survey".into(),
        }])
        .ok()?;
        let version = pvec_capabilities::Registry::v1().get(RASTER_CAPABILITY)?.version;
        encode_streams(&[Stream { capability: RASTER_CAPABILITY, version, payload }]).ok()
    }

    let mut out: Vec<Vec<u8>> = Vec::new();
    if target == "fuzz_component_streams" {
        out.extend(raster_seed());
    }
    for s in seeds {
        let bytes = &s.bytes;
        match target {
            "fuzz_header" => out.push(bytes[..bytes.len().min(4096)].to_vec()),
            "fuzz_directory_traversal" => out.push(bytes.clone()),
            "fuzz_raster_plan" => {
                if out.is_empty() {
                    out = raster_plan_frames();
                }
            }
            _ => {
                let Some(layout) = Layout::of(bytes) else { continue };
                match target {
                    "fuzz_immediate_blocks" => {
                        for (i, e) in layout.entries.iter().enumerate() {
                            if e.block_kind() == Some(BlockKind::Hot) {
                                out.extend(decoded(&layout, bytes, i));
                            }
                        }
                    }
                    "fuzz_component_streams" => {
                        for (i, e) in layout.entries.iter().enumerate() {
                            if e.block_kind() == Some(BlockKind::Components) {
                                out.extend(decoded(&layout, bytes, i));
                            }
                        }
                    }
                    "fuzz_advanced_blocks" => {
                        let cells: BTreeSet<u32> = layout
                            .entries
                            .iter()
                            .filter(|e| e.block_kind() == Some(BlockKind::Records))
                            .map(|e| e.cell)
                            .collect();
                        for cell in cells {
                            let pick = |kind: BlockKind, subtype: u16| {
                                layout
                                    .entries
                                    .iter()
                                    .position(|e| {
                                        e.block_kind() == Some(kind)
                                            && e.cell == cell
                                            && (kind == BlockKind::Records || e.subtype == subtype)
                                    })
                                    .and_then(|i| decoded(&layout, bytes, i))
                                    .unwrap_or_default()
                            };
                            let blocks = [
                                pick(BlockKind::Records, 0),
                                pick(BlockKind::Arena, 1),
                                pick(BlockKind::Arena, 2),
                                pick(BlockKind::Arena, 3),
                                pick(BlockKind::Arena, 4),
                                pick(BlockKind::Arena, 5),
                            ];
                            let mut framed: Vec<u8> =
                                blocks.iter().flat_map(|b| (b.len() as u32).to_le_bytes()).collect();
                            framed.extend(blocks.concat());
                            out.push(framed);
                        }
                    }
                    "fuzz_decompress_boundary" => {
                        for (i, e) in layout.entries.iter().enumerate() {
                            let Some(stored) = layout.stored(bytes, i) else { continue };
                            let mut framed = vec![e.codec];
                            framed.extend(e.uncompressed_length.to_le_bytes());
                            framed.extend(stored);
                            out.push(framed);
                            if let Some(raw) = decoded(&layout, bytes, i) {
                                for codec in [Codec::Lz4, Codec::Deflate] {
                                    let mut packed = vec![codec.id()];
                                    packed.extend((raw.len() as u32).to_le_bytes());
                                    packed.extend(compress(codec, &raw));
                                    out.push(packed);
                                }
                            }
                        }
                    }
                    other => panic!("no target named {other}"),
                }
            }
        }
    }
    one_of(out, |v| v.as_slice())
}

fn raster_index_inputs() -> Vec<Vec<u8>> {
    use pvec_container::blocks::raster::build;
    use pvec_testkit::tiler::{Shape, tiles};
    let shape = |width, height| Shape { width, height, tile_edge: 256, channels: 1, bit_depth: 1 };
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut valid: Vec<Vec<u8>> = Vec::new();
    type Keep = fn(u32, u32, u32) -> bool;
    let all: Keep = |_, _, _| true;
    let sparse: Keep = |l, c, r| (l + c + r) % 3 != 0;
    for (s, keep, inline, chunk) in [
        (shape(200, 200), all, 0, 1 << 20),
        (shape(700, 500), all, 0, 1 << 20),
        (shape(700, 500), all, 2, 1 << 20),
        (shape(700, 500), sparse, 1, 1 << 20),
        (shape(1500, 900), all, 0, 20_000),
        (shape(1500, 900), sparse, 3, 20_000),
        (shape(256, 4096), all, 0, 1 << 20),
    ] {
        let grid = s.grid();
        let built = build(&grid, tiles(s, keep), inline, chunk, 1 << 20).expect("the tiler's pyramid builds");
        valid.push(built.index.encode());
    }
    let wide = build(&[(65_000, 1)], Vec::new(), 0, 1 << 20, 1 << 20).expect("a wide pyramid");
    valid.push(wide.index.encode());
    for (k, v) in valid.iter().enumerate() {
        out.push(v.clone());
        if v.len() <= 1 << 20 {
            for m in 0..8u64 {
                let mut mutant = v.clone();
                crate::mutate::mutate_index(&mut mutant, 1 + m + 16 * k as u64);
                out.push(mutant);
            }
        }
    }
    for tiles in [1u32, 4096, (1 << 20) + 1, u32::MAX] {
        let mut h = vec![0u8; 32];
        h[..4].copy_from_slice(b"PVX1");
        h[4] = 1;
        h[6] = 1;
        h[8..12].copy_from_slice(&tiles.to_le_bytes());
        out.push(h);
    }
    out.push(Vec::new());
    one_of(out, |v| v.as_slice())
}

fn raster_header_inputs() -> Vec<Vec<u8>> {
    use pvec_container::blocks::sniff::{JPEG, PNG, WEBP};
    use pvec_testkit::raster_hostile::{Tile, accepted, hostile};
    use pvec_testkit::tilegen;
    let frame = |codec: u8, edge: u16, channels: u8, depth: u8, bytes: &[u8]| {
        let mut v = vec![codec, (edge / 128) as u8, (channels - 1) | (u8::from(depth == 1) << 2)];
        v.extend_from_slice(bytes);
        v
    };
    let mut out: Vec<Vec<u8>> = Vec::new();
    for edge in [256u16, 512, 1024] {
        let e = u32::from(edge);
        let d = tilegen::payload(300, 11);
        for (codec, channels, depth, bytes) in [
            (PNG, 1, 1, tilegen::png(e, 1, 1, &d)),
            (PNG, 1, 8, tilegen::png(e, 1, 8, &d)),
            (PNG, 2, 8, tilegen::png(e, 2, 8, &d)),
            (PNG, 3, 8, tilegen::png(e, 3, 8, &d)),
            (PNG, 4, 8, tilegen::png(e, 4, 8, &d)),
            (JPEG, 1, 8, tilegen::jpeg(e, 1, false, &d)),
            (JPEG, 1, 8, tilegen::jpeg(e, 1, true, &d)),
            (JPEG, 3, 8, tilegen::jpeg(e, 3, false, &d)),
            (JPEG, 3, 8, tilegen::jpeg(e, 3, true, &d)),
            (WEBP, 3, 8, tilegen::webp_vp8(edge, edge, &d)),
            (WEBP, 4, 8, tilegen::webp_vp8l(e, e, &d)),
            (WEBP, 4, 8, tilegen::webp_vp8x(e, e, false, true, &d)),
        ] {
            out.push(frame(codec, edge, channels, depth, &bytes));
        }
    }
    for t in accepted().iter().chain(hostile().iter()) {
        let Tile { codec, edge, channels, depth, bytes, .. } = t;
        out.push(frame(*codec, *edge, *channels, *depth, bytes));
        if bytes.len() <= 4096 {
            for m in 0..4u64 {
                let mut mutant = out.last().cloned().unwrap_or_default();
                let at = 3 + (m as usize * 7) % bytes.len().clamp(1, 48);
                if let Some(b) = mutant.get_mut(at) {
                    *b ^= 1 << (m % 8);
                }
                out.push(mutant);
            }
        }
    }
    out.push(Vec::new());
    out.push(vec![1, 2, 0]);
    one_of(out, |v| v.as_slice())
}

fn raster_plan_frames() -> Vec<Vec<u8>> {
    type Case = (u32, u32, u8, u8, u8, u8, u64, [f64; 6], [f64; 5]);
    let (s, c) = (30f64.to_radians().sin(), 30f64.to_radians().cos());
    let cases: [Case; 8] = [
        (
            20_000,
            20_000,
            1,
            7,
            4,
            0,
            256 << 20,
            [1.0, 0.0, 0.0, -1.0, 0.0, 20_000.0],
            [100.0, 100.0, 3_000.0, 2_000.0, 1.0],
        ),
        (
            20_000,
            20_000,
            1,
            7,
            4,
            1,
            256 << 20,
            [c, -s, s, c, 2_000.0, 1_000.0],
            [6_000.0, 4_000.0, 10_000.0, 8_000.0, 1.0],
        ),
        (
            8_000,
            6_000,
            0,
            6,
            3,
            2,
            256 << 20,
            [2.0, 2.0, 0.0, -1.0, 0.0, 0.0],
            [0.0, -6_000.0, 16_000.0, 0.0, 0.0625],
        ),
        (
            20_000,
            20_000,
            1,
            7,
            4,
            3,
            256 << 20,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 20_000.0, 20_000.0, 1.0],
        ),
        (4_096, 4_096, 2, 3, 1, 4, 1 << 30, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], [10.0, 10.0, 20.0, 20.0, 400.0]),
        (
            4_096,
            4_096,
            0,
            5,
            4,
            5,
            256 << 20,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            [-9_000.0, -9_000.0, -5_000.0, -5_000.0, 1.0],
        ),
        (
            u32::MAX,
            u32::MAX,
            0,
            32,
            4,
            6,
            u64::MAX,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            [-1_000_000_000.0, -1_000_000_000.0, 1_000_000_000.0, 1_000_000_000.0, 1.0 / 1_000_000_000.0],
        ),
        (4_096, 4_096, 0, 5, 4, 7, 256 << 20, [1.0, 2.0, 2.0, 4.0, 0.0, 0.0], [0.0, 0.0, 100.0, 100.0, 1.0]),
    ];
    cases
        .iter()
        .flat_map(|&(w, h, edge, levels, channels, seed, max_decoded, map, view)| {
            [(64u32 << 10, 16u32 << 20), (0, 1 << 17)].map(|(gap, max_request)| {
                let mut f = Vec::with_capacity(crate::RASTER_PLAN_FRAME);
                f.extend(w.to_le_bytes());
                f.extend(h.to_le_bytes());
                f.extend([edge, levels, channels, seed]);
                f.extend(gap.to_le_bytes());
                f.extend(max_request.to_le_bytes());
                f.extend(max_decoded.to_le_bytes());
                f.extend(map.iter().chain(view.iter()).flat_map(|v| v.to_le_bytes()));
                f
            })
        })
        .collect()
}

fn raster_archive_inputs() -> Vec<Vec<u8>> {
    use pvec_components::{Band, PixelFormat, Placement, TileCodec};
    use pvec_interchange::pmtiles::{
        RasterArchive, RasterTile, RasterTileType, placement_json, write_raster_archive,
    };
    let placement = |codec| Placement {
        pixel_to_source: [0.5, 0.25, 0.125, -0.5, 100.0, 50.0],
        width: 1000,
        height: 600,
        visible_box: [0, 0, 1000, 600],
        tile_edge: 256,
        levels: 3,
        tile_codec: codec,
        pixel_format: PixelFormat::Rgb,
        bit_depth: 8,
        opacity: 255,
        band: Band::Underlay,
        layer_index: None,
        source_digest: None,
        attribution: "survey".into(),
    };
    let tile = |z: u8, x: u32, y: u32, png: &[u8]| RasterTile { z, x, y, bytes: png.to_vec() };
    let png = pvec_testkit::tilegen::png(256, 3, 8, &pvec_testkit::tilegen::payload(40, 3));
    let jpeg = pvec_testkit::tilegen::jpeg(256, 3, false, &pvec_testkit::tilegen::payload(40, 3));
    let webp = pvec_testkit::tilegen::webp_vp8(256, 256, &pvec_testkit::tilegen::payload(40, 3));
    let mut out: Vec<Vec<u8>> = Vec::new();
    for (ty, codec, bytes) in [
        (RasterTileType::Png, TileCodec::Png, &png),
        (RasterTileType::Jpeg, TileCodec::Jpeg, &jpeg),
        (RasterTileType::Webp, TileCodec::Webp, &webp),
    ] {
        let tiles = vec![
            tile(0, 0, 0, bytes),
            tile(1, 0, 0, bytes),
            tile(1, 1, 1, bytes),
            tile(2, 0, 0, bytes),
            tile(2, 3, 2, bytes),
        ];
        for (pvec, attribution) in [
            (Some(placement_json(&placement(codec))), Some("survey".to_string())),
            (None, None),
            (Some("{\"raster\":{}}".to_string()), None),
        ] {
            let archive = RasterArchive { tile_type: ty, tiles: tiles.clone(), pvec, attribution };
            let Ok(a) = write_raster_archive(&archive) else { continue };
            for cut in [0, 7, 126, 127, a.len() / 2, a.len() - 1] {
                out.push(a[..cut.min(a.len())].to_vec());
            }
            for at in (0..127).step_by(3).chain(127..a.len().min(200)) {
                let mut m = a.clone();
                m[at] ^= 0xA5;
                out.push(m);
            }
            out.push(a);
        }
    }
    out.push(Vec::new());
    one_of(out, |v| v.as_slice())
}

fn budget_walk_inputs() -> Vec<Vec<u8>> {
    let mut x = 0x0350_5eed_u64;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut out: Vec<Vec<u8>> = vec![
        vec![],
        vec![3, 255, 0, 0, 10, 1, 20, 3, 0, 3, 0],
        vec![3, 255, 1, 0, 10, 0, 20],
        vec![0, 255, 0, 0x04, 255],
        vec![0, 255, 1, 0, 10, 4, 255],
        vec![3, 255, 0, 3, 0, 3, 7],
        vec![3, 0, 0, 0, 1],
        vec![0, 255, 0, 0, 16, 0, 1, 0, 1],
        vec![3, 20, 0, 0, 100, 1, 100, 2, 100, 3, 0, 0, 100],
    ];
    for case in 0..32u64 {
        let len = 3 + 2 * (1 + (next() % 30) as usize);
        let mut v: Vec<u8> = (0..len).map(|_| (next() >> 8) as u8).collect();
        v[0] = (case % 4) as u8;
        v[1] = [255, 255, 255, 40, 8, 200][(case % 6) as usize];
        v[2] = [0, 0, 2, 3, 1, 5, 7, 4][(case % 8) as usize];
        out.push(v);
    }
    out
}

fn spill_inputs() -> Vec<Vec<u8>> {
    let mut x = 0x2354_5eed_u64;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut out: Vec<Vec<u8>> = Vec::new();
    for case in 0..60u64 {
        let pushes = 1 + (next() % 20) as usize;
        let (budget, fail, room) = match case % 6 {
            0 => (case as u8 % 6, 0xFF, 255),
            1 => (1, 0xFF, 255),
            2 => (0, (next() % 80) as u8, 255),
            3 => (1, 0xFF, (next() % 200) as u8),
            4 => (2, 0xFF, 255),
            _ => (5, 0xFF, 255),
        };
        let mut v = vec![budget, fail, room];
        for i in 0..pushes {
            let kind = (next() % 6) as u8;
            let id = if case % 10 == 9 && i == pushes - 1 { 0 } else { i as u8 };
            let cell = if case % 10 == 8 && i == 0 { 1 } else { (next() % 3) as u8 };
            let cell = if matches!(kind, 4 | 5) && case % 10 != 8 { 0 } else { cell };
            v.extend_from_slice(&[
                kind,
                id,
                cell,
                (next() % 50) as u8,
                (next() % 50) as u8,
                (next() % 9) as u8,
                (next() % 4) as u8,
            ]);
            if kind == 5 {
                v.push(((i + 1) % 40) as u8);
            }
        }
        out.push(v);
    }
    out.push(Vec::new());
    out
}

fn leaf_subblocks_inputs() -> Vec<Vec<u8>> {
    use pvec_container::compress::Codec;
    use pvec_container::manifest::Bounds;
    use pvec_container::subblocks::{SubBlockPart, TABLE_ENTRY_LEN, TABLE_HEADER_LEN, encode};
    let part = |count: u32, fill: u8, len: usize| SubBlockPart {
        count,
        bounds: Bounds { min: [0.0, 0.0], max: [f64::from(count), 1.0] },
        decoded: (0..len).map(|i| fill ^ (i % 7) as u8).collect(),
    };
    let blocks = [
        encode(Codec::None, &[part(1, 1, 64)]).expect("a seed the writer accepts"),
        encode(Codec::None, &[part(1, 1, 64), part(2, 2, 96), part(3, 3, 128)]).expect("a seed"),
        encode(Codec::Deflate, &[part(4, 9, 4096), part(5, 9, 4096)]).expect("a seed"),
        encode(Codec::Lz4, &[part(4, 0, 4096), part(6, 0, 2048)]).expect("a seed"),
    ];
    let mut out = Vec::new();
    for b in &blocks {
        let entry = |i: usize| TABLE_HEADER_LEN + i * TABLE_ENTRY_LEN;
        let mutant = |at: usize, bytes: &[u8]| {
            let mut m = b.clone();
            m[at..at + bytes.len()].copy_from_slice(bytes);
            m
        };
        out.push(b.clone());
        out.push(mutant(0, &0u32.to_le_bytes()));
        out.push(mutant(0, &65_537u32.to_le_bytes()));
        out.push(mutant(0, &u32::MAX.to_le_bytes()));
        out.push(mutant(0, &1000u32.to_le_bytes()));
        out.push(mutant(4, &[99]));
        out.push(mutant(6, &[1]));
        out.push(mutant(entry(0), &8u32.to_le_bytes()));
        out.push(mutant(entry(0) + 4, &u32::MAX.to_le_bytes()));
        out.push(mutant(entry(0) + 8, &0u32.to_le_bytes()));
        out.push(mutant(entry(0) + 8, &7u32.to_le_bytes()));
        out.push(mutant(entry(0) + 12, &0u32.to_le_bytes()));
        out.push(mutant(entry(0) + 16, &f64::NAN.to_le_bytes()));
        out.push(mutant(entry(0) + 16, &9.0f64.to_le_bytes()));
        out.push(mutant(entry(0) + 48, &1u64.to_le_bytes()));
        out.push(mutant(b.len() - 1, &[0xff]));
        out.push(b[..b.len() - 1].to_vec());
        out.push(b[..TABLE_HEADER_LEN].to_vec());
    }
    out.push(Vec::new());
    out.push(vec![0; 7]);
    out
}

fn source_revision_inputs() -> Vec<Vec<u8>> {
    use pvec_components::{SourceRevision, encode_source_revision};
    let record = |seed: u8, label: &str| {
        SourceRevision::new(
            [seed; 32],
            u64::from(seed) * 4_096,
            [seed ^ 0x55; 32],
            u16::from(seed),
            label.to_string(),
        )
    };
    let valid = [
        record(1, "plan-r1.dwg"),
        record(2, ""),
        record(3, &"x".repeat(255)),
        record(4, "caf\u{e9} \u{4e2d}\u{6587}.pdf"),
    ];
    let mut out = Vec::new();
    for r in &valid {
        let b = encode_source_revision(r).expect("a seed the writer accepts");
        let label_len_at = 76;
        let mutant = |at: usize, bytes: &[u8]| {
            let mut m = b.clone();
            m[at..at + bytes.len()].copy_from_slice(bytes);
            m
        };
        out.push(b.clone());
        out.push(mutant(0, &0u16.to_le_bytes()));
        out.push(mutant(0, &2u16.to_le_bytes()));
        out.push(mutant(label_len_at, &(r.label.len() as u16 + 1).to_le_bytes()));
        out.push(mutant(label_len_at, &256u16.to_le_bytes()));
        out.push(mutant(label_len_at, &u16::MAX.to_le_bytes()));
        out.push(b[..b.len() - 1].to_vec());
        out.push(b[..label_len_at].to_vec());
        out.push([b.clone(), vec![0]].concat());
        if !r.label.is_empty() {
            out.push(mutant(b.len() - 1, &[0xff]));
            out.push(mutant(label_len_at + 2, &[0xc0]));
        }
        let mut long = b.clone();
        long[label_len_at..label_len_at + 2].copy_from_slice(&256u16.to_le_bytes());
        long.resize(78 + 256, b'a');
        out.push(long);
    }
    out.push(vec![0; 1025]);
    out.push(Vec::new());
    out
}

fn calibration_inputs() -> Vec<Vec<u8>> {
    use pvec_components::{
        Calibration, CalibrationExt, ControlPoint, CrsDefinition, CrsKind, DefinitionFormat, FitMethod,
        Georeference, Provenance, ScaleClaim, Sourced, TransformKind, TypedPoint, ValueSource, WorldFrame,
        encode_calibration,
    };
    let affine = [0.0001, 0.0, 0.0, 0.0001, -1.5, 51.25];
    let points = |n: usize| -> Vec<ControlPoint> {
        (0..n)
            .map(|i| {
                let (x, y) = ((i % 32) as f64 * 19.0, (i / 32) as f64 * 24.0);
                let w =
                    [affine[0] * x + affine[1] * y + affine[4], affine[2] * x + affine[3] * y + affine[5]];
                ControlPoint { source: [x, y], world: w }
            })
            .collect()
    };
    let geo = |n: usize, definition: Option<CrsDefinition>| Georeference {
        source_to_crs: affine,
        crs_kind: CrsKind::Geographic,
        method: FitMethod::Fitted,
        crs_id: "EPSG:4326".to_string(),
        definition,
        control_points: points(n),
        residual_max: 0.0,
    };
    let scale = |provenance: Provenance, metres: f64, note: &str| ScaleClaim {
        metres_per_source_unit: metres,
        provenance,
        uncertainty: None,
        note: note.to_string(),
    };
    let wkt = CrsDefinition {
        format: DefinitionFormat::Wkt2,
        text: "GEOGCRS[\"WGS 84\",\n\tCS[ellipsoidal,2]]".into(),
    };
    let valid: Vec<Calibration> = vec![
        Calibration {
            scale: Some(ScaleClaim {
                uncertainty: Some(0.002),
                ..scale(Provenance::Georeference, 6.95, "/GPTS")
            }),
            georeference: Some(geo(4, Some(wkt))),
            external_id: String::new(),
            ext: None,
        },
        Calibration {
            scale: Some(scale(
                Provenance::PlanScale {
                    numerator: 1,
                    denominator: 100,
                    paper_metres_per_unit: 0.0254 / 72.0,
                },
                0.0254 / 72.0 * 100.0,
                "1:100",
            )),
            georeference: None,
            external_id: "sheet-a1".to_string(),
            ext: None,
        },
        Calibration {
            scale: Some(scale(
                Provenance::Measured { p0: [0.0, 0.0], p1: [3000.0, 4000.0], distance_metres: 5.0 },
                0.001,
                "",
            )),
            georeference: None,
            external_id: String::new(),
            ext: None,
        },
        Calibration {
            scale: None,
            georeference: Some(geo(1_024, None)),
            external_id: String::new(),
            ext: None,
        },
        Calibration {
            scale: Some(scale(Provenance::DeclaredUnit, 0.0254 / 72.0, "points")),
            georeference: Some(Georeference {
                definition: Some(CrsDefinition {
                    format: DefinitionFormat::Projjson,
                    text: "{".repeat(16_384),
                }),
                crs_id: String::new(),
                crs_kind: CrsKind::Engineering,
                method: FitMethod::Manual,
                ..geo(0, None)
            }),
            external_id: String::new(),
            ext: None,
        },
        Calibration {
            scale: None,
            georeference: None,
            external_id: String::new(),
            ext: Some(CalibrationExt {
                revision: 7,
                transform: Some(Sourced { value: TransformKind::Affine, source: ValueSource::User }),
                plan_level_metres: Some(Sourced { value: 3.25, source: ValueSource::Host }),
                horizontal_datum: Some(Sourced {
                    value: "NAD83(CSRS)".to_string(),
                    source: ValueSource::File,
                }),
                vertical_datum: Some(Sourced { value: "CGVD2013".to_string(), source: ValueSource::User }),
                points: vec![
                    TypedPoint {
                        source: [0.0, 0.0],
                        world: [-73.5, 45.5],
                        frame: WorldFrame::LonLat,
                        elevation: None,
                        origin: ValueSource::File,
                    },
                    TypedPoint {
                        source: [1.0, 0.0],
                        world: [300_000.0, 5_040_000.0],
                        frame: WorldFrame::Mtm { zone: 8 },
                        elevation: Some(-4.0),
                        origin: ValueSource::Host,
                    },
                    TypedPoint {
                        source: [0.0, 1.0],
                        world: [500_000.0, 5_000_000.0],
                        frame: WorldFrame::Utm { zone: 31, north: true },
                        elevation: Some(12.5),
                        origin: ValueSource::User,
                    },
                ],
            }),
        },
        Calibration {
            scale: Some(scale(Provenance::Manual, 0.002, "")),
            georeference: None,
            external_id: "cal-322".to_string(),
            ext: Some(CalibrationExt {
                revision: 1,
                transform: None,
                plan_level_metres: None,
                horizontal_datum: None,
                vertical_datum: None,
                points: Vec::new(),
            }),
        },
    ];
    let mut out = Vec::new();
    for c in &valid {
        let b = encode_calibration(c).expect("a seed the writer accepts");
        let mutant = |at: usize, bytes: &[u8]| {
            let mut m = b.clone();
            m[at..at + bytes.len()].copy_from_slice(bytes);
            m
        };
        out.push(mutant(0, b"PVCX"));
        out.push(mutant(4, &2u16.to_le_bytes()));
        out.push(mutant(8, &(b.len() as u32 + 1).to_le_bytes()));
        out.push(mutant(6, &0u16.to_le_bytes()));
        out.push(mutant(16, &f64::NAN.to_le_bytes()));
        out.push(mutant(16, &(-0.0f64).to_le_bytes()));
        out.push(b[..b.len() - 1].to_vec());
        if let Some(e) = &c.ext {
            let at = 16 + c.scale.as_ref().map_or(0, |_| 80);
            out.push(mutant(at + 18, &[4]));
            out.push(mutant(at + 19, &[9]));
            out.push(mutant(at + 16, &257u16.to_le_bytes()));
            out.push(mutant(at + 25, &[1]));
            if !e.points.is_empty() {
                out.push(mutant(at + 32 + 40, &[9]));
                out.push(mutant(at + 32 + 32, &f64::NAN.to_le_bytes()));
            }
            if c.scale.is_some() {
                out.push(mutant(16 + 72, &[9]));
            }
        } else if c.scale.is_some() {
            out.push(mutant(16 + 72, &[9]));
        } else {
            out.push(mutant(16 + 62, &[7]));
            out.push(mutant(16 + 60, &1_025u16.to_le_bytes()));
        }
        out.push(b);
    }
    out
}

fn fill_paint_inputs() -> Vec<Vec<u8>> {
    use pvec_components::{
        FillAssignment, FillPaintStream, FillRule, FillSource, Gradient, GradientCoords, Stop, Tiling,
        TilingPrimitive,
    };
    let stops = vec![Stop { offset: 0.0, rgba: 0xFF00_00FF }, Stop { offset: 1.0, rgba: 0x0000_FFFF }];
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let gradient = |coords| Gradient {
        coords,
        extend_before: true,
        extend_after: true,
        transform: identity,
        stops: stops.clone(),
    };
    let tiling = Tiling {
        coloured: true,
        x_step: 4.0,
        y_step: 4.0,
        cell: [0.0, 0.0, 4.0, 4.0],
        transform: identity,
        primitives: vec![
            TilingPrimitive::Polygon {
                rule: FillRule::EvenOdd,
                rgba: 1,
                points: vec![[0.0, 0.0], [2.0, 0.0], [2.0, 2.0]],
            },
            TilingPrimitive::Polyline { rgba: 2, width: 0.5, points: vec![[0.0, 4.0], [4.0, 0.0]] },
        ],
    };
    let assign = |hatch, rule, paint| FillAssignment { hatch, rule, paint };
    let valid = [
        FillPaintStream {
            gradients: vec![gradient(GradientCoords::Axial { x0: 0.0, y0: 0.0, x1: 9.0, y1: 3.0 })],
            tilings: vec![],
            assignments: vec![assign(0, FillRule::NonZero, FillSource::Gradient(0))],
        },
        FillPaintStream {
            gradients: vec![gradient(GradientCoords::Radial {
                x0: 0.0,
                y0: 0.0,
                r0: 0.0,
                x1: 1.0,
                y1: 1.0,
                r1: 5.0,
            })],
            tilings: vec![],
            assignments: vec![assign(3, FillRule::EvenOdd, FillSource::Gradient(0))],
        },
        FillPaintStream {
            gradients: vec![],
            tilings: vec![tiling],
            assignments: vec![assign(1, FillRule::NonZero, FillSource::Tiling(0))],
        },
        FillPaintStream {
            gradients: vec![],
            tilings: vec![],
            assignments: vec![
                assign(0, FillRule::EvenOdd, FillSource::Own),
                assign(9, FillRule::NonZero, FillSource::Own),
            ],
        },
    ];
    let mut out = vec![Vec::new()];
    for s in &valid {
        let b = s.encode().expect("a seed the writer accepts");
        let mutant = |at: usize, bytes: &[u8]| {
            let mut m = b.clone();
            m[at..at + bytes.len()].copy_from_slice(bytes);
            m
        };
        out.push(mutant(0, &4_097u32.to_le_bytes()));
        out.push(mutant(4, &1_025u32.to_le_bytes()));
        out.push(mutant(8, &((1u32 << 20) + 1).to_le_bytes()));
        out.push(mutant(12, &[9]));
        out.push(mutant(13, &[0xFC]));
        out.push(mutant(b.len() - 8, &f64::NAN.to_le_bytes()));
        out.push(mutant(b.len() - 12, &[0xFF; 4]));
        if !s.gradients.is_empty() {
            let at = 12 + 4 + 48;
            out.push(mutant(at, &[0; 32]));
            out.push(mutant(12 + 14, &[0xFF; 2]));
        }
        out.push(b[..b.len() - 1].to_vec());
        let mut long = b.clone();
        long.push(0);
        out.push(long);
        out.push(b);
    }
    out
}

fn vector_plan_inputs() -> Vec<Vec<u8>> {
    use pvec_container::writer::{ContainerWriter, EntityMeta, WriterConfig};
    use pvec_container::{Bounds, LengthUnit, Metadata};
    use pvec_entity::EntityId;
    use pvec_stream::{
        Aabb, EntityBox, Preview, PreviewForm, Tier0Builder, Tier0Params, build_directory, tier0_blocks,
    };
    let eid = |i: u32| EntityId::new(i).expect("an id");
    let bounds_of = |b: Aabb| Bounds { min: b.min(), max: b.max() };
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1u64 << 53) as f64
    };
    let entities: Vec<EntityBox> = (0..400u32)
        .map(|i| {
            let (ox, oy, w, h) = (next() * 900.0, next() * 900.0, next() * 40.0, next() * 40.0);
            let b = Aabb::new([ox, oy], [ox + w, oy + h]).expect("a box");
            EntityBox { id: eid(i), bounds: b }
        })
        .collect();
    let artifact = |tier0: bool| -> Vec<u8> {
        let built = build_directory(&entities, 16).expect("a directory");
        let config = WriterConfig {
            unit: LengthUnit::Millimetre,
            metadata: Metadata {
                producer_id: "pvec-fuzz".into(),
                producer_version: "vector".into(),
                corpus_revision: None,
            },
            bounds: None,
            capabilities: Vec::new(),
        };
        let mut w = ContainerWriter::new(config);
        for (e, cell) in entities.iter().zip(&built.cells) {
            let meta = EntityMeta { id: e.id, style: 0, cell: cell.get(), bounds: bounds_of(e.bounds) };
            w.push_line(meta, e.bounds.min(), e.bounds.max()).expect("a line");
        }
        w.set_spatial_directory(built.nodes, bounds_of(built.bounds), built.bytes.clone())
            .expect("a directory");
        if tier0 {
            let total = entities.len() as u32;
            let mut b = Tier0Builder::new(total, Tier0Params { max_error: 5.0 }).expect("a plan");
            for i in 0..total {
                if i % 10 == 3 {
                    let v = vec![[0.0, 0.0], [1.5, 2.5], [4.0, 4.0]];
                    let p = Preview::new(eid(i), PreviewForm::ChordPolyline, 0.5, [f64::from(i), 7.0], v);
                    b.add_preview(p.expect("a preview")).expect("added");
                } else {
                    b.add_exact(eid(i)).expect("added");
                }
            }
            let plan = b.finish().expect("a plan");
            for blk in tier0_blocks(&plan, &entities, &built.cells).expect("blocks") {
                w.push_tier0_leaf(blk.cell.get(), blk.count, bounds_of(blk.bounds), blk.bytes)
                    .expect("a leaf");
            }
        }
        w.finish().expect("an artifact")
    };
    let frames: [[f64; 4]; 6] = [
        [0.0, 0.0, 1000.0, 1000.0],
        [200.0, 200.0, 500.0, 500.0],
        [400.0, 400.0, 410.0, 410.0],
        [0.0, 0.0, 300.0, 300.0],
        [0.0, 0.0, 1000.0, 1000.0],
        [100.0, 100.0, 900.0, 900.0],
    ];
    let rest: [(f64, f64, u64, u64); 6] = [
        (1.0, 128.0, u64::MAX, 0),
        (3.0, 128.0, u64::MAX, 0),
        (50.0, 0.0, u64::MAX, 0),
        (3.0, 2000.0, u64::MAX, 0),
        (1.0, 128.0, 1, 0),
        (1.0, 500.0, u64::MAX, 4096),
    ];
    let frame = |v: [f64; 4], r: (f64, f64, u64, u64)| -> Vec<u8> {
        let mut f = Vec::with_capacity(crate::VECTOR_PLAN_FRAME);
        for n in v {
            f.extend(n.to_le_bytes());
        }
        f.extend(r.0.to_le_bytes());
        f.extend(r.1.to_le_bytes());
        f.extend(r.2.to_le_bytes());
        f.extend(r.3.to_le_bytes());
        f
    };
    let mut out = Vec::new();
    for tier0 in [true, false] {
        let file = artifact(tier0);
        for (v, r) in frames.iter().zip(rest) {
            out.push([frame(*v, r), file.clone()].concat());
        }
        let mut hurt = file.clone();
        let at = hurt.len() / 2;
        hurt[at] ^= 0x55;
        out.push([frame(frames[0], rest[0]), hurt].concat());
        out.push([frame(frames[0], rest[0]), file[..file.len() / 2].to_vec()].concat());
    }
    out.push([frame([f64::NAN, 0.0, 1.0, 1.0], rest[0]), artifact(true)].concat());
    out.push(vec![0; 10]);
    out
}

fn scene_plan_inputs() -> Vec<Vec<u8>> {
    use pvec_capabilities::Registry;
    use pvec_components::{ClipRecord, ClipRun, ClipStream, FillRule, ItemKind, PaintOrderStream, PaintRun};
    use pvec_entity::EntityId;
    let run = |kind, first, count| PaintRun { kind, first, count };
    let order = |runs| PaintOrderStream { runs }.into_stream(&Registry::v1()).expect("a seed").payload;
    let orders = [
        order(vec![run(ItemKind::Stroke, 4, 4), run(ItemKind::Fill, 0, 1), run(ItemKind::Stroke, 0, 4)]),
        order(vec![run(ItemKind::Text, 0, 1), run(ItemKind::Raster, 0, 1), run(ItemKind::Fill, 1, 2)]),
        order((0..6).map(|n| run(ItemKind::Stroke, n, 1)).collect()),
    ];
    let record = |parent, entity: u32| ClipRecord {
        rule: FillRule::NonZero,
        parent,
        boundary: vec![EntityId::new(entity).expect("an id")],
    };
    let clip_run = |kind, first, count, clip| ClipRun { kind, first, count, clip };
    let clip = |clips, runs| ClipStream { clips, runs }.into_stream(&Registry::v1()).expect("a seed").payload;
    let clips = [
        clip(vec![record(None, 3)], vec![clip_run(ItemKind::Stroke, 0, 4, 0)]),
        clip(
            vec![record(None, 3), record(Some(0), 7), record(None, 1)],
            vec![clip_run(ItemKind::Stroke, 1, 2, 1), clip_run(ItemKind::Fill, 0, 2, 2)],
        ),
        clip(vec![record(None, 2), record(Some(0), 3)], vec![clip_run(ItemKind::Text, 0, 1, 1)]),
        clip(vec![record(None, 4)], vec![clip_run(ItemKind::Raster, 0, 1, 0)]),
    ];
    let mut out = vec![Vec::new(), vec![0; 7]];
    for (n, order) in orders.iter().enumerate() {
        for clip in &clips {
            let make = |head: [u8; 7], order: &[u8], clip: &[u8]| {
                let mut v = head.to_vec();
                v[6] = order.len() as u8;
                v.extend_from_slice(order);
                v.extend_from_slice(clip);
                v
            };
            let page = [8, 3, 1, 1, 0, 255, 0];
            out.push(make(page, order, clip));
            out.push(make([8, 3, 1, 1, 0, 0, 0], order, clip));
            out.push(make([8, 3, 1, 1, 0, 1, 0], order, clip));
            out.push(make([9, 3, 1, 1, 1, 255, 0], order, clip));
            out.push(make([200, 200, 200, 200, 255, 255, 0], order, clip));
            let mut bad_kind = order.clone();
            if bad_kind.len() > 4 + n {
                bad_kind[4] = 9;
            }
            out.push(make(page, &bad_kind, clip));
            out.push(make(page, &order[..order.len() - 1], clip));
            out.push(make(page, order, &clip[..clip.len() - 1]));
            let mut long = clip.clone();
            long.push(0);
            out.push(make(page, order, &long));
            let mut split = make(page, order, clip);
            split[6] = split[6].wrapping_sub(1);
            out.push(split);
        }
    }
    out
}
