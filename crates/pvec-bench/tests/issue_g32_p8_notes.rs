#![allow(missing_docs)]

use pvec_bench::harness::LoadRun;
use std::fs;
use std::path::PathBuf;

fn docs(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs").join(path)
}

fn read(path: &str) -> String {
    let p = docs(path);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn names_a_commit(line: &str) -> bool {
    line.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| {
        (7..=40).contains(&w.len())
            && w.bytes().all(|b| b.is_ascii_hexdigit())
            && w.bytes().any(|b| b.is_ascii_digit())
            && w.bytes().any(|b| b.is_ascii_lowercase())
    })
}

fn g32_line(path: &str, needles: &[&str]) -> String {
    let text = read(path);
    let line = text
        .lines()
        .find(|l| l.starts_with("G3.2 (#513)"))
        .unwrap_or_else(|| panic!("{path} has no line starting with G3.2 (#513)"));
    for n in needles {
        assert!(line.contains(n), "{path}: the G3.2 line does not say {n}: {line}");
    }
    assert!(names_a_commit(line), "{path}: the G3.2 line names no commit: {line}");
    line.to_string()
}

const ARMS: [&str; 3] = ["2439e1c", "c7650a9", "main-old-geometry"];

#[test]
fn issue_513_each_arm_is_archived_as_one_run_with_load_samples_at_or_under_two() {
    for arm in ARMS {
        for f in ["geometry.rows.csv", "load.samples", "run.kv"] {
            let p = docs(&format!("bench/g32/arms/{arm}/{f}"));
            assert!(p.exists(), "{} is missing", p.display());
        }
        let load = read(&format!("bench/g32/arms/{arm}/load.samples"));
        let run = LoadRun::parse(&load).unwrap_or_else(|e| panic!("{arm}: {e}"));
        assert!(run.quiet(), "{arm}: a sample is above load 2, the job is thrown away, not committed");
    }
}

#[test]
fn issue_513_each_arm_names_the_commit_it_was_built_from_and_the_host() {
    for arm in ARMS {
        let kv = read(&format!("bench/g32/arms/{arm}/run.kv"));
        let value = |k: &str| {
            kv.lines()
                .find_map(|l| l.strip_prefix(&format!("{k}=")))
                .unwrap_or_else(|| panic!("{arm}: run.kv has no {k}"))
                .to_string()
        };
        let commit = value("commit");
        assert!(
            commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit()),
            "{arm}: commit {commit}"
        );
        assert_eq!(value("host"), "mercury", "{arm}");
        assert!(!value("rustc").is_empty(), "{arm}");
        assert!(!value("image").is_empty(), "{arm}");
        assert_eq!(value("dirty"), "false", "{arm}");
        assert_eq!(value("profile"), "release", "{arm}");
        for k in ["arch", "cpu", "kernel", "emulated"] {
            assert!(!value(k).is_empty(), "{arm}: {k} is neither recorded nor marked not_recorded");
        }
        let overlay = kv.lines().find_map(|l| l.strip_prefix("overlay="));
        match arm {
            "main-old-geometry" => assert!(
                overlay.is_some_and(|o| o.contains("2439e1c") && o.contains("benches/geometry.rs")),
                "{arm}: the 2439e1c geometry.rs overlay is not recorded"
            ),
            _ => assert!(overlay.is_none(), "{arm}: no overlay expected"),
        }
    }
}

#[test]
fn issue_513_the_soa_numbers_name_the_commit_that_read_them() {
    let soa_lines: Vec<(String, String)> = [
        ("bench/LAYOUT.md", "G3.2 (#513)"),
        ("FREEZE-v1.md", "G3.2 (#513)"),
        ("bench/p8/LAYOUT.md", "G3.2 note"),
    ]
    .iter()
    .map(|(p, start)| {
        let text = read(p);
        let line = text
            .lines()
            .find(|l| l.contains(start) && l.to_lowercase().contains("soa"))
            .unwrap_or_else(|| panic!("{p}: no soa line with {start}"))
            .to_string();
        (p.to_string(), line)
    })
    .collect();
    for (p, line) in &soa_lines {
        assert!(
            line.contains("152.8M") && line.contains("b3f8a970"),
            "{p}: 152.8M must sit with b3f8a970: {line}"
        );
        assert!(!line.contains("150M"), "{p}: the rounded 150M is gone: {line}");
        assert!(
            !line.contains("copy bandwidth"),
            "{p}: 4.74 MB fits the L2, so not a copy bandwidth claim: {line}"
        );
        if line.contains("222.6M") {
            assert!(
                line.contains("disturbed") && line.contains("e14/baseline"),
                "{p}: 222.6M is only the disturbed first run: {line}"
            );
        }
    }
    for (p, line) in &soa_lines {
        if p != "FREEZE-v1.md" {
            assert!(
                line.contains("153.0M") && line.contains("c7650a9") && line.contains("baseline-rerun"),
                "{p}: the published E1.4 reading is 153.0M at c7650a9 (baseline-rerun): {line}"
            );
        }
    }
}

#[test]
fn issue_513_the_bezier_notes_say_same_host_and_name_composite_and_the_p8_provenance() {
    for (p, start) in [("bench/GEOMETRY.md", "G3.2 (#513)"), ("bench/p8/GEOMETRY.md", "G3.2 note")] {
        let text = read(p);
        let line =
            text.lines().find(|l| l.starts_with(start)).unwrap_or_else(|| panic!("{p}: no {start} line"));
        for needle in
            ["composite", "55.9", "28.95", "same host", "10 of 12", "e7b777f", "--locked", "M1", "not found"]
        {
            assert!(line.contains(needle), "{p}: the line does not say {needle}: {line}");
        }
        assert!(!line.contains("different host environment"), "{p}: {line}");
    }
    assert!(read("bench/GEOMETRY.md").contains("about 55.9 ns in all three arms"));
    assert!(
        read("bench/BASELINE.md").contains("e14/baseline-rerun")
            && read("bench/BASELINE.md").contains("153.0M")
    );
    let baseline = read("bench/BASELINE.md");
    let section = baseline.split("### G3.2").nth(1).expect("BASELINE.md has no G3.2 section");
    for needle in
        ["composite", "same host", "10 of 12", "e7b777f", "--locked", "not archived", "pvec-g32-arms"]
    {
        assert!(section.contains(needle), "BASELINE.md G3.2 section does not say {needle}");
    }
    assert!(!section.contains("different host environment"));
    assert!(!section.contains("copy bandwidth"));
}

#[test]
fn issue_513_the_three_arms_read_bezier_point_at_identity() {
    for arm in ARMS {
        let rows = read(&format!("bench/g32/arms/{arm}/geometry.rows.csv"));
        let found = rows.lines().any(|l| {
            let c: Vec<&str> = l.split(',').collect();
            c.contains(&"bezier") && c.contains(&"identity") && c.contains(&"point_at_ns")
        });
        assert!(found, "{arm}: no bezier identity point_at_ns row");
    }
}

#[test]
fn issue_513_geometry_report_has_one_line_for_the_bezier_point_at_move() {
    g32_line("bench/GEOMETRY.md", &["point_at", "bezier"]);
}

#[test]
fn issue_513_layout_report_has_one_line_for_the_soa_decode_move() {
    g32_line("bench/LAYOUT.md", &["soa", "decode"]);
}

#[test]
fn issue_513_the_p8_geometry_and_layout_records_carry_a_note_naming_a_commit() {
    for name in ["bench/p8/GEOMETRY.md", "bench/p8/LAYOUT.md"] {
        let text = read(name);
        let note = text
            .lines()
            .find(|l| l.starts_with("G3.2 note"))
            .unwrap_or_else(|| panic!("{name} has no G3.2 note"));
        assert!(note.contains("comparable"), "{name}: {note}");
        assert!(names_a_commit(note), "{name}: the note names no commit: {note}");
    }
}

#[test]
fn issue_513_freeze_says_which_soa_reading_the_layout_row_is_judged_on() {
    let text = read("FREEZE-v1.md");
    let line = text
        .lines()
        .find(|l| l.contains("G3.2 (#513)") && l.contains("soa"))
        .expect("FREEZE-v1.md has no G3.2 (#513) soa statement");
    assert!(line.contains("pass_s") || line.contains("E1.4"), "{line}");
    assert!(names_a_commit(line), "{line}");
}
