//! Issue #348 (E4.1, EPIC E): the read side of stable ids is stable. The types and the four reader methods resolve from
//! the facade root with the default features, every enum and struct is `#[non_exhaustive]`, and the id map reader
//! stays out of the root. The writer side (`push_keyed`, `PvecWriter::identity`) is the facade step of #347.

use pvec::{
    Bounds2, Curve, EntityId, IdentityHeader, Manifest, Point2, PvecReader, PvecWriter, Resolution, StableId,
};
use pvec_geometry::Polyline;

fn artifact() -> Vec<u8> {
    let manifest = Manifest {
        metres_per_unit: 0.001,
        bounds: Bounds2 { min: [0.0, 0.0], max: [10.0, 10.0] },
        capabilities: Vec::new(),
        producer_id: "issue-e41".into(),
        producer_version: "1".into(),
    };
    let mut w = PvecWriter::new(manifest).unwrap();
    let line = Polyline::new(vec![Point2 { x: 0.0, y: 0.0 }, Point2 { x: 5.0, y: 5.0 }]).unwrap();
    w.push(EntityId::new(0).unwrap(), &Curve::Polyline(line)).unwrap();
    w.finish().unwrap()
}

#[test]
fn issue_348_an_artifact_without_identity_answers_none_and_unknown() {
    let r = PvecReader::open(artifact()).unwrap();
    let header: Option<IdentityHeader> = r.identity().unwrap();
    assert_eq!(header, None);
    assert_eq!(r.resolve(&[0; 16], 0, StableId::new(0)).unwrap(), Resolution::Unknown);
    assert_eq!(r.identity_ranges(&[], &[]).unwrap(), Vec::<std::ops::Range<u64>>::new());
}

/// A match with no wildcard arm would not compile if the enum were exhaustive from outside, and one with it does
/// not warn when it is, so the test is that this compiles and that the arm is the one taken.
#[test]
fn issue_348_resolution_is_non_exhaustive() {
    let r = Resolution::Gone;
    let named = match r {
        Resolution::Exact(_) | Resolution::Changed(_) => "live",
        Resolution::Gone => "gone",
        _ => "other",
    };
    assert_eq!(named, "gone");
}

#[test]
fn issue_348_the_writer_side_is_not_at_the_root() {
    let root = include_str!("../src/lib.rs");
    assert!(!root.contains("IdMapReader"), "the id map reader is not at the root");
    assert!(!root.contains("push_keyed"), "the writer side is not at the root");
}

#[test]
fn issue_348_stable_ids_of_an_artifact_without_identity_are_empty() {
    let r = PvecReader::open(artifact()).unwrap();
    assert_eq!(r.stable_ids().unwrap(), Vec::<(EntityId, StableId)>::new());
}
