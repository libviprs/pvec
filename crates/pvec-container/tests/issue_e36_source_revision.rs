//! Issue #346 (E3.6, EPIC E): a source revision record in the artifact. Kind 12 is owned by capability 29, one block
//! read at open and held to LIMIT-19 (1 KiB) before it is fetched. A reader without 29 skips it and keeps the
//! geometry, a hostile record is refused by rule and never a panic, and a file without one is what it was.

mod support;

use pvec_capabilities::{CapabilityId, Declared, FORMAT_VERSION, Requirement, Version};
use pvec_components::{
    MAX_SOURCE_REVISION_BYTES, SourceRevision, decode_source_revision, encode_source_revision,
};
use pvec_container::integrity::Integrity;
use pvec_container::limits::{LimitKind, Limits};
use pvec_container::negotiate::{
    CAPABILITY_OWNED_KINDS, Effect, NEGOTIATE_RULES, Outcome, ReaderCapabilities, SkipReason, negotiate,
};
use pvec_container::reader::{BlockId, ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::writer::{ContainerWriter, RawBlock, WriteError};
use support::art::{self, Art, SEALED, rebuild};
use support::fixtures::mixed;

fn cap(id: u32) -> CapabilityId {
    CapabilityId::new(id)
}

fn revision(seed: u8) -> SourceRevision {
    SourceRevision {
        source_digest: [seed; 32],
        source_length: 4_096 + u64::from(seed),
        producer_params: [seed.wrapping_add(1); 32],
        source_kind: 3,
        label: format!("plan-{seed}.dwg"),
    }
}

fn writer(r: &SourceRevision) -> ContainerWriter {
    let mut w = mixed().load(&[]).expect("the fixture loads");
    w.source_revision(r).expect("a valid record");
    w
}

fn open(bytes: Vec<u8>, caps: ReaderCapabilities, limits: Limits) -> ContainerReader<MemorySource<Vec<u8>>> {
    let cfg = ReaderConfig { capabilities: caps, limits, ..ReaderConfig::default() };
    ContainerReader::open(MemorySource::new(bytes), cfg).expect("the file opens")
}

/// `mixed` plus one opaque kind 12 block naming `capability`, with 29 declared at `requirement`.
fn with_block(requirement: Requirement, capability: u16, stored: Vec<u8>) -> Art {
    let base = art::from_input_with(&mixed(), SEALED);
    rebuild(&base, Integrity::Full, |m, blocks| {
        m.capabilities.push(Declared { id: cap(29), requirement, version: Version::new(1, 0, 0) });
        if capability != 29 {
            m.capabilities.push(Declared {
                id: cap(u32::from(capability)),
                requirement: Requirement::Optional,
                version: Version::new(1, 0, 0),
            });
        }
        m.capabilities.sort_by_key(|d| d.id);
        blocks.push(RawBlock {
            kind: 12,
            subtype: 0,
            cell: 0,
            count: 1,
            bounds: None,
            flags: 0,
            codec: 0,
            capability,
            uncompressed_length: stored.len() as u32,
            stored,
        });
    })
}

#[test]
fn the_record_is_one_kind_12_block_before_the_calibration_slot_with_29_declared_optional() {
    let a = Art::new(writer(&revision(1)).finish().unwrap());
    let e = a.entries.iter().find(|e| e.kind == 12).expect("a kind 12 entry");
    assert_eq!((e.capability, e.cell, e.subtype, e.count, e.flags, e.codec), (29, 0, 0, 1, 0, 0));
    let payload = encode_source_revision(&revision(1)).unwrap();
    assert_eq!((e.stored_length as usize, e.uncompressed_length as usize), (payload.len(), payload.len()));
    assert!(payload.len() <= MAX_SOURCE_REVISION_BYTES as usize);
    assert_eq!(a.entries.iter().filter(|e| e.kind == 12).count(), 1);
    let d = a.manifest.capabilities.iter().find(|d| d.id == cap(29)).expect("29 is declared");
    assert_eq!((d.requirement, d.version), (Requirement::Optional, Version::new(1, 0, 0)));
    assert_eq!(a.manifest.min_reader, Version::new(1, 0, 0), "an optional 29 does not raise min_reader");
}

#[test]
fn kind_12_is_owned_by_capability_29_and_the_rules_say_so() {
    assert!(CAPABILITY_OWNED_KINDS.contains(&(12, "source_revision", cap(29))), "{CAPABILITY_OWNED_KINDS:?}");
    let rule = NEGOTIATE_RULES.iter().find(|(r, _)| *r == "NEGOTIATE-06").unwrap().1;
    assert!(rule.contains("kind 12 belongs to capability 29"), "{rule}");
    assert_eq!(FORMAT_VERSION, Version::new(1, 5, 0));
}

#[test]
fn the_record_round_trips_through_the_file_and_the_file_validates() {
    let bytes = writer(&revision(7)).finish().unwrap();
    let r = open(bytes, ReaderCapabilities::v1(), Limits::DEFAULT);
    assert_eq!(r.source_revision().unwrap(), Some(revision(7)));
    r.validate().expect("a file with a record is a canonical artifact");
    assert!(r.partial_open().is_none());
}

#[test]
fn an_empty_label_and_a_255_byte_label_round_trip() {
    for label in [String::new(), "x".repeat(255)] {
        let rev = SourceRevision { label, ..revision(2) };
        let bytes = encode_source_revision(&rev).unwrap();
        assert_eq!(decode_source_revision(&bytes).unwrap(), rev);
    }
}

#[test]
fn a_file_without_a_record_has_none_and_does_not_declare_29() {
    let a = art::from_input_with(&mixed(), SEALED);
    assert!(a.manifest.capabilities.iter().all(|d| d.id != cap(29)));
    assert_eq!(open(a.bytes, ReaderCapabilities::v1(), Limits::DEFAULT).source_revision().unwrap(), None);
}

#[test]
fn the_same_source_and_parameters_give_the_same_bytes_and_another_source_does_not() {
    let (a, b) = (writer(&revision(5)).finish().unwrap(), writer(&revision(5)).finish().unwrap());
    assert_eq!(a, b, "a record is part of the bytes, and the bytes are deterministic");
    let c = writer(&revision(6)).finish().unwrap();
    assert_ne!(a, c);
    let (da, dc) = (Art::new(a).manifest.artifact_digest, Art::new(c).manifest.artifact_digest);
    assert!(da.is_some() && da != dc, "the record is covered by the artifact digest");
}

#[test]
fn a_zero_point_one_zero_capability_set_skips_it_reports_it_and_reads_the_same_geometry() {
    let bytes = writer(&revision(1)).finish().unwrap();
    let plain = mixed().write().unwrap();
    let r = open(bytes, ReaderCapabilities::v1().without(cap(29)), Limits::DEFAULT);
    assert_eq!(r.source_revision().unwrap(), None);
    let p = r.partial_open().expect("a degraded open");
    assert_eq!(
        p.capabilities.iter().map(|c| (c.id.get(), c.effect)).collect::<Vec<_>>(),
        [(29, Effect::Uncomponented)]
    );
    let b = p.blocks.iter().find(|b| b.kind == 12).expect("the kind 12 entry is reported");
    assert_eq!((b.reason, b.capability), (SkipReason::UnknownBlockKind, Some(cap(29))));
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
fn a_kind_12_block_naming_another_capability_is_refused_and_a_required_29_is_too() {
    let file = with_block(Requirement::Optional, 21, encode_source_revision(&revision(1)).unwrap());
    let Outcome::Refuse(r) = negotiate(&file.manifest, &file.entries, &ReaderCapabilities::v1()) else {
        panic!("kind 12 naming 21 is refused")
    };
    assert_eq!(r.rule(), "NEGOTIATE-06");
    let file = with_block(Requirement::Required, 29, encode_source_revision(&revision(1)).unwrap());
    let Outcome::Refuse(r) = negotiate(&file.manifest, &file.entries, &ReaderCapabilities::v1()) else {
        panic!("a required 29 is refused")
    };
    assert_eq!(r.rule(), "NEGOTIATE-04");
}

#[test]
fn a_hostile_payload_is_refused_by_rule_and_never_panics() {
    let good = encode_source_revision(&revision(1)).unwrap();
    let rule = |b: &[u8]| decode_source_revision(b).unwrap_err().rule();
    let mut wrong_version = good.clone();
    wrong_version[0..2].copy_from_slice(&9u16.to_le_bytes());
    assert_eq!(rule(&wrong_version), "SRC-02");
    assert_eq!(rule(&good[..good.len() - 1]), "SRC-01", "a label shorter than its length");
    assert_eq!(rule(&good[..10]), "SRC-01", "a header cut short");
    assert_eq!(rule(&[]), "SRC-01");
    let mut trailing = good.clone();
    trailing.push(0);
    assert_eq!(rule(&trailing), "SRC-05");
    let label_len_at = good.len() - revision(1).label.len() - 2;
    let mut long = good.clone();
    long[label_len_at..label_len_at + 2].copy_from_slice(&256u16.to_le_bytes());
    long.extend(std::iter::repeat_n(b'a', 256 - revision(1).label.len()));
    assert_eq!(rule(&long), "SRC-03");
    let mut bad_utf8 = good.clone();
    let n = bad_utf8.len();
    bad_utf8[n - 1] = 0xff;
    assert_eq!(rule(&bad_utf8), "SRC-04");
    assert_eq!(rule(&vec![0u8; MAX_SOURCE_REVISION_BYTES as usize + 1]), "LIMIT-19");
    // every prefix and every single-byte change of a good record: a value or an error, never a panic
    for n in 0..good.len() {
        let _ = decode_source_revision(&good[..n]);
        let mut b = good.clone();
        b[n] ^= 0xff;
        let _ = decode_source_revision(&b);
    }
}

#[test]
fn the_writer_refuses_a_label_a_reader_would_refuse() {
    let mut w = mixed().load(&[]).unwrap();
    let rev = SourceRevision { label: "x".repeat(256), ..revision(1) };
    let e = w.source_revision(&rev).unwrap_err();
    assert!(matches!(e, WriteError::SourceRevision { rule: "SRC-03" }), "{e:?}");
    assert_eq!(e.rule(), "WRT-19");
}

#[test]
fn limit_18_is_held_from_the_directory_before_the_block_is_fetched() {
    assert_eq!(LimitKind::SourceRevisionBytes.rule(), "LIMIT-19");
    assert_eq!(LimitKind::SourceRevisionBytes.field(), "max_source_revision_bytes");
    assert_eq!(Limits::DEFAULT.max_source_revision_bytes, 1024);
    assert_eq!(Limits::BROWSER.max_source_revision_bytes, 1024);
    assert_eq!(LimitKind::ALL.len(), 19);
    let file = with_block(Requirement::Optional, 29, vec![0u8; 2048]);
    let r = open(file.bytes, ReaderCapabilities::v1(), Limits::DEFAULT);
    let e = r.source_revision().unwrap_err();
    assert_eq!(e.rule(), "LIMIT-19");
    // the record is refused, the file is not: the geometry still reads
    assert!(r.entries().iter().any(|e| e.kind < 9));
    let lowered = Limits { max_source_revision_bytes: 64, ..Limits::DEFAULT };
    let good = writer(&revision(1)).finish().unwrap();
    let r = open(good, ReaderCapabilities::v1(), lowered);
    assert_eq!(r.source_revision().unwrap_err().rule(), "LIMIT-19");
}

#[test]
fn two_records_or_a_record_with_a_subtype_are_a_directory_fault_for_the_record_only() {
    let one = encode_source_revision(&revision(1)).unwrap();
    let base = with_block(Requirement::Optional, 29, one.clone());
    let twice = rebuild(&base, Integrity::Full, |_, blocks| {
        // LAYOUT-04 makes the keys unique, so a second kind 12 block differs from the first in its subtype
        let mut again = blocks.last().unwrap().clone();
        again.subtype = 1;
        blocks.push(again);
    });
    let r = open(twice.bytes, ReaderCapabilities::v1(), Limits::DEFAULT);
    assert_eq!(r.source_revision().unwrap_err().rule(), "SRC-06");
    let misplaced = rebuild(&base, Integrity::Full, |_, blocks| blocks.last_mut().unwrap().subtype = 1);
    let r = open(misplaced.bytes, ReaderCapabilities::v1(), Limits::DEFAULT);
    assert_eq!(r.source_revision().unwrap_err().rule(), "SRC-06");
}
