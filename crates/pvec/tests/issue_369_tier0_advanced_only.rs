//! Issue #369: a writer asked for Tier 0 reports the same refusals whatever the drawing holds. A drawing with no hot
//! entity (splines and composites only, which stay in no leaf) used to return early at the seal, before the Tier 0
//! checks, so a bad bound or a gap in the ids was written as a plain file with no error. Each case is run on the
//! writer that keeps its pushes in memory and on the one that keeps them in files, and the refusal is held to be the
//! one the same mistake gets when the drawing also holds a polyline.
#![cfg(feature = "unstable-stream")]

use pvec::{Bounds2, Curve, CurveRef, EntityId, Manifest, PvecError, PvecReader, PvecWriter};
use pvec_geometry::{BSpline, Point2, Polyline};
use std::sync::atomic::{AtomicU32, Ordering};

fn id(i: u32) -> EntityId {
    EntityId::new(i).unwrap()
}

fn spline(x: f64) -> Curve {
    let p = |x, y| Point2 { x, y };
    Curve::BSpline(
        BSpline::new(
            2,
            vec![p(x, 10.0), p(x + 30.0, 50.0), p(x + 60.0, 10.0)],
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        )
        .unwrap(),
    )
}

/// One drawing: the curve at each id, a composite after them when asked.
struct Drawing {
    curves: Vec<(u32, Curve)>,
    composite: Option<(u32, [u32; 2])>,
}

#[derive(Clone, Copy, Debug)]
enum Keeps {
    Memory,
    Files,
}

/// The file the writer gives for the drawing under a Tier 0 bound, or the rule it refuses with.
fn write(keeps: Keeps, bound: Option<f64>, d: &Drawing) -> Result<Vec<u8>, String> {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "pvec-369-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = Manifest {
        metres_per_unit: 1.0,
        bounds: Bounds2 { min: [0.0, 0.0], max: [1000.0, 1000.0] },
        capabilities: Vec::new(),
        producer_id: "issue-369".into(),
        producer_version: "1".into(),
    };
    let mut w = PvecWriter::new_indexed(manifest, 16, bound).unwrap();
    if let Keeps::Files = keeps {
        w = w.with_spill(&dir, 4096).unwrap();
    }
    for (i, c) in &d.curves {
        w.push(id(*i), c).map_err(|e| format!("push: {e:?}"))?;
    }
    if let Some((i, [a, b])) = d.composite {
        let bounds = Bounds2 { min: [0.0, 0.0], max: [200.0, 60.0] };
        w.push_composite(id(i), &[CurveRef { entity: id(a) }, CurveRef { entity: id(b) }], bounds, false)
            .map_err(|e| format!("push: {e:?}"))?;
    }
    let mut out = Vec::new();
    let r = w.finish_to(&mut out).map(|_| out).map_err(|e| match e {
        PvecError::Write { rule } => rule,
        other => format!("{other:?}"),
    });
    let _ = std::fs::remove_dir_all(&dir);
    r
}

fn splines(ids: &[u32]) -> Drawing {
    Drawing { curves: ids.iter().map(|i| (*i, spline(f64::from(*i) * 60.0))).collect(), composite: None }
}

/// The same mistake in a drawing whose first entity is a polyline, which is the case that always had its checks.
fn with_polyline(ids: &[u32]) -> Drawing {
    let mut d = splines(ids);
    let line = Polyline::new(vec![Point2 { x: 1.0, y: 1.0 }, Point2 { x: 5.0, y: 4.0 }]).unwrap();
    d.curves[0].1 = Curve::Polyline(line);
    d
}

const BOTH: [Keeps; 2] = [Keeps::Memory, Keeps::Files];
const GOOD: f64 = 0.05;

#[test]
fn issue_369_a_gap_in_the_ids_is_refused_when_the_drawing_has_no_hot_entity() {
    for keeps in BOTH {
        let expect = write(keeps, Some(GOOD), &with_polyline(&[0, 2])).unwrap_err();
        let got = write(keeps, Some(GOOD), &splines(&[0, 2]));
        assert_eq!(got, Err(expect), "{keeps:?}: splines at 0 and 2");
        // a composite is an advanced curve too, and an id past it leaves the same gap
        let d = Drawing { composite: Some((3, [0, 1])), ..splines(&[0, 1]) };
        assert!(write(keeps, Some(GOOD), &d).is_err(), "{keeps:?}: composite at 3 after 0 and 1");
    }
}

#[test]
fn issue_369_a_bound_that_is_not_finite_and_above_zero_is_refused_when_the_drawing_has_no_hot_entity() {
    for keeps in BOTH {
        for bad in [f64::NAN, 0.0, -1.0, f64::INFINITY] {
            let expect = write(keeps, Some(bad), &with_polyline(&[0, 1])).unwrap_err();
            let got = write(keeps, Some(bad), &splines(&[0, 1]));
            assert_eq!(got, Err(expect), "{keeps:?}: bound {bad}");
        }
    }
}

#[test]
fn issue_369_a_repeated_id_is_still_refused() {
    for keeps in BOTH {
        assert!(write(keeps, Some(GOOD), &splines(&[0, 1, 1])).is_err(), "{keeps:?}");
    }
}

#[test]
fn issue_369_a_valid_bound_still_writes_the_plain_file_and_it_reads_back() {
    for keeps in BOTH {
        let d = Drawing { composite: Some((2, [0, 1])), ..splines(&[0, 1]) };
        let with = write(keeps, Some(GOOD), &d).expect("a dense drawing under a valid bound");
        let without = write(keeps, None, &d).expect("the same drawing with no bound");
        assert!(with == without, "{keeps:?}: nothing to preview, so the same bytes");
        assert_eq!(PvecReader::open(with).unwrap().entities().unwrap().len(), 3);
    }
}

#[test]
fn issue_369_both_writers_refuse_alike() {
    for (ids, bound) in [(&[0u32, 2][..], GOOD), (&[0, 1][..], f64::NAN), (&[1, 2][..], GOOD)] {
        let a = write(Keeps::Memory, Some(bound), &splines(ids));
        let b = write(Keeps::Files, Some(bound), &splines(ids));
        assert!(a.is_err() && b.is_err(), "ids {ids:?} bound {bound}: {a:?} {b:?}");
        assert_eq!(a, b, "ids {ids:?} bound {bound}");
    }
}

#[test]
fn issue_369_a_spline_that_cannot_meet_a_tiny_bound_is_treated_as_it_is_in_a_drawing_with_leaves() {
    // a bound no preview meets: the curve is declared infeasible for Tier 0 and stays exact, which is not a refusal,
    // so the answer must be the same with and without a polyline beside it
    for keeps in BOTH {
        for tiny in [10f64.powi(-12), 10f64.powi(-300)] {
            let a = write(keeps, Some(tiny), &splines(&[0, 1]));
            let b = write(keeps, Some(tiny), &with_polyline(&[0, 1]));
            assert_eq!(a.is_ok(), b.is_ok(), "{keeps:?} bound {tiny}: {a:?} {b:?}");
            if let (Err(a), Err(b)) = (&a, &b) {
                assert_eq!(a, b, "{keeps:?} bound {tiny}");
            }
        }
    }
}
