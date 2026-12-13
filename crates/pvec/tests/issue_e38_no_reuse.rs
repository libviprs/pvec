#![cfg(feature = "unstable-stream")]
#[path = "support/chain.rs"]
mod chain;

use chain::{chain, compile, key, manifest, revisions, Compiled};
use pvec::EntityId;
use pvec_container::identity::Resolution;
use pvec_entity::StableId;
use pvec_geometry::{Curve, Point2, Polyline};
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn issue_403_a_deleted_entity_added_back_gets_a_new_id() {
    let revs = revisions();
    let compiled = chain();
    let (first, second, third) = (&compiled[0], &compiled[1], &compiled[2]);
    let key_of = |c: &Compiled, r: usize| -> BTreeMap<u64, u32> {
        revs[r].keys.iter().enumerate().map(|(i, k)| (*k, i as u32)).filter(|_| c.table.len() > 0).collect()
    };
    let (k0, k1, k2) = (key_of(first, 0), key_of(second, 1), key_of(third, 2));
    let back: Vec<u64> = k0.keys().filter(|k| !k1.contains_key(k) && k2.contains_key(k)).copied().collect();
    assert!(!back.is_empty());
    let lineage = first.table.header.lineage;
    for k in back {
        let old = first.table.stable_id(EntityId::new(k0[&k]).unwrap()).unwrap();
        let new = third.table.stable_id(EntityId::new(k2[&k]).unwrap()).unwrap();
        assert_ne!(old, new);
        assert!(new.get() >= second.table.header.next_id);
        assert_eq!(second.table.resolve(&lineage, 0, old), Resolution::Gone);
        assert_eq!(third.table.resolve(&lineage, 0, old), Resolution::Gone);
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn line(x: u64) -> Curve {
    Curve::Polyline(Polyline::new(vec![Point2 { x: x as f64, y: 0.0 }, Point2 { x: x as f64 + 1.0, y: 1.0 }]).unwrap())
}

#[test]
fn issue_403_a_thousand_random_revisions_never_share_or_bring_back_an_id() {
    let manifest = manifest(&revisions()[0]);
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut content: BTreeMap<u64, u64> = BTreeMap::new();
    let mut previous: Option<Compiled> = None;
    let mut holder: BTreeMap<u64, u64> = BTreeMap::new();
    let mut retired: BTreeSet<u64> = BTreeSet::new();
    let mut next_id = 0;
    for _ in 0..1000 {
        for _ in 0..(1 + rng.next() % 6) {
            let k = rng.next() % 40;
            match rng.next() % 4 {
                0 => {
                    content.remove(&k);
                }
                1 | 2 => {
                    content.insert(k, rng.next() % 5);
                }
                _ => {
                    content.remove(&k);
                    content.insert(k, rng.next() % 5);
                }
            }
        }
        let live: Vec<(u64, u64)> = content.iter().map(|(k, v)| (*k, *v)).collect();
        let keys: Vec<Vec<u8>> = live.iter().map(|(k, _)| key(*k)).collect();
        let curves: Vec<Curve> = live.iter().map(|(_, v)| line(*v)).collect();
        let now = compile(manifest.clone(), &curves, &keys, previous.as_ref().map(|c| (c, None))).unwrap();
        assert!(now.table.header.next_id >= next_id);
        next_id = now.table.header.next_id;
        let mut seen = BTreeSet::new();
        let mut now_holder = BTreeMap::new();
        for (i, (k, _)) in live.iter().enumerate() {
            let id = now.table.stable_id(EntityId::new(i as u32).unwrap()).unwrap().get();
            assert!(seen.insert(id), "an id is live for two keys");
            assert!(!retired.contains(&id), "a retired id came back");
            if let Some(was) = holder.get(k) {
                assert_eq!(*was, id);
            }
            now_holder.insert(*k, id);
        }
        for (k, id) in &holder {
            if !now_holder.contains_key(k) {
                retired.insert(*id);
            }
        }
        holder = now_holder;
        previous = Some(now);
    }
    let last = previous.unwrap();
    for id in &retired {
        assert_eq!(
            last.table.resolve(&last.table.header.lineage, 0, StableId::new(*id)),
            Resolution::Gone
        );
    }
}
