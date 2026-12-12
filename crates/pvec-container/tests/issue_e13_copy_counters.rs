//! Issue #333 (E1.3): the reader counts what it copies and allocates for a block, so the first two boundaries
//! of a viewer's pipeline (network to encoded, encoded to decoded) have numbers that are ours.
//!
//! The expected values are worked out by hand from the directory of a three-block fixture (three cells of
//! lines, so three hot blocks), not read back from the reader.
#![allow(missing_docs)]

#[path = "support/counting_alloc.rs"]
mod counting_alloc;
mod support;

use pvec_container::compress::{Codec, CodecPolicy};
use pvec_container::directory::BlockKind;
use pvec_container::reader::{BlockId, ContainerReader, ReadStats, ReaderConfig};
use pvec_container::source::MemorySource;
use support::art::{self, Art, sealed_with};

#[global_allocator]
static A: counting_alloc::Counting = counting_alloc::Counting;

fn open(art: &Art) -> ContainerReader<MemorySource<Vec<u8>>> {
    ContainerReader::open(MemorySource::new(art.bytes.clone()), ReaderConfig::default()).expect("opens")
}

/// The three hot blocks of a fixture of three cells of 256 lines each.
fn fixture(codec: Codec) -> (Art, Vec<BlockId>) {
    let art = art::lines_with(256, 3, sealed_with(CodecPolicy::uniform(codec)));
    let hot: Vec<BlockId> = art
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.block_kind() == Some(BlockKind::Hot) && e.cell < 3)
        .map(|(i, _)| BlockId(i as u32))
        .collect();
    assert_eq!(hot.len(), 3, "three blocks");
    (art, hot)
}

fn sum(art: &Art, ids: &[BlockId], f: impl Fn(&pvec_container::directory::BlockEntry) -> u32) -> u64 {
    ids.iter().map(|id| u64::from(f(&art.entries[id.0 as usize]))).sum()
}

fn since(after: ReadStats, before: ReadStats) -> ReadStats {
    let mut d = ReadStats::default();
    d.requests = after.requests - before.requests;
    d.stored_bytes = after.stored_bytes - before.stored_bytes;
    d.decoded_bytes = after.decoded_bytes - before.decoded_bytes;
    d.copied_source = after.copied_source - before.copied_source;
    d.copied_decode = after.copied_decode - before.copied_decode;
    d.buffers = after.buffers - before.buffers;
    d
}

#[test]
fn issue_333_three_stored_blocks_cost_two_buffers_and_two_copies_each() {
    let (art, hot) = fixture(Codec::None);
    let r = open(&art);
    let before = r.stats();
    for id in &hot {
        r.read_block(*id).expect("reads");
    }
    let d = since(r.stats(), before);
    let stored = sum(&art, &hot, |e| e.stored_length);
    assert_eq!(stored, sum(&art, &hot, |e| e.uncompressed_length), "stored as they are");
    assert_eq!((d.stored_bytes, d.decoded_bytes), (stored, stored));
    // the source copies the block out (copy 1) and the aligned storage copies it again (copy 2)
    assert_eq!((d.copied_source, d.copied_decode), (stored, stored));
    // per block: the bytes the source returned, and the aligned storage; nothing for a codec
    assert_eq!((d.requests, d.buffers), (3, 6));
}

#[test]
fn issue_333_three_compressed_blocks_cost_three_buffers_each() {
    let (art, hot) = fixture(Codec::Lz4);
    assert!(hot.iter().all(|id| art.entries[id.0 as usize].codec == Codec::Lz4.id()), "compressed");
    let r = open(&art);
    let before = r.stats();
    for id in &hot {
        r.read_block(*id).expect("reads");
    }
    let d = since(r.stats(), before);
    let (stored, decoded) =
        (sum(&art, &hot, |e| e.stored_length), sum(&art, &hot, |e| e.uncompressed_length));
    assert!(stored < decoded);
    assert_eq!((d.stored_bytes, d.decoded_bytes), (stored, decoded));
    // the source copies what is stored; the codec writes into the aligned storage, so nothing is copied after it
    assert_eq!((d.copied_source, d.copied_decode), (stored, 0));
    // per block: source bytes and the aligned storage (#336 took the decompressed vector away)
    assert_eq!((d.requests, d.buffers), (3, 6));
}

#[test]
fn issue_333_a_cache_hit_copies_and_allocates_nothing() {
    let (art, hot) = fixture(Codec::Lz4);
    let r = open(&art);
    r.read_block(hot[0]).expect("reads");
    let before = r.stats();
    r.read_block(hot[0]).expect("hit");
    assert_eq!(r.stats().cache_hits, before.cache_hits + 1);
    let d = since(r.stats(), before);
    assert_eq!((d.copied_source, d.copied_decode, d.buffers, d.stored_bytes), (0, 0, 0, 0));
}

#[test]
fn issue_333_one_coalesced_request_is_one_source_buffer_for_its_blocks() {
    let (art, hot) = fixture(Codec::None);
    let r = open(&art);
    let before = r.stats();
    r.read_blocks(&hot).expect("reads");
    let d = since(r.stats(), before);
    let plan = r.plan(&hot).expect("plans");
    assert_eq!(plan.len() as u64, d.requests);
    let fetched: u64 = plan.iter().map(|p| u64::from(p.len)).sum();
    assert_eq!(d.copied_source, fetched, "a gap inside a request is copied too");
    // one buffer per request, then the aligned storage of each of the three blocks
    assert_eq!(d.buffers, d.requests + 3);
}

/// What the counters claim has to be what the allocator saw: one big allocation per counted buffer, and
/// their bytes are the source copy, the decompressed vector when a codec ran, and the aligned words. A
/// copy added on the way, that the counters do not know about, breaks this.
#[test]
fn issue_333_the_counters_match_the_allocations_the_allocator_saw() {
    for codec in [Codec::None, Codec::Lz4] {
        let (art, hot) = fixture(codec);
        for id in &hot {
            assert!(art.entries[id.0 as usize].stored_length as usize >= counting_alloc::BIG_BYTES);
        }
        let r = open(&art);
        for id in &hot {
            let (before, big) = (r.stats(), counting_alloc::big());
            r.read_block(*id).expect("reads");
            let (d, after) = (since(r.stats(), before), counting_alloc::big());
            let seen = (after.0 - big.0, after.1 - big.1);
            let entry = &art.entries[id.0 as usize];
            let words = (d.copied_decode as usize).div_ceil(8) * 8;
            let packed = if entry.codec == Codec::None.id() { 0 } else { d.copied_decode as usize };
            assert_eq!(seen.0 as u64, d.buffers, "{codec:?}: big allocations against buffers");
            assert_eq!(seen.1, d.copied_source as usize + packed + words, "{codec:?}: bytes allocated");
        }
    }
}
