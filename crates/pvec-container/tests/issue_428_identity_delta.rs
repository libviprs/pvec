#![allow(missing_docs)]
mod support;

use pvec_capabilities::{CapabilityId, Declared, Requirement, Version};
use pvec_container::identity::{IDS_PER_PAGE, IdentityTable, Keyed, Previous, carry, encode_header};
use pvec_container::integrity::Integrity;
use pvec_container::limits::Limits;
use pvec_container::negotiate::ReaderCapabilities;
use pvec_container::reader::{ContainerReader, ReadError, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::writer::{ContainerWriter, RawBlock};
use support::art::{self, Art, SEALED, rebuild};
use support::fixtures::mixed;

const N: u32 = IDS_PER_PAGE * 2 + 5;

fn reissue(n: u32, encoding: u16) -> IdentityTable {
    let ks: Vec<Vec<u8>> = (0..n).map(|i| format!("h{i}").into_bytes()).collect();
    let e0: Vec<Keyed<'_>> = ks.iter().map(|k| Keyed { key: k, digest: 0 }).collect();
    let first = carry(1, b"big", None, &e0).unwrap();
    let fresh: Vec<Vec<u8>> = (0..n / 1000).map(|i| format!("n{i}").into_bytes()).collect();
    let mut e1: Vec<Keyed<'_>> = Vec::new();
    for (i, k) in ks.iter().enumerate() {
        if i % 1000 != 999 {
            e1.push(Keyed { key: k, digest: u64::from(i % 5000 == 0) });
        }
    }
    e1.extend(fresh.iter().map(|k| Keyed { key: k, digest: 0 }));
    assert_eq!(e1.len() as u32, n);
    let (mut t, _) = carry(
        1,
        b"",
        Some(Previous { header: &first.0.header, artifact_digest: [1; 32], map: &first.1 }),
        &e1,
    )
    .unwrap();
    t.header.page_encoding = encoding;
    t
}

fn big(t: &IdentityTable) -> Vec<u8> {
    let mut w = ContainerWriter::with_options(support::config(&[], None), SEALED);
    for i in 0..N {
        let f = f64::from(i % 1000);
        w.push_line(art::unit_meta(i, 0), [f, 0.0], [f + 1.0, 2.0]).unwrap();
    }
    w.identity(t.clone()).unwrap();
    w.finish().unwrap()
}

fn open(bytes: Vec<u8>) -> ContainerReader<MemorySource<Vec<u8>>> {
    let cfg = {
        let mut built = ReaderConfig::default();
        built.capabilities = ReaderCapabilities::v1();
        built.limits = Limits::DEFAULT;
        built
    };
    ContainerReader::open(MemorySource::new(bytes), cfg).expect("the file opens")
}

fn id_pages(a: &Art) -> Vec<(u32, u32, u32, u32)> {
    a.entries
        .iter()
        .filter(|e| e.kind == 14)
        .map(|e| (e.count, e.stored_length, e.uncompressed_length, u32::from(e.codec)))
        .collect()
}

#[test]
fn issue_428_a_table_naming_page_encoding_1_reads_back_the_same_table() {
    let t = reissue(N, 1);
    let a = Art::new(big(&t));
    let r = open(a.bytes);
    assert_eq!(r.identity().unwrap().unwrap().page_encoding, 1);
    assert_eq!(r.identity_table().unwrap().unwrap(), t);
}

#[test]
fn issue_428_delta_pages_are_a_fraction_of_the_row_pages_on_a_reissue() {
    let rows = Art::new(big(&reissue(N, 0)));
    let delta = Art::new(big(&reissue(N, 1)));
    let stored = |a: &Art| id_pages(a).iter().map(|p| u64::from(p.1)).sum::<u64>();
    let (r, d) = (stored(&rows), stored(&delta));
    assert!(d * 5 < r, "delta {d} bytes against rows {r}");
    assert!((d as f64) / f64::from(N) < 0.5, "{d} bytes for {N} entities is not under half a byte an entity");
}

#[test]
fn issue_428_page_encoding_0_is_still_twelve_bytes_a_row_before_the_codec() {
    let rows = id_pages(&Art::new(big(&reissue(N, 0))));
    assert_eq!(rows.iter().map(|p| p.0).collect::<Vec<_>>(), [IDS_PER_PAGE, IDS_PER_PAGE, 5]);
    assert!(rows.iter().all(|p| p.2 == p.0 * 12));
    let delta = id_pages(&Art::new(big(&reissue(N, 1))));
    assert!(delta.iter().all(|p| p.2 < p.0 * 12), "{delta:?}");
}

fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

fn varint(mut v: u64, out: &mut Vec<u8>) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7F) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn deltas(values: &[u64], out: &mut Vec<u8>) {
    let mut prev = 0u64;
    let mut groups: Vec<(i64, u64)> = Vec::new();
    for v in values {
        let d = v.wrapping_sub(prev) as i64;
        prev = *v;
        match groups.last_mut() {
            Some((g, n)) if *g == d => *n += 1,
            _ => groups.push((d, 1)),
        }
    }
    for (d, n) in groups {
        varint(zigzag(d), out);
        varint(n, out);
    }
}

fn delta_page(ids: &[u64], changed: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    deltas(ids, &mut b);
    deltas(&changed.iter().map(|c| u64::from(*c)).collect::<Vec<_>>(), &mut b);
    b
}

fn small() -> IdentityTable {
    let mut t = reissue_small();
    t.header.page_encoding = 1;
    t
}

fn reissue_small() -> IdentityTable {
    let ks: Vec<Vec<u8>> = (0..142).map(|i| format!("h{i}").into_bytes()).collect();
    let e0: Vec<Keyed<'_>> = ks.iter().map(|k| Keyed { key: k, digest: 0 }).collect();
    let first = carry(5, b"plan", None, &e0).unwrap();
    let mut e1: Vec<Keyed<'_>> =
        ks.iter().filter(|k| k.as_slice() != b"h3").map(|k| Keyed { key: k, digest: 0 }).collect();
    e1[40].digest = 1;
    e1.push(Keyed { key: b"fresh", digest: 0 });
    carry(5, b"", Some(Previous { header: &first.0.header, artifact_digest: [9; 32], map: &first.1 }), &e1)
        .unwrap()
        .0
}

fn blk(kind: u16, cell: u32, count: u32, stored: Vec<u8>) -> RawBlock {
    RawBlock {
        kind,
        subtype: 0,
        cell,
        count,
        bounds: None,
        flags: 0,
        codec: 0,
        capability: 30,
        uncompressed_length: stored.len() as u32,
        stored,
    }
}

fn crafted(t: &IdentityTable, page: Vec<u8>) -> Vec<u8> {
    let base = art::from_input_with(&mixed(), SEALED);
    rebuild(&base, Integrity::Full, |m, all| {
        m.capabilities.push(Declared {
            id: CapabilityId::new(30),
            requirement: Requirement::Optional,
            version: Version::new(1, 0, 0),
        });
        m.capabilities.sort_by_key(|d| d.id);
        all.push(blk(13, 0, 1, encode_header(&t.header)));
        all.push(blk(14, 0, 142, page));
    })
    .bytes
}

fn columns(t: &IdentityTable) -> (Vec<u64>, Vec<u32>) {
    let entities = (0..142).map(|e| pvec_entity::EntityId::new(e).unwrap());
    let ids = entities.clone().map(|e| t.stable_id(e).unwrap().get()).collect();
    let changed = entities.map(|e| t.changed_at(e).unwrap()).collect();
    (ids, changed)
}

#[test]
fn issue_428_the_layout_is_a_zigzag_varint_delta_of_the_ids_then_of_the_revisions() {
    let t = small();
    let (ids, changed) = columns(&t);
    let r = open(crafted(&t, delta_page(&ids, &changed)));
    assert_eq!(r.identity_table().unwrap().unwrap(), t);
}

#[test]
fn issue_428_a_delta_page_that_is_not_exactly_two_columns_of_count_values_is_refused() {
    let t = small();
    let (ids, changed) = columns(&t);
    let good = delta_page(&ids, &changed);
    let mut long = good.clone();
    long.push(0);
    let short = good[..good.len() - 1].to_vec();
    let mut overlong = Vec::new();
    overlong.extend(std::iter::repeat_n(0xFFu8, 10));
    overlong.push(0x7F);
    overlong.extend_from_slice(&good);
    let rows_bytes: Vec<u8> = ids
        .iter()
        .flat_map(|i| i.to_le_bytes())
        .chain(changed.iter().flat_map(|c| c.to_le_bytes()))
        .collect();
    let mut past = Vec::new();
    varint(zigzag(1), &mut past);
    varint(143, &mut past);
    let mut zero = Vec::new();
    varint(zigzag(1), &mut zero);
    varint(0, &mut zero);
    for (name, page) in [
        ("a byte too many", long),
        ("a byte too few", short),
        ("an overlong varint", overlong),
        ("a run past the count", past),
        ("a run of nothing", zero),
        ("row bytes", rows_bytes),
    ] {
        let r = open(crafted(&t, page));
        match r.identity_table() {
            Err(ReadError::Identity(e)) => assert_eq!(e.rule(), "IDENT-03", "{name}"),
            other => panic!("{name}: {other:?}"),
        }
        r.identity().expect("the header still reads");
    }
}

#[test]
fn issue_428_a_revision_that_carries_every_id_opens_under_the_browser_ratio() {
    let ks: Vec<Vec<u8>> = (0..N).map(|i| format!("h{i}").into_bytes()).collect();
    let e: Vec<Keyed<'_>> = ks.iter().map(|k| Keyed { key: k, digest: 0 }).collect();
    let first = carry(1, b"big", None, &e).unwrap();
    let (mut t, _) = carry(
        1,
        b"",
        Some(Previous { header: &first.0.header, artifact_digest: [1; 32], map: &first.1 }),
        &e,
    )
    .unwrap();
    t.header.page_encoding = 1;
    let cfg = {
        let mut built = ReaderConfig::default();
        built.capabilities = ReaderCapabilities::v1();
        built.limits = Limits::BROWSER;
        built
    };
    let r = ContainerReader::open(MemorySource::new(big(&t)), cfg).expect("the file opens");
    assert_eq!(r.identity_table().unwrap().unwrap(), t);
}
