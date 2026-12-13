//! Issue #348 (E4.1, EPIC E): what stays unstable and what is re-exported there. The host budget types appear in
//! `pvec::unstable` and nowhere else (the facade names no container type as stable), and the two configuration types
//! that gained fields are `#[non_exhaustive]`, so the next field is not a break.
#![cfg(feature = "unstable-stream")]

use pvec_checks::public_api_snapshot_of_text;
use std::fs;
use std::path::Path;

#[test]
fn issue_348_the_host_budget_types_are_re_exported_in_unstable_only() {
    #[allow(unused_imports)]
    use pvec::unstable::{Accountant, ByteClass, HostBudget};
    let lib = include_str!("../src/lib.rs");
    assert!(!lib.contains("HostBudget") && !lib.contains("ByteClass"), "not at the root");
}

fn snapshot_of(file: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(file);
    public_api_snapshot_of_text("reader.rs", &fs::read_to_string(path).unwrap())
}

#[test]
fn issue_407_source_revision_is_non_exhaustive() {
    let snap = snapshot_of("pvec-components/src/source_revision.rs");
    let line = snap.lines().find(|l| l.contains("pub struct SourceRevision")).expect("SourceRevision");
    assert!(line.contains("#[non_exhaustive]"), "{line}");
}

#[test]
fn issue_348_reader_config_and_read_stats_are_non_exhaustive() {
    let snap = snapshot_of("pvec-container/src/reader.rs");
    for name in ["ReaderConfig", "ReadStats"] {
        let line = snap.lines().find(|l| l.contains(&format!("pub struct {name}"))).expect(name);
        assert!(line.contains("#[non_exhaustive]"), "{name} must be non_exhaustive: {line}");
    }
}

// Assigning the field after `default()` is the form under test: it is the only one an outside caller has once
// ReaderConfig is non-exhaustive (0.2.0), so the lint that asks for a struct expression is switched off here.
#[allow(clippy::field_reassign_with_default)]
#[test]
fn issue_348_a_reader_config_is_built_from_default_and_its_fields_are_set() {
    use pvec::unstable::ReaderConfig;
    let mut config = ReaderConfig::default();
    config.cache_bytes = 1 << 20;
    assert_eq!(config.cache_bytes, 1 << 20);
}
