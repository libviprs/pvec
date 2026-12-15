#![allow(missing_docs)]
mod support;

use pvec_capabilities::{CapabilityId, Declared, Requirement, Version};
use pvec_container::identity::{IDS_PER_PAGE, IdentityTable, Keyed, Previous, carry, encode_header};
use pvec_container::integrity::Integrity;
use pvec_container::limits::Limits;
use pvec_container::negotiate::ReaderCapabilities;
use pvec_container::reader::{ContainerReader, ReadError, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::writer::{ContainerWriter, RawBlock};
use pvec_entity::{EntityId, StableId};
use support::art::{self, Art, SEALED, rebuild};
use support::fixtures::mixed;

const N: u32 = IDS_PER_PAGE * 2 + 5;

fn reversed_second(n: u32, flags: u32) -> IdentityTable {
    let ks: Vec<Vec<u8>> = (0..n).map(|i| format!("h{i}").into_bytes()).collect();
    let e: Vec<Keyed<'_>> = ks.iter().map(|k| Keyed { key: k, digest: 0 }).collect();
    let first = carry(1, b"big", None, &e).unwrap();
    let rev: Vec<Keyed<'_>> = e.iter().rev().copied().collect();
    let (mut t, _) = carry(
        1,
        b"",
        Some(Previous { header: &first.0.header, artifact_digest: [1; 32], map: &first.1 }),
        &rev,
    )
    .unwrap();
    t.header.flags = flags;
    t
}

fn big(t: &IdentityTable) -> Vec<u8> {
    let mut w = ContainerWriter::with_options(support::config(&[], None), SEALED);
    for i in 0..N {
        let f = f64::from(i % 1000);
        w.push_line(art::unit_meta(i, 0), [f, 0.0], [f + 1.0, 2.0]).unwrap();
    }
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

fn id(i: u64) -> StableId {
    StableId::new(i)
}

fn entity(i: u32) -> EntityId {
    EntityId::new(i).unwrap()
}

#[test]
fn issue_426_a_table_with_the_lookup_flag_writes_one_kind_15_page_per_32768_ids_and_one_kind_16_block() {
    let t = reversed_second(N, 1);
    let a = Art::new(big(&t));
    let pages: Vec<_> =
        a.entries.iter().filter(|e| e.kind == 15).map(|e| (e.cell, e.count, e.capability)).collect();
    assert_eq!(pages, [(0, IDS_PER_PAGE, 30), (1, IDS_PER_PAGE, 30), (2, 5, 30)]);
    let index: Vec<_> = a.entries.iter().filter(|e| e.kind == 16).collect();
    assert_eq!(index.len(), 1);
    assert_eq!(
        (index[0].cell, index[0].count, index[0].capability, index[0].subtype, index[0].flags),
        (0, 1, 30, 0, 0)
    );
    let r = open(a.bytes);
    assert_eq!(r.identity().unwrap().unwrap().flags & 1, 1);
    assert_eq!(r.identity_table().unwrap().unwrap(), t, "the table still reads from the id pages");
}

#[test]
fn issue_426_with_the_flag_off_the_artifact_is_what_it_was_and_no_payload_block_moves() {
    let off = Art::new(big(&reversed_second(N, 0)));
    assert!(off.entries.iter().all(|e| e.kind != 15 && e.kind != 16));
    let on = Art::new(big(&reversed_second(N, 1)));
    let payload = |a: &Art| -> Vec<_> {
        a.entries.iter().filter(|e| e.kind < 13).map(|e| (e.kind, e.cell, e.count, e.stored_length)).collect()
    };
    assert_eq!(payload(&off), payload(&on), "every payload block is the same with lookup pages on and off");
}

#[test]
fn issue_426_the_lookup_answers_every_id_the_table_answers() {
    let t = reversed_second(N, 1);
    let r = open(big(&t));
    let ids: Vec<StableId> = [0u64, 1, 32_767, 32_768, 65_535, 65_536, 65_540].map(id).to_vec();
    let got = r.identity_entities(&ids).unwrap().expect("the lookup is present");
    let want: Vec<Option<EntityId>> = ids.iter().map(|i| Some(entity(N - 1 - i.get() as u32))).collect();
    assert_eq!(got, want);
    for (i, g) in ids.iter().zip(&got) {
        let lineage = t.header.lineage;
        let expected = t.resolve(&lineage, 0, *i);
        assert!(
            matches!(expected, pvec_container::identity::Resolution::Exact(e) | pvec_container::identity::Resolution::Changed(e) if Some(e) == *g)
        );
    }
}

#[test]
fn issue_426_an_id_no_entity_holds_answers_none_and_costs_no_extra_page() {
    let t = reversed_second(N, 1);
    let r = open(big(&t));
    let got = r.identity_entities(&[id(u64::from(N)), id(u64::MAX)]).unwrap().unwrap();
    assert_eq!(got, [None, None]);
}

#[test]
fn issue_426_resolving_r_ids_reads_the_index_and_at_most_r_pages() {
    let t = reversed_second(N, 1);
    let bytes = big(&t);
    let reads = |ids: &[u64]| {
        let r = open(bytes.clone());
        let before = r.stats().cache_misses;
        let ids: Vec<StableId> = ids.iter().copied().map(id).collect();
        r.identity_entities(&ids).unwrap().unwrap();
        r.stats().cache_misses - before
    };
    assert_eq!(reads(&[7]), 2, "the index and one page");
    assert_eq!(reads(&[7, 8, 9, 30_000]), 2, "four ids in one page: the index and that page");
    assert_eq!(reads(&[7, 40_000]), 3, "two pages");
    assert_eq!(reads(&[7, 40_000, 65_538]), 4, "three pages, all of them");
    assert_eq!(reads(&[]), 0, "no ids, no read");
}

#[test]
fn issue_426_an_artifact_with_no_lookup_answers_none_and_reads_nothing() {
    let r = open(big(&reversed_second(N, 0)));
    let before = r.stats().cache_misses;
    assert_eq!(r.identity_entities(&[id(1)]).unwrap(), None);
    assert_eq!(r.stats().cache_misses, before);
}

fn crafted(t: &IdentityTable, extra: Vec<RawBlock>) -> Art {
    let base = art::from_input_with(&mixed(), SEALED);
    let header = RawBlock {
        kind: 13,
        subtype: 0,
        cell: 0,
        count: 1,
        bounds: None,
        flags: 0,
        codec: 0,
        capability: 30,
        uncompressed_length: 128,
        stored: encode_header(&t.header),
    };
    rebuild(&base, Integrity::Full, |m, all| {
        m.capabilities.push(Declared {
            id: CapabilityId::new(30),
            requirement: Requirement::Optional,
            version: Version::new(1, 0, 0),
        });
        m.capabilities.sort_by_key(|d| d.id);
        all.push(header);
        all.extend(extra);
    })
}

fn blk(kind: u16, cell: u32, count: u32, stored: Vec<u8>) -> RawBlock {
    RawBlock {
        kind,
        subtype: 0,
        cell,
        count,
        bounds: None,
        flags: 0,
        codec: 0,
        capability: 30,
        uncompressed_length: stored.len() as u32,
        stored,
    }
}

fn rows(pairs: &[(u64, u32)]) -> Vec<u8> {
    pairs.iter().flat_map(|(i, e)| i.to_le_bytes().into_iter().chain(e.to_le_bytes())).collect()
}

fn index(firsts: &[u64]) -> Vec<u8> {
    let mut b: Vec<u8> = firsts.iter().flat_map(|f| f.to_le_bytes()).collect();
    b.extend_from_slice(&[0; 8]);
    b
}

fn small() -> IdentityTable {
    let mut t = reversed_second(142, 1);
    t.header.flags = 1;
    t
}

fn good_rows() -> Vec<(u64, u32)> {
    (0..142u64).map(|i| (i, 141 - i as u32)).collect()
}

#[test]
fn issue_426_a_crafted_good_lookup_reads() {
    let t = small();
    let a = crafted(&t, vec![blk(15, 0, 142, rows(&good_rows())), blk(16, 0, 1, index(&[0]))]);
    let r = open(a.bytes);
    assert_eq!(
        r.identity_entities(&[id(0), id(141)]).unwrap().unwrap(),
        [Some(entity(141)), Some(entity(0))]
    );
}

#[test]
fn issue_426_an_index_that_disagrees_with_the_directory_is_refused_for_the_section_only() {
    let t = small();
    let cases: Vec<(&str, Vec<RawBlock>, &str)> = vec![
        (
            "two firsts for one page",
            vec![blk(15, 0, 142, rows(&good_rows())), blk(16, 0, 1, index(&[0, 5]))],
            "IDENT-09",
        ),
        ("a cut index", vec![blk(15, 0, 142, rows(&good_rows())), blk(16, 0, 1, vec![0; 3])], "IDENT-09"),
        (
            "bytes after the end",
            vec![blk(15, 0, 142, rows(&good_rows())), blk(16, 0, 1, [index(&[0]), vec![1]].concat())],
            "IDENT-09",
        ),
        (
            "a first that is not the page's first row",
            vec![blk(15, 0, 142, rows(&good_rows())), blk(16, 0, 1, index(&[3]))],
            "IDENT-03",
        ),
        (
            "a page of the wrong length",
            vec![blk(15, 0, 142, rows(&good_rows()[..100])), blk(16, 0, 1, index(&[0]))],
            "IDENT-03",
        ),
        (
            "rows not ascending",
            vec![blk(15, 0, 2, rows(&[(5, 0), (4, 1)])), blk(16, 0, 1, index(&[5]))],
            "IDENT-03",
        ),
        ("a page with no index", vec![blk(15, 0, 142, rows(&good_rows()))], "IDENT-10"),
        ("an index with no page", vec![blk(16, 0, 1, index(&[]))], "IDENT-03"),
        (
            "an entity past the file's count",
            vec![blk(15, 0, 1, rows(&[(0, 142)])), blk(16, 0, 1, index(&[0]))],
            "IDENT-03",
        ),
    ];
    for (name, blocks, rule) in cases {
        let a = crafted(&t, blocks);
        let r = open(a.bytes);
        match r.identity_entities(&[id(5)]) {
            Err(ReadError::Identity(e)) => assert_eq!(e.rule(), rule, "{name}"),
            other => panic!("{name}: {other:?}"),
        }
        r.identity().expect("the header still reads");
    }
}

#[test]
fn issue_426_every_payload_block_has_the_same_checksum_with_lookup_pages_on_and_off() {
    let sums = |flags: u32| {
        let r = open(big(&reversed_second(N, flags)));
        r.entries()
            .iter()
            .enumerate()
            .filter(|(_, e)| e.kind < 13)
            .map(|(i, e)| (e.kind, e.cell, e.subtype, r.block_checksum(i as u32).unwrap()))
            .collect::<Vec<_>>()
    };
    let off = sums(0);
    assert!(!off.is_empty());
    assert_eq!(sums(1), off);
}
