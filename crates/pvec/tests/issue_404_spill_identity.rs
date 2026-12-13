//! Issue #404: identity on a writer that keeps its pushes in files.
#![cfg(feature = "unstable-stream")]
#![allow(missing_docs)]
#[path = "support/chain.rs"]
mod chain;

use chain::{Compiled, SCHEME, chain, curves, key, manifest, revisions, table};
use pvec::unstable::Previous;
use pvec::{Curve, EntityId, Manifest, PvecError, PvecWriter};
use std::path::PathBuf;

fn root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pvec404-facade-{}-{tag}", std::process::id()));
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

fn spilled(
    dir: &std::path::Path,
    revision: usize,
    previous: Option<&Compiled>,
) -> Result<(Vec<u8>, Vec<u8>), PvecError> {
    let revs = revisions();
    let r = &revs[revision];
    let keys: Vec<Vec<u8>> = r.keys.iter().map(|k| key(*k)).collect();
    let mut w = spilled_writer(manifest(r), dir, 8 << 20);
    let previous =
        previous.map(|c| Previous { header: &c.table.header, artifact_digest: c.digest, map: &c.map });
    w.identity(SCHEME, b"plan", previous)?;
    push_all(&mut w, &curves(r), &keys);
    w.finish_with_id_map()
}

#[test]
fn issue_404_a_writer_that_keeps_its_pushes_in_files_carries_identity() {
    let dir = root("chain");
    let in_memory = chain();
    let mut previous: Option<Compiled> = None;
    for (i, expected) in in_memory.iter().enumerate() {
        let (bytes, map) =
            spilled(&dir, i, previous.as_ref()).unwrap_or_else(|e| panic!("revision {i}: {e}"));
        assert_eq!(bytes, expected.bytes, "revision {i}");
        assert_eq!(map, expected.map, "revision {i}");
        previous = Some(Compiled { digest: expected.digest, table: table(&bytes), bytes, map });
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_404_a_spilled_writer_still_refuses_what_the_in_memory_one_refuses() {
    let dir = root("refusals");
    let revs = revisions();
    let r = &revs[0];
    let all = curves(r);
    let mut mixed = spilled_writer(manifest(r), &dir, 8 << 20);
    mixed.identity(SCHEME, b"plan", None).unwrap();
    mixed.push_keyed(EntityId::new(0).unwrap(), b"a", &all[0]).unwrap();
    mixed.push(EntityId::new(1).unwrap(), &all[1]).unwrap();
    assert_eq!(mixed.finish_with_id_map().unwrap_err(), PvecError::Write { rule: "IDENT-08".into() });

    let mut twice = spilled_writer(manifest(r), &dir, 8 << 20);
    twice.identity(SCHEME, b"plan", None).unwrap();
    twice.push_keyed(EntityId::new(0).unwrap(), b"a", &all[0]).unwrap();
    twice.push_keyed(EntityId::new(1).unwrap(), b"a", &all[1]).unwrap();
    assert_eq!(twice.finish_with_id_map().unwrap_err(), PvecError::Write { rule: "IDENT-06".into() });

    let first = chain().remove(0);
    let mut foreign = spilled_writer(manifest(&revs[1]), &dir, 8 << 20);
    let mut other = first.map.clone();
    let mid = other.len() / 2;
    other[mid] ^= 1;
    foreign
        .identity(
            SCHEME,
            b"plan",
            Some(Previous { header: &first.table.header, artifact_digest: first.digest, map: &other }),
        )
        .unwrap();
    let keys: Vec<Vec<u8>> = revs[1].keys.iter().map(|k| key(*k)).collect();
    push_all(&mut foreign, &curves(&revs[1]), &keys);
    assert_eq!(foreign.finish_with_id_map().unwrap_err(), PvecError::Write { rule: "IDENT-07".into() });
    std::fs::remove_dir_all(&dir).unwrap();
}
