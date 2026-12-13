//! Issue #352: every published crate ships a README and the license file its manifest names.
//! `cargo publish` packages only what is inside the crate directory, so the root `LICENSE` and the
//! README the registry page shows have to sit in each of the nine crates. The license itself is the
//! one the workspace declares (`license` in the root manifest); this test only checks the files.

use pvec_checks::repo_root;
use std::fs;

/// Directories of the crates whose manifest says `publish = true`.
fn published_crates() -> Vec<String> {
    let mut dirs = Vec::new();
    for entry in fs::read_dir(repo_root().join("crates")).expect("crates directory") {
        let path = entry.expect("a directory entry").path();
        let manifest = path.join("Cargo.toml");
        let Ok(text) = fs::read_to_string(&manifest) else { continue };
        if text.lines().any(|l| l.trim() == "publish = true") {
            dirs.push(path.file_name().and_then(|n| n.to_str()).expect("utf-8 name").to_string());
        }
    }
    dirs.sort();
    dirs
}

/// The value of a top-level `key = "value"` line of a manifest's `[package]` table.
fn package_string(manifest: &str, key: &str) -> Option<String> {
    manifest
        .lines()
        .filter_map(|l| l.strip_prefix(key)?.trim_start().strip_prefix('=').map(|v| v.trim().trim_matches('"').to_string()))
        .next()
}

#[test]
fn issue_352_nine_crates_are_published() {
    assert_eq!(published_crates().len(), 9, "published crates: {:?}", published_crates());
}

#[test]
fn issue_352_every_published_crate_has_a_readme() {
    let mut problems = Vec::new();
    for name in published_crates() {
        let dir = repo_root().join("crates").join(&name);
        let manifest = fs::read_to_string(dir.join("Cargo.toml")).expect("manifest");
        if package_string(&manifest, "readme").as_deref() != Some("README.md") {
            problems.push(format!("{name}: manifest does not say readme = \"README.md\""));
        }
        match fs::read_to_string(dir.join("README.md")) {
            Ok(text) => {
                let lines = text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).count();
                if !(3..=8).contains(&lines) {
                    problems.push(format!("{name}: README.md has {lines} prose lines, wanted 3 to 8"));
                }
                if !text.contains(&name) && name != "pvec" {
                    problems.push(format!("{name}: README.md never names the crate"));
                }
            }
            Err(_) => problems.push(format!("{name}: README.md is missing")),
        }
    }
    assert!(problems.is_empty(), "readme problems:\n{}", problems.join("\n"));
}

#[test]
fn issue_352_every_published_crate_carries_the_root_license() {
    let root_license = fs::read(repo_root().join("LICENSE")).expect("root LICENSE");
    let mut problems = Vec::new();
    for name in published_crates() {
        let dir = repo_root().join("crates").join(&name);
        let manifest = fs::read_to_string(dir.join("Cargo.toml")).expect("manifest");
        let Some(file) = package_string(&manifest, "license-file") else {
            problems.push(format!("{name}: manifest has no license-file"));
            continue;
        };
        match fs::read(dir.join(&file)) {
            Ok(bytes) if bytes == root_license => {}
            Ok(_) => problems.push(format!("{name}: {file} differs from the root LICENSE")),
            Err(_) => problems.push(format!("{name}: {file} is missing")),
        }
    }
    assert!(problems.is_empty(), "license problems:\n{}", problems.join("\n"));
}
