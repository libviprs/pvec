//! Issue #404: the previous id map as a stream, the id map written to a sink, and the id map kept in the artifact.
#![cfg(feature = "unstable-stream")]
#![allow(missing_docs)]
#[path = "support/chain.rs"]
mod chain;

use chain::{Compiled, SCHEME, chain, curves, key, manifest, revisions, table};
use pvec::unstable::{Previous, PreviousStream};
use pvec::{Curve, EntityId, Manifest, PvecWriter};
use pvec_container::integrity::sha256;
use pvec_container::reader::{ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use std::path::PathBuf;

fn root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pvec404-embedded-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn spilled_writer(manifest: Manifest, dir: &std::path::Path, budget: u64) -> PvecWriter {
    PvecWriter::with_spill(PvecWriter::new(manifest).unwrap(), dir, budget).unwrap()
}

fn push_all(w: &mut PvecWriter, curves: &[Curve], keys: &[Vec<u8>]) {
    for (i, (c, k)) in curves.iter().zip(keys).enumerate() {
        w.push_keyed(EntityId::new(i as u32).unwrap(), k, c).unwrap();
    }
}

fn stream_of(c: &Compiled) -> PreviousStream {
    PreviousStream {
        header: c.table.header.clone(),
        artifact_digest: c.digest,
        map: Box::new(std::io::Cursor::new(c.map.clone())),
    }
}

fn keys_of(revision: usize) -> Vec<Vec<u8>> {
    revisions()[revision].keys.iter().map(|k| key(*k)).collect()
}

fn previous_of(c: &Compiled) -> Previous<'_> {
    Previous { header: &c.table.header, artifact_digest: c.digest, map: &c.map }
}

#[test]
fn issue_404_the_previous_map_can_come_as_a_stream_and_the_new_one_goes_to_a_sink() {
    let dir = root("stream");
    let in_memory = chain();
    let revs = revisions();
    let keys: Vec<Vec<u8>> = revs[1].keys.iter().map(|k| key(*k)).collect();
    let mut w = spilled_writer(manifest(&revs[1]), &dir, 8 << 20);
    w.identity_streamed(SCHEME, b"plan", Some(stream_of(&in_memory[0]))).unwrap();
    push_all(&mut w, &curves(&revs[1]), &keys);
    let (mut file, mut map) = (Vec::new(), Vec::new());
    let written = w.finish_to_with_id_map(&mut file, &mut map).unwrap();
    assert_eq!(written as usize, file.len());
    assert_eq!(file, in_memory[1].bytes);
    assert_eq!(map, in_memory[1].map);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_404_a_stream_the_in_memory_writer_gets_is_read_whole_and_gives_the_same_file() {
    let in_memory = chain();
    let revs = revisions();
    let keys: Vec<Vec<u8>> = revs[1].keys.iter().map(|k| key(*k)).collect();
    let mut w = PvecWriter::new(manifest(&revs[1])).unwrap();
    w.identity_streamed(SCHEME, b"plan", Some(stream_of(&in_memory[0]))).unwrap();
    push_all(&mut w, &curves(&revs[1]), &keys);
    let (bytes, map) = w.finish_with_id_map().unwrap();
    assert_eq!(bytes, in_memory[1].bytes);
    assert_eq!(map, in_memory[1].map);
}

#[test]
fn issue_404_the_embedded_map_is_the_one_returned_and_is_the_same_from_either_writer() {
    let dir = root("embed");
    let in_memory = chain();
    let revs = revisions();
    let keys: Vec<Vec<u8>> = revs[1].keys.iter().map(|k| key(*k)).collect();
    let mut w = PvecWriter::new(manifest(&revs[1])).unwrap();
    w.identity_embed_map();
    w.identity(
        SCHEME,
        b"plan",
        Some(Previous {
            header: &in_memory[0].table.header,
            artifact_digest: in_memory[0].digest,
            map: &in_memory[0].map,
        }),
    )
    .unwrap();
    push_all(&mut w, &curves(&revs[1]), &keys);
    let (bytes, map) = w.finish_with_id_map().unwrap();
    assert_eq!(map, in_memory[1].map);
    let (spilled_bytes, spilled_map) = embedded_spilled(&dir, 1, Some(&in_memory[0]));
    assert_eq!(spilled_bytes, bytes);
    assert_eq!(spilled_map, map);
    let r = ContainerReader::open(MemorySource::new(bytes.clone()), ReaderConfig::default()).unwrap();
    let mut kept = Vec::new();
    assert_eq!(r.identity_map_to(&mut kept).unwrap(), Some(map.len() as u64));
    assert_eq!(kept, map);
    assert_eq!(sha256(&kept), table(&bytes).header.id_map);
    assert!(bytes.len() > in_memory[1].bytes.len(), "the pages are in the file");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_404_a_compile_from_the_embedded_map_alone_is_the_compile_from_the_returned_one() {
    let dir = root("from-embedded");
    let first = chain().remove(0);
    let (bytes, map) = embedded_spilled(&dir, 0, None);
    let r = ContainerReader::open(MemorySource::new(bytes.clone()), ReaderConfig::default()).unwrap();
    let mut kept = Vec::new();
    r.identity_map_to(&mut kept).unwrap().expect("the map is kept");
    assert_eq!(kept, map);
    assert_eq!(map, first.map);
    let revs = revisions();
    let keys: Vec<Vec<u8>> = revs[1].keys.iter().map(|k| key(*k)).collect();
    let mut w = PvecWriter::new(manifest(&revs[1])).unwrap();
    let digest =
        pvec::PvecReader::open(bytes.clone()).unwrap().descriptor().unwrap().artifact_digest.unwrap();
    w.identity(
        SCHEME,
        b"plan",
        Some(Previous { header: &table(&bytes).header, artifact_digest: digest, map: &kept }),
    )
    .unwrap();
    push_all(&mut w, &curves(&revs[1]), &keys);
    let (_, next) = w.finish_with_id_map().unwrap();
    assert_eq!(next, chain()[1].map);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn embedded_spilled(
    dir: &std::path::Path,
    revision: usize,
    previous: Option<&Compiled>,
) -> (Vec<u8>, Vec<u8>) {
    let revs = revisions();
    let r = &revs[revision];
    let mut w = spilled_writer(manifest(r), dir, 8 << 20);
    w.identity_embed_map();
    w.identity(SCHEME, b"plan", previous.map(previous_of)).unwrap();
    push_all(&mut w, &curves(r), &keys_of(revision));
    w.finish_with_id_map().unwrap()
}
