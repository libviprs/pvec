//! Issue #347 (E3.8, EPIC E): the id map and the carry. The ids a compile hands out are a function of the keys it was
//! given and the previous map: the same inputs give the same bytes, a key that is still there keeps its id, an id that
//! was retired is never handed out again, and a map that is not the parent's is refused with IDENT-07. Everything here
//! is the pure part (no file), so a producer in another language can be checked against the same promises.

use pvec_container::identity::{
    IdMap, IdentityError, IdentityTable, Keyed, MAX_KEY_BYTES, Previous, Resolution, carry, id_map,
};
use pvec_container::integrity::sha256;
use pvec_entity::{EntityId, StableId};
use std::collections::{BTreeMap, BTreeSet};

fn keys(n: u32) -> Vec<Vec<u8>> {
    (0..n).map(|i| format!("handle-{i:05}").into_bytes()).collect()
}

fn keyed<'a>(keys: &'a [Vec<u8>], digests: &[u64]) -> Vec<Keyed<'a>> {
    keys.iter().zip(digests).map(|(k, d)| Keyed { key: k, digest: *d }).collect()
}

fn digest_of(artifact: u8, table: &IdentityTable) -> [u8; 32] {
    sha256(&[artifact, table.header.ordinal as u8])
}

/// The next revision from `(table, map)`, with the parent's digest taken from `digest_of`.
fn next(
    table: &IdentityTable,
    map: &[u8],
    entities: &[Keyed<'_>],
) -> Result<(IdentityTable, Vec<u8>), IdentityError> {
    carry(
        table.header.scheme,
        b"",
        Some(Previous { header: &table.header, artifact_digest: digest_of(7, table), map }),
        entities,
    )
}

fn id(t: &IdentityTable, e: u32) -> u64 {
    t.stable_id(EntityId::new(e).unwrap()).unwrap().get()
}

#[test]
fn with_no_previous_map_the_ids_are_the_entity_ids_and_the_same_inputs_give_the_same_bytes() {
    let k = keys(300);
    let d = vec![5u64; 300];
    let (t1, m1) = carry(3, b"seed", None, &keyed(&k, &d)).unwrap();
    let (t2, m2) = carry(3, b"seed", None, &keyed(&k, &d)).unwrap();
    assert_eq!(m1, m2, "the map is bytes, and the bytes are deterministic");
    assert_eq!(t1.header, t2.header);
    assert_eq!((t1.header.ordinal, t1.header.parent, t1.header.next_id), (0, [0; 32], 300));
    assert_eq!(t1.header.id_map, sha256(&m1), "the header names the map by its SHA-256");
    for e in 0..300 {
        assert_eq!(
            id(&t1, e),
            u64::from(e),
            "an artifact with no identity and one with it agree on every id"
        );
    }
    let (other, _) = carry(3, b"another seed", None, &keyed(&k, &d)).unwrap();
    assert_ne!(other.header.lineage, t1.header.lineage, "the seed makes the lineage");
    let (scheme, _) = carry(4, b"seed", None, &keyed(&k, &d)).unwrap();
    assert_ne!(scheme.header.lineage, t1.header.lineage, "and so does the scheme");
}

#[test]
fn editing_one_entity_keeps_every_id_and_moves_exactly_one_changed_at() {
    let k = keys(200);
    let mut d = vec![1u64; 200];
    let (t0, m0) = carry(1, b"s", None, &keyed(&k, &d)).unwrap();
    d[77] = 2;
    let (t1, m1) = next(&t0, &m0, &keyed(&k, &d)).unwrap();
    assert_eq!(
        (t1.header.ordinal, t1.header.parent, t1.header.lineage),
        (1, digest_of(7, &t0), t0.header.lineage)
    );
    assert_eq!(t1.header.next_id, 200, "nothing was allocated");
    for e in 0..200 {
        assert_eq!(id(&t1, e), id(&t0, e));
    }
    let moved: Vec<u32> = (0..200).filter(|e| t1.changed_at(EntityId::new(*e).unwrap()) != Some(0)).collect();
    assert_eq!(moved, [77]);
    assert_eq!(t1.changed_at(EntityId::new(77).unwrap()), Some(1));
    let lineage = t1.header.lineage;
    for e in 0..200u32 {
        let want = if e == 77 {
            Resolution::Changed(EntityId::new(e).unwrap())
        } else {
            Resolution::Exact(EntityId::new(e).unwrap())
        };
        assert_eq!(t1.resolve(&lineage, 0, StableId::new(u64::from(e))), want, "read at revision 0");
    }
    assert_eq!(t1.resolve(&lineage, 1, StableId::new(77)), Resolution::Exact(EntityId::new(77).unwrap()));
    assert_eq!(IdMap::decode(&m1).unwrap().get(&k[77]).map(|r| r.changed_at), Some(1));
}

#[test]
fn a_retired_id_is_never_handed_out_again_in_the_lineage() {
    let k = keys(10);
    let d = vec![9u64; 10];
    let (t0, m0) = carry(1, b"s", None, &keyed(&k, &d)).unwrap();
    // revision 1: handle 4 is deleted
    let k1: Vec<Vec<u8>> = k.iter().enumerate().filter(|(i, _)| *i != 4).map(|(_, k)| k.clone()).collect();
    let (t1, m1) = next(&t0, &m0, &keyed(&k1, &[9; 9])).unwrap();
    assert_eq!(t1.header.next_id, 10, "next_id never falls");
    let lineage = t0.header.lineage;
    assert_eq!(t1.resolve(&lineage, 0, StableId::new(4)), Resolution::Gone);
    // revision 2: the same handle is drawn again
    let (t2, _) = next(&t1, &m1, &keyed(&k, &d)).unwrap();
    assert_eq!(t2.header.next_id, 11);
    let again = t2.stable_id(EntityId::new(4).unwrap()).unwrap();
    assert!(again.get() >= t1.header.next_id, "the new entity is at or above the second revision's next_id");
    assert_eq!(again.get(), 10);
    for seen in [0, 1, 2] {
        assert_eq!(t2.resolve(&lineage, seen, StableId::new(4)), Resolution::Gone, "the old id answers Gone");
    }
    assert_eq!(
        t2.changed_at(EntityId::new(4).unwrap()),
        Some(2),
        "a new id is born at the ordinal it was allocated at"
    );
}

#[test]
fn resolve_answers_unknown_for_another_lineage_a_future_id_and_a_future_revision() {
    let k = keys(5);
    let (t0, m0) = carry(1, b"s", None, &keyed(&k, &[0; 5])).unwrap();
    let (t1, _) = next(&t0, &m0, &keyed(&k, &[0; 5])).unwrap();
    let lineage = t1.header.lineage;
    let other = [0xab; 16];
    assert_eq!(t1.resolve(&other, 0, StableId::new(1)), Resolution::Unknown, "another lineage");
    assert_eq!(t1.resolve(&lineage, 0, StableId::new(5)), Resolution::Unknown, "at next_id");
    assert_eq!(t1.resolve(&lineage, 0, StableId::new(u64::MAX)), Resolution::Unknown);
    assert_eq!(
        t1.resolve(&lineage, 2, StableId::new(1)),
        Resolution::Unknown,
        "a revision this artifact has not reached"
    );
    assert_eq!(t1.resolve(&lineage, 1, StableId::new(1)), Resolution::Exact(EntityId::new(1).unwrap()));
}

#[test]
fn two_compiles_from_one_parent_allocate_the_same_ids_and_are_told_apart_by_their_maps() {
    let k = keys(4);
    let (t0, m0) = carry(1, b"s", None, &keyed(&k, &[0; 4])).unwrap();
    let mut a = k.clone();
    a.push(b"only-in-a".to_vec());
    let mut b = k.clone();
    b.push(b"only-in-b".to_vec());
    let (ta, _) = next(&t0, &m0, &keyed(&a, &[0; 5])).unwrap();
    let (tb, _) = next(&t0, &m0, &keyed(&b, &[0; 5])).unwrap();
    assert_eq!((ta.header.ordinal, tb.header.ordinal), (1, 1));
    assert_eq!(ta.header.parent, tb.header.parent);
    assert_eq!(id(&ta, 4), id(&tb, 4), "the same new id goes to different keys: the line is not straight");
    assert_ne!(ta.header.id_map, tb.header.id_map, "which the map digests tell apart");
}

#[test]
fn a_map_that_is_not_the_parents_is_refused_with_ident_07() {
    let k = keys(4);
    let (t0, m0) = carry(1, b"s", None, &keyed(&k, &[0; 4])).unwrap();
    let rule = |r: Result<(IdentityTable, Vec<u8>), IdentityError>| r.unwrap_err().rule();
    let e = keyed(&k, &[0; 4]);
    let mut wrong = m0.clone();
    *wrong.last_mut().unwrap() ^= 1;
    assert_eq!(rule(next(&t0, &wrong, &e)), "IDENT-07", "the digest is not the one the parent names");
    // a map of another lineage, with the digest the parent was made to name
    let (other, other_map) = carry(1, b"other", None, &keyed(&k, &[0; 4])).unwrap();
    let mut header = t0.header.clone();
    header.id_map = other.header.id_map;
    let p = Previous { header: &header, artifact_digest: [1; 32], map: &other_map };
    assert_eq!(carry(1, b"", Some(p), &e).unwrap_err().rule(), "IDENT-07", "another lineage");
    // a map of another scheme
    let (s2, m2) = carry(2, b"s", None, &keyed(&k, &[0; 4])).unwrap();
    let mut header = s2.header.clone();
    header.scheme = 1;
    let p = Previous { header: &header, artifact_digest: [1; 32], map: &m2 };
    assert_eq!(carry(1, b"", Some(p), &e).unwrap_err().rule(), "IDENT-07", "another scheme");
}

#[test]
fn a_key_given_twice_or_over_the_limit_is_refused_with_ident_06() {
    let mut k = keys(3);
    k.push(k[1].clone());
    let e = keyed(&k, &[0; 4]);
    assert_eq!(carry(1, b"s", None, &e).unwrap_err().rule(), "IDENT-06");
    let long = vec![vec![b'x'; MAX_KEY_BYTES + 1]];
    assert_eq!(carry(1, b"s", None, &keyed(&long, &[0])).unwrap_err().rule(), "IDENT-06");
    let edge = vec![vec![b'x'; MAX_KEY_BYTES]];
    carry(1, b"s", None, &keyed(&edge, &[0])).expect("exactly 1 KiB is allowed");
    let empty = vec![Vec::new()];
    assert_eq!(
        carry(1, b"s", None, &keyed(&empty, &[0])).unwrap_err().rule(),
        "IDENT-06",
        "an empty key is no key"
    );
}

#[test]
fn the_map_round_trips_and_a_lost_one_is_rebuilt_from_the_keys_and_the_artifact_ids() {
    let k = keys(50);
    let mut d: Vec<u64> = (0..50).collect();
    let (t0, m0) = carry(1, b"s", None, &keyed(&k, &d)).unwrap();
    d[3] = 99;
    let k1: Vec<Vec<u8>> = k.iter().enumerate().filter(|(i, _)| i % 7 != 0).map(|(_, k)| k.clone()).collect();
    let d1: Vec<u64> = (0..k1.len() as u64).collect();
    let (t1, m1) = next(&t0, &m0, &keyed(&k1, &d1)).unwrap();
    let map = IdMap::decode(&m1).unwrap();
    assert_eq!((map.len(), map.ordinal, map.next_id), (k1.len(), 1, 50));
    assert_eq!(map.to_bytes(), m1, "decode then encode is the identity");
    let rebuilt = id_map(&t1.header, &keyed(&k1, &d1), &t1).unwrap();
    assert_eq!(rebuilt, m1, "the keys are a function of the source and the ids are in the artifact");
    assert_eq!(sha256(&rebuilt), t1.header.id_map);
    for cut in 0..m1.len().min(200) {
        let _ = IdMap::decode(&m1[..cut]);
    }
    assert!(IdMap::decode(&m1[..m1.len() - 1]).is_err());
}

/// A deterministic script of adds, edits, deletes and re-keys, a thousand revisions deep, against a model.
#[test]
fn a_model_of_a_thousand_revisions_never_reuses_an_id_or_lets_next_id_fall() {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut rnd = move |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % n
    };
    // the model: the live key set with each key's digest, and the id each key was given
    let mut live: BTreeMap<Vec<u8>, u64> = (0..40).map(|i| (format!("k{i}").into_bytes(), 0)).collect();
    let mut serial = 40u32;
    let mut retired: BTreeSet<u64> = BTreeSet::new();
    let mut given: BTreeMap<Vec<u8>, u64> = BTreeMap::new();
    let mut prev: Option<(IdentityTable, Vec<u8>)> = None;
    let mut last_next = 0;
    for rev in 0..1000u32 {
        for _ in 0..rnd(6) {
            match rnd(4) {
                0 => {
                    live.insert(format!("k{serial}").into_bytes(), u64::from(rev));
                    serial += 1;
                }
                1 => {
                    if let Some(k) = live.keys().nth(rnd(live.len() as u64) as usize).cloned() {
                        live.insert(k, u64::from(rev) + 1_000);
                    }
                }
                2 if live.len() > 5 => {
                    let k = live.keys().nth(rnd(live.len() as u64) as usize).cloned().unwrap();
                    live.remove(&k);
                }
                _ => {
                    // a re-key: the old key goes and a new one stands in for it
                    if let Some(k) = live.keys().nth(rnd(live.len() as u64) as usize).cloned() {
                        let digest = live.remove(&k).unwrap();
                        live.insert(format!("k{serial}").into_bytes(), digest);
                        serial += 1;
                    }
                }
            }
        }
        let ks: Vec<Vec<u8>> = live.keys().cloned().collect();
        let ds: Vec<u64> = live.values().copied().collect();
        let e = keyed(&ks, &ds);
        let (t, m) = match &prev {
            None => carry(1, b"model", None, &e).unwrap(),
            Some((t, m)) => next(t, m, &e).unwrap(),
        };
        assert!(t.header.next_id >= last_next, "next_id never falls");
        last_next = t.header.next_id;
        let ids: Vec<u64> = (0..ks.len() as u32).map(|e| id(&t, e)).collect();
        assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), ids.len(), "no id is live for two keys");
        for (k, i) in ks.iter().zip(&ids) {
            assert!(!retired.contains(i), "an id that came back after it was retired");
            if let Some(was) = given.get(k) {
                assert_eq!(was, i, "a key that is still there keeps its id");
            }
        }
        let now: BTreeMap<Vec<u8>, u64> = ks.iter().cloned().zip(ids.iter().copied()).collect();
        for (k, i) in &given {
            if !now.contains_key(k) {
                retired.insert(*i);
            }
        }
        given = now;
        prev = Some((t, m));
    }
    let (t, _) = prev.unwrap();
    assert_eq!(t.header.ordinal, 999);
    assert!(retired.len() > 100, "the script deleted and re-keyed a good deal ({})", retired.len());
    for r in &retired {
        assert_eq!(t.resolve(&t.header.lineage, 999, StableId::new(*r)), Resolution::Gone);
    }
}
