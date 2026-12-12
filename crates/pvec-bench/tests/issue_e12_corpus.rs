//! Issue E1.2 (pvec#332): the corpus gets seven more entries, and the lock is regenerated on purpose. Each test
//! is named for what the issue asks of an entry. The 10^7 and 10^8 rows are `#[ignore]` and run by hand.

use pvec_bench::{bounds, build, build_revisions, counts};
use pvec_container::blocks::raster::KIND_TILES;
use pvec_container::source::MemorySource;
use pvec_container::{ContainerReader, ReaderConfig};
use pvec_corpus::json::{self, Value};
use pvec_corpus::sha256::hex_digest;
use std::fs;
use std::path::PathBuf;

const NEW: [&str; 7] = [
    "hatch-text-1e5",
    "raster-mix",
    "repeated-blocks-1e5",
    "architectural-1e7",
    "synthetic-1e8",
    "two-revisions",
    "revision-chain",
];
/// The entries a default run rebuilds.
const SMALL: [&str; 5] =
    ["hatch-text-1e5", "raster-mix", "repeated-blocks-1e5", "two-revisions", "revision-chain"];

fn lock() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("benches/corpus/corpus.post159.lock.json");
    let text = fs::read_to_string(path).expect("the lock");
    json::parse(text.as_bytes()).expect("the lock parses as strict JSON")
}

fn entry(name: &str) -> Value {
    let lock = lock();
    let all = lock.get("entries").and_then(Value::as_arr).expect("entries");
    all.iter()
        .find(|e| e.get("name").and_then(Value::as_str) == Some(name))
        .unwrap_or_else(|| panic!("{name} is not in the lock"))
        .clone()
}

fn n(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(Value::as_int).unwrap_or_else(|| panic!("no integer `{key}` in {v:?}"))
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_else(|| panic!("no string `{key}` in {v:?}"))
}

fn revisions(name: &str) -> Vec<Value> {
    entry(name)
        .get("revisions")
        .and_then(Value::as_arr)
        .unwrap_or_else(|| panic!("{name}: no revisions"))
        .to_vec()
}

#[test]
fn the_seven_entries_exist_in_the_lock() {
    for name in NEW {
        let e = entry(name);
        assert_eq!(s(&e, "obtain"), "generator", "{name}");
        assert!(n(&e, "entities") > 0 && n(&e, "bytes") > 0, "{name}");
    }
}

#[test]
fn the_generated_entries_match_their_digest_counts_and_bounds_and_are_deterministic() {
    for name in SMALL {
        let e = entry(name);
        let bytes = build(name).unwrap_or_else(|why| panic!("{why}"));
        assert_eq!(hex_digest(&bytes), s(&e, "sha256"), "{name}: digest");
        assert_eq!(bytes.len() as i64, n(&e, "bytes"), "{name}: size");
        let live = counts(&bytes).expect("counts");
        assert_eq!(live.values().sum::<u64>() as i64, n(&e, "entities"), "{name}: entities");
        for (cap, v) in e.get("counts").and_then(Value::as_obj).expect("counts") {
            assert_eq!(live.get(cap).copied(), v.as_int().map(|i| i as u64), "{name}: {cap}");
        }
        assert_eq!(bounds(&bytes).expect("bounds").len(), 4);
        assert!(build(name).expect("a second build") == bytes, "{name}: same seed, same bytes");
    }
}

#[test]
fn hatch_and_text_are_dense_streams_next_to_geometry() {
    let e = entry("hatch-text-1e5");
    assert_eq!(n(&e, "entities"), 100_000);
    let c = e.get("counts").and_then(Value::as_obj).expect("counts");
    let of =
        |k: &str| c.iter().find(|(name, _)| name.as_str() == k).and_then(|(_, v)| v.as_int()).unwrap_or(0);
    assert!(of("line") * 100 >= 100_000 * 50, "hatch lines are at least half of the entities");
    assert!(
        of("polyline") + of("trimmed_curve") + of("circle") >= 5_000,
        "glyph strokes and geometry are there"
    );
}

#[test]
fn raster_mix_carries_vector_over_raster_tiles() {
    let e = entry("raster-mix");
    assert!(n(e.get("rasters").expect("rasters"), "tiles") > 0);
    let bytes = build("raster-mix").expect("builds");
    let r =
        ContainerReader::open(MemorySource::new(bytes.as_slice()), ReaderConfig::default()).expect("opens");
    assert!(r.entries().iter().any(|b| b.kind == KIND_TILES), "the file holds raster tile blocks");
    assert!(n(&e, "entities") >= 100_000, "an architectural entry sits under the raster");
}

#[test]
fn repeated_blocks_keep_the_prototype_and_the_placements_beside_the_flattened_entities() {
    let e = entry("repeated-blocks-1e5");
    let i = e.get("instances").expect("instances");
    let (proto, placements) = (n(i, "prototype_entities"), n(i, "placements"));
    assert!(placements >= 1_000, "thousands of placements");
    assert!(proto >= 20, "a complex block");
    assert_eq!(proto * placements, n(&e, "entities"), "every placement is flattened");
    assert_eq!(s(i, "placements_sha256").len(), 64);
}

#[test]
fn two_revisions_share_ninety_percent_of_their_entities() {
    let r = revisions("two-revisions");
    assert_eq!(r.len(), 2);
    assert_eq!(n(&r[0], "shared_with_previous"), 0);
    let ratio = n(&r[1], "shared_with_previous") as f64 / n(&r[1], "entities") as f64;
    assert!((0.89..=0.91).contains(&ratio), "shared fraction {ratio}");
    assert_ne!(s(&r[0], "sha256"), s(&r[1], "sha256"));
}

#[test]
fn the_writer_only_stream_is_one_artifact_whatever_its_size() {
    use pvec_bench::{Spec, write_streamed};
    let big = Spec::named("synthetic-1e8").expect("the entry");
    assert!(big.writer_only() && big.on_demand);
    let spec = Spec { entities: 200_000, ..*big };
    let scratch = std::env::temp_dir().join(format!("pvec-e12-{}", std::process::id()));
    fs::create_dir_all(&scratch).expect("scratch");
    let out = scratch.join("small.pvec");
    let written = write_streamed(&spec, &scratch, Some(&out)).unwrap_or_else(|why| panic!("{why}"));
    let bytes = fs::read(&out).expect("the tee");
    assert_eq!(bytes.len() as u64, written.bytes);
    assert_eq!(hex_digest(&bytes), written.sha256, "the sink hashes what it wrote");
    assert_eq!(counts(&bytes).expect("reads back").values().sum::<u64>(), 200_000);
    let again = write_streamed(&spec, &scratch, None).unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(again.sha256, written.sha256, "same seed, same bytes");
    fs::remove_dir_all(&scratch).expect("scratch removed");
}

#[test]
fn the_revision_chain_edits_erases_adds_and_draws_again_with_a_key_per_entity() {
    let r = revisions("revision-chain");
    assert_eq!(r.len(), 3);
    let sources = n(&r[0], "sources");
    for k in ["edited", "erased", "added"] {
        assert_eq!(n(&r[1], k), sources / 100, "second revision {k} 1% of the sources");
    }
    assert_eq!(n(&r[2], "redrawn"), n(&r[1], "erased"), "the third draws the erased ones again");
    assert!(n(&r[2], "parts_changed") > 0, "some derived sources change their part count");
    for rev in &r {
        assert_eq!(s(rev, "keys_sha256").len(), 64);
        assert!(n(rev, "keys") == n(rev, "entities"), "one key per entity");
    }
}

#[test]
fn every_revision_digest_in_the_lock_matches_the_rebuilt_artifact() {
    for name in ["two-revisions", "revision-chain"] {
        let built = build_revisions(name).unwrap_or_else(|why| panic!("{why}"));
        let locked = revisions(name);
        assert_eq!(built.len(), locked.len(), "{name}");
        for (b, l) in built.iter().zip(&locked) {
            assert_eq!(hex_digest(b), s(l, "sha256"), "{name}: {}", s(l, "label"));
        }
        assert_eq!(
            hex_digest(built.last().expect("a revision")),
            s(&entry(name), "sha256"),
            "{name}: the entry is its last revision"
        );
    }
}

#[test]
#[ignore = "rebuilds the 10^7 entry; run it by hand on both architectures (release)"]
fn architectural_1e7_is_recorded_with_a_digest_counts_and_on_demand() {
    let e = entry("architectural-1e7");
    assert_eq!(n(&e, "entities"), 10_000_000);
    assert_eq!(e.get("on_demand_only").and_then(Value::as_bool), Some(true));
    assert_eq!(s(&e, "sha256").len(), 64);
}

#[test]
#[ignore = "writes the 10^8 entry through the spill writer; run it by hand (release, tens of GB of scratch)"]
fn synthetic_1e8_is_recorded_writer_only_and_refused_under_the_browser_limits() {
    use pvec_bench::writer_only;
    use pvec_container::limits::LimitKind;
    use pvec_container::{Limits, ReadError};
    let e = entry("synthetic-1e8");
    assert_eq!(n(&e, "entities"), 100_000_000);
    assert_eq!(e.get("writer_only").and_then(Value::as_bool), Some(true));
    let scratch = std::env::var("PVEC_E12_SCRATCH").expect("PVEC_E12_SCRATCH names a scratch directory");
    let out = PathBuf::from(&scratch).join("synthetic-1e8.pvec");
    let written = writer_only("synthetic-1e8", &PathBuf::from(&scratch), Some(&out))
        .unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(written.sha256, s(&e, "sha256"));
    assert_eq!(written.bytes as i64, n(&e, "bytes"));
    let source = pvec_sources::FileSource::open(&out).expect("the file");
    let config = ReaderConfig { limits: Limits::BROWSER, ..ReaderConfig::default() };
    match ContainerReader::open(source, config) {
        Err(ReadError::Limit(l)) => assert_eq!(l.limit, LimitKind::EntitiesPerArtifact),
        other => panic!("expected the entity limit, got {:?}", other.map(|_| ())),
    }
    fs::remove_file(out).expect("scratch removed");
}
