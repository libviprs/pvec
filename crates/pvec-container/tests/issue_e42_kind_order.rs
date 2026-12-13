//! Issue #349 (E4.2, EPIC E), found by libviprs #1840: an artifact with a calibration (kind 11) and a source
//! revision (kind 12) must read back. The reader wants the directory strictly ascending by (group, cell, kind,
//! subtype) under LAYOUT-04, so kind 11 comes before kind 12; the writers put 12 first and every PDF page, which
//! always has a calibration, was refused with LAYOUT-04.

mod support;

use pvec_components::{Calibration, Provenance, ScaleClaim, SourceRevision};
use pvec_container::reader::{ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::writer::recalibrate;
use support::art::Art;
use support::fixtures::mixed;

fn calibration(metres: f64) -> Calibration {
    Calibration {
        scale: Some(ScaleClaim {
            metres_per_source_unit: metres,
            provenance: Provenance::Manual,
            uncertainty: None,
            note: String::new(),
        }),
        georeference: None,
        external_id: String::new(),
        ext: None,
    }
}

fn revision() -> SourceRevision {
    SourceRevision {
        source_digest: [7; 32],
        source_length: 4_096,
        producer_params: [8; 32],
        source_kind: 3,
        label: "plan.pdf".into(),
    }
}

fn kinds(bytes: &[u8]) -> Vec<u16> {
    Art::new(bytes.to_vec()).entries.iter().map(|e| e.kind).filter(|k| *k >= 11).collect()
}

fn reads_back(bytes: Vec<u8>) {
    let r = ContainerReader::open(MemorySource::new(bytes), ReaderConfig::default())
        .expect("a calibration and a source revision together open");
    assert_eq!(r.calibration().unwrap(), Some(calibration(0.25)));
    assert_eq!(r.source_revision().unwrap(), Some(revision()));
}

#[test]
fn the_writer_puts_the_calibration_before_the_source_revision_and_the_file_reads_back() {
    let mut w = mixed().load(&[]).expect("the fixture loads");
    w.source_revision(&revision()).unwrap();
    w.calibration(&calibration(0.25)).unwrap();
    let bytes = w.finish().unwrap();
    assert_eq!(kinds(&bytes), vec![11, 12]);
    reads_back(bytes);
}

#[test]
fn the_order_of_the_two_calls_does_not_matter() {
    let mut w = mixed().load(&[]).expect("the fixture loads");
    w.calibration(&calibration(0.25)).unwrap();
    w.source_revision(&revision()).unwrap();
    reads_back(w.finish().unwrap());
}

#[test]
fn the_spill_writer_writes_the_same_bytes_and_they_read_back() {
    let dir = std::env::temp_dir().join(format!("pvec349-order-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = mixed();
    let mut expect = input.load(&[]).unwrap();
    expect.source_revision(&revision()).unwrap();
    expect.calibration(&calibration(0.25)).unwrap();
    let expect = expect.finish().unwrap();
    let mut out = support::VecSink::default();
    let mut w = input.load_spill(&dir, 1 << 20, Default::default()).unwrap();
    w.source_revision(&revision()).unwrap();
    w.calibration(&calibration(0.25)).unwrap();
    w.finish_to(&mut out).unwrap();
    assert!(out.0 == expect, "the spill writer and the in-memory writer give different bytes");
    reads_back(out.0);
}

#[test]
fn recalibrating_a_file_that_has_a_source_revision_keeps_the_directory_ascending() {
    let mut w = mixed().load(&[]).expect("the fixture loads");
    w.source_revision(&revision()).unwrap();
    w.calibration(&calibration(0.5)).unwrap();
    let first = w.finish().unwrap();
    let again = recalibrate(&first, Some(&calibration(0.25))).expect("a file with both re-calibrates");
    assert_eq!(kinds(&again), vec![11, 12]);
    reads_back(again);
    let mut plain = mixed().load(&[]).unwrap();
    plain.source_revision(&revision()).unwrap();
    let added =
        recalibrate(&plain.finish().unwrap(), Some(&calibration(0.25))).expect("adding one re-calibrates");
    assert_eq!(kinds(&added), vec![11, 12]);
    reads_back(added);
}
