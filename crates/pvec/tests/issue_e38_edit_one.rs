//! Issue #403: one edit between two revisions moves one changed_at.
#![cfg(feature = "unstable-stream")]
#![allow(missing_docs)]
#[path = "support/chain.rs"]
mod chain;

use chain::{compile, curves, key, manifest, revisions};
use pvec::EntityId;
use pvec_container::identity::Resolution;
use pvec_geometry::{Curve, Point2, Polyline};

#[test]
fn issue_403_editing_one_entity_moves_exactly_one_changed_at() {
    let r = &revisions()[0];
    let keys: Vec<Vec<u8>> = r.keys.iter().map(|k| key(*k)).collect();
    let mut edited = curves(r);
    let at = 17;
    edited[at] =
        Curve::Polyline(Polyline::new(vec![Point2 { x: 1.0, y: 2.0 }, Point2 { x: 10.0, y: 5.0 }]).unwrap());
    let one = compile(manifest(r), &curves(r), &keys, None).unwrap();
    let two = compile(manifest(r), &edited, &keys, Some((&one, None))).unwrap();
    let lineage = one.table.header.lineage;
    assert_eq!(one.table.len(), two.table.len());
    let mut moved = 0;
    for i in 0..one.table.len() as u32 {
        let e = EntityId::new(i).unwrap();
        assert_eq!(one.table.stable_id(e), two.table.stable_id(e));
        if two.table.changed_at(e) != one.table.changed_at(e) {
            moved += 1;
            assert_eq!(i as usize, at);
        }
        let want = if i as usize == at { Resolution::Changed(e) } else { Resolution::Exact(e) };
        assert_eq!(two.table.resolve(&lineage, 0, one.table.stable_id(e).unwrap()), want);
    }
    assert_eq!(moved, 1);
}
