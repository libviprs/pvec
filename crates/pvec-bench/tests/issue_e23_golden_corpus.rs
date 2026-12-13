//! Issue #338 (E2.3) and issue #351 (E4.4), the corpus digests.

use pvec::{
    Curve, EntityId, PvecError, PvecReader, TessScratch, Tessellate, Tessellation, TessellationContext,
    Transform2,
};
use pvec_bench::Spec;

const ENTRIES: [&str; 3] = ["architectural-1e3", "pathological-1e3", "spline-heavy-1e5"];

const GOLDEN: &[(&str, usize, u64)] = &[
    ("architectural-1e3", 0, 0x3b3416a75ce0a173),
    ("architectural-1e3", 1, 0xf54a9e80532419b9),
    ("pathological-1e3", 0, 0x104ca8e93e3510e3),
    ("pathological-1e3", 1, 0xb019d0d7c0a3c5ad),
    ("spline-heavy-1e5", 0, 0x82d7b3df954bee4e),
    ("spline-heavy-1e5", 1, 0x3ac9bbf7c3493250),
];

fn digest(rs: impl IntoIterator<Item = impl std::borrow::Borrow<Result<Tessellation, PvecError>>>) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for r in rs {
        match r.borrow() {
            Ok(t) => {
                eat(&(t.vertices.len() as u64).to_le_bytes());
                for v in &t.vertices {
                    eat(&v[0].to_bits().to_le_bytes());
                    eat(&v[1].to_bits().to_le_bytes());
                }
                eat(&t.achieved_screen_error_px.to_bits().to_le_bytes());
                eat(&t.achieved_world_error.to_bits().to_le_bytes());
            }
            Err(e) => eat(format!("{e:?}").as_bytes()),
        }
    }
    h
}

fn contexts() -> [TessellationContext; 2] {
    let base = TessellationContext {
        source_to_map: Transform2::IDENTITY,
        map_to_screen: Transform2::IDENTITY,
        pixel_ratio: 1.0,
        max_screen_error_px: 0.25,
        max_world_error: f64::INFINITY,
        max_segments: 1 << 16,
    };
    [
        base,
        TessellationContext {
            map_to_screen: Transform2::scale(0.05, 0.05).unwrap(),
            max_screen_error_px: 1.0,
            max_segments: 64,
            ..base
        },
    ]
}

#[test]
fn issue_338_the_corpus_tessellates_as_it_did_before_the_rewrite() {
    let mut got = Vec::new();
    for name in ENTRIES {
        let bytes = Spec::named(name).unwrap().artifact().unwrap();
        let curves = PvecReader::open(bytes).unwrap().entities().unwrap();
        assert!(!curves.is_empty(), "{name}");
        for (i, ctx) in contexts().iter().enumerate() {
            let rs: Vec<_> = curves.iter().map(|(_, c)| c.tessellate(ctx)).collect();
            got.push((name, i, digest(&rs)));
        }
    }
    if std::env::var_os("PVEC_PRINT_GOLDEN").is_some() {
        for (name, i, d) in &got {
            println!("    ({name:?}, {i}, {d:#018x}),");
        }
        return;
    }
    assert_eq!(got.len(), GOLDEN.len(), "the entries and the table disagree");
    for (g, w) in got.iter().zip(GOLDEN) {
        assert_eq!(g, w, "{} under context {}", w.0, w.1);
    }
}

#[test]
fn issue_338_tessellate_into_gives_the_bits_of_tessellate_on_the_corpus() {
    let (mut scratch, mut out) = (TessScratch::default(), Vec::new());
    for name in ENTRIES {
        let curves =
            PvecReader::open(Spec::named(name).unwrap().artifact().unwrap()).unwrap().entities().unwrap();
        for ctx in contexts() {
            for (id, curve) in &curves {
                out.clear();
                match (curve.tessellate(&ctx), curve.tessellate_into(&ctx, &mut scratch, &mut out)) {
                    (Ok(t), Ok(r)) => {
                        let bits = |v: &[[f64; 2]]| {
                            v.iter().map(|q| [q[0].to_bits(), q[1].to_bits()]).collect::<Vec<_>>()
                        };
                        assert_eq!(bits(&t.vertices), bits(&out), "{name} entity {id:?}");
                        assert_eq!(
                            r.achieved_screen_error_px.to_bits(),
                            t.achieved_screen_error_px.to_bits()
                        );
                        assert_eq!(r.achieved_world_error.to_bits(), t.achieved_world_error.to_bits());
                    }
                    (Err(a), Err(b)) => {
                        assert_eq!(format!("{a:?}"), format!("{b:?}"), "{name} entity {id:?}");
                        assert!(out.is_empty() && scratch.is_empty());
                    }
                    (a, b) => panic!("{name} entity {id:?}: {a:?} against {b:?}"),
                }
            }
        }
    }
}

const GOLDEN_EXACT: &[(&str, usize, u64)] = &[
    ("architectural-1e3", 0, 0xb7f02087ad48f127),
    ("architectural-1e3", 1, 0xcc6c4f1e52684270),
    ("pathological-1e3", 0, 0x6f31368bd22bf6ba),
    ("pathological-1e3", 1, 0x934267215fd1bd4c),
    ("spline-heavy-1e5", 0, 0x42cbeb85197935f1),
    ("spline-heavy-1e5", 1, 0x0d0b7e613b4bfef7),
];

#[test]
fn issue_351_the_curves_without_a_libm_function_have_the_same_digest_on_every_target() {
    fn uses_libm(c: &Curve) -> bool {
        match c {
            Curve::Circle(_) | Curve::Ellipse(_) => true,
            Curve::Trimmed(t) => uses_libm(t.basis()),
            Curve::Composite(c) => c.segments().iter().any(uses_libm),
            _ => false,
        }
    }
    let (mut exact, mut libm) = (Vec::new(), Vec::new());
    for name in ENTRIES {
        let bytes = Spec::named(name).unwrap().artifact().unwrap();
        let curves = PvecReader::open(bytes).unwrap().entities().unwrap();
        for (i, ctx) in contexts().iter().enumerate() {
            let (with, without): (Vec<_>, Vec<_>) = curves.iter().partition(|(_, c)| uses_libm(c));
            let run = |set: &[&(EntityId, Curve)]| digest(set.iter().map(|(_, c)| c.tessellate(ctx)));
            exact.push((name, i, run(&without)));
            libm.push((name, i, run(&with)));
        }
    }
    if std::env::var_os("PVEC_PRINT_GOLDEN").is_some() {
        for (name, i, d) in &exact {
            println!("    ({:?}, {i}, {d:#018x}),", format!("{name} exact"));
        }
        for (name, i, d) in &libm {
            println!("    ({:?}, {i}, {d:#018x}),", format!("{name} FR-LIBM"));
        }
        return;
    }
    assert_eq!(exact.len(), GOLDEN_EXACT.len(), "the entries and the table disagree");
    for (g, w) in exact.iter().zip(GOLDEN_EXACT) {
        assert_eq!(g, w, "{} under context {}", w.0, w.1);
    }
}
