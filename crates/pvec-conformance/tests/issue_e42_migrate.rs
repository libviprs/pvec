#![allow(missing_docs)]

mod support;

use support::*;

fn corpus() -> Vec<std::path::PathBuf> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/compat");
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "pvec"))
        .collect();
    v.sort();
    v
}

fn migrate(input: &str, output: &str, layout: &str) -> Run {
    pvec(&["migrate", input, output, "--layout", layout, "--format", "json"])
}

#[test]
fn migrating_the_old_corpus_to_the_old_layout_keeps_everything_and_prints_both_digests() {
    for (n, path) in corpus().iter().enumerate() {
        let bytes = std::fs::read(path).unwrap();
        let input = file(&format!("e42-in-{n}.pvec"), &bytes);
        let output = scratch(&format!("e42-out-{n}.pvec")).to_string_lossy().into_owned();
        let _ = std::fs::remove_file(&output);
        let run = migrate(&input, &output, "old");
        assert_eq!(run.code, 0, "{path:?}: {} {}", run.stdout, run.stderr);
        let doc = run.json();
        assert_eq!(doc.get("command").str(), "migrate");
        let (d_in, d_out) = (doc.at("result.digest_in").str(), doc.at("result.digest_out").str());
        assert_eq!(d_in.len(), 64, "{}", run.stdout);
        assert_eq!(d_out.len(), 64, "{}", run.stdout);
        assert_eq!(doc.at("result.layout").str(), "old");
        let (a, b) = (
            pvec(&["inspect", "--format", "json", &input]).json(),
            pvec(&["inspect", "--format", "json", &output]).json(),
        );
        for field in ["result.directory", "result.calibration", "result.manifest.unit"] {
            assert_eq!(format!("{:?}", a.at(field)), format!("{:?}", b.at(field)), "{path:?} {field}");
        }
        assert_eq!(pvec(&["validate", &output]).code, 0, "{path:?}");
        assert_eq!(std::fs::read(&output).unwrap(), bytes, "{path:?}");
        assert_eq!(d_in, d_out);
    }
}

#[test]
fn the_new_layout_is_refused_by_rule_until_it_exists_and_writes_nothing() {
    let input = file("e42-new-in.pvec", &good_file());
    let output = scratch("e42-new-out.pvec").to_string_lossy().into_owned();
    let _ = std::fs::remove_file(&output);
    let run = migrate(&input, &output, "new");
    assert_eq!(run.code, 2, "{} {}", run.stdout, run.stderr);
    assert_eq!(run.json().at("error.code").str(), "MIGRATE-01");
    assert!(!std::path::Path::new(&output).exists());
}

fn declaring_capability_31() -> Vec<u8> {
    use pvec_capabilities::{CapabilityId, Declared, Requirement, Version};
    rebuild(&good_file(), |m, _| {
        m.capabilities.push(Declared {
            id: CapabilityId::new(31),
            requirement: Requirement::Required,
            version: Version::new(1, 0, 0),
        });
        m.capabilities.sort_by_key(|d| d.id);
    })
}

#[test]
fn the_new_layout_message_says_experimental_and_names_the_adr_and_the_way_back() {
    let input = file("e408-new-in.pvec", &good_file());
    let output = scratch("e408-new-out.pvec").to_string_lossy().into_owned();
    let _ = std::fs::remove_file(&output);
    let run = migrate(&input, &output, "new");
    let message = run.json().at("error.message").str().to_string();
    assert!(!message.contains("does not exist yet"), "{message}");
    assert!(!message.contains("issue 344"), "{message}");
    for needle in ["experimental", "ADR 0024", "#490"] {
        assert!(message.contains(needle), "{message}");
    }
}

#[test]
fn the_old_layout_refuses_a_file_that_declares_capability_31_by_name_and_writes_nothing() {
    let input = file("e408-31-in.pvec", &declaring_capability_31());
    let output = scratch("e408-31-out.pvec").to_string_lossy().into_owned();
    let _ = std::fs::remove_file(&output);
    let run = migrate(&input, &output, "old");
    assert_eq!(run.code, 2, "{} {}", run.stdout, run.stderr);
    let doc = run.json();
    assert_eq!(doc.at("error.code").str(), "MIGRATE-02");
    let message = doc.at("error.message").str().to_string();
    for needle in ["31", "leaf_subblocks", "#490"] {
        assert!(message.contains(needle), "{message}");
    }
    assert!(!std::path::Path::new(&output).exists());
}

#[test]
fn a_file_without_capability_31_still_migrates_to_the_old_layout() {
    let input = file("e408-plain-in.pvec", &good_file());
    let output = scratch("e408-plain-out.pvec").to_string_lossy().into_owned();
    let _ = std::fs::remove_file(&output);
    assert_eq!(migrate(&input, &output, "old").code, 0);
    assert_eq!(std::fs::read(&output).unwrap(), good_file());
}

#[test]
fn a_damaged_input_is_refused_and_nothing_is_written() {
    let mut bytes = good_file();
    let at = bytes.len() / 2;
    bytes[at] ^= 0xff;
    let input = file("e42-bad-in.pvec", &bytes);
    let output = scratch("e42-bad-out.pvec").to_string_lossy().into_owned();
    let _ = std::fs::remove_file(&output);
    let run = migrate(&input, &output, "old");
    assert_eq!(run.code, 2, "{} {}", run.stdout, run.stderr);
    assert!(!std::path::Path::new(&output).exists());
}

#[test]
fn a_command_line_that_does_not_name_two_files_and_a_layout_is_a_usage_error() {
    let input = file("e42-usage-in.pvec", &good_file());
    for args in [
        vec!["migrate", input.as_str()],
        vec!["migrate", input.as_str(), "out.pvec"],
        vec!["migrate", input.as_str(), "out.pvec", "--layout", "sideways"],
        vec!["migrate", input.as_str(), input.as_str(), "--layout", "old"],
    ] {
        assert_eq!(pvec(&args).code, 64, "{args:?}");
    }
}
