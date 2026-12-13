//! Issue 404: `pvec identity rebuild` rebuilds the id map of an artifact from its source keys.

use pvec_container::identity::{IdentityTable, Keyed, Previous, carry};
use pvec_container::integrity::sha256;
use pvec_container::writer::{ContainerWriter, EntityMeta, WriterConfig};
use pvec_container::{Bounds, LengthUnit, Metadata};
use pvec_entity::EntityId;
use std::path::PathBuf;

const ENTITIES: u32 = 12;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pvec-404-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn artifact(table: Option<&IdentityTable>, entities: u32) -> Vec<u8> {
    let config = WriterConfig {
        unit: LengthUnit::Millimetre,
        metadata: Metadata {
            producer_id: "issue-404".into(),
            producer_version: "1".into(),
            corpus_revision: None,
        },
        bounds: Some(Bounds { min: [0.0, 0.0], max: [100.0, 100.0] }),
        capabilities: Vec::new(),
    };
    let mut w = ContainerWriter::new(config);
    for i in 0..entities {
        let b = Bounds { min: [f64::from(i), 0.0], max: [f64::from(i) + 1.0, 1.0] };
        let meta = EntityMeta { id: EntityId::new(i).unwrap(), style: 0, cell: 0, bounds: b };
        w.push_line(meta, [f64::from(i), 0.0], [f64::from(i) + 1.0, 1.0]).unwrap();
    }
    if let Some(t) = table {
        w.identity(t.clone()).unwrap();
    }
    w.finish().unwrap()
}

struct Lineage {
    artifact: Vec<u8>,
    map: Vec<u8>,
    keys: String,
}

fn second_revision() -> Lineage {
    let k0: Vec<Vec<u8>> = (0..ENTITIES).map(|i| format!("h{i}").into_bytes()).collect();
    let first: Vec<Keyed> = k0.iter().map(|k| Keyed { key: k, digest: 1 }).collect();
    let (t0, m0) = carry(5, b"plan", None, &first).unwrap();
    let mut k1: Vec<Vec<u8>> = k0.iter().filter(|k| k.as_slice() != b"h3").cloned().collect();
    k1.push(b"new-one".to_vec());
    let d1: Vec<u64> = k1.iter().map(|k| if k == b"h9" { 2 } else { 1 }).collect();
    let second: Vec<Keyed> = k1.iter().zip(&d1).map(|(k, d)| Keyed { key: k, digest: *d }).collect();
    let previous = Previous { header: &t0.header, artifact_digest: [9; 32], map: &m0 };
    let (t1, m1) = carry(5, b"", Some(previous), &second).unwrap();
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let keys = k1.iter().zip(&d1).map(|(k, d)| format!("{} {d:016x}\n", hex(k))).collect();
    Lineage { artifact: artifact(Some(&t1), ENTITIES), map: m1, keys }
}

fn run(dir: &std::path::Path, artifact: &[u8], keys: &str) -> (u8, PathBuf) {
    let (a, k, out) = (dir.join("a.pvec"), dir.join("keys.txt"), dir.join("map.bin"));
    std::fs::write(&a, artifact).unwrap();
    std::fs::write(&k, keys).unwrap();
    let _ = std::fs::remove_file(&out);
    let args: Vec<String> =
        ["identity", "rebuild", a.to_str().unwrap(), k.to_str().unwrap(), out.to_str().unwrap()]
            .iter()
            .map(|s| s.to_string())
            .collect();
    (pvec_conformance::run(&args).0.exit, out)
}

#[test]
fn a_lost_id_map_is_rebuilt_byte_for_byte_from_the_keys_and_the_artifact() {
    let dir = scratch("same");
    let l = second_revision();
    let (exit, out) = run(&dir, &l.artifact, &l.keys);
    assert_eq!(exit, pvec_conformance::exit::CONFORMS);
    let rebuilt = std::fs::read(out).unwrap();
    assert_eq!(rebuilt, l.map);
    assert_eq!(sha256(&rebuilt), sha256(&l.map));
}

#[test]
fn keys_that_do_not_give_the_digest_in_the_header_are_nonconforming_and_write_nothing() {
    let dir = scratch("digest");
    let l = second_revision();
    let edited = l.keys.replacen("0000000000000001", "0000000000000007", 1);
    assert_ne!(edited, l.keys);
    let (exit, out) = run(&dir, &l.artifact, &edited);
    assert_eq!(exit, pvec_conformance::exit::NONCONFORMING);
    assert!(!out.exists());
}

#[test]
fn a_keys_file_with_the_wrong_number_of_entities_is_nonconforming() {
    let dir = scratch("count");
    let l = second_revision();
    let short: String = l.keys.lines().skip(1).map(|x| format!("{x}\n")).collect();
    let (exit, out) = run(&dir, &l.artifact, &short);
    assert_eq!(exit, pvec_conformance::exit::NONCONFORMING);
    assert!(!out.exists());
}

#[test]
fn an_artifact_with_no_identity_section_is_refused() {
    let dir = scratch("none");
    let l = second_revision();
    let (exit, out) = run(&dir, &artifact(None, ENTITIES), &l.keys);
    assert_eq!(exit, pvec_conformance::exit::REFUSED);
    assert!(!out.exists());
}

#[test]
fn a_malformed_keys_line_is_an_input_error() {
    let dir = scratch("bad");
    let l = second_revision();
    let (exit, out) = run(&dir, &l.artifact, "zz 12\n");
    assert_eq!(exit, pvec_conformance::exit::IO);
    assert!(!out.exists());
}
