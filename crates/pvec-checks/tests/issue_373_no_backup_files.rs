//! Issue #373: no editor or sed leftovers are tracked. A `sed -i -E` on macOS takes `-E` as the backup suffix
//! and leaves `<file>-E` beside every file it edits, which is how `crates/pvec-scene/api.txt-E` and
//! `crates/pvec-scene/src/lib.rs-E` got in.

use pvec_checks::repo_root;
use std::fs;
use std::path::Path;

#[test]
fn issue_373_no_backup_files_are_in_the_tree() {
    let mut found = Vec::new();
    let mut stack = vec![repo_root()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
            let path = entry.expect("a directory entry").path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if path.is_dir() {
                if !matches!(name, ".git" | "target" | "node_modules") {
                    stack.push(path);
                }
            } else if [".orig", ".rej", "~", "-E"].iter().any(|s| name.ends_with(s)) {
                found.push(path.strip_prefix(repo_root()).unwrap_or(Path::new(name)).display().to_string());
            }
        }
    }
    found.sort();
    assert!(found.is_empty(), "backup files in the tree: {found:?}");
}
