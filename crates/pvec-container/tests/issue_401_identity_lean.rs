#![allow(missing_docs)]

mod support;

use pvec_container::identity::{IDS_PER_PAGE, IdentityTable, Keyed, Previous, Resolution, carry};
use pvec_container::limits::Limits;
use pvec_container::negotiate::ReaderCapabilities;
use pvec_container::reader::{ContainerReader, ReadError, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::writer::{ContainerWriter, WriterOptions};
use pvec_entity::{EntityId, StableId};
use support::art::{self, SEALED};
use support::fixtures::mixed;

const N: u32 = IDS_PER_PAGE * 2 + 5;

fn keys(n: u32) -> Vec<Vec<u8>> {
    (0..n).map(|i| format!("h{i}").into_bytes()).collect()
}

fn two_revisions(n: u32) -> (IdentityTable, IdentityTable) {
    let ks = keys(n);
    let ds = vec![1u64; n as usize];
    let e: Vec<Keyed<'_>> = ks.iter().zip(&ds).map(|(k, d)| Keyed { key: k, digest: *d }).collect();
    let (first, map) = carry(1, b"lean", None, &e).unwrap();
    let (second, _) =
        carry(1, b"", Some(Previous { header: &first.header, artifact_digest: [7; 32], map: &map }), &e)
            .unwrap();
    (first, second)
}

fn file_of(t: &IdentityTable) -> Vec<u8> {
    let mut w = ContainerWriter::with_options(support::config(&[], None), SEALED);
    for i in 0..t.len() as u32 {
        let f = f64::from(i % 1000);
        w.push_line(art::unit_meta(i, 0), [f, 0.0], [f + 1.0, 2.0]).unwrap();
    }
    w.identity(t.clone()).unwrap();
    w.finish().unwrap()
}

fn open(bytes: Vec<u8>, max_alloc_bytes: u64) -> ContainerReader<MemorySource<Vec<u8>>> {
    let cfg = {
        let mut built = ReaderConfig::default();
        built.capabilities = ReaderCapabilities::v1();
        built.limits = Limits { max_alloc_bytes, ..Limits::DEFAULT };
        built
    };
    ContainerReader::open(MemorySource::new(bytes), cfg).expect("the file opens")
}

#[test]
fn a_first_revision_is_answered_without_a_table_under_any_budget() {
    let (first, _) = two_revisions(N);
    let r = open(file_of(&first), 1_000_000);
    let t = r.identity_table().expect("a first revision costs no table").expect("a table");
    assert_eq!(t.len(), N as usize);
    assert_eq!(t.stable_id(EntityId::new(65_000).unwrap()), Some(StableId::new(65_000)));
    let lineage = t.header.lineage;
    assert_eq!(t.resolve(&lineage, 0, StableId::new(9)), Resolution::Exact(EntityId::new(9).unwrap()));
}

#[test]
fn the_table_is_sixteen_bytes_an_entity_not_twenty_eight() {
    let (_, second) = two_revisions(N);
    let r = open(file_of(&second), 2_100_000);
    let t = r.identity_table();
    assert!(
        t.is_ok(),
        "65,541 entities at 16 bytes are 1,048,656 bytes, under 2,100,000 with one deflated page decoded beside them (the least that fits is 2,082,763): {t:?}"
    );
}

#[test]
fn the_reservation_lives_as_long_as_the_table_does() {
    let (_, second) = two_revisions(N);
    let r = open(file_of(&second), 3_100_000);
    let a = r.identity_table().unwrap().unwrap();
    let b = r.identity_table().unwrap().unwrap();
    let third = r.identity_table();
    assert!(
        matches!(third, Err(ReadError::Limit(_))),
        "three live tables do not fit 3,100,000 bytes at 1,048,656 each: {third:?}"
    );
    drop(a);
    drop(b);
    assert!(r.identity_table().is_ok(), "the room comes back when the table is dropped");
}

#[test]
fn spill_identity_above_the_carry_estimate_is_wrt_21() {
    let (_, second) = two_revisions(142);
    let dir = std::env::temp_dir().join(format!("pvec401-spill-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let per_entity = 350usize;
    let fits = mixed()
        .load_spill(&dir, 142 * per_entity, WriterOptions::default())
        .unwrap()
        .identity(second.clone());
    assert!(fits.is_ok(), "an estimate equal to the budget is accepted");
    let over = mixed()
        .load_spill(&dir, 142 * per_entity - 1, WriterOptions::default())
        .unwrap()
        .identity(second.clone())
        .unwrap_err();
    assert_eq!(over.to_string().split(':').next(), Some("WRT-21"), "{over}");
    std::fs::remove_dir_all(&dir).unwrap();
}
