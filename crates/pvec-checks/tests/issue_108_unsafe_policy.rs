//! Issue #108: where `unsafe` is allowed, now that a memory map needs one block of it.
//!
//! Issue #108, narrowed by #342: where `unsafe` is allowed. ADR 0016 measured a memory map against
//! `ReadAtSource` and the map was not worth its block, so the one approved file is `pvec-container`'s
//! `blocks/aligned.rs` with its three casts. Every other source file of every crate under `crates/` has
//! none, and every block carries its argument in a `SAFETY:` comment just above it.

use pvec_checks::*;
use std::fs;

const ALIGNED: (&str, usize) = ("crates/pvec-container/src/blocks/aligned.rs", 3);

/// Zero-based line numbers of every `unsafe` token outside `//` comments, on word boundaries. The same
/// matcher as `crate_boundaries.rs` (and not shared with it: a shared one would live in the library
/// source, where its own string literal would be a hit for this scan).
fn unsafe_tokens(text: &str) -> Vec<usize> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut hits = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let code = line.split("//").next().unwrap_or("");
        for (at, _) in code.match_indices("unsafe") {
            let before = code[..at].chars().next_back();
            let after = code[at + 6..].chars().next();
            if !before.is_some_and(word) && !after.is_some_and(word) {
                hits.push(n);
            }
        }
    }
    hits
}

fn crate_sources() -> Vec<std::path::PathBuf> {
    let mut all = Vec::new();
    for entry in fs::read_dir(repo_root().join("crates")).unwrap() {
        let dir = entry.unwrap().path().join("src");
        if dir.is_dir() {
            all.extend(rust_files(&dir));
        }
    }
    all.sort();
    all
}

#[test]
fn unsafe_appears_in_exactly_the_one_approved_file_and_nowhere_else_in_any_crate_source() {
    let sources = crate_sources();
    assert!(sources.len() > 20, "the scan found only {} files", sources.len());
    let mut approved_seen = 0;
    for file in sources {
        let rel = file.strip_prefix(repo_root()).unwrap().to_string_lossy().replace('\\', "/");
        let text = fs::read_to_string(&file).unwrap();
        let hits = unsafe_tokens(&text);
        match [ALIGNED].iter().find(|(path, _)| *path == rel) {
            Some((_, count)) => {
                approved_seen += 1;
                assert_eq!(hits.len(), *count, "{rel}: the number of unsafe blocks changed; ADR 0016");
                let lines: Vec<&str> = text.lines().collect();
                for at in hits {
                    assert!(
                        lines[at.saturating_sub(5)..at].iter().any(|l| l.contains("SAFETY:")),
                        "{rel}:{}: unsafe without a SAFETY comment just above it",
                        at + 1
                    );
                }
            }
            None => assert!(hits.is_empty(), "{rel} contains unsafe, which only the approved files may"),
        }
    }
    assert_eq!(approved_seen, 1, "the one approved file exists");
}

#[test]
fn adr_0016_records_the_decision() {
    let t = fs::read_to_string(repo_root().join("docs/adr/0016-memory-mapped-source.md")).expect("ADR 0016");
    assert!(t.starts_with("# ADR 0016"));
    for h in ["Context", "Options", "Decision", "Consequences", "Reversal threshold"] {
        assert!(t.contains(&format!("\n## {h}")), "no '{h}' section");
    }
    for needle in ["memmap2", "SIGBUS", "map.rs", "aligned.rs", "pvec-mmap"] {
        assert!(t.contains(needle), "ADR 0016 does not mention {needle}");
    }
}

#[test]
fn the_mmap_crate_and_its_map_dependency_are_gone() {
    let root = repo_root();
    assert!(!root.join("crates/pvec-mmap").exists(), "crates/pvec-mmap still exists");
    let lock = fs::read_to_string(root.join("Cargo.lock")).unwrap();
    assert!(!lock.contains("name = \"memmap2\""), "memmap2 is still in the lock");
    assert!(!lock.contains("name = \"pvec-mmap\""), "pvec-mmap is still in the lock");
    let members = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(!members.contains("pvec-mmap"), "pvec-mmap is still a workspace member");
    for (name, _) in API_CRATES {
        let m = fs::read_to_string(root.join(format!("crates/{name}/Cargo.toml"))).unwrap();
        assert!(!m.contains("memmap2") && !m.contains("pvec-mmap"), "{name} depends on the map");
    }
}

#[test]
fn adr_0016_carries_the_measurement_and_says_what_it_decided() {
    let t = fs::read_to_string(repo_root().join("docs/adr/0016-memory-mapped-source.md")).unwrap();
    assert!(t.contains("\n## Measurement"), "no 'Measurement' section");
    for needle in ["ReadAtSource", "cold", "warm", "architectural-1e6", "spline-heavy-1e6", "10 percent"] {
        assert!(t.contains(needle), "the measurement does not mention {needle}");
    }
    assert!(t.contains("Status: Superseded"), "the map was within the threshold, so the ADR is superseded");
}
