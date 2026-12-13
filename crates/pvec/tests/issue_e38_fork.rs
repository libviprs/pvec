//! Issue #403: forks and wrong maps are told apart.
#![cfg(feature = "unstable-stream")]
#![allow(missing_docs)]
#[path = "support/chain.rs"]
mod chain;

use chain::{chain, compile, curves, key, manifest, revisions};
use pvec::PvecError;
use pvec_geometry::{Curve, Point2, Polyline};

#[test]
fn issue_403_two_compiles_from_one_parent_differ_by_digest_at_an_equal_ordinal() {
    let revs = revisions();
    let first = chain().remove(0);
    let r = &revs[0];
    let keys: Vec<Vec<u8>> = r.keys.iter().map(|k| key(*k)).collect();
    let mut other = curves(r);
    other[3] =
        Curve::Polyline(Polyline::new(vec![Point2 { x: 7.0, y: 7.0 }, Point2 { x: 8.0, y: 9.0 }]).unwrap());
    let a = compile(manifest(r), &curves(r), &keys, Some((&first, None))).unwrap();
    let b = compile(manifest(r), &other, &keys, Some((&first, None))).unwrap();
    assert_eq!(a.table.header.ordinal, b.table.header.ordinal);
    assert_eq!(a.table.header.parent, b.table.header.parent);
    assert_ne!(a.digest, b.digest);
}

#[test]
fn issue_403_a_compile_against_the_wrong_map_is_refused_with_ident_07() {
    let r = &revisions()[0];
    let c = chain();
    let keys: Vec<Vec<u8>> = r.keys.iter().map(|k| key(*k)).collect();
    let err = compile(manifest(r), &curves(r), &keys, Some((&c[0], Some(&c[1].map)))).unwrap_err();
    assert_eq!(err, PvecError::Write { rule: "IDENT-07".into() });
}
