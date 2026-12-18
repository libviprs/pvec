#![allow(missing_docs)]

use pvec_checks::repo_root;
use std::fs;

const LOCK: &str = "crates/pvec-bench/benches/corpus/corpus.lock.json";
const GATE: &str = "docs/bench/DECISION-GATE.md";

fn read(path: &str) -> String {
    fs::read_to_string(repo_root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn lock_entry_names() -> Vec<String> {
    let lock = read(LOCK);
    let entries = lock.split("\"entries\"").nth(1).and_then(|r| r.split("\"exclusions\"").next()).unwrap();
    entries
        .lines()
        .filter_map(|l| l.trim().strip_prefix("\"name\": \""))
        .map(|r| r.split('"').next().unwrap().to_string())
        .collect()
}

fn fixture_ids_section() -> String {
    let gate = read(GATE);
    let rest =
        gate.split("\n## Fixture ids").nth(1).unwrap_or_else(|| panic!("{GATE} has no Fixture ids section"));
    rest.split("\n## ").next().unwrap_or(rest).to_string()
}

#[test]
fn issue_494_the_lock_has_entries_to_list() {
    assert!(lock_entry_names().len() >= 30);
}

#[test]
fn issue_494_the_fixture_ids_section_lists_every_lock_entry_name() {
    let section = fixture_ids_section();
    for name in lock_entry_names() {
        assert!(section.contains(&format!("`{name}`")), "the Fixture ids section does not list `{name}`");
    }
}

#[test]
fn issue_494_the_fixture_ids_section_carries_the_lock_sha256() {
    let digest = pvec_corpus::sha256::hex_digest(read(LOCK).as_bytes());
    assert!(fixture_ids_section().contains(&digest), "the Fixture ids section does not carry {digest}");
}

#[test]
fn issue_494_the_fixture_ids_section_names_the_suite_inventory_that_uses_the_same_ids() {
    assert!(fixture_ids_section().contains("libviprs/libviprs-bench#164"));
}

#[test]
fn issue_494_the_handshake_is_the_fixture_list_and_the_viewer_links_here() {
    let gate = read(GATE);
    for needle in [
        "The handshake with the viewer is this fixture list.",
        "The viewer's tracker is private, so this repository doesn't cite it.",
        "The viewer links here.",
    ] {
        assert!(gate.contains(needle), "{GATE} does not say: {needle}");
    }
}

#[test]
fn issue_494_the_gate_names_no_private_tracker() {
    let gate = read(GATE).to_lowercase();
    for needle in
        ["http://", "https://", "planviewer", "iasbuilt", "#494", "baseline issue", "is the owner's answer"]
    {
        assert!(!gate.contains(needle), "{GATE} still mentions {needle}");
    }
}
