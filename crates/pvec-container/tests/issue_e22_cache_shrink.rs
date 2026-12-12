//! Issue #337 (E2.2): a cache that shrinks when the host asks, and a block somebody still holds.
#![allow(missing_docs)]

mod support;

use pvec_container::compress::{Codec, CodecPolicy};
use pvec_container::directory::BlockKind;
use pvec_container::reader::{BlockId, ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use support::art::{self, sealed_with};

fn fixture() -> (ContainerReader<MemorySource<Vec<u8>>>, Vec<BlockId>, Vec<u64>) {
    let art = art::lines_with(64, 3, sealed_with(CodecPolicy::uniform(Codec::None)));
    let hot: Vec<BlockId> = art
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.block_kind() == Some(BlockKind::Hot) && e.cell < 3)
        .map(|(i, _)| BlockId(i as u32))
        .collect();
    assert_eq!(hot.len(), 3);
    let sizes = hot.iter().map(|id| u64::from(art.entries[id.0 as usize].uncompressed_length)).collect();
    let r = ContainerReader::open(MemorySource::new(art.bytes), ReaderConfig::default()).expect("opens");
    (r, hot, sizes)
}

#[test]
fn issue_337_set_cache_bytes_zero_with_one_lease_frees_all_but_that_block_and_it_goes_with_the_lease() {
    let (r, hot, sizes) = fixture();
    let at_open = r.accountant().live();
    let lease = r.read_block(hot[1]).expect("reads");
    r.read_block(hot[0]).expect("reads");
    r.read_block(hot[2]).expect("reads");
    assert_eq!(r.accountant().live(), at_open + sizes.iter().sum::<u64>());
    let freed = r.set_cache_bytes(0);
    assert_eq!(freed, sizes[0] + sizes[2], "everything but the leased block");
    assert!(hot.iter().all(|id| !r.is_cached(*id)), "the cache holds nothing");
    assert_eq!(r.accountant().live(), at_open + sizes[1], "the leased block stays charged");
    drop(lease);
    assert_eq!(r.accountant().live(), at_open, "and is given back when the lease drops");
}

#[test]
fn issue_337_shrinking_evicts_the_least_recently_used_first_and_reports_what_it_freed() {
    let (r, hot, sizes) = fixture();
    let at_open = r.accountant().live();
    for id in &hot {
        r.read_block(*id).expect("reads");
    }
    r.read_block(hot[0]).expect("touches the oldest, so block 1 is now the least recent");
    let freed = r.set_cache_bytes(sizes[0] + sizes[2]);
    assert_eq!(freed, sizes[1]);
    assert_eq!((r.is_cached(hot[0]), r.is_cached(hot[1]), r.is_cached(hot[2])), (true, false, true));
    assert_eq!(r.accountant().live(), at_open + sizes[0] + sizes[2]);
}

#[test]
fn issue_337_a_cache_already_under_the_new_size_frees_nothing_and_a_smaller_budget_stays_in_force() {
    let (r, hot, sizes) = fixture();
    r.read_block(hot[0]).expect("reads");
    assert_eq!(r.set_cache_bytes(u64::MAX), 0);
    assert!(r.is_cached(hot[0]));
    r.set_cache_bytes(sizes[0]);
    r.read_block(hot[1]).expect("reads");
    r.read_block(hot[2]).expect("reads");
    let cached = hot.iter().filter(|id| r.is_cached(**id)).count();
    assert_eq!(cached, 1, "later reads obey the new budget");
}
