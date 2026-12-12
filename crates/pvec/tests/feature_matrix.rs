//! Issue #52: the same semantic type list under every feature combination of the matrix.

#[allow(unused_imports)]
use pvec::components::{
    Fill, HatchStream, LayerStream, LineStyleStream, ProvenanceStream, SemanticClassStream, Skipped, Stream,
    TextStream,
};
#[allow(unused_imports)]
use pvec::{
    Bounds2, CapabilityId, Curve, CurveRef, Domain, EntityId, Manifest, PvecError, PvecReader, PvecWriter,
    Transform2,
};

#[test]
fn issue_52_the_frozen_core_resolves_under_this_feature_combination() {
    // The imports above are the assertion: they compile under std, alloc, mmap, http, wasm and
    // unstable-stream alike, and a missing or renamed type fails the build.
    assert_eq!(std::mem::size_of::<EntityId>(), 4);
}

/// Issue #340 (E2.5): the two exact queries need no feature, because neither touches the stream crate.
#[test]
fn issue_340_curve_distance_and_curve_meets_box_resolve_with_default_features() {
    use pvec::{Point2, curve_distance, curve_meets_box};
    use pvec_geometry::Polyline;
    let line =
        Curve::Polyline(Polyline::new(vec![Point2 { x: 0.0, y: 0.0 }, Point2 { x: 10.0, y: 0.0 }]).unwrap());
    let d = curve_distance(&line, 5.0, 3.0).unwrap();
    assert!((d - 3.0).abs() < 0.001, "{d}");
    assert!(curve_meets_box(&line, [4.0, -1.0], [6.0, 1.0]));
    assert!(!curve_meets_box(&line, [4.0, 1.0], [6.0, 2.0]));
}

#[cfg(feature = "unstable-stream")]
#[test]
fn issue_52_the_unstable_stream_types_resolve_with_the_feature() {
    #[allow(unused_imports)]
    use pvec::unstable::{
        CancelToken, Generation, GenerationClock, ReadPlan, Scene, Tier0Plan, ViewportQuery,
    };
}

/// Issue #340: the deprecated paths in `unstable` still answer, and give the same numbers as the root.
#[cfg(feature = "unstable-stream")]
#[test]
#[allow(deprecated)]
fn issue_340_the_deprecated_unstable_paths_agree_with_the_root() {
    use pvec::{Point2, curve_distance, curve_meets_box};
    use pvec_geometry::Polyline;
    let line =
        Curve::Polyline(Polyline::new(vec![Point2 { x: 0.0, y: 0.0 }, Point2 { x: 10.0, y: 0.0 }]).unwrap());
    assert_eq!(pvec::unstable::curve_distance(&line, 5.0, 3.0), curve_distance(&line, 5.0, 3.0));
    assert_eq!(
        pvec::unstable::curve_meets_box(&line, [4.0, -1.0], [6.0, 1.0]),
        curve_meets_box(&line, [4.0, -1.0], [6.0, 1.0])
    );
}
