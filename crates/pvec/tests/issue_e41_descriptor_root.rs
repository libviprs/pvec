//! Issue #348 (E4.1, EPIC E): the descriptor and the source revision record are stable. They resolve from the
//! facade root with the default features, and the old path under `unstable` names the same types.

use pvec::{
    ArtifactDescriptor, Bounds2, Curve, EntityId, Manifest, Point2, PvecReader, PvecWriter, SourceRevision,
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
fn issue_348_descriptor_reads_from_the_root_with_default_features() {
    let d: ArtifactDescriptor = PvecReader::open(artifact()).unwrap().descriptor().unwrap();
    let none: Option<SourceRevision> = d.source;
    assert_eq!(none, None);
    assert_eq!(d.format.0, 1);
    assert!(d.artifact_digest.is_some());
}

#[test]
fn issue_348_block_checksum_reads_from_the_root_with_default_features() {
    assert!(PvecReader::open(artifact()).unwrap().block_checksum(0).is_some());
}

#[cfg(feature = "unstable-stream")]
#[test]
fn issue_348_the_old_unstable_path_names_the_same_types() {
    let d: pvec::unstable::ArtifactDescriptor = PvecReader::open(artifact()).unwrap().descriptor().unwrap();
    let again: ArtifactDescriptor = d.clone();
    assert_eq!(d, again);
    let none: Option<pvec::unstable::SourceRevision> = None;
    let _: Option<SourceRevision> = none;
}
