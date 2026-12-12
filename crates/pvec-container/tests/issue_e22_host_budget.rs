//! Issue #337 (E2.2): a host budget behind the accountant, and bytes counted by class.
//!
//! The host here is a fake that keeps its own books, so every claim is "its books equal ours": the host
//! and the accountant are two counters of the same bytes and must agree after every step.
#![allow(missing_docs)]

mod support;

use pvec_container::compress::{Codec, CodecPolicy};
use pvec_container::directory::BlockKind;
use pvec_container::limits::{Accountant, ByteClass, HostBudget, LimitKind, Limits, Reservation};
use pvec_container::reader::{BlockId, ContainerReader, DecodedBlock, ReadError, ReaderConfig};
use pvec_container::source::MemorySource;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use support::art::{self, Art, sealed_with};

#[derive(Debug, Default)]
struct Books {
    by_class: HashMap<ByteClass, u64>,
    total: u64,
    peak: u64,
    calls: u64,
    /// Refuse the call with this number (1 is the next one), once.
    refuse_call: Option<u64>,
}

#[derive(Debug)]
struct FakeHost {
    cap: u64,
    books: Mutex<Books>,
}

impl FakeHost {
    fn new(cap: u64) -> Arc<FakeHost> {
        Arc::new(FakeHost { cap, books: Mutex::new(Books::default()) })
    }
    fn total(&self) -> u64 {
        self.books.lock().unwrap().total
    }
    fn peak(&self) -> u64 {
        self.books.lock().unwrap().peak
    }
    fn held(&self, class: ByteClass) -> u64 {
        self.books.lock().unwrap().by_class.get(&class).copied().unwrap_or(0)
    }
    fn refuse_nth_from_now(&self, n: u64) {
        let mut b = self.books.lock().unwrap();
        b.refuse_call = Some(b.calls + n);
    }
}

impl HostBudget for FakeHost {
    fn try_reserve(&self, class: ByteClass, bytes: u64) -> bool {
        let mut b = self.books.lock().unwrap();
        b.calls += 1;
        if b.refuse_call == Some(b.calls) || b.total + bytes > self.cap {
            return false;
        }
        b.total += bytes;
        b.peak = b.peak.max(b.total);
        *b.by_class.entry(class).or_default() += bytes;
        true
    }
    fn release(&self, class: ByteClass, bytes: u64) {
        let mut b = self.books.lock().unwrap();
        b.total = b.total.checked_sub(bytes).expect("a release of bytes the host never gave");
        let held = b.by_class.entry(class).or_default();
        *held = held.checked_sub(bytes).expect("a release past the class's books");
    }
}

type Reader = ContainerReader<MemorySource<Vec<u8>>>;

fn fixture() -> (Art, Vec<BlockId>) {
    let art = art::lines_with(64, 6, sealed_with(CodecPolicy::uniform(Codec::Lz4)));
    let hot: Vec<BlockId> = art
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.block_kind() == Some(BlockKind::Hot) && e.cell < 6)
        .map(|(i, _)| BlockId(i as u32))
        .collect();
    assert_eq!(hot.len(), 6, "six blocks");
    (art, hot)
}

fn largest(art: &Art, ids: &[BlockId]) -> u64 {
    ids.iter().map(|id| u64::from(art.entries[id.0 as usize].uncompressed_length)).max().unwrap()
}

fn open_on(art: &Art, host: &Arc<FakeHost>) -> (Reader, Accountant) {
    let config = ReaderConfig::default();
    let acct = Accountant::with_host(&config.limits, Arc::clone(host) as Arc<dyn HostBudget>);
    let r = ContainerReader::open_with(MemorySource::new(art.bytes.clone()), config, acct.clone())
        .expect("opens");
    (r, acct)
}

fn is_host_refusal(e: &ReadError) -> bool {
    matches!(e, ReadError::Limit(l) if l.limit == LimitKind::HostBudget)
}

/// xorshift64, so the walk is the same every run and needs no dependency.
fn next(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

#[test]
fn issue_337_ten_thousand_random_steps_keep_the_hosts_books_equal_to_live() {
    let (art, hot) = fixture();
    let cap = 4 * largest(&art, &hot);
    let host = FakeHost::new(cap);
    let (r, acct) = open_on(&art, &host);
    let all: u64 = hot.iter().map(|id| u64::from(art.entries[id.0 as usize].uncompressed_length)).sum();
    let mut held_blocks: Vec<Arc<DecodedBlock>> = Vec::new();
    let mut held_res: Vec<Reservation> = Vec::new();
    let (mut state, mut refused) = (0x9E37_79B9_7F4A_7C15u64, 0u32);
    for step in 0..10_000 {
        let roll = next(&mut state);
        match roll % 6 {
            0 | 1 => match r.read_block(hot[(roll >> 8) as usize % hot.len()]) {
                Ok(b) if roll & 0x100_0000 != 0 => held_blocks.push(b),
                Ok(_) => {}
                Err(e) => {
                    assert!(is_host_refusal(&e), "step {step}: {e:?}");
                    refused += 1;
                }
            },
            2 if !held_blocks.is_empty() => {
                held_blocks.swap_remove((roll >> 8) as usize % held_blocks.len());
            }
            3 => {
                r.set_cache_bytes((roll >> 8) % (2 * all));
            }
            4 => {
                let class =
                    [ByteClass::Encoded, ByteClass::Decoded, ByteClass::Output][(roll >> 8) as usize % 3];
                match acct.reserve_as(class, (roll >> 16) % 4_000 + 1) {
                    Ok(x) => held_res.push(x),
                    Err(e) => {
                        assert_eq!(e.limit, LimitKind::HostBudget, "step {step}");
                        refused += 1;
                    }
                }
            }
            5 if !held_res.is_empty() => {
                held_res.swap_remove((roll >> 8) as usize % held_res.len());
            }
            _ => {}
        }
        assert_eq!(
            host.total(),
            acct.live(),
            "step {step}: the host's books and the accountant's live differ"
        );
        assert!(host.total() <= cap, "step {step}: the host went past its cap");
    }
    assert!(refused > 0, "the walk never reached the cap, so it proved nothing about refusals");
    drop(held_blocks);
    drop(held_res);
    drop(r);
    assert_eq!((host.total(), acct.live()), (0, 0), "everything dropped, everything given back");
}

#[test]
fn issue_337_a_refused_reservation_fails_the_read_leaks_nothing_and_the_next_read_succeeds() {
    let (art, hot) = fixture();
    // the first reservation of a read is the decoded block, the second is the bytes in flight
    for nth in [1, 2] {
        let host = FakeHost::new(u64::MAX);
        let (r, acct) = open_on(&art, &host);
        let at_open = host.total();
        assert_eq!(at_open, acct.live());
        host.refuse_nth_from_now(nth);
        let e = r.read_block(hot[0]).expect_err("the host refused");
        assert!(is_host_refusal(&e), "call {nth}: {e:?}");
        assert_eq!(
            (host.total(), acct.live()),
            (at_open, at_open),
            "call {nth}: a refusal left bytes behind"
        );
        let b = r.read_block(hot[0]).expect("the host has room again");
        assert_eq!(host.total(), acct.live());
        assert!(host.total() >= u64::from(b.entry().uncompressed_length));
    }
}

#[test]
fn issue_337_a_host_refusal_is_not_the_files_ceiling() {
    let acct = Accountant::with_host(&Limits::DEFAULT, FakeHost::new(10) as Arc<dyn HostBudget>);
    let e = acct.reserve_as(ByteClass::Decoded, 11).unwrap_err();
    assert_eq!(e.limit, LimitKind::HostBudget);
    assert_eq!(e.limit.rule(), "LIMIT-18");
    assert_eq!(acct.live(), 0, "refused, nothing held");
    // the local ceiling is asked first, so a file that is too big is still the file's fault
    let small = Limits { max_alloc_bytes: 5, ..Limits::DEFAULT };
    let host = FakeHost::new(1_000);
    let acct = Accountant::with_host(&small, Arc::clone(&host) as Arc<dyn HostBudget>);
    let e = acct.reserve_as(ByteClass::Decoded, 6).unwrap_err();
    assert_eq!(e.limit, LimitKind::AllocationBudget);
    assert_eq!(host.books.lock().unwrap().calls, 0, "the host is not asked about what the ceiling refuses");
}

#[test]
fn issue_337_two_readers_on_one_host_never_pass_its_cap_together() {
    let (art, hot) = fixture();
    let cap = 3 * largest(&art, &hot);
    let host = FakeHost::new(cap);
    let (a, acct_a) = open_on(&art, &host);
    let (b, acct_b) = open_on(&art, &host);
    let mut refused = 0;
    let mut keep: Vec<Arc<DecodedBlock>> = Vec::new();
    for round in 0..200usize {
        for (r, n) in [(&a, 0), (&b, 1)] {
            match r.read_block(hot[(round + n) % hot.len()]) {
                Ok(x) if round % 3 == 0 => keep.push(x),
                Ok(_) => {}
                Err(e) => {
                    assert!(is_host_refusal(&e), "{e:?}");
                    refused += 1;
                }
            }
            assert!(host.total() <= cap);
            assert_eq!(host.total(), acct_a.live() + acct_b.live());
        }
        if keep.len() > 2 {
            keep.clear();
        }
    }
    assert!(host.peak() <= cap, "peak {} past cap {cap}", host.peak());
    assert!(refused > 0, "two readers on a cap of three blocks must have collided");
}

#[test]
fn issue_337_bytes_are_booked_by_class_and_pvec_never_books_output() {
    let (art, hot) = fixture();
    let host = FakeHost::new(u64::MAX);
    let (r, acct) = open_on(&art, &host);
    let held = r.read_block(hot[0]).expect("reads");
    let decoded = u64::from(held.entry().uncompressed_length);
    assert!(host.held(ByteClass::Decoded) >= decoded, "the block is held as decoded bytes");
    assert_eq!(host.held(ByteClass::Encoded), 0, "the bytes in flight were given back when the decode ended");
    assert_eq!(host.held(ByteClass::Output), 0, "PVec never reserves Output itself");
    let plain = acct.reserve(7).unwrap();
    let out = acct.reserve_as(ByteClass::Output, 9).unwrap();
    assert_eq!((plain.bytes(), out.bytes()), (7, 9));
    assert_eq!(host.held(ByteClass::Output), 9);
    drop(out);
    assert_eq!(host.held(ByteClass::Output), 0);
}

#[test]
fn issue_337_a_reader_with_no_host_counts_as_before() {
    let (art, hot) = fixture();
    let plain: Reader =
        ContainerReader::open(MemorySource::new(art.bytes.clone()), ReaderConfig::default()).unwrap();
    let acct = Accountant::new(&Limits::DEFAULT);
    let with: Reader = ContainerReader::open_with(
        MemorySource::new(art.bytes.clone()),
        ReaderConfig::default(),
        acct.clone(),
    )
    .unwrap();
    for id in &hot {
        plain.read_block(*id).unwrap();
        with.read_block(*id).unwrap();
    }
    assert_eq!(plain.accountant().live(), acct.live());
    assert_eq!(plain.accountant().peak(), acct.peak());
    assert_eq!(plain.stats(), with.stats());
}

/// Run under `--release`: the workspace has no loom, and this is one function.
#[test]
fn issue_337_reserve_as_against_concurrent_drops_never_passes_the_cap_and_ends_at_zero() {
    let cap = 10_000;
    let host = FakeHost::new(cap);
    let acct = Accountant::with_host(&Limits::DEFAULT, Arc::clone(&host) as Arc<dyn HostBudget>);
    std::thread::scope(|s| {
        for t in 0..4u64 {
            let acct = acct.clone();
            s.spawn(move || {
                let mut state = 0x2545_F491_4F6C_DD1Du64 ^ (t + 1);
                let mut held: Vec<Reservation> = Vec::new();
                for _ in 0..20_000 {
                    let roll = next(&mut state);
                    if roll % 3 == 0 && !held.is_empty() {
                        held.swap_remove((roll >> 8) as usize % held.len());
                    } else if let Ok(x) = acct.reserve_as(ByteClass::Decoded, (roll >> 8) % 900 + 1) {
                        held.push(x);
                    }
                }
            });
        }
    });
    assert!(host.peak() <= cap);
    assert_eq!((host.total(), acct.live()), (0, 0));
}

#[test]
fn issue_337_an_accountant_whose_budgets_differ_from_the_configuration_is_refused_at_open() {
    let (art, _) = fixture();
    let acct = Accountant::new(&Limits::DEFAULT);
    let config = ReaderConfig { limits: Limits::BROWSER, ..ReaderConfig::default() };
    let e = ContainerReader::open_with(MemorySource::new(art.bytes), config, acct).err().expect("refused");
    match e {
        ReadError::Limit(l) => {
            assert_eq!(l.limit, LimitKind::AllocationBudget);
            assert_eq!(
                (l.declared, l.ceiling),
                (Limits::DEFAULT.max_alloc_bytes, Limits::BROWSER.max_alloc_bytes)
            );
        }
        other => panic!("{other:?}"),
    }
}
