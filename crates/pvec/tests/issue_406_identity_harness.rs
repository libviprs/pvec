#![cfg(feature = "unstable-stream")]
#![allow(missing_docs)]

use pvec_container::reader::{ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use std::collections::BTreeMap;
use std::process::Command;

const ENTITIES: &str = "3000";

fn scratch(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pvec406-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn example(name: &str, args: &[&str]) -> BTreeMap<String, String> {
    let out = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args(["run", "-q", "-p", "pvec-facade", "--features", "unstable-stream", "--example", name, "--"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{name} {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8(out.stdout).unwrap();
    text.lines()
        .last()
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|kv| kv.split_once('=').map(|(k, v)| (k.to_string(), v.to_string())))
        .collect()
}

fn writer(identity: &str, root: &std::path::Path) -> BTreeMap<String, String> {
    let root = root.to_str().unwrap();
    example("writer_memory", &["spill", "streaming", ENTITIES, "8", root, &format!("identity={identity}")])
}

#[test]
fn issue_406_writer_memory_takes_an_identity_argument_and_names_it_in_its_line() {
    let dir = scratch("writer");
    let off = writer("off", &dir);
    assert_eq!(off["identity"], "off");
    let first = writer("first", &dir);
    assert_eq!(first["identity"], "first");
    assert!(first["id_map_bytes"].parse::<u64>().unwrap() > 0, "{first:?}");
    assert_ne!(first["sha256"], off["sha256"], "the identity blocks are in the file");
    let second = writer("second", &dir);
    assert_eq!(second["identity"], "second");
    assert!(second["id_map_bytes"].parse::<u64>().unwrap() > 0, "{second:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_406_the_second_revision_the_harness_writes_is_ordinal_one_of_the_first() {
    let dir = scratch("revisions");
    writer("second", &dir);
    let open = |name: &str| {
        let bytes = std::fs::read(dir.join(name)).unwrap();
        let r = ContainerReader::open(MemorySource::new(bytes), ReaderConfig::default()).unwrap();
        (r.identity().unwrap().unwrap(), r.manifest().artifact_digest)
    };
    let (first, first_digest) = open(&format!("identity-{ENTITIES}-first.pvec"));
    let (second, _) = open(&format!("identity-{ENTITIES}-second.pvec"));
    assert_eq!((first.ordinal, second.ordinal), (0, 1));
    assert_eq!(first.lineage, second.lineage);
    assert_eq!(Some(second.parent), first_digest);
    assert!(second.next_id > first.next_id, "the second revision adds keys");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn issue_406_identity_read_times_the_table_and_one_resolve() {
    let dir = scratch("read");
    writer("second", &dir);
    let file = dir.join(format!("identity-{ENTITIES}-second.pvec"));
    let line = example("identity_read", &[file.to_str().unwrap()]);
    assert!(line["entities"].parse::<u32>().unwrap() >= 2900, "{line:?}");
    assert!(line.contains_key("identity_table_s") && line.contains_key("resolve_ns"), "{line:?}");
    assert!(line["resolution"].starts_with("Exact") || line["resolution"].starts_with("Changed"), "{line:?}");
    assert!(line["peak_kib"].parse::<u64>().is_ok(), "{line:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}
