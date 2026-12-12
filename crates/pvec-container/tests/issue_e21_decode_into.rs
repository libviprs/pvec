//! Issue #336 (E2.1): a block is decoded straight into aligned storage, and the reader recycles the storage of
//! blocks it evicts.
//!
//! The oracle for the codecs is the pair of calls `decompress` made before this issue (the codec crates' own
//! entry points, written out here), so the parity checks do not lean on the code under test. The expected
//! counter values are worked out by hand from the directory of a three-block fixture.
#![allow(missing_docs)]

mod support;

use pvec_container::blocks::AlignedBytes;
use pvec_container::compress::{Codec, CodecError, CodecPolicy, compress, decompress_into};
use pvec_container::directory::BlockKind;
use pvec_container::reader::{BlockId, ContainerReader, ReadError, ReadStats, ReaderConfig};
use pvec_container::source::MemorySource;
use support::art::{self, Art, sealed_with};

/// What `decompress` did before #336, call for call.
fn oracle(codec: Codec, stored: &[u8], declared: usize) -> Result<Vec<u8>, CodecError> {
    let declared64 = declared as u64;
    match codec {
        Codec::None => match stored.len().cmp(&declared) {
            core::cmp::Ordering::Equal => Ok(stored.to_vec()),
            core::cmp::Ordering::Greater => Err(CodecError::Overrun { declared: declared64 }),
            core::cmp::Ordering::Less => {
                Err(CodecError::Short { declared: declared64, got: stored.len() as u64 })
            }
        },
        Codec::Lz4 => {
            let mut out = vec![0u8; declared];
            match lz4_flex::block::decompress_into(stored, &mut out) {
                Ok(n) if n == declared => Ok(out),
                Ok(n) => Err(CodecError::Short { declared: declared64, got: n as u64 }),
                Err(lz4_flex::block::DecompressError::OutputTooSmall { .. }) => {
                    Err(CodecError::Overrun { declared: declared64 })
                }
                Err(_) => Err(CodecError::Malformed),
            }
        }
        Codec::Deflate => match miniz_oxide::inflate::decompress_to_vec_with_limit(stored, declared) {
            Ok(out) if out.len() == declared => Ok(out),
            Ok(out) => Err(CodecError::Short { declared: declared64, got: out.len() as u64 }),
            Err(e) if e.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput => {
                Err(CodecError::Overrun { declared: declared64 })
            }
            Err(_) => Err(CodecError::Malformed),
        },
    }
}

fn into(codec: Codec, stored: &[u8], declared: usize) -> Result<Vec<u8>, CodecError> {
    let mut out = vec![0u8; declared];
    decompress_into(codec, stored, &mut out).map(|()| out)
}

fn payloads() -> Vec<Vec<u8>> {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let noise: Vec<u8> = (0..5000)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect();
    vec![
        Vec::new(),
        vec![7],
        vec![0; 1000],
        (0..4096u32).flat_map(|i| (f64::from(i) * 0.25).to_le_bytes()).collect(),
        noise,
    ]
}

#[test]
fn issue_336_decompress_into_gives_the_bytes_the_oracle_gives_for_every_codec_and_payload() {
    for codec in Codec::ALL {
        for data in payloads() {
            let stored = compress(codec, &data);
            assert_eq!(into(codec, &stored, data.len()), Ok(data.clone()), "{codec:?} {} bytes", data.len());
            assert_eq!(into(codec, &stored, data.len()), oracle(codec, &stored, data.len()));
        }
    }
}

#[test]
fn issue_336_hostile_streams_get_the_oracles_verdict_error_for_error() {
    let mut cases: Vec<(Codec, Vec<u8>, usize)> = Vec::new();
    for codec in Codec::ALL {
        for data in payloads() {
            let stored = compress(codec, &data);
            // declared too small, too large, and the stream cut at every length up to 64 bytes
            for declared in [data.len().saturating_sub(1), data.len() + 1, data.len() + 100, 0] {
                cases.push((codec, stored.clone(), declared));
            }
            for cut in 0..stored.len().min(64) {
                cases.push((codec, stored[..cut].to_vec(), data.len()));
            }
            // and every byte of the first 64 flipped
            for at in 0..stored.len().min(64) {
                let mut bad = stored.clone();
                bad[at] ^= 0xA5;
                cases.push((codec, bad, data.len()));
            }
        }
        cases.push((codec, vec![0xFF; 40], 1000));
        cases.push((codec, Vec::new(), 10));
    }
    assert!(cases.len() > 500);
    for (codec, stored, declared) in cases {
        let got = std::panic::catch_unwind(|| into(codec, &stored, declared)).expect("does not panic");
        assert_eq!(got, oracle(codec, &stored, declared), "{codec:?} declared {declared} stored {stored:?}");
    }
}

#[test]
fn issue_336_a_bomb_of_64_mib_claiming_1_kib_is_refused_without_expansion_for_both_codecs() {
    let bomb_source = vec![0u8; 64 << 20];
    for codec in [Codec::Lz4, Codec::Deflate] {
        let stored = compress(codec, &bomb_source);
        assert!(stored.len() < (1 << 20), "{codec:?} squeezes zeros");
        // the output slice is the whole of what the decoder may write
        let mut out = vec![0u8; 1024];
        assert_eq!(
            decompress_into(codec, &stored, &mut out),
            Err(CodecError::Overrun { declared: 1024 }),
            "{codec:?}"
        );
    }
}

#[test]
fn issue_336_a_failed_decode_leaves_no_byte_of_an_old_block_in_the_zeroed_storage() {
    // a recycled buffer full of another block's bytes, asked for a longer and a shorter length
    let mut old = AlignedBytes::zeroed_in(4096, None);
    old.as_bytes_mut().fill(0xEE);
    let again = AlignedBytes::zeroed_in(1000, Some(old));
    assert!(again.as_bytes().iter().all(|b| *b == 0), "shorter");
    let mut again = again;
    again.as_bytes_mut().fill(0xEE);
    let grown = AlignedBytes::zeroed_in(9000, Some(again));
    assert_eq!((grown.len(), grown.as_bytes().as_ptr() as usize % 8), (9000, 0));
    assert!(grown.as_bytes().iter().all(|b| *b == 0), "longer");
    // a stream that ends short writes its own bytes and leaves the rest zero
    for codec in [Codec::Lz4, Codec::Deflate] {
        let data = vec![9u8; 300];
        let stored = compress(codec, &data);
        let mut buf = AlignedBytes::zeroed_in(1000, Some(grown.clone()));
        buf.as_bytes_mut().fill(0xEE);
        let mut buf = AlignedBytes::zeroed_in(1000, Some(buf));
        let e = decompress_into(codec, &stored, buf.as_bytes_mut()).unwrap_err();
        assert_eq!(e, CodecError::Short { declared: 1000, got: 300 }, "{codec:?}");
        assert!(buf.as_bytes()[300..].iter().all(|b| *b == 0), "{codec:?}: nothing past the written bytes");
    }
}

#[test]
fn issue_336_zeroed_in_reuses_the_words_when_the_capacity_allows() {
    let first = AlignedBytes::zeroed_in(4096, None);
    let at = first.as_bytes().as_ptr();
    let second = AlignedBytes::zeroed_in(512, Some(first));
    assert_eq!(second.as_bytes().as_ptr(), at, "same storage");
    assert_eq!(second.len(), 512);
}

/// The hot blocks of a fixture of three cells of 64 lines.
fn fixture(codec: Codec) -> (Art, Vec<BlockId>) {
    let art = art::lines_with(64, 3, sealed_with(CodecPolicy::uniform(codec)));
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

fn open(art: &Art, config: ReaderConfig) -> ContainerReader<MemorySource<Vec<u8>>> {
    ContainerReader::open(MemorySource::new(art.bytes.clone()), config).expect("opens")
}

fn since(after: ReadStats, before: ReadStats) -> ReadStats {
    let mut d = ReadStats::default();
    d.requests = after.requests - before.requests;
    d.copied_decode = after.copied_decode - before.copied_decode;
    d.buffers = after.buffers - before.buffers;
    d.recycled = after.recycled - before.recycled;
    d
}

fn expected(art: &Art, id: BlockId) -> Vec<u8> {
    let e = &art.entries[id.0 as usize];
    let stored = &art.bytes[e.offset as usize..e.offset as usize + e.stored_length as usize];
    oracle(Codec::from_id(e.codec).unwrap(), stored, e.uncompressed_length as usize).expect("oracle decodes")
}

#[test]
fn issue_336_every_block_of_the_corpus_reads_back_the_oracles_bytes_under_every_codec_and_with_recycling() {
    for codec in Codec::ALL {
        let (art, _) = fixture(codec);
        for recycle in [0, 1 << 20] {
            // a cache for one small block, so every read after the first evicts into the pool
            let cfg = ReaderConfig { cache_bytes: 1100, recycle_bytes: recycle, ..ReaderConfig::default() };
            let r = open(&art, cfg);
            for pass in 0..2 {
                for i in 0..art.entries.len() as u32 {
                    let id = BlockId(i);
                    match r.read_block(id) {
                        Ok(b) => {
                            assert_eq!(b.as_bytes(), expected(&art, id), "{codec:?} block {i} pass {pass}")
                        }
                        Err(ReadError::Layout { .. }) | Err(ReadError::Skipped { .. }) => {}
                        Err(e) => panic!("{codec:?} block {i}: {e}"),
                    }
                }
            }
        }
    }
}

#[test]
fn issue_336_three_compressed_blocks_copy_nothing_after_the_codec_and_cost_two_buffers_each() {
    let (art, hot) = fixture(Codec::Lz4);
    let r = open(&art, ReaderConfig::default());
    let before = r.stats();
    for id in &hot {
        r.read_block(*id).expect("reads");
    }
    let d = since(r.stats(), before);
    assert_eq!(d.copied_decode, 0, "the codec writes into the aligned storage");
    // per block: the bytes the source returned, and the aligned storage; no decompressed vector
    assert_eq!((d.requests, d.buffers), (3, 6));
}

#[test]
fn issue_336_a_stored_block_still_copies_once_into_aligned_storage() {
    let (art, hot) = fixture(Codec::None);
    let r = open(&art, ReaderConfig::default());
    let before = r.stats();
    for id in &hot {
        r.read_block(*id).expect("reads");
    }
    let d = since(r.stats(), before);
    let decoded: u64 = hot.iter().map(|id| u64::from(art.entries[id.0 as usize].uncompressed_length)).sum();
    assert_eq!((d.copied_decode, d.buffers), (decoded, 6));
}

#[test]
fn issue_336_a_read_that_lands_on_a_recycled_buffer_allocates_only_its_fetch() {
    let (art, hot) = fixture(Codec::Lz4);
    let biggest =
        hot.iter().map(|id| u64::from(art.entries[id.0 as usize].uncompressed_length)).max().unwrap();
    let cfg = ReaderConfig { cache_bytes: biggest, recycle_bytes: 4 * biggest, ..ReaderConfig::default() };
    let r = open(&art, cfg);
    r.read_block(hot[0]).expect("reads");
    r.read_block(hot[1]).expect("reads, and evicts the first into the pool");
    let before = r.stats();
    r.read_block(hot[2]).expect("reads into the buffer the first block left");
    let d = since(r.stats(), before);
    assert_eq!(d.recycled, 1);
    assert_eq!(d.buffers, d.requests, "the fetch only: no aligned storage allocated");
    assert_eq!(d.copied_decode, 0);
}

#[test]
fn issue_336_recycling_is_off_by_default_and_changes_nothing() {
    assert_eq!(ReaderConfig::default().recycle_bytes, 0);
    let (art, hot) = fixture(Codec::Lz4);
    let biggest =
        hot.iter().map(|id| u64::from(art.entries[id.0 as usize].uncompressed_length)).max().unwrap();
    let r = open(&art, ReaderConfig { cache_bytes: biggest, ..ReaderConfig::default() });
    for id in &hot {
        r.read_block(*id).expect("reads");
    }
    assert_eq!(r.stats().recycled, 0);
}

#[test]
fn issue_336_the_pool_stays_charged_and_is_bounded_so_live_never_passes_cache_plus_pool() {
    let (art, hot) = fixture(Codec::None);
    let sizes: Vec<u64> =
        hot.iter().map(|id| u64::from(art.entries[id.0 as usize].uncompressed_length)).collect();
    let biggest = *sizes.iter().max().unwrap();
    let cfg = ReaderConfig { cache_bytes: biggest, recycle_bytes: biggest, ..ReaderConfig::default() };
    let r = open(&art, cfg);
    let at_open = r.accountant().live();
    for _ in 0..3 {
        for id in &hot {
            r.read_block(*id).expect("reads");
            assert!(r.accountant().live() <= at_open + 2 * biggest, "cache plus pool");
        }
    }
    // the pooled bytes are charged: with the cache emptied, what is left live is the pool
    r.set_cache_bytes(0);
    let pooled = r.accountant().live() - at_open;
    assert!(pooled > 0 && pooled <= biggest, "the pool holds {pooled} bytes and is still counted");
}

#[test]
fn issue_336_a_leased_block_is_never_recycled_under_its_holder() {
    let (art, hot) = fixture(Codec::Lz4);
    let biggest =
        hot.iter().map(|id| u64::from(art.entries[id.0 as usize].uncompressed_length)).max().unwrap();
    let cfg = ReaderConfig { cache_bytes: biggest, recycle_bytes: 4 * biggest, ..ReaderConfig::default() };
    let r = open(&art, cfg);
    let lease = r.read_block(hot[0]).expect("reads");
    let kept = lease.as_bytes().to_vec();
    r.read_block(hot[1]).expect("evicts the leased block from the cache");
    r.read_block(hot[2]).expect("and again");
    assert_eq!(lease.as_bytes(), kept.as_slice(), "the lease still sees its own bytes");
    assert_eq!(r.stats().recycled, 0, "nothing was free to reuse while the lease was out");
}

#[test]
fn issue_336_a_decode_that_fails_at_any_step_leaves_the_accountant_where_it_was() {
    // the walk: every single-byte corruption of the middle block, in a file with no checksums (so the codec
    // and the count precheck see the damage) and in a sealed one (so the checksum does), each with the pool
    // warm and with recycling off. Whatever refuses, live is what it was before the read.
    for sealed in [false, true] {
        let options = if sealed {
            sealed_with(CodecPolicy::uniform(Codec::Lz4))
        } else {
            art::UNSEALED_WITH_CODEC(Codec::Lz4)
        };
        let art = art::lines_with(64, 3, options);
        let hot: Vec<BlockId> = art
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.block_kind() == Some(BlockKind::Hot) && e.cell < 3)
            .map(|(i, _)| BlockId(i as u32))
            .collect();
        let entry = art.entries[hot[1].0 as usize];
        let biggest =
            hot.iter().map(|id| u64::from(art.entries[id.0 as usize].uncompressed_length)).max().unwrap();
        let (mut codec_errors, mut other_errors) = (0, 0);
        for recycle in [0, 4 * biggest] {
            for at in entry.offset as usize..(entry.offset + u64::from(entry.stored_length)) as usize {
                let mut bytes = art.bytes.clone();
                bytes[at] ^= 0x5A;
                let cfg =
                    ReaderConfig { cache_bytes: biggest, recycle_bytes: recycle, ..ReaderConfig::default() };
                let r = ContainerReader::open(MemorySource::new(bytes), cfg).expect("opens");
                r.read_block(hot[0]).expect("intact");
                r.read_block(hot[2]).expect("intact, and the first block's storage goes to the pool");
                let before = r.accountant().live();
                match r.read_block(hot[1]) {
                    Ok(_) => {}
                    Err(e) => {
                        if matches!(e, ReadError::Codec(_)) {
                            codec_errors += 1
                        } else {
                            other_errors += 1
                        }
                        assert_eq!(
                            r.accountant().live(),
                            before,
                            "sealed {sealed} byte {at} recycle {recycle}: {e}"
                        );
                    }
                }
            }
        }
        if sealed {
            assert!(other_errors > 0, "the checksum refused something");
        } else {
            assert!(codec_errors > 0, "the codec refused something");
        }
    }
}
