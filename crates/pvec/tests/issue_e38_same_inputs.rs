//! Issue #403: the same inputs compile to the same bytes, ids included.
#![cfg(feature = "unstable-stream")]
#![allow(missing_docs)]
#[path = "support/chain.rs"]
mod chain;

use chain::{chain, compile, curves, key, manifest, revisions};

#[test]
fn issue_403_two_compiles_of_the_same_inputs_are_the_same_bytes_ids_included() {
    let (a, b) = (chain(), chain());
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x.bytes, y.bytes);
        assert_eq!(x.map, y.map);
        assert_eq!(x.table, y.table);
    }
    assert_eq!(a.len(), 3);
}

#[test]
fn issue_403_the_second_revision_from_one_parent_is_the_same_bytes_twice() {
    let revs = revisions();
    let first = chain().remove(0);
    let keys: Vec<Vec<u8>> = revs[1].keys.iter().map(|k| key(*k)).collect();
    let one = compile(manifest(&revs[1]), &curves(&revs[1]), &keys, Some((&first, None))).unwrap();
    let two = compile(manifest(&revs[1]), &curves(&revs[1]), &keys, Some((&first, None))).unwrap();
    assert_eq!(one.bytes, two.bytes);
    assert_eq!(one.table.header.ordinal, 1);
    assert_eq!(one.table.header.parent, first.digest);
}
