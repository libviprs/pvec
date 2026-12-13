//! Issue #343 (E3.1) on the corpus: the streaming writer gives the bytes `new_indexed` gives with the true bounds, and
//! `accepts` agrees with a push and a seal, on the entries of the benchmark corpus and on the gold fixtures of the
//! vendored bundle. The curves are read back from the artifacts the generators write, so both writers start from the
//! one geometry. The small entries run by default; the big ones are `#[ignore]`, in release:
//! `cargo test --release -p pvec-bench --test issue_e31_corpus -- --ignored`.

use pvec::unstable::CELL_CAPACITY;
use pvec::{Bounds2, Curve, EntityId, Manifest, PvecReader, PvecWriter};
use pvec_container::compress::CodecPolicy;
use pvec_container::writer::{ContainerWriter, WriterConfig};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const MAX_ERROR: f64 = 0.05;
const BUDGETS: [u64; 3] = [1, 4096, 1 << 30];
/// A budget of one byte at a million entities is a merge of a million runs; the big entries use these.
const BIG_BUDGETS: [u64; 3] = [1 << 20, 16 << 20, 1 << 30];
/// The entries that are rebuilt by the default run.
const SMALL: [&str; 2] = ["pathological-1e3", "architectural-1e3"];
/// The entries of the ignored run, up to a million entities.
const BIG: [&str; 4] = ["architectural-1e5", "spline-heavy-1e5", "mep-1e5", "architectural-1e6"];

fn root(tag: &str) -> PathBuf {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "pvec-e31c-{}-{tag}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn entries(dir: &Path) -> usize {
    std::fs::read_dir(dir).map(|d| d.count()).unwrap_or(0)
}

fn id(i: u32) -> EntityId {
    EntityId::new(i).unwrap()
}

fn manifest(bounds: Bounds2) -> Manifest {
    Manifest {
        metres_per_unit: 1.0,
        bounds,
        capabilities: Vec::new(),
        producer_id: "issue-e31-corpus".into(),
        producer_version: "1".into(),
    }
}

fn wrong() -> Bounds2 {
    Bounds2 { min: [0.0, 0.0], max: [1.0, 1.0] }
}

/// The curves of an artifact in entity order, and its manifest.
fn curves_of(artifact: &[u8]) -> (Manifest, Vec<Curve>) {
    let r = PvecReader::open(artifact.to_vec()).unwrap();
    let mut all = r.entities().unwrap();
    all.sort_by_key(|(i, _)| i.index());
    (r.manifest().clone(), all.into_iter().map(|(_, c)| c).collect())
}

/// The union of the boxes the writer derives, found with a plain container writer that is given no bounds.
fn true_bounds(m: &Manifest, curves: &[&Curve]) -> Bounds2 {
    let unit = pvec_container::LengthUnit::ALL
        .into_iter()
        .find(|u| u.metres_per_unit().to_bits() == m.metres_per_unit.to_bits())
        .unwrap();
    let config = WriterConfig {
        unit,
        metadata: pvec_container::Metadata {
            producer_id: "oracle".into(),
            producer_version: "1".into(),
            corpus_revision: None,
        },
        bounds: None,
        capabilities: Vec::new(),
    };
    let options = pvec_container::writer::WriterOptions {
        codecs: CodecPolicy::NONE,
        ..pvec_container::writer::WriterOptions::default()
    };
    let mut w = ContainerWriter::with_options(config, options);
    for (i, c) in curves.iter().enumerate() {
        w.push_curve(id(i as u32), 0, 0, c).unwrap();
    }
    PvecReader::open(w.finish().unwrap()).unwrap().manifest().bounds
}

/// A producer's loop: ask first, give dense ids to the curves that pass, and check the identity for three budgets.
/// Returns how many curves passed.
fn check(name: &str, artifact: &[u8], budgets: &[u64], tier0: Option<f64>, limit: usize) -> usize {
    eprintln!("{name}: the artifact is built, {} bytes", artifact.len());
    let (m, mut curves) = curves_of(artifact);
    curves.truncate(limit);
    eprintln!("{name}: {} curves read back", curves.len());
    let tmp = root(name);
    let writer = |budget: u64| {
        PvecWriter::new_streaming(manifest(wrong()), CELL_CAPACITY, tier0, &tmp, budget).unwrap()
    };
    let kept: Vec<&Curve> = {
        let w = writer(1 << 30);
        curves
            .iter()
            .enumerate()
            .filter(|(i, c)| {
                if i % 10_000 == 0 {
                    eprintln!("{name}: accepts at curve {i}");
                }
                let said = w.accepts(c).is_ok();
                // a composite is refused by push as it is by accepts, and the corpus holds no other refusal
                assert_eq!(said, !matches!(c, Curve::Composite(_)), "{name}: accepts on {c:?}");
                said
            })
            .map(|(_, c)| c)
            .collect()
    };
    assert!(!kept.is_empty(), "{name}: nothing kept");
    eprintln!("{name}: {} of {} curves pass accepts", kept.len(), curves.len());
    let mut reference = PvecWriter::new_indexed(
        Manifest { bounds: true_bounds(&m, &kept), ..manifest(wrong()) },
        CELL_CAPACITY,
        tier0,
    )
    .unwrap();
    for (i, c) in kept.iter().enumerate() {
        reference.push(id(i as u32), c).unwrap();
    }
    let expect = reference.finish().unwrap();
    eprintln!("{name}: the new_indexed reference is built, {} bytes", expect.len());
    for budget in budgets {
        let mut w = writer(*budget);
        for (i, c) in kept.iter().enumerate() {
            w.push(id(i as u32), c).expect("a push after accepts said yes");
        }
        let mut out = Vec::new();
        w.finish_to(&mut out).unwrap();
        eprintln!("{name}: budget {budget} streamed, {} bytes", out.len());
        assert!(out == expect, "{name}: budget {budget}: differs from new_indexed with the true bounds");
        assert_eq!(entries(&tmp), 0, "{name}: spill left behind");
    }
    let _ = std::fs::remove_dir_all(&tmp);
    kept.len()
}

/// `accepts` against a writer that is given the curve after one sound entity, push and seal, rule for rule.
fn agree(name: &str, artifact: &[u8], limit: usize) {
    let (_, curves) = curves_of(artifact);
    let tmp = root(name);
    let anchor = curves.iter().find(|c| !matches!(c, Curve::Composite(_))).unwrap().clone();
    let probe = PvecWriter::new_streaming(manifest(wrong()), 16, Some(MAX_ERROR), &tmp, 4096).unwrap();
    for (n, c) in curves.iter().take(limit).enumerate() {
        let said = probe.accepts(c).map_err(|e| format!("{e:?}"));
        let mut w = PvecWriter::new_streaming(manifest(wrong()), 16, Some(MAX_ERROR), &tmp, 4096).unwrap();
        w.push(id(0), &anchor).unwrap();
        let did = w
            .push(id(1), c)
            .and_then(|()| w.finish_to(&mut Vec::new()).map(drop))
            .map_err(|e| format!("{e:?}"));
        assert_eq!(said, did, "{name}: curve {n}: {c:?}");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn issue_e31_the_small_corpus_entries_stream_to_the_bytes_new_indexed_gives_for_three_budgets() {
    for name in SMALL {
        let artifact = pvec_bench::build(name).unwrap();
        let kept = check(name, &artifact, &BUDGETS, Some(MAX_ERROR), usize::MAX);
        assert!(kept >= 900, "{name}: {kept}");
    }
}

#[test]
fn issue_e31_the_gold_fixtures_stream_to_the_bytes_new_indexed_gives_for_three_budgets() {
    let (built, _refused) = pvec_bench::known_truth().unwrap();
    assert!(built.len() >= 10, "{} fixtures", built.len());
    let mut with_curves = 0;
    for (name, artifact) in &built {
        let (_, curves) = curves_of(artifact);
        if curves.iter().all(|c| matches!(c, Curve::Composite(_))) {
            continue;
        }
        check(name, artifact, &BUDGETS, Some(MAX_ERROR), usize::MAX);
        with_curves += 1;
    }
    assert!(with_curves >= 10, "{with_curves} fixtures held a curve a writer takes");
}

#[test]
fn issue_e31_accepts_agrees_with_push_and_the_seal_on_every_curve_of_the_small_and_the_gold_fixtures() {
    for name in SMALL {
        agree(name, &pvec_bench::build(name).unwrap(), usize::MAX);
    }
    let (built, _) = pvec_bench::known_truth().unwrap();
    for (name, artifact) in &built {
        if !curves_of(artifact).1.is_empty() {
            agree(name, artifact, usize::MAX);
        }
    }
}

#[test]
#[ignore = "a hundred thousand entities: run in release"]
fn issue_e31_architectural_1e5_streams_to_the_bytes_new_indexed_gives_for_three_budgets() {
    check(
        "architectural-1e5",
        &pvec_bench::build("architectural-1e5").unwrap(),
        &BIG_BUDGETS,
        Some(MAX_ERROR),
        usize::MAX,
    );
}

/// Tier 0 builds a preview of every spline, about 50 ms each, and the identity run does it five times a curve (the
/// ask, three pushes and the reference), so 100k splines under a Tier 0 bound take hours. The full entry runs with no
/// bound, which is the advanced-only path at scale, and a prefix runs with one.
#[test]
#[ignore = "a hundred thousand entities: run in release"]
fn issue_e31_spline_heavy_1e5_streams_to_the_bytes_new_indexed_gives_for_three_budgets() {
    check(
        "spline-heavy-1e5",
        &pvec_bench::build("spline-heavy-1e5").unwrap(),
        &BIG_BUDGETS,
        None,
        usize::MAX,
    );
}

#[test]
#[ignore = "splines under a Tier 0 bound: run in release"]
fn issue_e31_spline_heavy_1e5_prefix_streams_under_a_tier0_bound_for_three_budgets() {
    check(
        "spline-heavy-1e5",
        &pvec_bench::build("spline-heavy-1e5").unwrap(),
        &BIG_BUDGETS,
        Some(MAX_ERROR),
        1500,
    );
}

#[test]
#[ignore = "a hundred thousand entities: run in release"]
fn issue_e31_mep_1e5_streams_to_the_bytes_new_indexed_gives_for_three_budgets() {
    check("mep-1e5", &pvec_bench::build("mep-1e5").unwrap(), &BIG_BUDGETS, Some(MAX_ERROR), usize::MAX);
}

#[test]
#[ignore = "a million entities: run in release"]
fn issue_e31_the_million_entity_entry_streams_to_the_bytes_new_indexed_gives_for_three_budgets() {
    check(
        "architectural-1e6",
        &pvec_bench::build("architectural-1e6").unwrap(),
        &BIG_BUDGETS,
        Some(MAX_ERROR),
        usize::MAX,
    );
}

#[test]
#[ignore = "up to a million entities: run in release"]
fn issue_e31_accepts_agrees_with_push_and_the_seal_on_a_sample_of_the_big_entries() {
    for name in BIG {
        agree(name, &pvec_bench::build(name).unwrap(), 2000);
    }
}
