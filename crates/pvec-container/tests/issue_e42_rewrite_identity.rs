#![allow(missing_docs)]

mod support;

use pvec_container::identity::{
    IDENTITY_HEADER_KIND, IDENTITY_IDS_KIND, IdentityTable, Keyed, Previous, carry,
};
use pvec_container::reader::{BlockId, ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::writer::rewrite;
use support::{mixed, sha256_hex};

fn keys(n: u32) -> Vec<Vec<u8>> {
    (0..n).map(|i| format!("h{i}").into_bytes()).collect()
}

fn second_revision(n: u32) -> IdentityTable {
    let k0 = keys(n);
    let e0: Vec<Keyed<'_>> = k0.iter().map(|k| Keyed { key: k, digest: 1 }).collect();
    let first = carry(5, b"plan", None, &e0).unwrap();
    let mut k1: Vec<Vec<u8>> =
        k0.iter().enumerate().filter(|(i, _)| *i != 3).map(|(_, k)| k.clone()).collect();
    k1.push(b"new-one".to_vec());
    let e1: Vec<Keyed<'_>> =
        k1.iter().map(|k| Keyed { key: k, digest: if k == b"h9" { 2 } else { 1 } }).collect();
    carry(5, b"", Some(Previous { header: &first.0.header, artifact_digest: [9; 32], map: &first.1 }), &e1)
        .unwrap()
        .0
}

fn open(bytes: Vec<u8>) -> ContainerReader<MemorySource<Vec<u8>>> {
    ContainerReader::open(MemorySource::new(bytes), ReaderConfig::default()).expect("the file opens")
}

fn identity_blocks(r: &ContainerReader<MemorySource<Vec<u8>>>) -> Vec<(u16, Vec<u8>)> {
    r.entries()
        .iter()
        .enumerate()
        .filter(|(_, e)| e.kind == IDENTITY_HEADER_KIND || e.kind == IDENTITY_IDS_KIND)
        .map(|(i, e)| (e.kind, r.read_block(BlockId(i as u32)).unwrap().as_bytes().to_vec()))
        .collect()
}

#[test]
fn issue_408_the_rewrite_carries_the_identity_section_as_it_is() {
    let table = second_revision(142);
    let mut w = mixed().load(&[]).unwrap();
    w.identity(table.clone()).unwrap();
    let bytes = w.finish().unwrap();
    let out = rewrite(&bytes, None).expect("a file with identity rewrites");
    let (before, after) = (open(bytes), open(out));
    let blocks = identity_blocks(&before);
    assert!(blocks.iter().any(|b| b.0 == IDENTITY_HEADER_KIND), "the header block is there");
    assert!(blocks.iter().any(|b| b.0 == IDENTITY_IDS_KIND), "an id page is there");
    assert_eq!(
        identity_blocks(&after),
        blocks,
        "every identity block comes out with the bytes it went in with"
    );
    assert_eq!(after.identity().unwrap(), before.identity().unwrap());
    assert_eq!(after.identity().unwrap(), Some(table.header.clone()));
}

#[test]
fn issue_408_a_rewrite_of_a_rewrite_is_the_same_file() {
    let table = second_revision(142);
    let mut w = mixed().load(&[]).unwrap();
    w.identity(table.clone()).unwrap();
    let once = rewrite(&w.finish().unwrap(), None).unwrap();
    assert_eq!(rewrite(&once, None).unwrap(), once);
}

#[test]
fn issue_408_identity_off_writes_the_bytes_it_wrote_before_identity_existed() {
    let bytes = mixed().write().unwrap();
    let r = open(bytes.clone());
    assert!(identity_blocks(&r).is_empty(), "no identity block when identity is off");
    assert_eq!(r.identity().unwrap(), None);
    assert_eq!(sha256_hex(&bytes), "a16f2153c99e986a7827bc2d1962f2ae7e2eea2cb9c6f348e80a589644863b30");
}
