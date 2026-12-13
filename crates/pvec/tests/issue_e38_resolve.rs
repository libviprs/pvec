//! Issue #403: ids read at one revision resolve at the next.
#![cfg(feature = "unstable-stream")]
#![allow(missing_docs)]
#[path = "support/chain.rs"]
mod chain;

use chain::chain;
use pvec::EntityId;
use pvec_container::identity::Resolution;

#[test]
fn issue_403_ids_read_at_the_first_revision_resolve_in_the_next_two() {
    let c = chain();
    let lineage = c[0].table.header.lineage;
    let (mut exact, mut changed, mut gone) = (0, 0, 0);
    for i in 0..c[0].table.len() as u32 {
        let e = EntityId::new(i).unwrap();
        let id = c[0].table.stable_id(e).unwrap();
        for later in &c[1..] {
            match later.table.resolve(&lineage, 0, id) {
                Resolution::Exact(_) => exact += 1,
                Resolution::Changed(_) => changed += 1,
                Resolution::Gone => gone += 1,
                other => panic!("unexpected {other:?}"),
            }
        }
    }
    assert!(exact > 0 && changed > 0 && gone > 0);
    for later in &c[1..] {
        assert_eq!(
            later.table.resolve(&[0; 16], 0, c[0].table.stable_id(EntityId::new(0).unwrap()).unwrap()),
            Resolution::Unknown
        );
        assert_eq!(
            later.table.resolve(&lineage, 99, c[0].table.stable_id(EntityId::new(0).unwrap()).unwrap()),
            Resolution::Unknown
        );
    }
}
