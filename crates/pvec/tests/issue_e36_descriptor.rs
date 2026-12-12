//! Issue #346 (E3.6, EPIC E): the facade writes a source revision record and gives it back, with the rest of what a
//! host keys a document by, in one `ArtifactDescriptor` (read together at open). The two revisions of one drawing
//! give two descriptors that differ in `source` and in `artifact_digest`, and a block they share byte for byte
//! has one checksum in both.
#![cfg(feature = "unstable-stream")]

use pvec::unstable::{
    ArtifactDescriptor, Calibration, Effect, Provenance, ReaderCapabilities, ReaderConfig, ScaleClaim,
    SourceRevision,
};
use pvec::{Bounds2, CapabilityId, Curve, EntityId, Manifest, PvecReader, PvecWriter};
use pvec_geometry::{Circle, Placement2, Point2, Polyline, Vector2};

fn manifest() -> Manifest {
    Manifest {
        metres_per_unit: 0.001,
        bounds: Bounds2 { min: [0.0, 0.0], max: [100.0, 100.0] },
        capabilities: Vec::new(),
        producer_id: "issue-e36".into(),
        producer_version: "1".into(),
    }
}

fn source(seed: u8) -> SourceRevision {
    SourceRevision {
        source_digest: [seed; 32],
        source_length: 10_000 + u64::from(seed),
        producer_params: [0x5a; 32],
        source_kind: 1,
        label: format!("plan-r{seed}.dwg"),
    }
}

/// The polylines of every revision are the same, so their hot block is the same bytes. Revision 2 adds a circle,
/// which is a block of its own.
fn write(revision: Option<&SourceRevision>, circle: bool, indexed: bool) -> Vec<u8> {
    let mut w = if indexed {
        PvecWriter::new_indexed(manifest(), 4, None).unwrap()
    } else {
        PvecWriter::new(manifest()).unwrap()
    };
    for i in 0..6u32 {
        let y = f64::from(i) * 7.5;
        let line = Polyline::new(vec![Point2 { x: 1.0, y }, Point2 { x: 50.0, y: y + 2.0 }]).unwrap();
        w.push(EntityId::new(i).unwrap(), &Curve::Polyline(line)).unwrap();
    }
    if circle {
        let frame = Placement2::from_stored(Point2 { x: 20.0, y: 20.0 }, Vector2::new(1.0, 0.0)).unwrap();
        let c = Circle::new(frame, 4.0).unwrap();
        w.push(EntityId::new(6).unwrap(), &Curve::Circle(c)).unwrap();
    }
    if let Some(r) = revision {
        w.source_revision(r).unwrap();
    }
    w.finish().unwrap()
}

fn checksums(r: &PvecReader) -> Vec<u64> {
    (0..64).map_while(|i| r.block_checksum(i)).collect()
}

#[test]
fn the_descriptor_reads_what_a_host_keys_a_document_by() {
    let r = PvecReader::open(write(Some(&source(1)), false, false)).unwrap();
    let d: ArtifactDescriptor = r.descriptor().unwrap();
    assert_eq!(d.source, Some(source(1)));
    assert!(d.artifact_digest.is_some(), "the default writer seals the artifact");
    assert_eq!(d.metres_per_unit, 0.001);
    assert!(!d.calibrated);
    assert!(d.skipped.is_empty());
    assert!(d.capabilities.contains(&CapabilityId::new(29)));
    assert_eq!(d.format.0, 1);
}

#[test]
fn a_file_without_a_record_has_a_descriptor_with_no_source() {
    let d = PvecReader::open(write(None, false, false)).unwrap().descriptor().unwrap();
    assert_eq!(d.source, None);
    assert!(!d.capabilities.contains(&CapabilityId::new(29)));
}

#[test]
fn calibrated_says_whether_the_file_carries_a_calibration() {
    let mut w = PvecWriter::new(manifest()).unwrap();
    w.push(
        EntityId::new(0).unwrap(),
        &Curve::Polyline(Polyline::new(vec![Point2 { x: 0.0, y: 0.0 }, Point2 { x: 1.0, y: 1.0 }]).unwrap()),
    )
    .unwrap();
    w.calibration(&Calibration {
        scale: Some(ScaleClaim {
            metres_per_source_unit: 0.1,
            provenance: Provenance::Manual,
            uncertainty: None,
            note: String::new(),
        }),
        georeference: None,
        external_id: String::new(),
        ext: None,
    })
    .unwrap();
    assert!(PvecReader::open(w.finish().unwrap()).unwrap().descriptor().unwrap().calibrated);
}

#[test]
fn two_revisions_differ_in_source_and_digest_and_share_the_block_that_did_not_change() {
    let a = PvecReader::open(write(Some(&source(1)), false, false)).unwrap();
    let b = PvecReader::open(write(Some(&source(2)), true, false)).unwrap();
    let (da, db) = (a.descriptor().unwrap(), b.descriptor().unwrap());
    assert_ne!(da.source, db.source);
    assert_ne!(da.artifact_digest, db.artifact_digest);
    let (ca, cb) = (checksums(&a), checksums(&b));
    assert!(!ca.is_empty() && !cb.is_empty());
    assert!(ca.iter().any(|c| cb.contains(c)), "the polyline block is the same bytes in both: {ca:?} {cb:?}");
    assert!(cb.iter().any(|c| !ca.contains(c)), "the circle's block is new");
}

#[test]
fn the_same_source_twice_gives_the_same_descriptor() {
    let (a, b) = (write(Some(&source(3)), true, false), write(Some(&source(3)), true, false));
    assert_eq!(a, b);
    assert_eq!(
        PvecReader::open(a).unwrap().descriptor().unwrap(),
        PvecReader::open(b).unwrap().descriptor().unwrap()
    );
}

#[test]
fn block_checksum_is_none_past_the_last_block_and_without_a_table() {
    let r = PvecReader::open(write(Some(&source(1)), false, false)).unwrap();
    assert!(r.block_checksum(0).is_some());
    assert_eq!(r.block_checksum(u32::MAX), None);
    assert_eq!(r.block_checksum(10_000), None);
}

#[test]
fn a_reader_without_29_lists_it_as_skipped_and_everything_else_is_unchanged() {
    let bytes = write(Some(&source(1)), true, false);
    let full = PvecReader::open(bytes.clone()).unwrap().descriptor().unwrap();
    let config = ReaderConfig {
        capabilities: ReaderCapabilities::v1().without(CapabilityId::new(29)),
        ..ReaderConfig::default()
    };
    let old = PvecReader::open_with_config(bytes, config).unwrap();
    assert_eq!(old.skipped_effects(), [(CapabilityId::new(29), Effect::Uncomponented)]);
    let d = old.descriptor().unwrap();
    assert_eq!(d.source, None);
    assert_eq!(d.skipped, [CapabilityId::new(29)]);
    assert_eq!(
        (d.artifact_digest, d.format, d.metres_per_unit),
        (full.artifact_digest, full.format, full.metres_per_unit)
    );
    assert_eq!(old.entities().unwrap().len(), 7, "the geometry reads as before");
}

#[test]
fn the_indexed_writer_keeps_the_record() {
    let r = PvecReader::open(write(Some(&source(4)), false, true)).unwrap();
    assert_eq!(r.descriptor().unwrap().source, Some(source(4)));
}

#[test]
fn a_record_the_rules_refuse_is_an_error_at_the_call_with_its_rule() {
    let mut w = PvecWriter::new(manifest()).unwrap();
    let e = w.source_revision(&SourceRevision { label: "x".repeat(256), ..source(1) }).unwrap_err();
    assert!(e.to_string().contains("SRC-03"), "{e}");
}

/// The two revisions of the corpus entry (pvec#332), each stamped with its own source record: the same drawing
/// compiled twice. The descriptors differ in `source` and in `artifact_digest`, and what did not change is still
/// the same stored block in both.
#[test]
fn the_two_revisions_corpus_entry_gives_two_descriptors_that_differ_in_source_and_digest() {
    let stamped: Vec<PvecReader> = pvec_bench::build_revisions("two-revisions")
        .unwrap()
        .into_iter()
        .enumerate()
        .map(|(i, artifact)| {
            let plain = PvecReader::open(artifact).unwrap();
            let mut w = PvecWriter::new(plain.manifest().clone()).unwrap();
            for (id, curve) in plain.entities().unwrap() {
                w.push(id, &curve).unwrap();
            }
            w.source_revision(&source(i as u8 + 1)).unwrap();
            PvecReader::open(w.finish().unwrap()).unwrap()
        })
        .collect();
    assert_eq!(stamped.len(), 2);
    let (a, b) = (stamped[0].descriptor().unwrap(), stamped[1].descriptor().unwrap());
    assert_eq!(a.source, Some(source(1)));
    assert_eq!(b.source, Some(source(2)));
    assert_ne!(a.artifact_digest, b.artifact_digest);
    let (ca, cb) = (checksums(&stamped[0]), checksums(&stamped[1]));
    assert!(ca.iter().any(|c| cb.contains(c)), "a block the two share byte for byte has one checksum");
}
