//! Issue pvec#332 (E1.2): the reference reader skips the raster blocks (kinds 9 and 10) only in a file whose manifest
//! declares capability 21, and keeps refusing them (NEGOTIATE-90) in a file that does not.

use pvec_components::{Band, PixelFormat, Placement, RASTER_CAPABILITY, TileCodec};
use pvec_container::blocks::raster::{KIND_INDEX, KIND_TILES};
use pvec_container::directory::parse_directory;
use pvec_container::integrity::Integrity;
use pvec_container::writer::{RawBlock, assemble};
use pvec_container::{Header, Manifest};
use pvec_testkit::raster_file::{RasterIn, line_writer, raster_file};
use pvec_testkit::reference::read;
use pvec_testkit::tiler::{Shape, tiles};

fn with_raster() -> Vec<u8> {
    let shape = Shape { width: 1024, height: 1024, tile_edge: 512, channels: 1, bit_depth: 1 };
    let raster = RasterIn {
        placement: Placement {
            pixel_to_source: [1.0, 0.0, 0.0, -1.0, 0.0, 1024.0],
            width: 1024,
            height: 1024,
            visible_box: [0, 0, 1024, 1024],
            tile_edge: 512,
            levels: shape.levels() as u8,
            tile_codec: TileCodec::Png,
            pixel_format: PixelFormat::Gray,
            bit_depth: 1,
            opacity: 255,
            band: Band::Underlay,
            layer_index: None,
            source_digest: None,
            attribution: String::new(),
        },
        tiles: tiles(shape, |_, _, _| true),
        inline_levels: 1,
        chunk_bytes: 1 << 20,
    };
    raster_file(line_writer(), &[raster], 1 << 20)
}

#[test]
fn a_file_that_declares_capability_21_reads_its_vector_half() {
    let opened = read(&with_raster()).expect("the vector half reads");
    assert_eq!(opened.entities.len(), 1);
}

/// The manifest and blocks of a raster file, to be changed and assembled again.
fn parts() -> (Manifest, Vec<RawBlock>) {
    let base = with_raster();
    let len = base.len() as u64;
    let header = Header::parse(&base[..base.len().min(4096)], len).expect("a header");
    let (m0, m1) =
        (header.manifest_offset as usize, (header.manifest_offset + header.manifest_length) as usize);
    let manifest = Manifest::parse(&base[m0..m1], &header, len).expect("a manifest");
    let d = manifest.directories[0];
    let entries = parse_directory(
        &base[d.offset as usize..(d.offset + d.length) as usize],
        u64::from(header.header_len),
        len,
    )
    .expect("a directory");
    let blocks = entries
        .iter()
        .map(|e| RawBlock {
            kind: e.kind,
            subtype: e.subtype,
            cell: e.cell,
            count: e.count,
            bounds: e.bounds,
            flags: e.flags,
            codec: e.codec,
            capability: e.capability,
            uncompressed_length: e.uncompressed_length,
            stored: base[e.offset as usize..e.offset as usize + e.stored_length as usize].to_vec(),
        })
        .collect();
    (manifest, blocks)
}

#[test]
fn the_same_blocks_without_capability_21_are_refused() {
    let (mut manifest, blocks) = parts();
    manifest.capabilities.retain(|c| c.id != RASTER_CAPABILITY);
    let stripped = assemble(manifest, &blocks, Integrity::Full).expect("the file assembles");
    let refused = read(&stripped).expect_err("kinds 9 and 10 without capability 21 are refused");
    assert_eq!(refused.rule, "NEGOTIATE-90", "{refused:?}");
}

#[test]
fn a_raster_block_that_names_another_capability_is_refused_even_when_the_file_declares_21() {
    for named in [0u16, 77] {
        let (manifest, mut blocks) = parts();
        for b in blocks.iter_mut().filter(|b| b.kind == KIND_INDEX || b.kind == KIND_TILES) {
            b.capability = named;
        }
        let file = assemble(manifest, &blocks, Integrity::Full).expect("the file assembles");
        let refused = read(&file).expect_err("a block of kind 9 or 10 naming another capability is refused");
        assert_eq!(refused.rule, "NEGOTIATE-90", "capability {named}: {refused:?}");
    }
}
