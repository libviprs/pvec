#![allow(missing_docs)]

use pvec_container::reader::{BlockId, ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn old_reader_output(binary: &str, file: &std::path::Path) -> Vec<String> {
    let out = std::process::Command::new(binary).arg(file).output().expect("the 0.1.0 reader runs");
    String::from_utf8(out.stdout).unwrap().lines().map(str::to_string).collect()
}

#[test]
fn issue_408_every_block_the_0_1_0_reader_decodes_is_the_same_bytes_in_the_current_reader() {
    let binary = std::env::var("PVEC_OLD_READER")
        .expect("PVEC_OLD_READER names the 0.1.0 reader built by tools/compat-old-reader.sh");
    let mut files: Vec<PathBuf> = std::fs::read_dir(root().join("tests/compat"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "pvec"))
        .collect();
    files.sort();
    assert!(files.len() >= 12, "the old corpus is walked: {files:?}");
    let (mut compared, mut new_to_old) = (0usize, 0usize);
    for file in &files {
        let old = old_reader_output(&binary, file);
        assert_eq!(old.first().map(String::as_str), Some("open"), "{file:?}: 0.1.0 opens it: {old:?}");
        let new =
            ContainerReader::open(MemorySource::new(std::fs::read(file).unwrap()), ReaderConfig::default())
                .expect("the current reader opens it");
        let mut seen: BTreeMap<u32, (String, String)> = BTreeMap::new();
        for l in &old[1..] {
            let f: Vec<&str> = l.split(' ').collect();
            assert_eq!(f[0], "block", "{l}");
            seen.insert(f[1].parse().unwrap(), (f[3].to_string(), f[4].to_string()));
        }
        assert_eq!(seen.len(), new.entries().len(), "{file:?}: both readers list the same directory");
        for (i, e) in new.entries().iter().enumerate() {
            let (status, what) = &seen[&(i as u32)];
            if status == "ok" {
                let b = new.read_block(BlockId(i as u32)).expect("the current reader decodes it too");
                assert_eq!(&pvec_corpus::sha256::hex_digest(b.as_bytes()), what, "{file:?} block {i}");
                compared += 1;
            } else {
                assert_eq!(
                    e.kind, 12,
                    "{file:?} block {i}: only the source revision block is new to 0.1.0 ({what})"
                );
                new_to_old += 1;
            }
        }
    }
    assert!(compared >= 50, "a real walk: {compared} blocks");
    let _ = new_to_old;
}

#[test]
fn issue_551_the_0_1_0_reader_opens_the_text_font_golden_and_decodes_every_block_to_the_same_bytes() {
    let binary = std::env::var("PVEC_OLD_READER")
        .expect("PVEC_OLD_READER names the 0.1.0 reader built by tools/compat-old-reader.sh");
    let file = root().join("tests/compat/blueprint-mix-32-text-font.pvec");
    let bytes = std::fs::read(&file).expect("the text_font golden is checked in");
    let old = old_reader_output(&binary, &file);
    assert_eq!(old.first().map(String::as_str), Some("open"), "0.1.0 opens it: {old:?}");
    let new = ContainerReader::open(MemorySource::new(bytes), ReaderConfig::default())
        .expect("the current reader opens it");
    assert_eq!(old.len() - 1, new.entries().len(), "both readers list the same directory");
    for (i, line) in old[1..].iter().enumerate() {
        let f: Vec<&str> = line.split(' ').collect();
        assert_eq!(
            (f[0], f[1], f[3]),
            ("block", i.to_string().as_str(), "ok"),
            "0.1.0 decodes block {i}: {line}"
        );
        let b = new.read_block(BlockId(i as u32)).expect("the current reader decodes it too");
        assert_eq!(pvec_corpus::sha256::hex_digest(b.as_bytes()), f[4], "block {i}");
    }
}
