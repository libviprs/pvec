#![allow(missing_docs)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("issue-334-{name}-{}", std::process::id()));
    fs::create_dir_all(&d).unwrap();
    d
}

fn guard(kv: &Path, keys: &[&str]) -> bool {
    Command::new("sh")
        .arg(root().join("tools/require-kv.sh"))
        .arg(kv)
        .args(keys)
        .status()
        .unwrap()
        .success()
}

#[test]
fn the_wasm_standin_spike_compiles() {
    let target = scratch("target");
    let out = Command::new("cargo")
        .args(["check", "--quiet"])
        .current_dir(root().join("spikes/pvec-wasm-standin"))
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "spike does not compile:\n{err}");
}

#[test]
fn the_guard_refuses_an_empty_or_zero_size() {
    let d = scratch("guard-bad");
    let kv = d.join("artefact.kv");
    fs::write(&kv, "pvec_wasm_bytes=\npvec_wasm_gz_bytes=0\nhdf_wasm_bytes=482547\nhdf_wasm_gz_bytes=1\n").unwrap();
    assert!(!guard(&kv, &["pvec_wasm_bytes"]));
    assert!(!guard(&kv, &["pvec_wasm_gz_bytes"]));
    assert!(!guard(&kv, &["absent_key"]));
    assert!(!guard(&d.join("missing.kv"), &["pvec_wasm_bytes"]));
}

#[test]
fn the_guard_accepts_real_sizes() {
    let d = scratch("guard-good");
    let kv = d.join("artefact.kv");
    fs::write(&kv, "pvec_wasm_bytes=123456\npvec_wasm_gz_bytes=54321\nhdf_wasm_bytes=482547\nhdf_wasm_gz_bytes=100\n").unwrap();
    assert!(guard(&kv, &["pvec_wasm_bytes", "pvec_wasm_gz_bytes", "hdf_wasm_bytes", "hdf_wasm_gz_bytes"]));
}

#[test]
fn step_compare_checks_the_artefact_sizes_and_does_not_hide_a_failed_build() {
    let text = fs::read_to_string(root().join("tools/step-compare.sh")).unwrap();
    assert!(text.contains("require-kv.sh /work/out/artefact.kv pvec_wasm_bytes pvec_wasm_gz_bytes hdf_wasm_bytes hdf_wasm_gz_bytes"));
    for line in text.lines().filter(|l| l.contains("cargo build --release --target wasm32-unknown-unknown")) {
        assert!(!line.contains("| tail"), "a failed wasm build is hidden by the pipe: {line}");
        assert!(line.contains("|| exit 1"), "a failed wasm build does not stop the step: {line}");
    }
}
