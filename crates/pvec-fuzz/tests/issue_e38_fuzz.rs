//! Issue #405 (E3.8k): the identity fuzz targets exist, are wired to libFuzzer, and their seeds reach every rule they are for.
#![allow(unsafe_code)]

mod support;

use pvec_fuzz::seeds::{corpus, for_target};
use pvec_fuzz::{TARGETS, fuzz_id_map, fuzz_identity_blocks, fuzz_identity_carry};
use std::collections::BTreeSet;
use support::*;

#[global_allocator]
static ALLOCATOR: counting_alloc::Counting = counting_alloc::Counting;

const NEW: [&str; 3] = ["fuzz_identity_blocks", "fuzz_id_map", "fuzz_identity_carry"];

#[test]
fn issue_405_each_target_has_an_entry_a_bin_a_slot_in_the_script_and_a_row_in_the_docs() {
    let script = std::fs::read_to_string(repo().join("tools/fuzz.sh")).unwrap();
    let manifest = std::fs::read_to_string(repo().join("fuzz/Cargo.toml")).unwrap();
    let doc = std::fs::read_to_string(repo().join("docs/FUZZING.md")).unwrap();
    let readme = std::fs::read_to_string(repo().join("tests/regressions/README.md")).unwrap();
    for name in NEW {
        assert!(TARGETS.iter().any(|(n, _)| *n == name), "{name} is not in TARGETS");
        let entry = std::fs::read_to_string(repo().join(format!("fuzz/fuzz_targets/{name}.rs"))).expect(name);
        assert!(entry.contains("fuzz_target!") && entry.contains(&format!("pvec_fuzz::{name}")));
        assert!(manifest.contains(&format!("name = \"{name}\"")), "{name} has no bin");
        assert!(script.contains(name), "{name} is not in tools/fuzz.sh");
        assert!(doc.contains(&format!("| `{name}` |")), "{name} has no row in docs/FUZZING.md");
        assert!(readme.contains(name), "{name} is not in the regressions README");
    }
}

fn words(target: &str, run: fn(&[u8]) -> String) -> (usize, BTreeSet<String>) {
    let inputs = for_target(target, &corpus());
    for (i, input) in inputs.iter().enumerate() {
        assert_eq!(panics(|| drop(run(input))), None, "{target} seed {i}");
    }
    (inputs.len(), inputs.iter().map(|i| run(i)).collect())
}

#[test]
fn issue_405_the_blocks_seeds_reach_every_reader_rule_of_the_section() {
    let (n, words) = words("fuzz_identity_blocks", fuzz_identity_blocks);
    assert!(n >= 20, "{n} seeds");
    for want in ["ok", "IDENT-01", "IDENT-02", "IDENT-03", "IDENT-04", "IDENT-09", "LIMIT-20"] {
        assert!(words.contains(want), "no seed reaches {want}: {words:?}");
    }
}

#[test]
fn issue_405_the_id_map_seeds_parse_and_are_refused() {
    let (n, words) = words("fuzz_id_map", fuzz_id_map);
    assert!(n >= 20, "{n} seeds");
    for want in ["ok", "IDENT-09"] {
        assert!(words.contains(want), "no seed reaches {want}: {words:?}");
    }
}

#[test]
fn issue_405_the_carry_seeds_retire_ids_and_refuse_a_wrong_map() {
    let (n, words) = words("fuzz_identity_carry", fuzz_identity_carry);
    assert!(n >= 20, "{n} seeds");
    for want in ["ok", "retired", "IDENT-07"] {
        assert!(words.contains(want), "no seed reaches {want}: {words:?}");
    }
}

#[test]
fn issue_405_a_previous_map_with_one_bit_flipped_is_ident_07_and_the_map_itself_is_not() {
    assert_eq!(fuzz_identity_carry(&[0x80, 3, 0, 0]), "ok");
    assert_eq!(fuzz_identity_carry(&[0x80, 3, 20, 0]), "IDENT-07");
}

#[test]
fn issue_405_empty_and_one_byte_inputs_are_short_and_never_a_panic() {
    for run in [fuzz_identity_blocks, fuzz_id_map, fuzz_identity_carry] {
        for input in [&[][..], &[0][..], &[255][..]] {
            assert_eq!(panics(|| drop(run(input))), None);
        }
    }
}
