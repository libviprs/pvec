#![allow(missing_docs)]

mod support;

use pvec_container::identity::{
    IDS_PER_PAGE, IdentityError, IdentityHeader, IdentityTable, Keyed, Previous, carry,
};
use pvec_container::identity_spill::{CarryError, MapRead, PreviousStream, SpillCarry, SpilledIdentity};
use pvec_container::integrity::sha256;
use pvec_container::reader::{ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::spill::{KeySorter, SpillError, Store};
use pvec_container::writer::ContainerWriter;
use pvec_entity::EntityId;
use std::io::Cursor;
use std::path::PathBuf;
use support::art::{self, SEALED};
use support::{VecSink, config};

struct Memory(Cursor<Vec<u8>>);

impl MapRead for Memory {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, SpillError> {
        Ok(std::io::Read::read(&mut self.0, out).unwrap())
    }
}

const N: u32 = IDS_PER_PAGE + 300;
const SCHEME: u16 = 7;

fn root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pvec404-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn key(i: u32) -> Vec<u8> {
    format!("h{i:07}").into_bytes()
}

struct Revision {
    keys: Vec<Vec<u8>>,
    digests: Vec<u64>,
}

fn first() -> Revision {
    Revision { keys: (0..N).map(key).collect(), digests: vec![1; N as usize] }
}

fn second() -> Revision {
    let mut keys: Vec<Vec<u8>> = Vec::new();
    let mut digests = Vec::new();
    for i in (0..N).rev() {
        if i % 7 == 3 {
            continue;
        }
        keys.push(key(i));
        digests.push(if i % 5 == 0 { 2 } else { 1 });
    }
    for i in 0..400 {
        keys.push(format!("new{i:04}").into_bytes());
        digests.push(1);
    }
    Revision { keys, digests }
}

fn keyed(r: &Revision) -> Vec<Keyed<'_>> {
    r.keys.iter().zip(&r.digests).map(|(k, d)| Keyed { key: k, digest: *d }).collect()
}

fn memory_file(table: &IdentityTable, map: Option<&[u8]>) -> Vec<u8> {
    let mut w = ContainerWriter::with_options(config(&[], None), SEALED);
    for i in 0..table.len() as u32 {
        let f = f64::from(i % 1000);
        w.push_line(art::unit_meta(i, 0), [f, 0.0], [f + 1.0, 2.0]).unwrap();
    }
    w.identity(table.clone()).unwrap();
    if let Some(map) = map {
        w.identity_map(map.to_vec());
    }
    w.finish().unwrap()
}

fn spilled_file(identity: SpilledIdentity, entities: u32, store: &Store) -> Vec<u8> {
    let mut w = pvec_container::spill_writer::SpillWriter::with_options(
        config(&[], None),
        SEALED,
        std::sync::Arc::clone(store),
        1 << 20,
    )
    .unwrap();
    for i in 0..entities {
        let f = f64::from(i % 1000);
        w.push_line(art::unit_meta(i, 0), [f, 0.0], [f + 1.0, 2.0]).unwrap();
    }
    w.identity_spilled(identity);
    let mut out = VecSink::default();
    w.finish_to(&mut out).unwrap();
    out.0
}

fn spill_carry(
    r: &Revision,
    store: &Store,
    budget: usize,
    previous: Option<(&IdentityHeader, [u8; 32], &[u8])>,
    embed: bool,
) -> Result<(SpilledIdentity, Vec<u8>), CarryError> {
    let previous = previous.map(|(h, digest, map)| PreviousStream {
        header: h.clone(),
        artifact_digest: digest,
        map: Box::new(Memory(Cursor::new(map.to_vec()))),
    });
    let mut c = SpillCarry::new(Store::clone(store), budget, SCHEME, b"lineage", previous, embed);
    for (i, (k, d)) in r.keys.iter().zip(&r.digests).enumerate() {
        c.push(EntityId::new(i as u32).unwrap(), k, *d)?;
    }
    let mut map = Vec::new();
    let identity = c.finish(&mut map)?;
    Ok((identity, map))
}

fn reader(bytes: Vec<u8>) -> ContainerReader<MemorySource<Vec<u8>>> {
    ContainerReader::open(MemorySource::new(bytes), ReaderConfig::default()).unwrap()
}

#[test]
fn issue_404_a_spilled_first_revision_is_the_in_memory_one_byte_for_byte() {
    let dir = root("first");
    let store = support::store(&dir);
    let r = first();
    let (table, map) = carry(SCHEME, b"lineage", None, &keyed(&r)).unwrap();
    let (identity, spilled_map) = spill_carry(&r, &store, 16_000, None, false).unwrap();
    assert_eq!(spilled_map, map);
    assert_eq!(identity.header, table.header);
    assert_eq!(spilled_file(identity, N, &store), memory_file(&table, None));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_404_a_spilled_later_revision_is_the_in_memory_one_byte_for_byte() {
    let dir = root("second");
    let store = support::store(&dir);
    let (r1, r2) = (first(), second());
    let (t1, m1) = carry(SCHEME, b"lineage", None, &keyed(&r1)).unwrap();
    let previous = Previous { header: &t1.header, artifact_digest: [9; 32], map: &m1 };
    let (t2, m2) = carry(SCHEME, b"", Some(previous), &keyed(&r2)).unwrap();
    let entities = r2.keys.len() as u32;
    for budget in [16_000usize, 400_000, 1 << 30] {
        let (identity, map) =
            spill_carry(&r2, &store, budget, Some((&t1.header, [9; 32], &m1)), false).unwrap();
        assert_eq!(map, m2, "budget {budget}");
        assert_eq!(identity.header, t2.header, "budget {budget}");
        assert_eq!(spilled_file(identity, entities, &store), memory_file(&t2, None), "budget {budget}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_404_the_embedded_map_is_in_the_file_and_the_same_from_either_carry() {
    let dir = root("embed");
    let store = support::store(&dir);
    let (r1, r2) = (first(), second());
    let (t1, m1) = carry(SCHEME, b"lineage", None, &keyed(&r1)).unwrap();
    let previous = Previous { header: &t1.header, artifact_digest: [9; 32], map: &m1 };
    let (t2, m2) = carry(SCHEME, b"", Some(previous), &keyed(&r2)).unwrap();
    let in_memory = memory_file(&t2, Some(&m2));
    let (identity, _) = spill_carry(&r2, &store, 16_000, Some((&t1.header, [9; 32], &m1)), true).unwrap();
    let spilled = spilled_file(identity, r2.keys.len() as u32, &store);
    assert_eq!(spilled, in_memory);
    let r = reader(in_memory);
    assert_eq!(r.identity().unwrap().unwrap().flags & 8, 8);
    let mut kept = Vec::new();
    assert_eq!(r.identity_map_to(&mut kept).unwrap(), Some(m2.len() as u64));
    assert_eq!(kept, m2);
    assert_eq!(sha256(&kept), r.identity().unwrap().unwrap().id_map);
    let plain = reader(memory_file(&t2, None));
    assert_eq!(plain.identity_map_to(&mut Vec::new()).unwrap(), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_404_a_map_that_is_not_the_one_the_header_names_is_refused_at_the_seal() {
    let r = first();
    let (t, map) = carry(SCHEME, b"lineage", None, &keyed(&r)).unwrap();
    let mut other = map.clone();
    let last = other.len() - 1;
    other[last] ^= 1;
    let mut w = ContainerWriter::with_options(config(&[], None), SEALED);
    for i in 0..N {
        w.push_line(art::unit_meta(i, 0), [0.0, 0.0], [1.0, 2.0]).unwrap();
    }
    w.identity(t).unwrap();
    w.identity_map(other);
    let err = w.finish().unwrap_err();
    assert_eq!(err.to_string().split(':').next(), Some("WRT-20"), "{err}");
    assert!(err.to_string().contains("IDENT-07"), "{err}");
}

#[test]
fn issue_404_a_header_that_claims_a_map_the_file_does_not_hold_is_ident_12() {
    let r = first();
    let (t, _) = carry(SCHEME, b"lineage", None, &keyed(&r)).unwrap();
    let mut header = t.header.clone();
    header.flags |= 8;
    let claiming = IdentityTable::first(header, N).unwrap();
    let err = reader(memory_file(&claiming, None)).identity_map_to(&mut Vec::new()).unwrap_err();
    assert_eq!(err.rule(), "IDENT-12", "{err}");
    assert_eq!(IdentityError::EmbeddedMap.rule(), "IDENT-12");
}

#[test]
fn issue_404_a_key_given_twice_or_out_of_bounds_is_ident_06() {
    let dir = root("keys");
    let store = support::store(&dir);
    let mut c = SpillCarry::new(Store::clone(&store), 1 << 20, SCHEME, b"s", None, false);
    c.push(EntityId::new(0).unwrap(), b"a", 1).unwrap();
    c.push(EntityId::new(1).unwrap(), b"a", 1).unwrap();
    assert!(matches!(c.finish(&mut Vec::new()), Err(CarryError::Identity(IdentityError::Key))));
    let mut c = SpillCarry::new(Store::clone(&store), 1 << 20, SCHEME, b"s", None, false);
    assert!(matches!(
        c.push(EntityId::new(0).unwrap(), b"", 1),
        Err(CarryError::Identity(IdentityError::Key))
    ));
    assert!(matches!(
        c.push(EntityId::new(0).unwrap(), &[b'k'; 1025], 1),
        Err(CarryError::Identity(IdentityError::Key))
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_404_entities_that_do_not_run_from_zero_to_n_minus_one_are_ident_08() {
    let dir = root("dense");
    let store = support::store(&dir);
    let mut c = SpillCarry::new(Store::clone(&store), 1 << 20, SCHEME, b"s", None, false);
    c.push(EntityId::new(0).unwrap(), b"a", 1).unwrap();
    c.push(EntityId::new(2).unwrap(), b"b", 1).unwrap();
    assert!(matches!(c.finish(&mut Vec::new()), Err(CarryError::NotDense)));
    let mut c = SpillCarry::new(Store::clone(&store), 1 << 20, SCHEME, b"s", None, false);
    c.push(EntityId::new(0).unwrap(), b"a", 1).unwrap();
    c.push(EntityId::new(0).unwrap(), b"b", 1).unwrap();
    assert!(matches!(c.finish(&mut Vec::new()), Err(CarryError::NotDense)));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_404_a_previous_map_that_is_not_the_parents_is_ident_07() {
    let dir = root("wrong");
    let store = support::store(&dir);
    let r = first();
    let (t, map) = carry(SCHEME, b"lineage", None, &keyed(&r)).unwrap();
    let wrong = |map: &[u8], h: &IdentityHeader| {
        let rejected = spill_carry(&r, &store, 1 << 20, Some((h, [1; 32], map)), false);
        matches!(rejected, Err(CarryError::Identity(IdentityError::WrongMap)))
    };
    let mut flipped = map.clone();
    let mid = flipped.len() / 2;
    flipped[mid] ^= 0x20;
    assert!(wrong(&flipped, &t.header), "a map that is not the one the header names by digest");
    assert!(wrong(&map[..map.len() - 3], &t.header), "a map that ends early");
    let mut longer = map.clone();
    longer.push(0);
    assert!(wrong(&longer, &t.header), "a map with a byte after its end");
    let mut other_scheme = t.header.clone();
    other_scheme.scheme += 1;
    assert!(wrong(&map, &other_scheme), "another scheme");
    let mut other_lineage = t.header.clone();
    other_lineage.lineage[0] ^= 1;
    assert!(wrong(&map, &other_lineage), "another lineage");
    assert!(!wrong(&map, &t.header), "the parent's own map is taken");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_404_a_previous_map_that_fails_to_read_is_the_readers_error() {
    struct Failing;
    impl MapRead for Failing {
        fn read(&mut self, _: &mut [u8]) -> Result<usize, SpillError> {
            Err(SpillError::corrupt("the disk went"))
        }
    }
    let dir = root("io");
    let store = support::store(&dir);
    let r = first();
    let (t, _) = carry(SCHEME, b"lineage", None, &keyed(&r)).unwrap();
    let previous = PreviousStream { header: t.header, artifact_digest: [1; 32], map: Box::new(Failing) };
    let mut c = SpillCarry::new(Store::clone(&store), 1 << 20, SCHEME, b"s", Some(previous), false);
    c.push(EntityId::new(0).unwrap(), b"a", 1).unwrap();
    let err = c.finish(&mut Vec::new()).unwrap_err();
    assert!(matches!(err, CarryError::Map(_)), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_404_the_key_sorter_agrees_with_a_stable_sort_at_every_budget() {
    let dir = root("sorter");
    let store = support::store(&dir);
    let mut seed = 7u64;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        seed >> 33
    };
    let records: Vec<(Vec<u8>, Vec<u8>)> = (0..3000u32)
        .map(|i| {
            let len = (next() % 5 + 1) as usize;
            let key: Vec<u8> = (0..len).map(|_| (next() % 4) as u8).collect();
            (key, i.to_le_bytes().to_vec())
        })
        .collect();
    let mut expected = records.clone();
    expected.sort_by(|a, b| a.0.cmp(&b.0));
    for budget in [0usize, 700, 5_000, 1 << 30] {
        let mut sorter = KeySorter::new(&store, budget);
        for (k, p) in &records {
            sorter.push(k.clone(), p.clone()).unwrap();
        }
        let got: Vec<(Vec<u8>, Vec<u8>)> = sorter.finish().unwrap().map(Result::unwrap).collect();
        assert_eq!(got, expected, "budget {budget}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
