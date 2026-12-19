#![allow(missing_docs)]
mod support;

use pvec_container::identity::{IdentityTable, Keyed, Previous, Resolution, carry, prove_successors};
use pvec_container::integrity::Integrity;
use pvec_container::limits::Limits;
use pvec_container::negotiate::ReaderCapabilities;
use pvec_container::reader::{AsyncContainerReader, ContainerReader, ReadError, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_entity::StableId;
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};
use support::art::{Art, rebuild};
use support::fixtures::mixed;

fn id(i: u64) -> StableId {
    StableId::new(i)
}

fn ids(v: &[u64]) -> Vec<StableId> {
    v.iter().copied().map(id).collect()
}

struct Revs {
    first: IdentityTable,
    first_map: Vec<u8>,
    second: IdentityTable,
    second_map: Vec<u8>,
}

fn revs() -> Revs {
    let k0: Vec<Vec<u8>> = (0..142).map(|i| format!("h{i}").into_bytes()).collect();
    let e0: Vec<Keyed<'_>> = k0.iter().map(|k| Keyed { key: k, digest: 1 }).collect();
    let (first, first_map) = carry(5, b"plan", None, &e0).unwrap();
    let mut k1: Vec<Vec<u8>> =
        k0.iter().filter(|k| k.as_slice() != b"h3" && k.as_slice() != b"h9").cloned().collect();
    k1.push(b"n3".to_vec());
    k1.push(b"n9".to_vec());
    let e1: Vec<Keyed<'_>> = k1.iter().map(|k| Keyed { key: k, digest: 1 }).collect();
    let (second, second_map) = carry(
        5,
        b"",
        Some(Previous { header: &first.header, artifact_digest: [9; 32], map: &first_map }),
        &e1,
    )
    .unwrap();
    Revs { first, first_map, second, second_map }
}

fn written(t: &IdentityTable) -> Vec<u8> {
    let mut w = mixed().load(&[]).unwrap();
    w.identity(t.clone()).unwrap();
    w.finish().unwrap()
}

fn config() -> ReaderConfig {
    let mut built = ReaderConfig::default();
    built.capabilities = ReaderCapabilities::v1();
    built.limits = Limits::DEFAULT;
    built
}

fn open(bytes: Vec<u8>) -> ContainerReader<MemorySource<Vec<u8>>> {
    ContainerReader::open(MemorySource::new(bytes), config()).expect("the file opens")
}

fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = pin!(f);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

fn kinds(a: &Art, kind: u16) -> usize {
    a.entries.iter().filter(|e| e.kind == kind).count()
}

#[test]
fn issue_542_a_second_revision_carries_its_weak_list_through_the_index_and_back() {
    let t = revs().second.with_weak(ids(&[1, 142])).unwrap();
    assert_eq!(t.weak(), ids(&[1, 142]).as_slice());
    assert_eq!(t.header.flags & 5, 5, "the lookup pages and the weak list are announced");
    let r = open(written(&t));
    assert_eq!(r.identity().unwrap().unwrap().flags & 5, 5);
    let read = r.identity_table().unwrap().unwrap();
    assert_eq!(read, t);
    assert_eq!(read.weak(), ids(&[1, 142]).as_slice());
    assert_eq!(r.identity_weak().unwrap(), Some(ids(&[1, 142])));
}

#[test]
fn issue_542_a_first_revision_with_weak_ids_writes_the_lookup_pages_and_the_index() {
    let t = revs().first.with_weak(ids(&[0, 141])).unwrap();
    assert_eq!(t.header.flags & 5, 5);
    let a = Art::new(written(&t));
    assert_eq!(kinds(&a, 14), 0, "a first revision still has no id page");
    assert_eq!(kinds(&a, 15), 1);
    assert_eq!(kinds(&a, 16), 1);
    let r = open(a.bytes);
    assert_eq!(r.identity_table().unwrap().unwrap(), t);
    assert_eq!(r.identity_weak().unwrap(), Some(ids(&[0, 141])));
    let lineage = t.header.lineage;
    assert!(matches!(t.resolve(&lineage, 0, id(7)), Resolution::Exact(_)));
    assert_eq!(r.identity_resolution(&lineage, 0, id(7)).unwrap(), None);
}

#[test]
fn issue_542_a_first_revision_without_weak_ids_is_still_a_header_alone() {
    let a = Art::new(written(&revs().first));
    assert_eq!((kinds(&a, 13), kinds(&a, 14), kinds(&a, 15), kinds(&a, 16)), (1, 0, 0, 0));
    assert_eq!(open(a.bytes).identity_weak().unwrap(), Some(Vec::new()));
}

#[test]
fn issue_542_a_file_with_no_weak_list_or_no_identity_answers_empty_or_none() {
    let plain = open(written(&revs().second));
    assert_eq!(plain.identity_weak().unwrap(), Some(Vec::new()));
    let none = open(mixed().load(&[]).unwrap().finish().unwrap());
    assert_eq!(none.identity_weak().unwrap(), None);
}

#[test]
fn issue_542_a_table_refuses_a_weak_list_that_is_unordered_repeated_or_not_live() {
    let live = || revs().second;
    let refused = |v: &[u64]| live().with_weak(ids(v)).unwrap_err().rule();
    assert_eq!(refused(&[5, 1]), "IDENT-13", "not ascending");
    assert_eq!(refused(&[1, 1]), "IDENT-13", "repeated");
    assert_eq!(refused(&[3]), "IDENT-13", "3 is retired");
    assert_eq!(refused(&[500]), "IDENT-13", "500 was never allocated");
    assert_eq!(revs().first.with_weak(ids(&[142])).unwrap_err().rule(), "IDENT-13", "no such entity");
    assert_eq!(live().with_weak(Vec::new()).unwrap().header.flags & 4, 0, "an empty list announces nothing");
}

#[test]
fn issue_542_weak_ids_and_successors_share_the_index_block() {
    let r = revs();
    let records = prove_successors(&r.first_map, &r.second_map, &[(b"h3", b"n3")]).unwrap();
    let t = r.second.with_successors(records).unwrap().with_weak(ids(&[2, 142])).unwrap();
    assert_eq!(t.header.flags & 7, 7);
    let reader = open(written(&t));
    let read = reader.identity_table().unwrap().unwrap();
    assert_eq!(read, t);
    let lineage = t.header.lineage;
    assert_eq!(read.resolve(&lineage, 0, id(3)), Resolution::Successor(id(142)));
    assert_eq!(read.weak(), ids(&[2, 142]).as_slice());
    assert_eq!(reader.identity_weak().unwrap(), Some(ids(&[2, 142])));
}

fn with_index(t: &IdentityTable, tail: &[u8]) -> Vec<u8> {
    let base = Art::new(written(t));
    let mut index = 0u64.to_le_bytes().to_vec();
    index.extend_from_slice(tail);
    rebuild(&base, Integrity::Full, |_, all| {
        for b in all.iter_mut().filter(|b| b.kind == 16) {
            b.codec = 0;
            b.uncompressed_length = index.len() as u32;
            b.stored = index.clone();
        }
    })
    .bytes
}

fn tail(weak: &[u64]) -> Vec<u8> {
    let mut b = 0u32.to_le_bytes().to_vec();
    b.extend_from_slice(&(weak.len() as u32).to_le_bytes());
    b.extend(weak.iter().flat_map(|w| w.to_le_bytes()));
    b
}

#[test]
fn issue_542_a_reader_refuses_a_weak_list_that_breaks_the_rule_and_keeps_the_header() {
    let t = revs().second.with_weak(ids(&[1])).unwrap();
    assert_eq!(open(with_index(&t, &tail(&[1, 2]))).identity_weak().unwrap(), Some(ids(&[1, 2])));
    let bad: Vec<(&str, Vec<u8>, &str)> = vec![
        ("not ascending", tail(&[2, 1]), "IDENT-09"),
        ("repeated", tail(&[2, 2]), "IDENT-09"),
        ("a retired id", tail(&[3]), "IDENT-13"),
        ("an id never allocated", tail(&[900]), "IDENT-13"),
        (
            "a cut list",
            [0u32.to_le_bytes().to_vec(), 2u32.to_le_bytes().to_vec(), vec![0; 8]].concat(),
            "IDENT-09",
        ),
    ];
    for (name, tail, rule) in bad {
        let r = open(with_index(&t, &tail));
        for answer in [r.identity_table().map(|_| ()), r.identity_weak().map(|_| ())] {
            match answer {
                Err(ReadError::Identity(e)) => assert_eq!(e.rule(), rule, "{name}"),
                other => panic!("{name}: {other:?}"),
            }
        }
        r.identity().expect("the header still reads");
    }
}

#[test]
fn issue_542_a_weak_list_in_an_index_whose_flag_is_clear_is_ident_13() {
    let mut t = revs().second;
    t.header.flags = 1;
    let r = open(with_index(&t, &tail(&[1])));
    match r.identity_weak() {
        Err(ReadError::Identity(e)) => assert_eq!(e.rule(), "IDENT-13"),
        other => panic!("{other:?}"),
    }
    assert_eq!(open(with_index(&t, &tail(&[]))).identity_weak().unwrap(), Some(Vec::new()));
}

#[test]
fn issue_542_the_async_reader_answers_the_weak_list_the_sync_reader_does() {
    let t = revs().second.with_weak(ids(&[1, 142])).unwrap();
    let bytes = written(&t);
    let reader = block_on(AsyncContainerReader::open(MemorySource::new(bytes), config())).unwrap();
    assert_eq!(block_on(reader.identity_weak()).unwrap(), Some(ids(&[1, 142])));
}

#[test]
fn issue_542_a_header_that_announces_a_weak_list_with_no_index_is_ident_10() {
    let mut t = revs().second;
    t.header.flags = 4;
    let bytes = written(&t);
    let r = open(bytes.clone());
    let table = r.identity_table();
    assert!(matches!(&table, Err(ReadError::Identity(e)) if e.rule() == "IDENT-10"), "{table:?}");
    let sync = r.identity_weak();
    assert!(matches!(&sync, Err(ReadError::Identity(e)) if e.rule() == "IDENT-10"), "{sync:?}");
    let reader = block_on(AsyncContainerReader::open(MemorySource::new(bytes), config())).unwrap();
    let asynced = block_on(reader.identity_weak());
    assert!(matches!(&asynced, Err(ReadError::Identity(e)) if e.rule() == "IDENT-10"), "{asynced:?}");
}

#[test]
fn issue_542_naming_weak_ids_and_then_none_leaves_the_artifact_as_it_was() {
    for plain in [revs().first, revs().second] {
        let cleared = plain.clone().with_weak(ids(&[1])).unwrap().with_weak(Vec::new()).unwrap();
        assert_eq!(cleared.header.flags, plain.header.flags);
        assert_eq!(written(&cleared), written(&plain));
    }
}

#[test]
fn issue_542_clearing_the_weak_list_keeps_the_bits_successors_need() {
    let r = revs();
    let records = prove_successors(&r.first_map, &r.second_map, &[(b"h3", b"n3")]).unwrap();
    let t = r
        .second
        .with_successors(records)
        .unwrap()
        .with_weak(ids(&[1]))
        .unwrap()
        .with_weak(Vec::new())
        .unwrap();
    assert_eq!(t.header.flags & 7, 3);
    assert_eq!(open(written(&t)).identity_table().unwrap().unwrap(), t);
}

#[test]
fn issue_542_a_first_revision_header_with_bit_0_set_by_hand_gets_the_lookup_pages_and_the_index() {
    let mut t = revs().first;
    t.header.flags |= 1;
    let a = Art::new(written(&t));
    assert_eq!((kinds(&a, 13), kinds(&a, 14), kinds(&a, 15), kinds(&a, 16)), (1, 0, 1, 1));
    assert_eq!(open(a.bytes).identity_weak().unwrap(), Some(Vec::new()));
}
