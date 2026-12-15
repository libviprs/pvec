#![allow(missing_docs)]

use pvec_checks::repo_root;
use std::fs;

const CELLS: [&str; 6] = ["default", "fat", "fat-cgu1", "fat-cgu1-opts", "wasm", "wasm-simd128"];

fn read(path: &str) -> String {
    fs::read_to_string(repo_root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[test]
fn issue_399_profiles_note_has_the_six_cells_each_with_its_job() {
    let note = read("docs/bench/PROFILES.md");
    for cell in CELLS {
        let row = format!("| `{cell}` | `pvec-e26-{cell}` |");
        assert!(note.contains(&row), "PROFILES.md has no matrix row starting {row}");
    }
    let rows = note.lines().filter(|l| l.contains("| `pvec-e26-")).count();
    assert_eq!(rows, CELLS.len(), "the matrix is cut to six cells");
}

#[test]
fn issue_399_profiles_note_has_both_build_paragraphs_and_the_lost_cells_section() {
    let note = read("docs/bench/PROFILES.md");
    for heading in ["## Build PVec like this: native", "## Build PVec like this: wasm", "## Cells that lost"]
    {
        assert!(note.contains(heading), "PROFILES.md has no heading {heading}");
    }
}

#[test]
fn issue_399_readme_links_the_profiles_note() {
    assert!(
        read("README.md").contains("docs/bench/PROFILES.md"),
        "README.md does not link docs/bench/PROFILES.md"
    );
}

#[test]
fn issue_399_baseline_has_a_profile_arm_for_every_cell_under_the_e26_jobs() {
    let script = read("tools/baseline.sh");
    assert!(script.contains("profile)"), "baseline.sh has no profile mode");
    assert!(script.contains("pvec-e26-"), "baseline.sh does not name its jobs pvec-e26-");
    for cell in CELLS {
        assert!(script.contains(&format!("{cell})")), "baseline.sh has no arm for the cell {cell}");
    }
}

#[test]
fn issue_399_baseline_has_no_comments() {
    let script = read("tools/baseline.sh");
    let comments: Vec<&str> = script.lines().skip(1).filter(|l| l.trim_start().starts_with('#')).collect();
    assert!(comments.is_empty(), "comments in tools/baseline.sh: {comments:?}");
}

#[test]
fn issue_399_no_manifest_changes_the_profiles_consumers_get() {
    let mut manifests = vec![repo_root().join("Cargo.toml")];
    for entry in fs::read_dir(repo_root().join("crates")).expect("crates/") {
        manifests.push(entry.expect("entry").path().join("Cargo.toml"));
    }
    for path in manifests.into_iter().filter(|p| p.exists()) {
        let text = fs::read_to_string(&path).expect("manifest");
        assert!(!text.contains("[profile"), "{} sets a profile", path.display());
    }
}

#[test]
fn issue_399_turns_script_queues_the_six_cells_in_order_through_the_baseline_arm() {
    let script = read("tools/e26-turns.sh");
    let mut at = 0;
    for cell in CELLS {
        let found = script[at..]
            .find(cell)
            .unwrap_or_else(|| panic!("e26-turns.sh does not list {cell} after position {at}"));
        at += found + cell.len();
    }
    assert!(script.contains("tools/baseline.sh\" profile"), "e26-turns.sh does not call the profile arm");
    assert!(script.contains("docs/bench/e26"), "e26-turns.sh does not default to docs/bench/e26");
    let comments: Vec<&str> = script.lines().skip(1).filter(|l| l.trim_start().starts_with('#')).collect();
    assert!(comments.is_empty(), "comments in tools/e26-turns.sh: {comments:?}");
}

#[test]
fn issue_399_e26_directory_names_every_cell() {
    let keep = read("docs/bench/e26/README.md");
    for cell in CELLS {
        assert!(keep.contains(&format!("`{cell}/`")), "docs/bench/e26/README.md does not name {cell}/");
    }
}

#[test]
fn issue_399_note_names_the_turns_script() {
    assert!(
        read("docs/bench/PROFILES.md").contains("tools/e26-turns.sh"),
        "PROFILES.md does not name tools/e26-turns.sh"
    );
}
