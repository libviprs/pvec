//! Issue #338 (E2.3): the curves of the small default corpus entries tessellate, bit for bit, as they did before the
//! rewrite, and `tessellate_into` gives the same bits as `tessellate` for each of them. The table was taken from the
//! old algorithm (main at 0ccc6a1). Set `PVEC_PRINT_GOLDEN` to print it instead of checking it.

use pvec::{PvecError, PvecReader, TessScratch, Tessellate, Tessellation, TessellationContext, Transform2};
use pvec_bench::Spec;

const ENTRIES: [&str; 3] = ["architectural-1e3", "pathological-1e3", "spline-heavy-1e5"];

/// (entry, context, digest of every entity's result in order)
const GOLDEN: &[(&str, usize, u64)] = &[
    ("architectural-1e3", 0, 0x3b3416a75ce0a173),
    ("architectural-1e3", 1, 0xf54a9e80532419b9),
    ("pathological-1e3", 0, 0x104ca8e93e3510e3),
    ("pathological-1e3", 1, 0xb019d0d7c0a3c5ad),
    ("spline-heavy-1e5", 0, 0x82d7b3df954bee4e),
    ("spline-heavy-1e5", 1, 0x3ac9bbf7c3493250),
];

fn digest(rs: &[Result<Tessellation, PvecError>]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for r in rs {
        match r {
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
