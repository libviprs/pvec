#![allow(missing_docs)]

use std::collections::BTreeMap;
use std::path::PathBuf;

const NAMES: [&str; 5] = ["artifact", "plan", "decoded", "tessellated", "pick"];

fn obs(path: &std::path::Path) -> BTreeMap<String, String> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut out = BTreeMap::new();
    for line in text.lines().filter_map(|l| l.strip_prefix("PVEC_OBS ")) {
        let (name, value) = line.split_once(' ').expect("name and value");
        out.insert(name.to_string(), value.to_string());
    }
    for name in NAMES {
        assert!(out.contains_key(name), "{} has no {name} row", path.display());
    }
    out
}

#[test]
#[ignore = "needs PVEC_E413_DIR from tools/e413-consumer-wasm.sh"]
fn issue_413_consumer_outputs_are_bit_identical_native_and_wasm32() {
    let dir = PathBuf::from(
        std::env::var_os("PVEC_E413_DIR").expect("PVEC_E413_DIR: run tools/e413-consumer-wasm.sh"),
    );
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    files.sort();
    let names: Vec<String> =
        files.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert!(names.iter().any(|n| n.starts_with("native-")), "no native run in {names:?}");
    assert!(names.iter().any(|n| n.starts_with("wasm-")), "no wasm32 run in {names:?}");
    let first = obs(&files[0]);
    for (file, name) in files.iter().zip(&names).skip(1) {
        let other = obs(file);
        let differing: Vec<_> = NAMES.iter().filter(|n| first[**n] != other[**n]).collect();
        assert!(differing.is_empty(), "{} differs from {} in {differing:?}", name, names[0]);
    }
}
