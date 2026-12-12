//! Issue #338 (E2.3): `tessellate_into` appends exactly what `tessellate` returns, bit for bit, with the same
//! errors on the same inputs, and an error leaves the caller's buffer and the scratch as they were.
//! (That `tessellate` itself still gives what it gave before the change is `issue_e23_golden.rs`.)

mod support;

use pvec::{
    Conformance, Curve, PvecError, TessScratch, Tessellate, Tessellation, TessellationContext,
    TessellationReport,
};
use pvec_geometry::{Line, Point2, Vector2};
use support::{bits, contexts, curves};

fn p(x: f64, y: f64) -> Point2 {
    Point2 { x, y }
}

#[test]
fn issue_338_every_curve_and_context_gives_the_same_vertices_and_the_same_errors() {
    let mut scratch = TessScratch::default();
    let mut out: Vec<[f64; 2]> = Vec::new();
    let mut compared = 0;
    for (name, curve) in curves() {
        for ctx in contexts() {
            out.clear();
            let owned = curve.tessellate(&ctx);
            let into = curve.tessellate_into(&ctx, &mut scratch, &mut out);
            match (owned, into) {
                (Ok(t), Ok(r)) => {
                    assert_eq!(bits(&t.vertices), bits(&out), "{name}: vertices differ");
                    assert_eq!(r.vertices, t.vertices.len(), "{name}");
                    assert_eq!(
                        r.achieved_screen_error_px.to_bits(),
                        t.achieved_screen_error_px.to_bits(),
                        "{name}"
                    );
                    assert_eq!(r.achieved_world_error.to_bits(), t.achieved_world_error.to_bits(), "{name}");
                    assert_eq!(r.conformance, Conformance::DisplayFidelity);
                    compared += 1;
                }
                (Err(a), Err(b)) => {
                    assert_eq!(format!("{a:?}"), format!("{b:?}"), "{name}: the errors differ");
                    assert!(out.is_empty(), "{name}: an error left {} vertices behind", out.len());
                }
                (a, b) => panic!("{name}: tessellate gave {a:?} and tessellate_into gave {b:?}"),
            }
            assert!(scratch.is_empty(), "{name}: the scratch was not left empty");
        }
    }
    assert!(compared >= 40, "the fixtures have to succeed often enough to compare, got {compared}");
}

#[test]
fn issue_338_a_second_call_into_the_same_scratch_gives_the_same_bits() {
    let ctx = contexts()[0];
    let mut scratch = TessScratch::default();
    for (name, curve) in curves() {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let ra = curve.tessellate_into(&ctx, &mut scratch, &mut a);
        let rb = curve.tessellate_into(&ctx, &mut scratch, &mut b);
        assert_eq!(ra.is_ok(), rb.is_ok(), "{name}");
        assert_eq!(bits(&a), bits(&b), "{name}: a used scratch changed the answer");
    }
}

#[test]
fn issue_338_vertices_are_appended_after_what_the_buffer_already_holds() {
    let ctx = contexts()[0];
    let mut scratch = TessScratch::default();
    for (name, curve) in curves() {
        let want = curve.tessellate(&ctx).unwrap();
        let mut out = vec![[-1.0, -2.0], [-3.0, -4.0]];
        let r = curve.tessellate_into(&ctx, &mut scratch, &mut out).unwrap();
        assert_eq!(&out[..2], &[[-1.0, -2.0], [-3.0, -4.0]], "{name}: the prefix moved");
        assert_eq!(bits(&out[2..]), bits(&want.vertices), "{name}");
        assert_eq!(r.vertices, out.len() - 2, "{name}: the report counts what this call appended");
    }
}

#[test]
fn issue_338_a_failed_call_cuts_the_buffer_back_to_its_entry_length() {
    let mut scratch = TessScratch::default();
    let base = contexts()[0];
    let tight = TessellationContext { max_segments: 6, ..base };
    let (_, curve) = curves().into_iter().find(|(n, _)| *n == "big bspline").unwrap();
    let mut out = vec![[7.0, 8.0], [9.0, 10.0], [11.0, 12.0]];
    let err = curve.tessellate_into(&tight, &mut scratch, &mut out).unwrap_err();
    assert!(matches!(err, PvecError::ErrorBudgetUnmet { .. }), "{err:?}");
    assert_eq!(out, vec![[7.0, 8.0], [9.0, 10.0], [11.0, 12.0]]);
    assert!(scratch.is_empty());
    // an unbounded line is refused too, and the scratch is reusable after it
    let line = Curve::Line(Line::new(p(0.0, 0.0), Vector2::new(1.0, 0.0)).unwrap());
    assert!(line.tessellate_into(&base, &mut scratch, &mut out).is_err());
    assert_eq!(out.len(), 3);
    assert!(scratch.is_empty());
    let ok = curve.tessellate_into(&base, &mut scratch, &mut out).unwrap();
    assert_eq!(out.len(), 3 + ok.vertices);
}

#[test]
fn issue_338_max_segments_still_caps_the_output_whatever_the_buffer_holds() {
    let mut scratch = TessScratch::default();
    let base = contexts()[0];
    let ctx = TessellationContext { max_segments: 64, ..base };
    let mut out = vec![[0.0, 0.0]; 1000];
    for (name, curve) in curves() {
        out.truncate(1000);
        if let Ok(r) = curve.tessellate_into(&ctx, &mut scratch, &mut out) {
            assert!(r.vertices <= 65, "{name}: {} vertices over a cap of 64 segments", r.vertices);
            assert_eq!(out.len(), 1000 + r.vertices);
        }
    }
    // the largest cap there is does not make the call reserve it (issue 236)
    let huge = TessellationContext { max_segments: usize::MAX, ..base };
    let (_, circle) = curves().into_iter().find(|(n, _)| *n == "circle").unwrap();
    let mut out = Vec::new();
    let r = circle.tessellate_into(&huge, &mut scratch, &mut out).unwrap();
    assert!(out.capacity() < 1 << 20, "reserved {} for {} vertices", out.capacity(), r.vertices);
}

/// Somebody else's `impl Tessellate` that only knows the old method still compiles and gets the new one.
struct Fixed;

impl Tessellate for Fixed {
    fn tessellate(&self, ctx: &TessellationContext) -> Result<Tessellation, PvecError> {
        if ctx.max_segments == 0 {
            return Err(PvecError::BadContext { reason: "none".into() });
        }
        Ok(Tessellation {
            vertices: vec![[0.0, 1.0], [2.0, 3.0]],
            achieved_screen_error_px: 0.5,
            achieved_world_error: 0.25,
            conformance: Conformance::DisplayFidelity,
        })
    }
}

#[test]
fn issue_338_the_default_body_appends_what_tessellate_returns() {
    let ctx = contexts()[0];
    let mut scratch = TessScratch::default();
    let mut out = vec![[9.0, 9.0]];
    let r = Fixed.tessellate_into(&ctx, &mut scratch, &mut out).unwrap();
    assert_eq!(out, vec![[9.0, 9.0], [0.0, 1.0], [2.0, 3.0]]);
    assert_eq!(
        r,
        TessellationReport {
            vertices: 2,
            achieved_screen_error_px: 0.5,
            achieved_world_error: 0.25,
            conformance: Conformance::DisplayFidelity
        }
    );
    let bad = TessellationContext { max_segments: 0, ..ctx };
    assert!(Fixed.tessellate_into(&bad, &mut scratch, &mut out).is_err());
    assert_eq!(out.len(), 3, "an error cuts the buffer back to its entry length");
}
