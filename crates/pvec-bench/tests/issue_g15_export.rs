#![allow(missing_docs)]

use pvec_bench::Spec;
use pvec_bench::harness::{LoadRun, PIN_COLUMNS, export, fixture_digest};
use std::collections::BTreeMap;
use std::path::PathBuf;

const COMMIT: &str = "c7650a9461fdc03692659366e7140449bea94897";
const QUIET_LOAD: &str = "start 1700000000\nsample 1700000000 0.40\nsample 1700000010 2.00\nsample 1700000020 1.00\nend 1700000025\n";
const LOAD: &str = "start 1700000000\nsample 1700000000 0.40\nsample 1700000010 2.50\nsample 1700000020 1.00\nend 1700000025\n";

fn rows_file() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/bench/e14/baseline/linux-aarch64/layout.rows.csv");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn extras() -> BTreeMap<&'static str, &'static str> {
    BTreeMap::from([
        ("suite", "pvec.layout"),
        ("role", "baseline"),
        ("host_name", "MERCURY"),
        ("os", "linux"),
        ("arch", "aarch64"),
        ("ncpu", "8"),
        ("container_cpus", "2"),
        ("container_memory", "3g"),
        ("emulated", "false"),
        ("cargo", "cargo 1.99.1"),
        ("driver", "crates/pvec-bench/benches/layout.rs"),
        ("queue_job", "pvec-g-t"),
        ("build_profile", "release"),
        ("debug_assertions", "false"),
    ])
}

fn run(extras: &BTreeMap<&str, &str>, csv: &str) -> (pvec_bench::harness::Json, Vec<String>) {
    let load = LoadRun::parse(LOAD).unwrap();
    export(csv, &load, |k| extras.get(k).map(|v| v.to_string()), |e| Some(format!("fnv1a64:{e}"))).unwrap()
}

fn num(doc: &pvec_bench::harness::Json, path: &str) -> f64 {
    doc.at(path).and_then(|v| v.as_f64()).unwrap_or_else(|| panic!("no number at {path}"))
}

fn text<'a>(doc: &'a pvec_bench::harness::Json, path: &str) -> &'a str {
    doc.at(path).and_then(|v| v.as_str()).unwrap_or_else(|| panic!("no string at {path}"))
}

#[test]
fn issue_g15_the_rows_of_a_dry_export_equal_the_csv_value_for_value() {
    let csv = rows_file();
    let (doc, _) = run(&extras(), &csv);
    let mut lines = csv.lines();
    let header: Vec<&str> = lines.next().unwrap().split(',').collect();
    let value = header.iter().position(|h| *h == "value").unwrap();
    let metric = header.iter().position(|h| *h == "metric").unwrap();
    let mut n = 0;
    for line in lines {
        let f: Vec<&str> = line.split(',').collect();
        let Ok(want) = f[value].parse::<f64>() else { continue };
        assert_eq!(num(&doc, &format!("rows.{n}.value")), want, "row {n}");
        assert!(text(&doc, &format!("rows.{n}.metric")).ends_with(&format!("/{}", f[metric])), "row {n}");
        assert_eq!(text(&doc, &format!("rows.{n}.host")), "MERCURY");
        assert!(["time", "count", "bytes", "peak"].contains(&text(&doc, &format!("rows.{n}.kind"))));
        assert!(!text(&doc, &format!("rows.{n}.unit")).is_empty());
        n += 1;
    }
    assert!(n > 50, "only {n} rows");
    assert!(doc.at(&format!("rows.{n}")).is_none(), "more rows than the CSV has");
    assert_eq!(text(&doc, "rows.0.kind"), "time");
    assert_eq!(text(&doc, "rows.0.unit"), "s");
}

#[test]
fn issue_g15_the_pins_become_provenance_harness_and_the_corpus_lock_digest() {
    let (doc, _) = run(&extras(), &rows_file());
    assert_eq!(text(&doc, "schema"), "bench-run");
    assert_eq!(num(&doc, "schemaVersion"), 1.0);
    assert_eq!(text(&doc, "family"), "bench-run");
    assert_eq!(text(&doc, "provenance.pvec.commit"), COMMIT);
    assert_eq!(text(&doc, "provenance.commit"), COMMIT);
    assert_eq!(doc.at("provenance.pvec.dirty").and_then(|v| v.as_bool()), Some(false));
    assert_eq!(text(&doc, "provenance.lockfileHash"), "d278c993cd36605b");
    assert_eq!(text(&doc, "provenance.node.rustc"), "rustc_1.99.1_(58cf8f9c3_2026-10-13)");
    assert_eq!(text(&doc, "provenance.kernel"), "Linux_6.8.0-117-generic");
    assert_eq!(text(&doc, "provenance.cpuModel"), "Apple_M1");
    assert_eq!(text(&doc, "provenance.node.features.0"), "default");
    assert_eq!(text(&doc, "corpusLockDigest"), "9df09435a433a1d2");
    assert_eq!(text(&doc, "harness.version"), env!("CARGO_PKG_VERSION"));
    assert_eq!(text(&doc, "harness.commit"), COMMIT);
    assert_eq!(text(&doc, "harness.queueJob"), "pvec-g-t");
    assert_eq!(num(&doc, "protocol.warmups"), 5.0);
    assert_eq!(num(&doc, "protocol.runs"), 30.0);
}

#[test]
fn issue_g15_a_dirty_pin_is_a_commit_and_a_dirty_flag() {
    let csv = rows_file().replace(COMMIT, &format!("{COMMIT}-dirty"));
    let (doc, _) = run(&extras(), &csv);
    assert_eq!(text(&doc, "provenance.pvec.commit"), COMMIT);
    assert_eq!(doc.at("provenance.pvec.dirty").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(doc.at("provenance.dirty").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(text(&doc, "harness.commit"), COMMIT);
}

#[test]
fn issue_g15_the_load_samples_land_in_the_document_with_the_job_start_and_end() {
    let (doc, _) = run(&extras(), &rows_file());
    assert_eq!(text(&doc, "startedAt"), "2023-11-14T22:13:20.000Z");
    assert_eq!(text(&doc, "finishedAt"), "2023-11-14T22:13:45.000Z");
    assert_eq!(num(&doc, "load.before.loadAvg1m"), 0.4);
    assert_eq!(num(&doc, "load.after.loadAvg1m"), 1.0);
    assert_eq!(num(&doc, "load.before.cores"), 8.0);
    assert_eq!(text(&doc, "load.during.1.at"), "2023-11-14T22:13:30.000Z");
    assert_eq!(num(&doc, "load.during.1.loadAvg1m"), 2.5);
    assert_eq!(num(&doc, "load.during.1.cores"), 8.0);
    assert!(doc.at("load.during.3").is_none());
}

#[test]
fn issue_g15_each_fixture_gets_a_digest_next_to_the_corpus_lock_digest() {
    let (doc, _) = run(&extras(), &rows_file());
    let mut ids = Vec::new();
    let mut n = 0;
    while let Some(id) = doc.at(&format!("fixtures.{n}.id")).and_then(|v| v.as_str()) {
        let entry = id.strip_prefix("pvec/").expect("pvec/ prefix");
        assert_eq!(text(&doc, &format!("fixtures.{n}.digest")), format!("fnv1a64:{entry}"));
        ids.push(entry.to_string());
        n += 1;
    }
    let mut sorted = ids.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), ids.len(), "one fixture per entry");
    assert!(ids.contains(&"pathological-1e3".to_string()));
    assert!(ids.contains(&"architectural-1e5".to_string()));
}

#[test]
fn issue_g15_the_fixture_digest_is_the_artifact_hash_issue_413_checks() {
    fn fnv(bytes: &[u8]) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for b in bytes {
            h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }
    let bytes = Spec::named("pathological-1e3").unwrap().artifact().unwrap();
    assert_eq!(fixture_digest("pathological-1e3").unwrap(), format!("fnv1a64:{:#018x}", fnv(&bytes)));
    assert!(fixture_digest("not-an-entry").is_none());
}

#[test]
fn issue_g15_a_full_set_of_extras_leaves_nothing_unfilled() {
    let (_, unfilled) = run(&extras(), &rows_file());
    assert_eq!(unfilled, Vec::<String>::new());
}

#[test]
fn issue_g15_rows_that_never_had_the_run_fields_are_exported_with_those_named() {
    let (doc, unfilled) = run(&BTreeMap::new(), &rows_file());
    assert_eq!(
        unfilled,
        [
            "suite",
            "role",
            "provenance.hostName",
            "provenance.os",
            "provenance.arch",
            "provenance.ncpu",
            "provenance.containerLimits",
            "provenance.emulated",
            "provenance.node.cargo",
            "provenance.node.buildProfile",
            "provenance.node.debugAssertions",
            "harness.driver",
            "harness.queueJob",
            "rows[].host",
        ]
    );
    assert!(doc.at("suite").is_some_and(|v| v.is_null()));
    assert_eq!(PIN_COLUMNS.len(), 7);
}

#[test]
fn issue_g15_a_fixture_with_no_digest_is_named_and_a_csv_without_pins_is_refused() {
    let load = LoadRun::parse(LOAD).unwrap();
    let e = extras();
    let (_, unfilled) = export(
        &rows_file(),
        &load,
        |k| e.get(k).map(|v| v.to_string()),
        |n| (n != "mep-1e5").then(|| "d".into()),
    )
    .unwrap();
    assert_eq!(unfilled.len(), 1);
    assert!(unfilled[0].starts_with("fixtures[") && unfilled[0].ends_with("].digest"));
    assert!(export("table,entry,metric,value\nx,y,z,1\n", &load, |_| None, |_| None).is_err());
}

#[test]
fn issue_g15_the_quiet_verdict_is_in_the_load_block() {
    let (doc, _) = run(&extras(), &rows_file());
    assert_eq!(doc.at("load.quiet").and_then(|v| v.as_bool()), Some(false));
    let load = LoadRun::parse(QUIET_LOAD).unwrap();
    let e = extras();
    let (doc, _) = export(&rows_file(), &load, |k| e.get(k).map(|v| v.to_string()), |_| None).unwrap();
    assert_eq!(doc.at("load.quiet").and_then(|v| v.as_bool()), Some(true));
}

#[test]
fn issue_g15_a_csv_without_an_entry_column_names_the_fixtures() {
    let csv = rows_file().replacen(",entry,", ",entri,", 1);
    let (doc, unfilled) = run(&extras(), &csv);
    assert_eq!(unfilled, ["fixtures"]);
    assert!(doc.at("fixtures.0").is_none());
}
