#![cfg(feature = "unstable-stream")]
#![allow(missing_docs)]
#[path = "support/chain.rs"]
mod chain;

use chain::{Compiled, SCHEME, compile, curves, key, manifest, revisions, table};
use pvec::unstable::Previous;
use pvec::{EntityId, PvecError, PvecReader, PvecWriter};
use pvec_container::identity::Resolution;

const RETIRED: usize = 3;

fn keys(replace: bool) -> Vec<Vec<u8>> {
    let r = &revisions()[0];
    let mut keys: Vec<Vec<u8>> = r.keys.iter().map(|k| key(*k)).collect();
    if replace {
        keys[RETIRED] = b"redrawn".to_vec();
    }
    keys
}

fn first() -> Compiled {
    let r = &revisions()[0];
    compile(manifest(r), &curves(r), &keys(false), None).unwrap()
}

fn second(
    parent: Option<&Compiled>,
    links: &[(&[u8], &[u8])],
    keys: &[Vec<u8>],
) -> Result<(Vec<u8>, Vec<u8>), PvecError> {
    let r = &revisions()[0];
    let mut w = PvecWriter::new(manifest(r))?;
    let previous =
        parent.map(|c| Previous { header: &c.table.header, artifact_digest: c.digest, map: &c.map });
    w.identity(SCHEME, b"plan", previous)?;
    if !links.is_empty() {
        w.successors(links)?;
    }
    for (i, (c, k)) in curves(r).iter().zip(keys).enumerate() {
        w.push_keyed(EntityId::new(i as u32).unwrap(), k, c)?;
    }
    w.finish_with_id_map()
}

fn old_key() -> Vec<u8> {
    keys(false)[RETIRED].clone()
}

#[test]
fn issue_427_a_proved_link_resolves_as_successor_after_the_writer_seals() {
    let one = first();
    let (bytes, _) =
        second(Some(&one), &[(old_key().as_slice(), b"redrawn".as_slice())], &keys(true)).unwrap();
    let two = table(&bytes);
    let lineage = one.table.header.lineage;
    let retired = one.table.stable_id(EntityId::new(RETIRED as u32).unwrap()).unwrap();
    let live = two.stable_id(EntityId::new(RETIRED as u32).unwrap()).unwrap();
    assert_ne!(retired, live);
    assert_eq!(two.resolve(&lineage, 0, retired), Resolution::Successor(live));
    assert_eq!(two.header.flags & 2, 2);
}

#[test]
fn issue_427_the_reader_answers_successor_from_the_index_without_the_table() {
    let one = first();
    let (bytes, _) =
        second(Some(&one), &[(old_key().as_slice(), b"redrawn".as_slice())], &keys(true)).unwrap();
    let lineage = one.table.header.lineage;
    let retired = one.table.stable_id(EntityId::new(RETIRED as u32).unwrap()).unwrap();
    let live = table(&bytes).stable_id(EntityId::new(RETIRED as u32).unwrap()).unwrap();
    let answer = PvecReader::open(bytes).unwrap().resolve(&lineage, 0, retired).unwrap();
    assert_eq!(answer, Resolution::Successor(live));
}

#[test]
fn issue_427_without_links_the_file_is_the_one_it_was() {
    let one = first();
    let (plain, _) = second(Some(&one), &[], &keys(true)).unwrap();
    let lineage = one.table.header.lineage;
    let retired = one.table.stable_id(EntityId::new(RETIRED as u32).unwrap()).unwrap();
    assert_eq!(table(&plain).resolve(&lineage, 0, retired), Resolution::Gone);
    assert_eq!(table(&plain).header.flags & 2, 0);
}

#[test]
fn issue_427_a_link_from_a_key_that_is_still_live_is_ident_05() {
    let one = first();
    let live = keys(false)[0].clone();
    let e = second(Some(&one), &[(live.as_slice(), b"redrawn".as_slice())], &keys(true)).unwrap_err();
    assert!(matches!(e, PvecError::Write { ref rule } if rule == "IDENT-05"), "{e:?}");
}

#[test]
fn issue_427_a_link_to_a_key_the_map_does_not_hold_is_ident_05() {
    let one = first();
    let e = second(Some(&one), &[(old_key().as_slice(), b"nowhere".as_slice())], &keys(true)).unwrap_err();
    assert!(matches!(e, PvecError::Write { ref rule } if rule == "IDENT-05"), "{e:?}");
}

#[test]
fn issue_427_a_link_from_a_key_the_parent_never_held_is_ident_05() {
    let one = first();
    let e = second(Some(&one), &[(b"never".as_slice(), b"redrawn".as_slice())], &keys(true)).unwrap_err();
    assert!(matches!(e, PvecError::Write { ref rule } if rule == "IDENT-05"), "{e:?}");
}

#[test]
fn issue_427_links_on_a_first_revision_are_ident_05() {
    let e = second(None, &[(old_key().as_slice(), b"redrawn".as_slice())], &keys(true)).unwrap_err();
    assert!(matches!(e, PvecError::Write { ref rule } if rule == "IDENT-05"), "{e:?}");
}

#[test]
fn issue_427_two_links_from_one_key_are_ident_05() {
    let one = first();
    let links = [(old_key(), b"redrawn".to_vec()), (old_key(), b"redrawn".to_vec())];
    let borrowed: Vec<(&[u8], &[u8])> = links.iter().map(|(a, b)| (a.as_slice(), b.as_slice())).collect();
    let e = second(Some(&one), &borrowed, &keys(true)).unwrap_err();
    assert!(matches!(e, PvecError::Write { ref rule } if rule == "IDENT-05"), "{e:?}");
}

fn ident_08(e: &PvecError) -> bool {
    matches!(e, PvecError::Write { rule } if rule == "IDENT-08")
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pvec427-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn issue_427_a_spilling_writer_refuses_links_as_ident_08() {
    let r = &revisions()[0];
    let dir = scratch("spill");
    let mut w = PvecWriter::new(manifest(r)).unwrap().with_spill(&dir, 1 << 20).unwrap();
    let e = w.successors(&[(b"a".as_slice(), b"b".as_slice())]).unwrap_err();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(ident_08(&e), "{e:?}");
}

#[test]
fn issue_427_links_set_before_with_spill_are_refused_as_ident_08() {
    let r = &revisions()[0];
    let dir = scratch("order");
    let mut w = PvecWriter::new(manifest(r)).unwrap();
    w.successors(&[(b"a".as_slice(), b"b".as_slice())]).unwrap();
    let e = w.with_spill(&dir, 1 << 20).err();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(e.as_ref().is_some_and(ident_08), "{e:?}");
}

#[test]
fn issue_427_links_with_no_identity_call_are_refused_as_ident_08() {
    let r = &revisions()[0];
    let mut w = PvecWriter::new(manifest(r)).unwrap();
    w.successors(&[(old_key().as_slice(), b"redrawn".as_slice())]).unwrap();
    for (i, c) in curves(r).iter().enumerate() {
        w.push(EntityId::new(i as u32).unwrap(), c).unwrap();
    }
    let e = w.finish_with_id_map().unwrap_err();
    assert!(ident_08(&e), "{e:?}");
}
