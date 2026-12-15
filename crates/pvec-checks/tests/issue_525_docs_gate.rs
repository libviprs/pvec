//! The spelled fuzz target count in docs/FUZZING.md.

use pvec_checks::*;
use std::fs;

#[test]
fn fuzzing_md_spells_the_number_of_targets_the_fuzz_directory_has() {
    let words = [
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
        "twenty-one",
        "twenty-two",
        "twenty-three",
        "twenty-four",
        "twenty-five",
    ];
    let count = fs::read_dir(repo_root().join("fuzz/fuzz_targets")).unwrap().count();
    let doc = fs::read_to_string(repo_root().join("docs/FUZZING.md")).unwrap();
    let phrase = format!("The {} targets", words[count - 10]);
    assert!(doc.contains(&phrase), "docs/FUZZING.md does not say {phrase:?} for {count} entry points");
}
