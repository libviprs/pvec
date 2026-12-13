//! Issue #403: IDENT-06 and IDENT-08 at the writer.
#![cfg(feature = "unstable-stream")]
#![allow(missing_docs)]
#[path = "support/chain.rs"]
mod chain;

use pvec::unstable::Previous;
use pvec::{Bounds2, Curve, EntityId, Manifest, PvecError, PvecWriter};
use pvec_geometry::{Point2, Polyline};

fn writer() -> PvecWriter {
    PvecWriter::new(Manifest {
        metres_per_unit: 0.001,
        bounds: Bounds2 { min: [0.0, 0.0], max: [10.0, 10.0] },
        capabilities: Vec::new(),
        producer_id: "issue-e38".into(),
        producer_version: "1".into(),
    })
    .unwrap()
}

fn line() -> Curve {
    Curve::Polyline(Polyline::new(vec![Point2 { x: 0.0, y: 0.0 }, Point2 { x: 1.0, y: 1.0 }]).unwrap())
}

fn id(i: u32) -> EntityId {
    EntityId::new(i).unwrap()
}

fn ident08() -> PvecError {
    PvecError::Write { rule: "IDENT-08".into() }
}

#[test]
fn issue_403_some_entities_with_a_key_and_some_without_is_ident_08() {
    let mut w = writer();
    w.identity(5, b"plan", None).unwrap();
    w.push_keyed(id(0), b"a", &line()).unwrap();
    w.push(id(1), &line()).unwrap();
    assert_eq!(w.finish_with_id_map().unwrap_err(), ident08());
}

#[test]
fn issue_403_a_key_with_no_identity_call_is_ident_08() {
    let mut w = writer();
    w.push_keyed(id(0), b"a", &line()).unwrap();
    assert_eq!(w.finish_with_id_map().unwrap_err(), ident08());
}

#[test]
fn issue_403_ids_that_are_not_dense_are_ident_08() {
    let mut w = writer();
    w.identity(5, b"plan", None).unwrap();
    w.push_keyed(id(0), b"a", &line()).unwrap();
    w.push_keyed(id(2), b"b", &line()).unwrap();
    assert_eq!(w.finish_with_id_map().unwrap_err(), ident08());
}

#[test]
fn issue_403_a_key_given_twice_or_empty_is_ident_06() {
    let mut w = writer();
    w.identity(5, b"plan", None).unwrap();
    w.push_keyed(id(0), b"a", &line()).unwrap();
    w.push_keyed(id(1), b"a", &line()).unwrap();
    assert_eq!(w.finish_with_id_map().unwrap_err(), PvecError::Write { rule: "IDENT-06".into() });
    let mut w = writer();
    w.identity(5, b"plan", None).unwrap();
    assert_eq!(w.push_keyed(id(0), b"", &line()).unwrap_err(), PvecError::Write { rule: "IDENT-06".into() });
}

#[test]
fn issue_403_a_file_without_keys_carries_no_identity() {
    let mut w = writer();
    w.push(id(0), &line()).unwrap();
    let (bytes, map) = w.finish_with_id_map().unwrap();
    assert!(map.is_empty());
    assert!(!bytes.is_empty());
    let _ = std::mem::size_of::<Previous<'_>>();
}
