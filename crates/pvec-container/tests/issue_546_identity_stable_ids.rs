#![allow(missing_docs)]
mod support;

use pvec_container::identity::{IDS_PER_PAGE, IdentityTable, Keyed, Previous, carry};
use pvec_container::limits::Limits;
use pvec_container::negotiate::ReaderCapabilities;
use pvec_container::reader::{AsyncContainerReader, ContainerReader, ReadError, ReaderConfig};
use pvec_container::source::{MemorySource, Recording};
use pvec_container::writer::ContainerWriter;
use pvec_entity::{EntityId, StableId};
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use support::art::{self, SEALED};

const N: u32 = IDS_PER_PAGE * 2 + 5;

type Answers = Vec<Option<(StableId, u32)>>;

fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = pin!(f);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

fn second(page_encoding: u16) -> IdentityTable {
    let ks: Vec<Vec<u8>> = (0..N).map(|i| format!("h{i}").into_bytes()).collect();
    let first_keys: Vec<Keyed<'_>> = ks.iter().map(|k| Keyed { key: k, digest: 0 }).collect();
    let first = carry(1, b"big", None, &first_keys).unwrap();
    let changed: Vec<Keyed<'_>> =
        ks.iter().enumerate().rev().map(|(i, k)| Keyed { key: k, digest: u64::from(i % 3 == 0) }).collect();
    let (mut t, _) = carry(
        1,
        b"",
        Some(Previous { header: &first.0.header, artifact_digest: [1; 32], map: &first.1 }),
        &changed,
    )
    .unwrap();
    t.header.page_encoding = page_encoding;
    t
}

fn first_revision() -> IdentityTable {
    let ks: Vec<Vec<u8>> = (0..N).map(|i| format!("h{i}").into_bytes()).collect();
    let keys: Vec<Keyed<'_>> = ks.iter().map(|k| Keyed { key: k, digest: 0 }).collect();
    carry(1, b"big", None, &keys).unwrap().0
}

fn artifact(t: Option<&IdentityTable>) -> Vec<u8> {
    let mut w = ContainerWriter::with_options(support::config(&[], None), SEALED);
    for i in 0..N {
        let f = f64::from(i % 1000);
        w.push_line(art::unit_meta(i, 0), [f, 0.0], [f + 1.0, 2.0]).unwrap();
    }
    if let Some(t) = t {
        w.identity(t.clone()).unwrap();
    }
    w.finish().unwrap()
}

fn config() -> ReaderConfig {
    let mut built = ReaderConfig::default();
    built.capabilities = ReaderCapabilities::v1();
    built.limits = Limits::DEFAULT;
    built
}

fn open(bytes: Vec<u8>) -> ContainerReader<Recording<MemorySource<Vec<u8>>>> {
    ContainerReader::open(Recording::new(MemorySource::new(bytes)), config()).expect("the file opens")
}

fn open_async(bytes: Vec<u8>) -> AsyncContainerReader<Recording<MemorySource<Arc<[u8]>>>> {
    let source = Recording::new(MemorySource::new(Arc::<[u8]>::from(bytes)));
    block_on(AsyncContainerReader::open(source, config())).expect("the file opens")
}

fn entity(i: u32) -> EntityId {
    EntityId::new(i).unwrap()
}

fn spread() -> Vec<EntityId> {
    let mut v: Vec<EntityId> = (0..50).map(|i| entity(i * 600)).collect();
    v.extend((0..50).map(|i| entity(IDS_PER_PAGE + i * 600)));
    v
}

fn from_table(t: &IdentityTable, asked: &[EntityId]) -> Answers {
    asked.iter().map(|e| Some((t.stable_id(*e)?, t.changed_at(*e)?))).collect()
}

fn id_pages(r: &ContainerReader<Recording<MemorySource<Vec<u8>>>>) -> Vec<(u64, u32)> {
    r.entries().iter().filter(|e| e.kind == 14).map(|e| (e.offset, e.stored_length)).collect()
}

#[test]
fn issue_546_hundred_entities_over_two_pages_equal_the_table_in_both_encodings() {
    for encoding in [0, 1] {
        let t = second(encoding);
        let r = open(artifact(Some(&t)));
        let asked = spread();
        let got = r.identity_stable_ids(&asked).unwrap().expect("the file has identity");
        assert_eq!(got, from_table(&r.identity_table().unwrap().unwrap(), &asked), "encoding {encoding}");
        assert!(got.iter().all(Option::is_some));
        assert!(got.iter().any(|a| a.unwrap().1 == 1), "some entity changed at revision 1");
    }
}

#[test]
fn issue_546_two_pages_cost_two_requests_and_their_stored_bytes_after_the_header() {
    let r = open(artifact(Some(&second(0))));
    r.identity().unwrap();
    let before = r.stats();
    let recorded = r.stats().requests;
    let got = r.identity_stable_ids(&spread()).unwrap().unwrap();
    assert_eq!(got.len(), 100);
    let after = r.stats();
    let pages = id_pages(&r);
    let stored: u64 = pages[..2].iter().map(|p| u64::from(p.1)).sum();
    assert_eq!(after.requests - recorded, 2);
    assert_eq!(after.cache_misses - before.cache_misses, 2);
    assert_eq!(after.bytes - before.bytes, stored);
}

#[test]
fn issue_546_the_accountant_never_sees_the_table_reservation() {
    let bytes = artifact(Some(&second(0)));
    let lean = open(bytes.clone());
    lean.identity_stable_ids(&spread()).unwrap().unwrap();
    let full = open(bytes);
    full.identity_table().unwrap().unwrap();
    assert!(lean.accountant().peak() + u64::from(N) * 16 <= full.accountant().peak());
}

#[test]
fn issue_546_the_first_revision_answers_the_entity_index_and_reads_no_id_page() {
    let r = open(artifact(Some(&first_revision())));
    r.identity().unwrap();
    let before = r.stats().requests;
    let asked = [entity(0), entity(7), entity(N - 1)];
    let got = r.identity_stable_ids(&asked).unwrap().unwrap();
    assert_eq!(
        got,
        vec![
            Some((StableId::new(0), 0)),
            Some((StableId::new(7), 0)),
            Some((StableId::new(u64::from(N) - 1), 0))
        ]
    );
    assert_eq!(r.stats().requests, before);
    assert!(id_pages(&r).is_empty());
}

#[test]
fn issue_546_an_entity_past_the_count_is_none_and_costs_no_page() {
    let r = open(artifact(Some(&second(0))));
    r.identity().unwrap();
    let before = r.stats().requests;
    let got = r.identity_stable_ids(&[entity(N), entity(N + 1000)]).unwrap().unwrap();
    assert_eq!(got, vec![None, None]);
    assert_eq!(r.stats().requests, before);
    let mixed_ask = r.identity_stable_ids(&[entity(N), entity(5)]).unwrap().unwrap();
    assert_eq!(mixed_ask[0], None);
    assert!(mixed_ask[1].is_some());
}

#[test]
fn issue_546_no_entities_read_nothing_and_repeated_entities_answer_each_slot() {
    let r = open(artifact(Some(&second(0))));
    r.identity().unwrap();
    let before = r.stats().requests;
    assert_eq!(r.identity_stable_ids(&[]).unwrap(), Some(Vec::new()));
    assert_eq!(r.stats().requests, before);
    let twice = r.identity_stable_ids(&[entity(9), entity(9)]).unwrap().unwrap();
    assert_eq!(twice[0], twice[1]);
    assert!(twice[0].is_some());
}

#[test]
fn issue_546_a_file_without_identity_answers_none() {
    let r = open(artifact(None));
    assert_eq!(r.identity_stable_ids(&[entity(1)]).unwrap(), None);
}

#[test]
fn issue_546_the_async_reader_gives_the_same_answers_requests_and_bytes() {
    for encoding in [0, 1] {
        let bytes = artifact(Some(&second(encoding)));
        let sync = open(bytes.clone());
        let async_reader = open_async(bytes);
        let (sync_before, async_before) = (sync.stats(), async_reader.stats());
        let asked = spread();
        let want = sync.identity_stable_ids(&asked).unwrap();
        let got = block_on(async_reader.identity_stable_ids(&asked)).unwrap();
        assert!(want.is_some());
        assert_eq!(got, want, "encoding {encoding}");
        let (sync_after, async_after) = (sync.stats(), async_reader.stats());
        assert_eq!(async_after.requests - async_before.requests, 3, "the header and two pages");
        assert_eq!(
            (async_after.requests - async_before.requests, async_after.bytes - async_before.bytes),
            (sync_after.requests - sync_before.requests, sync_after.bytes - sync_before.bytes)
        );
    }
}

#[test]
fn issue_546_the_async_reader_answers_none_for_a_file_without_identity_and_the_index_for_the_first_revision()
{
    let none = open_async(artifact(None));
    assert_eq!(block_on(none.identity_stable_ids(&[entity(1)])).unwrap(), None);
    let first = open_async(artifact(Some(&first_revision())));
    let got = block_on(first.identity_stable_ids(&[entity(3), entity(N)])).unwrap().unwrap();
    assert_eq!(got, vec![Some((StableId::new(3), 0)), None]);
}

fn contradicting_first_revisions() -> Vec<IdentityTable> {
    let mut low_next_id = first_revision();
    low_next_id.header.next_id = u64::from(N) - 1;
    let mut parent_set = first_revision();
    parent_set.header.parent = [7; 32];
    vec![low_next_id, parent_set]
}

#[test]
fn issue_546_an_ordinal_zero_header_that_contradicts_the_file_is_refused_like_the_table_and_reads_no_page() {
    for t in contradicting_first_revisions() {
        let r = open(artifact(Some(&t)));
        let table_rule = match r.identity_table() {
            Err(ReadError::Identity(e)) => e.rule(),
            other => panic!("{other:?}"),
        };
        assert_eq!(table_rule, "IDENT-01");
        let before = r.stats().requests;
        match r.identity_stable_ids(&[entity(3)]) {
            Err(ReadError::Identity(e)) => assert_eq!(e.rule(), "IDENT-01"),
            other => panic!("{other:?}"),
        }
        assert_eq!(r.stats().requests, before);
        let async_reader = open_async(artifact(Some(&t)));
        match block_on(async_reader.identity_stable_ids(&[entity(3)])) {
            Err(ReadError::Identity(e)) => assert_eq!(e.rule(), "IDENT-01"),
            other => panic!("{other:?}"),
        }
    }
}
