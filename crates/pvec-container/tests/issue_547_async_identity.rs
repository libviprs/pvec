#![allow(missing_docs)]
mod support;

use pvec_capabilities::CapabilityId;
use pvec_container::identity::{
    IDS_PER_PAGE, IdentityTable, Keyed, Previous, Resolution, carry, prove_successors,
};
use pvec_container::limits::Limits;
use pvec_container::negotiate::ReaderCapabilities;
use pvec_container::reader::{AsyncContainerReader, ContainerReader, ReaderConfig};
use pvec_container::source::{MemorySource, Recording};
use pvec_container::writer::ContainerWriter;
use pvec_entity::StableId;
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll, Waker};
use support::art::{self, Art, SEALED};

const N: u32 = 1_000_000;
const IDENTITY_HEADER: u16 = 13;
const IDS_PAGE: u16 = 14;
const LOOKUP_PAGE: u16 = 15;
const INDEX: u16 = 16;

type Source = Recording<MemorySource<Arc<[u8]>>>;

fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = pin!(f);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

fn keyed<'a>(keys: &'a [Vec<u8>], bumped: &[&[u8]]) -> Vec<Keyed<'a>> {
    keys.iter().map(|k| Keyed { key: k, digest: u64::from(bumped.contains(&k.as_slice())) }).collect()
}

fn without(keys: &[Vec<u8>], gone: &[&[u8]], added: &[&[u8]]) -> Vec<Vec<u8>> {
    let mut kept: Vec<Vec<u8>> = keys.iter().filter(|k| !gone.contains(&k.as_slice())).cloned().collect();
    kept.extend(added.iter().map(|k| k.to_vec()));
    kept
}

fn three_revisions() -> IdentityTable {
    let base: Vec<Vec<u8>> = (0..N).map(|i| format!("h{i}").into_bytes()).collect();
    let (first, first_map) = carry(1, b"big", None, &keyed(&base, &[])).unwrap();
    let second_keys = without(&base, &[b"h5"], &[b"n5"]);
    let (second, second_map) = carry(
        1,
        b"",
        Some(Previous { header: &first.header, artifact_digest: [1; 32], map: &first_map }),
        &keyed(&second_keys, &[b"h500100"]),
    )
    .unwrap();
    let third_keys = without(&second_keys, &[b"h990001", b"h990010"], &[b"m1"]);
    let (third, third_map) = carry(
        1,
        b"",
        Some(Previous { header: &second.header, artifact_digest: [2; 32], map: &second_map }),
        &keyed(&third_keys, &[b"h500100", b"h800000"]),
    )
    .unwrap();
    let records = prove_successors(&second_map, &third_map, &[(b"h990001", b"m1")]).unwrap();
    third.with_successors(records).unwrap()
}

fn artifact(count: u32, table: Option<&IdentityTable>) -> Vec<u8> {
    let mut w = ContainerWriter::with_options(support::config(&[], None), SEALED);
    for i in 0..count {
        let f = f64::from(i % 1000);
        w.push_line(art::unit_meta(i, 0), [f, 0.0], [f + 1.0, 2.0]).unwrap();
    }
    if let Some(t) = table {
        w.identity(t.clone()).unwrap();
    }
    w.finish().unwrap()
}

fn big() -> &'static (Arc<[u8]>, IdentityTable) {
    static BIG: OnceLock<(Arc<[u8]>, IdentityTable)> = OnceLock::new();
    BIG.get_or_init(|| {
        let table = three_revisions();
        let bytes = artifact(table.len() as u32, Some(&table));
        (Arc::from(bytes), table)
    })
}

fn config() -> ReaderConfig {
    let mut built = ReaderConfig::default();
    built.capabilities = ReaderCapabilities::v1();
    built.limits = Limits::DEFAULT;
    built.gap_threshold = 0;
    built
}

fn open_async(bytes: Arc<[u8]>) -> AsyncContainerReader<Source> {
    block_on(AsyncContainerReader::open(Recording::new(MemorySource::new(bytes)), config())).expect("opens")
}

fn open_async_without_identity(bytes: Arc<[u8]>) -> AsyncContainerReader<Source> {
    let mut built = config();
    built.capabilities = ReaderCapabilities::v1().without(CapabilityId::new(30));
    block_on(AsyncContainerReader::open(Recording::new(MemorySource::new(bytes)), built)).expect("opens")
}

fn open_sync(bytes: Arc<[u8]>) -> ContainerReader<MemorySource<Arc<[u8]>>> {
    ContainerReader::open(MemorySource::new(bytes), config()).expect("opens")
}

fn id(i: u64) -> StableId {
    StableId::new(i)
}

fn hundred() -> Vec<StableId> {
    let mut ids: Vec<u64> = (0..33).collect();
    ids.extend(500_090..500_123);
    ids.extend(989_990..990_023);
    ids.push(u64::from(N) + 500);
    ids.into_iter().map(id).collect()
}

fn lookup_cell(firsts: &[u64], id: StableId) -> Option<u32> {
    firsts.partition_point(|f| *f <= id.get()).checked_sub(1).map(|p| p as u32)
}

struct Cells {
    lookups: BTreeSet<u32>,
    id_pages: BTreeSet<u32>,
}

fn cells_touched(table: &IdentityTable, lineage: &[u8; 16], ids: &[StableId]) -> Cells {
    let mut live: Vec<u64> = (0..table.len() as u32)
        .map(|i| table.stable_id(pvec_entity::EntityId::new(i).unwrap()).unwrap().get())
        .collect();
    live.sort_unstable();
    let firsts: Vec<u64> = live.iter().step_by(IDS_PER_PAGE as usize).copied().collect();
    let mut cells = Cells { lookups: BTreeSet::new(), id_pages: BTreeSet::new() };
    for i in ids {
        match table.resolve(lineage, 0, *i) {
            Resolution::Exact(e) | Resolution::Changed(e) => {
                cells.lookups.extend(lookup_cell(&firsts, *i));
                cells.id_pages.insert(e.index() / IDS_PER_PAGE);
            }
            Resolution::Successor(live) => {
                cells.lookups.extend(lookup_cell(&firsts, *i));
                cells.lookups.extend(lookup_cell(&firsts, live));
            }
            Resolution::Gone => cells.lookups.extend(lookup_cell(&firsts, *i)),
            _ => {}
        }
    }
    cells
}

fn kinds(answers: &[Resolution]) -> [bool; 5] {
    let has = |f: fn(&Resolution) -> bool| answers.iter().any(f);
    [
        has(|r| matches!(r, Resolution::Exact(_))),
        has(|r| matches!(r, Resolution::Changed(_))),
        has(|r| matches!(r, Resolution::Successor(_))),
        has(|r| matches!(r, Resolution::Gone)),
        has(|r| matches!(r, Resolution::Unknown)),
    ]
}

#[test]
fn issue_547_a_hundred_ids_resolve_like_the_sync_reader_and_the_table_with_every_kind_present() {
    let (bytes, table) = big();
    let lineage = table.header.lineage;
    assert_eq!(table.header.flags & 3, 3);
    let ids = hundred();
    assert_eq!(ids.len(), 100);
    let r = open_async(bytes.clone());
    let got =
        block_on(r.identity_resolutions(&lineage, 0, &ids)).unwrap().expect("the file has lookup pages");
    let sync = open_sync(bytes.clone());
    for (i, answer) in ids.iter().zip(&got) {
        assert_eq!(*answer, table.resolve(&lineage, 0, *i), "id {}", i.get());
        assert_eq!(Some(*answer), sync.identity_resolution(&lineage, 0, *i).unwrap(), "id {}", i.get());
        assert_eq!(
            Some(*answer),
            block_on(r.identity_resolution(&lineage, 0, *i)).unwrap(),
            "id {}",
            i.get()
        );
    }
    assert_eq!(kinds(&got), [true; 5]);
}

#[test]
fn issue_547_the_requests_and_bytes_are_the_header_the_index_and_the_pages_the_ids_sit_on() {
    let (bytes, table) = big();
    let lineage = table.header.lineage;
    let ids = hundred();
    let r = open_async(bytes.clone());
    let opened = r.stats();
    block_on(r.identity_resolutions(&lineage, 0, &ids)).unwrap().unwrap();
    let after = r.stats();
    let cells = cells_touched(table, &lineage, &ids);
    assert_eq!((cells.lookups.len(), cells.id_pages.len()), (3, 3));
    let entries = Art::new(bytes.to_vec()).entries;
    let stored = |e: &pvec_container::directory::BlockEntry| u64::from(e.stored_length);
    let wanted: Vec<_> = entries
        .iter()
        .filter(|e| match e.kind {
            IDENTITY_HEADER | INDEX => true,
            LOOKUP_PAGE => cells.lookups.contains(&e.cell),
            IDS_PAGE => cells.id_pages.contains(&e.cell),
            _ => false,
        })
        .collect();
    assert_eq!(after.requests - opened.requests, 2 + 3 + 3);
    assert_eq!(after.bytes - opened.bytes, wanted.iter().map(|e| stored(e)).sum::<u64>());
    for e in entries.iter().filter(|e| e.kind == IDS_PAGE || e.kind == LOOKUP_PAGE) {
        let inside = wanted.iter().any(|w| w.offset == e.offset);
        assert_eq!(r.source().touched(e.offset, stored(e)), inside, "kind {} cell {}", e.kind, e.cell);
    }
}

#[test]
fn issue_547_the_accountant_peak_above_the_cache_bounds_the_in_flight_transfer_by_two_pages_and_the_output() {
    let (bytes, table) = big();
    let lineage = table.header.lineage;
    let r = open_async(bytes.clone());
    let baseline = r.accountant().peak();
    let got = block_on(r.identity_resolutions(&lineage, 0, &hundred())).unwrap().unwrap();
    let cached = r.stats().decoded_bytes;
    let room = 2 * 16 * u64::from(IDS_PER_PAGE) + (got.len() * std::mem::size_of::<Resolution>()) as u64;
    let peak = r.accountant().peak();
    assert!(peak >= baseline + cached);
    assert!(peak - baseline - cached <= room);
    let table_reservation = u64::from(N) * 16;
    assert!(r.accountant().peak() < baseline + table_reservation);
}

#[test]
fn issue_547_a_seen_revision_that_has_caught_up_makes_every_live_id_exact() {
    let (bytes, table) = big();
    let lineage = table.header.lineage;
    let ordinal = table.header.ordinal;
    let live: Vec<StableId> = hundred()
        .into_iter()
        .filter(|i| matches!(table.resolve(&lineage, 0, *i), Resolution::Exact(_) | Resolution::Changed(_)))
        .collect();
    let r = open_async(bytes.clone());
    let got = block_on(r.identity_resolutions(&lineage, ordinal, &live)).unwrap().unwrap();
    assert!(got.iter().all(|a| matches!(a, Resolution::Exact(_))));
}

#[test]
fn issue_547_another_lineage_is_unknown_without_a_single_request() {
    let (bytes, _) = big();
    let r = open_async(bytes.clone());
    let opened = r.stats().requests;
    let other = [0xEE; 16];
    let got = block_on(r.identity_resolutions(&other, 0, &hundred())).unwrap();
    assert_eq!(got.map(|v| v.iter().all(|a| *a == Resolution::Unknown)), Some(true));
    assert_eq!(block_on(r.identity_resolution(&other, 0, id(3))).unwrap(), Some(Resolution::Unknown));
    assert_eq!(r.stats().requests - opened, 1, "the header, once, and nothing else");
}

#[test]
fn issue_547_identity_and_identity_entities_equal_the_sync_calls() {
    let (bytes, table) = big();
    let (r, sync) = (open_async(bytes.clone()), open_sync(bytes.clone()));
    assert_eq!(block_on(r.identity()).unwrap(), sync.identity().unwrap());
    assert_eq!(block_on(r.identity()).unwrap().unwrap(), table.header);
    let mut asked = hundred();
    asked.push(id(u64::from(N) + 7));
    let got = block_on(r.identity_entities(&asked)).unwrap();
    assert_eq!(got, sync.identity_entities(&asked).unwrap());
    assert_eq!(got.unwrap().iter().filter(|e| e.is_none()).count(), 5);
    assert_eq!(block_on(r.identity_entities(&[])).unwrap(), Some(Vec::new()));
}

#[test]
fn issue_547_none_means_what_it_means_on_the_sync_reader() {
    let plain: Arc<[u8]> = Arc::from(artifact(10, None));
    let first_table = carry(1, b"big", None, &keyed(&[b"a".to_vec(), b"b".to_vec()], &[])).unwrap().0;
    let first: Arc<[u8]> = Arc::from(artifact(2, Some(&first_table)));
    let lineage = [0; 16];
    for (bytes, resolution) in [(plain, Some(vec![Resolution::Unknown])), (first.clone(), None)] {
        let (r, sync) = (open_async(bytes.clone()), open_sync(bytes));
        assert_eq!(block_on(r.identity()).unwrap(), sync.identity().unwrap());
        assert_eq!(
            block_on(r.identity_entities(&[id(0)])).unwrap(),
            sync.identity_entities(&[id(0)]).unwrap()
        );
        let l = if resolution.is_some() { lineage } else { first_table.header.lineage };
        let single = block_on(r.identity_resolution(&l, 0, id(0))).unwrap();
        assert_eq!(single, sync.identity_resolution(&l, 0, id(0)).unwrap());
        assert_eq!(block_on(r.identity_resolutions(&l, 0, &[id(0)])).unwrap(), resolution);
    }
}

#[test]
fn issue_547_a_reader_that_skipped_the_identity_blocks_at_open_answers_none_and_reads_nothing() {
    let (bytes, table) = big();
    let lineage = table.header.lineage;
    let r = open_async_without_identity(bytes.clone());
    assert!(r.partial_open().is_some());
    let opened = r.stats().requests;
    assert_eq!(block_on(r.identity()).unwrap(), None);
    assert_eq!(block_on(r.identity_entities(&[id(3)])).unwrap(), None);
    assert_eq!(block_on(r.identity_stable_ids(&[pvec_entity::EntityId::new(3).unwrap()])).unwrap(), None);
    assert_eq!(block_on(r.identity_resolution(&lineage, 0, id(3))).unwrap(), Some(Resolution::Unknown));
    assert_eq!(block_on(r.identity_resolutions(&lineage, 0, &[id(3), id(4)])).unwrap().unwrap().len(), 2);
    assert_eq!(r.stats().requests, opened);
}
