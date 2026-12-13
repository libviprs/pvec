//! Issue #349 (E4.2, EPIC E), matrix step: the compatibility matrix carries rows for the 0.1.0 reader, whose capability
//! set is checked in as `tests/compat/reader-0.1.0.caps`. The new reader opens a file with a source revision whole,
//! the 0.1.0 reader opens it degraded and skips capability 29 by name, and refuses an unknown required one by name.

use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn matrix_readers() -> Vec<(String, String)> {
    let text = std::fs::read_to_string(root().join("tests/compat/matrix.txt")).expect("matrix.txt");
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("case ") {
            out.push((name.to_string(), String::new()));
        } else if let Some(r) = line.strip_prefix("reader =") {
            out.last_mut().expect("a case").1 = r.trim().to_string();
        }
    }
    out
}

#[test]
fn the_0_1_0_capability_set_is_checked_in_and_stops_before_capability_29() {
    let text = std::fs::read_to_string(root().join("tests/compat/reader-0.1.0.caps"))
        .expect("tests/compat/reader-0.1.0.caps is checked in");
    let mut lines = text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty());
    assert_eq!(lines.next(), Some("reader 0.1.0"));
    assert_eq!(lines.next(), Some("format_version 1.4.0"));
    let ids: Vec<u32> = lines.map(|l| l.split_whitespace().next().unwrap().parse().unwrap()).collect();
    assert_eq!(ids, (1..=28).collect::<Vec<u32>>(), "0.1.0 knows capabilities 1 to 28 and not 29");
}

#[test]
fn the_matrix_has_rows_for_the_0_1_0_reader_and_for_format_1_5_0() {
    let cases = matrix_readers();
    let old: Vec<&str> = cases.iter().filter(|(_, r)| r == "r010").map(|(n, _)| n.as_str()).collect();
    for wanted in [
        "reader-0-1-0-source-revision-file-open-degraded",
        "reader-0-1-0-unknown-required-capability-refused-by-name",
        "reader-0-1-0-file-without-source-revision-open",
    ] {
        assert!(old.contains(&wanted), "matrix.txt has no row {wanted}: {old:?}");
    }
    assert!(
        cases.iter().any(|(n, r)| n == "current-reader-source-revision-file-open" && r == "v1"),
        "the new reader reads a 1.5.0 file whole"
    );
}
