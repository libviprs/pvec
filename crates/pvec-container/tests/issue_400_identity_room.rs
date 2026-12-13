mod support;

use pvec_capabilities::{CapabilityId, Declared, Requirement, Version};
use pvec_container::identity::{
    IdentityTable, Keyed, Previous, carry, decode_header, encode_header,
};
use pvec_container::integrity::Integrity;
use pvec_container::limits::Limits;
use pvec_container::negotiate::{
    CAPABILITY_OWNED_KINDS, Outcome, ReaderCapabilities, SkipReason, negotiate,
};
use pvec_container::reader::{BlockId, ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::writer::RawBlock;
use pvec_entity::StableId;
use support::art::{self, Art, SEALED, rebuild};
use support::fixtures::mixed;

const ENTITIES: u32 = 142;

fn cap(id: u32) -> CapabilityId {
    CapabilityId::new(id)
}

fn second() -> IdentityTable {
    let keys: Vec<Vec<u8>> = (0..ENTITIES).map(|i| format!("h{i}").into_bytes()).collect();
    let e: Vec<Keyed<'_>> = keys.iter().map(|k| Keyed { key: k, digest: 1 }).collect();
    let first = carry(5, b"plan", None, &e).unwrap();
    carry(
        5,
        b"",
        Some(Previous { header: &first.0.header, artifact_digest: [9; 32], map: &first.1 }),
        &e,
    )
    .unwrap()
    .0
}

fn noise() -> IdentityTable {
    let mut h = second().header;
    h.next_id = u64::MAX;
    h.ordinal = u32::MAX;
    let mut s = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    let ids = (0..ENTITIES).map(|_| StableId::new(next() >> 1)).collect();
    let changed = (0..ENTITIES).map(|_| (next() >> 33) as u32).collect();
    IdentityTable::new(h, ids, changed).unwrap()
}

fn open(bytes: Vec<u8>, caps: ReaderCapabilities) -> ContainerReader<MemorySource<Vec<u8>>> {
    let cfg = ReaderConfig { capabilities: caps, limits: Limits::DEFAULT, ..ReaderConfig::default() };
    ContainerReader::open(MemorySource::new(bytes), cfg).expect("the file opens")
}

fn written(t: &IdentityTable) -> Vec<u8> {
    let mut w = mixed().load(&[]).unwrap();
    w.identity(t).expect("a valid table");
    w.finish().unwrap()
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

fn page_bytes(t: &IdentityTable) -> Vec<u8> {
    let a = Art::new(written(t));
    let r = open(a.bytes.clone(), ReaderCapabilities::v1());
    let i = r.entries().iter().position(|e| e.kind == 14).unwrap();
    r.read_block(BlockId(i as u32)).unwrap().as_bytes().to_vec()
}

fn with_kinds(extra: Vec<RawBlock>) -> Art {
    let t = second();
    let mut blocks = vec![
        block(13, 0, 1, encode_header(&t.header)),
        block(14, 0, ENTITIES, page_bytes(&t)),
    ];
    blocks.extend(extra);
    crafted(blocks)
}

fn wide(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut b = encode_header(&second().header);
    b.resize(128, 0);
    f(&mut b);
    b
}

#[test]
fn issue_400_id_pages_are_deflated_when_that_is_smaller() {
    let t = second();
    let a = Art::new(written(&t));
    let pages: Vec<_> = a.entries.iter().filter(|e| e.kind == 14).collect();
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].codec, 2);
    assert_eq!(pages[0].uncompressed_length, ENTITIES * 12);
    assert!(pages[0].stored_length < pages[0].uncompressed_length, "{}", pages[0].stored_length);
    let r = open(a.bytes, ReaderCapabilities::v1());
    assert_eq!(r.identity_table().unwrap().unwrap(), t);
    r.validate().expect("canonical");
}

#[test]
fn issue_400_id_pages_stay_raw_when_deflate_is_not_smaller() {
    let t = noise();
    let a = Art::new(written(&t));
    let pages: Vec<_> = a.entries.iter().filter(|e| e.kind == 14).collect();
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].codec, 0);
    assert_eq!(pages[0].stored_length, pages[0].uncompressed_length);
    let r = open(a.bytes, ReaderCapabilities::v1());
    assert_eq!(r.identity_table().unwrap().unwrap(), t);
}

#[test]
fn issue_400_compressed_pages_are_the_same_bytes_every_time() {
    let t = second();
    assert_eq!(written(&t), written(&t));
}

#[test]
fn issue_400_the_header_is_128_bytes_with_encoding_flags_and_reserved_bytes_at_zero() {
    let b = encode_header(&second().header);
    assert_eq!(b.len(), 128);
    assert_eq!(u16::from_le_bytes([b[0], b[1]]), 1);
    assert!(b[96..].iter().all(|x| *x == 0));
    decode_header(&b).expect("the encoder's own bytes decode");
}

#[test]
fn issue_400_a_flag_or_a_reserved_byte_needs_no_version_bump() {
    decode_header(&wide(|b| b[100] = 0b111)).expect("the three flags");
    decode_header(&wide(|b| b[103] = 0x80)).expect("a flag this reader does not know");
    decode_header(&wide(|b| b[104..128].fill(0xAA))).expect("reserved bytes are not read");
    decode_header(&wide(|b| b[96] = 1)).expect("the delta encoding names itself in the header");
}

#[test]
fn issue_400_an_unknown_version_encoding_or_length_is_still_refused() {
    for bad in [
        wide(|b| b[0] = 2),
        wide(|b| b[96] = 2),
        wide(|b| b[97] = 1),
        wide(|b| b.truncate(127)),
        wide(|b| b.push(0)),
        wide(|b| b.truncate(96)),
    ] {
        assert_eq!(decode_header(&bad).unwrap_err().rule(), "IDENT-09");
    }
}

#[test]
fn issue_400_a_header_naming_the_delta_encoding_is_skipped_as_a_section_by_this_reader() {
    let t = second();
    let a = crafted(vec![
        block(13, 0, 1, wide(|b| b[96] = 1)),
        block(14, 0, ENTITIES, page_bytes(&t)),
    ]);
    let r = open(a.bytes, ReaderCapabilities::v1());
    r.identity().expect("the header reads");
    assert_eq!(r.identity_table().unwrap_err().rule(), "IDENT-09");
    r.read_block(BlockId(0)).expect("the geometry reads");
}

#[test]
fn issue_400_kinds_15_and_16_are_owned_by_capability_30() {
    assert!(CAPABILITY_OWNED_KINDS.contains(&(15, "identity_lookup", cap(30))), "{CAPABILITY_OWNED_KINDS:?}");
    assert!(CAPABILITY_OWNED_KINDS.contains(&(16, "identity_index", cap(30))), "{CAPABILITY_OWNED_KINDS:?}");
    assert_eq!(CAPABILITY_OWNED_KINDS.len(), 8);
}

#[test]
fn issue_400_kinds_15_and_16_naming_no_owner_are_refused() {
    let t = second();
    for kind in [15u16, 16] {
        let a = crafted(vec![
            block(13, 0, 1, encode_header(&t.header)),
            RawBlock { capability: 0, ..block(kind, 0, 1, vec![0; 8]) },
        ]);
        let Outcome::Refuse(r) = negotiate(&a.manifest, &a.entries, &ReaderCapabilities::v1()) else {
            panic!("kind {kind} naming no capability is refused")
        };
        assert_eq!(r.rule(), "NEGOTIATE-06");
    }
}

#[test]
fn issue_400_a_reader_with_30_recognises_kinds_15_and_16_and_reads_the_table_as_before() {
    let a = with_kinds(vec![block(15, 0, 3, vec![0; 36]), block(16, 0, 1, vec![0; 16])]);
    let r = open(a.bytes, ReaderCapabilities::v1());
    assert!(r.partial_open().is_none(), "nothing is skipped");
    assert_eq!(r.identity_table().unwrap().unwrap(), second());
}

#[test]
fn issue_400_a_reader_without_30_skips_all_four_kinds_by_name() {
    let a = with_kinds(vec![block(15, 0, 3, vec![0; 36]), block(16, 0, 1, vec![0; 16])]);
    let r = open(a.bytes, ReaderCapabilities::v1().without(cap(30)));
    let p = r.partial_open().expect("a degraded open");
    let skipped: Vec<_> = p.blocks.iter().map(|b| (b.kind, b.reason, b.capability)).collect();
    assert_eq!(
        skipped,
        [
            (13, SkipReason::UnknownBlockKind, Some(cap(30))),
            (14, SkipReason::UnknownBlockKind, Some(cap(30))),
            (15, SkipReason::UnknownBlockKind, Some(cap(30))),
            (16, SkipReason::UnknownBlockKind, Some(cap(30)))
        ]
    );
}

#[test]
fn issue_400_the_directory_rules_hold_for_kinds_15_and_16() {
    let cases: Vec<Vec<RawBlock>> = vec![
        vec![block(16, 0, 1, vec![0; 16]), block(16, 0, 1, vec![0; 16])],
        vec![block(16, 1, 1, vec![0; 16])],
        vec![RawBlock { subtype: 1, ..block(15, 0, 3, vec![0; 36]) }],
        vec![RawBlock { flags: 1, ..block(15, 0, 3, vec![0; 36]) }],
    ];
    for extra in cases {
        let a = with_kinds(extra);
        let r = open(a.bytes, ReaderCapabilities::v1());
        assert_eq!(r.identity_table().unwrap_err().rule(), "IDENT-10");
        r.read_block(BlockId(0)).expect("the geometry reads");
    }
}
