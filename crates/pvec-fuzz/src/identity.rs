use crate::layout::Layout;
use pvec_container::identity::{
    IDENTITY_HEADER_KIND, IDENTITY_IDS_KIND, IdMap, IdentityTable, Keyed, Previous, Resolution, carry,
};
use pvec_container::integrity::{Integrity, sha256};
use pvec_container::reader::{ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::writer::{ContainerWriter, EntityMeta, RawBlock, WriterConfig, assemble};
use pvec_container::{Bounds, LengthUnit, Metadata};
use pvec_entity::{EntityId, StableId};
use std::collections::{BTreeMap, BTreeSet};

/// The identity header and an id page over hostile bytes: the section is refused whole with its rule or every id it holds is sound, and the file opens either way.
pub fn fuzz_identity_blocks(data: &[u8]) -> String {
    let Some((head, rest)) = data.split_at_checked(3) else {
        return "short".to_string();
    };
    let entities = u32::from(head[0] % 63) + 1;
    let header_len = usize::from(u16::from_le_bytes([head[1], head[2]]));
    let Some((header, page)) = rest.split_at_checked(header_len) else {
        return "short".to_string();
    };
    let bytes = {
        let mut w = ContainerWriter::new(WriterConfig {
            unit: LengthUnit::Millimetre,
            metadata: Metadata {
                producer_id: "pvec-fuzz".into(),
                producer_version: "identity".into(),
                corpus_revision: None,
            },
            bounds: None,
            capabilities: Vec::new(),
        });
        let bounds = Bounds { min: [0.0, 0.0], max: [1.0, 1.0] };
        for i in 0..entities {
            let id = EntityId::new(i).expect("a small id");
            w.push_line(EntityMeta { id, style: 0, cell: 0, bounds }, [0.0, 0.0], [1.0, 1.0])
                .expect("a line");
        }
        let keys: Vec<Vec<u8>> = (0..entities).map(|i| i.to_le_bytes().to_vec()).collect();
        let keyed: Vec<Keyed<'_>> = keys.iter().map(|k| Keyed { key: k, digest: 1 }).collect();
        let (table, _) = carry(5, b"fuzz", None, &keyed).expect("a first revision");
        w.identity(&table).expect("identity");
        w.finish().expect("a file")
    };
    let layout = Layout::of(&bytes).expect("the base lays out");
    let mut blocks: Vec<RawBlock> = Vec::new();
    for (i, e) in layout.entries.iter().enumerate() {
        let stored = layout.stored(&bytes, i).expect("the base is whole").to_vec();
        let stored = if e.kind == IDENTITY_HEADER_KIND { header.to_vec() } else { stored };
        blocks.push(RawBlock {
            kind: e.kind,
            subtype: e.subtype,
            cell: e.cell,
            count: e.count,
            bounds: e.bounds,
            flags: e.flags,
            codec: e.codec,
            capability: e.capability,
            uncompressed_length: stored.len() as u32,
            stored,
        });
    }
    if !page.is_empty() {
        blocks.push(RawBlock {
            kind: IDENTITY_IDS_KIND,
            subtype: 0,
            cell: 0,
            count: entities,
            bounds: None,
            flags: 0,
            codec: 0,
            capability: 30,
            uncompressed_length: page.len() as u32,
            stored: page.to_vec(),
        });
    }
    let file = match assemble(layout.manifest.clone(), &blocks, Integrity::Full) {
        Ok(f) => f,
        Err(e) => return e.rule().to_string(),
    };
    let reader = ContainerReader::open(MemorySource::new(file), ReaderConfig::default())
        .expect("identity bytes the section refuses never refuse the file");
    assert_eq!(reader.entries().len(), blocks.len());
    match reader.identity_table() {
        Err(e) => e.rule(),
        Ok(None) => "none".to_string(),
        Ok(Some(table)) => {
            assert_eq!(table.len(), entities as usize);
            let next_id = table.header.next_id;
            let mut seen = BTreeSet::new();
            for i in 0..entities {
                let e = EntityId::new(i).expect("a small id");
                let id = table.stable_id(e).expect("an id for every entity");
                assert!(id.get() < next_id, "an id at or above next_id");
                assert!(seen.insert(id.get()), "an id held by two entities");
                assert!(table.changed_at(e).expect("a revision") <= table.header.ordinal);
                if table.header.ordinal == 0 {
                    assert_eq!(id.get(), u64::from(i));
                }
                assert_eq!(
                    table.resolve(&table.header.lineage, table.header.ordinal, id),
                    Resolution::Exact(e)
                );
            }
            "ok".to_string()
        }
    }
}

/// The id map over hostile bytes: refused by rule, or a map whose bytes are the ones that encode it.
pub fn fuzz_id_map(data: &[u8]) -> String {
    let map = match IdMap::decode(data) {
        Ok(m) => m,
        Err(e) => return e.rule().to_string(),
    };
    assert_eq!(map.to_bytes(), data, "a map that parses is not the map that encodes");
    assert!(map.len() * 22 + 40 <= data.len(), "more keys than the bytes can hold");
    assert_eq!(IdMap::decode(&map.to_bytes()).as_ref(), Ok(&map));
    "ok".to_string()
}

/// The carry over a script of revisions: no id live for two keys, no retired id back, next_id never lower, and a previous map that is not the parent's refused with IDENT-07.
pub fn fuzz_identity_carry(data: &[u8]) -> String {
    let Some((head, script)) = data.split_at_checked(2) else {
        return "short".to_string();
    };
    if head[0] & 0x80 != 0 {
        let keys: Vec<Vec<u8>> = (0..(head[1] % 8) + 1).map(|k| vec![k + 1]).collect();
        let keyed: Vec<Keyed<'_>> = keys.iter().map(|k| Keyed { key: k, digest: 1 }).collect();
        let (table, map) = carry(5, b"fuzz", None, &keyed).expect("a first revision");
        let mut other = map.clone();
        for (i, b) in script.iter().take(8).enumerate() {
            let at = (usize::from(*b) + i * 7) % other.len();
            other[at] ^= 1 << (i % 8);
        }
        let previous = Previous { header: &table.header, artifact_digest: [1; 32], map: &other };
        return match carry(5, b"fuzz", Some(previous), &keyed) {
            Ok(_) => {
                assert_eq!(other, map, "a previous map that is not the parent's was accepted");
                "ok".to_string()
            }
            Err(e) => {
                assert!(other != map || e.rule() == "IDENT-06", "the parent's own map was refused");
                e.rule().to_string()
            }
        };
    }
    let alphabet = u64::from(head[1] % 48) + 1;
    let mut byte = script.iter().copied();
    let mut next = move || byte.next();
    let mut previous: Option<(IdentityTable, Vec<u8>)> = None;
    let mut live: BTreeMap<Vec<u8>, StableId> = BTreeMap::new();
    let mut retired: BTreeSet<u64> = BTreeSet::new();
    let mut next_id = 0;
    let mut word = "ok";
    for _ in 0..(head[0] % 6) + 1 {
        let mut chosen: BTreeMap<Vec<u8>, u64> = BTreeMap::new();
        let Some(count) = next() else { break };
        for _ in 0..count % 40 {
            let (Some(k), Some(d)) = (next(), next()) else { break };
            chosen.insert(vec![k % alphabet as u8 + 1], u64::from(d % 3));
        }
        let keyed: Vec<Keyed<'_>> = chosen.iter().map(|(k, d)| Keyed { key: k, digest: *d }).collect();
        let prev =
            previous.as_ref().map(|(t, m)| Previous { header: &t.header, artifact_digest: [1; 32], map: m });
        let (table, map) = match carry(5, b"fuzz", prev, &keyed) {
            Ok(r) => r,
            Err(e) => return e.rule().to_string(),
        };
        assert!(table.header.next_id >= next_id, "next_id fell");
        next_id = table.header.next_id;
        let mut ids = BTreeSet::new();
        let mut now: BTreeMap<Vec<u8>, StableId> = BTreeMap::new();
        for (i, k) in chosen.keys().enumerate() {
            let id = table.stable_id(EntityId::new(i as u32).expect("a small id")).expect("an id");
            assert!(ids.insert(id.get()), "an id is live for two keys");
            assert!(!retired.contains(&id.get()), "a retired id came back");
            match live.get(k) {
                Some(was) => assert_eq!(*was, id, "a key lost its id"),
                None => assert!(
                    previous.is_none() || id.get() >= previous.as_ref().map_or(0, |p| p.0.header.next_id)
                ),
            }
            now.insert(k.clone(), id);
        }
        for (k, id) in &live {
            if !now.contains_key(k) {
                retired.insert(id.get());
                word = "retired";
            }
        }
        for id in &retired {
            assert_eq!(table.resolve(&table.header.lineage, 0, StableId::new(*id)), Resolution::Gone);
        }
        let decoded = IdMap::decode(&map).expect("the map a compile writes parses");
        assert_eq!(decoded.len(), chosen.len());
        assert_eq!(table.header.id_map, sha256(&map));
        live = now;
        previous = Some((table, map));
    }
    word.to_string()
}

pub fn identity_blocks_inputs() -> Vec<Vec<u8>> {
    let frame = |entities: u8, header: &[u8], page: &[u8]| {
        let mut v = vec![entities];
        v.extend_from_slice(&(header.len() as u16).to_le_bytes());
        v.extend_from_slice(header);
        v.extend_from_slice(page);
        v
    };
    let header = |ordinal: u32, next_id: u64, parent: u8| {
        let mut b = vec![1, 0, 5, 0];
        b.extend_from_slice(&ordinal.to_le_bytes());
        b.extend_from_slice(&next_id.to_le_bytes());
        b.extend_from_slice(&[7; 16]);
        b.extend_from_slice(&[parent; 32]);
        b.extend_from_slice(&[3; 32]);
        b.extend_from_slice(&[0; 32]);
        b
    };
    let page = |ids: &[u64], changed: &[u32]| {
        let mut b: Vec<u8> = ids.iter().flat_map(|i| i.to_le_bytes()).collect();
        b.extend(changed.iter().flat_map(|c| c.to_le_bytes()));
        b
    };
    let first = header(0, 5, 0);
    let second = header(1, 7, 9);
    let good_page = page(&[0, 1, 5, 3, 6], &[0, 1, 0, 0, 1]);
    let mut out = vec![
        frame(4, &first, &[]),
        frame(4, &second, &good_page),
        frame(4, &header(0, 5, 9), &[]),
        frame(4, &header(0, 4, 0), &[]),
        frame(4, &header(0, 6, 0), &[]),
        frame(4, &header(1, 4, 9), &good_page),
        frame(4, &second, &page(&[0, 1, 5, 3, 7], &[0, 1, 0, 0, 1])),
        frame(4, &second, &page(&[0, 1, 5, 5, 6], &[0, 1, 0, 0, 1])),
        frame(4, &second, &page(&[0, 1, 5, 3, 6], &[0, 1, 0, 0, 2])),
        frame(4, &second, &good_page[..good_page.len() - 1]),
        frame(4, &second, &[good_page.clone(), vec![0]].concat()),
        frame(4, &second, &[]),
        frame(4, &first, &good_page),
        frame(4, &[], &[]),
        frame(4, &first[..first.len() - 1], &[]),
        frame(4, &[first.clone(), vec![0]].concat(), &[]),
        frame(4, &vec![0xAB; 1_100], &[]),
        frame(4, &vec![0xAB; 1_024], &[]),
        frame(0, &header(0, 1, 0), &[]),
        frame(62, &header(0, 63, 0), &[]),
    ];
    let mut bad_version = first.clone();
    bad_version[0] = 9;
    out.push(frame(4, &bad_version, &[]));
    out.push(Vec::new());
    out.push(vec![1, 2]);
    out
}

pub fn id_map_inputs() -> Vec<Vec<u8>> {
    let keyed = |keys: &[&[u8]]| -> Vec<(Vec<u8>, u64)> {
        keys.iter().enumerate().map(|(i, k)| (k.to_vec(), i as u64 % 2)).collect()
    };
    let make = |keys: &[(Vec<u8>, u64)], previous: Option<&(IdentityTable, Vec<u8>)>| {
        let entities: Vec<Keyed<'_>> = keys.iter().map(|(k, d)| Keyed { key: k, digest: *d }).collect();
        let prev = previous.map(|(t, m)| Previous { header: &t.header, artifact_digest: [2; 32], map: m });
        carry(5, b"seed", prev, &entities).expect("a seed carry")
    };
    let a = make(&keyed(&[b"a", b"b", b"c"]), None);
    let b = make(&keyed(&[b"a", b"c", b"d", b"zz"]), Some(&a));
    let empty = make(&[], None);
    let mut out = Vec::new();
    for (_, map) in [&a, &b, &empty] {
        out.push(map.clone());
        out.push(map[..map.len() - 1].to_vec());
        out.push([map.clone(), vec![0]].concat());
        out.push(map[..39.min(map.len())].to_vec());
        for at in [0, 4, 6, 8, 12, 20, 36, 40, 42] {
            if at < map.len() {
                let mut m = map.clone();
                m[at] ^= 0xFF;
                out.push(m);
            }
        }
        if map.len() > 70 {
            let mut swapped = map.clone();
            let (x, y) = (40 + 2, 40 + 2 + 1 + 20 + 2);
            swapped.swap(x, y);
            out.push(swapped);
            let mut empty_key = map.clone();
            empty_key[40] = 0;
            empty_key[41] = 0;
            out.push(empty_key);
            let mut long_key = map.clone();
            long_key[40..42].copy_from_slice(&2_000u16.to_le_bytes());
            out.push(long_key);
            let mut count = map.clone();
            count[36..40].copy_from_slice(&u32::MAX.to_le_bytes());
            out.push(count);
        }
    }
    out.push(Vec::new());
    out
}

pub fn identity_carry_inputs() -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for revisions in 0u8..6 {
        for alphabet in [0u8, 3, 47] {
            let mut v = vec![revisions, alphabet];
            for r in 0..=revisions {
                v.push(12);
                for k in 0..12u8 {
                    v.push(k.wrapping_mul(5).wrapping_add(r * 3));
                    v.push(k.wrapping_add(r));
                }
            }
            out.push(v);
        }
    }
    for script in [vec![], vec![200, 1, 2, 3, 4], vec![3, 255, 255, 255, 255, 255, 255, 255]] {
        for head in [[0x80u8, 0], [0x80, 3], [0x85, 7]] {
            out.push([head.to_vec(), script.clone()].concat());
        }
    }
    out.push(Vec::new());
    out.push(vec![0]);
    out
}
