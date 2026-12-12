//! Issue #347 (E3.8, EPIC E): the identity section in the file. Capability 30 owns kind 13 (the header, read on first
//! use, under 200 bytes, held to LIMIT-20) and kind 14 (the id pages, one per 32,768 entity ids, from the second revision
//! on). A reader without 30 skips both and reads the same geometry; a section that breaks a rule is skipped as a whole,
//! with the rule, and the geometry opens.

mod support;

use pvec_capabilities::{CapabilityId, Declared, FORMAT_VERSION, Requirement, Version};
use pvec_container::identity::{
    IDENTITY_HEADER_KIND, IDENTITY_IDS_KIND, IDS_PER_PAGE, IdentityHeader, IdentityTable, Keyed,
    MAX_IDENTITY_HEADER_BYTES, Previous, Resolution, carry, decode_header, encode_header,
};
use pvec_container::integrity::Integrity;
use pvec_container::limits::{LimitKind, Limits};
use pvec_container::negotiate::{
    CAPABILITY_OWNED_KINDS, Effect, Outcome, ReaderCapabilities, SkipReason, negotiate,
};
use pvec_container::reader::{BlockId, ContainerReader, ReadError, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::writer::{ContainerWriter, RawBlock, WriteError};
use pvec_entity::{EntityId, StableId};
use support::art::{self, Art, SEALED, rebuild};
use support::fixtures::mixed;

const ENTITIES: u32 = 142;

fn cap(id: u32) -> CapabilityId {
    CapabilityId::new(id)
}

fn keys(n: u32) -> Vec<Vec<u8>> {
    (0..n).map(|i| format!("h{i}").into_bytes()).collect()
}

/// The first revision of a lineage over `n` entities, and the second with entity 9 edited and entity 3 deleted (the
/// last entity of the second is a new one, so the entity count is the same).
fn revisions(n: u32) -> ((IdentityTable, Vec<u8>), (IdentityTable, Vec<u8>)) {
    let k0 = keys(n);
    let d0 = vec![1u64; n as usize];
    let first = carry(
        5,
        b"plan",
        None,
        &k0.iter().zip(&d0).map(|(k, d)| Keyed { key: k, digest: *d }).collect::<Vec<_>>(),
    )
    .unwrap();
    let mut k1: Vec<Vec<u8>> =
        k0.iter().enumerate().filter(|(i, _)| *i != 3).map(|(_, k)| k.clone()).collect();
    k1.push(b"new-one".to_vec());
    let d1: Vec<u64> = k1.iter().map(|k| if k == b"h9" { 2 } else { 1 }).collect();
    let e1: Vec<Keyed<'_>> = k1.iter().zip(&d1).map(|(k, d)| Keyed { key: k, digest: *d }).collect();
    let second = carry(
        5,
        b"",
        Some(Previous { header: &first.0.header, artifact_digest: [9; 32], map: &first.1 }),
        &e1,
    )
    .unwrap();
    (first, second)
}

fn open(bytes: Vec<u8>, caps: ReaderCapabilities, limits: Limits) -> ContainerReader<MemorySource<Vec<u8>>> {
    let cfg = ReaderConfig { capabilities: caps, limits, ..ReaderConfig::default() };
    ContainerReader::open(MemorySource::new(bytes), cfg).expect("the file opens")
}

fn written(t: &IdentityTable) -> Vec<u8> {
    let mut w = mixed().load(&[]).unwrap();
    w.identity(t).expect("a valid table");
    w.finish().unwrap()
}

fn opened(t: &IdentityTable) -> ContainerReader<MemorySource<Vec<u8>>> {
    open(written(t), ReaderCapabilities::v1(), Limits::DEFAULT)
}

fn page(ids: &[u64], changed: &[u32]) -> Vec<u8> {
    let mut b: Vec<u8> = ids.iter().flat_map(|i| i.to_le_bytes()).collect();
    b.extend(changed.iter().flat_map(|c| c.to_le_bytes()));
    b
}

fn block(kind: u16, cell: u32, count: u32, stored: Vec<u8>) -> RawBlock {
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

/// `mixed` with 30 declared optional and exactly these identity blocks.
fn crafted(blocks: Vec<RawBlock>) -> Art {
    let base = art::from_input_with(&mixed(), SEALED);
    rebuild(&base, Integrity::Full, |m, all| {
        m.capabilities.push(Declared {
            id: cap(30),
            requirement: Requirement::Optional,
            version: Version::new(1, 0, 0),
        });
        m.capabilities.sort_by_key(|d| d.id);
        all.extend(blocks);
    })
}

#[test]
fn the_first_revision_writes_the_header_and_nothing_else_with_30_declared_optional() {
    let ((t, _), _) = revisions(ENTITIES);
    let a = Art::new(written(&t));
    let h: Vec<_> = a.entries.iter().filter(|e| e.kind == 13).collect();
    assert_eq!(h.len(), 1);
    let e = h[0];
    assert_eq!((e.capability, e.cell, e.subtype, e.count, e.flags, e.codec), (30, 0, 0, 1, 0, 0));
    assert!(e.stored_length <= 200, "under 200 bytes ({})", e.stored_length);
    assert!(
        a.entries.iter().all(|e| e.kind != 14),
        "the first revision has no id pages: the id is the entity id"
    );
    let d = a.manifest.capabilities.iter().find(|d| d.id == cap(30)).expect("30 is declared");
    assert_eq!((d.requirement, d.version), (Requirement::Optional, Version::new(1, 0, 0)));
    assert_eq!(a.manifest.min_reader, Version::new(1, 0, 0), "an optional 30 does not raise min_reader");
    assert_eq!(FORMAT_VERSION, Version::new(1, 5, 0), "30 shares the format version move of 29");
    let r = open(a.bytes, ReaderCapabilities::v1(), Limits::DEFAULT);
    assert_eq!(r.identity().unwrap(), Some(t.header.clone()));
    let read = r.identity_table().unwrap().expect("a table");
    assert_eq!(read, t);
    for e in [0u32, 77, 141] {
        assert_eq!(read.stable_id(EntityId::new(e).unwrap()), Some(StableId::new(u64::from(e))));
    }
    r.validate().expect("a file with identity is a canonical artifact");
}

#[test]
fn a_later_revision_writes_one_id_page_per_32768_ids_in_entity_order() {
    let (_, (t, _)) = revisions(ENTITIES);
    let a = Art::new(written(&t));
    let pages: Vec<_> = a.entries.iter().filter(|e| e.kind == 14).collect();
    assert_eq!(pages.len(), 1);
    assert_eq!((pages[0].capability, pages[0].cell, pages[0].count), (30, 0, ENTITIES));
    assert_eq!(
        pages[0].uncompressed_length,
        ENTITIES * 12,
        "twelve bytes an entity: a u64 id and a u32 changed_at"
    );
    let r = open(a.bytes, ReaderCapabilities::v1(), Limits::DEFAULT);
    let read = r.identity_table().unwrap().unwrap();
    assert_eq!(read, t);
    assert_eq!(read.header.ordinal, 1);
    let new_one = read.stable_id(EntityId::new(ENTITIES - 1).unwrap()).unwrap();
    assert_eq!(new_one.get(), u64::from(ENTITIES), "a new key gets next_id of the first revision");
    r.validate().expect("canonical");
}

#[test]
fn a_big_artifact_splits_its_pages_at_32768_entities() {
    const N: u32 = IDS_PER_PAGE * 2 + 5;
    assert_eq!(IDS_PER_PAGE, 32_768);
    let ks = keys(N);
    let ds = vec![0u64; N as usize];
    let e: Vec<Keyed<'_>> = ks.iter().zip(&ds).map(|(k, d)| Keyed { key: k, digest: *d }).collect();
    let first = carry(1, b"big", None, &e).unwrap();
    let (t, _) = carry(
        1,
        b"",
        Some(Previous { header: &first.0.header, artifact_digest: [1; 32], map: &first.1 }),
        &e,
    )
    .unwrap();
    let mut w = ContainerWriter::with_options(support::config(&[], None), SEALED);
    for i in 0..N {
        let f = f64::from(i % 1000);
        w.push_line(art::unit_meta(i, 0), [f, 0.0], [f + 1.0, 2.0]).unwrap();
    }
    w.identity(&t).unwrap();
    let a = Art::new(w.finish().unwrap());
    let pages: Vec<(u32, u32)> =
        a.entries.iter().filter(|e| e.kind == 14).map(|e| (e.cell, e.count)).collect();
    assert_eq!(pages, [(0, IDS_PER_PAGE), (1, IDS_PER_PAGE), (2, 5)]);
    let r = open(a.bytes, ReaderCapabilities::v1(), Limits::DEFAULT);
    assert_eq!(r.identity_table().unwrap().unwrap(), t);
}

#[test]
fn kinds_13_and_14_are_owned_by_capability_30() {
    assert!(CAPABILITY_OWNED_KINDS.contains(&(13, "identity_header", cap(30))), "{CAPABILITY_OWNED_KINDS:?}");
    assert!(CAPABILITY_OWNED_KINDS.contains(&(14, "identity_ids", cap(30))), "{CAPABILITY_OWNED_KINDS:?}");
    assert_eq!((IDENTITY_HEADER_KIND, IDENTITY_IDS_KIND), (13, 14));
    let base = crafted(vec![RawBlock { capability: 21, ..block(13, 0, 1, vec![0; 8]) }]);
    // 21 is declared too, so the block names a capability the file has, and the wrong owner is the only fault
    let wrong = rebuild(&base, Integrity::Full, |m, _| {
        m.capabilities.push(Declared {
            id: cap(21),
            requirement: Requirement::Optional,
            version: Version::new(1, 0, 0),
        });
        m.capabilities.sort_by_key(|d| d.id);
    });
    let Outcome::Refuse(r) = negotiate(&wrong.manifest, &wrong.entries, &ReaderCapabilities::v1()) else {
        panic!("kind 13 naming 21 is refused")
    };
    assert_eq!(r.rule(), "NEGOTIATE-06");
}

#[test]
fn resolve_through_the_file_answers_exact_changed_gone_and_unknown() {
    let ((t0, _), (t1, _)) = revisions(ENTITIES);
    let r = opened(&t1);
    let table = r.identity_table().unwrap().unwrap();
    let lineage = t0.header.lineage;
    // entity 9 was edited at revision 1, entity 3 was deleted, entity 141 is new
    assert_eq!(
        table.resolve(&lineage, 0, StableId::new(9)),
        Resolution::Changed(EntityId::new(8).unwrap()),
        "ids move down one place after the delete"
    );
    assert_eq!(table.resolve(&lineage, 1, StableId::new(9)), Resolution::Exact(EntityId::new(8).unwrap()));
    assert_eq!(table.resolve(&lineage, 0, StableId::new(3)), Resolution::Gone);
    assert_eq!(table.resolve(&lineage, 0, StableId::new(10)), Resolution::Exact(EntityId::new(9).unwrap()));
    let born = StableId::new(u64::from(ENTITIES));
    assert_eq!(
        table.resolve(&lineage, 0, born),
        Resolution::Changed(EntityId::new(ENTITIES - 1).unwrap()),
        "born at revision 1, so it changed after revision 0"
    );
    assert_eq!(table.resolve(&lineage, 1, born), Resolution::Exact(EntityId::new(ENTITIES - 1).unwrap()));
    assert_eq!(
        table.resolve(&lineage, 0, StableId::new(u64::from(ENTITIES) + 1)),
        Resolution::Unknown,
        "at next_id"
    );
    assert_eq!(table.resolve(&[7; 16], 0, StableId::new(9)), Resolution::Unknown);
}

#[test]
fn an_old_capability_set_skips_both_kinds_reports_30_and_reads_the_same_geometry() {
    let (_, (t, _)) = revisions(ENTITIES);
    let bytes = written(&t);
    let plain = mixed().write().unwrap();
    let r = open(bytes, ReaderCapabilities::v1().without(cap(30)), Limits::DEFAULT);
    assert_eq!(r.identity().unwrap(), None);
    assert_eq!(r.identity_table().unwrap(), None);
    let p = r.partial_open().expect("a degraded open");
    assert_eq!(
        p.capabilities.iter().map(|c| (c.id.get(), c.effect)).collect::<Vec<_>>(),
        [(30, Effect::Uncomponented)]
    );
    let skipped: Vec<_> = p.blocks.iter().map(|b| (b.kind, b.reason, b.capability)).collect();
    assert_eq!(
        skipped,
        [
            (13, SkipReason::UnknownBlockKind, Some(cap(30))),
            (14, SkipReason::UnknownBlockKind, Some(cap(30)))
        ]
    );
    let other = open(plain, ReaderCapabilities::v1(), Limits::DEFAULT);
    let geometry = |r: &ContainerReader<MemorySource<Vec<u8>>>| {
        r.entries()
            .iter()
            .enumerate()
            .filter(|(_, e)| e.kind < 9)
            .map(|(i, _)| r.read_block(BlockId(i as u32)).unwrap().as_bytes().to_vec())
            .collect::<Vec<_>>()
    };
    assert_eq!(geometry(&r), geometry(&other));
}

#[test]
fn every_payload_block_has_the_same_checksum_with_identity_on_and_off() {
    let (_, (t, _)) = revisions(ENTITIES);
    let on = open(written(&t), ReaderCapabilities::v1(), Limits::DEFAULT);
    let off = open(mixed().write().unwrap(), ReaderCapabilities::v1(), Limits::DEFAULT);
    let payload = |r: &ContainerReader<MemorySource<Vec<u8>>>| {
        r.entries()
            .iter()
            .enumerate()
            .filter(|(_, e)| e.kind < 9)
            .map(|(i, e)| (e.kind, e.cell, e.subtype, r.block_checksum(i as u32).unwrap()))
            .collect::<Vec<_>>()
    };
    assert!(!payload(&off).is_empty());
    assert_eq!(payload(&on), payload(&off));
}

#[test]
fn an_artifact_written_with_identity_off_is_what_it_was() {
    let a = Art::new(mixed().write().unwrap());
    assert!(a.manifest.capabilities.iter().all(|d| d.id != cap(30)));
    assert!(a.entries.iter().all(|e| e.kind != 13 && e.kind != 14));
    assert_eq!(mixed().write().unwrap(), a.bytes, "and the bytes are deterministic");
    assert_eq!(open(a.bytes, ReaderCapabilities::v1(), Limits::DEFAULT).identity().unwrap(), None);
}

#[test]
fn the_same_table_gives_the_same_bytes() {
    let (_, (t, _)) = revisions(ENTITIES);
    assert_eq!(written(&t), written(&t));
}

#[test]
fn the_writer_refuses_a_table_a_reader_would_refuse_with_wrt_20() {
    let (_, (short, _)) = revisions(10);
    let mut w = mixed().load(&[]).unwrap();
    w.identity(&short).unwrap();
    let e = w.finish().unwrap_err();
    assert!(matches!(e, WriteError::Identity { rule: "IDENT-03" }), "{e:?}");
    assert_eq!(e.rule(), "WRT-20");
}

fn header_bytes(f: impl FnOnce(&mut IdentityHeader)) -> Vec<u8> {
    let (_, (t, _)) = revisions(ENTITIES);
    let mut h = t.header.clone();
    f(&mut h);
    encode_header(&h)
}

fn ids_page(f: impl FnOnce(&mut Vec<u64>, &mut Vec<u32>)) -> Vec<u8> {
    let (_, (t, _)) = revisions(ENTITIES);
    let mut ids: Vec<u64> =
        (0..ENTITIES).map(|e| t.stable_id(EntityId::new(e).unwrap()).unwrap().get()).collect();
    let mut changed: Vec<u32> =
        (0..ENTITIES).map(|e| t.changed_at(EntityId::new(e).unwrap()).unwrap()).collect();
    f(&mut ids, &mut changed);
    page(&ids, &changed)
}

fn good_header() -> Vec<u8> {
    header_bytes(|_| {})
}

fn refused(art: Art, expect: &str) {
    let r = open(art.bytes, ReaderCapabilities::v1(), Limits::DEFAULT);
    let e = r.identity_table().and_then(|t| r.identity().map(|h| (t, h))).unwrap_err();
    assert_eq!(e.rule(), expect, "{e}");
    // the section is skipped as a whole, the geometry opens
    assert!(r.entries().iter().any(|e| e.kind < 9));
    r.read_block(BlockId(0)).expect("the geometry reads");
}

#[test]
fn the_five_reader_rules_each_skip_the_section_and_name_the_rule() {
    let pg = |p: Vec<u8>| block(14, 0, ENTITIES, p);
    // IDENT-01: a parent at ordinal 0
    refused(
        crafted(vec![block(
            13,
            0,
            1,
            header_bytes(|h| {
                h.ordinal = 0;
                h.parent = [1; 32];
            }),
        )]),
        "IDENT-01",
    );
    // IDENT-01: next_id below the live count
    refused(
        crafted(vec![block(13, 0, 1, header_bytes(|h| h.next_id = 10)), pg(ids_page(|_, _| {}))]),
        "IDENT-01",
    );
    // IDENT-02: an id at or above next_id
    refused(crafted(vec![block(13, 0, 1, good_header()), pg(ids_page(|i, _| i[5] = 10_000))]), "IDENT-02");
    // IDENT-02: an id held by two entities
    refused(crafted(vec![block(13, 0, 1, good_header()), pg(ids_page(|i, _| i[6] = i[5]))]), "IDENT-02");
    // IDENT-03: the pages say fewer entities than the file holds
    refused(
        crafted(vec![
            block(13, 0, 1, good_header()),
            block(
                14,
                0,
                100,
                ids_page(|i, c| {
                    i.truncate(100);
                    c.truncate(100);
                }),
            ),
        ]),
        "IDENT-03",
    );
    // IDENT-03: a page whose cell is not its index
    refused(
        crafted(vec![block(13, 0, 1, good_header()), block(14, 4, ENTITIES, ids_page(|_, _| {}))]),
        "IDENT-03",
    );
    // IDENT-04: a changed_at above the header's ordinal
    refused(crafted(vec![block(13, 0, 1, good_header()), pg(ids_page(|_, c| c[2] = 9))]), "IDENT-04");
}

#[test]
fn hostile_bytes_and_a_second_header_are_refused_by_rule_and_never_panic() {
    let good = good_header();
    assert!(good.len() <= 200);
    assert_eq!(decode_header(&good).unwrap().ordinal, 1);
    let rule = |b: &[u8]| decode_header(b).unwrap_err().rule();
    assert_eq!(rule(&good[..good.len() - 1]), "IDENT-09");
    assert_eq!(rule(&[]), "IDENT-09");
    let mut v = good.clone();
    v[0..2].copy_from_slice(&9u16.to_le_bytes());
    assert_eq!(rule(&v), "IDENT-09", "an unknown version");
    let mut t = good.clone();
    t.push(0);
    assert_eq!(rule(&t), "IDENT-09", "trailing bytes");
    assert_eq!(rule(&vec![0u8; MAX_IDENTITY_HEADER_BYTES as usize + 1]), "LIMIT-20");
    for n in 0..good.len() {
        let _ = decode_header(&good[..n]);
        let mut b = good.clone();
        b[n] ^= 0xff;
        let _ = decode_header(&b);
    }
    let twice = crafted(vec![
        block(13, 0, 1, good.clone()),
        RawBlock { subtype: 1, ..block(13, 0, 1, good.clone()) },
    ]);
    refused(twice, "IDENT-10");
    let cell = crafted(vec![block(13, 3, 1, good)]);
    refused(cell, "IDENT-10");
}

#[test]
fn limit_20_is_held_from_the_directory_before_the_block_is_fetched() {
    assert_eq!(LimitKind::IdentityHeaderBytes.rule(), "LIMIT-20");
    assert_eq!(LimitKind::IdentityHeaderBytes.field(), "max_identity_header_bytes");
    assert_eq!(
        (Limits::DEFAULT.max_identity_header_bytes, Limits::BROWSER.max_identity_header_bytes),
        (1024, 1024)
    );
    assert_eq!(LimitKind::ALL.len(), 20);
    let big = crafted(vec![block(13, 0, 1, vec![0u8; 2048])]);
    let r = open(big.bytes, ReaderCapabilities::v1(), Limits::DEFAULT);
    assert_eq!(r.identity().unwrap_err().rule(), "LIMIT-20");
    assert!(r.entries().iter().any(|e| e.kind < 9), "the section is refused, the file is not");
    let lowered = Limits { max_identity_header_bytes: 64, ..Limits::DEFAULT };
    let r = open(good_header_file(), ReaderCapabilities::v1(), lowered);
    assert_eq!(r.identity().unwrap_err().rule(), "LIMIT-20");
}

fn good_header_file() -> Vec<u8> {
    let ((t, _), _) = revisions(ENTITIES);
    written(&t)
}

#[test]
fn the_table_is_charged_to_the_accountant_before_it_is_sized() {
    // A first revision has no id page: the table is sized from the directory alone, at 28 bytes an entity.
    const N: u32 = IDS_PER_PAGE * 2 + 5;
    let ks = keys(N);
    let ds = vec![0u64; N as usize];
    let e: Vec<Keyed<'_>> = ks.iter().zip(&ds).map(|(k, d)| Keyed { key: k, digest: *d }).collect();
    let (t, _) = carry(1, b"big", None, &e).unwrap();
    let mut w = ContainerWriter::with_options(support::config(&[], None), SEALED);
    for i in 0..N {
        let f = f64::from(i % 1000);
        w.push_line(art::unit_meta(i, 0), [f, 0.0], [f + 1.0, 2.0]).unwrap();
    }
    w.identity(&t).unwrap();
    let bytes = w.finish().unwrap();
    let limits = Limits { max_alloc_bytes: 1_500_000, ..Limits::DEFAULT };
    let r = open(bytes.clone(), ReaderCapabilities::v1(), limits);
    assert!(r.identity().unwrap().is_some(), "the header is small enough");
    assert!(
        matches!(r.identity_table(), Err(ReadError::Limit(_))),
        "65,541 entities at 28 bytes are over a 1,500,000 byte budget"
    );
    let r = open(bytes, ReaderCapabilities::v1(), Limits::DEFAULT);
    assert_eq!(r.identity_table().unwrap().unwrap(), t);
}
