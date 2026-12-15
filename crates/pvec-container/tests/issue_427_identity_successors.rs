#![allow(missing_docs)]
mod support;

use pvec_container::identity::{IdentityTable, Keyed, Previous, Resolution, carry, prove_successors};
use pvec_container::integrity::Integrity;
use pvec_container::limits::Limits;
use pvec_container::negotiate::ReaderCapabilities;
use pvec_container::reader::{ContainerReader, ReadError, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_entity::StableId;
use support::art::{Art, rebuild};
use support::fixtures::mixed;

fn id(i: u64) -> StableId {
    StableId::new(i)
}

struct Revs {
    first_map: Vec<u8>,
    second: IdentityTable,
    second_map: Vec<u8>,
}

fn revs() -> Revs {
    let k0: Vec<Vec<u8>> = (0..142).map(|i| format!("h{i}").into_bytes()).collect();
    let e0: Vec<Keyed<'_>> = k0.iter().map(|k| Keyed { key: k, digest: 1 }).collect();
    let first = carry(5, b"plan", None, &e0).unwrap();
    let mut k1: Vec<Vec<u8>> =
        k0.iter().filter(|k| k.as_slice() != b"h3" && k.as_slice() != b"h9").cloned().collect();
    k1.push(b"n3".to_vec());
    k1.push(b"n9".to_vec());
    let e1: Vec<Keyed<'_>> = k1.iter().map(|k| Keyed { key: k, digest: 1 }).collect();
    let (second, second_map) = carry(
        5,
        b"",
        Some(Previous { header: &first.0.header, artifact_digest: [9; 32], map: &first.1 }),
        &e1,
    )
    .unwrap();
    Revs { first_map: first.1, second, second_map }
}

fn linked(links: &[(&[u8], &[u8])]) -> IdentityTable {
    let r = revs();
    let records = prove_successors(&r.first_map, &r.second_map, links).unwrap();
    r.second.with_successors(records).unwrap()
}

fn written(t: &IdentityTable) -> Vec<u8> {
    let mut w = mixed().load(&[]).unwrap();
    w.identity(t.clone()).unwrap();
    w.finish().unwrap()
}

fn open(bytes: Vec<u8>) -> ContainerReader<MemorySource<Vec<u8>>> {
    let cfg = {
        let mut built = ReaderConfig::default();
        built.capabilities = ReaderCapabilities::v1();
        built.limits = Limits::DEFAULT;
        built
    };
    ContainerReader::open(MemorySource::new(bytes), cfg).expect("the file opens")
}

#[test]
fn issue_427_a_link_proved_from_keys_makes_the_retired_id_answer_successor() {
    let t = linked(&[(b"h3", b"n3")]);
    let lineage = t.header.lineage;
    assert_eq!(t.resolve(&lineage, 0, id(3)), Resolution::Successor(id(142)));
    assert_eq!(t.resolve(&lineage, 0, id(9)), Resolution::Gone, "no link, no successor");
    assert!(matches!(t.resolve(&lineage, 1, id(142)), Resolution::Exact(_)));
    assert_eq!(t.header.flags & 3, 3, "the lookup and the successors are announced");
}

#[test]
fn issue_427_the_records_travel_in_the_index_block_and_come_back() {
    let t = linked(&[(b"h3", b"n3"), (b"h9", b"n9")]);
    let a = Art::new(written(&t));
    let index: Vec<_> = a.entries.iter().filter(|e| e.kind == 16).collect();
    assert_eq!(index.len(), 1);
    let r = open(a.bytes);
    let read = r.identity_table().unwrap().unwrap();
    assert_eq!(read, t);
    let lineage = read.header.lineage;
    assert_eq!(read.resolve(&lineage, 0, id(9)), Resolution::Successor(id(143)));
    assert_eq!(r.identity().unwrap().unwrap().flags & 2, 2);
}

#[test]
fn issue_427_no_links_leaves_the_artifact_as_the_lookup_alone_wrote_it() {
    let r = revs();
    let mut t = r.second;
    t.header.flags = 1;
    let a = Art::new(written(&t));
    let reader = open(a.bytes);
    assert_eq!(reader.identity().unwrap().unwrap().flags, 1);
    let read = reader.identity_table().unwrap().unwrap();
    let lineage = read.header.lineage;
    assert_eq!(read.resolve(&lineage, 0, id(3)), Resolution::Gone);
}

#[test]
fn issue_427_a_link_the_keys_do_not_prove_is_refused_by_the_producer() {
    let r = revs();
    let refused =
        |links: &[(&[u8], &[u8])]| prove_successors(&r.first_map, &r.second_map, links).unwrap_err().rule();
    assert_eq!(refused(&[(b"h4", b"n3")]), "IDENT-05", "h4 is still there: nothing was retired");
    assert_eq!(refused(&[(b"h3", b"zz")]), "IDENT-05", "the map holds no zz");
    assert_eq!(refused(&[(b"zz", b"n3")]), "IDENT-05", "the previous map holds no zz");
    assert_eq!(refused(&[(b"h3", b"n3"), (b"h3", b"n9")]), "IDENT-05", "one retired id, two successors");
    assert_eq!(
        prove_successors(&r.second_map, &r.first_map, &[(b"h3", b"n3")]).unwrap_err().rule(),
        "IDENT-07",
        "maps given the wrong way round"
    );
}

#[test]
fn issue_427_a_table_refuses_a_record_that_names_a_live_id_or_one_it_does_not_hold() {
    let live = || revs().second;
    assert_eq!(live().with_successors(vec![(id(4), id(142))]).unwrap_err().rule(), "IDENT-05", "4 is live");
    assert_eq!(live().with_successors(vec![(id(3), id(9))]).unwrap_err().rule(), "IDENT-05", "9 is retired");
    assert_eq!(
        live().with_successors(vec![(id(3), id(500))]).unwrap_err().rule(),
        "IDENT-05",
        "500 was never allocated"
    );
    assert_eq!(
        live().with_successors(vec![(id(500), id(142))]).unwrap_err().rule(),
        "IDENT-05",
        "500 was never allocated"
    );
    assert_eq!(
        live().with_successors(vec![(id(9), id(143)), (id(3), id(142))]).unwrap_err().rule(),
        "IDENT-05",
        "not ascending by the retired id"
    );
    assert!(live().with_successors(vec![(id(3), id(142)), (id(9), id(143))]).is_ok());
}

fn with_index(t: &IdentityTable, tail: &[u8]) -> Vec<u8> {
    let base = Art::new(written(t));
    let mut index = 0u64.to_le_bytes().to_vec();
    index.extend_from_slice(tail);
    let art = rebuild(&base, Integrity::Full, |_, all| {
        for b in all.iter_mut().filter(|b| b.kind == 16) {
            b.codec = 0;
            b.uncompressed_length = index.len() as u32;
            b.stored = index.clone();
        }
    });
    art.bytes
}

fn record(retired: u64, live: u64) -> Vec<u8> {
    let mut b = retired.to_le_bytes().to_vec();
    b.extend_from_slice(&live.to_le_bytes());
    b
}

fn tail(records: &[Vec<u8>]) -> Vec<u8> {
    let mut b = (records.len() as u32).to_le_bytes().to_vec();
    b.extend(records.iter().flatten());
    b.extend_from_slice(&0u32.to_le_bytes());
    b
}

#[test]
fn issue_427_a_reader_refuses_a_successor_record_that_breaks_the_rule_and_keeps_the_header() {
    let t = linked(&[(b"h3", b"n3")]);
    let good = with_index(&t, &tail(&[record(3, 142)]));
    assert_eq!(open(good).identity_table().unwrap().unwrap(), t);
    let bad: Vec<(&str, Vec<u8>, &str)> = vec![
        ("a live retired id", tail(&[record(4, 142)]), "IDENT-05"),
        ("a successor that is retired", tail(&[record(3, 9)]), "IDENT-05"),
        ("a successor never allocated", tail(&[record(3, 900)]), "IDENT-05"),
        ("not ascending", tail(&[record(9, 143), record(3, 142)]), "IDENT-09"),
        ("a cut record", [1u32.to_le_bytes().to_vec(), vec![0; 7]].concat(), "IDENT-09"),
    ];
    for (name, tail, rule) in bad {
        let r = open(with_index(&t, &tail));
        match r.identity_table() {
            Err(ReadError::Identity(e)) => assert_eq!(e.rule(), rule, "{name}"),
            other => panic!("{name}: {other:?}"),
        }
        r.identity().expect("the header still reads");
    }
}

#[test]
fn issue_427_lazy_resolution_answers_what_the_whole_table_answers_for_every_id() {
    let t = linked(&[(b"h3", b"n3"), (b"h9", b"n9")]);
    let r = open(written(&t));
    let lineage = t.header.lineage;
    let successors = (0..146)
        .filter(|i| {
            let lazy = r.identity_resolution(&lineage, 0, id(*i)).unwrap();
            assert_eq!(lazy, Some(t.resolve(&lineage, 0, id(*i))), "id {i}");
            matches!(lazy, Some(Resolution::Successor(_)))
        })
        .count();
    assert_eq!(successors, 2);
    assert_eq!(r.identity_resolution(&[0; 16], 0, id(3)).unwrap(), Some(Resolution::Unknown));
}

#[test]
fn issue_427_a_successor_is_answered_from_the_index_and_two_lookup_pages_without_the_id_pages() {
    let t = linked(&[(b"h3", b"n3")]);
    let r = open(written(&t));
    let before = r.stats().cache_misses;
    let answer = r.identity_resolution(&t.header.lineage, 0, id(3)).unwrap();
    assert_eq!(answer, Some(Resolution::Successor(id(142))));
    assert!(r.stats().cache_misses - before <= 4);
}

#[test]
fn issue_427_every_payload_block_has_the_same_checksum_with_successor_records_on_and_off() {
    let sums = |bytes: Vec<u8>| {
        let r = open(bytes);
        r.entries()
            .iter()
            .enumerate()
            .filter(|(_, e)| e.kind < 13)
            .map(|(i, e)| (e.kind, e.cell, e.subtype, r.block_checksum(i as u32).unwrap()))
            .collect::<Vec<_>>()
    };
    let mut plain = revs().second;
    plain.header.flags = 1;
    let off = sums(written(&plain));
    assert!(!off.is_empty());
    assert_eq!(sums(written(&linked(&[(b"h3", b"n3")]))), off);
}
