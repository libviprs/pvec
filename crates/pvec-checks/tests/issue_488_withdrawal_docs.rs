#![allow(missing_docs)]

use pvec_checks::repo_root;
use std::fs;

fn read(path: &str) -> String {
    fs::read_to_string(repo_root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn exists(path: &str) -> bool {
    repo_root().join(path).exists()
}

fn freeze_row(name: &str) -> String {
    read("docs/FREEZE-v1.md")
        .lines()
        .find(|l| l.starts_with(&format!("| {name}")))
        .unwrap_or_else(|| panic!("no {name} row"))
        .to_string()
}

fn section(doc: &str, heading: &str) -> String {
    let rest = doc.split(heading).nth(1).unwrap_or_else(|| panic!("no {heading}"));
    rest.split("\n## ").next().unwrap_or(rest).to_string()
}

#[test]
fn issue_488_the_freeze_table_has_no_leaf_sub_blocks_row_and_the_index_row_points_at_the_new_issues() {
    assert!(!read("docs/FREEZE-v1.md").lines().any(|l| l.starts_with("| leaf sub-blocks")));
    let row = freeze_row("spatial index + straddler strategy");
    for needle in [
        "LAYOUT.md",
        "and sub-blocks (capability 31, withdrawn) left it red on 7 of 7 at every swept point (docs/bench/LEAF-GATE.md); under the accounting of pvec#517",
        "the red is accepted for v1 by the addendum of issue 522 to ADR 0005",
    ] {
        assert!(row.contains(needle), "{row}");
    }
    assert!(!row.contains("LEAF-REJUDGE.md records it red") && !row.contains("pvec#488"), "{row}");
    assert!(row.ends_with("ACCEPTED RED |"), "{row}");
}

#[test]
fn issue_488_what_moved_and_the_constants_say_capability_31_was_withdrawn_before_any_release() {
    let doc = read("docs/FREEZE-v1.md");
    for needle in [
        "Capability 31 `leaf_subblocks` (ADR 0024, pvec#430) was on main from 13 to 15 December 2026 and is withdrawn: no sub-block size, merge gap or packing order passes both halves of the index gate on any entry (`docs/bench/LEAF-GATE.md`, pvec#488). No release carried it, so id 31 and block kind 18 went straight to the retired list. The format version stays 1.6.0, and a 1.6.0 file is byte for byte a 1.5.0 file.",
        "1.6.0 is 1.5.0 plus retired id 31 and kind 18",
    ] {
        assert!(doc.contains(needle), "FREEZE-v1.md lacks `{needle}`");
    }
    assert!(!doc.contains("One required capability joined the registry on top of 1.5.0"));
    assert!(!doc.contains("1.5.0 until issue 430 added the required capability 31"));
}

#[test]
fn issue_488_the_security_row_counts_eighteen_targets_and_stays_frozen() {
    let row = freeze_row("security and resource limits");
    assert!(row.contains("all eighteen fuzz targets: 18 targets at 14400 s each"), "{row}");
    assert!(!row.contains("nineteen") && !row.contains("19 targets"), "{row}");
    assert!(row.ends_with("| FROZEN |"), "{row}");
}

#[test]
fn issue_488_the_extension_and_registry_rows_carry_the_dated_note() {
    for name in ["extension rules", "capability registry"] {
        let row = freeze_row(name);
        assert!(row.contains("2026-12-15") && row.contains("no published release carried"), "{row}");
        assert!(row.ends_with("| FROZEN |"), "{row}");
    }
    assert!(!freeze_row("extension rules").contains("there is a class `layout`"));
}

#[test]
fn issue_488_compatibility_says_a_capability_no_release_carried_may_be_retired_directly() {
    let doc = read("docs/COMPATIBILITY.md");
    let lifecycle = section(&doc, "## Deprecation lifecycle");
    for needle in [
        "Amendment, 2026-12-15 (issue 488)",
        "the lifecycle counts published releases",
        "no published release carried",
        "retired directly",
        "tests/compat/registry-0.1.0.toml",
    ] {
        assert!(lifecycle.contains(needle), "the lifecycle section lacks `{needle}`");
    }
    let lint = section(&doc, "## The registry lint");
    assert!(lint.contains("last published release") && lint.contains("registry-0.1.0.toml"), "{lint}");
    assert!(doc.contains("kind 18, retired capability 31, issue 488"));
    assert!(!doc.contains("has only `geometry` and `component` entries"));
    assert!(!doc.contains("required capability-owned block kind (kind 18, capability 31, issue 430)"));
}

#[test]
fn issue_488_the_adr_is_withdrawn_and_the_addendum_gives_the_numbers() {
    let adr = read("docs/adr/0024-leaf-subblocks.md");
    assert!(adr.contains("Status: Withdrawn, 15 December 2026 (addendum)"));
    let addendum = adr
        .split("## Addendum, 15 December 2026 (issue 488): no point passes, capability 31 is withdrawn before any release")
        .nth(1)
        .expect("the addendum");
    for needle in [
        "0 of 54 pass the bytes half",
        "1.4 to 2.6 times over on ranges and 2.0 to 3.3 times over on bytes at once",
        "Option C is still rejected. Option A is withdrawn.",
        "NEGOTIATE-01",
        "Decisions 3 and 4 stand",
        "pvec#517",
        "straddler",
    ] {
        assert!(addendum.contains(needle), "the addendum lacks `{needle}`");
    }
    assert!(adr.contains("Reverted by the addendum below"));
}

#[test]
fn issue_488_the_release_notes_say_withdrawn_before_release() {
    let doc = read("docs/RELEASE-0.2.0.md");
    assert!(!doc.contains("leaf_subblock_bytes") && !doc.contains("Capability 31 is required"), "still sold");
    let carries = section(&doc, "## What 0.2.0 carries");
    assert!(carries.contains("retired id 31"), "{carries}");
    let limits = section(&doc, "## Known limitations");
    for needle in ["Leaf sub-blocks", "measured, built, withdrawn before release", "#488", "0 of 36"] {
        assert!(limits.contains(needle), "the limitations lack `{needle}`");
    }
    assert!(!limits.contains("experimental") && !limits.contains("#490"), "{limits}");
    assert!(doc.contains("entries 29 and 30, retired id 31"));
    let back = section(&doc, "## How to go back");
    assert!(!back.contains("Capability 31"), "{back}");
}

#[test]
fn issue_488_tuning_closes_the_e3_4_row_as_measured_not_adopted_withdrawn() {
    let doc = read("docs/bench/TUNING.md");
    let section = section(&doc, "## E3.4 leaf sub-blocks");
    for needle in ["measured, not adopted, withdrawn", "287.4%", "#488", "LEAF-GATE.md", "0 of 36"] {
        assert!(section.contains(needle), "the section lacks `{needle}`");
    }
}

#[test]
fn issue_488_the_evidence_stays_and_names_the_last_commit_that_reruns_it() {
    let gate = read("docs/bench/LEAF-GATE.md");
    assert!(gate.contains("dffc703") && gate.contains("last commit that reruns"), "LEAF-GATE.md");
    for file in [
        "docs/bench/leaf-sweep.csv",
        "docs/bench/leaf-rejudge.csv",
        "docs/bench/leaf-gate-sweep.csv",
        "docs/bench/leaf-gate-real.csv",
        "docs/bench/leaf-gate-reconcile.csv",
        "docs/bench/leaf-point-sweep.csv",
        "docs/bench/leaf-point-reconcile.csv",
        "docs/bench/LEAF-POINT.md",
    ] {
        assert!(exists(file), "{file} is evidence and stays");
    }
    let point = read("docs/bench/LEAF-POINT.md");
    for needle in [
        "926,216",
        "925,754",
        "307,439,608",
        "279,558,736",
        "4,818,356,968",
        "4,266,195,560",
        "7,632,589",
        "7,049,031",
    ] {
        assert!(
            point.contains(needle),
            "LEAF-POINT.md does not settle its difference with LEAF-GATE.md: no `{needle}`"
        );
    }
    assert!(!point.contains("follows the Hilbert order of the generator"));
}

#[test]
fn issue_488_the_code_the_capability_needed_is_gone() {
    for path in [
        "crates/pvec-container/src/subblocks.rs",
        "crates/pvec-container/tests/issue_430_leaf_subblocks.rs",
        "crates/pvec-bench/benches/leafgate.rs",
        "crates/pvec-bench/benches/rejudge.rs",
        "spikes/leaf-gate",
        "tools/leaf-gate-real.sh",
        "tools/leaf-gate-sweep.sh",
        "tools/leaf-subblock-rejudge.sh",
        "fuzz/fuzz_targets/fuzz_leaf_subblocks.rs",
    ] {
        assert!(!exists(path), "{path} is still there");
    }
    for api in ["crates/pvec-container/api.txt", "crates/pvec-capabilities/api.txt"] {
        let text = read(api);
        for banned in ["subblock", "SubBlock", "LEAF_SUBBLOCKS", "LeafSubBlocks", "Class::Layout"] {
            assert!(!text.contains(banned), "{api} still lists {banned}");
        }
    }
    let container = read("docs/CONTAINER.md");
    for banned in ["SUBBLK-01", "WRT-22"] {
        assert!(!container.contains(banned), "CONTAINER.md still has {banned}");
    }
}

#[test]
fn issue_488_the_fuzz_tooling_counts_eighteen_targets_without_the_leaf_one() {
    let table = read("tools/fuzz-table.sh");
    let line = table.lines().find(|l| l.starts_with("TARGETS=")).expect("the TARGETS line");
    let names: Vec<&str> = line.trim_start_matches("TARGETS=").trim_matches('"').split(' ').collect();
    assert_eq!(names.len(), 18, "{names:?}");
    assert!(!names.contains(&"fuzz_leaf_subblocks"));
    assert!(!table.contains("nineteen") && table.contains("eighteen"));
    assert!(!read("tools/fuzz.sh").contains("fuzz_leaf_subblocks"));
    assert!(!read("fuzz/Cargo.toml").contains("fuzz_leaf_subblocks"));
}

#[test]
fn issue_488_the_four_hour_row_stays_as_a_record_marked_removed() {
    let doc = read("docs/FUZZING.md");
    let row =
        doc.lines().find(|l| l.starts_with("| `fuzz_leaf_subblocks` | leaf |")).expect("the run row stays");
    assert!(
        row.contains("617,174,597") && row.contains("target removed with capability 31, pvec#488"),
        "{row}"
    );
    assert!(
        !doc.lines().any(|l| l.starts_with("| `fuzz_leaf_subblocks` | the bytes of one block of kind 18"))
    );
}

#[test]
fn issue_488_migrate_says_there_is_no_second_layout() {
    for doc in ["docs/CLI.md", "docs/MIGRATION.md"] {
        let text = read(doc);
        assert!(text.contains("there is no second layout"), "{doc}");
        assert!(!text.contains("capability 31") || text.contains("retire"), "{doc}");
    }
}
