//! Issue #350 (E4.3): the targets this EPIC adds to the fuzz set build, are wired to libFuzzer, and their seeds pass.
//! Red until each target exists. The identity targets wait for #347 and are listed in docs/FUZZING.md as owed.
#![allow(unsafe_code)]

mod support;

use pvec_fuzz::seeds::{corpus, for_target};
use pvec_fuzz::{TARGETS, fuzz_budget_walk};
use support::*;

#[global_allocator]
static ALLOCATOR: counting_alloc::Counting = counting_alloc::Counting;

#[test]
fn the_budget_walk_is_a_target_with_a_libfuzzer_entry_and_a_slot_in_the_run_script() {
    assert!(TARGETS.iter().any(|(n, _)| *n == "fuzz_budget_walk"));
    let entry =
        std::fs::read_to_string(repo().join("fuzz/fuzz_targets/fuzz_budget_walk.rs")).expect("entry point");
    assert!(entry.contains("fuzz_target!") && entry.contains("pvec_fuzz::fuzz_budget_walk"));
    let manifest = std::fs::read_to_string(repo().join("fuzz/Cargo.toml")).unwrap();
    assert!(manifest.contains("name = \"fuzz_budget_walk\""));
    let script = std::fs::read_to_string(repo().join("tools/fuzz.sh")).unwrap();
    assert!(script.contains("fuzz_budget_walk"), "tools/fuzz.sh does not run it by default");
    let doc = std::fs::read_to_string(repo().join("docs/FUZZING.md")).unwrap();
    assert!(doc.contains("fuzz_budget_walk"), "docs/FUZZING.md does not describe it");
}

#[test]
fn the_budget_walk_seeds_survive_and_reach_every_outcome() {
    let seeds = corpus();
    let inputs = for_target("fuzz_budget_walk", &seeds);
    assert!(inputs.len() >= 12, "{} seeds", inputs.len());
    let mut words = std::collections::BTreeSet::new();
    for (i, input) in inputs.iter().enumerate() {
        assert_eq!(panics(|| drop(fuzz_budget_walk(input))), None, "seed {i}");
        words.insert(fuzz_budget_walk(input));
    }
    for w in ["ok", "host", "local", "both"] {
        assert!(words.contains(w), "no seed reaches {w}: {words:?}");
    }
}

// the script is [local budget][host cap][host refuses every nth call], then pairs of [op][size or index]
#[test]
fn a_refusal_by_the_host_leaves_both_books_where_they_were() {
    assert_eq!(fuzz_budget_walk(&[3, 255, 1, 0, 10, 0, 20]), "host");
}

#[test]
fn a_refusal_by_the_local_budget_never_reaches_the_host() {
    assert_eq!(fuzz_budget_walk(&[0, 255, 0, 0x04, 255]), "local");
}

#[test]
fn reservations_taken_and_dropped_end_at_zero_in_both_books() {
    assert_eq!(fuzz_budget_walk(&[3, 255, 0, 0, 10, 1, 20, 3, 0, 3, 0]), "ok");
}

#[test]
fn an_empty_script_is_a_walk_with_nothing_in_it() {
    assert_eq!(fuzz_budget_walk(&[]), "ok");
}

#[test]
fn the_decompress_target_names_the_into_slice_and_recycled_buffer_checks() {
    let doc = std::fs::read_to_string(repo().join("docs/FUZZING.md")).unwrap();
    let row =
        doc.lines().find(|l| l.starts_with("| `fuzz_decompress_boundary` | `[codec]")).expect("its row");
    for word in ["decompress_into", "recycled", "allocating"] {
        assert!(row.contains(word), "the fuzz_decompress_boundary row does not name {word}");
    }
    let src = std::fs::read_to_string(repo().join("crates/pvec-fuzz/src/targets.rs")).unwrap();
    assert!(
        src.contains("fn into_slice_agrees_with_the_allocating_path"),
        "the into-slice check is not extended"
    );
}

#[test]
fn the_long_run_of_the_two_targets_is_recorded() {
    let doc = std::fs::read_to_string(repo().join("docs/FUZZING.md")).unwrap();
    let at = doc.find("## The long run (issue 350, E4.3)").expect("no record of the run");
    let section = &doc[at..];
    for target in ["fuzz_vector_plan", "fuzz_decompress_boundary"] {
        assert!(section.contains(target), "the run record does not name {target}");
    }
}
