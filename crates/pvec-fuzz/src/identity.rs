use pvec_container::identity::{IdentityTable, Keyed, Previous, carry};

/// The identity header and an id page over hostile bytes.
pub fn fuzz_identity_blocks(_data: &[u8]) -> String {
    "stub".to_string()
}

/// The id map over hostile bytes.
pub fn fuzz_id_map(_data: &[u8]) -> String {
    "stub".to_string()
}

/// The carry over a script of revisions.
pub fn fuzz_identity_carry(_data: &[u8]) -> String {
    "stub".to_string()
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
        frame(5, &first, &[]),
        frame(5, &second, &good_page),
        frame(5, &header(0, 5, 9), &[]),
        frame(5, &header(0, 4, 0), &[]),
        frame(5, &header(0, 6, 0), &[]),
        frame(5, &header(1, 4, 9), &good_page),
        frame(5, &second, &page(&[0, 1, 5, 3, 7], &[0, 1, 0, 0, 1])),
        frame(5, &second, &page(&[0, 1, 5, 5, 6], &[0, 1, 0, 0, 1])),
        frame(5, &second, &page(&[0, 1, 5, 3, 6], &[0, 1, 0, 0, 2])),
        frame(5, &second, &good_page[..good_page.len() - 1]),
        frame(5, &second, &[good_page.clone(), vec![0]].concat()),
        frame(5, &second, &[]),
        frame(5, &first, &good_page),
        frame(5, &[], &[]),
        frame(5, &first[..first.len() - 1], &[]),
        frame(5, &[first.clone(), vec![0]].concat(), &[]),
        frame(5, &vec![0xAB; 1_100], &[]),
        frame(5, &vec![0xAB; 1_024], &[]),
        frame(0, &header(0, 0, 0), &[]),
        frame(63, &header(0, 63, 0), &[]),
    ];
    let mut bad_version = first.clone();
    bad_version[0] = 9;
    out.push(frame(5, &bad_version, &[]));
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
