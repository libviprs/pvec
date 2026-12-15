#![allow(missing_docs)]

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn timed_drivers(root: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for entry in fs::read_dir(root.join("tools")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.ends_with(".sh")
            && name != "bench-host.sh"
            && fs::read_to_string(&path).unwrap().contains("bench-host.sh")
        {
            names.push(name);
        }
    }
    names.sort();
    names
}

fn timed_calls(text: &str, drivers: &[String]) -> Vec<String> {
    let mut found: Vec<String> = drivers.iter().filter(|d| text.contains(d.as_str())).cloned().collect();
    for needle in ["cargo bench", "bench-queue", "bench-host.sh", "hyperfine"] {
        if text.contains(needle) {
            found.push(needle.to_string());
        }
    }
    found
}

fn gate_files(root: &Path) -> Vec<PathBuf> {
    let mut files = vec![root.join("tools/gate.sh")];
    for dir in [".githooks", "hooks", ".github/workflows", ".gitea/workflows", "tools/hooks"] {
        if let Ok(read) = fs::read_dir(root.join(dir)) {
            files.extend(read.map(|e| e.unwrap().path()).filter(|p| p.is_file()));
        }
    }
    files
}

#[test]
fn issue_g15_the_detector_names_a_timed_driver_when_one_is_called() {
    let drivers = timed_drivers(&root());
    assert!(drivers.iter().any(|d| d == "step-compare.sh"), "{drivers:?}");
    assert!(drivers.iter().any(|d| d == "layout-bench.sh"), "{drivers:?}");
    assert_eq!(timed_calls("tools/layout-bench.sh pvec-e-1", &drivers), vec!["layout-bench.sh"]);
    assert_eq!(timed_calls("cargo bench -p pvec-bench", &drivers), vec!["cargo bench"]);
    assert!(timed_calls("cargo test --workspace --locked", &drivers).is_empty());
}

#[test]
fn issue_g15_the_gate_script_the_hooks_and_the_workflows_call_no_timed_driver() {
    let root = root();
    let drivers = timed_drivers(&root);
    for file in gate_files(&root) {
        let found = timed_calls(&fs::read_to_string(&file).unwrap(), &drivers);
        assert!(found.is_empty(), "{} calls {found:?}", file.display());
    }
}
