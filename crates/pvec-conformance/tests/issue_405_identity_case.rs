//! Issue #405: the `identity` conformance case, `pvec identity check`, which holds a second producer to the three promises.

use pvec_conformance::exit;
use pvec_container::compress::CodecPolicy;
use pvec_container::identity::{IdentityHeader, IdentityTable, Keyed, Previous, carry, id_map};
use pvec_container::integrity::{Integrity, sha256};
use pvec_container::reader::{ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::writer::{ContainerWriter, EntityMeta, WriterConfig, WriterOptions};
use pvec_container::{Bounds, LengthUnit, Metadata};
use pvec_entity::{EntityId, StableId};
use std::path::{Path, PathBuf};

const SCHEME: u16 = 5;

struct Rev {
    bytes: Vec<u8>,
    map: Vec<u8>,
    table: IdentityTable,
    digest: [u8; 32],
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pvec-405-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sealed(table: Option<&IdentityTable>, entities: u32) -> Vec<u8> {
    let config = WriterConfig {
        unit: LengthUnit::Millimetre,
        metadata: Metadata {
            producer_id: "issue-405".into(),
            producer_version: "1".into(),
            corpus_revision: None,
        },
        bounds: Some(Bounds { min: [0.0, 0.0], max: [100.0, 100.0] }),
        capabilities: Vec::new(),
    };
    let mut w = ContainerWriter::with_options(
        config,
        WriterOptions { integrity: Integrity::Full, codecs: CodecPolicy::NONE },
    );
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

fn finish(table: IdentityTable, map: Vec<u8>) -> Rev {
    let bytes = sealed(Some(&table), table.len() as u32);
    let reader = ContainerReader::open(MemorySource::new(bytes.as_slice()), ReaderConfig::default()).unwrap();
    let digest = reader.manifest().artifact_digest.expect("a sealed file has a digest");
    drop(reader);
    Rev { bytes, map, table, digest }
}

fn keyed<'a>(keys: &'a [(&'a [u8], u64)]) -> Vec<Keyed<'a>> {
    keys.iter().map(|(k, d)| Keyed { key: k, digest: *d }).collect()
}

fn first(keys: &[(&[u8], u64)]) -> Rev {
    let (table, map) = carry(SCHEME, b"plan", None, &keyed(keys)).unwrap();
    finish(table, map)
}

fn next(old: &Rev, keys: &[(&[u8], u64)]) -> Rev {
    let previous = Previous { header: &old.table.header, artifact_digest: old.digest, map: &old.map };
    let (table, map) = carry(SCHEME, b"", Some(previous), &keyed(keys)).unwrap();
    finish(table, map)
}

fn handmade(
    old: &Rev,
    keys: &[(&[u8], u64)],
    ids: &[u64],
    changed: &[u32],
    next_id: u64,
    parent: [u8; 32],
) -> Rev {
    let mut header: IdentityHeader = old.table.header.clone();
    header.ordinal += 1;
    header.parent = parent;
    header.next_id = next_id;
    let table = IdentityTable::new(
        header.clone(),
        ids.iter().copied().map(StableId::new).collect(),
        changed.to_vec(),
    )
    .unwrap();
    let map = id_map(&header, &keyed(keys), &table).unwrap();
    let mut table = table;
    table.header.id_map = sha256(&map);
    finish(table, map)
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> String {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().to_string()
}

fn check(dir: &Path, old: &Rev, new: &Rev, extra: &[&str]) -> (pvec_conformance::Outcome, bool) {
    let mut args: Vec<String> = vec!["identity".into(), "check".into()];
    args.push(write(dir, "old.pvec", &old.bytes));
    args.push(write(dir, "old.map", &old.map));
    args.push(write(dir, "new.pvec", &new.bytes));
    args.push(write(dir, "new.map", &new.map));
    args.extend(extra.iter().map(|s| s.to_string()));
    pvec_conformance::run(&args)
}

const R0: [(&[u8], u64); 3] = [(b"a", 1), (b"b", 1), (b"c", 1)];

fn failed(outcome: &pvec_conformance::Outcome) -> String {
    outcome.human.clone()
}

#[test]
fn issue_405_a_producer_that_keeps_the_promises_conforms_across_a_chain() {
    let dir = scratch("chain");
    let r0 = first(&R0);
    let r1 = next(&r0, &[(b"a", 1), (b"c", 2), (b"d", 1)]);
    let r2 = next(&r1, &[(b"a", 1), (b"c", 2), (b"d", 1), (b"b", 1), (b"e", 1)]);
    for (old, new) in [(&r0, &r1), (&r1, &r2)] {
        let (outcome, as_json) = check(&dir, old, new, &["--format", "json"]);
        assert_eq!(outcome.exit, exit::CONFORMS, "{}", failed(&outcome));
        assert!(as_json);
        let text = outcome.report.render();
        assert!(text.contains("\"conforms\":true"), "{text}");
        assert!(text.contains("retired_ids_are_not_reused"), "{text}");
    }
    assert_eq!(r2.table.header.ordinal, 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_405_reusing_a_retired_id_is_named() {
    let dir = scratch("reuse");
    let r0 = first(&R0);
    let keys: [(&[u8], u64); 3] = [(b"a", 1), (b"c", 1), (b"d", 1)];
    let cheat = handmade(&r0, &keys, &[0, 2, 1], &[0, 0, 1], 3, r0.digest);
    let (outcome, _) = check(&dir, &r0, &cheat, &[]);
    assert_eq!(outcome.exit, exit::NONCONFORMING);
    assert!(failed(&outcome).contains("retired_ids_are_not_reused"), "{}", failed(&outcome));
    assert!(failed(&outcome).contains("new_keys_get_the_next_ids"), "{}", failed(&outcome));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_405_renumbering_a_kept_key_is_named() {
    let dir = scratch("renumber");
    let r0 = first(&R0);
    let keys: [(&[u8], u64); 3] = [(b"a", 1), (b"c", 1), (b"d", 1)];
    let cheat = handmade(&r0, &keys, &[3, 2, 4], &[0, 0, 1], 5, r0.digest);
    let (outcome, _) = check(&dir, &r0, &cheat, &[]);
    assert_eq!(outcome.exit, exit::NONCONFORMING);
    assert!(failed(&outcome).contains("kept_keys_keep_their_ids"), "{}", failed(&outcome));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_405_an_edit_that_does_not_move_changed_at_is_named() {
    let dir = scratch("changed");
    let r0 = first(&R0);
    let keys: [(&[u8], u64); 3] = [(b"a", 9), (b"c", 1), (b"d", 1)];
    let cheat = handmade(&r0, &keys, &[0, 2, 3], &[0, 0, 1], 4, r0.digest);
    let (outcome, _) = check(&dir, &r0, &cheat, &[]);
    assert_eq!(outcome.exit, exit::NONCONFORMING);
    assert!(failed(&outcome).contains("changed_at_follows_the_digest"), "{}", failed(&outcome));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_405_a_revision_that_does_not_name_its_parent_is_named() {
    let dir = scratch("parent");
    let r0 = first(&R0);
    let keys: [(&[u8], u64); 3] = [(b"a", 1), (b"c", 1), (b"d", 1)];
    let cheat = handmade(&r0, &keys, &[0, 2, 3], &[0, 0, 1], 4, [7; 32]);
    let (outcome, _) = check(&dir, &r0, &cheat, &[]);
    assert_eq!(outcome.exit, exit::NONCONFORMING);
    assert!(failed(&outcome).contains("parent_is_the_old_artifact"), "{}", failed(&outcome));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_405_a_map_that_is_not_the_one_the_header_names_is_named() {
    let dir = scratch("map");
    let r0 = first(&R0);
    let mut r1 = next(&r0, &[(b"a", 1), (b"c", 1), (b"d", 1)]);
    let other = next(&r0, &[(b"a", 1), (b"c", 1), (b"e", 1)]);
    r1.map = other.map;
    let (outcome, _) = check(&dir, &r0, &r1, &[]);
    assert_eq!(outcome.exit, exit::NONCONFORMING);
    assert!(failed(&outcome).contains("new_map_is_the_one_named"), "{}", failed(&outcome));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_405_two_compiles_of_the_same_inputs_are_the_same_bytes_or_not() {
    let dir = scratch("same");
    let r0 = first(&R0);
    let again = first(&R0);
    let (outcome, _) = check(&dir, &r0, &again, &["--same-inputs"]);
    assert_eq!(outcome.exit, exit::CONFORMS, "{}", failed(&outcome));
    let other = first(&[(b"a", 1), (b"b", 1), (b"z", 1)]);
    let (outcome, _) = check(&dir, &r0, &other, &["--same-inputs"]);
    assert_eq!(outcome.exit, exit::NONCONFORMING);
    assert!(failed(&outcome).contains("artifacts_are_the_same_bytes"), "{}", failed(&outcome));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_405_a_file_with_no_identity_unreadable_files_and_a_wrong_command_line_are_not_conformance_answers() {
    let dir = scratch("refusals");
    let r0 = first(&R0);
    let bare = Rev { bytes: sealed(None, 3), map: Vec::new(), table: r0.table.clone(), digest: [0; 32] };
    let (outcome, _) = check(&dir, &r0, &bare, &[]);
    assert_eq!(outcome.exit, exit::REFUSED, "{}", failed(&outcome));
    let args: Vec<String> =
        ["identity", "check", "/nonexistent/a", "/nonexistent/b", "/nonexistent/c", "/nonexistent/d"]
            .iter()
            .map(|s| s.to_string())
            .collect();
    assert_eq!(pvec_conformance::run(&args).0.exit, exit::IO);
    let args: Vec<String> = ["identity", "check", "a", "b", "c"].iter().map(|s| s.to_string()).collect();
    assert_eq!(pvec_conformance::run(&args).0.exit, exit::USAGE);
    std::fs::remove_dir_all(&dir).unwrap();
}
