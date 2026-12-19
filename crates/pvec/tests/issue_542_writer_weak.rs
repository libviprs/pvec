#![cfg(feature = "unstable-stream")]
#![allow(missing_docs)]
#[path = "support/chain.rs"]
mod chain;

use chain::{Compiled, SCHEME, compile, curves, key, manifest, revisions, table};
use pvec::unstable::Previous;
use pvec::{EntityId, PvecError, PvecReader, PvecWriter};
use pvec_container::identity::Resolution;
use pvec_entity::StableId;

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

fn build(
    parent: Option<&Compiled>,
    weak: Option<&[&[u8]]>,
    links: &[(&[u8], &[u8])],
    keys: &[Vec<u8>],
) -> Result<Vec<u8>, PvecError> {
    let r = &revisions()[0];
    let mut w = PvecWriter::new(manifest(r))?;
    let previous =
        parent.map(|c| Previous { header: &c.table.header, artifact_digest: c.digest, map: &c.map });
    w.identity(SCHEME, b"plan", previous)?;
    if !links.is_empty() {
        w.successors(links)?;
    }
    if let Some(weak) = weak {
        w.weak(weak)?;
    }
    for (i, (c, k)) in curves(r).iter().zip(keys).enumerate() {
        w.push_keyed(EntityId::new(i as u32).unwrap(), k, c)?;
    }
    Ok(w.finish_with_id_map()?.0)
}

fn id_of(bytes: &[u8], entity: usize) -> StableId {
    table(bytes).stable_id(EntityId::new(entity as u32).unwrap()).unwrap()
}

fn rule(e: &PvecError, expected: &str) -> bool {
    matches!(e, PvecError::Write { rule } if rule == expected)
}

#[test]
fn issue_542_weak_keys_come_back_as_the_ids_they_hold_in_ascending_order() {
    let one = first();
    let (a, b) = (keys(false)[7].clone(), keys(false)[2].clone());
    let bytes = build(Some(&one), Some(&[a.as_slice(), b.as_slice()]), &[], &keys(false)).unwrap();
    let mut expected = vec![id_of(&bytes, 7), id_of(&bytes, 2)];
    expected.sort_by_key(|i| i.get());
    let reader = PvecReader::open(bytes.clone()).unwrap();
    assert_eq!(reader.weak_ids().unwrap(), expected);
    assert_eq!(table(&bytes).weak(), expected.as_slice());
    assert_eq!(table(&bytes).header.flags & 5, 5);
}

#[test]
fn issue_542_a_first_revision_with_weak_keys_writes_lookup_pages() {
    let r = &revisions()[0];
    let k = keys(false)[4].clone();
    let bytes = build(None, Some(&[k.as_slice()]), &[], &keys(false)).unwrap();
    let reader = PvecReader::open(bytes.clone()).unwrap();
    assert_eq!(reader.weak_ids().unwrap(), vec![StableId::new(4)]);
    assert_eq!(table(&bytes).header.ordinal, 0);
    let lineage = table(&bytes).header.lineage;
    assert!(matches!(reader.resolve(&lineage, 0, StableId::new(4)).unwrap(), Resolution::Exact(_)));
    assert_eq!(reader.stable_ids().unwrap().len(), r.keys.len());
}

#[test]
fn issue_542_no_weak_call_and_an_empty_one_write_the_same_file() {
    let one = first();
    let plain = build(Some(&one), None, &[], &keys(false)).unwrap();
    let empty = build(Some(&one), Some(&[]), &[], &keys(false)).unwrap();
    assert_eq!(plain, empty);
    assert_eq!(PvecReader::open(plain).unwrap().weak_ids().unwrap(), Vec::<StableId>::new());
}

#[test]
fn issue_542_weak_keys_and_successor_links_travel_together() {
    let one = first();
    let old = keys(false)[RETIRED].clone();
    let weak = keys(false)[0].clone();
    let bytes = build(
        Some(&one),
        Some(&[weak.as_slice()]),
        &[(old.as_slice(), b"redrawn".as_slice())],
        &keys(true),
    )
    .unwrap();
    let lineage = one.table.header.lineage;
    let retired = one.table.stable_id(EntityId::new(RETIRED as u32).unwrap()).unwrap();
    let reader = PvecReader::open(bytes.clone()).unwrap();
    assert_eq!(reader.weak_ids().unwrap(), vec![id_of(&bytes, 0)]);
    assert_eq!(reader.resolve(&lineage, 0, retired).unwrap(), Resolution::Successor(id_of(&bytes, RETIRED)));
    assert_eq!(table(&bytes).header.flags & 7, 7);
}

#[test]
fn issue_542_a_weak_key_this_revision_does_not_hold_is_ident_13() {
    let one = first();
    let e = build(Some(&one), Some(&[b"nowhere".as_slice()]), &[], &keys(false)).unwrap_err();
    assert!(rule(&e, "IDENT-13"), "{e:?}");
    let gone = keys(false)[RETIRED].clone();
    let e = build(Some(&one), Some(&[gone.as_slice()]), &[], &keys(true)).unwrap_err();
    assert!(rule(&e, "IDENT-13"), "{e:?}");
}

#[test]
fn issue_542_a_weak_key_given_twice_is_ident_13() {
    let one = first();
    let k = keys(false)[1].clone();
    let e = build(Some(&one), Some(&[k.as_slice(), k.as_slice()]), &[], &keys(false)).unwrap_err();
    assert!(rule(&e, "IDENT-13"), "{e:?}");
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pvec542-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn issue_542_a_spilling_writer_refuses_weak_keys_as_ident_08() {
    let r = &revisions()[0];
    let dir = scratch("spill");
    let mut w = PvecWriter::new(manifest(r)).unwrap().with_spill(&dir, 1 << 20).unwrap();
    let e = w.weak(&[b"a".as_slice()]).unwrap_err();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(rule(&e, "IDENT-08"), "{e:?}");
}

#[test]
fn issue_542_weak_keys_set_before_with_spill_are_refused_as_ident_08() {
    let r = &revisions()[0];
    let dir = scratch("order");
    let mut w = PvecWriter::new(manifest(r)).unwrap();
    w.weak(&[b"a".as_slice()]).unwrap();
    let e = w.with_spill(&dir, 1 << 20).err();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(e.as_ref().is_some_and(|e| rule(e, "IDENT-08")), "{e:?}");
}

#[test]
fn issue_542_weak_keys_with_no_identity_call_are_refused_as_ident_08() {
    let r = &revisions()[0];
    let mut w = PvecWriter::new(manifest(r)).unwrap();
    w.weak(&[b"a".as_slice()]).unwrap();
    for (i, c) in curves(r).iter().enumerate() {
        w.push(EntityId::new(i as u32).unwrap(), c).unwrap();
    }
    let e = w.finish_with_id_map().unwrap_err();
    assert!(rule(&e, "IDENT-08"), "{e:?}");
}
